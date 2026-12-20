//! The ticker. These tests use a deliberately slow adapter so "concurrent" and
//! "cancelled" are observable rather than inferred.
//!
//! These tests serialise themselves -- see [`serially`]. They are not merely
//! slow together: `config::due` is whole-database by design (one scheduler per
//! profile), so two tickers running at once in this binary each pick up the
//! other's sources, and "due once, run once" becomes "run twice". A
//! `--test-threads=1` in a comment is a rule nobody enforces; a lock in the
//! test body is one `cargo test --workspace` cannot skip.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use knobas_secrets::MemoryStore;
use knobas_source::instance::SourceInstance;
use knobas_source::{Cursor, Sink, Source, SourceDescriptor, SourceError};
use knobas_sync::config::{self, AuthKind, InsertConfig};
use knobas_sync::progress::{ProgressSink, SyncPhase, SyncProgress};
use knobas_sync::run_log::{self, SyncOutcome, SyncTrigger};
use knobas_sync::scheduler::{
    Accepted, AdapterRegistry, Purge, RunConnections, SYNC_CONCURRENCY, Scheduler, SchedulerDeps,
    SchedulerTiming, SourceSyncStatus, SyncEvents, TriggerError,
};
use sqlx::PgPool;

/// Where a held adapter waits until the test lets it through (#1920).
///
/// This replaces a dwell that stood in for "the run is still going when the
/// test acts". A dwell says that only while the machine is fast enough; on
/// a loaded gate the run ended first, and the test went red on correct code.
/// A door says it until the test opens the door, however slow the machine
/// is.
///
/// A semaphore with no permits. [`admit`](Door::admit) lets a counted number
/// of waits through, and [`open`](Door::open) closes the semaphore, which makes
/// every wait return at once, the ones already parked and the ones to come.
struct Door {
    lets_in: tokio::sync::Semaphore,
    cut_short: CutShort,
}

impl Door {
    fn shut() -> Arc<Door> {
        Arc::new(Door {
            lets_in: tokio::sync::Semaphore::new(0),
            cut_short: CutShort::default(),
        })
    }

    /// Hold the next run that is dropped while it waits here, inside that
    /// drop: told to stop, and not at its verdict yet (#3135). Until the test
    /// sends, or lets go of the sender.
    fn hold_the_next_cut_short(&self) -> std::sync::mpsc::Sender<()> {
        let (go, let_go) = std::sync::mpsc::channel();
        *self.cut_short.let_go.lock().unwrap() = Some(let_go);
        go
    }

    /// Wait until a run is held in its drop.
    async fn a_run_is_cut_short(&self) {
        tokio::time::timeout(HANG_GUARD, self.cut_short.held.acquire())
            .await
            .expect("a run is dropped at the door")
            .expect("never closed")
            .forget();
    }

    /// Let the next `waits` through, and keep the door shut behind them.
    fn admit(&self, waits: usize) {
        self.lets_in.add_permits(waits);
    }

    /// Let everything through from now on.
    fn open(&self) {
        self.lets_in.close();
    }

    async fn pass(&self) {
        let waiting = AtTheDoor(&self.cut_short);
        // `Err` is the closed semaphore: the door is open.
        if let Ok(permit) = self.lets_in.acquire().await {
            permit.forget();
        }
        std::mem::forget(waiting);
    }
}

/// What [`Door::hold_the_next_cut_short`] holds a dropped run with.
struct CutShort {
    held: tokio::sync::Semaphore,
    let_go: std::sync::Mutex<Option<std::sync::mpsc::Receiver<()>>>,
}

impl Default for CutShort {
    fn default() -> Self {
        Self {
            held: tokio::sync::Semaphore::new(0),
            let_go: std::sync::Mutex::new(None),
        }
    }
}

/// A run waiting at a [`Door`]. Forgotten once it is let through, so its drop
/// is that of a run cut short there.
struct AtTheDoor<'a>(&'a CutShort);

impl Drop for AtTheDoor<'_> {
    fn drop(&mut self) {
        let held = self.0.let_go.lock().unwrap().take();
        if let Some(let_go) = held {
            self.0.held.add_permits(1);
            // As `HoldsTheEnding` does: this worker may drive the runtime.
            // A test that failed has let go of the sender, which ends it too.
            let _ = tokio::task::block_in_place(|| let_go.recv_timeout(4 * HANG_GUARD));
        }
    }
}

/// The stored position [`Slow`] can't go on from, and says so (#3145).
const GONE: &str = "gone";

/// An adapter that waits in `sync`, at its door if it has one and then for
/// its dwell, and records the high-water mark of how many of its instances
/// were inside `sync` at once.
struct Slow {
    id: String,
    inside: Arc<AtomicUsize>,
    peak: Arc<AtomicUsize>,
    /// Passed after `inside` counts this run, so a test that sees the count
    /// knows the run is parked here.
    door: Option<Arc<Door>>,
    dwell: Duration,
    /// A function, not a value: `SourceError` is not `Clone` (frozen SPI).
    fault: Option<fn() -> SourceError>,
}

#[async_trait::async_trait]
impl Source for Slow {
    /// Draws nothing: this fake has no source view (#661).
    async fn view(
        &self,
        _entity: &str,
        _section: Option<&str>,
    ) -> Result<Option<knobas_source::view::SourceView>, knobas_source::SourceError> {
        Ok(None)
    }

    fn descriptor(&self) -> SourceDescriptor {
        SourceDescriptor {
            id: self.id.clone(),
            adapter_kind: "slow".into(),
            name: "Slow".into(),
            capabilities: vec![knobas_source::Capability::Write],
            adapter_version: "0.1.0".into(),
            auth_methods: Vec::new(),
            accepts_account: false,
            min_sync_interval_secs: 60,
            roles: Vec::new(),
            source_actions: Vec::new(),
            clone_from: Vec::new(),
            url_forms: Vec::new(),
            mirror_listings: Vec::new(),
            web_sign_in: None,
            web_links: None,
            tree_shape: None,
            tree_sections: None,
            held_shape: None,
            direct_actions: Vec::new(),
            compares_read: Vec::new(),
            credential_spelling: None,
            undeclared_reasons: Default::default(),
            code_pages: None,
            by_hand_by_default: false,
            search_aliases: Vec::new(),
            passwords: None,
            // The comment its writes are: the flush refuses an op the source
            // does not declare (#1950).
            write_ops: vec!["comment".into()],
            entity_kinds: vec![knobas_source::KindInfo {
                id: "ticket".into(),
                label: "T".into(),
                plural: "T".into(),
                monogram: "SL".into(),
                full_sync_exhaustive: true,
                refreshes: true,
                title_stays_in_mirror: false,
                searchable: true,
            }],
            config_schema: serde_json::json!({ "type": "object", "properties": {} }),
            // Nothing declared: this stand-in has no payload shapes to
            // read, so every path-driven read misses on it (#277).
            payload_paths: Vec::new(),
        }
    }
    async fn test_connection(&self) -> Result<knobas_source::ConnectionInfo, SourceError> {
        Ok(knobas_source::ConnectionInfo::default())
    }
    async fn sync(
        &self,
        cursor: Option<Cursor>,
        sink: &mut (dyn Sink + Send),
    ) -> Result<Cursor, SourceError> {
        if cursor.as_deref() == Some(GONE) {
            sink.position_refused("the server no longer has it").await;
            return Err(SourceError::protocol("410"));
        }
        let now = self.inside.fetch_add(1, Ordering::SeqCst) + 1;
        self.peak.fetch_max(now, Ordering::SeqCst);
        if let Some(door) = &self.door {
            door.pass().await;
        }
        tokio::time::sleep(self.dwell).await;
        self.inside.fetch_sub(1, Ordering::SeqCst);
        if let Some(fault) = self.fault {
            return Err(fault());
        }
        sink.item(knobas_source::SyncItem {
            entity: knobas_core::entity::EntityRef::new(&self.id, "S-1"),
            kind: "ticket".into(),
            title: "slow".into(),
            body_text: String::new(),
            author: None,
            updated_at: None,
            payload: serde_json::json!({}),
            web_url: None,
            deleted: false,
        })
        .await?;
        Ok(r#"{"v":1,"n":1}"#.into())
    }
    async fn write(
        &self,
        _op: knobas_source::WriteOp,
    ) -> Result<knobas_source::WriteReceipt, SourceError> {
        Err(SourceError::protocol("read-only"))
    }

    /// No workflow: this fake declares no `transition` write op, which is the
    /// contract battery's rule for when the read is refused (#498).
    async fn reachable_transitions(
        &self,
        entity: &str,
    ) -> Result<Vec<String>, knobas_source::SourceError> {
        Err(knobas_source::SourceError::protocol(format!(
            "this fake has no workflow, so there are no reachable transitions for {entity:?}"
        )))
    }
}

struct SlowRegistry {
    inside: Arc<AtomicUsize>,
    peak: Arc<AtomicUsize>,
    door: Option<Arc<Door>>,
    dwell: Duration,
    fault: Option<fn() -> SourceError>,
}

impl AdapterRegistry for SlowRegistry {
    fn descriptors(&self) -> Vec<SourceDescriptor> {
        Vec::new()
    }
    fn build(&self, instance: SourceInstance) -> Result<Box<dyn Source>, SourceError> {
        Ok(Box::new(Slow {
            id: instance.id,
            inside: Arc::clone(&self.inside),
            peak: Arc::clone(&self.peak),
            door: self.door.clone(),
            dwell: self.dwell,
            fault: self.fault,
        }))
    }
}

struct Silent;
impl SyncEvents for Silent {
    fn sync_state(&self, _s: SourceSyncStatus) {}
    fn source_health(&self, _h: knobas_sync::config::CredentialHealth) {}
    fn activity_new(&self, _r: knobas_core::activity::ActivityRow) {}
}

struct TestConnections(knobas_db::embedded::Connector);

#[async_trait::async_trait]
impl RunConnections for TestConnections {
    async fn open(&self) -> Result<sqlx::PgConnection, sqlx::Error> {
        self.0.connect().await
    }
}

/// The clock every scheduler in this binary ticks on (#412).
///
/// Milliseconds where production has seconds, so a test that waits for the
/// ticker waits tens of milliseconds rather than the 2 s startup delay and 5 s
/// tick a user gets. Real time, not tokio's paused clock: with every task
/// blocked on database I/O tokio auto-advances a paused clock, which fires
/// pool-acquire timeouts these tests are not about. Two ticks of this are the
/// window [`the_ticker_runs_a_due_source_by_itself`] holds its run open for
/// (100 ms), at a door rather than for a dwell (#1920).
///
/// Tests that still seed *on* the schedule live with the ticker joining their
/// runs 50 ms in: each of them asserts something a join does not change (a
/// peak, a row count, one id handed to two callers, a cancelled row). A test
/// that asserts *who started* the run, or what its own sink heard first,
/// seeds with [`seed_quiet`] instead.
const FAST: SchedulerTiming = SchedulerTiming {
    startup_delay: Duration::from_millis(50),
    tick: Duration::from_millis(50),
    shutdown_grace: knobas_sync::scheduler::SHUTDOWN_GRACE,
};

/// A quit's grace far past [`HANG_GUARD`]: a run or a write the quit waited
/// out to the grace's end holds it for an hour, so a quit that returns inside
/// the guard waited out nothing (#1920).
const PATIENT_GRACE: Duration = Duration::from_secs(3600);

/// How long a test waits for something that, on a correct scheduler, happens
/// in milliseconds: a deadline against a hang, not a measurement.
const HANG_GUARD: Duration = Duration::from_secs(30);

/// Serialises the tests in this binary.
///
/// Tokio's mutex rather than `std`'s, because the guard is held across the
/// whole test and therefore across every await in it -- which is what
/// `clippy::await_holding_lock` exists to forbid. It also does not poison, so
/// one failing test does not turn the other seven red and hide which one broke.
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn serially() -> tokio::sync::MutexGuard<'static, ()> {
    SERIAL.lock().await
}

/// Every `sync:state` a scheduler emitted, in order; the other events are
/// dropped.
#[derive(Default)]
struct Recorder(std::sync::Mutex<Vec<SourceSyncStatus>>);

impl SyncEvents for Recorder {
    fn sync_state(&self, s: SourceSyncStatus) {
        self.0.lock().unwrap().push(s);
    }
    fn source_health(&self, _h: knobas_sync::config::CredentialHealth) {}
    fn activity_new(&self, _r: knobas_core::activity::ActivityRow) {}
}

/// One caller's channel: everything it was told about a run, in order.
///
/// A test's stand-in for `knobas-app`'s `ChannelSink`, and the only way to say
/// what a caller *observed* -- which is the whole subject of ADR-0005. Reading
/// the log row instead would answer a different question, and would answer it
/// for a caller that heard nothing at all.
#[derive(Default)]
struct Heard(std::sync::Mutex<Vec<SyncProgress>>);

impl ProgressSink for Heard {
    fn report(&self, progress: SyncProgress) {
        self.0.lock().unwrap().push(progress);
    }
}

impl Heard {
    fn new() -> Arc<Heard> {
        Arc::new(Heard::default())
    }

    /// The same recorder, as the trait object `trigger` takes.
    fn sink(self: &Arc<Self>) -> Arc<dyn ProgressSink> {
        Arc::clone(self) as Arc<dyn ProgressSink>
    }

    fn all(&self) -> Vec<SyncProgress> {
        self.0.lock().unwrap().clone()
    }

    /// The run's ending, if this caller has been given one yet.
    fn ending(&self) -> Option<SyncProgress> {
        self.all()
            .into_iter()
            .find(|p| matches!(p.phase, SyncPhase::Finished | SyncPhase::Failed))
    }
}

