//! **A form on an adapter page** (spec #2870, #2872, ADR-0020): the fixture
//! loaded into the registry, a source of it with its yard on, under a
//! scheduler started as the app starts it. A lane's *Settings* tab draws its
//! settings as a form; its *Save* is queued as the page queues it, one
//! source action on the lane's item carrying the changed fields' new values
//! by field id, and goes through the write queue like every other write.

use std::collections::BTreeMap;

use knobas_app::sources::{SourcesState, write_queue};
use knobas_core::write_queue::WriteState;
use knobas_source::page::PageAddress;
use knobas_source::view::{Block, FormField, FormKind};
use serde_json::json;

use crate::page_channels::synced;
use crate::page_writes::{PAGE, movable, read, yard};
use crate::refresh::{settled, until};

/// A lane's *Settings* tab.
fn settings_of(lane: &str) -> PageAddress {
    let mut address = PageAddress::new(PAGE, "");
    address.state.insert("scope".into(), vec![lane.into()]);
    address.state.insert("tab".into(), vec!["settings".into()]);
    address
}

/// The form a lane's *Settings* tab draws: its target, its fields and its
/// save's source action.
async fn form_of(state: &SourcesState, lane: &str) -> (String, Vec<FormField>, String) {
    let view = read(state, &settings_of(lane)).await;
    match view.every_block().last() {
        Some(Block::Form {
            item: Some(item),
            fields,
            save,
            ..
        }) => (item.clone(), fields.clone(), save.id.clone()),
        other => panic!("a form on {lane}'s Settings tab: {other:?}"),
    }
}

/// The value field `id` holds, as text.
fn value(fields: &[FormField], id: &str) -> String {
    match &fields.iter().find(|f| f.id == id).expect("the field").kind {
        FormKind::Text { value }
        | FormKind::LongText { value }
        | FormKind::Number { value }
        | FormKind::Choice { value, .. } => value.clone(),
        FormKind::OnOff { value } => value.to_string(),
    }
}

/// The write *Save* queues, as the shell builds it: the form's source
/// action on its item, with `changed`, the changed fields' new values.
fn save(item: &str, id: &str, changed: &[(&str, &str)]) -> serde_json::Value {
    let fields: BTreeMap<&str, &str> = changed.iter().copied().collect();
    json!({ "SourceAction": { "entity": item, "id": id, "fields": fields } })
}

/// The lane's settings the mirror holds.
async fn mirrored(state: &SourcesState, item: &str) -> serde_json::Value {
    sqlx::query_scalar("select payload->'settings' from sync.live_item where entity_id = $1")
        .bind(item)
        .fetch_one(&state.pool)
        .await
        .unwrap()
}

/// **A save is one queued write of the changed values** (#2872): changing
/// the speed limit and the mode of the reefer lane queues one source action
/// on the lane's item, carrying those two values by field id and nothing of
/// the fields left as read. It is sent, the lane is read back into the
/// mirror, and the next read of the tab shows the new values, the rest as
/// they were.
#[tokio::test(flavor = "multi_thread")]
async fn a_save_is_one_queued_write_of_the_changed_values() {
    let state = yard("page_forms_save").await;
    synced(&state).await;
    let (item, fields, action) = form_of(&state, "reefer").await;
    assert_eq!(item, "yard:lane-reefer");
    assert_eq!(
        (value(&fields, "speed"), value(&fields, "mode")),
        ("25".into(), "steady".into())
    );

    let queued = write_queue::submit_in_background(
        &state,
        save(&item, &action, &[("speed", "30"), ("mode", "rush")]),
    )
    .await
    .expect("queued");
    assert_eq!(queued.entity_id, item, "ordered and held against the lane");
    assert_eq!(queued.op, "source_action");
    assert_eq!(
        queued.payload["SourceAction"]["fields"],
        json!({ "mode": "rush", "speed": "30" }),
        "only the changed values"
    );
    assert_eq!(settled(&state, queued.id).await, WriteState::Sent);
    until("the lane read back into the mirror", || async {
        mirrored(&state, &item).await["speed"] == "30"
    })
    .await;

    let (_, fields, _) = form_of(&state, "reefer").await;
    assert_eq!(
        ["name", "speed", "mode", "night"].map(|id| value(&fields, id)),
        ["Reefer lane", "30", "rush", "false"]
    );
    let writes: i64 = sqlx::query_scalar("select count(*) from knobas.write_queue")
        .fetch_one(&state.pool)
        .await
        .unwrap();
    assert_eq!(writes, 1, "one write for the whole form");
    state.scheduler.shutdown().await;
}

