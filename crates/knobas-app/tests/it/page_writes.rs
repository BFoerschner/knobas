//! **Writes from an adapter page** (#2748, #2749, spec #2719, ADR-0066):
//! the fixture loaded into the registry, a source of it with its yard on and
//! its clock pinned, under a scheduler started as the app starts it. A row's
//! action is queued as the page queues it, through `submit_in_background`,
//! and goes through the write queue like every other write: it is sent, its
//! item is read back, and the page's next read shows the state it set.

use knobas_app::sources::{SourcesState, write_queue};
use knobas_core::write_queue::WriteState;
use knobas_source::page::PageAddress;
use knobas_source::table::TableRow;
use knobas_source::view::{Block, SourceView, ViewValue};
use serde_json::json;

use crate::refresh::{finished_runs, run_after, scheduled, settled, until};

pub(crate) const PAGE: &str = "wasm-fixture:survey-desk";

/// One source of the fixture, `yard`, with its yard on at noon.
pub(crate) async fn yard(name: &str) -> SourcesState {
    let adapter = knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component());
    let registry = knobas_app::sources::Registry::default();
    registry.add(adapter).expect("the fixture's kind is free");
    let (state, _heard) = scheduled(
        name,
        registry,
        "wasm-fixture",
        &[(
            "yard",
            json!({ "lanes": true, "now": "2026-12-01T12:00:00Z" }),
        )],
    )
    .await;
    state
}

pub(crate) async fn read(state: &SourcesState, address: &PageAddress) -> SourceView {
    read_on(state, "yard", address).await
}

/// [`read`] on source `id`.
pub(crate) async fn read_on(state: &SourcesState, id: &str, address: &PageAddress) -> SourceView {
    let view = knobas_app::sources::crud::page_view(
        &state.pool,
        &state.secrets,
        &state.registry,
        &state.live,
        id,
        address,
    )
    .await
    .expect("the read answers")
    .expect("the fixture has the page");
    // Its held copy is written behind the answer (#3056).
    state.live.settled().await;
    view
}

pub(crate) fn rows(view: &SourceView) -> Vec<TableRow> {
    match view.sections[0].blocks.last() {
        Some(Block::Table { rows, .. }) => rows.clone(),
        other => panic!("a table last: {other:?}"),
    }
}

pub(crate) fn state_of(row: &TableRow) -> &str {
    match &row.cells[0] {
        Some(ViewValue::State { word, .. }) => word,
        other => panic!("a state first: {other:?}"),
    }
}

/// The write a row's action queues, as the shell builds it from the action:
/// its fixed `id`, against the row's item.
pub(crate) fn act(row: &TableRow, at: usize) -> serde_json::Value {
    let action = &row.actions[at];
    json!({ "SourceAction": {
        "entity": action.entity.clone().or_else(|| row.entity.clone()).expect("an item"),
        "id": action.values["id"],
        "fields": {},
    } })
}

/// **A row's action goes through the write queue** (#2748): the write is
/// queued against the row's item, sent, and its item read back, so the
/// mirror holds the state it set; the page's next read shows it on the row,
/// with the action that state takes.
#[tokio::test(flavor = "multi_thread")]
async fn a_row_s_action_is_queued_against_its_item_and_the_next_read_shows_it() {
    let state = yard("page_writes_row").await;
    let first = PageAddress::new(PAGE, "");
    let running = rows(&read(&state, &first).await)
        .into_iter()
        .find(|r| state_of(r) == "running")
        .expect("a running transfer at noon");
    assert_eq!(running.actions[0].label, "Pause");

    let queued = write_queue::submit_in_background(&state, act(&running, 0))
        .await
        .expect("queued");
    let entity = running.entity.clone().unwrap();
    assert_eq!(
        queued.entity_id, entity,
        "ordered and held against its item"
    );
    assert_eq!(settled(&state, queued.id).await, WriteState::Sent);
    run_after(&state.pool, "yard", queued.id).await;

    let mirrored: Option<String> =
        sqlx::query_scalar("select payload->>'state' from sync.live_item where entity_id = $1")
            .bind(&entity)
            .fetch_optional(&state.pool)
            .await
            .unwrap();
    assert_eq!(
        mirrored.as_deref(),
        Some("paused"),
        "read back into the mirror"
    );

    let row = rows(&read(&state, &first).await)
        .into_iter()
        .find(|r| r.key == running.key)
        .expect("still held");
    assert_eq!(state_of(&row), "paused");
    assert_eq!(row.actions[0].label, "Resume");
    state.scheduler.shutdown().await;
}