/// Wait for the ending ADR-0005 promises this caller, and fail loudly without
/// one.
///
/// Polling the recorder rather than the log row: `settle` writes `finished_at`
/// before the run tells anybody, so a test that waited on the row would pass
/// over a caller that was never told -- which is precisely the defect.
async fn await_ending(heard: &Arc<Heard>) -> SyncProgress {
    let deadline = tokio::time::Instant::now() + HANG_GUARD;
    while tokio::time::Instant::now() < deadline {
        if let Some(ending) = heard.ending() {
            return ending;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!(
        "no ending within {HANG_GUARD:?}; the caller was handed a run id it cannot \
         observe. Heard: {:?}",
        heard.all()
    );
}

/// A pool for the test's own reads, and a scheduler pool the scheduler will
/// close on shutdown. Two, because `Scheduler::shutdown` closes the one it was
/// given and a closed pool cannot serve the assertions afterwards.
async fn pools() -> (PgPool, PgPool) {
    let pool = knobas_db::test_util::test_pool().await;
    knobas_db::migrate::run(&pool).await.unwrap();
    let scheduler_pool = knobas_db::test_util::test_pool().await;
    (pool, scheduler_pool)
}

/// Sources that no *other* test's ticker will pick up.
///
/// The database is shared per test binary and `config::due` is whole-database
/// by design (one scheduler per profile), so a source left enabled is a source
/// the next test's ticker syncs. Every test therefore cleans up after itself --
/// see [`retire`].
async fn seed(pool: &PgPool, n: usize) -> Vec<String> {
    let mut ids = Vec::new();
    for _ in 0..n {
        let id = format!("tick-{}", uuid::Uuid::new_v4().simple());
        config::insert(
            pool,
            &InsertConfig {
                id: id.clone(),
                adapter_kind: "slow".into(),
                display_name: "Slow".into(),
                base_url: String::new(),
                auth_kind: AuthKind::None,
                config: serde_json::json!({}),
                sync_interval_secs: 60,
                enabled: true,
                sync_by_hand: false,
            },
        )
        .await
        .unwrap();
        ids.push(id);
    }
    ids
}

/// Sources the ticker will not adopt, for the tests that drive both trigger
/// paths by hand.
///
/// The ADR-0005 tests below play the wizard and the wake against each other and
/// count the runs that result; a third, uncontrolled actor starting runs of its
/// own would make "exactly one run" a coin toss on a slow machine. Held off the
/// schedule rather than left free-running, because `config::due` respects
/// `backoff_until` and [`Scheduler::trigger`] deliberately does not -- which is
/// exactly the asymmetry these tests need. See [`retire`] for why that lever is
/// the backoff and no longer `enabled`.
async fn seed_quiet(pool: &PgPool, n: usize) -> Vec<String> {
    let ids = seed(pool, n).await;
    retire(pool, &ids).await;
    ids
}

/// Hold every source this test made off the schedule, so the next test's ticker
/// does not adopt them.
///
/// **`backoff_until`, not `enabled = false`** (issue #202). This used to disable
/// the source, which was a free lever while `enabled` meant only "the scheduler
/// may sync this". Migration `0012` gave it a second meaning -- a disabled
/// source's items leave `sync.live_item`, and therefore every reader -- so the
/// old mechanism made the mirror *invisible* to tests whose subject is the
/// purge, and four of them failed on an assertion about visibility they never
/// meant to make.
///
/// `config::due` clamps the schedule up by `backoff_until`, and
/// `Scheduler::trigger` consults neither it nor `enabled`, so this keeps
/// exactly the asymmetry these tests need while leaving the source *normal*:
/// enabled, mirrored, searchable. The two tests that assert on `backoff_until`
/// read it before they retire their source or after their own run has set it,
/// which is what keeps it free to borrow.
async fn retire(pool: &PgPool, ids: &[String]) {
    for id in ids {
        sqlx::query(
            "update knobas.source_config
                set backoff_until = now() + interval '1 hour'
              where id = $1",
        )
        .bind(id)
        .execute(pool)
        .await
        .unwrap();
    }
}

async fn deps(pool: PgPool, dwell: Duration) -> (SchedulerDeps, Arc<AtomicUsize>) {
    let (deps, peak, _inside) = slow_deps(pool, dwell, None).await;
    (deps, peak)
}

/// What a test holds of [`held_deps`]' adapter.
struct Held {
    /// Every run waits here, inside `sync`, until the test lets it through.
    door: Arc<Door>,
    /// How many runs are in the adapter's `sync` right now.
    ///
    /// What a test needs it for is an order it cannot otherwise see. `trigger`
    /// returns as soon as the run's log row exists, but the run has not yet
    /// read `knobas.source_config` -- and that read is the one existence check
    /// a run makes, so a test that deletes the source before it happens gets a
    /// run that refuses and writes nothing, which is not the interleaving it
    /// meant to arrange. `Slow` bumps this counter on entry to `sync`, which is
    /// *after* that read, so waiting for it puts the test in the window it is
    /// about, and the door keeps the window open until the test is done in it.
    inside: Arc<AtomicUsize>,
}

/// Deps whose every run parks at a shut door inside the adapter: the run is
/// demonstrably still going for as long as the test needs it to be (#1920).
///
/// The purge tests below hold their run there until the delete, the forget
/// and any re-add are done. A 400 ms dwell used to hold that window, and on a
/// loaded gate the run committed before the delete did.
async fn held_deps(pool: PgPool) -> (SchedulerDeps, Held) {
    let door = Door::shut();
    let (deps, _peak, inside) = slow_deps(pool, Duration::ZERO, Some(Arc::clone(&door))).await;
    (deps, Held { door, inside })
}

async fn slow_deps(
    pool: PgPool,
    dwell: Duration,
    door: Option<Arc<Door>>,
) -> (SchedulerDeps, Arc<AtomicUsize>, Arc<AtomicUsize>) {
    let connector = knobas_db::test_util::test_connector().await;
    let peak = Arc::new(AtomicUsize::new(0));
    let inside = Arc::new(AtomicUsize::new(0));
    (
        SchedulerDeps {
            pool,
            connections: Arc::new(TestConnections(connector)),
            registry: Arc::new(SlowRegistry {
                inside: Arc::clone(&inside),
                peak: Arc::clone(&peak),
                dwell,
                door,
                fault: None,
            }),
            secrets: Arc::new(MemoryStore::new()),
            events: Arc::new(Silent),
            timing: FAST,
            quit: knobas_sync::scheduler::Quit::default(),
        },
        peak,
        inside,
    )
}

/// Six due sources whose runs block: five run, and the sixth starts only when
/// one of them finishes (#1189). The literal five, not `SYNC_CONCURRENCY`, so
/// a change of the constant has to change this too.
///
/// Also the restated pool invariant: the five held runs take no connection from
/// the scheduler's bookkeeping pool, so all of it is still free to acquire.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn six_blocked_runs_five_go_and_the_sixth_waits() {
    let _serial = serially().await;
    let (pool, sched_pool) = pools().await;
    let ids = seed(&pool, 6).await;
    let bookkeeping = sched_pool.clone();
    let (deps, parked) = held_deps(sched_pool).await;
    let inside = &parked.inside;
    assert_eq!(SYNC_CONCURRENCY, 5);

    let scheduler = Scheduler::start(deps).await.unwrap();
    for id in &ids {
        scheduler
            .trigger(id, SyncTrigger::Manual, None)
            .await
            .unwrap();
    }
    // Blocked at the door until the end of the test (#1920), not for a 1.5 s
    // dwell that had to outlast the waits below on a loaded machine.
    await_inside_count(inside, 5).await;
    // The sixth found the cap full and waits for a permit (#1927), so it
    // cannot reach the adapter while the five are held: the count below is
    // final until the door opens, not a look taken before a late sixth.
    await_waiting_for_a_permit(&scheduler, 1).await;
    assert_eq!(
        inside.load(Ordering::SeqCst),
        5,
        "the sixth waits while five are blocked"
    );

    let mut held = Vec::new();
    for _ in 0..knobas_sync::scheduler::SYNC_POOL_SIZE {
        held.push(
            tokio::time::timeout(Duration::from_secs(10), bookkeeping.acquire())
                .await
                .expect("the runs hold no bookkeeping connection")
                .unwrap(),
        );
    }
    drop(held);
    parked.door.open();

    for id in &ids {
        await_source_idle(&pool, id).await;
    }
    scheduler.shutdown().await;
    for id in &ids {
        let row = &run_log::list(&pool, Some(id), 1).await.unwrap()[0];
        assert!(row.finished_at.is_some(), "{id} never finished");
    }
    retire(&pool, &ids).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn triggering_a_source_that_does_not_exist_is_refused_without_a_log_row() {
    let _serial = serially().await;
    let (pool, sched_pool) = pools().await;
    let (deps, _) = deps(sched_pool, Duration::from_millis(10)).await;
    let scheduler = Scheduler::start(deps).await.unwrap();

    let missing = format!("nope-{}", uuid::Uuid::new_v4().simple());
    match scheduler.trigger(&missing, SyncTrigger::Manual, None).await {
        Err(knobas_sync::scheduler::TriggerError::UnknownSource(got)) => assert_eq!(got, missing),
        other => panic!("expected UnknownSource, got {other:?}"),
    }
    assert!(
        run_log::list(&pool, Some(&missing), 10)
            .await
            .unwrap()
            .is_empty()
    );
    scheduler.shutdown().await;
}

/// The ticker picks a due source up on its own, without anyone triggering it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_ticker_runs_a_due_source_by_itself() {
    let _serial = serially().await;
    let (pool, sched_pool) = pools().await;
    let ids = seed(&pool, 1).await;
    let id = ids[0].clone();
    // The run the first tick starts is held at the door, so it is still open
    // when the later ticks look. `config::due` lists a source with an open
    // run -- it only knows about finished ones -- so each later tick sees the
    // same source due again, and the only thing between it and a second row
    // is the scheduler's own "already has an open run" guard. A run that
    // finished first would leave the source not due, and the guard never
    // asked: a 400 ms dwell used to stand in for the door, and on a loaded
    // machine it ran out first (#1920).
    let (deps, held) = held_deps(sched_pool).await;

    let scheduler = Scheduler::start(deps).await.unwrap();
    // A never-run source is due immediately: the first tick's run.
    await_inside(&held.inside).await;
    // Two more ticks while it is held. A **window, not a wait**: "the ticker
    // looked twice" is not a condition anything outside the scheduler can
    // observe, so the spec keeps it as two injected ticks (#412). On a loaded
    // machine the ticker may look fewer times inside it, which weakens the
    // test and cannot turn it red; the guard mutant fails with a row per look.
    tokio::time::sleep(2 * FAST.tick).await;
    held.door.open();
    // Then the run finishing is a condition (#307), and it has to have
    // finished for the interval to run from anywhere.
    await_source_idle(&pool, &id).await;
    scheduler.shutdown().await;

    let runs = run_log::list(&pool, Some(&id), 10).await.unwrap();
    assert_eq!(
        runs.len(),
        1,
        "due once, run once -- not once per tick: {runs:?}"
    );
    assert_eq!(runs[0].trigger, SyncTrigger::FirstRun);
    // And it is not due again: the interval runs from the finish.
    assert!(config::due(&pool).await.unwrap().iter().all(|d| d.id != id));
    retire(&pool, &ids).await;
}

/// A look at what is due that comes to a source late: it found the source due
/// while its run was going, and that run is over by the
/// time the ticker gets to it (#3136). Answers that run, and any after it.
/// `found_as` is the ticker's spelling for the source it found: a first run
/// where none has finished yet, a scheduled one after.
///
/// The gap is made, not waited for. The ticker triggers what it found due one
/// after the other, in id order, and is held at the first of three sources
/// until the run of the second is over. That the third one has a run says the
/// ticker has been past the second.
async fn a_tick_that_comes_late(
    found_as: SyncTrigger,
    fault: Option<fn() -> SourceError>,
) -> Vec<run_log::SyncRunRow> {
    let _serial = serially().await;
    let (pool, sched_pool) = pools().await;
    let mut ids = seed_quiet(&pool, 3).await;
    ids.sort();
    let [first, late, last] = ids.as_slice() else {
        unreachable!("three were seeded")
    };
    let (mut deps, held) = held_deps(sched_pool).await;
    deps.registry = Arc::new(SlowRegistry {
        inside: Arc::clone(&held.inside),
        peak: Arc::new(AtomicUsize::new(0)),
        door: Some(Arc::clone(&held.door)),
        dwell: Duration::ZERO,
        fault,
    });
    let (start, let_go) = HoldsAt::the_start_of(first);
    deps.events = Arc::clone(&start) as Arc<dyn SyncEvents>;
    let scheduler = Scheduler::start(deps).await.unwrap();

    if found_as == SyncTrigger::Schedule {
        held.door.admit(1);
        a_run_an_hour_ago(&pool, &scheduler, late).await;
    }
    let heard = Heard::new();
    let run = scheduler
        .trigger(late, SyncTrigger::Schedule, Some(heard.sink()))
        .await
        .unwrap();
    await_inside(&held.inside).await;
    // All three in one statement, so the look that finds the first due finds
    // the other two with it, the second one's run still going.
    sqlx::query("update knobas.source_config set backoff_until = null where id = any($1)")
        .bind(&ids)
        .execute(&pool)
        .await
        .unwrap();
    start.a_run_is_held().await;
    let due = config::due(&pool).await.unwrap();
    let found = due.iter().find(|d| d.id == *late).expect("due as it runs");
    assert_eq!(found.first_run, found_as == SyncTrigger::FirstRun);

    // The run ends, and its ending is sent as its source is let go.
    held.door.open();
    assert_eq!(await_ending(&heard).await.run_id, run);
    if fault.is_some() {
        // Past its interval, so the backoff alone holds the source off.
        an_hour_ago(&pool, run).await;
    }
    assert!(
        config::due(&pool)
            .await
            .unwrap()
            .iter()
            .all(|d| d.id != *late),
        "its run is over, so it is not due"
    );
    let_go.send(()).expect("the ticker is still held");
    await_source_idle(&pool, last).await;
    await_source_idle(&pool, first).await;
    scheduler.shutdown().await;
    let mut runs = run_log::list(&pool, Some(late), 10).await.unwrap();
    runs.retain(|r| r.id >= run);
    retire(&pool, &ids).await;
    runs
}

/// Run `source` to its end and set the run back an hour, past the interval.
async fn a_run_an_hour_ago(pool: &PgPool, scheduler: &Scheduler, source: &str) {
    let heard = Heard::new();
    let run = scheduler
        .trigger(source, SyncTrigger::Manual, Some(heard.sink()))
        .await
        .unwrap();
    await_ending(&heard).await;
    an_hour_ago(pool, run).await;
}

/// Set a finished run back an hour.
async fn an_hour_ago(pool: &PgPool, run: i64) {
    sqlx::query(
        "update knobas.sync_run
            set started_at = started_at - interval '1 hour',
                finished_at = finished_at - interval '1 hour'
          where id = $1",
    )
    .bind(run)
    .execute(pool)
    .await
    .unwrap();
}

/// **A source whose run ended after the ticker found it due is not run again**
/// (#3136): its next run is an interval away.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_tick_that_comes_after_the_run_it_saw_going_starts_no_second_one() {
    for found_as in [SyncTrigger::FirstRun, SyncTrigger::Schedule] {
        let runs = a_tick_that_comes_late(found_as, None).await;
        assert_eq!(runs.len(), 1, "{found_as:?}, a second run: {runs:?}");
    }
}

/// **Nor is one whose run failed**: that run has just set the backoff, and a
/// second one would ask a source that is down again at once (P7).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_tick_that_comes_after_a_failed_run_waits_out_its_backoff() {
    for found_as in [SyncTrigger::FirstRun, SyncTrigger::Schedule] {
        let down = || SourceError::protocol("it is down");
        let runs = a_tick_that_comes_late(found_as, Some(down)).await;
        assert_eq!(runs.len(), 1, "{found_as:?}, past the backoff: {runs:?}");
    }
}

/// **A source that has run is run again once it falls due**: what the ticker
/// leaves alone is a source whose interval has not passed.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_ticker_runs_a_source_again_once_it_falls_due() {
    let _serial = serially().await;
    let (pool, sched_pool) = pools().await;
    let ids = seed_quiet(&pool, 1).await;
    let (deps, held) = held_deps(sched_pool).await;
    held.door.open();
    let scheduler = Scheduler::start(deps).await.unwrap();
    // Its run ended ok, which lifts the hold `seed_quiet` put on it.
    a_run_an_hour_ago(&pool, &scheduler, &ids[0]).await;
    let mut newest = run_log::list(&pool, Some(&ids[0]), 1).await.unwrap();
    let deadline = tokio::time::Instant::now() + HANG_GUARD;
    while newest[0].trigger != SyncTrigger::Schedule && tokio::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(25)).await;
        newest = run_log::list(&pool, Some(&ids[0]), 1).await.unwrap();
    }
    assert_eq!(newest[0].trigger, SyncTrigger::Schedule, "{newest:?}");
    scheduler.shutdown().await;
    retire(&pool, &ids).await;
}

