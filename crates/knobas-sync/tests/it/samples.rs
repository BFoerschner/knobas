//! The sample battery (issue #443, M4.1): one row per poll per monitor.
//!
//! Spec #427: "At the end of every run of a source that emits `monitor`, the
//! engine appends one sample per live monitor (state, response time, taken
//! at) … Warn is derived from the response-time threshold setting at sample
//! time. Samples live in a knobas-owned table swept by the retention setting."
//!
//! **Why the engine and not the adapter.** A sample is knobas' own record of
//! what it saw, derived under a knobas setting, and the sentence above is
//! about *a source that emits `monitor`* rather than about Uptime Kuma. The
//! fake here declares that kind and the same `status_name` and
//! `response_time` paths the Kuma descriptor declares (`state`,
//! `response_time_ms`, #1224), so what these tests pin is the engine's
//! rule and not one adapter's payload shape.
//!
//! **Why a poll and not a change.** The Kuma adapter's cursor is a digest of
//! the last corpus (contract §4.2 E), so an unchanged Kuma emits nothing at
//! all -- and `a_poll_that_emits_nothing_still_samples_every_live_monitor` is
//! the test that says a timeseries built from emitted items would go silent on
//! exactly the monitors that are steadily up.
//!
//! **Every test here gets a database of its own**, which is not this crate's
//! usual arrangement (`tests/it/run.rs` and `tests/it/sweep.rs` share one and give
//! each test a unique source id). Two things in this file are **global** and
//! cannot be namespaced by a source id: `knobas.setting`, which one test
//! writes and another reads a default from, and `samples::prune`, which
//! deletes every sample past the horizon and would take a concurrent test's
//! back-dated fixture out from under it. `scratch_database` costs one `create
//! database` on the same server, not a second postmaster.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use chrono::{DateTime, Duration, Utc};
use knobas_source::{
    Capability, ConnectionInfo, Cursor, KindInfo, Sink, Source, SourceDescriptor, SourceError,
    SyncItem, WriteOp,
};
use knobas_sync::samples;
use sqlx::PgPool;

/// One monitor as a source currently reports it: a key, a state word, and a
/// reading in milliseconds. `None` for either is what Kuma's own absences
/// look like -- a state gauge that has not landed, and the `-1` sentinel the
/// adapter already carries as "no response time".
#[derive(Clone)]
struct Monitor {
    key: &'static str,
    state: Option<&'static str>,
    response_time_ms: Option<f64>,
    /// The kind this item is emitted under. `"monitor"` unless a test is
    /// about a source that emits more than one kind.
    kind: &'static str,
}

impl Monitor {
    fn up(key: &'static str, response_time_ms: f64) -> Self {
        Self {
            key,
            state: Some("up"),
            response_time_ms: Some(response_time_ms),
            kind: samples::KIND,
        }
    }

    fn of_kind(mut self, kind: &'static str) -> Self {
        self.kind = kind;
        self
    }
}

/// An adapter emitting whichever monitors it is currently told to, over the
/// kinds it is currently told to declare.
struct Monitors {
    id: String,
    corpus: Arc<Mutex<Vec<Monitor>>>,
    /// The kinds the descriptor declares. `["monitor"]` in every test but the
    /// negative control and the one about a source that emits two kinds.
    kinds: Vec<&'static str>,
    /// Whether the descriptor declares where a monitor's state lives. Kuma
    /// declares `state`; an adapter that declares nothing is a miss (#277).
    declares_state: bool,
    /// Whether this run should emit anything at all. The digest-cursor shape:
    /// battery clause 2 says an idle incremental run emits nothing and hands
    /// its cursor straight back.
    idle: Arc<Mutex<bool>>,
}

