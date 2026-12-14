//! **Recover with changes…** crosses the boundary (spec #2879, #2882,
//! 1.16.0): a waiting transfer's *Problem* block links its recovery form,
//! whose *Save* is declared direct only, asks in the fixture's words and
//! names the transfer's *Overview* as its address after. The recovery is
//! sent directly with every field; done, the transfer walks on by the clock
//! and the fixture keeps the new values. One that moved on since the form
//! was read is refused with the fixture's reason, and a transfer that isn't
//! waiting answers the form's address with a note. A component built
//! against 1.15.0 declares no direct-only action and draws none of it.

use knobas_source::direct::{DirectAction, DirectAnswer, DirectField};
use knobas_source::page::{PageAddress, ViewState};
use knobas_source::table::TableRow;
use knobas_source::view::{Block, FormField, FormKind, SourceView, ViewValue};
use knobas_source::{RefreshAnswer, Source};
use serde_json::json;

use crate::pages::{movable_yard, yard, yard_rows};

const PAGE: &str = "wasm-fixture:survey-desk";
const NOON: &str = "2026-12-01T12:00:00Z";
const RECOVER: &str = "recover_with_changes";

fn at(path: &str, tab: Option<&str>) -> PageAddress {
    let mut address = PageAddress::new(PAGE, path);
    if let Some(tab) = tab {
        address.state.insert("tab".into(), vec![tab.into()]);
    }
    address
}

async fn view(source: &dyn Source, address: &PageAddress) -> SourceView {
    source
        .page_view(address)
        .await
        .expect("the read crosses")
        .expect("the fixture has the page")
}

/// The first transfer of the yard in state `word`, by its row.
async fn first_in(source: &dyn Source, word: &str) -> TableRow {
    yard_rows(source)
        .await
        .into_iter()
        .find(|row| matches!(&row.cells[0], Some(ViewValue::State { word: w, .. }) if w == word))
        .unwrap_or_else(|| panic!("a {word} transfer"))
}

/// A form as drawn: its fields, its *Save*'s ask, its address after and
/// the action its *Save* sends.
type Drawn = (Vec<FormField>, Option<String>, Option<ViewState>, String);

/// The form a view draws, with its *Save*'s ask and its address after.
fn form_of(view: &SourceView) -> Option<Drawn> {
    view.every_block()
        .into_iter()
        .find_map(|block| match block {
            Block::Form {
                fields,
                save,
                after,
                ..
            } => Some((
                fields.clone(),
                save.ask.clone(),
                after.clone(),
                save.id.clone(),
            )),
            _ => None,
        })
}

/// *Recover* pressed on `fields`, `changed` edited: every field as read and
/// as edited, as the shell sends it.
fn recovered(entity: &str, fields: &[FormField], changed: &[(&str, &str)]) -> DirectAction {
    DirectAction {
        id: RECOVER.into(),
        entity: entity.into(),
        address: None,
        fields: fields
            .iter()
            .map(|field| {
                let read = match &field.kind {
                    FormKind::Text { value } | FormKind::LongText { value } => value.clone(),
                    other => panic!("a text field: {other:?}"),
                };
                let edited = changed
                    .iter()
                    .find(|(id, _)| *id == field.id)
                    .map_or_else(|| read.clone(), |(_, value)| (*value).to_owned());
                DirectField::Plain {
                    id: field.id.clone(),
                    read,
                    edited,
                }
            })
            .collect(),
    }
}

async fn state_of(source: &dyn Source, entity: &str) -> serde_json::Value {
    let RefreshAnswer::Item(item) = source.refresh(entity).await.expect("refreshed") else {
        panic!("{entity} is read back");
    };
    item.payload["state"].clone()
}

/// The *Problem* block of a waiting transfer links its form at
/// `tab=recover`; the form crosses typed: the step it waits at read-only,
/// its variables as text fields, *Save* a direct-only action that asks
/// *Recover transfer <key>*, and `{}`, its *Overview*, as the address after.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_waiting_transfer_links_its_recovery_form_which_crosses_typed() {
    let source = movable_yard(NOON);
    assert!(
        source.descriptor().direct_only(RECOVER),
        "{:?}",
        source.descriptor().direct_actions
    );
    let waiting = first_in(&*source, "waiting").await;
    let overview = view(&*source, &at(&waiting.path.clone().unwrap(), None)).await;
    let links = overview
        .every_block()
        .into_iter()
        .find_map(|block| match block {
            Block::Problem { links, .. } => Some(links.clone()),
            _ => None,
        })
        .expect("a problem block");
    let link = links
        .iter()
        .find(|link| link.label == "Recover with changes…")
        .unwrap_or_else(|| panic!("the link among {links:?}"));
    assert_eq!(
        link.state.get("tab").map(Vec::as_slice),
        Some(&["recover".to_owned()][..])
    );
    let shown = view(&*source, &at(&link.path, Some("recover"))).await;
    // Battery clauses 46 and 49 hold it: the walk reaches no address only a
    // link opens, so their own checks are run on the form here.
    let d = source.descriptor();
    let keys = d
        .roles
        .iter()
        .find_map(|claim| claim.page.as_ref().filter(|_| claim.role == PAGE))
        .map(|page| page.state_keys.clone())
        .expect("the page names its keys");
    assert_eq!(
        shown.check_forms(&d.source_actions, &d.direct_actions),
        Ok(())
    );
    assert_eq!(shown.check_direct_only(&d.direct_actions, &keys), Ok(()));
    assert_eq!(knobas_source::direct::check_only(&d), Ok(()));
    let (fields, ask, after, save) = form_of(&shown).expect("the form");
    assert_eq!(save, RECOVER);
    assert_eq!(ask, Some(format!("Recover transfer {}", waiting.key)));
    assert_eq!(after, Some(ViewState::new()));
    assert_eq!(fields[0].id, "waitsAt");
    assert!(fields[0].read_only);
    assert!(
        fields[1..].iter().all(|field| !field.read_only
            && matches!(
                field.kind,
                FormKind::Text { .. } | FormKind::LongText { .. }
            )),
        "{fields:?}"
    );
    assert!(fields.len() > 1, "its variables: {fields:?}");
}