/// Carry-over: "quitting mid-sync stalls on `pool.close()` until the run's
/// transaction drains". A 30-second Jira page would be a 30-second hang on
/// Cmd-Q. Shutdown must be bounded, and the interrupted run must not be left
/// looking like it is still going.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn shutdown_during_a_long_run_returns_promptly_and_leaves_no_open_run() {
    let _serial = serially().await;
    let (pool, sched_pool) = pools().await;
    let ids = seed(&pool, 1).await;
    let id = ids[0].clone();
    // Held at the door for good: the run never finishes on its own, so only
    // the cancellation can end it.
    let (mut deps, held) = held_deps(sched_pool).await;
    // A grace far past the wait on `shutdown` below (#1920). A run stopped by
    // the abort at the grace's end would hold the quit for an hour, so a quit
    // that returns at all is one whose run **noticed** the cancellation at
    // its next await point. The old witness was a 2 s bound against the 3 s
    // grace, which a loaded gate overran on correct code.
    deps.timing.shutdown_grace = PATIENT_GRACE;
    // A stored `unreachable` the run will not get to re-witness, and the rung
    // the ladder stands on before it: neither is the cancelled run's to move
    // (#1629, spec #1618 ruling A8).
    config::set_health(
        &pool,
        &id,
        config::AuthState::Unreachable,
        Some("connection refused"),
        None,
    )
    .await
    .unwrap();
    let rung_before = run_log::failures_since_last_ok(&pool, &id).await.unwrap();

    let scheduler = Scheduler::start(deps).await.unwrap();
    scheduler
        .trigger(&id, SyncTrigger::Manual, None)
        .await
        .unwrap();
    // The run is inside its transaction, holding the connection the stall was
    // about -- a condition rather than a 200 ms guess (#307).
    await_inside(&held.inside).await;

    // The grace above is an hour, so a run that is waited out rather than
    // stopped fails here.
    tokio::time::timeout(HANG_GUARD, scheduler.shutdown())
        .await
        .expect(
            "the quit waited out its grace: a cancelled run stops at its next \
             await, it is not waited out",
        );

    // And it closed its **own** row on the way out. The next start's
    // `reconcile_abandoned` is the backstop for a process that was killed, not
    // the normal path: a clean quit must not leave the diagnostics view showing
    // a run as still going until the app is launched again.
    let row = &run_log::list(&pool, Some(&id), 1).await.unwrap()[0];
    assert!(
        row.finished_at.is_some(),
        "the cancelled run left its log row open"
    );
    assert_eq!(
        row.outcome,
        Some(knobas_sync::run_log::SyncOutcome::Error),
        "an interrupted run is an error in the diagnostics view, not a gap"
    );
    assert!(
        row.error
            .as_deref()
            .unwrap_or_default()
            .contains("cancelled"),
        "the row should say why it stopped: {:?}",
        row.error
    );
    assert_eq!(
        run_log::reconcile_abandoned(&pool).await.unwrap(),
        0,
        "nothing was left for the reconciler to close"
    );

    // The quit was the reader's act, not the source's fault (#1629, spec
    // #1618 ruling A8): the source is not backed off for it, the ladder's rung
    // does not move, and the health the run never re-witnessed stays. A large
    // first sync quit twice would otherwise be held off 1 and then 2 minutes.
    let source = config::get(&pool, &id).await.unwrap().unwrap();
    assert_eq!(
        source.backoff_until, None,
        "a cancelled run backed the source off"
    );
    assert_eq!(
        run_log::failures_since_last_ok(&pool, &id).await.unwrap(),
        rung_before,
        "a cancelled run counted as a failure"
    );
    assert_eq!(
        source.health.state,
        config::AuthState::Unreachable,
        "a cancelled run says nothing about the far end"
    );

    // The write itself never landed: the run was cancelled inside its
    // transaction, so the rollback is what the store saw.
    let (items,): (i64,) = sqlx::query_as("select count(*) from sync.item where source_id = $1")
        .bind(&id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(items, 0);
    retire(&pool, &ids).await;
}

/// The other half of the same carry-over, and the one worth measuring: a
/// cancelled run must not leave its connection holding the source's advisory
/// lock, or the *next* launch's first run of that source blocks for ever.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_cancelled_run_leaves_the_source_lock_free() {
    let _serial = serially().await;
    let (pool, sched_pool) = pools().await;
    let ids = seed(&pool, 1).await;
    let id = ids[0].clone();
    let (deps, held) = held_deps(sched_pool).await;
    let inside = &held.inside;

    let scheduler = Scheduler::start(deps).await.unwrap();
    scheduler
        .trigger(&id, SyncTrigger::Manual, None)
        .await
        .unwrap();
    // Both waits here are conditions, not clock (#307). A fixed sleep before
    // the shutdown decided by guess whether the run had reached
    // `run_locked`'s `pg_advisory_xact_lock` yet, and on a loaded machine it
    // sometimes had not -- a run cancelled *before* it took the lock leaves
    // the lock free for a reason this test is not about, so the sleep was
    // buying a green that says nothing. `await_inside` puts the run past that
    // statement and inside the adapter, where it demonstrably holds the lock.
    await_inside(inside).await;
    let mut asking = probe(&pool).await;
    assert!(
        !lock_is_free(&mut asking, &id).await,
        "the run must be holding the source's lock when the cancellation \
         arrives, or what follows is about nothing"
    );
    drop(asking);

    scheduler.shutdown().await;

    // And the release is waited for rather than assumed. `shutdown` returns
    // when the run's *task* is done; the lock goes when the server notices the
    // dropped connection, which is a beat later and not one this process can
    // observe. Polling to a deadline covers that beat without paying for it on
    // a quiet machine -- and a lock that is never released still fails, five
    // seconds later, which is what the mutation proof turns on.
    assert!(
        await_lock_free(&pool, &id).await,
        "the cancelled run's connection is still holding the source's lock"
    );
    retire(&pool, &ids).await;
}

/// One pooled connection to ask [`lock_is_free`] down, bounded.
///
/// The wait is on `acquire`, not on the question: `pg_try_advisory_lock`
/// cannot block, but drawing the connection to ask it on can, and a test that
/// hangs on a saturated pool reports nothing at all. The old single-shot form
/// of this assertion had a timeout around the whole query for that reason;
/// this is where it went.
async fn probe(pool: &PgPool) -> sqlx::pool::PoolConnection<sqlx::Postgres> {
    tokio::time::timeout(Duration::from_secs(30), pool.acquire())
        .await
        .expect("a connection to ask about the lock on")
        .unwrap()
}

/// Is `source_id`'s advisory lock free **right now**?
///
/// `pg_try_advisory_lock` is the *non-blocking* form: it answers at once
/// rather than queueing behind whoever holds it, so this cannot hang and a
/// caller can ask it in either direction -- "nobody holds it yet" is as much
/// an answer as "somebody still does".
///
/// Takes the connection rather than the pool because the lock it may acquire
/// is a **session** lock: it belongs to the session that took it, so the
/// unlock has to go down the same connection. Issued on whatever the pool
/// handed out next, the unlock would release nothing and leave the test's own
/// lock sitting on a pooled connection for whoever draws it after.
async fn lock_is_free(conn: &mut sqlx::PgConnection, source_id: &str) -> bool {
    let (free,): (bool,) = sqlx::query_as("select pg_try_advisory_lock(hashtext($1::text))")
        .bind(source_id)
        .fetch_one(&mut *conn)
        .await
        .unwrap();
    if free {
        sqlx::query("select pg_advisory_unlock(hashtext($1::text))")
            .bind(source_id)
            .execute(&mut *conn)
            .await
            .unwrap();
    }
    free
}

/// Wait, to a five-second deadline, for `source_id`'s advisory lock to come
/// free -- one connection for the whole poll, for the reason
/// [`lock_is_free`] gives.
///
/// Returns rather than panicking like its siblings above, and that is the
/// difference between a harness that could not get going and a claim that is
/// false: a lock still held when the deadline runs out is the *subject* of
/// the test that calls this, so the message belongs at that call site.
async fn await_lock_free(pool: &PgPool, source_id: &str) -> bool {
    let mut conn = probe(pool).await;
    for _ in 0..250 {
        if lock_is_free(&mut conn, source_id).await {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    false
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn triggering_after_shutdown_is_refused_rather_than_spawning_into_a_closed_pool() {
    let _serial = serially().await;
    let (pool, sched_pool) = pools().await;
    let ids = seed(&pool, 1).await;
    let id = ids[0].clone();
    let (deps, _) = deps(sched_pool, Duration::from_millis(10)).await;

    let scheduler = Scheduler::start(deps).await.unwrap();
    scheduler.shutdown().await;
    assert!(matches!(
        scheduler.trigger(&id, SyncTrigger::Manual, None).await,
        Err(knobas_sync::scheduler::TriggerError::ShuttingDown)
    ));
    scheduler.shutdown().await; // idempotent
    retire(&pool, &ids).await;
}

/// `sync_all` skips what it must not touch: a disabled source, and one whose
/// credential needs a human (P7 -- retrying a 401 on a timer is how an account
/// gets locked out).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn trigger_all_skips_the_disabled_and_the_ones_needing_a_human() {
    let _serial = serially().await;
    let (pool, sched_pool) = pools().await;
    let ids = seed(&pool, 3).await;
    let (runnable, disabled, rejected) = (&ids[0], &ids[1], &ids[2]);

    config::patch(
        &pool,
        disabled,
        &config::PatchConfig {
            enabled: Some(false),
            ..config::PatchConfig::default()
        },
    )
    .await
    .unwrap();
    config::set_health(
        &pool,
        rejected,
        knobas_sync::config::AuthState::Unauthorized,
        Some("401"),
        None,
    )
    .await
    .unwrap();

    let (deps, _) = deps(sched_pool, Duration::from_millis(20)).await;
    let scheduler = Scheduler::start(deps).await.unwrap();
    let started = scheduler.trigger_all().await.unwrap();
    for run_id in &started {
        await_finish(&pool, *run_id).await;
    }
    scheduler.shutdown().await;

    // Other tests' sources may be in the same database, so the assertion is
    // about *these three* rather than about the count.
    for (id, should_run) in [(runnable, true), (disabled, false), (rejected, false)] {
        let runs = run_log::list(&pool, Some(id), 10).await.unwrap();
        assert_eq!(
            !runs.is_empty(),
            should_run,
            "{id}: expected run={should_run}, got {} rows",
            runs.len()
        );
    }
    assert!(!started.is_empty());
    retire(&pool, &ids).await;
}

/// Wait until a source has run at least once and none of its runs is open.
///
/// The wait the scheduler tests used to spell as "long enough for every run
/// to have finished" (#307, #412): by source rather than by run id, because
/// the runs the ticker starts on its own are the ones a caller never got an
/// id for. Five seconds is the deadline every other wait in this file
/// allows, for the same reason -- a loaded machine, not a measurement.
async fn await_source_idle(pool: &PgPool, source_id: &str) {
    let deadline = tokio::time::Instant::now() + HANG_GUARD;
    while tokio::time::Instant::now() < deadline {
        let runs = run_log::list(pool, Some(source_id), 10).await.unwrap();
        if !runs.is_empty() && runs.iter().all(|r| r.finished_at.is_some()) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("{source_id} still has a run open after {HANG_GUARD:?}");
}

/// Wait for one run's log row to be finished. Polls rather than sleeping a
/// fixed span: the row is written by the spawned task, and a fixed sleep is
/// either a flake or slow. Note what this does *not* promise -- see the two
/// meanings of "over" on the test above.
///
/// The run is read by its id, not looked for among the log's newest rows:
/// `trigger_all` starts a run for every enabled source in the database, other
/// tests' too, so more than a page of newer runs can push this one out of a
/// "newest 50" while it finishes. And the wait is [`HANG_GUARD`], a deadline
/// against a hang: five seconds was a span, and `trigger_all`'s runs queue
/// for [`knobas_sync::scheduler::SYNC_CONCURRENCY`] permits behind every
/// other source's (the final suite, 2026-11-22: "run 58 never finished" at
/// load 22 on the WSL box).
async fn await_finish(pool: &PgPool, run_id: i64) {
    let deadline = tokio::time::Instant::now() + HANG_GUARD;
    while tokio::time::Instant::now() < deadline {
        let run = run_log::get(pool, run_id).await.unwrap();
        if run.is_some_and(|r| r.finished_at.is_some()) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("run {run_id} never finished within {HANG_GUARD:?}");
}

// -- ADR-0005: a run id always comes with an ending ---------------------------

// -- #358: a sync after a write waits for a run that could have seen it -----

/// **A sync after a write is not satisfied by a run that was already going.**
///
/// The dedupe the test above is about -- a second caller handed the run in
/// flight -- is right for *Sync now* and wrong for the caller
/// `sync_after_write` serves:
/// one that has just written something and is about to look for it. A run that
/// began before the write cannot carry it, however faithfully its ending is
/// delivered. That is the start-work link step's flake (#358): the branch
/// write's own refresh was still going when the flow, having since opened a
/// pull request, asked for a sync and looked.
///
/// The run this ends up waiting on must therefore have **started after the
/// stale one finished**, which is the only reading under which it could have
/// seen a write made before the call.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_sync_after_a_write_waits_for_a_run_that_began_after_it_asked() {
    let _serial = serially().await;
    let (pool, sched_pool) = pools().await;
    let ids = seed_quiet(&pool, 1).await;
    let id = ids[0].clone();
    let (deps, held) = held_deps(sched_pool).await;
    let scheduler = Scheduler::start(deps).await.unwrap();

    // The run `write_queue::after_landing` leaves behind after every write that lands.
    // It is going before the caller below writes the thing it will look for,
    // and it stays going, held at the door, until that caller has joined it
    // (#1927). Before, a 600 ms dwell and a 100 ms margin stood for that, and
    // a load that saw the dwell out first left `sync_after_write` starting
    // the one run itself: every assertion below still passed, and the join
    // this test is about never happened.
    let stale = scheduler
        .trigger(&id, SyncTrigger::Manual, None)
        .await
        .unwrap();
    await_inside_count(&held.inside, 1).await;
    let asked = tokio::spawn({
        let scheduler = scheduler.clone();
        let id = id.clone();
        async move { scheduler.sync_after_write(&id).await }
    });
    // Its sink is enrolled in the stale run: the trigger above enrolled none.
    await_watching(&scheduler, &id, 1).await;
    held.door.open();

    let waited_on = tokio::time::timeout(Duration::from_secs(30), asked)
        .await
        .expect("the sync after the write answers once its run ends")
        .unwrap()
        .unwrap()
        .expect("a scheduled source runs after a write");
    scheduler.shutdown().await;

    assert_ne!(
        waited_on, stale,
        "it settled for the run that was already going, whose ending says \
         nothing about a write made after it started"
    );
    let stale_row = run_log::get(&pool, stale).await.unwrap().expect("the run");
    let waited_row = run_log::get(&pool, waited_on)
        .await
        .unwrap()
        .expect("the run");
    assert!(
        waited_row.started_at >= stale_row.finished_at.expect("the stale run ended"),
        "the run it waited on overlapped the stale one, so it is not one \
         that could have seen a write made after the call: {stale_row:?} \
         then {waited_row:?}"
    );
    // **Two, and not more.** The bound is the whole of story 11's side of this:
    // a step that gives up after one effective sync stays distinguishable from
    // one that spins, and an implementation that looped until it liked what it
    // saw would pass every assertion above. Asserted as a count rather than as
    // `finished_at.is_some()` on the run it named, which would witness nothing
    // -- `shutdown` settles a cancelled run too, so that field is set whether
    // this waited or not.
    let runs = run_log::list(&pool, Some(&id), 10).await.unwrap();
    assert_eq!(
        runs.len(),
        2,
        "one run waited out and one asked for is the whole budget: {runs:?}"
    );
    retire(&pool, &ids).await;
}

/// **…and it costs one run when there was nothing to wait out.**
///
/// The pair to the test above, and the reason the fix is not "always sync
/// twice": the ordinary write-then-read is one caller, one run. A call that
/// waited twice unconditionally would double the latency of every start-work
/// link step and every protocol publish (#289) to buy a case that had not
/// happened.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_sync_after_a_write_with_nothing_in_flight_starts_one_run_and_no_more() {
    let _serial = serially().await;
    let (pool, sched_pool) = pools().await;
    let ids = seed_quiet(&pool, 1).await;
    let id = ids[0].clone();
    let (deps, _) = deps(sched_pool, Duration::from_millis(100)).await;
    let scheduler = Scheduler::start(deps).await.unwrap();

    let waited_on = scheduler
        .sync_after_write(&id)
        .await
        .unwrap()
        .expect("a scheduled source runs after a write");

    scheduler.shutdown().await;

    let runs = run_log::list(&pool, Some(&id), 10).await.unwrap();
    assert_eq!(
        runs.len(),
        1,
        "one caller, one sync -- it started a second run nobody asked \
         for: {runs:?}"
    );
    assert_eq!(runs[0].id, waited_on, "and it is the one it named");
    retire(&pool, &ids).await;
}

// -- #3127: a run that is over takes nobody in --------------------------------

/// Holds whoever tells the first `sync:state` that `when` picks, by not
/// returning: a gap of milliseconds stays open for as long as a test needs it.
struct HoldsAt {
    when: Box<dyn Fn(&SourceSyncStatus) -> bool + Send + Sync>,
    inside: tokio::sync::Semaphore,
    let_go: std::sync::Mutex<Option<std::sync::mpsc::Receiver<()>>>,
}

impl HoldsAt {
    /// Holds the first run that ends inside its own ending: after its row is
    /// closed, and before its source is let go (3 to 64 ms by itself).
    fn the_ending() -> (Arc<Self>, std::sync::mpsc::Sender<()>) {
        Self::holding(|s| !s.running)
    }

    /// Holds the trigger that starts a run of `source`, after the run's row is
    /// opened: where the ticker started it, the ticker, with the rest of what
    /// it found due still in its hands.
    fn the_start_of(source: &str) -> (Arc<Self>, std::sync::mpsc::Sender<()>) {
        let source = source.to_owned();
        Self::holding(move |s| s.running && s.source_id == source)
    }

    /// The listener, and what lets the one it holds go.
    fn holding(
        when: impl Fn(&SourceSyncStatus) -> bool + Send + Sync + 'static,
    ) -> (Arc<Self>, std::sync::mpsc::Sender<()>) {
        let (go, let_go) = std::sync::mpsc::channel();
        let held = Self {
            when: Box::new(when),
            inside: tokio::sync::Semaphore::new(0),
            let_go: std::sync::Mutex::new(Some(let_go)),
        };
        (Arc::new(held), go)
    }

    /// Wait until a run is held.
    async fn a_run_is_held(&self) {
        tokio::time::timeout(HANG_GUARD, self.inside.acquire())
            .await
            .expect("a run gets to where it is held")
            .expect("never closed")
            .forget();
    }
}

impl SyncEvents for HoldsAt {
    fn sync_state(&self, s: SourceSyncStatus) {
        if !(self.when)(&s) {
            return;
        }
        let held = self.let_go.lock().unwrap().take();
        if let Some(let_go) = held {
            self.inside.add_permits(1);
            // Given up to another thread first: this may be the worker that
            // drives the runtime's I/O and timers, and blocking it as it is
            // stops every query of the test until the hold runs out.
            tokio::task::block_in_place(|| {
                let_go
                    .recv_timeout(4 * HANG_GUARD)
                    .expect("the test lets the run go before the guard")
            });
        }
    }
    fn source_health(&self, _h: knobas_sync::config::CredentialHealth) {}
    fn activity_new(&self, _r: knobas_core::activity::ActivityRow) {}
}

/// One source whose run is held in its ending, and the scheduler it runs on.
struct BeingClosed {
    pool: PgPool,
    id: String,
    scheduler: Scheduler,
    held: Held,
    /// The run that is being closed. Nobody is enrolled in it.
    over: i64,
    let_go: std::sync::mpsc::Sender<()>,
    /// Last, so a test that fails drops its scheduler before the next one
    /// starts.
    _serial: tokio::sync::MutexGuard<'static, ()>,
}

/// Start a run with `trigger`, and come back once its row is closed and its
/// source is not let go yet.
async fn a_run_being_closed(trigger: SyncTrigger) -> BeingClosed {
    let serial = serially().await;
    let (pool, sched_pool) = pools().await;
    let id = seed_quiet(&pool, 1).await.remove(0);
    let (mut deps, held) = held_deps(sched_pool).await;
    let (ending, let_go) = HoldsAt::the_ending();
    deps.events = Arc::clone(&ending) as Arc<dyn SyncEvents>;
    let scheduler = Scheduler::start(deps).await.unwrap();
    // This run and no other passes the adapter's door.
    held.door.admit(1);
    let over = scheduler.trigger(&id, trigger, None).await.unwrap();
    ending.a_run_is_held().await;
    let row = run_log::get(&pool, over).await.unwrap().expect("the run");
    assert!(
        row.finished_at.is_some(),
        "held after its row is closed: {row:?}"
    );
    BeingClosed {
        pool,
        id,
        scheduler,
        held,
        over,
        let_go,
        _serial: serial,
    }
}

type Asked = tokio::task::JoinHandle<Result<i64, TriggerError>>;

impl BeingClosed {
    /// Ask for a run the way a command does, without waiting for the answer.
    fn ask(&self, trigger: SyncTrigger, heard: Option<&Arc<Heard>>) -> Asked {
        let (scheduler, id) = (self.scheduler.clone(), self.id.clone());
        let sink = heard.map(Heard::sink);
        tokio::spawn(async move { scheduler.trigger(&id, trigger, sink).await })
    }

    /// Let the run that is being closed come to its end.
    fn let_go(&self) {
        self.let_go.send(()).expect("the run is still held");
    }

    async fn runs(&self) -> Vec<run_log::SyncRunRow> {
        run_log::list(&self.pool, Some(&self.id), 10).await.unwrap()
    }

    async fn done(self) {
        self.held.door.open();
        self.scheduler.shutdown().await;
        retire(&self.pool, &[self.id]).await;
    }
}

/// The answer to an [`ask`](BeingClosed::ask), or a failure in place of a hang.
async fn answer(asked: Asked) -> Result<i64, TriggerError> {
    tokio::time::timeout(HANG_GUARD, asked)
        .await
        .expect("the trigger answers")
        .unwrap()
}

/// **A sync asked for while a run is being closed gets a run of its own**
/// (#3127). The run before has read the source already, so being handed its id
/// means that nothing is read: *Sync now* did nothing, and the removals a
/// reader accepted were not carried out.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_sync_asked_for_while_a_run_is_closed_gets_a_run_of_its_own() {
    let t = a_run_being_closed(SyncTrigger::Manual).await;
    let heard = Heard::new();
    let asked = t.ask(SyncTrigger::Manual, Some(&heard));
    // It found the run that is being closed, whatever it makes of it, and no
    // second run was started beside that one.
    await_watching(&t.scheduler, &t.id, 1).await;
    assert_eq!(t.runs().await.len(), 1, "{:?}", t.runs().await);
    t.let_go();
    let own = answer(asked).await.unwrap();
    assert_ne!(
        own, t.over,
        "it was handed the run that had read the source before it asked"
    );
    // The id comes with that run's ending (ADR-0005), nothing of the run
    // before is heard, and the run began after that one was over.
    t.held.door.open();
    await_ending(&heard).await;
    let all = heard.all();
    assert!(all.iter().all(|told| told.run_id == own), "{all:?}");
    let runs = t.runs().await;
    assert_eq!(runs.len(), 2, "one run each, and no more: {runs:?}");
    let row = |id| runs.iter().find(|r| r.id == id).unwrap();
    assert!(
        row(own).started_at >= row(t.over).finished_at.unwrap(),
        "{runs:?}"
    );
    t.done().await;
}

/// **Two presses while a run is being closed share one run**: the double-click
/// ADR-0005 answers with one run stays one.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_presses_while_a_run_is_being_closed_share_one_run() {
    let t = a_run_being_closed(SyncTrigger::Manual).await;
    let first = t.ask(SyncTrigger::Manual, None);
    let second = t.ask(SyncTrigger::Manual, None);
    await_watching(&t.scheduler, &t.id, 2).await;
    t.let_go();
    // The run they get stays at the adapter's door, so it can't be over before
    // the slower of the two looks again.
    let (first, second) = (answer(first).await.unwrap(), answer(second).await.unwrap());
    assert_ne!(first, t.over);
    assert_eq!(first, second, "each started a run");
    let runs = t.runs().await;
    assert_eq!(runs.len(), 2, "{runs:?}");
    t.done().await;
}

