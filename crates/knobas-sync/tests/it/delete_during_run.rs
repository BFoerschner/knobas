//! Deleting a source while a run of it has already flushed a batch (#627, the
//! deputy's second ruling; #632).
//!
//! Migration `0028` puts a trigger on `sync.item` that takes the advisory key
//! `(627, 0)` shared, from a run's first flush to its commit. A first version
//! also put a trigger on `knobas.source_config` that took the same key
//! exclusive: `config::delete` row-locked the config row and then waited for
//! the key, and the run's closing cursor update waited for that row --
//! a deadlock. `scheduler_loop.rs`'s
//! `a_purge_survives_the_run_that_was_in_flight_when_the_source_was_deleted`
//! deletes before the run's first flush, which is why the gate stayed green
//! over it.
//!
//! So this drives the real run (`run_once`, a fake `Source` under ADR-0013's
//! trait-level allowance, a real database) past a flush, pauses it there, and
//! deletes. `delete_source` keeps #127's "same non-blocking timing": the delete
//! returns while the run is still paused, and the run then finishes.
//!
//! **A run that re-wrote existing items (#632).** `ITEM_UPSERT`'s `on conflict
//! ... do update` row-locks every existing `sync.item` row it rewrites until the
//! run commits, and that is after all of its network work (contract
//! §10.6(c)). The purge used to wait on those rows -- and, when the run then
//! rewrote a row the purge had already deleted, the two waited on each other.
//! The purge now skips the rows a run holds and leaves them to the purge the
//! scheduler re-applies when that run settles; the last case here drives that
//! half through `Scheduler::forget_source`, as `delete_source` does.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use knobas_core::entity::EntityRef;
use knobas_secrets::MemoryStore;
use knobas_source::instance::SourceInstance;
use knobas_source::{
    Cursor, KindInfo, Sink, Source, SourceDescriptor, SourceError, SyncItem, WriteOp,
};
use knobas_sync::progress::{ProgressSink, SyncPhase, SyncProgress};
use knobas_sync::run_log::SyncTrigger;
use knobas_sync::scheduler::{
    AdapterRegistry, Purge, RunConnections, Scheduler, SchedulerDeps, SchedulerTiming,
    SourceSyncStatus, SyncEvents,
};
use sqlx::PgPool;
use tokio::sync::oneshot;
use uuid::Uuid;

/// The cases share one database and each asserts that *someone* holds the
/// key, or that *some* lock is waited on; one at a time keeps "someone" this
/// test's run.
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// An adapter that emits `before`, says so, waits to be let go, then emits
/// `after` and returns. With neither channel it is an ordinary run of
/// `before ++ after`, which is how a mirror is seeded.
struct PausingSource {
    id: String,
    before: Vec<String>,
    after: Vec<String>,
    gone: Vec<String>,
    cursor: String,
    reached: Mutex<Option<oneshot::Sender<()>>>,
    release: tokio::sync::Mutex<Option<oneshot::Receiver<()>>>,
    /// Whether the nav counts its tickets ([`ticket_paths`]), so a run
    /// counts them ahead of its batches (#2830).
    counted: bool,
}

impl PausingSource {
    fn new(
        id: &str,
        before: Vec<String>,
        after: Vec<String>,
        reached: Option<oneshot::Sender<()>>,
        release: Option<oneshot::Receiver<()>>,
    ) -> PausingSource {
        PausingSource {
            id: id.to_owned(),
            before,
            after,
            gone: Vec::new(),
            cursor: "paused".to_owned(),
            reached: Mutex::new(reached),
            release: tokio::sync::Mutex::new(release),
            counted: false,
        }
    }

    fn with_cursor(mut self, cursor: &str) -> PausingSource {
        self.cursor = cursor.to_owned();
        self
    }

    fn with_gone(mut self, gone: Vec<String>) -> PausingSource {
        self.gone = gone;
        self
    }

    /// The same source, its tickets counted on the nav.
    fn counted(self) -> PausingSource {
        PausingSource {
            counted: true,
            ..self
        }
    }
}

