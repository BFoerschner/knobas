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

use crate::refresh::{run_after, scheduled, settled};

const PAGE: &str = "wasm-fixture:survey-desk";

/// One source of the fixture, `yard`, with its yard on at noon.
async fn yard(name: &str) -> SourcesState {
    let adapter = knobas_wasm_host::WasmAdapter::load(&knobas_wasm_host::fixture_component())
        .expect("the fixture loads; `just wasm-fixture` builds it");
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

async fn read(state: &SourcesState, address: &PageAddress) -> SourceView {
    knobas_app::sources::crud::page_view(
        &state.pool,
        &state.secrets,
        &state.registry,
        &state.live,
        "yard",
        address,
    )
    .await
    .expect("the read answers")
    .expect("the fixture has the page")
}

fn rows(view: &SourceView) -> Vec<TableRow> {
    match view.sections[0].blocks.last() {
        Some(Block::Table { rows, .. }) => rows.clone(),
        other => panic!("a table last: {other:?}"),
    }
}

fn state_of(row: &TableRow) -> &str {
    match &row.cells[0] {
        Some(ViewValue::State { word, .. }) => word,
        other => panic!("a state first: {other:?}"),
    }
}

/// The write a row's action queues, as the shell builds it from the action:
/// its fixed `id`, against the row's item.
fn act(row: &TableRow, at: usize) -> serde_json::Value {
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