/// Where [`movable`]'s yard starts (#2921): a quarter past noon, a fixed
/// instant, never the wall clock. Which transfer has failed there, and
/// whether its retry rests within a test's walk, follow from the instant:
/// started at the wall clock, a retry walked into the scheduled channel's
/// stop or a lane's inspection at some minutes of each hour and stayed
/// `waiting`. From here the scheduled channel runs until 12:20 and no lane
/// is under inspection until 12:40.
const MOVABLE_AT: &str = "2026-12-01T12:15:00Z";

/// One source of the fixture, `yard`, its yard on at [`MOVABLE_AT`] and its
/// clock movable (#2790). The mirror's expiry reads the wall clock, which
/// stands days past that instant, so the source keeps every finished
/// transfer forever: a transfer that comes to rest is kept, whatever the
/// day the test runs.
pub(crate) async fn movable(name: &str) -> SourcesState {
    movable_on(knobas_db::test_util::scratch_database(name).await).await
}

/// [`movable`] over the database `connector` reaches, for a test that reads
/// it whole too (a backup, #2883).
pub(crate) async fn movable_on(connector: knobas_db::embedded::Connector) -> SourcesState {
    let adapter = knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component());
    let registry = knobas_app::sources::Registry::default();
    registry.add(adapter).expect("the fixture's kind is free");
    let now = MOVABLE_AT;
    let (state, _heard) = crate::refresh::scheduled_on(
        connector,
        registry,
        "wasm-fixture",
        &[(
            "yard",
            json!({ "lanes": true, "now": now, "kept_script": true }),
        )],
    )
    .await;
    for rest in ["done", "failed", "removed", "aborted"] {
        knobas_sync::expiry::set_keep(
            &state.pool,
            "yard",
            "transfer",
            &knobas_sync::expiry::KeepScope::Source,
            rest,
            Some(knobas_source::expiry::Keep::Forever),
        )
        .await
        .expect("a keep time is set");
    }
    state
}

/// Move the yard's clock `secs` seconds past its pinned instant, through
/// the app's own command: the fixture keeps the lead in its kept memory,
/// which a changed `"now"` would start anew, and the writes with it.
pub(crate) async fn ahead(state: &SourcesState, secs: i64) {
    let kept = knobas_app::sources::crud::reachable_transitions(
        &state.pool,
        &state.secrets,
        &state.registry,
        &state.live,
        &format!("yard:kept:set yard-ahead {secs}"),
    )
    .await
    .expect("the script runs");
    assert_eq!(kept, ["ok"]);
}

/// The verbs the activity stream holds for write `id`, oldest first: its
/// echo. Shared by the page's write tests (#2814).
pub(crate) async fn echoes(state: &SourcesState, id: i64) -> Vec<String> {
    sqlx::query_scalar(
        "select verb from knobas.activity where (detail->>'write_id')::bigint = $1 order by id",
    )
    .bind(id)
    .fetch_all(&state.pool)
    .await
    .unwrap()
}

pub(crate) async fn mirrored(state: &SourcesState, entity: &str) -> Option<String> {
    sqlx::query_scalar("select payload->>'state' from sync.live_item where entity_id = $1")
        .bind(entity)
        .fetch_optional(&state.pool)
        .await
        .unwrap()
}

/// **A retried transfer walks on and rests** (#2790): the write keeps its
/// instant, not a state, so as the clock moves the transfer walks its
/// steps from there and comes to rest `done`, through the page, a run and a
/// refresh alike. Before, it stayed `running` for good.
#[tokio::test(flavor = "multi_thread")]
async fn a_retried_transfer_walks_on_by_the_clock_and_comes_to_rest() {
    let state = movable("page_writes_walk").await;
    let first = PageAddress::new(PAGE, "");
    let failed = rows(&read(&state, &first).await)
        .into_iter()
        .find(|r| state_of(r) == "failed")
        .expect("a failed transfer now");
    let entity = failed.entity.clone().unwrap();
    let queued = write_queue::submit_in_background(&state, act(&failed, 0))
        .await
        .expect("queued");
    assert_eq!(settled(&state, queued.id).await, WriteState::Sent);
    run_after(&state.pool, "yard", queued.id).await;
    assert_eq!(mirrored(&state, &entity).await.as_deref(), Some("running"));

    ahead(&state, 120).await;
    let row = rows(&read(&state, &first).await)
        .into_iter()
        .find(|r| r.key == failed.key)
        .expect("still held");
    assert_eq!(state_of(&row), "done", "the page shows it rested");
    state
        .scheduler
        .sync_after_write("yard")
        .await
        .expect("a run");
    assert_eq!(
        mirrored(&state, &entity).await.as_deref(),
        Some("done"),
        "a run from the cursor hands it rested"
    );
    knobas_app::sources::refresh::refresh(
        &state.scheduler,
        &entity,
        None,
        knobas_sync::refresh::Lock::Wait,
    )
    .await
    .expect("the refresh answers");
    assert_eq!(mirrored(&state, &entity).await.as_deref(), Some("done"));
    state.scheduler.shutdown().await;
}

