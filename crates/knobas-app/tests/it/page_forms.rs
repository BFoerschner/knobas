//! **A form on an adapter page** (spec #2870, #2872, ADR-0020): the fixture
//! loaded into the registry, a source of it with its yard on, under a
//! scheduler started as the app starts it. A lane's *Settings* tab draws its
//! settings as a form; its *Save* is queued as the page queues it, one
//! source action on the lane's item carrying the changed fields' new values
//! by field id, and goes through the write queue like every other write.
//! Its *Test* is a direct call (#2874), answered at once, queued nowhere,
//! and a *Save* that changes the gate code, a secret, is a direct write
//! (#2875): answered at once, the lane read back, and the code kept nowhere
//! in the database.

use std::collections::BTreeMap;

use knobas_app::sources::crud::DirectReply;
use knobas_app::sources::{SourcesState, write_queue};
use knobas_core::write_queue::WriteState;
use knobas_source::Tone;
use knobas_source::direct::{DirectAction, DirectField, DirectLine};
use knobas_source::page::PageAddress;
use knobas_source::view::{Block, FormField, FormKind};
use serde_json::json;

use crate::page_channels::synced;
use crate::page_writes::{PAGE, movable, read, read_on, yard};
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
    form_on(state, "yard", lane).await
}

/// [`form_of`] on source `id`.
async fn form_on(state: &SourcesState, id: &str, lane: &str) -> (String, Vec<FormField>, String) {
    let view = read_on(state, id, &settings_of(lane)).await;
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
        FormKind::Text { value, .. }
        | FormKind::LongText { value, .. }
        | FormKind::Number { value, .. }
        | FormKind::Choice { value, .. } => value.clone(),
        FormKind::OnOff { value, .. } => value.to_string(),
        // A secret holds no value, only whether one is set (#2875).
        FormKind::Secret { set } => set.to_string(),
        // A loose file's value as read is its key (#2883).
        FormKind::LooseFile { file } => file.key.clone(),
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

/// [`save`] as the form queues it: with the value `read` each changed field
/// was read as (#2935) and its label (#2967).
fn queued_save(item: &str, id: &str, field: &str, read: &str, to: &str) -> serde_json::Value {
    save(
        item,
        id,
        &[
            (field, to),
            ("knobas:read", &json!({ field: read }).to_string()),
            ("knobas:labels", &json!({ field: "A label" }).to_string()),
        ],
    )
}

/// Somebody else sets the reefer lane's settings on the source, and a
/// refresh brings them into the mirror.
async fn set_by_another_hand(state: &SourcesState, item: &str, settings: serde_json::Value) {
    let kept = knobas_app::sources::crud::reachable_transitions(
        &state.pool,
        &state.secrets,
        &state.registry,
        &state.live,
        &format!("yard:kept:set lane-settings-reefer {settings}"),
    )
    .await
    .expect("the script runs");
    assert_eq!(kept, ["ok"]);
    refreshed(state, item).await;
    assert_eq!(mirrored(state, item).await["speed"], settings["speed"]);
    assert_eq!(mirrored(state, item).await["note"], settings["note"]);
}

/// Read `item` back into the mirror.
async fn refreshed(state: &SourcesState, item: &str) {
    knobas_app::sources::refresh::refresh(
        &state.scheduler,
        item,
        None,
        knobas_sync::refresh::Lock::Wait,
    )
    .await
    .expect("the refresh answers");
}

/// **A save the fixture compares is not held over another field** (#2966):
/// the fixture declares its lanes' *Save* as comparing the values as read,
/// so a change somebody else made to the lane's note, which the mirror has
/// seen, doesn't hold a save of its speed limit. It lands beside it.
#[tokio::test(flavor = "multi_thread")]
async fn a_compared_save_is_sent_though_the_mirror_saw_another_field_change() {
    let state = movable("page_forms_compared").await;
    synced(&state).await;
    let (item, _, action) = form_of(&state, "reefer").await;
    let queued = write_queue::queue_all(
        &state,
        vec![queued_save(&item, &action, "speed", "25", "30")],
    )
    .await
    .expect("queued, not sent yet");
    set_by_another_hand(
        &state,
        &item,
        json!({ "name": "Reefer lane", "note": "Resurfaced", "speed": "25",
                "mode": "steady", "night": false }),
    )
    .await;

    write_queue::flush_now(&state, Some("yard".to_owned()))
        .await
        .expect("flushed");
    assert_eq!(settled(&state, queued[0].id).await, WriteState::Sent);
    let (_, fields, _) = form_of(&state, "reefer").await;
    assert_eq!(
        (value(&fields, "speed"), value(&fields, "note")),
        ("30".into(), "Resurfaced".into())
    );
    state.scheduler.shutdown().await;
}

/// **One change is asked about once** (#2966): somebody else set the speed
/// limit, so the fixture refuses the save as moved. The mirror then catches
/// up with that change, and *Send mine anyway*, which the reader pressed over
/// it, is sent rather than held a second time.
#[tokio::test(flavor = "multi_thread")]
async fn a_moved_save_sent_anyway_is_not_held_again_once_the_mirror_caught_up() {
    let state = movable("page_forms_asked_once").await;
    synced(&state).await;
    let (item, _, action) = form_of(&state, "reefer").await;
    let queued = write_queue::queue_all(
        &state,
        vec![queued_save(&item, &action, "speed", "22", "30")],
    )
    .await
    .expect("queued, not sent yet");
    write_queue::flush_now(&state, Some("yard".to_owned()))
        .await
        .expect("flushed");
    let id = queued[0].id;
    assert_eq!(settled(&state, id).await, WriteState::Held);
    let held = knobas_core::write_queue::get(&state.pool, id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        held.held_snapshot.unwrap()["base"],
        r#"{"speed":"25"}"#,
        "held by the source, over the value it holds"
    );

    set_by_another_hand(
        &state,
        &item,
        json!({ "name": "Reefer lane", "note": "Resurfaced", "speed": "25",
                "mode": "steady", "night": false }),
    )
    .await;
    write_queue::apply_anyway(&state.scheduler, id)
        .await
        .expect("the write is held");
    assert_eq!(settled(&state, id).await, WriteState::Sent);
    until("the save read back into the mirror", || async {
        mirrored(&state, &item).await["speed"] == "30"
    })
    .await;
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

/// A lane's *Test* as the shell sends it (#2874): the form's test action
/// on its item, with every field as read and `speed` edited.
fn tested(item: &str, fields: &[FormField], id: &str, speed: &str) -> DirectAction {
    DirectAction {
        id: id.to_owned(),
        entity: item.to_owned(),
        address: None,
        fields: fields
            .iter()
            .map(|field| {
                let read = value(fields, &field.id);
                let edited = if field.id == "speed" {
                    speed.to_owned()
                } else {
                    read.clone()
                };
                if let FormKind::Secret { set } = field.kind {
                    // Left empty: unchanged, and never sent.
                    return DirectField::Secret {
                        id: field.id.clone(),
                        set,
                        edited: None,
                    };
                }
                DirectField::Plain {
                    id: field.id.clone(),
                    read,
                    edited,
                }
            })
            .collect(),
    }
}

/// The form's *Test* action's id.
async fn test_of(state: &SourcesState, lane: &str) -> String {
    let view = read(state, &settings_of(lane)).await;
    match view.every_block().last() {
        Some(Block::Form {
            test: Some(test), ..
        }) => test.id.clone(),
        other => panic!("a form with Test on {lane}'s Settings tab: {other:?}"),
    }
}

/// How many writes the queue holds, and how many activity lines there are.
async fn rows(state: &SourcesState) -> (i64, i64) {
    sqlx::query_as(
        "select (select count(*) from knobas.write_queue), (select count(*) from knobas.activity)",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap()
}

/// **Test is a direct call** (#2874): the reefer lane's *Test* answers the
/// fixture's line for a speed limit it takes and its reason for one over
/// 40, at once. It changes nothing on the source, reads nothing after it
/// (the lane changed on the source before it, and the mirror still holds
/// what it held), and leaves no row in the write queue and no activity
/// line. A version's *Revert…*, which is queued, sent directly is refused
/// by name with nothing sent.
#[tokio::test(flavor = "multi_thread")]
async fn a_test_answers_at_once_and_changes_and_reads_nothing() {
    let state = movable("page_forms_test").await;
    synced(&state).await;
    let (item, fields, _) = form_of(&state, "reefer").await;
    let test_id = test_of(&state, "reefer").await;
    let (_, activity) = rows(&state).await;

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

    let direct = |action: DirectAction| {
        knobas_app::sources::crud::direct_action(
            &state.pool,
            &state.secrets,
            &state.registry,
            &state.live,
            &state.scheduler,
            action,
        )
    };
    assert_eq!(
        direct(tested(&item, &fields, &test_id, "35"))
            .await
            .unwrap(),
        DirectReply::Done {
            line: Some(DirectLine {
                tone: Tone::Ok,
                text: "The yard would take these settings.".into()
            })
        }
    );
    assert_eq!(
        direct(tested(&item, &fields, &test_id, "45"))
            .await
            .unwrap(),
        DirectReply::Refused {
            reason: "Reefer lane can't be set faster than 40 km/h: 45 km/h is over it".into()
        }
    );
    let refused = direct(tested(&item, &fields, "revert_lane_settings", "35"))
        .await
        .expect_err("a queued action is not sent directly")
        .to_string();
    assert!(
        refused.contains("\"revert_lane_settings\"") && refused.contains("nothing was sent"),
        "{refused}"
    );

    assert_eq!(
        mirrored(&state, &item).await["speed"],
        "25",
        "nothing read after it"
    );
    let (_, fields, _) = form_of(&state, "reefer").await;
    assert_eq!(
        value(&fields, "speed"),
        "20",
        "nothing changed on the source"
    );
    assert_eq!(
        rows(&state).await,
        (0, activity),
        "no queue row, no activity line"
    );
    state.scheduler.shutdown().await;
}

/// **A Test that went out and got no answer** (#2874): the yard the lane's
/// *Test* asks hangs up on it, and the app answers *No answer from the
/// source: it may have been stored*, as a reply and not an error, after one
/// request on one connection: it is never sent again, and nothing is queued.
#[tokio::test(flavor = "multi_thread")]
async fn a_test_the_yard_hung_up_on_is_unanswered_and_never_sent_again() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let connections = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&connections);
    tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            count.fetch_add(1, Ordering::SeqCst);
            drop(socket);
        }
    });
    let registry = knobas_app::sources::Registry::default();
    registry
        .add(
            knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component()).with_hosts(
                vec![knobas_wasm_host::allow::HostPattern::parse(&address).unwrap()],
            ),
        )
        .expect("the fixture's kind is free");
    let (state, _heard) = crate::refresh::scheduled(
        "page_forms_unanswered",
        registry,
        "wasm-fixture",
        &[(
            "yard",
            json!({ "lanes": true, "now": "2026-12-01T12:00:00Z", "test_asks": format!("http://{address}") }),
        )],
    )
    .await;
    let action = DirectAction {
        id: "test_lane_settings".into(),
        entity: "yard:lane-reefer".into(),
        address: None,
        fields: vec![DirectField::Plain {
            id: "speed".into(),
            read: "25".into(),
            edited: "35".into(),
        }],
    };
    let reply = knobas_app::sources::crud::direct_action(
        &state.pool,
        &state.secrets,
        &state.registry,
        &state.live,
        &state.scheduler,
        action,
    )
    .await
    .expect("no answer is a reply, not an error");
    assert_eq!(
        reply,
        DirectReply::Unanswered {
            message: knobas_app::sources::crud::NO_ANSWER.into()
        }
    );
    assert_eq!(connections.load(Ordering::SeqCst), 1, "sent once");
    assert_eq!(rows(&state).await.0, 0, "nothing queued");
    state.scheduler.shutdown().await;
}

