//! **Recover with changes…** through the app's commands (spec #2879,
//! #2882): over the fixture's page, as `page_writes` runs it. A waiting
//! transfer's recovery form is saved by a source action the fixture
//! declares **direct only**: sent directly with only a variable changed, it
//! leaves no row in the write queue, the transfer is read back and followed
//! until it rests, and the queue refuses the same action outright. One sent
//! after the transfer moved on is refused with the fixture's reason.
//!
//! A message the transfer holds is a **loose-file field** (#2883): read once
//! a session through the byte read, never by a watch read; its edit arrives
//! at the fixture as bytes in the set picked, and *Messages* then lists the
//! new version as written again. Nothing of the edit rests in a table, a
//! log line or a backup.

use knobas_app::commands::sources::{LooseRead, loose_bytes_inner};
use knobas_app::sources::crud::DirectReply;
use knobas_app::sources::crud::LooseRef;
use knobas_app::sources::{SourcesState, write_queue};
use knobas_source::direct::{DirectAction, DirectBytes, DirectField};
use knobas_source::page::PageAddress;
use knobas_source::view::{Block, FormField, FormKind, LooseAt, LooseFile};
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
            .filter(|field| !matches!(field.kind, FormKind::LooseFile { .. }))
            .map(|field| {
                let (FormKind::Text { value, .. } | FormKind::LongText { value, .. }) = &field.kind
                else {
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

/// The loose file of field `id` among `fields`.
fn loose_file(fields: &[FormField], id: &str) -> LooseFile {
    fields
        .iter()
        .find_map(|field| match &field.kind {
            FormKind::LooseFile { file } if field.id == id => Some(file.clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("the loose-file field {id} among {fields:?}"))
}

/// Loose file `file`'s bytes as the page reads them on `address`, through
/// the command's body.
async fn read_whole(state: &SourcesState, address: &PageAddress, file: &LooseFile) -> Vec<u8> {
    let at = LooseAt::Page(address.clone());
    let (read, bytes) = loose_bytes_inner(
        &state.pool,
        &state.secrets,
        &state.registry,
        &state.live,
        LooseRef {
            source_id: "yard",
            at: &at,
            file,
        },
    )
    .await
    .expect("the read answers");
    assert_eq!(read, LooseRead::Read, "{} read whole", file.key);
    bytes
}

/// How many byte reads the fixture was asked so far, as its kept memory
/// counts them (`"kept_script": true`).
async fn asked(state: &SourcesState) -> u64 {
    let kept = knobas_app::sources::crud::reachable_transitions(
        &state.pool,
        &state.secrets,
        &state.registry,
        &state.live,
        "yard:kept:get loose-asks",
    )
    .await
    .expect("the script runs");
    match kept.as_slice() {
        [n] if n == "none" => 0,
        [n] => n.parse().expect("a count"),
        other => panic!("one answer: {other:?}"),
    }
}

/// **A message edited in the form** (#2883): the recovery form names the
/// waiting transfer's EDIFACT `ordersOut` and its gzip `statusIn`, and no
/// read of the form, as the watch reads it, asks the fixture for a byte.
/// Read when the form opens, each message is read once a session. Recovered
/// with `ordersOut` edited, its `ü` kept in ISO 8859-1, and `statusIn`
/// handed back as read, it is done with nothing queued, and *Messages*
/// lists the new version, following the one read, so the viewer offers
/// *Compare with before*; its bytes are those sent. Then no table, no line
/// of the app's log and no backup holds the edit.
#[tokio::test(flavor = "multi_thread")]
async fn an_edited_loose_file_arrives_in_its_set_and_rests_nowhere() {
    const MARK: &str = "Baecker-2883";
    crate::page_forms::app_log();
    let connector = knobas_db::test_util::scratch_database("page_recover_message").await;
    let state = crate::page_writes::movable_on(connector.clone()).await;
    let (key, entity) = waiting(&state).await;
    let mut form = PageAddress::new(PAGE, format!("transfer/{key}"));
    form.state.insert("tab".into(), vec!["recover".into()]);
    let (item, fields, save) = form_of(&state, &key).await;
    let orders = loose_file(&fields, "ordersOut");
    let status = loose_file(&fields, "statusIn");
    assert!(orders.unchanging && status.unchanging, "{fields:?}");
    for _ in 0..3 {
        read(&state, &form).await;
    }
    assert_eq!(asked(&state).await, 0, "a read of the form reads no byte");

    let as_read = read_whole(&state, &form, &orders).await;
    assert_eq!(read_whole(&state, &form, &orders).await, as_read);
    let gzip = read_whole(&state, &form, &status).await;
    assert!(gzip.starts_with(&[0x1f, 0x8b]), "the gzip message");
    read(&state, &form).await;
    assert_eq!(asked(&state).await, 2, "each message read once a session");

    let name = as_read
        .windows(6)
        .position(|w| w == b"M\xfcller")
        .expect("Müller in ISO 8859-1");
    let mut edited = as_read.clone();
    let to = format!("M\u{fc}ller {MARK}");
    let latin1: Vec<u8> = to
        .chars()
        .map(|c| u8::try_from(u32::from(c)).unwrap())
        .collect();
    edited.splice(name..name + 6, latin1);
    let mut action = recovered(&item, &save, &fields, &[]);
    action.fields.extend([
        DirectField::Bytes {
            id: "ordersOut".into(),
            read: orders.key.clone(),
            edited: Some(DirectBytes::new(edited.clone())),
        },
        DirectField::Bytes {
            id: "statusIn".into(),
            read: status.key.clone(),
            edited: Some(DirectBytes::new(gzip)),
        },
    ]);
    assert_eq!(
        direct(&state, action).await,
        DirectReply::Done { line: None }
    );
    assert_eq!(queued(&state).await, 0, "nothing queued");

    let messages = crate::loose_files::messages_tab(&key);
    let again = match read(&state, &messages)
        .await
        .every_block()
        .into_iter()
        .find_map(|block| match block {
            Block::FileList { files, .. } => files
                .iter()
                .find(|entry| entry.file.follows.as_deref() == Some(orders.key.as_str()))
                .map(|entry| (entry.file.clone(), entry.line.clone())),
            _ => None,
        }) {
        Some(found) => found,
        None => panic!("Messages lists the new version of {}", orders.key),
    };
    assert_eq!(again.0.path, orders.path, "at the same path");
    assert_eq!(again.1.as_deref(), Some("Written by Recover with changes"));
    let arrived = read_whole(&state, &messages, &again.0).await;
    assert_eq!(arrived, edited);
    assert!(
        arrived.windows(2).all(|w| w != [0xc3, 0xbc]) && arrived.contains(&0xfc),
        "ü as one byte of ISO 8859-1"
    );
    let _ = entity;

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
        .bind(format!("%{MARK}%"))
        .fetch_one(&state.pool)
        .await
        .unwrap();
        assert!(!holds, "{table} holds the edited message");
    }
    let dir = tempfile::tempdir().unwrap();
    let archive = dir.path().join("message.knobas");
    knobas_db::backup::dump(&connector, &archive)
        .await
        .expect("take a backup");
    let sql = knobas_db::backup::archive_sql(&archive).await.unwrap();
    assert!(
        sql.contains("kept_script"),
        "the backup holds the source's config"
    );
    assert!(!sql.contains(MARK), "the backup holds the edited message");
    assert!(
        !crate::page_forms::app_log_lines().contains(MARK),
        "a log line holds the edited message"
    );
    state.scheduler.shutdown().await;
}