/// **Two writes that ask for a sync while a run is being closed share one run
/// too.** It began after both asked, so neither may take it for one that
/// could have missed its write and ask for another, which reads the source
/// over the network once more.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_syncs_after_a_write_while_a_run_is_being_closed_share_one_run() {
    let t = a_run_being_closed(SyncTrigger::Schedule).await;
    let after_a_write = || -> Asked {
        let (scheduler, id) = (t.scheduler.clone(), t.id.clone());
        tokio::spawn(async move {
            let run = scheduler.sync_after_write(&id).await?;
            Ok(run.expect("a scheduled source runs after a write"))
        })
    };
    let (first, second) = (after_a_write(), after_a_write());
    await_watching(&t.scheduler, &t.id, 2).await;
    t.let_go();
    // Both are in the run that follows before it may end.
    await_inside(&t.held.inside).await;
    await_watching(&t.scheduler, &t.id, 2).await;
    t.held.door.open();
    let (first, second) = (answer(first).await.unwrap(), answer(second).await.unwrap());
    assert_ne!(first, t.over);
    assert_eq!(first, second);
    let runs = t.runs().await;
    assert_eq!(runs.len(), 2, "a run nobody needed: {runs:?}");
    t.done().await;
}

/// **A backfill pressed while a run is being closed is a backfill**, in the log
/// and so in what it reads.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_backfill_pressed_while_a_run_is_being_closed_is_logged_as_one() {
    let t = a_run_being_closed(SyncTrigger::Manual).await;
    let asked = tokio::spawn({
        let (scheduler, id) = (t.scheduler.clone(), t.id.clone());
        async move { scheduler.backfill(&id).await }
    });
    await_watching(&t.scheduler, &t.id, 1).await;
    t.let_go();
    let own = answer(asked).await.unwrap();
    assert_ne!(own, t.over, "nothing was read again");
    let row = run_log::get(&t.pool, own).await.unwrap().expect("the run");
    assert_eq!(row.trigger, SyncTrigger::Backfill, "{row:?}");
    t.done().await;
}

/// One source whose runs stay inside the adapter until the test lets them
/// through, and the scheduler they run on.
struct Reading {
    pool: PgPool,
    id: String,
    scheduler: Scheduler,
    held: Held,
    /// Last, as in [`BeingClosed`].
    _serial: tokio::sync::MutexGuard<'static, ()>,
}

impl Reading {
    async fn idle() -> Reading {
        let serial = serially().await;
        let (pool, sched_pool) = pools().await;
        let id = seed_quiet(&pool, 1).await.remove(0);
        let (mut deps, held) = held_deps(sched_pool).await;
        deps.timing.shutdown_grace = PATIENT_GRACE;
        let scheduler = Scheduler::start(deps).await.unwrap();
        Reading {
            pool,
            id,
            scheduler,
            held,
            _serial: serial,
        }
    }

    async fn runs(&self) -> Vec<run_log::SyncRunRow> {
        run_log::list(&self.pool, Some(&self.id), 10).await.unwrap()
    }

    async fn done(self) {
        self.held.door.open();
        self.scheduler.shutdown().await;
        retire(&self.pool, &[self.id]).await;
    }
}

/// **A backfill is not joined to a sync that is reading** (#3135): that sync
/// reads what changed and nothing again, and answering with its id tells the
/// reader that everything is. Refused, it starts nothing and leaves the sync
/// alone, and once that is over the same press starts a backfill.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_backfill_pressed_while_a_sync_reads_is_refused_and_starts_nothing() {
    let t = Reading::idle().await;
    for trigger in [SyncTrigger::Manual, SyncTrigger::Schedule] {
        let heard = Heard::new();
        let sync = t.scheduler.trigger(&t.id, trigger, Some(heard.sink()));
        let sync = sync.await.unwrap();
        await_inside(&t.held.inside).await;
        let before = t.runs().await.len();
        let refused = t.scheduler.backfill(&t.id).await;
        assert!(
            matches!(refused, Err(TriggerError::RunInFlight)),
            "{trigger:?}, run {sync}: {refused:?}"
        );
        assert_eq!(t.runs().await.len(), before, "{:?}", t.runs().await);
        t.held.door.admit(1);
        let ending = await_ending(&heard).await;
        assert_eq!((ending.run_id, ending.phase), (sync, SyncPhase::Finished));
    }
    let own = t.scheduler.backfill(&t.id).await.unwrap();
    let row = run_log::get(&t.pool, own).await.unwrap().expect("the run");
    assert_eq!(row.trigger, SyncTrigger::Backfill, "{row:?}");
    t.done().await;
}

/// **A sync asked for while a backfill reads is joined to it.** A second
/// *Backfill* is the double-click that must not start two full re-reads, and a
/// *Sync now* asks for nothing a backfill doesn't read. An accept is not a
/// sync: `an_accept_pressed_while_a_sync_reads_is_refused_and_stores_nothing`.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_sync_asked_for_while_a_backfill_reads_is_joined_to_it() {
    let t = Reading::idle().await;
    let backfill = t.scheduler.backfill(&t.id).await.unwrap();
    await_inside(&t.held.inside).await;
    let again = t.scheduler.backfill(&t.id).await;
    assert!(matches!(again, Ok(id) if id == backfill), "{again:?}");
    for trigger in [SyncTrigger::Manual, SyncTrigger::Schedule] {
        let joined = t.scheduler.trigger(&t.id, trigger, None).await;
        assert!(
            matches!(joined, Ok(id) if id == backfill),
            "{trigger:?}: {joined:?}"
        );
    }
    assert_eq!(t.runs().await.len(), 1, "{:?}", t.runs().await);
    t.done().await;
}

/// A run told to stand aside for a landed write and held there: it commits
/// nothing, and has no verdict yet. Answers its id, and what lets it go.
async fn a_run_standing_aside(t: &Reading) -> (i64, std::sync::mpsc::Sender<()>) {
    // A run stands aside only where the source has a position and has synced.
    let heard = Heard::new();
    t.held.door.admit(1);
    t.scheduler
        .trigger(&t.id, SyncTrigger::Manual, Some(heard.sink()))
        .await
        .unwrap();
    await_ending(&heard).await;
    let aside = t
        .scheduler
        .trigger(&t.id, SyncTrigger::Schedule, None)
        .await
        .unwrap();
    await_inside(&t.held.inside).await;
    let let_go = t.held.door.hold_the_next_cut_short();
    assert!(
        t.scheduler
            .stand_aside(&t.id, run_log::LandedWrite::Direct)
            .await,
        "the run stands aside"
    );
    t.held.door.a_run_is_cut_short().await;
    let row = run_log::get(&t.pool, aside).await.unwrap().expect("a run");
    assert!(row.finished_at.is_none(), "it has no verdict yet: {row:?}");
    (aside, let_go)
}

/// Wait until `asked` presses wait for the run in flight, or one of them was
/// answered without waiting.
async fn await_waiting<T>(t: &Reading, asked: &[&tokio::task::JoinHandle<T>]) {
    let deadline = tokio::time::Instant::now() + HANG_GUARD;
    while t.scheduler.watching(&t.id).await < asked.len()
        && !asked.iter().any(|asked| asked.is_finished())
        && tokio::time::Instant::now() < deadline
    {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(
        !asked.iter().any(|asked| asked.is_finished()),
        "answered while the run that stands aside is still going"
    );
    assert_eq!(t.scheduler.watching(&t.id).await, asked.len());
}

/// Press *Backfill* while the run `aside` stands aside, and see that the press
/// gets a backfill that began after that run.
async fn a_backfill_waits_it_out(t: &Reading, aside: i64, let_go: std::sync::mpsc::Sender<()>) {
    let pressed = tokio::spawn({
        let (scheduler, id) = (t.scheduler.clone(), t.id.clone());
        async move { scheduler.backfill(&id).await }
    });
    await_waiting(t, &[&pressed]).await;
    assert_eq!(t.runs().await.len(), 2, "{:?}", t.runs().await);
    let_go.send(()).expect("the run is still held");
    let own = answer(pressed).await.unwrap();
    assert_ne!(own, aside);
    let row = run_log::get(&t.pool, own).await.unwrap().expect("the run");
    assert_eq!(row.trigger, SyncTrigger::Backfill, "{row:?}");
    let row = run_log::get(&t.pool, aside).await.unwrap().expect("a run");
    assert!(
        row.finished_at.is_some() && row.error.is_some(),
        "stopped, not read to its end: {row:?}"
    );
}

/// **A backfill pressed while a run stands aside gets a run of its own**
/// (#3135). That run was told to stop for a landed write's item, so it commits
/// nothing, and the sync that follows the write is an ordinary one.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_backfill_pressed_while_a_run_stands_aside_gets_a_run_of_its_own() {
    let t = Reading::idle().await;
    let (aside, let_go) = a_run_standing_aside(&t).await;
    a_backfill_waits_it_out(&t, aside, let_go).await;
    t.done().await;
}

