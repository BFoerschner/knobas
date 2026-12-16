//! **Recover with changes…** crosses the boundary (spec #2879, #2882,
//! 1.16.0): a waiting transfer's *Problem* block links its recovery form,
//! whose *Save* is declared direct only, asks in the fixture's words and
//! names the transfer's *Overview* as its address after. The recovery is
//! sent directly with every field; done, the transfer walks on by the clock
//! and the fixture keeps the new values. One that moved on since the form
//! was read is refused with the fixture's reason, and a transfer that isn't
//! waiting answers the form's address with a note. A component built
//! against 1.15.0 declares no direct-only action and draws none of it.
//!
//! Each message the transfer holds is a **loose-file field** (#2883): its
//! key crosses as the value read and its bytes as edited. A changed one is
//! kept as a new version, which *Messages* lists as written again, and
//! the component's log lines, which quote it, are dropped while the action
//! runs. A component built against 1.15.0 is handed no bytes.

use knobas_source::direct::{DirectAction, DirectAnswer, DirectBytes, DirectField};
use knobas_source::page::{PageAddress, ViewState};
use knobas_source::table::TableRow;
use knobas_source::view::{Block, FormField, FormKind, LooseAt, LooseBytes, SourceView, ViewValue};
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
            .filter(|field| !matches!(field.kind, FormKind::LooseFile { .. }))
            .map(|field| {
                let read = match &field.kind {
                    FormKind::Text { value, .. } | FormKind::LongText { value, .. } => {
                        value.clone()
                    }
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
/// its variables as text fields and its messages as loose-file fields, *Save* a direct-only action that asks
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
                FormKind::Text { .. } | FormKind::LongText { .. } | FormKind::LooseFile { .. }
            )),
        "{fields:?}"
    );
    // Its messages are loose-file fields (#2883), clause 50 holding them.
    assert_eq!(shown.check_loose_fields(&d.direct_actions), Ok(()));
    assert!(
        loose_key(&fields, "ordersOut").ends_with("-m2"),
        "{fields:?}"
    );
    assert!(
        loose_key(&fields, "statusIn").contains("-m"),
        "the gzip one: {fields:?}"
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
        proposed: None,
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

/// The bytes of loose file `key` that the view of `address` named, read
/// whole.
async fn bytes_of(source: &dyn Source, address: &PageAddress, key: &str) -> Vec<u8> {
    match source
        .loose_bytes(&LooseAt::Page(address.clone()), key, None, 50 * 1024 * 1024)
        .await
        .expect("the read crosses")
    {
        Some(LooseBytes::Read(bytes)) => bytes,
        other => panic!("{key} read whole: {other:?}"),
    }
}

/// The loose-file field `id` of `fields`: its loose file's key.
fn loose_key(fields: &[FormField], id: &str) -> String {
    fields
        .iter()
        .find_map(|field| match &field.kind {
            FormKind::LooseFile { file } if field.id == id => Some(file.key.clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("a loose-file field {id} among {fields:?}"))
}

/// **A changed message crosses as bytes** (#2883): the waiting transfer's
/// form names its EDIFACT `ordersOut` and its gzip `statusIn` as loose-file
/// fields, clause 50 holding them. Recovered with `ordersOut` edited in ISO
/// 8859-1 and `statusIn` handed back as read, it is done; *Messages* lists
/// the new version of `ordersOut` following the one read, and its bytes are
/// those sent, `ü` a single byte. The fixture logged the message it was
/// handed, and the host dropped the line. Before that, a form read at
/// another version of the message is refused, a refusal quoting the
/// message reaches the reader with the quote taken out, and a message past
/// 50 MiB is refused by the host. Sent again from the same form, the
/// transfer has moved on and it is refused with the fixture's reason.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_changed_loose_file_crosses_as_bytes_and_its_log_lines_are_dropped() {
    const ID: &str = "yard-recover-2883";
    let lines = crate::limits::logged();
    let source = knobas_wasm_host::load_fixture()
        .build(knobas_source::instance::SourceInstance {
            id: ID.to_owned(),
            kind: "wasm-fixture".to_owned(),
            display_name: "Harbour yard".to_owned(),
            base_url: "https://yard.example".to_owned(),
            auth: None,
            secret: None,
            account: None,
            config: json!({ "lanes": true, "now": NOON, "kept_script": true }),
        })
        .expect("the fixture builds");
    let waiting = first_in(&*source, "waiting").await;
    let entity = waiting.entity.clone().unwrap();
    let path = waiting.path.clone().unwrap();
    let form = at(&path, Some("recover"));
    let shown = view(&*source, &form).await;
    assert_eq!(
        shown.check_loose_fields(&source.descriptor().direct_actions),
        Ok(())
    );
    let (fields, ..) = form_of(&shown).expect("the form");
    let orders = loose_key(&fields, "ordersOut");
    let status = loose_key(&fields, "statusIn");
    let read = bytes_of(&*source, &form, &orders).await;
    assert!(
        read.windows(6).any(|w| w == b"M\xfcller"),
        "ISO 8859-1 as read"
    );
    let mut edited = read.clone();
    let at_name = edited.windows(6).position(|w| w == b"M\xfcller").unwrap();
    edited.splice(at_name..at_name + 6, b"M\xfcller-B\xe4cker".iter().copied());
    let gzip = bytes_of(&*source, &form, &status).await;
    let with = |read: &str, edited: &[u8]| {
        let mut action = recovered(&entity, &fields, &[]);
        action.fields.push(DirectField::Bytes {
            id: "ordersOut".into(),
            read: read.to_owned(),
            edited: Some(DirectBytes::new(edited.to_vec())),
        });
        action
    };
    // A form read at another version of the message is refused, nothing
    // written (the fixture's version check, not its step check).
    let DirectAnswer::Refused { reason } = source
        .direct_action(with(&format!("{orders}-r1"), &edited))
        .await
        .expect("it crosses")
    else {
        panic!("refused");
    };
    assert!(
        reason.contains("written again since the form was read"),
        "{reason}"
    );
    // A refusal that quotes the message, as ISO 8859-1 decodes it, reaches
    // the reader with the quote taken out.
    let headless = &read[read.windows(4).position(|w| w == b"NAD+").unwrap()..];
    let DirectAnswer::Refused { reason } = source
        .direct_action(with(&orders, headless))
        .await
        .expect("it crosses")
    else {
        panic!("refused");
    };
    assert!(
        reason.starts_with("ordersOut is no EDIFACT interchange: it starts with [redacted]")
            && !reason.contains("ller")
            && !reason.contains("Bremen"),
        "{reason}"
    );
    // Past 50 MiB a loose file is refused by the host, nothing sent.
    let past = vec![b'x'; usize::try_from(knobas_source::view::BYTES_CAP).unwrap() + 1];
    let error = source
        .direct_action(with(&orders, &past))
        .await
        .expect_err("refused by the host");
    assert!(
        error.to_string().contains("more than the 50 MiB"),
        "{error}"
    );
    let mut action = recovered(&entity, &fields, &[]);
    action.fields.extend([
        DirectField::Bytes {
            id: "ordersOut".into(),
            read: orders.clone(),
            edited: Some(DirectBytes::new(edited.clone())),
        },
        DirectField::Bytes {
            id: "statusIn".into(),
            read: status.clone(),
            edited: Some(DirectBytes::new(gzip)),
        },
    ]);
    let answer = source
        .direct_action(action.clone())
        .await
        .expect("it crosses");
    assert_eq!(answer, DirectAnswer::Done { line: None });

    let messages = view(&*source, &at(&path, Some("messages"))).await;
    let files: Vec<_> = messages
        .every_block()
        .into_iter()
        .find_map(|block| match block {
            Block::FileList { files, .. } => {
                Some(files.iter().map(|entry| entry.file.clone()).collect())
            }
            _ => None,
        })
        .expect("a file list");
    let again: Vec<_> = files
        .iter()
        .filter(|file| file.key.contains("-r"))
        .collect();
    assert_eq!(
        again.len(),
        1,
        "only the changed message is written again: {files:?}"
    );
    assert_eq!(again[0].follows.as_deref(), Some(orders.as_str()));
    assert_eq!(again[0].key, format!("{orders}-r1"));
    let messages_at = at(&path, Some("messages"));
    assert_eq!(
        bytes_of(&*source, &messages_at, &again[0].key).await,
        edited
    );

    let ours: Vec<String> = lines
        .lock()
        .unwrap()
        .iter()
        .filter(|(source, _)| source == ID)
        .map(|(_, message)| message.clone())
        .collect();
    assert!(
        ours.iter()
            .all(|line| !line.contains("recovering") && !line.contains("ller")),
        "the message reached the log: {ours:?}"
    );
    assert!(
        ours.iter().any(
            |line| line.contains("while it read or wrote a protected value; they were dropped")
        ),
        "{ours:?}"
    );

    let DirectAnswer::Refused { reason } = source.direct_action(action).await.expect("it crosses")
    else {
        panic!("refused");
    };
    assert!(
        reason.contains("moved on since the form was read"),
        "{reason}"
    );
}

/// **A component built against 1.15.0 is handed no bytes** (#2883): a
/// direct action carrying a loose file is refused by name, nothing sent.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_1_15_component_is_handed_no_bytes() {
    let older = yard(
        &knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component_v1_15()),
        json!({ "lanes": true, "now": NOON }),
    );
    let lane = older
        .descriptor()
        .direct_actions
        .first()
        .map(|decl| decl.id.clone())
        .expect("the 1.15.0 build declares a direct action");
    let error = older
        .direct_action(DirectAction {
            id: lane,
            entity: "yard:lane-reefer".into(),
            address: None,
            fields: vec![DirectField::Bytes {
                id: "ordersOut".into(),
                read: "T-1-m2".into(),
                edited: Some(DirectBytes::new(b"UNA".to_vec())),
            }],
        })
        .await
        .expect_err("refused");
    assert!(
        error
            .to_string()
            .contains("hands no loose file to a direct action"),
        "{error}"
    );
}

