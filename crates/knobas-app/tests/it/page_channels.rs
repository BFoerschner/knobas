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

use crate::page_writes::{PAGE, ahead, echoes, mirrored, read};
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
pub(crate) async fn synced(state: &SourcesState) {
    synced_source(state, "yard").await;
}

/// Sync source `id` once: a run that began after this call, waited to its end,
/// which must be a good one.
///
/// **Not the run `trigger` names, whichever it is.** A run's row is closed a few
/// statements before the scheduler lets the source go, and a trigger in between is
/// answered with that run. It has an end already and read the source before this
/// call, so waiting for it synced nothing: on a slow machine the mirror then held
/// the state from before.
pub(crate) async fn synced_source(state: &SourcesState, id: &str) {
    let before: i64 =
        sqlx::query_scalar("select coalesce(max(id), 0) from knobas.sync_run where source_id = $1")
            .bind(id)
            .fetch_one(&state.pool)
            .await
            .unwrap();
    let run = std::sync::atomic::AtomicI64::new(before);
    crate::refresh::until("a run of its own starts", || async {
        let named = state
            .scheduler
            .trigger(id, knobas_sync::SyncTrigger::Manual, None)
            .await
            .expect("a run");
        run.store(named, std::sync::atomic::Ordering::Relaxed);
        named > before
    })
    .await;
    let run = run.into_inner();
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
    let ended: (Option<String>, Option<String>) =
        sqlx::query_as("select outcome, error from knobas.sync_run where id = $1")
            .bind(run)
            .fetch_one(&state.pool)
            .await
            .unwrap();
    assert_eq!(ended, (Some("ok".to_owned()), None), "the sync of {id}");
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

/// The yard's notes as the page reads them: each its actions.
fn notes(view: &knobas_source::view::SourceView) -> Vec<Vec<knobas_source::view::ViewAction>> {
    view.sections[0]
        .blocks
        .iter()
        .filter_map(|b| match b {
            Block::Note { actions, .. } => Some(actions.clone()),
            _ => None,
        })
        .collect()
}

/// The write an action queues on `entity`, as the shell builds it.
fn on(entity: &str, action: &knobas_source::view::ViewAction) -> serde_json::Value {
    json!({ "SourceAction": { "entity": entity, "id": action.values["id"], "fields": {} } })
}

/// **A stopped channel's banner through the app's commands** (#2802): at
/// noon the yard's table has a banner for `REEFER_PLUG_OUT`. Its *Recover
/// all N…* queues one write for each transfer it names, each against its
/// own item, sent and read back walking on, no longer waiting. Its *Start
/// REF* is queued against the channel's item, and once the mirror holds the
/// channel running, the page's next read draws no banner.
#[tokio::test(flavor = "multi_thread")]
async fn the_banner_s_writes_recover_what_waited_and_start_the_channel() {
    let state = yard_at_noon("page_channels_banner").await;
    synced(&state).await;
    let yard = PageAddress::new(PAGE, "");
    let banner = notes(&read(&state, &yard).await);
    assert_eq!(banner.len(), 1, "{banner:?}");
    let (start, recover) = (&banner[0][0], &banner[0][1]);
    assert!(!recover.items.is_empty());
    for item in &recover.items {
        assert_eq!(
            mirrored(&state, item).await.as_deref(),
            Some("waiting"),
            "{item}"
        );
    }

    let payloads = recover.items.iter().map(|item| on(item, recover)).collect();
    let queued = write_queue::submit_all_in_background(&state, payloads)
        .await
        .expect("queued");
    let targets: Vec<_> = queued.iter().map(|w| w.entity_id.clone()).collect();
    assert_eq!(
        targets, recover.items,
        "one write for each, against its item"
    );
    for write in &queued {
        assert_eq!(settled(&state, write.id).await, WriteState::Sent);
    }
    for item in &recover.items {
        crate::refresh::until("read back walking on", || async {
            mirrored(&state, item).await.as_deref() == Some("running")
        })
        .await;
    }

    let channel = start.entity.clone().expect("Start names the channel");
    let queued = write_queue::submit_in_background(&state, on(&channel, start))
        .await
        .expect("queued");
    assert_eq!(queued.entity_id, "yard:channel-REEFER_PLUG_OUT");
    assert_eq!(settled(&state, queued.id).await, WriteState::Sent);
    crate::refresh::until("the channel read back running", || async {
        mirrored(&state, &channel).await.as_deref() == Some("running")
    })
    .await;
    assert_eq!(notes(&read(&state, &yard).await), Vec::<Vec<_>>::new());
    state.scheduler.shutdown().await;
}