/// **Whoever joins a run that stands aside does not make it go on**: taking
/// its leave away came too late, and the next press still knows it stopped.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_run_that_stands_aside_is_still_known_to_once_somebody_joined_it() {
    let t = Reading::idle().await;
    let (aside, let_go) = a_run_standing_aside(&t).await;
    // The ticker's trigger for a source no run of which has finished.
    let joined = t.scheduler.trigger(&t.id, SyncTrigger::FirstRun, None);
    assert_eq!(joined.await.unwrap(), aside);
    a_backfill_waits_it_out(&t, aside, let_go).await;
    t.done().await;
}

/// **A sync asked for while a run stands aside gets a run of its own** too:
/// joined, *Sync now* ends with the stopped run and has read nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_sync_now_pressed_while_a_run_stands_aside_gets_a_run_of_its_own() {
    let t = Reading::idle().await;
    let (aside, let_go) = a_run_standing_aside(&t).await;
    let heard = Heard::new();
    let asked = tokio::spawn({
        let (scheduler, id, sink) = (t.scheduler.clone(), t.id.clone(), heard.sink());
        async move {
            scheduler
                .trigger(&id, SyncTrigger::Manual, Some(sink))
                .await
        }
    });
    await_waiting(&t, &[&asked]).await;
    let_go.send(()).expect("the run is still held");
    let own = answer(asked).await.unwrap();
    assert_ne!(own, aside);
    t.held.door.open();
    await_ending(&heard).await;
    let all = heard.all();
    assert!(all.iter().all(|told| told.run_id == own), "{all:?}");
    let runs = t.runs().await;
    assert_eq!(runs.len(), 3, "{runs:?}");
    assert_eq!(runs[0].trigger, SyncTrigger::Manual, "{runs:?}");
    t.done().await;
}

/// **The ticker is answered with the run that stands aside, and starts
/// nothing**: whoever stopped the run asks for the next one.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_tick_while_a_run_stands_aside_starts_nothing() {
    let t = Reading::idle().await;
    let (aside, let_go) = a_run_standing_aside(&t).await;
    let tick = tokio::spawn({
        let (scheduler, id) = (t.scheduler.clone(), t.id.clone());
        async move { scheduler.trigger(&id, SyncTrigger::Schedule, None).await }
    });
    assert_eq!(answer(tick).await.unwrap(), aside);
    assert_eq!(t.runs().await.len(), 2, "{:?}", t.runs().await);
    let_go.send(()).expect("the run is still held");
    t.done().await;
}

/// **A backfill never shares a run with a sync that waited beside it, unless
/// the run is a backfill.** Whichever of the two starts first decides: the sync
/// joins a backfill, and the backfill is refused while a sync reads.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_backfill_and_a_sync_that_waited_together_never_share_a_sync() {
    let t = Reading::idle().await;
    let (aside, let_go) = a_run_standing_aside(&t).await;
    let ask = |trigger| -> Asked {
        let (scheduler, id) = (t.scheduler.clone(), t.id.clone());
        tokio::spawn(async move { scheduler.trigger(&id, trigger, None).await })
    };
    let (sync, backfill) = (ask(SyncTrigger::Manual), ask(SyncTrigger::Backfill));
    await_waiting(&t, &[&sync, &backfill]).await;
    let_go.send(()).expect("the run is still held");
    let (sync, backfill) = (answer(sync).await.unwrap(), answer(backfill).await);
    assert_ne!(sync, aside);
    let runs = t.runs().await;
    assert_eq!(runs.len(), 3, "one run for the two of them: {runs:?}");
    assert_eq!(runs[0].id, sync, "{runs:?}");
    match backfill {
        Ok(id) => assert_eq!((id, runs[0].trigger), (sync, SyncTrigger::Backfill)),
        Err(TriggerError::RunInFlight) => assert_eq!(runs[0].trigger, SyncTrigger::Manual),
        Err(error) => panic!("{error}"),
    }
    t.done().await;
}

/// **The sync after a write starts one run where it finds one that stands
/// aside**: it began after the write, so no second one is owed.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_sync_after_a_write_while_a_run_stands_aside_starts_one_run() {
    let t = Reading::idle().await;
    let (aside, let_go) = a_run_standing_aside(&t).await;
    let asked = tokio::spawn({
        let (scheduler, id) = (t.scheduler.clone(), t.id.clone());
        async move { scheduler.sync_after_write(&id).await }
    });
    await_waiting(&t, &[&asked]).await;
    t.held.door.open();
    let_go.send(()).expect("the run is still held");
    let own = tokio::time::timeout(HANG_GUARD, asked)
        .await
        .expect("the run after the write ends")
        .unwrap();
    assert_ne!(own.unwrap(), Some(aside));
    assert_eq!(t.runs().await.len(), 3, "{:?}", t.runs().await);
    t.done().await;
}

/// **The ticker does not wait, and starts nothing.** A source stays due until
/// its run's row is closed, so the ticker finds runs that are being closed all
/// the time; waiting like a press, it would sync such a source twice in a row.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_tick_while_a_run_is_being_closed_starts_nothing() {
    let t = a_run_being_closed(SyncTrigger::Schedule).await;
    assert!(
        !t.scheduler.may_stand_aside(&t.id).await,
        "a run with its verdict has nothing left to stop"
    );
    // Answered while the run is still held: the ticker's two spellings.
    for trigger in [SyncTrigger::Schedule, SyncTrigger::FirstRun] {
        let handed = answer(t.ask(trigger, None)).await.unwrap();
        assert_eq!(handed, t.over, "{trigger:?}");
    }
    t.let_go();
    let runs = t.runs().await;
    assert_eq!(runs.len(), 1, "{runs:?}");
    t.done().await;
}

/// **Whoever asks about the first sync while it is being closed is told how it
/// ended, once**: that run is the answer (ADR-0005). Asked a second time it is
/// a *Retry*, which wants work and gets a run of its own.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_first_sync_asked_about_while_it_is_being_closed_is_told_its_ending_once() {
    let t = a_run_being_closed(SyncTrigger::FirstRun).await;
    let (wizard, retry) = (Heard::new(), Heard::new());
    // Answered while the run is still held.
    let handed = answer(t.ask(SyncTrigger::FirstRun, Some(&wizard))).await;
    assert_eq!(handed.unwrap(), t.over);
    let asked = t.ask(SyncTrigger::FirstRun, Some(&retry));
    await_watching(&t.scheduler, &t.id, 2).await;
    t.let_go();
    assert_eq!(await_ending(&wizard).await.run_id, t.over);
    let own = answer(asked).await.unwrap();
    assert_ne!(own, t.over, "the retry was handed the run it retries");
    t.done().await;
}

/// **A quit does not wait for a press that waits**, and the press opens no row
/// nothing would close (#1633).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_quit_while_a_press_waits_refuses_it_and_opens_no_row() {
    let t = a_run_being_closed(SyncTrigger::Manual).await;
    let asked = t.ask(SyncTrigger::Manual, None);
    await_watching(&t.scheduler, &t.id, 1).await;
    let quit = tokio::spawn({
        let scheduler = t.scheduler.clone();
        async move { scheduler.shutdown().await }
    });
    // Refused while the run is still held.
    let refused = answer(asked).await;
    assert!(
        matches!(refused, Err(TriggerError::ShuttingDown)),
        "{refused:?}"
    );
    t.let_go();
    tokio::time::timeout(HANG_GUARD, quit)
        .await
        .expect("the quit returns")
        .unwrap();
    let runs = t.runs().await;
    assert_eq!(runs.len(), 1, "{runs:?}");
    retire(&t.pool, std::slice::from_ref(&t.id)).await;
}

/// **A source deleted while a press waits is gone for that press**: it looks
/// the source up again, and starts nothing under its id.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_source_deleted_while_a_press_waits_is_unknown_to_it() {
    let t = a_run_being_closed(SyncTrigger::Manual).await;
    let asked = t.ask(SyncTrigger::Manual, None);
    await_watching(&t.scheduler, &t.id, 1).await;
    config::delete(&t.pool, &t.id, false).await.unwrap();
    t.scheduler.forget_source(&t.id, Purge::Keep).await;
    t.let_go();
    let refused = answer(asked).await;
    assert!(
        matches!(&refused, Err(TriggerError::UnknownSource(id)) if *id == t.id),
        "{refused:?}"
    );
    let runs = t.runs().await;
    assert_eq!(runs.len(), 1, "{runs:?}");
    t.done().await;
}

/// **The run of a deleted source, as it ends, says nothing about the run of the
/// source added again under its id**: a press joins that one, which is still
/// reading, and is answered at once.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_deleted_sources_run_ending_leaves_the_new_sources_run_to_be_joined() {
    let _serial = serially().await;
    let (pool, sched_pool) = pools().await;
    let ids = seed_quiet(&pool, 1).await;
    let id = ids[0].clone();
    let (deps, held) = held_deps(sched_pool).await;
    let scheduler = Scheduler::start(deps).await.unwrap();
    let press = |heard: &Arc<Heard>| {
        let (scheduler, id, sink) = (scheduler.clone(), id.clone(), heard.sink());
        answer(tokio::spawn(async move {
            scheduler
                .trigger(&id, SyncTrigger::Manual, Some(sink))
                .await
        }))
    };

    let (old, new, joined) = (Heard::new(), Heard::new(), Heard::new());
    let old_run = press(&old).await.unwrap();
    await_inside(&held.inside).await;
    config::delete(&pool, &id, false).await.unwrap();
    scheduler.forget_source(&id, Purge::Keep).await;
    re_add(&pool, &id).await;
    // It waits for the source's lock, which the old run holds.
    let new_run = press(&new).await.unwrap();
    assert_ne!(new_run, old_run);
    // The old run ends, the new one stays at the adapter's door.
    held.door.admit(1);
    assert_eq!(await_ending(&old).await.run_id, old_run);
    assert_eq!(press(&joined).await.unwrap(), new_run);

    held.door.open();
    await_ending(&joined).await;
    scheduler.shutdown().await;
    let runs = run_log::list(&pool, Some(&id), 10).await.unwrap();
    assert_eq!(runs.len(), 2, "{runs:?}");
    retire(&pool, &ids).await;
}

// -- #3137: an accept is one run's, and a backfill waits for a hold -----------

/// Keep a hold on `id` as a run that was held back leaves one, accepted or not.
async fn keep_a_hold(pool: &PgPool, id: &str, accepted: bool) {
    sqlx::query(
        "update knobas.source_config
            set auth_state = 'unauthorized',
                tombstone_hold = jsonb_build_object(
                    'kind', 'ticket', 'plural', 'tickets',
                    'tombstones', 15, 'live', 20, 'accepted', $2::boolean)
          where id = $1",
    )
    .bind(id)
    .bind(accepted)
    .execute(pool)
    .await
    .unwrap();
}

/// Press *Accept removal* on a page that shows what [`keep_a_hold`] keeps.
async fn accept(scheduler: &Scheduler, id: &str) -> Result<Accepted, TriggerError> {
    let shown = serde_json::json!({
        "kind": "ticket", "plural": "tickets", "tombstones": 15, "live": 20, "accepted": false,
    });
    let shown = serde_json::from_value(shown).unwrap();
    scheduler.accept_tombstones(id, &shown).await
}

/// [`accept`], where it starts a run. Answers that run.
async fn accept_runs(scheduler: &Scheduler, id: &str) -> i64 {
    match accept(scheduler, id).await {
        Ok(Accepted::Run(run)) => run,
        other => panic!("the accept started no run: {other:?}"),
    }
}

/// What is stored of the source that a refusal must leave as it was.
async fn stored(pool: &PgPool, id: &str) -> (Option<String>, String, Option<serde_json::Value>) {
    sqlx::query_as(
        "select cursor, auth_state, tombstone_hold from knobas.source_config where id = $1",
    )
    .bind(id)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// Every `source:health` a scheduler emitted: whether a hold stood in it, and
/// whether it was accepted.
#[derive(Default)]
struct HealthTold(std::sync::Mutex<Vec<Option<bool>>>);

impl SyncEvents for HealthTold {
    fn sync_state(&self, _s: SourceSyncStatus) {}
    fn source_health(&self, h: knobas_sync::config::CredentialHealth) {
        self.0
            .lock()
            .unwrap()
            .push(h.hold.map(|hold| hold.accepted));
    }
    fn activity_new(&self, _r: knobas_core::activity::ActivityRow) {}
}

/// **A backfill of a held source is refused, and reads nothing**: it could not
/// carry the removal out, and the position it would store is one from which
/// the removal may not be found again.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_backfill_of_a_held_source_is_refused_and_reads_nothing() {
    let t = Reading::idle().await;
    keep_a_hold(&t.pool, &t.id, false).await;
    let before = stored(&t.pool, &t.id).await;
    let refused = t.scheduler.backfill(&t.id).await;
    assert!(
        matches!(refused, Err(TriggerError::HoldStands)),
        "{refused:?}"
    );
    assert!(t.runs().await.is_empty(), "{:?}", t.runs().await);
    assert_eq!(t.held.inside.load(Ordering::SeqCst), 0);
    assert_eq!(stored(&t.pool, &t.id).await, before);
    t.done().await;
}

/// **The accept is the way out of a position the adapter refuses** (#3145):
/// a backfill is refused still, and the accept's one run reads the source from
/// the top, ends well and settles the hold.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_accept_ends_a_hold_on_a_position_the_adapter_refuses() {
    let t = Reading::idle().await;
    t.held.door.open();
    keep_a_hold(&t.pool, &t.id, false).await;
    sqlx::query("update knobas.source_config set cursor = $2 where id = $1")
        .bind(&t.id)
        .bind(GONE)
        .execute(&t.pool)
        .await
        .unwrap();
    let refused = t.scheduler.backfill(&t.id).await;
    assert!(
        matches!(refused, Err(TriggerError::HoldStands)),
        "{refused:?}"
    );
    let run = accept_runs(&t.scheduler, &t.id).await;
    await_finish(&t.pool, run).await;
    let runs = t.runs().await;
    assert_eq!(runs.len(), 1, "{runs:?}");
    assert_eq!(
        (runs[0].id, runs[0].outcome, runs[0].trigger),
        (run, Some(SyncOutcome::Ok), SyncTrigger::Manual),
        "{runs:?}"
    );
    let (cursor, _, hold) = stored(&t.pool, &t.id).await;
    assert_eq!((cursor.as_deref(), hold), (Some(r#"{"v":1,"n":1}"#), None));
    t.done().await;
}

/// **An accept pressed while a run reads is refused, and nothing is stored**:
/// that run can't carry the removal out, and an accept left for later is given
/// to a run the reader knows nothing of. A backfill is no exception.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_accept_pressed_while_a_sync_reads_is_refused_and_stores_nothing() {
    for trigger in [SyncTrigger::Manual, SyncTrigger::Backfill] {
        let t = Reading::idle().await;
        t.scheduler.trigger(&t.id, trigger, None).await.unwrap();
        await_inside(&t.held.inside).await;
        keep_a_hold(&t.pool, &t.id, false).await;
        let before = stored(&t.pool, &t.id).await;
        let refused = accept(&t.scheduler, &t.id).await;
        assert!(
            matches!(refused, Err(TriggerError::RunInFlight)),
            "{trigger:?}: {refused:?}"
        );
        assert_eq!(t.runs().await.len(), 1, "{:?}", t.runs().await);
        assert_eq!(stored(&t.pool, &t.id).await, before, "{trigger:?}");
        t.done().await;
    }
}

/// **The accept's own run takes the second press in**, and a *Sync now*. A
/// *Backfill* is refused while it reads, as while any sync does.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_second_accept_is_joined_to_the_accepts_own_run() {
    let t = Reading::idle().await;
    keep_a_hold(&t.pool, &t.id, false).await;
    let own = accept_runs(&t.scheduler, &t.id).await;
    await_inside(&t.held.inside).await;
    assert_eq!(accept_runs(&t.scheduler, &t.id).await, own);
    let sync = t.scheduler.trigger(&t.id, SyncTrigger::Manual, None).await;
    assert_eq!(sync.unwrap(), own);
    let backfill = t.scheduler.backfill(&t.id).await;
    assert!(
        matches!(backfill, Err(TriggerError::RunInFlight)),
        "{backfill:?}"
    );
    let runs = t.runs().await;
    assert_eq!(runs.len(), 1, "{runs:?}");
    assert_eq!(runs[0].trigger, SyncTrigger::Manual, "{runs:?}");
    t.done().await;
}

