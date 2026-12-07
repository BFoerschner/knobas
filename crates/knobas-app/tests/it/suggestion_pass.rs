//! The detection pass is one at a time and never on the UI pool (#745).
//!
//! Before #745 every finished sync started a pass on the UI pool, with
//! nothing stopping the next: five sources syncing held all five UI
//! connections for minutes. These pin the three properties that ended that:
//! requests coalesce, a pass takes no UI connection, and a statement that runs
//! past the pass's limit is cancelled and reported rather than waited out.
//!
//! And since #1485, who asks: the sync scheduler, after a run that ends OK
//! with something for a pass to read, on the one pass bring-up built,
//! without waiting for it.

use std::sync::Arc;
use std::time::Duration;

use knobas_app::suggestion_pass::SuggestionPass;
use knobas_sync::scheduler::RunConnections;
use sqlx::PgPool;

/// A database of this test's own, behind a UI-sized pool.
async fn scratch(label: &str, ui_connections: u32) -> (knobas_db::embedded::Connector, PgPool) {
    let connector = knobas_db::test_util::scratch_database(label).await;
    let pool = connector.pool(ui_connections).await.unwrap();
    (connector, pool)
}

/// `items` mirrored tickets that all read alike, so a pass proposes every
/// pair and its similarity batches take real time.
async fn corpus(pool: &PgPool, items: i32) {
    sqlx::query(
        "insert into knobas.entity (id, kind, title)
         select 'jira:PAY-' || g, 'ticket', 'payout retry storm ' || g
           from generate_series(1, $1) g",
    )
    .bind(items)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "insert into sync.item (entity_id, source_id, kind, title, body_text, payload)
         select id, 'jira', 'ticket', title,
                'the payout retry storm floods the ledger with duplicate transfers', '{}'
           from knobas.entity",
    )
    .execute(pool)
    .await
    .unwrap();
}

/// A statement that runs past the pass's limit is cancelled by the server:
/// the pass gives up and says why, the UI pool is untouched, and the next pass
/// under a sane limit finishes the work.
#[tokio::test]
async fn a_pass_past_its_statement_timeout_is_cancelled_and_the_next_one_finishes() {
    let (connector, pool) = scratch("pass_timeout", 1).await;
    corpus(&pool, 300).await;
    let held = pool.acquire().await.unwrap();

    struct Direct(knobas_db::embedded::Connector);
    #[async_trait::async_trait]
    impl RunConnections for Direct {
        async fn open(&self) -> Result<sqlx::PgConnection, sqlx::Error> {
            self.0.connect().await
        }
    }
    let hurried = SuggestionPass::new(
        Arc::new(Direct(connector.clone())),
        Duration::from_millis(1),
    );
    let refusal = tokio::time::timeout(Duration::from_secs(20), hurried.run())
        .await
        .expect("a cancelled pass answers rather than hangs")
        .unwrap_err();
    assert!(
        refusal.message.contains("ran past its"),
        "the refusal names the limit: {}",
        refusal.message
    );
    assert_eq!(pool.size(), 1, "the UI pool is untouched");
    drop(held);

    let patient = SuggestionPass::new(Arc::new(Direct(connector)), Duration::from_secs(60));
    patient
        .run()
        .await
        .expect("the same corpus under a sane limit");
}