#[async_trait]
impl Source for Monitors {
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
            adapter_kind: "monitors".into(),
            name: "Monitors".into(),
            capabilities: Vec::<Capability>::new(),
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
            write_ops: Vec::new(),
            entity_kinds: self
                .kinds
                .iter()
                .map(|kind| KindInfo {
                    id: (*kind).to_owned(),
                    label: (*kind).to_owned(),
                    plural: (*kind).to_owned(),
                    monogram: "MO".into(),
                    full_sync_exhaustive: true,
                    refreshes: true,
                    title_stays_in_mirror: false,
                    searchable: true,
                })
                .collect(),
            config_schema: serde_json::json!({ "type": "object", "properties": {} }),
            payload_paths: if self.declares_state {
                self.kinds
                    .iter()
                    .map(|kind| knobas_source::KindPaths {
                        kind: (*kind).to_owned(),
                        status_name: vec![knobas_source::PayloadPath::of(["state"])],
                        response_time: vec![knobas_source::PayloadPath::of(["response_time_ms"])],
                        ..knobas_source::KindPaths::default()
                    })
                    .collect()
            } else {
                Vec::new()
            },
        }
    }

    async fn test_connection(&self) -> Result<ConnectionInfo, SourceError> {
        Ok(ConnectionInfo::default())
    }

    async fn sync(
        &self,
        cursor: Option<Cursor>,
        sink: &mut (dyn Sink + Send),
    ) -> Result<Cursor, SourceError> {
        if *self.idle.lock().unwrap() {
            // Battery clause 2: an idle incremental run emits nothing and
            // hands back the cursor it was given, byte for byte.
            return Ok(cursor.unwrap_or_else(|| r#"{"v":1}"#.to_owned()));
        }
        let corpus = self.corpus.lock().unwrap().clone();
        for monitor in &corpus {
            sink.item(SyncItem {
                entity: knobas_core::entity::EntityRef::new(&self.id, monitor.key),
                kind: monitor.kind.to_owned(),
                title: monitor.key.to_owned(),
                body_text: String::new(),
                author: None,
                updated_at: None,
                payload: serde_json::json!({
                    "id": monitor.key,
                    "state": monitor.state,
                    "response_time_ms": monitor.response_time_ms,
                }),
                web_url: None,
                deleted: false,
            })
            .await?;
        }
        Ok(r#"{"v":1}"#.to_owned())
    }

    async fn write(&self, _op: WriteOp) -> Result<knobas_source::WriteReceipt, SourceError> {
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

type Corpus = Arc<Mutex<Vec<Monitor>>>;
type Idle = Arc<Mutex<bool>>;

fn source_of(id: &str, kinds: &[&'static str], monitors: &[Monitor]) -> (Monitors, Corpus, Idle) {
    let corpus: Corpus = Arc::new(Mutex::new(monitors.to_vec()));
    let idle: Idle = Arc::new(Mutex::new(false));
    (
        Monitors {
            id: id.to_owned(),
            corpus: Arc::clone(&corpus),
            kinds: kinds.to_vec(),
            declares_state: true,
            idle: Arc::clone(&idle),
        },
        corpus,
        idle,
    )
}

fn source(id: &str, monitors: &[Monitor]) -> (Monitors, Corpus, Idle) {
    source_of(id, &[samples::KIND], monitors)
}

/// A migrated database this test shares with nobody. See the module header.
async fn pool(label: &str) -> PgPool {
    knobas_db::test_util::scratch_database(label)
        .await
        .pool(2)
        .await
        .expect("a pool on the scratch database")
}

/// Every sample of one monitor, oldest first: its state and its reading.
async fn taken(pool: &PgPool, entity_id: &str) -> Vec<(Option<String>, Option<i32>)> {
    sqlx::query_as(
        "select state, response_time_ms from knobas.monitor_sample
          where entity_id = $1 order by taken_at, id",
    )
    .bind(entity_id)
    .fetch_all(pool)
    .await
    .unwrap()
}

/// When `entity_id`'s newest sample was taken, by the database's clock.
async fn newest_taken_at(pool: &PgPool, entity_id: &str) -> DateTime<Utc> {
    sqlx::query_scalar("select max(taken_at) from knobas.monitor_sample where entity_id = $1")
        .bind(entity_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// Put one sample in the past, so retention has something to reach.
async fn back_date(pool: &PgPool, entity_id: &str, at: DateTime<Utc>) {
    sqlx::query("update knobas.monitor_sample set taken_at = $2 where entity_id = $1")
        .bind(entity_id)
        .bind(at)
        .execute(pool)
        .await
        .unwrap();
}

/// Make every sample two minutes old, so an unchanged state is past the
/// one-minute floor (#1190) on the next run.
async fn age_all(pool: &PgPool) {
    sqlx::query("update knobas.monitor_sample set taken_at = taken_at - interval '2 minutes'")
        .execute(pool)
        .await
        .unwrap();
}

// --- one row per poll per monitor -------------------------------------------

/// The headline: two runs, two samples for every monitor, and the reading of
/// the run they were taken in.
#[tokio::test]
async fn two_runs_append_one_sample_per_monitor_each() {
    let pool = pool("two_runs_append_one_samp").await;
    let id = "kuma".to_owned();
    let (src, corpus, _idle) = source(
        &id,
        &[Monitor::up("gitea", 35.0), Monitor::up("jira", 120.0)],
    );

    knobas_sync::run_once(&pool, &src, None).await.unwrap();
    age_all(&pool).await;
    corpus.lock().unwrap()[0].response_time_ms = Some(41.0);
    knobas_sync::run_once(&pool, &src, None).await.unwrap();

    assert_eq!(
        taken(&pool, &format!("{id}:gitea")).await,
        vec![
            (Some("up".to_owned()), Some(35)),
            (Some("up".to_owned()), Some(41)),
        ],
        "each poll leaves its own reading behind, in the order they were taken"
    );
    assert_eq!(
        taken(&pool, &format!("{id}:jira")).await,
        vec![
            (Some("up".to_owned()), Some(120)),
            (Some("up".to_owned()), Some(120)),
        ],
        "a monitor nothing changed about is sampled again once its last sample is a minute old"
    );
}

/// The digest-cursor case, and the reason samples are read off the mirror
/// rather than off the items a run emitted: an unchanged Uptime Kuma emits
/// **nothing** (contract §4.2 E), and a timeseries built from emissions would
/// go silent on exactly the monitors that are steadily up.
#[tokio::test]
async fn a_poll_that_emits_nothing_still_samples_every_live_monitor() {
    let pool = pool("a_poll_that_emits_nothin").await;
    let id = "kuma".to_owned();
    let (src, _corpus, idle) = source(&id, &[Monitor::up("gitea", 35.0)]);

    let first = knobas_sync::run_once(&pool, &src, None).await.unwrap();
    assert_eq!(first.upserted, 1);

    age_all(&pool).await;
    *idle.lock().unwrap() = true;
    let second = knobas_sync::run_once(&pool, &src, Some(r#"{"v":1}"#.to_owned()))
        .await
        .unwrap();
    assert_eq!(second.upserted, 0, "the poll emitted nothing");

    assert_eq!(
        taken(&pool, &format!("{id}:gitea")).await.len(),
        2,
        "an idle poll is still a poll, and the monitor was still up for it"
    );
}

/// The acceptance criterion's negative: a monitor the second run does not
/// publish gets no second sample.
///
/// The monitor simply leaves the corpus, which is the Kuma shape -- a paused
/// or deleted monitor stops appearing in `/metrics`. Both runs are full ones
/// (cursor `None`), so it is the engine's own exhaustive **sweep** that
/// tombstones what the run did not republish; the adapter emits no tombstone
/// of its own. Either route ends at `knobas.entity.deleted_at`, which
/// `sync.live_item` filters, and a tombstoned monitor is not a live one --
/// which is the whole of the criterion, held by the view rather than by a
/// rule anyone maintains.
#[tokio::test]
async fn a_monitor_the_second_run_does_not_publish_gets_no_second_sample() {
    let pool = pool("a_monitor_the_second_run").await;
    let id = "kuma".to_owned();
    let (src, corpus, _idle) = source(
        &id,
        &[Monitor::up("gitea", 35.0), Monitor::up("canary", 12.0)],
    );

    knobas_sync::run_once(&pool, &src, None).await.unwrap();
    age_all(&pool).await;
    corpus
        .lock()
        .unwrap()
        .retain(|monitor| monitor.key != "canary");
    knobas_sync::run_once(&pool, &src, None).await.unwrap();

    assert_eq!(
        taken(&pool, &format!("{id}:canary")).await.len(),
        1,
        "the vanished monitor keeps the history it had and gains nothing"
    );
    assert_eq!(
        taken(&pool, &format!("{id}:gitea")).await.len(),
        2,
        "and the one still there was sampled by both runs"
    );
}

/// The other half of the negative control, and the half a source emitting one
/// kind cannot witness: **only the monitors are sampled**, not everything the
/// source mirrored.
///
/// Uptime Kuma emits one kind, so a fixture shaped like it leaves the roster
/// read's `kind = 'monitor'` filter unwitnessed -- the descriptor gate above
/// would keep the test green with the filter gone, and the filter would keep
/// it green with the gate gone. Each masks the other exactly until a source
/// emits both, which spec #427's "a source that emits `monitor`" leaves open
/// and which is the only shape that tells them apart.
#[tokio::test]
async fn a_source_that_emits_two_kinds_samples_only_its_monitors() {
    let pool = pool("a_source_that_emits_two_k").await;
    let id = "kuma".to_owned();
    let (src, _corpus, _idle) = source_of(
        &id,
        &[samples::KIND, "ticket"],
        &[
            Monitor::up("gitea", 35.0),
            Monitor::up("PAY-231", 12.0).of_kind("ticket"),
        ],
    );

    knobas_sync::run_once(&pool, &src, None).await.unwrap();

    assert_eq!(
        taken(&pool, &format!("{id}:gitea")).await.len(),
        1,
        "the monitor was sampled"
    );
    assert!(
        taken(&pool, &format!("{id}:PAY-231")).await.is_empty(),
        "and the ticket beside it was not"
    );
}

// --- warn, and where it begins ----------------------------------------------

/// Warn is knobas', not Kuma's: a monitor answering slower than the threshold
/// is *up* to the source and *warn* to knobas, decided at sample time.
#[tokio::test]
async fn a_monitor_over_the_threshold_samples_as_warn() {
    let pool = pool("a_monitor_over_the_thres").await;
    let id = "kuma".to_owned();
    let (src, _corpus, _idle) = source(
        &id,
        &[
            Monitor::up("slow", samples::DEFAULT_THRESHOLD_MS as f64 + 1.0),
            Monitor::up("edge", samples::DEFAULT_THRESHOLD_MS as f64),
            Monitor::up("quick", 35.0),
        ],
    );

    knobas_sync::run_once(&pool, &src, None).await.unwrap();

    assert_eq!(
        taken(&pool, &format!("{id}:slow")).await,
        vec![(Some("warn".to_owned()), Some(1501))],
        "over the threshold is warn"
    );
    assert_eq!(
        taken(&pool, &format!("{id}:edge")).await,
        vec![(Some("up".to_owned()), Some(1500))],
        "*at* the threshold is not over it"
    );
    assert_eq!(
        taken(&pool, &format!("{id}:quick")).await,
        vec![(Some("up".to_owned()), Some(35))],
        "and a quick answer is up"
    );
}

/// A monitor that is down stays down however fast it answered: warn is a
/// *worse* reading of an otherwise healthy monitor, never a milder one of a
/// broken monitor (`CONTEXT.md`'s rollup order is down > warn > up).
#[tokio::test]
async fn a_down_monitor_is_never_softened_to_warn() {
    let pool = pool("a_down_monitor_is_never_").await;
    let id = "kuma".to_owned();
    let (src, _corpus, _idle) = source(
        &id,
        &[Monitor {
            key: "gitea",
            state: Some("down"),
            response_time_ms: Some(9000.0),
            kind: samples::KIND,
        }],
    );

    knobas_sync::run_once(&pool, &src, None).await.unwrap();

    assert_eq!(
        taken(&pool, &format!("{id}:gitea")).await,
        vec![(Some("down".to_owned()), Some(9000))]
    );
}

/// ADR-0007's miss, both halves of it: a state the declaration does not
/// resolve is null rather than a guess, and the row is written anyway --
/// because "knobas polled and could not tell" is a fact about that minute and
/// a hole in the bar would say nothing happened.
#[tokio::test]
async fn a_monitor_whose_state_does_not_resolve_is_sampled_as_a_miss() {
    let pool = pool("a_monitor_whose_state_do").await;
    let id = "kuma".to_owned();
    let (src, _corpus, _idle) = source(
        &id,
        &[
            Monitor {
                key: "unlit",
                state: None,
                response_time_ms: None,
                kind: samples::KIND,
            },
            Monitor {
                key: "unknown",
                state: Some("bewildered"),
                response_time_ms: Some(35.0),
                kind: samples::KIND,
            },
        ],
    );

    knobas_sync::run_once(&pool, &src, None).await.unwrap();

    assert_eq!(
        taken(&pool, &format!("{id}:unlit")).await,
        vec![(None, None)],
        "a monitor whose first beat has not landed is a row with nothing in it"
    );
    assert_eq!(
        taken(&pool, &format!("{id}:unknown")).await,
        vec![(None, Some(35))],
        "a word knobas has no meaning for is a miss, not a new state"
    );
}

/// An adapter that declares no `status_name` path misses on every monitor: the
/// engine reads the declaration and never the key (#277, ADR-0007), so a
/// source that says nothing about where its state lives gets stateless
/// samples rather than a lucky guess. The same holds of its reading since
/// #1224: no `response_time` declared, no reading taken.
#[tokio::test]
async fn a_source_declaring_no_state_path_samples_no_state() {
    let pool = pool("a_source_declaring_no_st").await;
    let id = "kuma".to_owned();
    let corpus: Corpus = Arc::new(Mutex::new(vec![Monitor::up("gitea", 35.0)]));
    let src = Monitors {
        id: id.clone(),
        corpus,
        kinds: vec![samples::KIND],
        declares_state: false,
        idle: Arc::new(Mutex::new(false)),
    };

    knobas_sync::run_once(&pool, &src, None).await.unwrap();

    assert_eq!(
        taken(&pool, &format!("{id}:gitea")).await,
        vec![(None, None)],
        "the payload says `state` and `response_time_ms`, the descriptor does not, and the \
         engine reads the descriptor"
    );
}

// --- retention --------------------------------------------------------------

/// The sweep takes what is older than the setting and nothing younger -- the
/// observation-sweep shape (`knobas_app::time::passive::prune`), with the
/// horizon handed in so a fixture can place it.
#[tokio::test]
async fn the_sweep_takes_samples_older_than_retention_and_nothing_younger() {
    let pool = pool("the_sweep_takes_samples_").await;
    let id = "kuma".to_owned();
    let (src, _corpus, _idle) = source(&id, &[Monitor::up("gitea", 35.0)]);
    let entity = format!("{id}:gitea");

    knobas_sync::run_once(&pool, &src, None).await.unwrap();
    // The sweep's clock is the first sample's stamp: the second is younger.
    let now = newest_taken_at(&pool, &entity).await;
    back_date(
        &pool,
        &entity,
        now - Duration::days(samples::DEFAULT_RETENTION_DAYS) - Duration::hours(1),
    )
    .await;
    knobas_sync::run_once(&pool, &src, None).await.unwrap();

    let taken_rows = samples::prune(&pool, now).await.unwrap();

    assert_eq!(taken_rows, 1, "one sample was past the horizon");
    assert_eq!(
        taken(&pool, &entity).await.len(),
        1,
        "and the one inside it is still there"
    );
}

/// A sweep on a database with nothing old enough deletes nothing, which is
/// the direction that would otherwise go unnoticed: a cutoff computed the
/// wrong way round takes the whole table and every other test here would
/// still pass.
#[tokio::test]
async fn a_sweep_with_nothing_past_the_horizon_takes_nothing() {
    let pool = pool("a_sweep_with_nothing_pas").await;
    let id = "kuma".to_owned();
    let (src, _corpus, _idle) = source(&id, &[Monitor::up("gitea", 35.0)]);

    knobas_sync::run_once(&pool, &src, None).await.unwrap();
    let before = taken(&pool, &format!("{id}:gitea")).await.len();

    // Swept at the sample's own stamp, so a cutoff on either side of it shows.
    samples::prune(&pool, newest_taken_at(&pool, &format!("{id}:gitea")).await)
        .await
        .unwrap();

    assert_eq!(
        taken(&pool, &format!("{id}:gitea")).await.len(),
        before,
        "today's samples are not what ninety days of retention is about"
    );
}

// --- a sample on a state change, otherwise at most once a minute (#1190) -----

/// A different state is sampled whatever the last sample's age.
#[tokio::test]
async fn a_different_state_is_sampled_at_once() {
    let pool = pool("a_different_state_is_sam").await;
    let id = "kuma".to_owned();
    let (src, corpus, _idle) = source(&id, &[Monitor::up("gitea", 35.0)]);
    let gitea = format!("{id}:gitea");

    knobas_sync::run_once(&pool, &src, None).await.unwrap();
    corpus.lock().unwrap()[0].state = Some("down");
    knobas_sync::run_once(&pool, &src, None).await.unwrap();
    corpus.lock().unwrap()[0].state = Some("up");
    knobas_sync::run_once(&pool, &src, None).await.unwrap();

    let states: Vec<Option<String>> = taken(&pool, &gitea)
        .await
        .into_iter()
        .map(|(state, _)| state)
        .collect();
    assert_eq!(
        states,
        vec![
            Some("up".to_owned()),
            Some("down".to_owned()),
            Some("up".to_owned())
        ],
        "each transition is a row, seconds after the last one"
    );
}

/// The alert still opens and closes on the run that sees the transition, with
/// every run inside the one-minute floor.
#[tokio::test]
async fn an_alert_opens_and_closes_on_the_run_that_sees_the_transition() {
    let pool = pool("an_alert_opens_and_close").await;
    let id = "kuma".to_owned();
    let (src, corpus, _idle) = source(&id, &[Monitor::up("gitea", 35.0)]);
    let gitea = format!("{id}:gitea");
    let open = || async {
        sqlx::query_scalar::<_, i64>(
            "select count(*) from knobas.monitor_alert where entity_id = $1 and closed_at is null",
        )
        .bind(&gitea)
        .fetch_one(&pool)
        .await
        .unwrap()
    };

    knobas_sync::run_once(&pool, &src, None).await.unwrap();
    corpus.lock().unwrap()[0].state = Some("down");
    knobas_sync::run_once(&pool, &src, None).await.unwrap();
    assert_eq!(
        open().await,
        1,
        "down opens an alert on the run that sees it"
    );

    knobas_sync::run_once(&pool, &src, None).await.unwrap();
    assert_eq!(open().await, 1, "a skipped sample leaves it standing");

    corpus.lock().unwrap()[0].state = Some("up");
    knobas_sync::run_once(&pool, &src, None).await.unwrap();
    assert_eq!(open().await, 0, "up closes it on the run that sees it");
}