/// The reefer lane's *Save* as the shell sends it where the gate code was
/// typed (#2875): every field of the form, `speed` and `name` edited, the
/// gate code `code`.
fn saved_with_code(
    item: &str,
    fields: &[FormField],
    id: &str,
    speed: &str,
    name: &str,
    code: &str,
) -> DirectAction {
    let mut action = tested(item, fields, id, speed);
    for field in &mut action.fields {
        match field {
            DirectField::Plain { id, edited, .. } if id == "name" => name.clone_into(edited),
            DirectField::Secret { edited, .. } => {
                *edited = Some(knobas_source::passwords::SecretText::new(code));
            }
            DirectField::Plain { .. } | DirectField::Bytes { .. } => {}
        }
    }
    action
}

/// The folder the app's own log (`logging::subscriber`, the file the app
/// writes) is written to for this binary: set once as the global default, so
/// it holds every line any test's call writes, from any thread. It is the
/// one global subscriber of knobas-app's one `it` binary (ADR-0017): a test
/// that sets another panics here, and a line read from it is matched to the
/// test's own source, since every other test writes to it too.
pub(crate) fn app_log() -> &'static std::path::Path {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        let dir = tempfile::tempdir().unwrap();
        let sink = knobas_app::logging::Sink::new();
        sink.attach(
            dir.path(),
            knobas_app::logging::MAX_BYTES,
            knobas_app::logging::KEEP_FILES,
        )
        .unwrap();
        tracing::subscriber::set_global_default(knobas_app::logging::subscriber(
            &sink,
            false,
            "info",
            knobas_app::logging::SLOW_COMMAND,
        ))
        .expect("no other subscriber in this binary");
        dir
    })
    .path()
}