/// Tickets by `state`, a failed one counted on the nav.
fn ticket_paths() -> knobas_source::KindPaths {
    use knobas_source::{PayloadPath, StatePath, StateValue, Tone};
    knobas_source::KindPaths {
        kind: "ticket".into(),
        state: vec![StatePath {
            at: PayloadPath::of(["state"]),
            open: false,
            text_at: None,
            values: vec![StateValue::of("failed", Tone::Err)],
        }],
        nav_counts: vec![Tone::Err],
        ..knobas_source::KindPaths::default()
    }
}

fn item(source: &str, key: &str) -> SyncItem {
    SyncItem {
        entity: EntityRef::new(source, key),
        kind: "ticket".to_owned(),
        title: key.to_owned(),
        body_text: String::new(),
        author: None,
        updated_at: None,
        payload: serde_json::json!({ "key": key }),
        web_url: None,
        deleted: false,
    }
}

/// `prefix-0000 .. prefix-(n-1)`, zero-padded so emission order, sort order
/// and heap order are all the same order.
fn keys(prefix: &str, range: std::ops::Range<usize>) -> Vec<String> {
    range.map(|n| format!("{prefix}-{n:04}")).collect()
}

#[async_trait::async_trait]
impl Source for PausingSource {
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
            adapter_kind: "fake".to_owned(),
            name: "Fake".to_owned(),
            capabilities: Vec::new(),
            adapter_version: "0.1.0".to_owned(),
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
            write_ops: Vec::new(),
            entity_kinds: vec![KindInfo {
                id: "ticket".to_owned(),
                label: "Ticket".to_owned(),
                plural: "Tickets".to_owned(),
                monogram: "TK".to_owned(),
                full_sync_exhaustive: false,
                refreshes: true,
                title_stays_in_mirror: false,
                searchable: true,
            }],
            config_schema: serde_json::json!({ "type": "object", "properties": {} }),
            payload_paths: if self.counted {
                vec![ticket_paths()]
            } else {
                Vec::new()
            },
        }
    }

    async fn test_connection(&self) -> Result<knobas_source::ConnectionInfo, SourceError> {
        Ok(knobas_source::ConnectionInfo::default())
    }

    async fn sync(
        &self,
        _cursor: Option<Cursor>,
        sink: &mut (dyn Sink + Send),
    ) -> Result<Cursor, SourceError> {
        for key in &self.before {
            sink.item(item(&self.id, key)).await?;
        }
        if let Some(reached) = self.reached.lock().unwrap().take() {
            let _ = reached.send(());
        }
        if let Some(release) = self.release.lock().await.take() {
            let _ = release.await;
        }
        for key in &self.after {
            sink.item(item(&self.id, key)).await?;
        }
        for key in &self.gone {
            sink.item(SyncItem {
                deleted: true,
                ..item(&self.id, key)
            })
            .await?;
        }
        Ok(self.cursor.clone())
    }

    async fn write(&self, _op: WriteOp) -> Result<knobas_source::WriteReceipt, SourceError> {
        Err(SourceError::protocol("read-only".to_owned()))
    }

    async fn reachable_transitions(&self, entity: &str) -> Result<Vec<String>, SourceError> {
        Err(SourceError::protocol(format!(
            "this fake has no workflow, so there are no reachable transitions for {entity:?}"
        )))
    }
}

