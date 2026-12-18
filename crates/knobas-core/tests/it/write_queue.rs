//! The write queue store, against a real PostgreSQL (issue #42).
//!
//! Same shape as `stores.rs` and for the same reason: one database is shared
//! by every test in this file and they run concurrently, so each test seeds
//! entity ids unique to itself rather than truncating tables its neighbours
//! are using.
//!
//! What these assert is what a caller can observe -- a write survives a
//! restart, a changed target produces a held write, a held write never flushes
//! on its own -- never the shape of an internal state machine.

use knobas_core::delivery::Projection;
use knobas_core::entity::EntityRef;
use knobas_core::write_queue::{self as wq, WriteState};
use uuid::Uuid;

/// A migrated pool plus a mirrored ticket unique to this run.
///
/// The **source id** is unique too, not just the key: `due` is scoped by
/// source and the database is shared by every test in this file, so a fixed
/// namespace would make each test its neighbours' fixture.
async fn seeded_pool() -> (sqlx::PgPool, EntityRef) {
    let pool = knobas_db::test_util::test_pool().await;
    knobas_db::migrate::run(&pool).await.unwrap();

    let ticket = EntityRef::new(&format!("wq{}", Uuid::new_v4().simple()), "WQ-1");
    mirror(
        &pool,
        &ticket,
        "a payout fails",
        "a payout fails\n\nit does",
    )
    .await;
    (pool, ticket)
}

/// Put `entity` in the mirror, or move it if it is already there.
async fn mirror(pool: &sqlx::PgPool, entity: &EntityRef, title: &str, body: &str) {
    sqlx::query(
        "insert into knobas.entity (id, kind, title) values ($1,'ticket',$2)
         on conflict (id) do update set title = excluded.title, deleted_at = null",
    )
    .bind(entity.to_string())
    .bind(title)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "insert into sync.item (entity_id, source_id, kind, title, body_text, payload)
         values ($1, $2, 'ticket', $3, $4, '{}'::jsonb)
         on conflict (entity_id) do update
           set title = excluded.title, body_text = excluded.body_text",
    )
    .bind(entity.to_string())
    .bind(&entity.namespace)
    .bind(title)
    .bind(body)
    .execute(pool)
    .await
    .unwrap();
}

/// Queue a comment against `entity`, snapshotting the target as it stands.
async fn queue_comment(pool: &sqlx::PgPool, entity: &EntityRef, body: &str) -> wq::QueuedWrite {
    queue_op(
        pool,
        entity,
        "comment",
        Projection::DeclaredState,
        serde_json::json!({ "Comment": { "entity": entity.to_string(), "body": body } }),
    )
    .await
}

/// Queue a transition against `entity`: an op whose snapshot is the whole
/// mirrored record, so a reply moves it. (A comment adds, and since #752
/// holds only on the declared state, which this fixture's ticket has none of.)
async fn queue_transition(
    pool: &sqlx::PgPool,
    entity: &EntityRef,
    status: &str,
) -> wq::QueuedWrite {
    queue_op(
        pool,
        entity,
        "transition",
        Projection::WHOLE,
        serde_json::json!({ "Transition": { "entity": entity.to_string(), "status": status } }),
    )
    .await
}

async fn queue_op(
    pool: &sqlx::PgPool,
    entity: &EntityRef,
    op: &str,
    shape: Projection,
    payload: serde_json::Value,
) -> wq::QueuedWrite {
    let snapshot = wq::project(
        op,
        shape,
        &payload,
        wq::target_of(pool, entity).await.unwrap().as_ref(),
        None,
    );
    wq::queue(pool, &entity.namespace, entity, op, payload, snapshot)
        .await
        .unwrap()
}