/// Every line of the app's log so far ([`app_log`]).
pub(crate) fn app_log_lines() -> String {
    std::fs::read_dir(app_log())
        .unwrap()
        .map(|file| std::fs::read_to_string(file.unwrap().path()).unwrap())
        .collect()
}

/// **A Save that changes the gate code is a direct write** (#2875): the
/// reefer lane's *Save* with a new gate code and a new speed limit is
/// answered at once, leaves no row in the write queue and no activity line,
/// and the lane is read back before the answer, so the mirror and the next
/// read of the tab hold the new speed limit and say a code is set. Then no
/// table of the database, no line of the app's log (the fixture logs what
/// it was handed, the code among it, and the host drops that line) and no
/// backup holds the code. A save the fixture refuses answers its reason,
/// and nothing is queued for it.
#[tokio::test(flavor = "multi_thread")]
async fn a_save_that_changes_the_gate_code_is_answered_at_once_and_rests_nowhere() {
    const CODE: &str = "Quay-Lantern-2875";
    // A source of its own: other tests here send direct actions to a "yard"
    // too, and their dropped lines land in the same log.
    const SOURCE: &str = "yard-gate-2875";
    app_log();
    let connector = knobas_db::test_util::scratch_database("page_forms_gate").await;
    let registry = knobas_app::sources::Registry::default();
    registry
        .add(knobas_wasm_host::load_fixture_at(
            &knobas_wasm_host::fixture_component(),
        ))
        .expect("the fixture's kind is free");
    let (state, _heard) = crate::refresh::scheduled_on(
        connector.clone(),
        registry,
        "wasm-fixture",
        &[(
            SOURCE,
            json!({ "lanes": true, "now": "2026-12-01T12:00:00Z" }),
        )],
    )
    .await;
    crate::page_channels::synced_source(&state, SOURCE).await;
    let (item, fields, save_id) = form_on(&state, SOURCE, "feeder").await;
    assert_eq!(
        value(&fields, "gate"),
        "false",
        "no code set on the feeder lane"
    );
    let (_, activity) = rows(&state).await;
    let direct = |action: DirectAction| {
        knobas_app::sources::crud::direct_action(
            &state.pool,
            &state.secrets,
            &state.registry,
            &state.live,
            &state.scheduler,
            action,
        )
    };

    let reply = direct(saved_with_code(
        &item,
        &fields,
        &save_id,
        "35",
        "Feeder lane",
        CODE,
    ))
    .await
    .expect("answered");
    assert_eq!(reply, DirectReply::Done { line: None });
    assert_eq!(
        rows(&state).await,
        (0, activity),
        "no queue row, no activity line"
    );
    assert_eq!(
        mirrored(&state, &item).await["speed"],
        "35",
        "the lane was read back before the answer"
    );
    let gate: serde_json::Value =
        sqlx::query_scalar("select payload->'gate' from sync.live_item where entity_id = $1")
            .bind(&item)
            .fetch_one(&state.pool)
            .await
            .unwrap();
    assert_eq!(gate, json!(true), "the mirror says a code is set");
    let (_, fields, _) = form_on(&state, SOURCE, "feeder").await;
    assert_eq!(
        [value(&fields, "speed"), value(&fields, "gate")],
        ["35", "true"]
    );

    let refused = direct(saved_with_code(
        &item,
        &fields,
        &save_id,
        "35",
        " ",
        "Quay-Other",
    ))
    .await
    .expect("a refusal is an answer");
    assert_eq!(
        refused,
        DirectReply::Refused {
            reason: "a lane's name can't be blank".into()
        }
    );
    assert_eq!(rows(&state).await, (0, activity), "nothing queued for it");

    let tables: Vec<String> = sqlx::query_scalar(
        "select format('%I.%I', table_schema, table_name) from information_schema.tables
          where table_schema in ('knobas', 'sync') and table_type = 'BASE TABLE'",
    )
    .fetch_all(&state.pool)
    .await
    .unwrap();
    assert!(tables.len() > 10, "{tables:?}");
    for table in &tables {
        let holds: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "select exists (select 1 from {table} t where t::text like $1)"
        )))
        .bind(format!("%{CODE}%"))
        .fetch_one(&state.pool)
        .await
        .unwrap();
        assert!(!holds, "{table} holds the gate code");
    }
    let dir = tempfile::tempdir().unwrap();
    let archive = dir.path().join("gate.knobas");
    knobas_db::backup::dump(&connector, &archive)
        .await
        .expect("take a backup");
    let sql = knobas_db::backup::archive_sql(&archive).await.unwrap();
    assert!(
        sql.contains("2026-12-01T12:00:00Z"),
        "the backup holds the source's config"
    );
    assert!(!sql.contains(CODE), "the backup holds the gate code");

    let log = app_log_lines();
    for typed in [CODE, "Quay-Other"] {
        assert!(
            !log.contains(typed),
            "a log line holds the gate code {typed}"
        );
    }
    assert!(
        log.lines().any(|line| line.contains(SOURCE)
            && line.contains("while it read or wrote a protected value; they were dropped")),
        "the app's log holds no line of the save: {log}"
    );
    state.scheduler.shutdown().await;
}