/// Nothing is held, so there is nothing to accept and nothing to run. The page
/// that pressed shows a hold, so it is told that there is none.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_accept_where_nothing_is_held_starts_nothing() {
    let _serial = serially().await;
    let (pool, sched_pool) = pools().await;
    let ids = seed_quiet(&pool, 1).await;
    let (mut deps, _held) = held_deps(sched_pool).await;
    let told = Arc::new(HealthTold::default());
    deps.events = Arc::clone(&told) as Arc<dyn SyncEvents>;
    let scheduler = Scheduler::start(deps).await.unwrap();
    let nothing = accept(&scheduler, &ids[0]).await.unwrap();
    assert_eq!(nothing, Accepted::NothingHeld);
    assert_eq!(*told.0.lock().unwrap(), [None]);
    let runs = run_log::list(&pool, Some(&ids[0]), 10).await.unwrap();
    assert!(runs.is_empty(), "{runs:?}");
    scheduler.shutdown().await;
    retire(&pool, &ids).await;
}

/// **An accept is for the removal the reader was shown** (#3137). Where a walk
/// put another one in its place since, of another kind, of more, or with a
/// second kind beside it, nothing is accepted and nothing starts, and the page
/// is told what stands now.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_accept_for_a_hold_that_was_replaced_starts_nothing() {
    let _serial = serially().await;
    let (pool, sched_pool) = pools().await;
    let ids = seed_quiet(&pool, 1).await;
    let (mut deps, _held) = held_deps(sched_pool).await;
    let told = Arc::new(HealthTold::default());
    deps.events = Arc::clone(&told) as Arc<dyn SyncEvents>;
    let scheduler = Scheduler::start(deps).await.unwrap();
    let branches = serde_json::json!([
        { "kind": "branch", "plural": "branches", "tombstones": 12, "live": 15 },
    ]);
    for (kind, tombstones, others) in [
        ("branch", 40, serde_json::json!([])),
        ("ticket", 40, serde_json::json!([])),
        ("branch", 12, serde_json::json!([])),
        ("ticket", 15, branches),
    ] {
        keep_a_hold(&pool, &ids[0], false).await;
        sqlx::query(
            "update knobas.source_config
                set tombstone_hold = tombstone_hold
                    || jsonb_build_object(
                        'kind', $2::text, 'tombstones', $3::int, 'others', $4::jsonb)
              where id = $1",
        )
        .bind(&ids[0])
        .bind(kind)
        .bind(tombstones)
        .bind(&others)
        .execute(&pool)
        .await
        .unwrap();
        let before = stored(&pool, &ids[0]).await;
        let answer = accept(&scheduler, &ids[0]).await.unwrap();
        assert_eq!(answer, Accepted::Another, "{kind} {tombstones} {others}");
        assert_eq!(stored(&pool, &ids[0]).await, before);
        let told = std::mem::take(&mut *told.0.lock().unwrap());
        assert_eq!(told, [Some(false)], "{kind} {tombstones} {others}");
    }
    let runs = run_log::list(&pool, Some(&ids[0]), 10).await.unwrap();
    assert!(runs.is_empty(), "{runs:?}");
    scheduler.shutdown().await;
    retire(&pool, &ids).await;
}

/// Quit, and wait for the rest of every run's ending however long it takes: the
/// scheduler's grace is [`PATIENT_GRACE`], so none is cut off.
async fn quit(scheduler: &Scheduler) {
    tokio::time::timeout(HANG_GUARD, scheduler.shutdown())
        .await
        .expect("the quit returns");
}

/// **The accept is told before what its run makes of it**: the other way
/// round, a page shows a removal as accepted that is done with.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_accept_is_told_before_what_its_run_makes_of_it() {
    let _serial = serially().await;
    let (pool, sched_pool) = pools().await;
    let ids = seed_quiet(&pool, 1).await;
    keep_a_hold(&pool, &ids[0], false).await;
    let (mut deps, held) = held_deps(sched_pool).await;
    held.door.open();
    deps.timing.shutdown_grace = PATIENT_GRACE;
    let told = Arc::new(HealthTold::default());
    deps.events = Arc::clone(&told) as Arc<dyn SyncEvents>;
    let scheduler = Scheduler::start(deps).await.unwrap();
    let run = accept_runs(&scheduler, &ids[0]).await;
    await_finish(&pool, run).await;
    quit(&scheduler).await;
    assert_eq!(*told.0.lock().unwrap(), [Some(true), None]);
    assert_eq!(
        stored(&pool, &ids[0]).await.2,
        None,
        "the commit settled it"
    );
    retire(&pool, &ids).await;
}

/// **An accept ends with its run where the quit ends that run**: nothing else
/// of the source's health moves then, so the withdrawal can't hang on that.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_accept_whose_run_the_quit_ends_is_withdrawn() {
    let t = Reading::idle().await;
    keep_a_hold(&t.pool, &t.id, false).await;
    let before = stored(&t.pool, &t.id).await;
    let own = accept_runs(&t.scheduler, &t.id).await;
    await_inside(&t.held.inside).await;
    quit(&t.scheduler).await;
    let row = run_log::get(&t.pool, own).await;
    let row = row.unwrap().expect("the run");
    assert!(row.finished_at.is_some(), "ended by the quit: {row:?}");
    assert_eq!(stored(&t.pool, &t.id).await, before);
    retire(&t.pool, std::slice::from_ref(&t.id)).await;
}

/// **Or where the adapter panics**, and the page is told last that the removal
/// waits again.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_accept_whose_run_panics_is_withdrawn() {
    let _serial = serially().await;
    let (pool, sched_pool) = pools().await;
    let ids = seed_quiet(&pool, 1).await;
    keep_a_hold(&pool, &ids[0], false).await;
    let before = stored(&pool, &ids[0]).await;
    let (mut deps, held) = held_deps(sched_pool).await;
    held.door.open();
    deps.timing.shutdown_grace = PATIENT_GRACE;
    deps.registry = Arc::new(SlowRegistry {
        inside: Arc::clone(&held.inside),
        peak: Arc::new(AtomicUsize::new(0)),
        door: None,
        dwell: Duration::ZERO,
        fault: Some(|| panic!("the adapter blew up")),
    });
    let told = Arc::new(HealthTold::default());
    deps.events = Arc::clone(&told) as Arc<dyn SyncEvents>;
    let scheduler = Scheduler::start(deps).await.unwrap();
    let run = accept_runs(&scheduler, &ids[0]).await;
    await_finish(&pool, run).await;
    quit(&scheduler).await;
    assert_eq!(stored(&pool, &ids[0]).await, before);
    let told = told.0.lock().unwrap().clone();
    assert_eq!(told.first(), Some(&Some(true)), "{told:?}");
    assert_eq!(told.last(), Some(&Some(false)), "{told:?}");
    retire(&pool, &ids).await;
}

/// **The end of an accept is told even where nothing is left to withdraw.** Its
/// run was held again, which leaves an unaccepted hold, and no verdict changed
/// that would tell of it. The hold is put there by hand, since this adapter
/// hands no tombstones. The page was told of the accept, so it must hear that
/// it is over.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_accept_whose_hold_was_replaced_is_told_to_be_over() {
    let _serial = serially().await;
    let (pool, sched_pool) = pools().await;
    let ids = seed_quiet(&pool, 1).await;
    keep_a_hold(&pool, &ids[0], false).await;
    let (mut deps, held) = held_deps(sched_pool).await;
    deps.timing.shutdown_grace = PATIENT_GRACE;
    let told = Arc::new(HealthTold::default());
    deps.events = Arc::clone(&told) as Arc<dyn SyncEvents>;
    let scheduler = Scheduler::start(deps).await.unwrap();
    accept_runs(&scheduler, &ids[0]).await;
    await_inside(&held.inside).await;
    keep_a_hold(&pool, &ids[0], false).await;
    quit(&scheduler).await;
    assert_eq!(*told.0.lock().unwrap(), [Some(true), Some(false)]);
    retire(&pool, &ids).await;
}

/// **An accept left by a process that is gone is withdrawn at the start**: no
/// run is in flight then, so it would be given to whatever run comes first.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_accept_left_by_an_earlier_process_is_withdrawn_at_start() {
    let _serial = serially().await;
    let (pool, sched_pool) = pools().await;
    let ids = seed_quiet(&pool, 1).await;
    keep_a_hold(&pool, &ids[0], true).await;
    let (deps, _held) = held_deps(sched_pool).await;
    let scheduler = Scheduler::start(deps).await.unwrap();
    let hold = stored(&pool, &ids[0]).await.2.expect("the hold stands");
    assert_eq!(hold["accepted"], false, "{hold}");
    assert_eq!(hold["tombstones"], 15, "{hold}");
    scheduler.shutdown().await;
    retire(&pool, &ids).await;
}

/// **Accept and Backfill pressed while a run is being closed never share a
/// run**, whichever gets there first: the accept's run starts, an ordinary
/// one, and the backfill is refused, for that run or for the hold.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn accept_and_backfill_pressed_while_a_run_is_being_closed() {
    for accept_first in [true, false] {
        let t = a_run_being_closed(SyncTrigger::Manual).await;
        keep_a_hold(&t.pool, &t.id, false).await;
        let accept = || {
            let (scheduler, id) = (t.scheduler.clone(), t.id.clone());
            tokio::spawn(async move { accept_runs(&scheduler, &id).await })
        };
        let backfill = || {
            let (scheduler, id) = (t.scheduler.clone(), t.id.clone());
            tokio::spawn(async move { scheduler.backfill(&id).await })
        };
        let (accepted, backfilled) = if accept_first {
            let accepted = accept();
            await_watching(&t.scheduler, &t.id, 1).await;
            (accepted, backfill())
        } else {
            let backfilled = backfill();
            await_watching(&t.scheduler, &t.id, 1).await;
            (accept(), backfilled)
        };
        await_watching(&t.scheduler, &t.id, 2).await;
        t.let_go();
        let own = tokio::time::timeout(HANG_GUARD, accepted)
            .await
            .expect("the accept answers")
            .unwrap();
        assert_ne!(own, t.over);
        let refused = answer(backfilled).await;
        assert!(
            matches!(
                refused,
                Err(TriggerError::RunInFlight | TriggerError::HoldStands)
            ),
            "{refused:?}"
        );
        let runs = t.runs().await;
        assert_eq!(runs.len(), 2, "{runs:?}");
        assert_eq!(
            (runs[0].id, runs[0].trigger),
            (own, SyncTrigger::Manual),
            "{runs:?}"
        );
        // Now that no press is left to race, each refusal has one answer.
        await_inside(&t.held.inside).await;
        let refused = t.scheduler.backfill(&t.id).await;
        assert!(
            matches!(refused, Err(TriggerError::RunInFlight)),
            "{refused:?}"
        );
        t.held.door.open();
        await_finish(&t.pool, own).await;
        let hold = stored(&t.pool, &t.id).await.2;
        assert_eq!(hold, None, "the accept's run settled it");
        t.done().await;
    }
}

/// **A run whose adapter panics is recorded, and its source stops running**
/// (#1638, SYNC-4).
///
/// The guard above closes the watchers, which keeps ADR-0005 for the caller.
/// Before #1638 it did only that: the run's row stayed open and no `sync:state`
/// ending went out, so `status_for` -- which takes the open run per source --
/// said `running: true` with no next time for the rest of the session, however
/// many later runs finished. The guard now records the ending too: the row is
/// finished, one ending is emitted, and the start after this one finds nothing
/// of this run's to reconcile.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_run_whose_adapter_panics_is_recorded_and_stops_running() {
    let _serial = serially().await;
    let (pool, sched_pool) = pools().await;
    let ids = seed_quiet(&pool, 1).await;
    let id = ids[0].clone();

    let events = Arc::new(Recorder::default());
    let connector = knobas_db::test_util::test_connector().await;
    let scheduler = Scheduler::start(SchedulerDeps {
        pool: sched_pool,
        connections: Arc::new(TestConnections(connector)),
        registry: Arc::new(SlowRegistry {
            inside: Arc::new(AtomicUsize::new(0)),
            peak: Arc::new(AtomicUsize::new(0)),
            dwell: Duration::from_millis(10),
            door: None,
            fault: Some(|| panic!("the adapter blew up")),
        }),
        secrets: Arc::new(MemoryStore::new()),
        events: Arc::clone(&events) as Arc<dyn SyncEvents>,
        timing: FAST,
        quit: knobas_sync::scheduler::Quit::default(),
    })
    .await
    .unwrap();

    let watcher = Heard::new();
    let run = scheduler
        .trigger(&id, SyncTrigger::Manual, Some(watcher.sink()))
        .await
        .unwrap();
    let ending = await_ending(&watcher).await;
    assert_eq!(ending.phase, SyncPhase::Failed);
    assert_eq!(ending.run_id, run);

    // Read the moment the caller hears the ending, with no wait in between:
    // the row is written before the watchers are told, as on the ordinary
    // path, so a caller that reacts to the ending reads a finished run.
    let status = knobas_sync::scheduler::status_for(&pool, &id)
        .await
        .unwrap()
        .expect("the source exists");
    assert!(
        !status.running,
        "the panicked run still reads as running: {status:?}"
    );
    assert_eq!(status.run_id, Some(run), "{status:?}");
    assert!(
        status.next_run_at.is_some(),
        "a source whose run ended has a next time: {status:?}"
    );
    let row = run_log::list(&pool, Some(&id), 10)
        .await
        .unwrap()
        .into_iter()
        .find(|r| r.id == run)
        .expect("the run's row");
    assert!(row.finished_at.is_some(), "the row is still open: {row:?}");
    // An error on the ladder like any other: the first rung, in place of the
    // hour `seed_quiet` parked the source behind. Not the cancelled run's
    // untouched backoff -- a panic is the adapter's fault, not the reader's.
    // Counted from the run's end, which the backoff follows by moments.
    let until = status.backoff_until.expect("a failed run backs off");
    let rung = chrono::Duration::from_std(config::backoff_after(1)).unwrap();
    let off = (until - row.finished_at.unwrap() - rung).num_seconds();
    assert!(
        off.abs() <= 10,
        "the panicked run backs off one rung: {status:?}"
    );
    assert_eq!(row.outcome, Some(run_log::SyncOutcome::Error));
    assert_eq!(
        row.error.as_deref(),
        ending.message.as_deref(),
        "the row and the ending say the same thing"
    );

    scheduler.shutdown().await;

    // One ending, not one from the guard and another from somewhere else.
    let endings = events
        .0
        .lock()
        .unwrap()
        .iter()
        .filter(|s| s.run_id == Some(run) && !s.running)
        .count();
    assert_eq!(endings, 1, "the panicked run's sync:state endings");
    // What `reconcile_abandoned` would close at the next start: nothing of
    // this source's. Asked of the source rather than by running the
    // reconciler, which is whole-database and would close other binaries'
    // live runs.
    let open: i64 = sqlx::query_scalar(
        "select count(*) from knobas.sync_run where source_id = $1 and finished_at is null",
    )
    .bind(&id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(open, 0, "a run of this source is left for the next start");
    retire(&pool, &ids).await;
}

// -- #119: the entry's life ends with its source's -----------------------------

/// Add a source back under an id that has just been deleted -- the user action
/// #119 is about, and the one `sync_run`'s deliberate lack of a foreign key
/// makes possible: the deleted source's runs are still in the log, under the
/// same `source_id` the new source now has.
///
/// Disabled from the start, for the reason [`seed_quiet`] disables: no other
/// test's ticker may adopt it.
async fn re_add(pool: &PgPool, id: &str) {
    config::insert(
        pool,
        &InsertConfig {
            id: id.to_owned(),
            adapter_kind: "slow".into(),
            display_name: "Slow, the second".into(),
            base_url: String::new(),
            auth_kind: AuthKind::None,
            config: serde_json::json!({}),
            sync_interval_secs: 60,
            // **Enabled**, and held off the schedule by [`retire`] instead
            // (issue #202). The callers assert on the re-added source's
            // *mirror*, and since migration `0012` a disabled source's items
            // are not in `sync.live_item` at all -- so inserting it disabled
            // would make those assertions test visibility rather than the
            // purge they are about.
            enabled: true,
            sync_by_hand: false,
        },
    )
    .await
    .unwrap();
    retire(pool, std::slice::from_ref(&id.to_owned())).await;
}