/// Story 8: an edit made while a source cannot take it is still there after a
/// restart. The second pool is a *new connection to the same database*, which
/// is all a restart is from the queue's point of view.
#[tokio::test]
async fn a_queued_write_survives_a_restart() {
    let (pool, ticket) = seeded_pool().await;

    let queued = queue_transition(&pool, &ticket, "In Progress").await;
    assert_eq!(queued.state, WriteState::Pending);
    assert_eq!(queued.entity_id, ticket.to_string());
    assert_eq!(queued.op, "transition");

    drop(pool);
    let restarted = knobas_db::test_util::test_pool().await;
    let found = wq::get(&restarted, queued.id).await.unwrap().unwrap();
    assert_eq!(found.id, queued.id);
    assert_eq!(found.state, WriteState::Pending);
    assert_eq!(found.payload["Transition"]["status"], "In Progress");
    // And the snapshot came back **carrying the target**, not merely matching
    // whatever was stored. Asserting only that the two agree passes just as
    // well when nothing is persisted at all -- and a queue that restarts with
    // an empty snapshot compares against nothing, which is a silent
    // last-write-wins waiting to happen.
    assert_eq!(found.target_snapshot, queued.target_snapshot);
    assert_eq!(found.target_snapshot["op"], "transition");
    assert_eq!(found.target_snapshot["text"], "a payout fails\n\nit does");
    assert_eq!(
        found.target_snapshot,
        wq::project(
            "transition",
            Projection::WHOLE,
            &found.payload,
            wq::target_of(&restarted, &ticket).await.unwrap().as_ref(),
            None
        ),
        "and it is the target as the mirror still records it"
    );
}

/// Story 22: writes against one entity flush in the order they were queued,
/// which means the queue offers exactly one of them at a time -- the oldest.
/// The second cannot be handed out while the first is still owed, or a comment
/// written second lands first.
#[tokio::test]
async fn one_entitys_writes_are_offered_oldest_first_and_one_at_a_time() {
    let (pool, ticket) = seeded_pool().await;
    let source = ticket.namespace.clone();

    let first = queue_comment(&pool, &ticket, "first").await;
    let second = queue_comment(&pool, &ticket, "second").await;

    let due = wq::due(&pool, &source).await.unwrap();
    assert_eq!(
        due.iter().map(|w| w.id).collect::<Vec<_>>(),
        vec![first.id],
        "the second write must wait behind the first"
    );

    wq::sent(&pool, first.id, None).await.unwrap().unwrap();
    let due = wq::due(&pool, &source).await.unwrap();
    assert_eq!(
        due.iter().map(|w| w.id).collect::<Vec<_>>(),
        vec![second.id]
    );
}

/// Story 21 and the other half of story 22: different entities do not block
/// one another, and neither do different sources. A queue that offered one
/// write at a time globally would stop everything for one dead credential.
#[tokio::test]
async fn different_entities_and_sources_never_block_one_another() {
    let (pool, ticket) = seeded_pool().await;
    let other = EntityRef::new(&ticket.namespace, "WQ-2");
    mirror(&pool, &other, "another", "another\n\nbody").await;
    let elsewhere = EntityRef::new(&format!("wq{}", Uuid::new_v4().simple()), "tidewater/api#1");
    mirror(
        &pool,
        &elsewhere,
        "a pull request",
        "a pull request\n\nbody",
    )
    .await;

    // Two writes on the blocked ticket, one on each of the others.
    let blocked = queue_comment(&pool, &ticket, "first").await;
    queue_comment(&pool, &ticket, "second").await;
    let sibling = queue_comment(&pool, &other, "unrelated").await;
    let far = queue_comment(&pool, &elsewhere, "elsewhere").await;

    // The first write is stuck: the server did not answer.
    wq::wait(
        &pool,
        blocked.id,
        wq::WaitReason::Unreachable,
        Some("timed out"),
    )
    .await
    .unwrap()
    .unwrap();

    let mut due: Vec<i64> = wq::due(&pool, &ticket.namespace)
        .await
        .unwrap()
        .iter()
        .map(|w| w.id)
        .collect();
    due.sort_unstable();
    let mut expected = vec![blocked.id, sibling.id];
    expected.sort_unstable();
    assert_eq!(
        due, expected,
        "the sibling entity is not behind the blocked one"
    );

    let elsewhere_due = wq::due(&pool, &elsewhere.namespace).await.unwrap();
    assert_eq!(
        elsewhere_due.iter().map(|w| w.id).collect::<Vec<_>>(),
        vec![far.id],
        "a second source's queue is untouched by the first's"
    );
}