/// **The keys budget's 1 MB message** (#2886): where the config says
/// `"form_message_lines"`, the form of a waiting transfer that holds the
/// invoice names a long one of that many lines of goods, at a key of its
/// own, and its byte read answers it whole, 1,000,053 bytes for 10,300
/// lines, under the fixture's 1 MiB limit. The invoice as written is read
/// as ever, so *Messages* and its keys meet no long one.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_waiting_transfer_s_form_holds_a_long_invoice_where_the_config_asks() {
    let source = yard(
        &knobas_wasm_host::load_fixture(),
        json!({ "lanes": true, "now": NOON, "form_message_lines": 10_300 }),
    );
    let waiting = yard_rows(&*source).await.into_iter().filter(
        |row| matches!(&row.cells[0], Some(ViewValue::State { word, .. }) if word == "waiting"),
    );
    for row in waiting {
        let path = row.path.clone().expect("a transfer's address");
        let address = at(&path, Some("recover"));
        let (fields, ..) = form_of(&view(&*source, &address).await).expect("the form");
        let Some(file) = fields.iter().find_map(|field| match &field.kind {
            FormKind::LooseFile { file } if field.id == "invoiceOut" => Some(file.clone()),
            _ => None,
        }) else {
            continue;
        };
        assert_eq!(file.key, format!("{}-m3-lines10300", row.key));
        assert_eq!(file.size, Some(1_000_053), "{file:?}");
        let long = String::from_utf8(bytes_of(&*source, &address, &file.key).await).expect("UTF-8");
        assert_eq!(long.len(), 1_000_053);
        assert!(long.contains(r#"<line no="10300" sku="SKU-10300" qty="5" unit="EA" price="410.00">Corner casting guard</line>"#));
        assert!(
            long.ends_with("  </lines>\n</invoice>\n"),
            "{}",
            &long[long.len() - 40..]
        );
        let written = bytes_of(&*source, &address, &format!("{}-m3", row.key)).await;
        assert_eq!(written.len(), 710, "the invoice as written");
        return;
    }
    panic!("no waiting transfer at noon holds the invoice");
}

/// **The guide's loose file in a form is the fixture's** (#2885): its field
/// is a loose-file field of the first waiting transfer's recovery form at
/// noon, as the fixture draws it, and its bytes value is what the shell
/// hands for that field left alone, the key as read and the bytes as read,
/// each shortened as the guide's other examples are.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_guide_s_loose_file_field_and_bytes_value_are_the_fixture_s() {
    const GUIDE: &str = include_str!("../../../../docs/adapters/pages.md");
    let section = GUIDE
        .split("\n### ")
        .find(|part| part.starts_with("A loose file in a form\n"))
        .expect("pages.md has a section `### A loose file in a form`");
    let examples: Vec<serde_json::Value> = section
        .split("```json\n")
        .skip(1)
        .map(|example| {
            let example = example.split("\n```").next().unwrap_or_default();
            serde_json::from_str(example).unwrap_or_else(|error| panic!("{error}: {example}"))
        })
        .collect();
    let [field, handed] = examples.as_slice() else {
        panic!("two examples, a field and a bytes value: {examples:#?}");
    };
    let source = yard(
        &knobas_wasm_host::load_fixture(),
        json!({ "lanes": true, "now": NOON }),
    );
    let waiting = first_in(&*source, "waiting").await;
    let form = at(&waiting.path.clone().unwrap(), Some("recover"));
    let (fields, ..) = form_of(&view(&*source, &form).await).expect("the form");
    let drawn = fields
        .iter()
        .find(|drawn| crate::pages::shortens(field, &serde_json::to_value(drawn).unwrap()))
        .unwrap_or_else(|| panic!("no field of the form is the guide's {field:#}: {fields:#?}"));
    let key = loose_key(&fields, &drawn.id);
    let as_read = DirectField::Bytes {
        id: drawn.id.clone(),
        read: key.clone(),
        edited: Some(DirectBytes::new(bytes_of(&*source, &form, &key).await)),
    };
    let as_read = serde_json::to_value(as_read).unwrap();
    assert!(
        crate::pages::shortens(handed, &as_read),
        "the shell hands {as_read:#}, not {handed:#}"
    );
}