/// A recovery sent directly with a variable changed is done: the
/// transfer walks on by the clock and the fixture keeps the new value. Sent
/// again from the same form, the transfer has moved on, and it is refused
/// with the fixture's reason.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_recovery_is_sent_directly_and_the_transfer_walks_on() {
    let source = movable_yard(NOON);
    let waiting = first_in(&*source, "waiting").await;
    let entity = waiting.entity.clone().unwrap();
    let (fields, ..) = form_of(
        &view(
            &*source,
            &at(&waiting.path.clone().unwrap(), Some("recover")),
        )
        .await,
    )
    .expect("the form");
    let changed = fields[1].id.clone();
    let action = recovered(&entity, &fields, &[(changed.as_str(), "released")]);
    let answer = source
        .direct_action(action.clone())
        .await
        .expect("it crosses");
    assert_eq!(answer, DirectAnswer::Done { line: None });
    assert_ne!(state_of(&*source, &entity).await, "waiting");
    let kept = source
        .reachable_transitions(&format!("kept:get recovered-{}", waiting.key))
        .await
        .expect("the script runs");
    let kept: serde_json::Value = serde_json::from_str(&kept[0]).expect("the values as JSON");
    assert_eq!(kept[changed.as_str()], "released", "{kept}");
    assert!(kept.get("waitsAt").is_none(), "{kept}");

    let again = source.direct_action(action).await.expect("it crosses");
    let DirectAnswer::Refused { reason } = again else {
        panic!("refused: {again:?}");
    };
    assert!(
        reason.contains("it moved on since the form was read"),
        "{reason}"
    );
}

/// A form read at one step, sent while the transfer waits at another, is
/// refused with the fixture's reason and nothing is kept.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_recovery_read_at_another_step_is_refused() {
    let source = movable_yard(NOON);
    let waiting = first_in(&*source, "waiting").await;
    let entity = waiting.entity.clone().unwrap();
    let (mut fields, ..) = form_of(
        &view(
            &*source,
            &at(&waiting.path.clone().unwrap(), Some("recover")),
        )
        .await,
    )
    .expect("the form");
    fields[0].kind = FormKind::Text {
        value: "Some other step".into(),
    };
    let answer = source
        .direct_action(recovered(&entity, &fields, &[]))
        .await
        .expect("it crosses");
    let DirectAnswer::Refused { reason } = answer else {
        panic!("refused: {answer:?}");
    };
    assert!(reason.contains("not at Some other step"), "{reason}");
    assert_eq!(state_of(&*source, &entity).await, "waiting");
}

/// A transfer that isn't waiting answers the form's address with a note
/// saying so, and draws no form.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_transfer_that_is_not_waiting_says_so_on_the_form_s_address() {
    let source = movable_yard(NOON);
    let running = first_in(&*source, "running").await;
    let shown = view(
        &*source,
        &at(&running.path.clone().unwrap(), Some("recover")),
    )
    .await;
    assert!(form_of(&shown).is_none());
    let note = shown
        .every_block()
        .into_iter()
        .find_map(|block| match block {
            Block::Note { text, .. } => Some(text.clone()),
            _ => None,
        })
        .expect("a note");
    assert_eq!(
        note,
        format!(
            "{} is not waiting at a step, so there is nothing to recover with changes.",
            running.key
        )
    );
}

/// A component built against 1.15.0 declares no direct-only action, and
/// its waiting transfer's *Problem* block links no recovery form.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_1_15_component_declares_no_direct_only_action() {
    let older = yard(
        &knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component_v1_15()),
        json!({ "lanes": true, "now": NOON }),
    );
    assert!(
        older
            .descriptor()
            .direct_actions
            .iter()
            .all(|decl| !decl.only),
        "{:?}",
        older.descriptor().direct_actions
    );
    assert!(
        !older
            .descriptor()
            .source_actions
            .iter()
            .any(|id| id == RECOVER)
    );
    let waiting = first_in(&*older, "waiting").await;
    let overview = view(&*older, &at(&waiting.path.clone().unwrap(), None)).await;
    for block in overview.every_block() {
        if let Block::Problem { links, .. } = block {
            assert!(
                links
                    .iter()
                    .all(|link| link.label != "Recover with changes…"),
                "{links:?}"
            );
        }
    }
}