fn followed(state: &SourcesState) -> Vec<String> {
    knobas_app::sources::follow_run::followed(&state.scheduler, "yard")
}

/// Retry `row`'s failed transfer, and wait until the write is sent.
async fn retry(state: &SourcesState, row: &TableRow) -> i64 {
    let queued = write_queue::submit_in_background(state, act(row, 0))
        .await
        .expect("queued");
    assert_eq!(settled(state, queued.id).await, WriteState::Sent);
    queued.id
}

/// **A retried transfer is followed until it rests** (#2804): the
/// transfer's kind declares the states it rests in, and its read-back finds
/// it `running`, none of them, so it is read again on the follow's cadence
/// though no page shows it. Once the clock walks it to `done`, a read of the
/// follow brings that into the mirror, with no run of the source, and the
/// follow ends.
#[tokio::test(flavor = "multi_thread")]
async fn a_retried_transfer_is_followed_until_it_rests() {
    let state = movable("page_writes_follow").await;
    let failed = rows(&read(&state, &PageAddress::new(PAGE, "")).await)
        .into_iter()
        .find(|r| state_of(r) == "failed")
        .expect("a failed transfer now");
    let entity = failed.entity.clone().unwrap();
    let id = retry(&state, &failed).await;
    run_after(&state.pool, "yard", id).await;
    assert_eq!(mirrored(&state, &entity).await.as_deref(), Some("running"));
    until("the retried transfer is followed", || async {
        followed(&state) == [entity.clone()]
    })
    .await;
    let runs = finished_runs(&state.pool, "yard").await;

    ahead(&state, 120).await;
    until("the follow brings it rested", || async {
        mirrored(&state, &entity).await.as_deref() == Some("done")
    })
    .await;
    until("the follow ends", || async { followed(&state).is_empty() }).await;
    assert_eq!(
        finished_runs(&state.pool, "yard").await,
        runs,
        "followed with no run of the source"
    );
    state.scheduler.shutdown().await;
}

/// **Five follows a source, the oldest stopped** (#2804): six failed
/// transfers retried one after another, each followed as its write lands;
/// the sixth stops the first, and the last five are followed.
#[tokio::test(flavor = "multi_thread")]
async fn a_sixth_write_s_follow_stops_the_oldest_of_five() {
    use knobas_app::sources::follow_run::PER_SOURCE;
    let state = movable("page_writes_follow_cap").await;
    let failed: Vec<TableRow> = rows(&read(&state, &PageAddress::new(PAGE, "")).await)
        .into_iter()
        .filter(|r| state_of(r) == "failed")
        .take(PER_SOURCE + 1)
        .collect();
    assert_eq!(failed.len(), PER_SOURCE + 1, "six failed transfers now");
    let entities: Vec<String> = failed.iter().map(|r| r.entity.clone().unwrap()).collect();
    for (row, entity) in failed.iter().zip(&entities) {
        retry(&state, row).await;
        until(&format!("{entity} is followed"), || async {
            followed(&state).contains(entity)
        })
        .await;
    }
    assert_eq!(followed(&state), entities[1..], "the oldest was stopped");
    state.scheduler.shutdown().await;
}