/// **A source that is deleted and added again under the same id is not served
/// the deleted source's ending.**
///
/// `Inner::runs` holds an entry that deliberately outlives its run -- that is
/// the mechanism serving a late caller its ending (ADR-0005). Nothing used to
/// end that entry's life when the *source* went away, and `sync_run` rows
/// outlive a source by design (no foreign key: "deleting a source must not
/// rewrite its history"), so the first-run wizard for the *new* source could be
/// handed the *old* source's run and the ending recorded for it -- knobas'
/// first sentence about a brand-new source, describing a run that belongs to
/// something the user deleted. The same defect ADR-0005 exists to remove,
/// wearing a different hat.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_source_re_added_under_a_deleted_ones_id_is_not_served_the_deleted_ones_ending() {
    let _serial = serially().await;
    let (pool, sched_pool) = pools().await;
    let ids = seed_quiet(&pool, 1).await;
    let id = ids[0].clone();
    let (deps, held) = held_deps(sched_pool).await;
    let scheduler = Scheduler::start(deps).await.unwrap();

    // The first source's own first sync, run to completion. `Manual` with a
    // sink is how the test knows it is *completely* over rather than merely
    // logged -- `settle` writes `finished_at` before the run tells anybody --
    // and it asks for work rather than for the first sync, so it leaves the
    // `FirstRun` claim unspent, which is the state that makes the entry
    // serveable to a later wizard.
    // Held at the door while the observer joins (#1920).
    let deleted_sources_run = scheduler
        .trigger(&id, SyncTrigger::FirstRun, None)
        .await
        .unwrap();
    let observer = Heard::new();
    assert_eq!(
        scheduler
            .trigger(&id, SyncTrigger::Manual, Some(observer.sink()))
            .await
            .unwrap(),
        deleted_sources_run,
        "the observer joined the run rather than starting one"
    );
    held.door.open();
    await_ending(&observer).await;

    // What `delete_source` does, and what it now tells the scheduler.
    config::delete(&pool, &id, false).await.unwrap();
    scheduler.forget_source(&id, Purge::Keep).await;
    re_add(&pool, &id).await;

    // The new source's wizard.
    let wizard = Heard::new();
    let handed = scheduler
        .trigger(&id, SyncTrigger::FirstRun, Some(wizard.sink()))
        .await
        .unwrap();
    let ending = await_ending(&wizard).await;
    scheduler.shutdown().await;

    assert_ne!(
        handed, deleted_sources_run,
        "the wizard for the new source was handed the deleted source's run"
    );
    assert_eq!(
        ending.run_id, handed,
        "and the ending it heard is the new run's"
    );
    let rows = run_log::list(&pool, Some(&id), 10).await.unwrap();
    assert_eq!(
        rows.len(),
        2,
        "the deleted source's run stays in the log, and the new source has one of its own: {rows:?}"
    );
    retire(&pool, &ids).await;
}

// -- #127: the purge outlives the run that was in flight -----------------------

/// Rows in the mirror for one source, and rows of it a reader can actually
/// reach.
///
/// Two numbers and not one, because they answer different questions and the
/// defect #127 is about shows up in the second. `sync.item` is the mirror;
/// `sync.live_item` is the mirror minus what `knobas.entity` says is
/// tombstoned, and it is what every reader -- the launcher, the board,
/// `knobas-search`'s corpus -- is built on. An item can be gone from search
/// while its row stays, and an entity can be resurrected into search while
/// nobody deleted a row at all.
async fn mirrored(pool: &PgPool, id: &str) -> (i64, i64) {
    let (items,): (i64,) = sqlx::query_as("select count(*) from sync.item where source_id = $1")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap();
    let (live,): (i64,) =
        sqlx::query_as("select count(*) from sync.live_item where source_id = $1")
            .bind(id)
            .fetch_one(pool)
            .await
            .unwrap();
    (items, live)
}

/// Wait until a run is *inside* the adapter -- past the one existence check a
/// run makes -- and fail loudly if none ever gets there.
///
/// The interleaving this test is about is only real from here on. Before it,
/// `run_locked`'s `select cursor from knobas.source_config` has not happened
/// yet, a delete would be seen, and the run would refuse and write nothing:
/// green, and about nothing.
async fn await_inside(inside: &AtomicUsize) {
    await_inside_count(inside, 1).await;
}

/// Wait until `runs` runs found the concurrency cap full and wait for a
/// permit (#1927): the positive sign that the cap is holding them, where an
/// adapter count alone cannot tell a held run from one not yet arrived.
async fn await_waiting_for_a_permit(scheduler: &Scheduler, runs: usize) {
    // A hang guard, as in `await_inside_count`.
    for _ in 0..3000 {
        if scheduler.waiting_for_a_permit() >= runs {
            assert_eq!(
                scheduler.waiting_for_a_permit(),
                runs,
                "more runs wait for a permit than were triggered past the cap"
            );
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!(
        "{} of {runs} runs waited for a permit in thirty seconds: the cap let them in, \
         or they never asked",
        scheduler.waiting_for_a_permit()
    );
}

/// Wait until `sinks` callers are enrolled in `source`'s run in flight: the
/// positive sign that a caller has joined the run, which nothing it returns
/// shows while the run is still going (#1927).
async fn await_watching(scheduler: &Scheduler, source: &str, sinks: usize) {
    // A hang guard, as in `await_inside_count`.
    for _ in 0..3000 {
        if scheduler.watching(source).await >= sinks {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!(
        "{} of {sinks} callers joined {source}'s run in thirty seconds",
        scheduler.watching(source).await
    );
}

/// Wait until at least `runs` runs are inside the adapter at once.
async fn await_inside_count(inside: &AtomicUsize, runs: usize) {
    // A deadline on a machine that may be running six other test binaries,
    // not a measurement of how long reaching the adapter takes. Thirty
    // seconds: a held run never leaves, so the margin costs nothing on the
    // passing side.
    for _ in 0..3000 {
        if inside.load(Ordering::SeqCst) >= runs {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!(
        "{} of {runs} runs reached the adapter in thirty seconds; there is nothing to \
         interleave with",
        inside.load(Ordering::SeqCst)
    );
}

/// **Deleting a source with `purge_items` while a sync of it is in flight
/// leaves nothing of it in the mirror and nothing of it in search** (#127).
///
/// The run checks that its source exists once, at the top, before any network
/// traffic; everything after that is a window in which a delete commits
/// unnoticed and the run then commits over it. What comes back is not an orphan
/// row: `ENTITY_UPSERT` writes `deleted_at = excluded.deleted_at`, and a live
/// incoming item carries none, so the purge's tombstones are *cleared* and the
/// entities the user deleted return to `sync.live_item` -- for a source with no
/// configuration row, which nothing will ever sync or tombstone again. The
/// symptom is permanent searchable items, not a stray row, which is why this
/// asserts on both numbers.
///
/// The interleaving is arranged, not hoped for: the delete happens while a run
/// is demonstrably inside the adapter, and the run's own ending is asserted to
/// be a `Finished` that upserted its item. Without that second assertion a run
/// that refused at the top -- writing nothing, purging nothing -- would leave
/// an empty mirror and pass this test over a scheduler that does nothing at
/// all.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_purge_survives_the_run_that_was_in_flight_when_the_source_was_deleted() {
    let _serial = serially().await;
    let (pool, sched_pool) = pools().await;
    let ids = seed_quiet(&pool, 1).await;
    let id = ids[0].clone();
    let (deps, held) = held_deps(sched_pool).await;
    let inside = &held.inside;
    let scheduler = Scheduler::start(deps).await.unwrap();

    // A mirror to purge, first: one run to completion, so the source has an
    // item and a live entity before anybody deletes anything.
    held.door.admit(1);
    let first = Heard::new();
    scheduler
        .trigger(&id, SyncTrigger::Manual, Some(first.sink()))
        .await
        .unwrap();
    await_ending(&first).await;
    assert_eq!(
        mirrored(&pool, &id).await,
        (1, 1),
        "the source is mirrored and searchable before the delete, or this test purges nothing"
    );

    // The second run, deleted out from under it mid-flight -- what
    // `delete_source(purge_items: true)` does, in the order it does it.
    let watcher = Heard::new();
    let in_flight = scheduler
        .trigger(&id, SyncTrigger::Manual, Some(watcher.sink()))
        .await
        .unwrap();
    await_inside(inside).await;
    config::delete(&pool, &id, true).await.unwrap();
    assert!(
        inside.load(Ordering::SeqCst) > 0,
        "the delete has to commit while the run is still fetching. If the run \
         had already committed, the delete's own purge would tidy up after it \
         and this test would be green over a scheduler that purges nothing"
    );
    scheduler.forget_source(&id, Purge::Items).await;
    held.door.open();

    // ADR-0005 through the new path: the caller enrolled before the deletion is
    // still told how its run ended. Nothing here cancels anything.
    let ending = await_ending(&watcher).await;
    assert_eq!(ending.run_id, in_flight, "a run id came without its ending");
    assert_eq!(
        (ending.phase, ending.items),
        (SyncPhase::Finished, 1),
        "the deleted source's run has to have committed an item *after* the \
         purge, or there is no defect here to fix: {ending:?}"
    );

    scheduler.shutdown().await;

    assert_eq!(
        mirrored(&pool, &id).await,
        (0, 0),
        "the run that was in flight when the source was deleted wrote its \
         mirror back, and its entity upsert cleared the purge's tombstones: \
         the items the user deleted are searchable again (#127)"
    );
    // Tombstoned, never dropped: links, notes and activity rows point at these.
    let (tombstoned,): (bool,) =
        sqlx::query_as("select deleted_at is not null from knobas.entity where id = $1")
            .bind(format!("{id}:S-1"))
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(
        tombstoned,
        "the purged source's entity is tombstoned, not deleted"
    );
    retire(&pool, &ids).await;
}

/// **A source added back under the id wins: the purge armed for the source
/// that is gone does not fire over the new one's mirror** (#127).
///
/// The intent is in memory and keyed by id, so between arming it and applying
/// it the id can change hands -- `add_source` under a deleted source's id is a
/// real user action, and it is the one #119 exists for. A purge that still
/// fired then would delete the *new* source's first sync, which is worse than
/// the defect it is there to fix and would arrive with no error anywhere.
///
/// What this deliberately does **not** assert away is the residual: the old
/// run's late commit merges into the re-added source's mirror. That is the
/// accepted cost of letting the newest instruction about an id win, and it is
/// documented where the intent is cleared.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn adding_a_source_back_under_the_id_voids_the_purge_armed_for_the_old_one() {
    let _serial = serially().await;
    let (pool, sched_pool) = pools().await;
    let ids = seed_quiet(&pool, 1).await;
    let id = ids[0].clone();
    let (deps, held) = held_deps(sched_pool).await;
    let inside = &held.inside;
    let scheduler = Scheduler::start(deps).await.unwrap();

    let watcher = Heard::new();
    scheduler
        .trigger(&id, SyncTrigger::Manual, Some(watcher.sink()))
        .await
        .unwrap();
    await_inside(inside).await;

    // Delete with the purge, then think better of it -- all while the run is
    // still fetching.
    config::delete(&pool, &id, true).await.unwrap();
    assert!(
        inside.load(Ordering::SeqCst) > 0,
        "the delete has to commit while the run is still fetching. If the run \
         had already committed, the delete's own purge would tidy up after it \
         and this test would be green over a scheduler that purges nothing"
    );
    scheduler.forget_source(&id, Purge::Items).await;
    re_add(&pool, &id).await;
    scheduler.source_added(&id).await;
    held.door.open();

    let ending = await_ending(&watcher).await;
    assert_eq!(
        (ending.phase, ending.items),
        (SyncPhase::Finished, 1),
        "the run has to have committed after the delete, or the purge it \
         arms has nothing to fire over: {ending:?}"
    );
    scheduler.shutdown().await;

    assert_eq!(
        mirrored(&pool, &id).await,
        (1, 1),
        "the purge was armed for the source the user deleted; firing it after \
         they added one back under the same id takes the new source's mirror"
    );
    retire(&pool, &ids).await;
}

// -- #154: an add_source that commits inside delete_source's own body ---------

/// **The same window on the run-already-over branch** (#154): a forget that
/// applies its purge on the spot does not apply it to a source that exists.
///
/// The other half of `forget_source`'s decision. When the last run of the id is
/// over, the forget purges immediately rather than arming -- #127's gap branch,
/// which is right for a deleted source and wrong for the one the user added
/// back a moment ago. Here the new source has a mirror of its very own: it was
/// added, and it synced, before the forget for the *old* source arrived.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_source_added_inside_the_delete_is_not_purged_by_the_forget_itself() {
    let _serial = serially().await;
    let (pool, sched_pool) = pools().await;
    let ids = seed_quiet(&pool, 1).await;
    let id = ids[0].clone();
    let (deps, _) = deps(sched_pool, Duration::from_millis(10)).await;
    let scheduler = Scheduler::start(deps).await.unwrap();

    // The deleted source's own run, over and settled, so the forget below takes
    // the branch that purges on the spot.
    let first = Heard::new();
    let deleted_sources_run = scheduler
        .trigger(&id, SyncTrigger::Manual, Some(first.sink()))
        .await
        .unwrap();
    await_ending(&first).await;

    config::delete(&pool, &id, true).await.unwrap();
    assert_eq!(
        mirrored(&pool, &id).await,
        (0, 0),
        "the delete's own purge is what leaves the mirror empty for the new \
         source to fill"
    );

    // Inside `delete_source`'s body: a source added back under the id, and its
    // first sync, both before the forget arrives.
    re_add(&pool, &id).await;
    scheduler.source_added(&id).await;
    let newcomer = Heard::new();
    // `Manual`, not `FirstRun`: the scheduler still holds the deleted source's
    // closed entry -- nothing has forgotten it yet -- and a `FirstRun` trigger
    // would be served *that* run's recorded ending (ADR-0005) instead of
    // syncing, which is #119's defect and not this one. Asking for work gets
    // work.
    let newcomers_run = scheduler
        .trigger(&id, SyncTrigger::Manual, Some(newcomer.sink()))
        .await
        .unwrap();
    let ending = await_ending(&newcomer).await;
    assert_ne!(
        newcomers_run, deleted_sources_run,
        "the new source has to have run at all, or this test purges nothing"
    );
    assert_eq!(
        (ending.phase, ending.items),
        (SyncPhase::Finished, 1),
        "the new source has to have mirrored something, or this test purges \
         nothing: {ending:?}"
    );
    assert_eq!(
        mirrored(&pool, &id).await,
        (1, 1),
        "and its items have to be in the mirror before the forget arrives"
    );

    scheduler.forget_source(&id, Purge::Items).await;
    scheduler.shutdown().await;

    assert_eq!(
        mirrored(&pool, &id).await,
        (1, 1),
        "the forget belonged to the source the user deleted; applying its \
         purge over the source they added back takes that source's first \
         sync (#154)"
    );
    retire(&pool, &ids).await;
}

/// **The window does not close when the run does** (#127): a run whose commit
/// landed between `delete_source`'s purge and the forget is purged by the forget
/// itself.
///
/// `delete_source` purges, deletes the keychain item, and only then tells the
/// scheduler. A run finishing inside that gap has committed its mirror back
/// with nothing left in flight for a later purge to ride on, so the arm-it
/// branch never fires and the rows would stay for ever. The forget applies the
/// purge itself for exactly that case, which is what makes the guarantee
/// *closed* rather than merely narrower than it was.
///
/// The late commit is written by hand here rather than raced for: it is one
/// statement wide and the point is what the forget does with what it finds, not
/// whether this machine can be made to lose that race on cue.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_run_that_committed_in_the_gap_before_the_forget_is_purged_by_it() {
    let _serial = serially().await;
    let (pool, sched_pool) = pools().await;
    let ids = seed_quiet(&pool, 1).await;
    let id = ids[0].clone();
    let (deps, _) = deps(sched_pool, Duration::from_millis(10)).await;
    let scheduler = Scheduler::start(deps).await.unwrap();

    // A run, over and settled, so the scheduler holds a closed entry for the
    // id -- the state `delete_source` finds for any source that has ever
    // synced in this process.
    let first = Heard::new();
    scheduler
        .trigger(&id, SyncTrigger::Manual, Some(first.sink()))
        .await
        .unwrap();
    await_ending(&first).await;

    config::delete(&pool, &id, true).await.unwrap();
    assert_eq!(
        mirrored(&pool, &id).await,
        (0, 0),
        "the delete's own purge is what the late commit below undoes"
    );

    // The late commit, in the gap: the mirror back, and -- the part that makes
    // this permanent -- `deleted_at` cleared, so the entity is live in
    // `sync.live_item` again.
    let entity = format!("{id}:S-1");
    sqlx::query("update knobas.entity set deleted_at = null where id = $1")
        .bind(&entity)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "insert into sync.item (entity_id, source_id, kind, title, payload)
         values ($1, $2, 'ticket', 'slow', '{}'::jsonb)",
    )
    .bind(&entity)
    .bind(&id)
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(
        mirrored(&pool, &id).await,
        (1, 1),
        "the resurrection this test is about did not happen"
    );

    scheduler.forget_source(&id, Purge::Items).await;
    scheduler.shutdown().await;

    assert_eq!(
        mirrored(&pool, &id).await,
        (0, 0),
        "a commit that landed after the delete's purge and before the forget \
         is nobody else's to clean up"
    );
    retire(&pool, &ids).await;
}

/// **"Remove source, keep items" survives the in-flight run too** (#127).
///
/// The other half of the intent, and the half a foreign key could never have
/// had: keeping the items is a real choice in the sources view (interfaces §3,
/// Delete), so the purge must be something `delete_source` asks for rather than
/// something the scheduler does whenever a source goes away. A forget that
/// purged regardless would delete a mirror the user explicitly kept, and it
/// would do it only sometimes -- when a sync happened to be running.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn deleting_a_source_mid_run_without_purging_keeps_its_items() {
    let _serial = serially().await;
    let (pool, sched_pool) = pools().await;
    let ids = seed_quiet(&pool, 1).await;
    let id = ids[0].clone();
    let (deps, held) = held_deps(sched_pool).await;
    let inside = &held.inside;
    let scheduler = Scheduler::start(deps).await.unwrap();

    let watcher = Heard::new();
    scheduler
        .trigger(&id, SyncTrigger::Manual, Some(watcher.sink()))
        .await
        .unwrap();
    await_inside(inside).await;
    config::delete(&pool, &id, false).await.unwrap();
    assert!(
        inside.load(Ordering::SeqCst) > 0,
        "the delete has to commit while the run is still fetching. If the run \
         had already committed, the delete's own purge would tidy up after it \
         and this test would be green over a scheduler that purges nothing"
    );
    scheduler.forget_source(&id, Purge::Keep).await;
    held.door.open();

    let ending = await_ending(&watcher).await;
    assert_eq!((ending.phase, ending.items), (SyncPhase::Finished, 1));
    scheduler.shutdown().await;

    assert_eq!(
        mirrored(&pool, &id).await,
        (1, 1),
        "the user asked to keep the items; a run being in flight is not a \
         reason to throw them away"
    );
    retire(&pool, &ids).await;
}