/// Whether some backend on this file's database is waiting for a lock right
/// now. Only this file's tests use this database and they run one at a time,
/// so a waiter is the delete under test.
async fn somebody_waits_on_a_lock(pool: &PgPool) -> bool {
    sqlx::query_scalar(
        "select exists (select 1 from pg_stat_activity
                         where datname = current_database() and wait_event_type = 'Lock')",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

/// A configured source no scheduler's ticker will adopt on its own.
async fn configure(pool: &PgPool) -> String {
    let id = format!("fake-{}", Uuid::new_v4());
    sqlx::query(
        "insert into knobas.source_config
                (id, kind, display_name, base_url, auth_kind, backoff_until)
         values ($1, 'fake', 'Fake', 'http://localhost', 'none', now() + interval '1 hour')",
    )
    .bind(&id)
    .execute(pool)
    .await
    .unwrap();
    id
}

/// One whole run of `keys`, so the source has a mirror before anything pauses.
async fn seed_mirror(pool: &PgPool, id: &str, keys: Vec<String>) {
    let n = keys.len();
    let source = PausingSource::new(id, keys, Vec::new(), None, None);
    let report = knobas_sync::run_once(pool, &source, None).await.unwrap();
    assert_eq!(report.upserted, n as u64, "the seed run mirrored every key");
}

async fn mirrored_items(pool: &PgPool, id: &str) -> i64 {
    sqlx::query_scalar("select count(*) from sync.item where source_id = $1")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// **#632's deadlock interleaving.** The mirror holds `A` then `B`, in that
/// heap order. The run rewrites `B` and pauses; the purge starts, deleting `A`
/// as it scans. After its release the run rewrites `A` -- rows the purge
/// reached. A purge that waited for `B` would hold `A` while the run waited
/// for `A`: each waiting on the other, and PostgreSQL aborting one of them.
///
/// No assertion on *when* the delete returns -- the case above owns that -- so
/// that on a purge that waits, this case reports the deadlock rather than a
/// timeout. Both sides succeed.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_purge_and_a_run_that_rewrites_rows_the_purge_reached_both_succeed() {
    let _serial = SERIAL.lock().await;
    let pool = knobas_db::test_util::test_pool().await;
    knobas_db::migrate::run(&pool).await.unwrap();
    let id = configure(&pool).await;
    let a = keys("OLD", 0..knobas_sync::BATCH);
    let b = keys("OLD", knobas_sync::BATCH..2 * knobas_sync::BATCH);
    seed_mirror(&pool, &id, a.iter().chain(&b).cloned().collect()).await;

    let (reached_tx, reached_rx) = oneshot::channel();
    let (release_tx, release_rx) = oneshot::channel();
    // `after` is exactly one batch, so it is flushed by the sink -- while the
    // purge may still be open -- and not by the run's closing flush.
    let source = PausingSource::new(&id, b, a, Some(reached_tx), Some(release_rx));
    let run_pool = pool.clone();
    let run = tokio::spawn(async move { knobas_sync::run_once(&run_pool, &source, None).await });
    tokio::time::timeout(Duration::from_secs(10), reached_rx)
        .await
        .expect("the run never reached its pause")
        .unwrap();

    let delete_pool = pool.clone();
    let delete_id = id.clone();
    let delete =
        tokio::spawn(
            async move { knobas_sync::config::delete(&delete_pool, &delete_id, true).await },
        );
    // Release the run once the delete is either done or stuck on a row lock --
    // the two states the interleaving can be in.
    let mut stuck = false;
    for _ in 0..500 {
        if delete.is_finished() {
            break;
        }
        if somebody_waits_on_a_lock(&pool).await {
            stuck = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let _ = release_tx.send(());

    let report = tokio::time::timeout(Duration::from_secs(30), run)
        .await
        .expect("the run never ended after its release")
        .unwrap();
    let deleted = tokio::time::timeout(Duration::from_secs(30), delete)
        .await
        .expect("the delete never returned")
        .unwrap();
    let deleted =
        deleted.unwrap_or_else(|e| panic!("the delete failed (stuck on a lock: {stuck}): {e}"));
    assert!(deleted, "the configuration row was there to remove");
    let report =
        report.unwrap_or_else(|e| panic!("the run failed (delete stuck on a lock: {stuck}): {e}"));
    assert_eq!(report.upserted, 2 * knobas_sync::BATCH as u64);
}

/// A registry that hands the scheduler one prepared `PausingSource`.
struct OneSource(Mutex<Option<PausingSource>>);

impl AdapterRegistry for OneSource {
    fn descriptors(&self) -> Vec<SourceDescriptor> {
        Vec::new()
    }
    fn build(&self, instance: SourceInstance) -> Result<Box<dyn Source>, SourceError> {
        let source = self
            .0
            .lock()
            .unwrap()
            .take()
            .ok_or_else(|| SourceError::protocol("built twice".to_owned()))?;
        assert_eq!(source.id, instance.id);
        Ok(Box::new(source))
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

#[derive(Default)]
struct Heard(Mutex<Vec<SyncProgress>>);

impl ProgressSink for Heard {
    fn report(&self, progress: SyncProgress) {
        self.0.lock().unwrap().push(progress);
    }
}

impl Heard {
    fn ending(&self) -> Option<SyncProgress> {
        self.0
            .lock()
            .unwrap()
            .iter()
            .find(|p| matches!(p.phase, SyncPhase::Finished | SyncPhase::Failed))
            .cloned()
    }
}

/// **Eventual, through the scheduler.** `delete_source`'s two steps --
/// `config::delete` with the purge, then `forget_source(Purge::Items)` --
/// while a scheduled run that has rewritten part of the mirror is paused. The
/// inline purge leaves the rows that run holds; once the run has settled, the
/// source has no `sync.item` rows, and every entity the mirror or the run
/// named is tombstoned.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_rows_a_purge_skipped_are_purged_once_the_run_settles() {
    let _serial = SERIAL.lock().await;
    // A database of its own: a scheduler that starts closes every open run
    // and withdraws every accept in it, other tests' too.
    let db = knobas_db::test_util::scratch_database("purge_skipped").await;
    let pool = db.pool(5).await.unwrap();
    let id = configure(&pool).await;
    let a = keys("OLD", 0..knobas_sync::BATCH);
    let b = keys("OLD", knobas_sync::BATCH..2 * knobas_sync::BATCH);
    seed_mirror(&pool, &id, a.iter().chain(&b).cloned().collect()).await;
    // After the release: `A` again, and items new to the mirror.
    let fresh = keys("NEW", 0..10);
    let after: Vec<String> = a.iter().chain(&fresh).cloned().collect();

    let (reached_tx, reached_rx) = oneshot::channel();
    let (release_tx, release_rx) = oneshot::channel();
    let source = PausingSource::new(&id, b.clone(), after, Some(reached_tx), Some(release_rx));
    let scheduler_pool = db.pool(5).await.unwrap();
    let scheduler = Scheduler::start(SchedulerDeps {
        pool: scheduler_pool,
        connections: Arc::new(TestConnections(db)),
        registry: Arc::new(OneSource(Mutex::new(Some(source)))),
        secrets: Arc::new(MemoryStore::new()),
        events: Arc::new(Silent),
        timing: SchedulerTiming::default(),
        quit: knobas_sync::scheduler::Quit::default(),
    })
    .await
    .unwrap();

    let heard = Arc::new(Heard::default());
    scheduler
        .trigger(
            &id,
            SyncTrigger::Manual,
            Some(Arc::clone(&heard) as Arc<dyn ProgressSink>),
        )
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(10), reached_rx)
        .await
        .expect("the run never reached its pause")
        .unwrap();

    // `delete_source`, in its order.
    let deleted = tokio::time::timeout(
        Duration::from_secs(10),
        knobas_sync::config::delete(&pool, &id, true),
    )
    .await
    .expect("the delete has to return while the run is paused")
    .unwrap();
    assert!(deleted);
    assert_eq!(
        mirrored_items(&pool, &id).await,
        b.len() as i64,
        "the inline purge took the rows the run does not hold and left the ones it does; \
         otherwise there is nothing here for the scheduler's purge to finish"
    );
    scheduler.forget_source(&id, Purge::Items).await;
    let _ = release_tx.send(());

    let mut ending = None;
    for _ in 0..400 {
        ending = heard.ending();
        if ending.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let ending = ending.expect("the enrolled caller was told how its run ended (ADR-0005)");
    assert_eq!(
        (ending.phase, ending.items),
        (
            SyncPhase::Finished,
            (2 * knobas_sync::BATCH + fresh.len()) as u64
        ),
        "the run committed everything it emitted after the delete: {ending:?}"
    );
    scheduler.shutdown().await;

    assert_eq!(
        mirrored_items(&pool, &id).await,
        0,
        "the run that was in flight when the source was deleted left rows in the mirror"
    );
    let named: Vec<String> = a
        .iter()
        .chain(&b)
        .chain(&fresh)
        .map(|key| format!("{id}:{key}"))
        .collect();
    let live: Vec<String> = sqlx::query_scalar(
        "select id from knobas.entity where id = any($1) and deleted_at is null order by id",
    )
    .bind(&named)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert!(live.is_empty(), "entities left untombstoned: {live:?}");
    let present: i64 = sqlx::query_scalar("select count(*) from knobas.entity where id = any($1)")
        .bind(&named)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(present, named.len() as i64, "tombstoned, never deleted");
}

/// **A delete does not wait on a run that moved a kind's kept counts
/// (#2828).** The run's batch moves the counts in its transaction, which
/// commits only after the rest of the run. With a key from the counts to the
/// source's row, the delete's cascade waited on the run's row locks and the
/// run's closing cursor update then waited on the delete: PostgreSQL aborted
/// the run as a deadlock. The delete returns while the run is paused, and
/// the run then ends.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_delete_does_not_wait_on_a_run_that_moved_the_kept_counts() {
    let _serial = SERIAL.lock().await;
    let pool = knobas_db::test_util::test_pool().await;
    knobas_db::migrate::run(&pool).await.unwrap();
    let id = configure(&pool).await;
    let a = keys("OLD", 0..knobas_sync::BATCH);
    seed_mirror(&pool, &id, a.clone()).await;
    let by = vec![vec!["key".to_owned()]];
    let first = knobas_sync::kind_count::read(&pool, &[id.as_str()], "ticket", &by)
        .await
        .unwrap();
    assert_eq!(first.len(), knobas_sync::BATCH, "the kind is counted");

    let (reached_tx, reached_rx) = oneshot::channel();
    let (release_tx, release_rx) = oneshot::channel();
    // New keys, so the paused batch moves the counts.
    let b = keys("NEW", 0..knobas_sync::BATCH);
    let source = PausingSource::new(&id, b, a, Some(reached_tx), Some(release_rx));
    let run_pool = pool.clone();
    let run = tokio::spawn(async move { knobas_sync::run_once(&run_pool, &source, None).await });
    tokio::time::timeout(Duration::from_secs(10), reached_rx)
        .await
        .expect("the run never reached its pause")
        .unwrap();

    let deleted = tokio::time::timeout(
        Duration::from_secs(10),
        knobas_sync::config::delete(&pool, &id, true),
    )
    .await;
    let _ = release_tx.send(());
    let report = tokio::time::timeout(Duration::from_secs(30), run)
        .await
        .expect("the run never ended after its release")
        .unwrap();
    assert!(
        deleted
            .expect("the delete waited for the paused run")
            .unwrap(),
        "the configuration row was there to remove"
    );
    let report = report.unwrap_or_else(|e| panic!("the run failed: {e}"));
    assert_eq!(report.upserted, 2 * knobas_sync::BATCH as u64);

    // The delete took the counts no run held; the purge after the run takes
    // what the run wrote.
    let rows = |table: &'static str| {
        let (pool, id) = (pool.clone(), id.clone());
        async move {
            sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(format!(
                "select count(*) from sync.{table} where source_id = $1"
            )))
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    assert_eq!(
        rows("kind_count_paths").await,
        0,
        "the delete took the paths"
    );
    assert!(
        knobas_sync::config::purge_if_gone(&pool, &id)
            .await
            .unwrap()
    );
    assert_eq!(
        rows("kind_count").await,
        0,
        "the purge took the run's counts"
    );
}

/// **A first read does not wait out a run (#2828).** A run holds the kept
/// counts' lock from its first batch to its commit, after its network work.
/// A read that finds the kind never counted while a run is paused answers
/// from the mirror as committed, stores nothing, and the read after the run
/// stores the count the run left.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_first_read_does_not_wait_out_a_run_that_holds_the_counts() {
    let _serial = SERIAL.lock().await;
    let pool = knobas_db::test_util::test_pool().await;
    knobas_db::migrate::run(&pool).await.unwrap();
    let id = configure(&pool).await;
    let a = keys("OLD", 0..knobas_sync::BATCH);
    seed_mirror(&pool, &id, a.clone()).await;

    let (reached_tx, reached_rx) = oneshot::channel();
    let (release_tx, release_rx) = oneshot::channel();
    let b = keys("NEW", 0..knobas_sync::BATCH);
    let source = PausingSource::new(&id, b, a, Some(reached_tx), Some(release_rx));
    let run_pool = pool.clone();
    let run = tokio::spawn(async move { knobas_sync::run_once(&run_pool, &source, None).await });
    tokio::time::timeout(Duration::from_secs(10), reached_rx)
        .await
        .expect("the run never reached its pause")
        .unwrap();

    let total = |rows: Vec<knobas_sync::kind_count::Counted>| -> u64 {
        rows.iter().map(|row| row.items).sum()
    };
    let during = tokio::time::timeout(
        Duration::from_secs(5),
        knobas_sync::kind_count::read(&pool, &[id.as_str()], "ticket", &[]),
    )
    .await;
    let _ = release_tx.send(());
    let report = tokio::time::timeout(Duration::from_secs(30), run)
        .await
        .expect("the run never ended after its release")
        .unwrap();
    let during = during.expect("the read waited for the paused run").unwrap();
    assert_eq!(
        total(during),
        knobas_sync::BATCH as u64,
        "what was committed"
    );
    report.unwrap();
    let stored: i64 =
        sqlx::query_scalar("select count(*) from sync.kind_count_paths where source_id = $1")
            .bind(&id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(stored, 0, "the read past the run's lock stored nothing");
    let after = knobas_sync::kind_count::read(&pool, &[id.as_str()], "ticket", &[])
        .await
        .unwrap();
    assert_eq!(total(after), 2 * knobas_sync::BATCH as u64);
}

/// What `read` answers for the counted tickets of `id`, summed.
async fn counted_tickets(pool: &PgPool, id: &str) -> u64 {
    let by = knobas_sync::kind_count::paths_of(Some(&ticket_paths()));
    knobas_sync::kind_count::read(pool, &[id], "ticket", &by)
        .await
        .unwrap()
        .iter()
        .map(|row| row.items)
        .sum()
}

/// Forget every kept count of `id`, as an upgrade to #2828 leaves a mirror.
async fn forget_counts(pool: &PgPool, id: &str) {
    for table in ["kind_count_paths", "kind_count"] {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "delete from sync.{table} where source_id = $1"
        )))
        .bind(id)
        .execute(pool)
        .await
        .unwrap();
    }
}