/// **An item that expired and was deleted is still written to** (#3138): the page
/// draws it from its source, and the reader acts on it there. A failed transfer
/// the reader no longer keeps leaves with the next run, rows and all. A comment
/// on it reaches the source, and so does the row's *Retry*, which brings it back
/// as a new item, for it runs again.
#[tokio::test(flavor = "multi_thread")]
async fn an_item_that_expired_and_was_deleted_takes_a_comment_and_its_row_s_action() {
    let state = movable("page_writes_expired").await;
    // The fixture comments only for a source with an account.
    sqlx::query("update knobas.source_config set auth_kind = 'pat' where id = 'yard'")
        .execute(&state.pool)
        .await
        .unwrap();
    state
        .secrets
        .put(
            &knobas_secrets::KeychainAccount::source("yard"),
            &knobas_secrets::Secret {
                account: Some(knobas_source::instance::Account {
                    username: "mara".to_owned(),
                    password: "a-password".to_owned(),
                }),
                ..knobas_secrets::Secret::just(knobas_source::AuthMethod::Pat, "a-token")
            },
        )
        .expect("the credential is stored");
    let sync = || async {
        let before = finished_runs(&state.pool, "yard").await;
        state
            .scheduler
            .trigger("yard", knobas_sync::SyncTrigger::Manual, None)
            .await
            .expect("a run starts");
        until("the run ends", || async {
            finished_runs(&state.pool, "yard").await > before
        })
        .await;
    };
    sync().await;
    let first = PageAddress::new(PAGE, "");
    let failed = rows(&read(&state, &first).await)
        .into_iter()
        .find(|r| state_of(r) == "failed")
        .expect("a failed transfer now");
    let entity = failed.entity.clone().unwrap();
    assert_eq!(mirrored(&state, &entity).await.as_deref(), Some("failed"));

    knobas_sync::expiry::set_keep(
        &state.pool,
        "yard",
        "transfer",
        &knobas_sync::expiry::KeepScope::Source,
        "failed",
        Some(knobas_source::expiry::Keep::DoNotKeep),
    )
    .await
    .unwrap();
    sync().await;
    let held = || async {
        sqlx::query_scalar::<_, bool>("select exists (select 1 from knobas.entity where id = $1)")
            .bind(&entity)
            .fetch_one(&state.pool)
            .await
            .unwrap()
    };
    until("its rows are deleted behind the run", || async {
        !held().await
    })
    .await;

    let row = rows(&read(&state, &first).await)
        .into_iter()
        .find(|r| r.key == failed.key)
        .expect("the page still draws it, from its source");
    assert_eq!(row.actions[0].label, "Retry…");
    let comment = json!({ "Comment": { "entity": entity, "body": "Looked into it" } });
    let commented = write_queue::submit_in_background(&state, comment)
        .await
        .expect("queued");
    assert_eq!(settled(&state, commented.id).await, WriteState::Sent);
    let receipt: Option<String> =
        sqlx::query_scalar("select remote_id from knobas.write_queue where id = $1")
            .bind(commented.id)
            .fetch_one(&state.pool)
            .await
            .unwrap();
    assert_eq!(receipt.as_deref(), Some("comment"), "the source's own");

    retry(&state, &row).await;
    until("it runs again, as a new item", || async {
        mirrored(&state, &entity).await.as_deref() == Some("running")
    })
    .await;
    state.scheduler.shutdown().await;
}

/// **An action the source cannot take now** is refused by the adapter, and
/// the queue records the refusal, as for any write (battery clause 11's
/// sibling): a *Resume* on a running transfer.
#[tokio::test(flavor = "multi_thread")]
async fn an_action_taken_in_another_state_is_refused_by_the_source() {
    let state = yard("page_writes_refused").await;
    let running = rows(&read(&state, &PageAddress::new(PAGE, "")).await)
        .into_iter()
        .find(|r| state_of(r) == "running")
        .expect("a running transfer at noon");
    let mut wrong = act(&running, 0);
    wrong["SourceAction"]["id"] = json!("resume_transfer");
    let queued = write_queue::submit_in_background(&state, wrong)
        .await
        .expect("queued");
    assert_eq!(settled(&state, queued.id).await, WriteState::Refused);
    state.scheduler.shutdown().await;
}

/// The page head's facts by label.
fn fact(view: &SourceView, label: &str) -> Option<String> {
    match &view.sections[0].blocks[0] {
        Block::PageHead { facts, .. } => facts
            .iter()
            .find(|f| f.label == label)
            .map(|f| f.value.clone()),
        other => panic!("a page head first: {other:?}"),
    }
}