/// **A save whose lane changed since it was read is held** (#2872): the
/// reefer lane's *Save* is queued, and before it is sent the lane's
/// settings change on the source and a refresh of the lane brings that into
/// the mirror, so the queue holds the save as one whose target changed rather than
/// writing over the change.
#[tokio::test(flavor = "multi_thread")]
async fn a_save_whose_lane_changed_since_it_was_read_is_held() {
    let state = movable("page_forms_held").await;
    synced(&state).await;
    let (item, _, action) = form_of(&state, "reefer").await;
    let queued = write_queue::queue_all(&state, vec![save(&item, &action, &[("speed", "30")])])
        .await
        .expect("queued, not sent yet");
    assert_eq!(queued[0].state, WriteState::Pending);

    // Someone else changes the lane's speed limit on the source.
    let kept = knobas_app::sources::crud::reachable_transitions(
        &state.pool,
        &state.secrets,
        &state.registry,
        &state.live,
        r#"yard:kept:set lane-settings-reefer {"name":"Reefer lane","note":"","speed":"20","mode":"steady","night":false}"#,
    )
    .await
    .expect("the script runs");
    assert_eq!(kept, ["ok"]);
    knobas_app::sources::refresh::refresh(
        &state.scheduler,
        &item,
        None,
        knobas_sync::refresh::Lock::Wait,
    )
    .await
    .expect("the refresh answers");
    assert_eq!(
        mirrored(&state, &item).await["speed"],
        "20",
        "the refresh saw it"
    );

    write_queue::flush_now(&state, Some("yard".to_owned()))
        .await
        .expect("flushed");
    assert_eq!(settled(&state, queued[0].id).await, WriteState::Held);
    let (_, fields, _) = form_of(&state, "reefer").await;
    assert_eq!(value(&fields, "speed"), "20", "nothing written over it");
    // The change someone else made is the lane's newest version (#2876), so
    // the version marked current is the one the form shows.
    let history: Vec<(String, Option<String>, bool)> = history_of(&state, "reefer")
        .await
        .into_iter()
        .map(|(key, second, revert)| (key, second, revert.is_some()))
        .collect();
    assert_eq!(
        history,
        [
            ("Version 2".to_owned(), Some("current".to_owned()), false),
            ("Version 1".to_owned(), None, true)
        ]
    );
    state.scheduler.shutdown().await;
}

/// The history beside a lane's form (#2876): each version's key, newest
/// first, with what stands under it, and the write its *Revert…* queues as
/// the shell builds it from the row, `None` on a version that offers none.
async fn history_of(
    state: &SourcesState,
    lane: &str,
) -> Vec<(String, Option<String>, Option<serde_json::Value>)> {
    use knobas_source::table::ViewValue;
    let view = read(state, &settings_of(lane)).await;
    let Some(Block::Table { rows, .. }) = view
        .every_block()
        .into_iter()
        .find(|block| matches!(block, Block::Table { .. }))
    else {
        panic!("a history beside {lane}'s form: {view:?}");
    };
    rows.iter()
        .map(|row| {
            let second = match row.cells.first() {
                Some(Some(ViewValue::Key { second, .. })) => second.clone(),
                other => panic!("a version's key first: {other:?}"),
            };
            let revert = row.actions.first().map(|action| {
                assert_eq!(action.label, "Revert…");
                assert!(action.confirm.is_some(), "a revert asks");
                let mut fields = action.values.clone();
                let id = fields.remove("id").expect("the action's id");
                json!({ "SourceAction": { "entity": row.entity, "id": id, "fields": fields } })
            });
            (row.key.clone(), second, revert)
        })
        .collect()
}

/// **A landed revert puts that version's values back** (#2876): a save of
/// the reefer lane's speed limit lands as version 2, and the history offers
/// *Revert…* on version 1 alone. Queued and sent, it sets the lane's
/// settings as version 1 had them, the mirror reads them back, the form
/// shows them, and the history keeps them as version 3, the current one.
#[tokio::test(flavor = "multi_thread")]
async fn a_landed_revert_puts_that_version_s_values_back() {
    let state = yard("page_forms_revert").await;
    synced(&state).await;
    let (item, _, action) = form_of(&state, "reefer").await;
    assert_eq!(
        history_of(&state, "reefer").await,
        [("Version 1".to_owned(), Some("current".to_owned()), None)],
        "before any save, the first settings alone"
    );
    let saved = write_queue::submit_in_background(&state, save(&item, &action, &[("speed", "30")]))
        .await
        .expect("queued");
    assert_eq!(settled(&state, saved.id).await, WriteState::Sent);
    until("the save read back into the mirror", || async {
        mirrored(&state, &item).await["speed"] == "30"
    })
    .await;

    let history = history_of(&state, "reefer").await;
    let keys: Vec<(&str, Option<&str>, bool)> = history
        .iter()
        .map(|(key, second, revert)| (key.as_str(), second.as_deref(), revert.is_some()))
        .collect();
    assert_eq!(
        keys,
        [
            ("Version 2", Some("current"), false),
            ("Version 1", None, true)
        ],
        "newest first, the newest current and offering no Revert…"
    );
    let revert = history[1].2.clone().expect("Revert… on version 1");
    assert_eq!(
        revert,
        json!({ "SourceAction": { "entity": item, "id": "revert_lane_settings", "fields": { "version": "1" } } })
    );

    let queued = write_queue::submit_in_background(&state, revert)
        .await
        .expect("queued");
    assert_eq!(settled(&state, queued.id).await, WriteState::Sent);
    until("the revert read back into the mirror", || async {
        mirrored(&state, &item).await["speed"] == "25"
    })
    .await;
    let (_, fields, _) = form_of(&state, "reefer").await;
    assert_eq!(
        value(&fields, "speed"),
        "25",
        "the form shows version 1's values"
    );
    let keys: Vec<(String, Option<String>)> = history_of(&state, "reefer")
        .await
        .into_iter()
        .map(|(key, second, _)| (key, second))
        .collect();
    assert_eq!(
        keys.first(),
        Some(&(
            "Version 3".to_owned(),
            Some("current, back to version 1".to_owned())
        ))
    );
    state.scheduler.shutdown().await;
}
