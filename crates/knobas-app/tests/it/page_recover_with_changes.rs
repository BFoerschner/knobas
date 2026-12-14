//! **Recover with changes…** through the app's commands (spec #2879,
//! #2882): over the fixture's page, as `page_writes` runs it. A waiting
//! transfer's recovery form is saved by a source action the fixture
//! declares **direct only**: sent directly with only a variable changed, it
//! leaves no row in the write queue, the transfer is read back and followed
//! until it rests, and the queue refuses the same action outright. One sent
//! after the transfer moved on is refused with the fixture's reason.

use knobas_app::sources::crud::DirectReply;
use knobas_app::sources::{SourcesState, write_queue};
use knobas_source::direct::{DirectAction, DirectField};
use knobas_source::page::PageAddress;
use knobas_source::view::{Block, FormField, FormKind};
use serde_json::json;

use crate::page_writes::{PAGE, ahead, mirrored, movable, read, rows, state_of};

const RECOVER: &str = "recover_with_changes";

/// A waiting transfer of the yard: its key and its entity id.
async fn waiting(state: &SourcesState) -> (String, String) {
    let row = rows(&read(state, &PageAddress::new(PAGE, "")).await)
        .into_iter()
        .find(|row| state_of(row) == "waiting")
        .expect("a waiting transfer");
    (row.key.clone(), row.entity.clone().expect("its item"))
}

/// The recovery form of transfer `key`: its target, its fields and the
/// action its *Save* sends.
async fn form_of(state: &SourcesState, key: &str) -> (String, Vec<FormField>, String) {
    let mut address = PageAddress::new(PAGE, format!("transfer/{key}"));
    address.state.insert("tab".into(), vec!["recover".into()]);
    match read(state, &address).await.every_block().last() {
        Some(Block::Form {
            item: Some(item),
            fields,
            save,
            ..
        }) => (item.clone(), fields.clone(), save.id.clone()),
        other => panic!("a recovery form on {key}: {other:?}"),
    }
}

/// *Recover* as the shell sends it: every field as read and as edited,
/// `changed` edited.
fn recovered(item: &str, id: &str, fields: &[FormField], changed: &[(&str, &str)]) -> DirectAction {
    DirectAction {
        id: id.into(),
        entity: item.into(),
        address: None,
        fields: fields
            .iter()
            .map(|field| {
                let (FormKind::Text { value } | FormKind::LongText { value }) = &field.kind else {
                    panic!("a text field: {field:?}");
                };
                let edited = changed
                    .iter()
                    .find(|(id, _)| *id == field.id)
                    .map_or_else(|| value.clone(), |(_, to)| (*to).to_owned());
                DirectField::Plain {
                    id: field.id.clone(),
                    read: value.clone(),
                    edited,
                }
            })
            .collect(),
    }
}

async fn direct(state: &SourcesState, action: DirectAction) -> DirectReply {
    knobas_app::sources::crud::direct_action(
        &state.pool,
        &state.secrets,
        &state.registry,
        &state.live,
        &state.scheduler,
        action,
    )
    .await
    .expect("the source answers")
}

async fn queued(state: &SourcesState) -> i64 {
    sqlx::query_scalar("select count(*) from knobas.write_queue")
        .fetch_one(&state.pool)
        .await
        .unwrap()
}

/// **A recovery with only a variable changed is a direct write** (#2882):
/// answered done at once, no row in the write queue, the transfer read back
/// running again, followed though no page shows it, and once the clock walks
/// it to rest the follow brings that in and ends. The queue refuses the
/// direct-only action outright, so nothing of it is queued that way either.
#[tokio::test(flavor = "multi_thread")]
async fn a_recovery_is_direct_queues_nothing_and_is_followed_until_it_rests() {
    let state = movable("page_recover_with_changes").await;
    let (key, entity) = waiting(&state).await;
    let (item, fields, save) = form_of(&state, &key).await;
    assert_eq!((item.as_str(), save.as_str()), (entity.as_str(), RECOVER));
    let variable = fields[1].id.clone();

    let refused = write_queue::submit_in_background(
        &state,
        json!({ "SourceAction": { "entity": entity, "id": RECOVER, "fields": { variable.as_str(): "released" } } }),
    )
    .await
    .expect_err("a direct-only action is never queued");
    assert!(
        refused.message.contains("direct only"),
        "{}",
        refused.message
    );

    let answer = direct(
        &state,
        recovered(&item, &save, &fields, &[(&variable, "released")]),
    )
    .await;
    assert_eq!(answer, DirectReply::Done { line: None });
    assert_eq!(queued(&state).await, 0, "nothing queued");
    assert_eq!(
        mirrored(&state, &entity).await.as_deref(),
        Some("running"),
        "read back before the answer"
    );
    let followed = || knobas_app::sources::follow_run::followed(&state.scheduler, "yard");
    crate::refresh::until("the recovered transfer is followed", || async {
        followed() == [entity.clone()]
    })
    .await;
    ahead(&state, 600).await;
    crate::refresh::until("the follow brings it rested", || async {
        mirrored(&state, &entity).await.as_deref() != Some("running")
    })
    .await;
    crate::refresh::until("the follow ends", || async { followed().is_empty() }).await;
    assert_eq!(queued(&state).await, 0);
    state.scheduler.shutdown().await;
}

/// **A transfer that moved on since the form was read** (#2882): the form
/// is read, the transfer recovered from it, and the same form sent again is
/// refused with the fixture's reason, nothing queued.
#[tokio::test(flavor = "multi_thread")]
async fn a_recovery_of_a_transfer_that_moved_on_is_refused_with_the_fixture_s_reason() {
    let state = movable("page_recover_with_changes_moved").await;
    let (key, _) = waiting(&state).await;
    let (item, fields, save) = form_of(&state, &key).await;
    let action = recovered(&item, &save, &fields, &[]);
    assert_eq!(
        direct(&state, action.clone()).await,
        DirectReply::Done { line: None }
    );
    let DirectReply::Refused { reason } = direct(&state, action).await else {
        panic!("refused");
    };
    assert!(
        reason.starts_with(&format!("{key} is running now, not waiting")),
        "{reason}"
    );
    assert_eq!(queued(&state).await, 0);
    state.scheduler.shutdown().await;
}
