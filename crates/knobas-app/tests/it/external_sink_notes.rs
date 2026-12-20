//! **What an external adapter's sync tells the engine beside its items,
//! through the registry and the sync engine** (#2653): a run handed a
//! cursor that says it walked a kind whole retires the items of that kind
//! it did not hand, and a run that says what the source left out puts its
//! last line on the source's row. And where a removal is held back on a cursor
//! the component cannot go on from, *Accept removal* carries it out all the
//! same (#3145). Every assertion is on a stored row.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use knobas_app::sources::Registry;
use knobas_source::instance::SourceInstance;
use knobas_sync::run_log::{self, SyncOutcome};
use knobas_sync::scheduler::{
    Accepted, AdapterRegistry, RunConnections, Scheduler, SchedulerDeps, SyncEvents, TriggerError,
};
use sqlx::PgPool;

use crate::external_adapter_install::scratch;

fn fixture(id: &str, config: serde_json::Value) -> Box<dyn knobas_source::Source> {
    Registry::with_external(vec![knobas_wasm_host::load_fixture()])
        .build(SourceInstance {
            id: id.to_owned(),
            kind: "wasm-fixture".to_owned(),
            display_name: "Harbour surveys".to_owned(),
            base_url: String::new(),
            auth: None,
            secret: None,
            account: None,
            config,
        })
        .unwrap_or_else(|e| panic!("the registry must build the fixture: {e:?}"))
}

async fn retired(pool: &PgPool, entity: &str) -> bool {
    let (deleted,): (Option<chrono::DateTime<chrono::Utc>>,) =
        sqlx::query_as("select deleted_at from knobas.entity where id = $1")
            .bind(entity)
            .fetch_one(pool)
            .await
            .unwrap();
    deleted.is_some()
}

/// The fixture's cursor counts the items handed, so `"5"` is past the three
/// surveys, the pipeline and the run. With `survey-2` deleted at the
/// source, a run from there hands neither it nor the surveys before the
/// cursor, and retires nothing; the same run asked to walk the surveys
/// whole hands the two left, says so, and the engine retires `survey-2`.
/// The pages it did not hand are of a kind it did not walk whole, and stay.
#[tokio::test]
async fn a_run_under_a_cursor_that_walked_a_kind_whole_retires_what_it_did_not_hand() {
    let (pool, _connector) = scratch("sink-notes-walked-whole").await;
    let id = "harbour";
    knobas_sync::run_once(&pool, fixture(id, serde_json::json!({})).as_ref(), None)
        .await
        .expect("the full sync runs");
    // Past the run's own timestamp, so the sweep can tell this run's rows.
    tokio::time::sleep(Duration::from_millis(1100)).await;

    let deleted = serde_json::json!({ "deleted": "survey-2" });
    let run = knobas_sync::run_once(&pool, fixture(id, deleted).as_ref(), Some("5".into()))
        .await
        .expect("the incremental run runs");
    assert_eq!(run.swept, 0);
    assert!(!retired(&pool, "harbour:survey-2").await);

    let whole = serde_json::json!({ "deleted": "survey-2", "walk_whole": "survey" });
    let run = knobas_sync::run_once(&pool, fixture(id, whole).as_ref(), Some("5".into()))
        .await
        .expect("the run that walked the surveys whole runs");
    assert_eq!(run.swept, 1, "{run:?}");
    assert!(retired(&pool, "harbour:survey-2").await);
    for kept in ["survey-1", "survey-3", "page-handbook", "pipeline-1"] {
        assert!(!retired(&pool, &format!("harbour:{kept}")).await, "{kept}");
    }
}

struct Connections(knobas_db::embedded::Connector);

#[async_trait]
impl RunConnections for Connections {
    async fn open(&self) -> Result<sqlx::PgConnection, sqlx::Error> {
        self.0.connect().await
    }
}

struct Quiet;

impl SyncEvents for Quiet {
    fn sync_state(&self, _: knobas_sync::SourceSyncStatus) {}
    fn source_health(&self, _: knobas_sync::config::CredentialHealth) {}
    fn activity_new(&self, _: knobas_core::activity::ActivityRow) {}
}