/// Stories 5 and 19: a pending write says why it is waiting, and a refusal is
/// a different thing from a blip -- it stops being offered at all.
#[tokio::test]
async fn a_refusal_stops_being_offered_and_a_blip_does_not() {
    let (pool, ticket) = seeded_pool().await;
    let source = ticket.namespace.clone();

    let write = queue_comment(&pool, &ticket, "hello").await;
    assert!(write.wait_reason.is_none(), "nothing has been tried yet");
    assert!(write.attempted_at.is_none());

    let waited = wq::wait(
        &pool,
        write.id,
        wq::WaitReason::Unauthorized,
        Some("401 from jira"),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(waited.wait_reason, Some(wq::WaitReason::Unauthorized));
    assert_eq!(waited.detail.as_deref(), Some("401 from jira"));
    assert_eq!(waited.attempts, 1);
    assert!(waited.attempted_at.is_some());
    assert_eq!(
        wq::due(&pool, &source).await.unwrap().len(),
        1,
        "a retryable fault is still offered"
    );

    let refused = wq::refuse(&pool, write.id, "issue type does not accept comments")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(refused.state, WriteState::Refused);
    assert_eq!(
        refused.detail.as_deref(),
        Some("issue type does not accept comments"),
        "what the source said is kept, not just that it said no"
    );
    assert!(
        refused.wait_reason.is_none(),
        "a refusal is not a reason to wait"
    );
    assert!(
        wq::due(&pool, &source).await.unwrap().is_empty(),
        "a refused write is never retried"
    );
}

/// Story 16, and the rule the whole feature rests on: a held write is terminal
/// until the user acts. Nothing the queue does on its own moves it.
#[tokio::test]
async fn a_held_write_is_never_offered_however_often_the_queue_looks() {
    let (pool, ticket) = seeded_pool().await;
    let source = ticket.namespace.clone();

    let write = queue_comment(&pool, &ticket, "mine").await;
    let now = serde_json::json!({"op": "comment", "live": true, "text": "theirs"});
    let held = wq::hold(&pool, write.id, now.clone())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(held.state, WriteState::Held);
    // Both versions, side by side (story 12): what it was, and what it is.
    assert_eq!(held.target_snapshot, write.target_snapshot);
    assert_eq!(held.held_snapshot, Some(now));

    for _ in 0..5 {
        assert!(
            wq::due(&pool, &source).await.unwrap().is_empty(),
            "a held write must never be offered for flushing"
        );
    }
    assert_eq!(
        wq::get(&pool, write.id).await.unwrap().unwrap().state,
        WriteState::Held,
        "and nothing may move it but the user"
    );
}

/// Stories 13, 14 and 15: the three things a user may do with a held write,
/// and nothing else.
#[tokio::test]
async fn the_user_may_apply_discard_or_edit_a_held_write() {
    let (pool, ticket) = seeded_pool().await;
    let source = ticket.namespace.clone();
    let theirs = serde_json::json!({"op": "comment", "live": true, "text": "theirs"});

    // Apply anyway: it goes back in the queue, and the version the user was
    // shown becomes the one it is measured against -- so the flush that
    // follows sends it instead of holding it again.
    let apply = queue_comment(&pool, &ticket, "anyway").await;
    wq::hold(&pool, apply.id, theirs.clone())
        .await
        .unwrap()
        .unwrap();
    let applied = wq::apply_anyway(&pool, apply.id).await.unwrap().unwrap();
    assert_eq!(applied.state, WriteState::Pending);
    assert_eq!(applied.target_snapshot, theirs);
    assert_eq!(
        wq::due(&pool, &source)
            .await
            .unwrap()
            .iter()
            .map(|w| w.id)
            .collect::<Vec<_>>(),
        vec![apply.id]
    );
    wq::sent(&pool, apply.id, None).await.unwrap().unwrap();

    // Discard: one action, and it is terminal.
    let drop_it = queue_comment(&pool, &ticket, "concede").await;
    wq::hold(&pool, drop_it.id, theirs.clone())
        .await
        .unwrap()
        .unwrap();
    let discarded = wq::discard(&pool, drop_it.id).await.unwrap().unwrap();
    assert_eq!(discarded.state, WriteState::Discarded);
    assert!(discarded.settled_at.is_some());
    assert!(
        wq::discard(&pool, drop_it.id).await.unwrap().is_none(),
        "discarding twice changes nothing, and says so"
    );
    wq::sent(&pool, drop_it.id, None).await.unwrap();
    assert_eq!(
        wq::get(&pool, drop_it.id).await.unwrap().unwrap().state,
        WriteState::Discarded,
        "a settled write cannot be revived by the flush loop"
    );

    // Edit and send: the user merges the two intentions themselves.
    let edit = queue_comment(&pool, &ticket, "original").await;
    wq::hold(&pool, edit.id, theirs.clone())
        .await
        .unwrap()
        .unwrap();
    let amended = wq::amend(
        &pool,
        edit.id,
        serde_json::json!({"Comment": {"entity": ticket.to_string(), "body": "merged"}}),
        theirs.clone(),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(amended.state, WriteState::Pending);
    assert_eq!(amended.payload["Comment"]["body"], "merged");
    assert_eq!(
        amended.queued_at, edit.queued_at,
        "an edited write keeps the moment it was first queued"
    );

    // A refused write is editable too -- that is the only way out of a refusal
    // other than conceding it.
    let refused = queue_comment(&pool, &ticket, "rejected").await;
    wq::refuse(&pool, refused.id, "no").await.unwrap().unwrap();
    let retried = wq::amend(
        &pool,
        refused.id,
        serde_json::json!({"Comment": {"entity": ticket.to_string(), "body": "shorter"}}),
        theirs,
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(retried.state, WriteState::Pending);
    assert!(
        retried.detail.is_none(),
        "the old refusal is not still shown"
    );
}

/// The queue outlives its target. A write queued against something the source
/// later withdrew is not a broken row to be swept -- it is a held write the
/// user is asked about, which is exactly what `project` reading `None` means.
#[tokio::test]
async fn a_write_survives_its_target_being_withdrawn() {
    let (pool, ticket) = seeded_pool().await;

    let write = queue_comment(&pool, &ticket, "still owed").await;
    sqlx::query("update knobas.entity set deleted_at = now() where id = $1")
        .bind(ticket.to_string())
        .execute(&pool)
        .await
        .unwrap();

    let still_there = wq::get(&pool, write.id).await.unwrap().unwrap();
    assert_eq!(still_there.state, WriteState::Pending);
    let now = wq::project(
        "comment",
        Projection::DeclaredState,
        &serde_json::Value::Null,
        wq::target_of(&pool, &ticket).await.unwrap().as_ref(),
        None,
    );
    assert_ne!(
        now, write.target_snapshot,
        "a target that vanished has changed, and must hold the write"
    );
}

// -- the disabled-source marker (issue #204) --------------------------------
//
// Migration `0012` gave `sync.live_item` a second reason to hide a row, so a
// held write can now mean "the target changed" or "you turned the source
// off". `source_enabled` is what tells a reader which -- derived in the same
// statement as the row, never stored, so re-enabling clears it with no queue
// edit.

/// Give `id` a configuration row, or flip the one it has.
async fn configure(pool: &sqlx::PgPool, id: &str, enabled: bool) {
    sqlx::query(
        "insert into knobas.source_config (id, kind, display_name, base_url, auth_kind, enabled)
         values ($1, 'mock', $1, '', 'none', $2)
         on conflict (id) do update set enabled = excluded.enabled",
    )
    .bind(id)
    .bind(enabled)
    .execute(pool)
    .await
    .unwrap();
}

/// The write held because its source is off says so -- and stops saying so
/// the moment the source is back on, with the queue row untouched. The
/// re-read after the toggle is #204's proof that nothing was stored: no
/// re-sync ran, no queue edit happened, only the answer changed.
#[tokio::test]
async fn a_write_against_a_disabled_source_says_so_until_the_source_is_back() {
    let (pool, ticket) = seeded_pool().await;
    configure(&pool, &ticket.namespace, true).await;

    let write = queue_comment(&pool, &ticket, "on it").await;
    assert!(
        write.source_enabled,
        "an enabled source's write must not claim the source is off"
    );

    configure(&pool, &ticket.namespace, false).await;
    // The hold arrives the way the flush loop produces it: the target leaves
    // `sync.live_item` (migration 0012), so its projection reads not-live.
    let gone = wq::target_of(&pool, &ticket).await.unwrap();
    assert!(gone.is_none(), "a disabled source's target leaves the view");
    wq::hold(
        &pool,
        write.id,
        wq::project(
            "comment",
            Projection::DeclaredState,
            &serde_json::Value::Null,
            None,
            None,
        ),
    )
    .await
    .unwrap()
    .unwrap();

    let held = wq::get(&pool, write.id).await.unwrap().unwrap();
    assert_eq!(held.state, WriteState::Held);
    assert!(
        !held.source_enabled,
        "a write held while its source is off must say the source is off"
    );

    configure(&pool, &ticket.namespace, true).await;
    let back = wq::get(&pool, write.id).await.unwrap().unwrap();
    assert!(
        back.source_enabled,
        "re-enabling alone must clear the marker"
    );
    assert_eq!(
        back.state,
        WriteState::Held,
        "the toggle changes the explanation, never the row"
    );
    assert_eq!(back.attempts, held.attempts, "no queue edit happened");
}

/// The miss direction #204 pins: a write held because its *target* changed,
/// while its source is on, must not blame the source -- the remedies differ,
/// and the wrong one sends the user to the Sources view for nothing.
#[tokio::test]
async fn a_write_held_for_a_changed_target_does_not_claim_the_source_is_off() {
    let (pool, ticket) = seeded_pool().await;
    configure(&pool, &ticket.namespace, true).await;

    let write = queue_transition(&pool, &ticket, "Done").await;
    mirror(
        &pool,
        &ticket,
        "a payout fails",
        "a payout fails\n\nit does\n\njonas: replied",
    )
    .await;
    let moved = wq::project(
        "transition",
        Projection::WHOLE,
        &write.payload,
        wq::target_of(&pool, &ticket).await.unwrap().as_ref(),
        None,
    );
    assert_ne!(moved, write.target_snapshot);
    wq::hold(&pool, write.id, moved).await.unwrap().unwrap();

    let held = wq::get(&pool, write.id).await.unwrap().unwrap();
    assert_eq!(held.state, WriteState::Held);
    assert!(
        held.source_enabled,
        "held for a changed target: the source is on, and the row must say so"
    );
}

/// #1944: the release statement and `waits_on_credential` state one rule,
/// one in SQL and one in Rust, and the flush's stale-release guard reads the
/// Rust. They must agree on every wait: a write the statement releases is
/// one the guard would not record over a save, and no other. Each case is
/// its own write on its own ticket of one source, released in one statement.
#[tokio::test]
async fn the_release_statement_releases_exactly_what_waits_on_credential_names() {
    use wq::WaitReason::{Unauthorized, Unreachable};
    let (pool, ticket) = seeded_pool().await;
    let source = ticket.namespace.clone();
    let cases: [(wq::WaitReason, Option<&str>); 11] = [
        (Unauthorized, Some("401 from jira")),
        (
            Unauthorized,
            Some("keychain: User interaction is not allowed."),
        ),
        (Unauthorized, None),
        (
            Unreachable,
            Some("keychain: User interaction is not allowed."),
        ),
        (Unreachable, Some(wq::KEYCHAIN_DETAIL_PREFIX)),
        (Unreachable, Some("timed out")),
        (Unreachable, Some("the keychain: said nothing")),
        (Unreachable, Some(" keychain: leading space")),
        (Unreachable, Some("Keychain: another case")),
        (Unreachable, Some("keychain")),
        (Unreachable, None),
    ];

    let mut expected = Vec::new();
    for (n, (reason, detail)) in cases.iter().enumerate() {
        let entity = EntityRef::new(&source, &format!("WQ-{}", n + 2));
        mirror(&pool, &entity, "a payout fails", "it does").await;
        let write = queue_comment(&pool, &entity, "hello").await;
        wq::wait(&pool, write.id, *reason, *detail)
            .await
            .unwrap()
            .unwrap();
        if wq::waits_on_credential(*reason, *detail) {
            expected.push(write.id);
        }
    }

    let mut released: Vec<i64> = wq::release_credential_waits(&pool, &source)
        .await
        .unwrap()
        .iter()
        .map(|write| write.id)
        .collect();
    released.sort_unstable();
    assert_eq!(released, expected, "{cases:?}");
    assert_eq!(expected.len(), 5, "the cases cover both answers");
}

/// What is on its way to a ticket (ADR-0054): the statuses of its open moves
/// and the values of its open edits, oldest first, pending or held as sends
/// that may have landed, and only those queued before `before`. A move held
/// for drift was never sent and sets nothing (the final suite's mutants: the
/// held filter turned around, or either answer emptied, went unseen here).
#[tokio::test]
async fn what_is_on_its_way_is_the_open_moves_and_edits_the_source_may_take() {
    let (pool, ticket) = seeded_pool().await;
    let first = queue_transition(&pool, &ticket, "In Progress").await;
    let drifted = queue_transition(&pool, &ticket, "Blocked").await;
    wq::hold(&pool, drifted.id, serde_json::json!({ "changed": true }))
        .await
        .unwrap()
        .unwrap();
    let sent = queue_transition(&pool, &ticket, "Done").await;
    let unanswered = wq::unconfirmed("transition", sent.payload.clone(), "Jira", "timed out");
    wq::hold(&pool, sent.id, unanswered).await.unwrap().unwrap();

    assert_eq!(
        wq::statuses_on_their_way(&pool, &ticket, None)
            .await
            .unwrap(),
        ["In Progress", "Done"],
        "pending and unconfirmed, not the drift hold"
    );
    assert_eq!(
        wq::statuses_on_their_way(&pool, &ticket, Some(drifted.id))
            .await
            .unwrap(),
        ["In Progress"]
    );
    assert!(first.id < drifted.id);

    let edit = |assignee: serde_json::Value| {
        serde_json::json!({ "EditTicket": {
            "entity": ticket.to_string(), "title": "Retitled", "assignee": assignee,
        } })
    };
    queue_op(
        &pool,
        &ticket,
        "edit_ticket",
        Projection::Status,
        edit(serde_json::json!("nobody")),
    )
    .await;
    queue_op(
        &pool,
        &ticket,
        "edit_ticket",
        Projection::Status,
        edit(serde_json::json!({ "account": "mara" })),
    )
    .await;
    let after = wq::fields_on_their_way(&pool, &ticket, None).await.unwrap();
    assert_eq!(after.get("title"), Some(&serde_json::json!(["Retitled"])));
    assert_eq!(
        after.get("assignee"),
        Some(&serde_json::json!([null, "mara"])),
        "nobody as null, a person as their account"
    );
    assert_eq!(after.get("priority"), None, "a field no edit sets");
}

/// A form's *Save* queued on `entity`, its fields as given.
async fn queue_save(
    pool: &sqlx::PgPool,
    entity: &EntityRef,
    action: &str,
    fields: serde_json::Value,
) -> wq::QueuedWrite {
    let payload = serde_json::json!({ "SourceAction": {
        "entity": entity.to_string(), "id": action, "fields": fields,
    } });
    queue_op(pool, entity, "source_action", Projection::WHOLE, payload).await
}

/// The values as read a queued *Save* carries, by field.
fn as_read(write: &wq::QueuedWrite) -> serde_json::Value {
    let text = write.payload["SourceAction"]["fields"]["knobas:read"]
        .as_str()
        .expect("the values as read are text");
    serde_json::from_str(text).expect("and JSON")
}

/// #2966: a *Save* queued behind the reader's own is made against what those
/// are going to store, each field by the newest one that sets it. The rest of
/// the payload is as given. One held as a send its source may have taken
/// counts as a pending one does; one held otherwise, refused, discarded or
/// already sent sets nothing, so the form's own value stands.
#[tokio::test]
async fn a_save_is_made_against_what_the_earlier_open_ones_store() {
    let (pool, lane) = seeded_pool().await;
    let save = |fields| queue_save(&pool, &lane, "save_lane", fields);
    let first = save(serde_json::json!({
        "speed": "30", "name": "Feeder", "knobas:read": r#"{"name":"Lane","speed":"25"}"#
    }))
    .await;
    assert_eq!(
        as_read(&first),
        serde_json::json!({ "name": "Lane", "speed": "25" }),
        "nothing before it"
    );
    let mode =
        save(serde_json::json!({ "mode": "rush", "knobas:read": r#"{"mode":"steady"}"# })).await;
    assert_eq!(as_read(&mode), serde_json::json!({ "mode": "steady" }));

    let third = save(serde_json::json!({
        "speed": "35", "note": "ü", "knobas:read": r#"{"note":"","speed":"25"}"#,
        "knobas:labels": r#"{"note":"Note","speed":"Speed limit"}"#
    }))
    .await;
    assert_eq!(
        as_read(&third),
        serde_json::json!({ "note": "", "speed": "30" })
    );
    let fields = &third.payload["SourceAction"]["fields"];
    assert_eq!(fields["speed"], "35");
    assert_eq!(fields["note"], "ü");
    assert_eq!(
        fields["knobas:labels"],
        r#"{"note":"Note","speed":"Speed limit"}"#
    );

    let speed =
        |to: &str| save(serde_json::json!({ "speed": to, "knobas:read": r#"{"speed":"25"}"# }));
    let in_doubt = wq::unconfirmed("source_action", serde_json::json!({}), "Yard", "timed out");
    wq::hold(&pool, third.id, in_doubt).await.unwrap().unwrap();
    let fourth = speed("40").await;
    assert_eq!(
        as_read(&fourth),
        serde_json::json!({ "speed": "35" }),
        "held as a send the source may have taken"
    );
    wq::hold(&pool, fourth.id, serde_json::json!({ "base": "{}" }))
        .await
        .unwrap()
        .unwrap();
    let fifth = speed("45").await;
    assert_eq!(
        as_read(&fifth),
        serde_json::json!({ "speed": "35" }),
        "one held as moved was never stored"
    );
    wq::refuse(&pool, fifth.id, "over the limit")
        .await
        .unwrap()
        .unwrap();
    wq::discard(&pool, third.id).await.unwrap().unwrap();
    assert_eq!(
        as_read(&speed("50").await),
        serde_json::json!({ "speed": "30" }),
        "nor was a refused or a discarded one"
    );
}

/// #2966: an earlier *Save* that was sent doesn't count. The form may have
/// been read again since it landed, with somebody else's value, so what the
/// form says it read stands.
#[tokio::test]
async fn a_save_already_sent_is_not_what_the_next_one_read() {
    let (pool, lane) = seeded_pool().await;
    let save = |to: &str, read: &str| {
        let fields = serde_json::json!({
            "speed": to, "knobas:read": format!(r#"{{"speed":"{read}"}}"#)
        });
        queue_save(&pool, &lane, "save_lane", fields)
    };
    let first = save("30", "25").await;
    wq::sent(&pool, first.id, None).await.unwrap().unwrap();
    let second = save("35", "40").await;
    assert_eq!(as_read(&second), serde_json::json!({ "speed": "40" }));
}

/// #2966, the rewrite's failure direction (ADR-0007, requirement 3): what it
/// doesn't recognise keeps the form's value as read, byte for byte, so the
/// adapter answers the save as moved rather than take it unseen. Behind each
/// of these stands an open save that stores 30.
#[tokio::test]
async fn a_payload_the_rewrite_does_not_know_keeps_the_form_s_value_as_read() {
    let (pool, lane) = seeded_pool().await;
    let read = r#"{"speed":"25"}"#;
    queue_save(
        &pool,
        &lane,
        "save_lane",
        serde_json::json!({ "speed": "30", "knobas:read": read }),
    )
    .await;
    // Its own values as read in a shape of another version of knobas.
    for unknown in [
        serde_json::json!("speed"),
        serde_json::json!(r#"["speed"]"#),
        serde_json::json!(r#"{"speed":25}"#),
        serde_json::json!(r#"{"speed":{"read":"25"}}"#),
        serde_json::json!(r#"{"speed":"\u0000"}"#),
        serde_json::json!({ "speed": "25" }),
        serde_json::json!(null),
    ] {
        let fields = serde_json::json!({ "speed": "35", "knobas:read": unknown });
        let queued = queue_save(&pool, &lane, "save_lane", fields.clone()).await;
        assert_eq!(queued.payload["SourceAction"]["fields"], fields);
        wq::discard(&pool, queued.id).await.unwrap().unwrap();
    }
    // None at all: a dialog's action is never handed the key.
    let fields = serde_json::json!({ "speed": "35" });
    let dialog = queue_save(&pool, &lane, "save_lane", fields.clone()).await;
    assert_eq!(dialog.payload["SourceAction"]["fields"], fields);
    wq::discard(&pool, dialog.id).await.unwrap().unwrap();

    // Another action, another address and another item are no earlier save
    // of this one.
    let given = serde_json::json!({ "speed": "35", "knobas:read": read });
    let other = queue_save(&pool, &lane, "save_berth", given.clone()).await;
    assert_eq!(other.payload["SourceAction"]["fields"], given);
    let mut addressed = given.clone();
    addressed["knobas:address"] = serde_json::json!(r#"{"page":"yard","path":""}"#);
    let other = queue_save(&pool, &lane, "save_lane", addressed.clone()).await;
    assert_eq!(other.payload["SourceAction"]["fields"], addressed);
    let berth = EntityRef::new(&lane.namespace, "WQ-2");
    let other = queue_save(&pool, &berth, "save_lane", given.clone()).await;
    assert_eq!(other.payload["SourceAction"]["fields"], given);
}

/// #2966: an earlier write that carries no values as read is no form's
/// *Save*, and one whose value for the field isn't text stores nothing the
/// rewrite knows.
#[tokio::test]
async fn an_earlier_write_the_rewrite_does_not_know_sets_nothing() {
    let (pool, lane) = seeded_pool().await;
    let read = r#"{"speed":"25"}"#;
    for earlier in [
        serde_json::json!({ "speed": "30" }),
        serde_json::json!({ "speed": 30, "knobas:read": read }),
        serde_json::json!("speed"),
    ] {
        let earlier = queue_save(&pool, &lane, "save_lane", earlier).await;
        let given = serde_json::json!({ "speed": "35", "knobas:read": read });
        let queued = queue_save(&pool, &lane, "save_lane", given.clone()).await;
        assert_eq!(queued.payload["SourceAction"]["fields"], given);
        for id in [earlier.id, queued.id] {
            wq::discard(&pool, id).await.unwrap().unwrap();
        }
    }
}