/// A mock source added under `config`, the engine brought up the way the app
/// does (`sources::bring_up`) and handed `pass`, and one manual sync of it run
/// to its end. Answers once the run has ended and every pass its ending
/// requested has finished, with the outcome the run recorded.
///
/// Nothing here calls [`SuggestionPass::run`]: whatever pass runs is one the
/// scheduler asked for.
fn sync_through_bring_up(
    label: &str,
    config: serde_json::Value,
) -> (PgPool, SuggestionPass, Option<knobas_sync::SyncOutcome>) {
    use knobas_sync::SyncTrigger;
    use knobas_sync::progress::{ProgressSink, SyncPhase, SyncProgress};

    struct Ending(std::sync::Mutex<Option<tokio::sync::oneshot::Sender<()>>>);
    impl ProgressSink for Ending {
        fn report(&self, progress: SyncProgress) {
            if !matches!(progress.phase, SyncPhase::Finished | SyncPhase::Failed) {
                return;
            }
            if let Some(done) = self
                .0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take()
            {
                let _ = done.send(());
            }
        }
    }

    let app = tauri::test::mock_builder()
        .build(tauri::test::mock_context(tauri::test::noop_assets()))
        .expect("a mock app");
    let handle = app.handle().clone();
    // `block_in_place` first: `block_on` from inside the test's runtime panics.
    tokio::task::block_in_place(|| {
        tauri::async_runtime::block_on(async move {
            let (connector, pool) = scratch(label, 2).await;
            let secrets: Arc<dyn knobas_secrets::SecretStore> =
                Arc::new(knobas_secrets::MemoryStore::new());
            let registry = knobas_app::sources::Registry::default();
            let input: knobas_app::sources::NewSource = serde_json::from_value(serde_json::json!({
                "id": "mock",
                "adapter_kind": "mock",
                "display_name": "Tidewater",
                "base_url": "https://mock.example.invalid",
                "auth_kind": "Pat",
                "config": config,
                "secret": { "value": "a token the mock never sees" },
                "sync_interval_secs": 900,
                "enabled": true,
            }))
            .unwrap();
            knobas_app::sources::crud::add(&pool, &secrets, &registry, input)
                .await
                .expect("the mock source is added");

            let pass = SuggestionPass::beside(&pool);
            let state = knobas_app::sources::bring_up(
                &handle,
                knobas_app::sources::BringUp {
                    pool: pool.clone(),
                    sync_pool: connector.pool(2).await.unwrap(),
                    connections: connector,
                    secrets,
                    registry,
                    suggestions: pass.clone(),
                },
            )
            .await
            .expect("bring-up over the scratch database");

            let (done, ended) = tokio::sync::oneshot::channel();
            state
                .scheduler
                .trigger(
                    "mock",
                    SyncTrigger::Manual,
                    Some(Arc::new(Ending(std::sync::Mutex::new(Some(done))))),
                )
                .await
                .expect("the run starts");
            ended.await.expect("the run reports its ending");
            tokio::time::timeout(Duration::from_secs(60), pass.idle())
                .await
                .expect("the pass the run's ending requested finishes");
            let outcome = knobas_sync::scheduler::status_for(&pool, "mock")
                .await
                .unwrap()
                .and_then(|status| status.last_outcome);
            state.scheduler.shutdown().await;
            (pool, pass, outcome)
        })
    })
}

async fn proposed(pool: &PgPool) -> i64 {
    sqlx::query_scalar("select count(*) from knobas.proposed_link")
        .fetch_one(pool)
        .await
        .unwrap()
}

/// The audit's finding (#1485): with the room tray gone nothing asked for a
/// pass, and Proposed links never grew. A sync run that ends OK now asks, on
/// the pass bring-up was handed, never one of the scheduler's own.
#[tokio::test(flavor = "multi_thread")]
async fn a_sync_that_ends_ok_proposes_links_without_anyone_asking() {
    let (pool, pass, outcome) = sync_through_bring_up("pass_after_sync_ok", serde_json::json!({}));
    assert_eq!(outcome, Some(knobas_sync::SyncOutcome::Ok));
    assert!(
        proposed(&pool).await > 0,
        "the Tidewater corpus the run brought in matches the rules, and no \
         pass proposed anything"
    );
    assert!(
        pass.passes() >= 1,
        "the pass that ran is not the one bring-up was handed, so the process \
         holds a second pass that could run beside it"
    );
}

/// A run that fails changed nothing a rule could match: it asks for no pass.
#[tokio::test(flavor = "multi_thread")]
async fn a_sync_that_fails_requests_no_pass() {
    let (pool, pass, outcome) = sync_through_bring_up(
        "pass_after_sync_failed",
        serde_json::json!({ "fault": "unreachable" }),
    );
    assert!(
        outcome.is_some_and(|outcome| outcome != knobas_sync::SyncOutcome::Ok),
        "the faulted mock's run must fail for this test to mean anything: {outcome:?}"
    );
    assert_eq!(pass.passes(), 0, "a failed run requested a pass");
    assert_eq!(proposed(&pool).await, 0);
}