/// **A run counts its kinds before a read during it needs them (#2830).** A
/// mirror no count was ever kept of, as an upgrade leaves it: the run counts
/// the kind the nav asks for before its first batch holds the counts, so a
/// read during the run finds it stored and counts nothing. After the run
/// the kept count is the mirror's.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_run_counts_its_kinds_before_a_read_during_it_needs_them() {
    let _serial = SERIAL.lock().await;
    let pool = knobas_db::test_util::test_pool().await;
    knobas_db::migrate::run(&pool).await.unwrap();
    let id = configure(&pool).await;
    let a = keys("OLD", 0..knobas_sync::BATCH);
    let seed = PausingSource::new(&id, a.clone(), Vec::new(), None, None).counted();
    knobas_sync::run_once(&pool, &seed, None).await.unwrap();
    forget_counts(&pool, &id).await;

    let (reached_tx, reached_rx) = oneshot::channel();
    let (release_tx, release_rx) = oneshot::channel();
    let b = keys("NEW", 0..knobas_sync::BATCH);
    let source = PausingSource::new(&id, b, a, Some(reached_tx), Some(release_rx)).counted();
    let run_pool = pool.clone();
    let run = tokio::spawn(async move { knobas_sync::run_once(&run_pool, &source, None).await });
    tokio::time::timeout(Duration::from_secs(10), reached_rx)
        .await
        .expect("the run never reached its pause")
        .unwrap();

    let kept: i64 = sqlx::query_scalar(
        "select count(*) from sync.kind_count_paths where source_id = $1 and kind = 'ticket'",
    )
    .bind(&id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let during = tokio::time::timeout(Duration::from_secs(5), counted_tickets(&pool, &id)).await;
    let _ = release_tx.send(());
    let report = tokio::time::timeout(Duration::from_secs(30), run)
        .await
        .expect("the run never ended after its release")
        .unwrap();
    assert_eq!(
        kept, 1,
        "the run counted the tickets before its first batch"
    );
    assert_eq!(
        during.expect("the read waited for the paused run"),
        knobas_sync::BATCH as u64,
        "what was committed"
    );
    report.unwrap();
    assert_eq!(
        counted_tickets(&pool, &id).await,
        2 * knobas_sync::BATCH as u64
    );
}

