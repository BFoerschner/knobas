//! **A channel's writes through the app's commands** (#2796, spec #2784):
//! a channel is an item of the fixture's channel kind, so a write on its
//! row targets that item. It is queued, ordered and held against it like
//! any write: echoed, sent, read back so the mirror holds the state it set,
//! and held as a changed target when the channel moved after it was queued.

use knobas_app::sources::{SourcesState, write_queue};
use knobas_core::write_queue::WriteState;
use knobas_source::page::PageAddress;
use knobas_source::table::TableRow;
use knobas_source::view::{Block, ViewValue};
use serde_json::json;

use crate::page_writes::{PAGE, ahead, mirrored, read};
use crate::refresh::{scheduled, settled};

/// One source of the fixture, `yard`, at noon, its clock movable: noon is a
/// turn of the scheduled channel's stop, so `REEFER_PLUG_OUT` is stopped.
async fn yard_at_noon(name: &str) -> SourcesState {
    let adapter = knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component());
    let registry = knobas_app::sources::Registry::default();
    registry.add(adapter).expect("the fixture's kind is free");
    let (state, _heard) = scheduled(
        name,
        registry,
        "wasm-fixture",
        &[(
            "yard",
            json!({ "lanes": true, "now": "2026-12-01T12:00:00Z", "kept_script": true }),
        )],
    )
    .await;
    state
}

/// Sync the yard once and wait for the run to end.
async fn synced(state: &SourcesState) {
    let run = state
        .scheduler
        .trigger("yard", knobas_sync::SyncTrigger::Manual, None)
        .await
        .expect("a run");
    crate::refresh::until("the sync ends", || async {
        sqlx::query_scalar::<_, bool>(
            "select finished_at is not null from knobas.sync_run where id = $1",
        )
        .bind(run)
        .fetch_one(&state.pool)
        .await
        .unwrap()
    })
    .await;
}

/// The row of channel `reference` on the yard's *Channels* tab.
async fn channel_row(state: &SourcesState, reference: &str) -> TableRow {
    let mut address = PageAddress::new(PAGE, "");
    address.state.insert("tab".into(), vec!["channels".into()]);
    let view = read(state, &address).await;
    let Some(Block::Table { rows, .. }) = view.sections[0].blocks.last() else {
        panic!("a table last: {view:?}");
    };
    rows.iter()
        .find(|r| r.key == reference)
        .cloned()
        .unwrap_or_else(|| panic!("a row {reference}"))
}

fn state_of(row: &TableRow) -> &str {
    match &row.cells[0] {
        Some(ViewValue::State { word, .. }) => word,
        other => panic!("a state first: {other:?}"),
    }
}

/// The write the row's action `label` queues, as the shell builds it.
fn act(row: &TableRow, label: &str) -> serde_json::Value {
    let action = row
        .actions
        .iter()
        .find(|a| a.label == label)
        .unwrap_or_else(|| panic!("{} offers {label}", row.key));
    json!({ "SourceAction": {
        "entity": action.entity.clone().or_else(|| row.entity.clone()).expect("an item"),
        "id": action.values["id"],
        "fields": {},
    } })
}

async fn echoes(state: &SourcesState, id: i64) -> Vec<String> {
    sqlx::query_scalar(
        "select verb from knobas.activity where (detail->>'write_id')::bigint = $1 order by id",
    )
    .bind(id)
    .fetch_all(&state.pool)
    .await
    .unwrap()
}

/// **A channel write echoes and lands as the channel's new state** (#2796):
/// *Stop…* on a running channel's row is queued against the channel's
/// item, echoed, sent and read back, so the mirror holds it stopped, and
/// the page's next read draws its row stopped, offering *Start*.
#[tokio::test(flavor = "multi_thread")]
async fn a_channel_write_echoes_and_lands_as_the_channel_s_new_state() {
    let state = yard_at_noon("page_channels_lands").await;
    synced(&state).await;
    let entity = "yard:channel-REEFER_CRANE_OUT";
    assert_eq!(mirrored(&state, entity).await.as_deref(), Some("running"));
    let row = channel_row(&state, "REEFER_CRANE_OUT").await;
    let queued = write_queue::submit_in_background(&state, act(&row, "Stop…"))
        .await
        .expect("queued");
    assert_eq!(
        queued.entity_id, entity,
        "ordered and held against its item"
    );
    assert_eq!(settled(&state, queued.id).await, WriteState::Sent);
    crate::refresh::until("read back into the mirror", || async {
        mirrored(&state, entity).await.as_deref() == Some("stopped")
    })
    .await;
    let echoed = echoes(&state, queued.id).await;
    assert_eq!(
        echoed.first().map(String::as_str),
        Some("queued"),
        "{echoed:?}"
    );
    let row = channel_row(&state, "REEFER_CRANE_OUT").await;
    assert_eq!(state_of(&row), "stopped");
    assert_eq!(row.actions[0].label, "Start");
    state.scheduler.shutdown().await;
}

/// **A channel write whose channel changed after it was queued is held**
/// (#2796): *Start* is queued on the stopped scheduled channel; before it
/// is sent the schedule runs the channel again and a sync brings that into
/// the mirror, so the queue holds the write as a changed target rather than
/// sending it.
#[tokio::test(flavor = "multi_thread")]
async fn a_channel_write_whose_channel_changed_after_it_was_queued_is_held() {
    let state = yard_at_noon("page_channels_held").await;
    synced(&state).await;
    let entity = "yard:channel-REEFER_PLUG_OUT";
    assert_eq!(mirrored(&state, entity).await.as_deref(), Some("stopped"));
    let row = channel_row(&state, "REEFER_PLUG_OUT").await;
    let queued = write_queue::queue_all(&state, vec![act(&row, "Start")])
        .await
        .expect("queued, not sent yet");
    assert_eq!(queued[0].state, WriteState::Pending);

    ahead(&state, 600).await;
    synced(&state).await;
    assert_eq!(
        mirrored(&state, entity).await.as_deref(),
        Some("running"),
        "the schedule ran it again"
    );
    write_queue::flush_now(&state, Some("yard".to_owned()))
        .await
        .expect("flushed");
    assert_eq!(settled(&state, queued[0].id).await, WriteState::Held);
    state.scheduler.shutdown().await;
}