/// What became of a source of `adapter` whose removal of `survey-2` is held
/// back on a cursor the component refuses, once the reader pressed *Backfill*
/// and then *Accept removal*: how the accept's run ended, whether the survey
/// is retired, the hold that stands (accepted or not), and the line on the
/// source's row.
async fn accepted_on_a_refused_cursor(
    label: &str,
    adapter: knobas_wasm_host::WasmAdapter,
) -> (Option<SyncOutcome>, bool, Option<bool>, Option<String>) {
    let (pool, connector) = scratch(label).await;
    let id = "harbour";
    let config = serde_json::json!({
        "deleted": "survey-2", "refuses_position": "the server no longer has journal 5",
    });
    let source = knobas_sync::config::InsertConfig {
        id: id.to_owned(),
        adapter_kind: "wasm-fixture".to_owned(),
        display_name: "Harbour surveys".to_owned(),
        base_url: String::new(),
        auth_kind: knobas_sync::config::AuthKind::None,
        config,
        sync_interval_secs: 86_400,
        enabled: true,
        sync_by_hand: false,
    };
    knobas_sync::config::insert(&pool, &source).await.unwrap();
    // The mirror as a sync before the deletion left it.
    knobas_sync::run_once(&pool, fixture(id, serde_json::json!({})).as_ref(), None)
        .await
        .expect("the full sync runs");
    let hold = serde_json::json!({
        "kind": "survey", "plural": "surveys", "tombstones": 1, "live": 3, "accepted": false,
    });
    sqlx::query("update knobas.source_config set tombstone_hold = $2 where id = $1")
        .bind(id)
        .bind(&hold)
        .execute(&pool)
        .await
        .unwrap();

    let hour = Duration::from_secs(3600);
    let scheduler = Scheduler::start(SchedulerDeps {
        pool: pool.clone(),
        connections: Arc::new(Connections(connector.clone())),
        registry: Arc::new(Registry::with_external(vec![adapter])),
        secrets: Arc::new(knobas_secrets::MemoryStore::new()),
        events: Arc::new(Quiet),
        timing: knobas_sync::scheduler::SchedulerTiming {
            startup_delay: hour,
            tick: hour,
            shutdown_grace: knobas_sync::scheduler::SHUTDOWN_GRACE,
        },
        quit: knobas_sync::scheduler::Quit::default(),
    })
    .await
    .expect("a scheduler");
    let backfill = scheduler.backfill(id).await;
    assert!(
        matches!(backfill, Err(TriggerError::HoldStands)),
        "{backfill:?}"
    );
    let shown = serde_json::from_value(hold).unwrap();
    let Ok(Accepted::Run(run)) = scheduler.accept_tombstones(id, &shown).await else {
        panic!("the accept starts a run");
    };
    let outcome = tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            let row = run_log::get(&pool, run).await.unwrap().expect("the run");
            if row.finished_at.is_some() {
                break row.outcome;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the accept's run ends");
    // Past what the run's ending still writes: the health, and an accept it
    // takes back. The shutdown closes the scheduler's pool, so what it left is
    // read through another.
    scheduler.shutdown().await;
    let pool = connector.pool(1).await.unwrap();
    let health = knobas_sync::config::health_of(&pool, id).await.unwrap();
    let health = health.expect("the source");
    (
        outcome,
        retired(&pool, "harbour:survey-2").await,
        health.hold.map(|hold| hold.accepted),
        health.detail,
    )
}

/// **The way out of a hold on a cursor the adapter refuses** (#3145): the
/// accept's one run reads the source from the top and retires what the reader
/// accepted, and the row says so.
#[tokio::test(flavor = "multi_thread")]
async fn an_accept_carries_the_removal_out_past_a_cursor_the_component_refuses() {
    let current = knobas_wasm_host::load_fixture();
    let ended = accepted_on_a_refused_cursor("refused-cursor", current).await;
    let row = "read from the top, the adapter could not go on from the stored position: the server \
               no longer has journal 5";
    assert_eq!(
        ended,
        (Some(SyncOutcome::Ok), true, None, Some(row.to_owned()))
    );
}

/// A component built before 1.22.0 can't say that the cursor is the trouble.
/// Its accept fails as it always did, removes nothing, and waits again.
#[tokio::test(flavor = "multi_thread")]
async fn a_component_before_1_22_stays_held_on_a_cursor_it_refuses() {
    let older = knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component_v1_21());
    let (outcome, retired, hold, _) =
        accepted_on_a_refused_cursor("refused-cursor-older", older).await;
    assert_eq!(
        (outcome, retired, hold),
        (Some(SyncOutcome::Error), false, Some(false))
    );
}