/// **A write may target a page address** (#2749): the yard's gate is no
/// item, so its action targets the address it is pressed on. It is queued
/// under the address's target, named in the queue by the page and the
/// title of the answer knobas holds for the address, handed to the adapter
/// with only the keys the page names, sent with no item to compare, and
/// the page's next read shows what it set. A target that is not the
/// address's own, or a page the source does not bring, is refused before
/// anything is queued.
#[tokio::test(flavor = "multi_thread")]
async fn a_write_to_a_page_s_address_goes_through_the_queue_named_by_its_page() {
    let state = yard("page_writes_address").await;
    state.live.hold_in(state.pool.clone());
    let first = PageAddress::new(PAGE, "");
    assert_eq!(
        fact(&read(&state, &first).await, "gate").as_deref(),
        Some("open")
    );
    let target = first.target("yard");
    // As the shell builds it: the address in the fields, under the key
    // knobas keeps for it, as JSON.
    let gate = |entity: &str, page: &str| {
        let address = json!({ "page": page, "path": "", "state": { "not-a-key": ["x"] } });
        json!({ "SourceAction": {
            "entity": entity, "id": "close_gate",
            "fields": { (knobas_source::ADDRESS_FIELD): address.to_string() },
        } })
    };

    let wrong = write_queue::submit_in_background(&state, gate("yard:elsewhere", PAGE)).await;
    assert!(wrong.is_err(), "a target not the address's own: {wrong:?}");
    let garbled = write_queue::submit_in_background(
        &state,
        json!({ "SourceAction": {
            "entity": target, "id": "close_gate",
            "fields": { (knobas_source::ADDRESS_FIELD): "the yard" },
        } }),
    )
    .await;
    assert!(
        garbled.is_err(),
        "a field that holds no address: {garbled:?}"
    );
    let nowhere = write_queue::submit_in_background(
        &state,
        gate(
            &PageAddress::new("wasm-fixture:nope", "").target("yard"),
            "wasm-fixture:nope",
        ),
    )
    .await;
    assert!(
        nowhere.is_err(),
        "a page the source does not bring: {nowhere:?}"
    );

    let queued = write_queue::submit_in_background(&state, gate(&target, PAGE))
        .await
        .expect("queued");
    assert_eq!(queued.entity_id, target, "ordered by the address");
    assert_eq!(
        queued.target_snapshot["page"], "Survey desk",
        "{}",
        queued.target_snapshot
    );
    assert_eq!(
        queued.target_snapshot["title"], "Yard",
        "{}",
        queued.target_snapshot
    );
    let handed: knobas_source::WriteOp =
        serde_json::from_value(queued.payload.clone()).expect("a write");
    assert_eq!(
        handed.address(),
        Some(first.clone()),
        "only the keys the page names reach the adapter"
    );
    assert_eq!(settled(&state, queued.id).await, WriteState::Sent);
    run_after(&state.pool, "yard", queued.id).await;
    assert_eq!(
        fact(&read(&state, &first).await, "gate").as_deref(),
        Some("closed")
    );
    let items: i64 = sqlx::query_scalar("select count(*) from sync.item where entity_id = $1")
        .bind(&target)
        .fetch_one(&state.pool)
        .await
        .unwrap();
    assert_eq!(items, 0, "no item is read back for an address");
    state.scheduler.shutdown().await;
}

/// **Ask before every write, per source** (#2750): off until turned on,
/// then a setting row keyed by the source, which a backup carries (it is
/// in `knobas.setting`, which a backup exports and a share export leaves
/// out); off deletes it, a row that holds anything but `true` reads as off,
/// and it goes with its source.
#[tokio::test(flavor = "multi_thread")]
async fn ask_before_every_write_is_kept_per_source_and_goes_with_it() {
    use knobas_app::sources::asks::{asks_first, set_asks_first};
    let state = yard("page_writes_asks").await;
    let pool = &state.pool;
    assert!(!asks_first(pool, "yard").await.unwrap(), "off by default");
    assert!(set_asks_first(pool, "yard", true).await.unwrap());
    assert!(asks_first(pool, "yard").await.unwrap());
    assert!(!asks_first(pool, "quay").await.unwrap(), "per source");
    let rows: Vec<(String, serde_json::Value)> =
        sqlx::query_as("select key, value from knobas.setting where key like 'page.ask.%'")
            .fetch_all(pool)
            .await
            .unwrap();
    assert_eq!(rows, [("page.ask.yard".to_owned(), json!(true))]);
    sqlx::query("update knobas.setting set value = '\"yes\"' where key = 'page.ask.yard'")
        .execute(pool)
        .await
        .unwrap();
    assert!(!asks_first(pool, "yard").await.unwrap(), "only true is on");
    assert!(!set_asks_first(pool, "yard", false).await.unwrap());
    let left: i64 =
        sqlx::query_scalar("select count(*) from knobas.setting where key = 'page.ask.yard'")
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(left, 0, "off is no row");

    set_asks_first(pool, "yard", true).await.unwrap();
    knobas_app::sources::crud::delete(pool, &state.secrets, &state.live, "yard", false)
        .await
        .expect("the source goes");
    assert!(
        !asks_first(pool, "yard").await.unwrap(),
        "its switch went with it"
    );

    // A source that is not configured is not found, and leaves no row that
    // nothing would ever forget (#2770).
    let Err(error) = set_asks_first(pool, "yard", true).await else {
        panic!("a switch for a source that is gone");
    };
    assert_eq!(error.code, knobas_app::IpcErrorCode::NotFound, "{error:?}");
    let left: i64 =
        sqlx::query_scalar("select count(*) from knobas.setting where key = 'page.ask.yard'")
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(left, 0, "no row for a source that is not there");
    state.scheduler.shutdown().await;
}