// ---------------------------------------------------------------------------
// The write queue's flush beside the ticker (#1629, spec #1618 ruling A7).
// ---------------------------------------------------------------------------

/// A [`Slow`] whose writes land, each once it is let through its door: a
/// source that takes its time over a write, as an unreachable one spends the
/// send budget on each, and that takes it for as long as the test needs.
///
/// `started` counts the calls to `write`, `finished` the ones that returned,
/// of the one source a test counts; a write in flight is the difference.
/// Only that one: the flush reaches every source in this binary's database,
/// and a source an earlier test left owing would otherwise count here.
struct Writer {
    slow: Slow,
    door: Arc<Door>,
    counted: bool,
    started: Arc<AtomicUsize>,
    finished: Arc<AtomicUsize>,
}

#[async_trait::async_trait]
impl Source for Writer {
    async fn view(
        &self,
        entity: &str,
        section: Option<&str>,
    ) -> Result<Option<knobas_source::view::SourceView>, SourceError> {
        self.slow.view(entity, section).await
    }
    fn descriptor(&self) -> SourceDescriptor {
        self.slow.descriptor()
    }
    async fn test_connection(&self) -> Result<knobas_source::ConnectionInfo, SourceError> {
        self.slow.test_connection().await
    }
    async fn sync(
        &self,
        cursor: Option<Cursor>,
        sink: &mut (dyn Sink + Send),
    ) -> Result<Cursor, SourceError> {
        self.slow.sync(cursor, sink).await
    }
    async fn write(
        &self,
        _op: knobas_source::WriteOp,
    ) -> Result<knobas_source::WriteReceipt, SourceError> {
        if self.counted {
            self.started.fetch_add(1, Ordering::SeqCst);
        }
        self.door.pass().await;
        if self.counted {
            self.finished.fetch_add(1, Ordering::SeqCst);
        }
        Ok(knobas_source::WriteReceipt::none())
    }
    async fn reachable_transitions(&self, entity: &str) -> Result<Vec<String>, SourceError> {
        self.slow.reachable_transitions(entity).await
    }
}

struct WriterRegistry {
    door: Arc<Door>,
    counted: String,
    started: Arc<AtomicUsize>,
    finished: Arc<AtomicUsize>,
}

impl AdapterRegistry for WriterRegistry {
    fn descriptors(&self) -> Vec<SourceDescriptor> {
        Vec::new()
    }
    fn build(&self, instance: SourceInstance) -> Result<Box<dyn Source>, SourceError> {
        Ok(Box::new(Writer {
            counted: instance.id == self.counted,
            slow: Slow {
                id: instance.id,
                inside: Arc::new(AtomicUsize::new(0)),
                peak: Arc::new(AtomicUsize::new(0)),
                dwell: Duration::ZERO,
                door: None,
                fault: None,
            },
            door: Arc::clone(&self.door),
            started: Arc::clone(&self.started),
            finished: Arc::clone(&self.finished),
        }))
    }
}

/// Deps whose every source syncs at once and writes once `door` lets it, and
/// the two write counters of `counted`.
async fn writer_deps(
    pool: PgPool,
    door: &Arc<Door>,
    counted: &str,
) -> (SchedulerDeps, Arc<AtomicUsize>, Arc<AtomicUsize>) {
    let connector = knobas_db::test_util::test_connector().await;
    let started = Arc::new(AtomicUsize::new(0));
    let finished = Arc::new(AtomicUsize::new(0));
    let deps = SchedulerDeps {
        pool,
        connections: Arc::new(TestConnections(connector)),
        registry: Arc::new(WriterRegistry {
            door: Arc::clone(door),
            counted: counted.to_owned(),
            started: Arc::clone(&started),
            finished: Arc::clone(&finished),
        }),
        secrets: Arc::new(MemoryStore::new()),
        events: Arc::new(Silent),
        timing: FAST,
        quit: knobas_sync::scheduler::Quit::default(),
    };
    (deps, started, finished)
}

/// Queue a comment on a mirrored entity of `source_id`, without the attempt
/// `submit` makes: the flush the ticker wakes is the only thing sending it.
async fn owe_a_comment(
    deps: &SchedulerDeps,
    source_id: &str,
    key: &str,
) -> knobas_core::write_queue::QueuedWrite {
    let entity = knobas_core::entity::EntityRef::new(source_id, key);
    sqlx::query(
        "insert into knobas.entity (id, kind, title) values ($1,'ticket','a ticket')
         on conflict (id) do nothing",
    )
    .bind(entity.to_string())
    .execute(&deps.pool)
    .await
    .unwrap();
    sqlx::query(
        "insert into sync.item (entity_id, source_id, kind, title, body_text, payload)
         values ($1,$2,'ticket','a ticket','','{}'::jsonb)
         on conflict (entity_id) do nothing",
    )
    .bind(entity.to_string())
    .bind(source_id)
    .execute(&deps.pool)
    .await
    .unwrap();
    knobas_sync::write_queue::queue(
        deps,
        source_id,
        knobas_source::WriteOp::Comment {
            entity: entity.to_string(),
            body: format!("on {key}"),
        },
    )
    .await
    .unwrap()
}

/// Drop what `ids` still owe, so the next test's flush does not send it: the
/// write queue's half of [`retire`].
async fn drop_owed(pool: &PgPool, ids: &[String]) {
    sqlx::query("delete from knobas.write_queue where source_id = any($1)")
        .bind(ids)
        .execute(pool)
        .await
        .unwrap();
}

/// Wait for `counter` to reach `n`, against the same five-second deadline
/// [`await_inside`] allows.
async fn await_count(counter: &Arc<AtomicUsize>, n: usize) {
    for _ in 0..500 {
        if counter.load(Ordering::SeqCst) >= n {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the source was asked for {n} writes in five seconds, not {counter:?}");
}

/// SYNC-2 (#1629): a write that takes ten seconds does not hold off a
/// source that falls due one second in. The flush runs on its own task, so
/// the ticker goes on looking while a write is on the wire.
///
/// Red with the flush inline in the tick: the ticker sits in the write until
/// it returns, and the due source's run starts after it. The write here is
/// held at its door until the run has started (#1920), so "after it" is
/// never: the inline flush fails at the hang guard below rather than at a
/// clock reading.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_slow_write_does_not_hold_off_a_source_that_falls_due() {
    /// The ticket's: a source due one second in.
    const DUE_IN: Duration = Duration::from_secs(1);

    let _serial = serially().await;
    let (pool, sched_pool) = pools().await;
    // Off the sync schedule: only its write is owed, and the flush does not
    // read the backoff.
    let writing = seed_quiet(&pool, 1).await;
    let due_soon = seed(&pool, 1).await;
    let (due_at,): (chrono::DateTime<chrono::Utc>,) = sqlx::query_as(
        "update knobas.source_config set backoff_until = now() + make_interval(secs => $2)
          where id = $1 returning backoff_until",
    )
    .bind(&due_soon[0])
    .bind(DUE_IN.as_secs_f64())
    .fetch_one(&pool)
    .await
    .unwrap();
    let door = Door::shut();
    let (deps, started, finished) = writer_deps(sched_pool, &door, &writing[0]).await;

    let scheduler = Scheduler::start(deps).await.unwrap();
    owe_a_comment(scheduler.deps(), &writing[0], "W-1").await;
    await_count(&started, 1).await;

    // The write stays on the wire until the run has started.
    let run = tokio::time::timeout(HANG_GUARD, async {
        loop {
            if let Some(run) = run_log::list(&pool, Some(&due_soon[0]), 1)
                .await
                .unwrap()
                .pop()
            {
                break run;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the due source's run did not start while the write was on the wire");
    assert_eq!(
        finished.load(Ordering::SeqCst),
        0,
        "the write is still on the wire"
    );
    assert!(
        run.started_at >= due_at,
        "the run is the one its falling due started: {run:?}"
    );
    door.open();

    scheduler.shutdown().await;
    drop_owed(&pool, &writing).await;
    retire(&pool, &[writing, due_soon].concat()).await;
}

/// SYNC-2 (#1629): a quit during a flush stops it between writes. The write
/// on the wire is let finish inside the grace, so its `sent` lands; the two
/// behind it are not started, and stay owed for the next launch.
///
/// Red with the flush inline in the tick: nothing looks at the cancel inside
/// it, and the next two writes go out once the first returns.
///
/// Ordered, not timed (#1920): the first write is held at its door until the
/// quit has begun, and only then let finish. The old version raced a 750 ms
/// write against the quit and bounded the quit by the grace, and on a loaded
/// machine either could lose.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_quit_during_a_flush_stops_it_between_writes() {
    use knobas_core::write_queue::{self as store, WriteState};

    let _serial = serially().await;
    let (pool, sched_pool) = pools().await;
    let writing = seed_quiet(&pool, 1).await;
    let door = Door::shut();
    let (mut deps, started, finished) = writer_deps(sched_pool, &door, &writing[0]).await;
    // A grace far past the wait on the quit below: the write on the wire is
    // let finish whenever this test opens its door, and an abort would hold
    // the quit for an hour rather than land early.
    deps.timing.shutdown_grace = PATIENT_GRACE;

    let scheduler = Scheduler::start(deps).await.unwrap();
    let mut owed = Vec::new();
    for key in ["Q-1", "Q-2", "Q-3"] {
        owed.push(owe_a_comment(scheduler.deps(), &writing[0], key).await);
    }
    await_count(&started, 1).await;

    let quitting = tokio::spawn({
        let scheduler = scheduler.clone();
        async move { scheduler.shutdown().await }
    });
    tokio::time::timeout(HANG_GUARD, async {
        while !scheduler.is_shutting_down() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the quit begins");
    // The quit has begun with the first write on the wire. Let it, and
    // anything after it, through.
    door.open();
    tokio::time::timeout(HANG_GUARD, quitting)
        .await
        .expect("the quit waited for something other than the write on the wire")
        .unwrap();

    assert_eq!(
        started.load(Ordering::SeqCst),
        1,
        "a write was started after the quit began"
    );
    assert_eq!(
        finished.load(Ordering::SeqCst),
        1,
        "the write on the wire was aborted rather than let finish"
    );
    let mut states = Vec::new();
    for write in &owed {
        states.push(store::get(&pool, write.id).await.unwrap().unwrap().state);
    }
    assert_eq!(
        states.iter().filter(|s| **s == WriteState::Sent).count(),
        1,
        "the write the source took is marked sent, and no other: {states:?}"
    );
    assert_eq!(
        states.iter().filter(|s| **s == WriteState::Pending).count(),
        2,
        "the writes behind the quit stay owed: {states:?}"
    );
    drop_owed(&pool, &writing).await;
    retire(&pool, &writing).await;
}

/// #1932: a write the flush task still has at its source when the quit's
/// grace runs out is aborted and held as one the source may have, naming the
/// source to check, so the next launch does not send it again blind. The
/// writes behind it were never started and stay owed.
///
/// Red before #1932: the abort left the row pending, and the next launch's
/// flush sent the comment again. The door stays shut until the quit is over,
/// so the grace's length decides nothing here.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_write_on_the_wire_when_the_grace_ends_is_held_not_sent_again() {
    use knobas_core::write_queue::{self as store, WriteState};

    let _serial = serially().await;
    let (pool, sched_pool) = pools().await;
    let writing = seed_quiet(&pool, 1).await;
    let door = Door::shut();
    let (mut deps, started, finished) = writer_deps(sched_pool, &door, &writing[0]).await;
    deps.timing.shutdown_grace = Duration::from_millis(100);

    let scheduler = Scheduler::start(deps).await.unwrap();
    let mut owed = Vec::new();
    for key in ["C-1", "C-2"] {
        owed.push(owe_a_comment(scheduler.deps(), &writing[0], key).await);
    }
    await_count(&started, 1).await;
    tokio::time::timeout(HANG_GUARD, scheduler.shutdown())
        .await
        .expect("the quit ends at its grace");
    door.open();

    assert_eq!(
        finished.load(Ordering::SeqCst),
        0,
        "the write was let finish"
    );
    let mut rows = Vec::new();
    for write in &owed {
        rows.push(store::get(&pool, write.id).await.unwrap().unwrap());
    }
    let cut: Vec<_> = rows
        .iter()
        .filter(|r| r.state == WriteState::Held)
        .collect();
    assert_eq!(
        cut.len(),
        1,
        "the write the grace cut is held, and no other: {:?}",
        rows.iter().map(|r| r.state).collect::<Vec<_>>()
    );
    assert_eq!(
        cut[0].held_snapshot.as_ref().unwrap()["unconfirmed"]["source"],
        serde_json::json!("Slow"),
        "held as one the source may have, naming the source to check"
    );
    assert_eq!(
        rows.iter()
            .filter(|r| r.state == WriteState::Pending)
            .count(),
        1,
        "the write behind it stays owed"
    );
    drop_owed(&pool, &writing).await;
    retire(&pool, &writing).await;
}