/// **A read waits for a run's count ahead, never counts past it (#2830).**
/// The count ahead holds the kept counts only while it counts, before the
/// run's first batch; a read that finds it counting waits for it and reads
/// what it stored. The stored rows carry a mark the mirror does not, so a
/// read past the count would miss it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_read_waits_for_a_run_s_count_ahead_and_reads_what_it_stored() {
    let _serial = SERIAL.lock().await;
    let pool = knobas_db::test_util::test_pool().await;
    knobas_db::migrate::run(&pool).await.unwrap();
    let id = configure(&pool).await;
    seed_mirror(&pool, &id, keys("OLD", 0..10)).await;

    let wanted = vec![(
        "ticket".to_owned(),
        knobas_sync::kind_count::paths_of(Some(&ticket_paths())),
    )];
    let mut ahead = pool.begin().await.unwrap();
    knobas_sync::kind_count::count_ahead(&mut ahead, &id, &wanted)
        .await
        .unwrap();
    sqlx::query("update sync.kind_count set items = items + 1000 where source_id = $1")
        .bind(&id)
        .execute(&mut *ahead)
        .await
        .unwrap();

    let (read_pool, read_id) = (pool.clone(), id.clone());
    let read = tokio::spawn(async move { counted_tickets(&read_pool, &read_id).await });
    let mut waits = false;
    for _ in 0..50 {
        if read.is_finished() {
            break;
        }
        if somebody_waits_on_a_lock(&pool).await {
            waits = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    ahead.commit().await.unwrap();
    let read = tokio::time::timeout(Duration::from_secs(10), read)
        .await
        .expect("the read never ended after the count ahead")
        .unwrap();
    assert!(waits, "the read waited for the count ahead");
    assert_eq!(read, 1010, "the read answered what the count ahead stored");
}

/// **An in-flight run on a removed source cannot overwrite the cursor or
/// tombstone hold of a new source added under the same id** (#3236): both when
/// the old run commits and when it rolls back into a tombstone hold.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_in_flight_run_of_a_removed_source_does_not_overwrite_a_re_added_sources_row() {
    let _serial = SERIAL.lock().await;
    let pool = knobas_db::test_util::test_pool().await;
    knobas_db::migrate::run(&pool).await.unwrap();

    // Part 1: old run commits after the source was removed and re-added.
    let id = configure(&pool).await;
    sqlx::query("update knobas.source_config set cursor = 'old-cursor' where id = $1")
        .bind(&id)
        .execute(&pool)
        .await
        .unwrap();

    let (reached_tx, reached_rx) = oneshot::channel();
    let (release_tx, release_rx) = oneshot::channel();
    let source = PausingSource::new(
        &id,
        keys("OLD", 0..knobas_sync::BATCH),
        keys("AFTER", 0..5),
        Some(reached_tx),
        Some(release_rx),
    )
    .with_cursor("stale-from-old-run");
    let run_pool = pool.clone();
    let mut run_conn = knobas_db::test_util::test_connector()
        .await
        .connect()
        .await
        .unwrap();
    let run = tokio::spawn(async move {
        knobas_sync::run_from_stored_cursor(&mut run_conn, &run_pool, &source).await
    });
    tokio::time::timeout(Duration::from_secs(10), reached_rx)
        .await
        .expect("the old run never reached its pause")
        .unwrap();

    assert!(
        knobas_sync::config::delete(&pool, &id, false)
            .await
            .unwrap()
    );
    let new_hold = serde_json::json!({
        "kind": "ticket",
        "plural": "tickets",
        "tombstones": 12,
        "live": 20,
        "accepted": false,
    });
    sqlx::query(
        "insert into knobas.source_config
                (id, kind, display_name, base_url, auth_kind, cursor, tombstone_hold, backoff_until)
         values ($1, 'fake', 'Fake New', 'http://localhost', 'none', 'new-cursor', $2, now() + interval '1 hour')",
    )
    .bind(&id)
    .bind(&new_hold)
    .execute(&pool)
    .await
    .unwrap();

    let _ = release_tx.send(());
    let report = tokio::time::timeout(Duration::from_secs(30), run)
        .await
        .expect("the old run never ended")
        .unwrap()
        .expect("the old run still commits");
    assert!(!report.dropped_hold);
    let (stored_cursor, stored_hold): (Option<String>, Option<serde_json::Value>) =
        sqlx::query_as("select cursor, tombstone_hold from knobas.source_config where id = $1")
            .bind(&id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(stored_cursor.as_deref(), Some("new-cursor"));
    assert_eq!(stored_hold, Some(new_hold));

    // Part 2: old run is held after the source was removed and re-added; it
    // must not stamp its tombstone hold onto the new row.
    let id2 = configure(&pool).await;
    seed_mirror(&pool, &id2, keys("T", 0..20)).await;
    let (reached_tx, reached_rx) = oneshot::channel();
    let (release_tx, release_rx) = oneshot::channel();
    let source2 = PausingSource::new(
        &id2,
        keys("NEW", 0..knobas_sync::BATCH),
        Vec::new(),
        Some(reached_tx),
        Some(release_rx),
    )
    .with_gone(keys("T", 0..15));
    let run_pool2 = pool.clone();
    let mut run_conn2 = knobas_db::test_util::test_connector()
        .await
        .connect()
        .await
        .unwrap();
    let run2 = tokio::spawn(async move {
        knobas_sync::run_from_stored_cursor(&mut run_conn2, &run_pool2, &source2).await
    });
    tokio::time::timeout(Duration::from_secs(10), reached_rx)
        .await
        .expect("the second old run never reached its pause")
        .unwrap();

    assert!(
        knobas_sync::config::delete(&pool, &id2, false)
            .await
            .unwrap()
    );
    sqlx::query(
        "insert into knobas.source_config
                (id, kind, display_name, base_url, auth_kind, cursor, backoff_until)
         values ($1, 'fake', 'Fake New 2', 'http://localhost', 'none', 'fresh-cursor', now() + interval '1 hour')",
    )
    .bind(&id2)
    .execute(&pool)
    .await
    .unwrap();

    let _ = release_tx.send(());
    let outcome = tokio::time::timeout(Duration::from_secs(30), run2)
        .await
        .expect("the second old run never ended")
        .unwrap();
    assert!(
        matches!(outcome, Err(knobas_sync::SyncError::Held(_))),
        "{outcome:?}"
    );
    let (cursor2, hold2): (Option<String>, Option<serde_json::Value>) =
        sqlx::query_as("select cursor, tombstone_hold from knobas.source_config where id = $1")
            .bind(&id2)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(cursor2.as_deref(), Some("fresh-cursor"));
    assert_eq!(hold2, None);
}
