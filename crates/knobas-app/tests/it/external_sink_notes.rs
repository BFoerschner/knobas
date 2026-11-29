//! **What an external adapter's sync tells the engine beside its items,
//! through the registry and the sync engine** (#2653): a run handed a
//! cursor that says it walked a kind whole retires the items of that kind
//! it did not hand, and a run that says what the source left out puts its
//! last line on the source's row. Every assertion is on a stored row.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use knobas_app::sources::Registry;
use knobas_source::instance::SourceInstance;
use knobas_sync::scheduler::{AdapterRegistry, RunConnections, SchedulerDeps, SyncEvents};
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
    fn sync_state(&self, _status: knobas_sync::SourceSyncStatus) {}
    fn source_health(&self, _health: knobas_sync::CredentialHealth) {}
    fn activity_new(&self, _row: knobas_core::activity::ActivityRow) {}
}

const BOARDS: &str = "boards unavailable: the licence does not cover them (403)";
const LOGS: &str = "crane logs unavailable: this account may not read them (403)";

/// A run the scheduler makes, as the app's are, of a source whose fixture
/// says two lines: the source's row shows the last, beside an `ok` health.
/// The next run, which says none, clears it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_run_that_says_what_it_left_out_puts_its_last_line_on_the_source_s_row() {
    let (pool, connector) = scratch("sink-notes-left-out").await;
    knobas_sync::config::insert(
        &pool,
        &knobas_sync::config::InsertConfig {
            id: "harbour".to_owned(),
            adapter_kind: "wasm-fixture".to_owned(),
            display_name: "Harbour surveys".to_owned(),
            base_url: String::new(),
            auth_kind: knobas_sync::config::AuthKind::None,
            config: serde_json::json!({ "left_out": [BOARDS, LOGS] }),
            sync_interval_secs: 86_400,
            enabled: true,
            sync_by_hand: false,
        },
    )
    .await
    .expect("the source row is written");
    let registry: Arc<dyn AdapterRegistry> = Arc::new(Registry::with_external(vec![
        knobas_wasm_host::load_fixture(),
    ]));
    let scheduler = knobas_sync::scheduler::Scheduler::start(SchedulerDeps {
        pool: pool.clone(),
        connections: Arc::new(Connections(connector.clone())),
        registry,
        secrets: Arc::new(knobas_secrets::MemoryStore::new()),
        events: Arc::new(Quiet),
        timing: knobas_sync::scheduler::SchedulerTiming {
            startup_delay: Duration::from_secs(3600),
            tick: Duration::from_secs(3600),
            shutdown_grace: knobas_sync::scheduler::SHUTDOWN_GRACE,
        },
        quit: knobas_sync::scheduler::Quit::default(),
    })
    .await
    .expect("a scheduler");

    scheduler
        .sync_after_write("harbour")
        .await
        .expect("the source syncs")
        .expect("a run was made");
    let row = knobas_sync::config::get(&pool, "harbour")
        .await
        .unwrap()
        .expect("the source's row");
    assert_eq!(row.health.state, knobas_sync::AuthState::Ok);
    assert_eq!(row.health.detail.as_deref(), Some(LOGS));

    sqlx::query("update knobas.source_config set config = '{}' where id = 'harbour'")
        .execute(&pool)
        .await
        .unwrap();
    scheduler
        .sync_after_write("harbour")
        .await
        .expect("the source syncs")
        .expect("a run was made");
    let row = knobas_sync::config::get(&pool, "harbour")
        .await
        .unwrap()
        .expect("the source's row");
    assert_eq!(
        row.health.detail, None,
        "a run that left nothing out clears it"
    );
    scheduler.shutdown().await;
}
