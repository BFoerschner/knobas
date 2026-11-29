//! **An external ticket system's declared paths** (spec #2638, milestone 4):
//! the fixture installed from its manifest, a source of it added with
//! `"tickets": true` and synced, and the pages' reads asked of it. Its
//! tickets keep their thread and name their parent in the fixture's own
//! words (`remarks`, `moored_under.ref`), on paths that share no key name
//! with Jira's record, so only the declared paths can explain what comes back:
//!
//! * the job's conversation (#2682), drawn from `remarks`;
//! * an epic's context and the reach walk (#2684), seeded from the parent
//!   key at `moored_under.ref`;
//! * the Inbox's mentions (#2683), read from each remark's `pinged` list.

use knobas_app::conversation::thread;
use knobas_app::sources::Registry;
use knobas_core::context::{self, ContextKind};
use knobas_source::role::TICKET_SYSTEM;
use knobas_sync::role_check::Judged;

use crate::external_adapter_install::{add_source, install_fixture, scratch};

/// The fixture installed, the source `berths` of it synced with its tickets,
/// and the ticket-system role judged filled by the first sync's data check,
/// which holds the declared thread and parent key too.
async fn synced(label: &str) -> (sqlx::PgPool, Registry, tempfile::TempDir) {
    let (pool, connector) = scratch(label).await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    install_fixture(&pool, &registry, store.path()).await;
    let source = add_source(
        &pool,
        &registry,
        "berths",
        serde_json::json!({ "tickets": true }),
    )
    .await;
    let mut conn = connector.connect().await.unwrap();
    knobas_sync::run_from_stored_cursor(&mut conn, &pool, source.as_ref())
        .await
        .unwrap();
    let judged = knobas_sync::role_check::load(&mut conn, "berths")
        .await
        .unwrap();
    assert_eq!(
        judged.get(TICKET_SYSTEM),
        Some(&Judged::Filled),
        "the first sync's data check filled the role: {judged:?}"
    );
    (pool, registry, store)
}

/// The conversation of BERTH-1 is its two remarks, oldest first, each by
/// the name its author is shown by, at its stamp, with its text.
#[tokio::test]
async fn an_external_ticket_s_thread_is_drawn_from_its_declared_comments() {
    let (pool, registry, _store) = synced("tickets-thread").await;
    let read = thread(&pool, &registry, "berths:BERTH-1").await.unwrap();
    let drawn: Vec<(Option<&str>, Option<String>, &str)> = read
        .comments
        .iter()
        .map(|c| {
            (
                c.author.as_deref(),
                c.at.map(|at| at.to_rfc3339()),
                c.body.as_str(),
            )
        })
        .collect();
    assert_eq!(
        drawn,
        [
            (
                Some("Ana Pilot"),
                Some("2026-11-20T08:00:00+00:00".to_owned()),
                "Panels 3 and 4 are split. Over to the harbourmaster for the order."
            ),
            (
                Some("Ines Harbourmaster"),
                Some("2026-11-20T09:30:00+00:00".to_owned()),
                "Ordered."
            ),
        ]
    );
    let quiet = thread(&pool, &registry, "berths:BERTH-2").await.unwrap();
    assert!(quiet.comments.is_empty(), "{:?}", quiet.comments);
}

/// BERTH-3 is an epic by its declared type, and BERTH-1 names it as its
/// parent at `moored_under.ref`: promoted, its context holds BERTH-1 and not
/// BERTH-2, and the reach walk from it brings BERTH-1 in.
#[tokio::test]
async fn an_external_epic_s_children_join_its_context_and_its_reach() {
    let (pool, registry, _store) = synced("tickets-parent").await;
    knobas_app::commands::search::declare(&pool, &registry)
        .await
        .unwrap();
    let promoted =
        knobas_app::commands::entity::promote_context_inner(&pool, &registry, "berths:BERTH-3")
            .await
            .unwrap();
    assert_eq!(promoted.context.kind, ContextKind::Epic);
    let mut members = context::member_ids(&pool, &promoted.context.id)
        .await
        .unwrap();
    members.sort();
    assert_eq!(members, ["berths:BERTH-1", "berths:BERTH-3"]);

    let reached: Vec<String> = knobas_core::reach::reach(&pool, "berths:BERTH-3")
        .await
        .unwrap()
        .into_iter()
        .map(|r| r.entity_id)
        .collect();
    assert_eq!(reached, ["berths:BERTH-1"]);
}

/// **A comment that mentions the reader in neither `@name` nor `[~name]`
/// reaches the Inbox, dated by that comment** (#2683). Ana's remark on
/// BERTH-1 hands the order to the harbourmaster in words, and the fixture
/// says whom it pinged. The reader `harbourmaster` has a mention of BERTH-1
/// at the remark's stamp, whether the declaration is walked (bound, never
/// stored) or read from the names the database stores once it is; the
/// fixture's other people have none, and nor does `rigger-tom`.
#[tokio::test]
async fn an_external_comment_that_pings_the_reader_reaches_the_inbox() {
    use chrono::TimeZone;
    use knobas_core::inbox::{Category, Shelf};

    let (pool, registry, _store) = synced("tickets-mention").await;
    let now = chrono::Utc
        .with_ymd_and_hms(2026, 11, 25, 12, 0, 0)
        .unwrap();
    let mentions = async |who: &str| -> Vec<(String, String)> {
        knobas_app::inbox::stream(&pool, &registry, &[who.to_owned()], now, Shelf::Stream)
            .await
            .unwrap()
            .into_iter()
            .filter(|e| e.item.category == Category::Mention)
            .map(|e| (e.item.key, e.item.occurred_at.to_rfc3339()))
            .collect()
    };
    let pinged = vec![(
        "mention:berths:BERTH-1".to_owned(),
        "2026-11-20T08:00:00+00:00".to_owned(),
    )];
    assert_eq!(mentions("harbourmaster").await, pinged, "walked");
    assert!(mentions("rigger-tom").await.is_empty());

    knobas_app::commands::search::declare(&pool, &registry)
        .await
        .unwrap();
    let stored: i64 = sqlx::query_scalar(
        "select count(*) from sync.item_mention where entity_id like 'berths:%'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(stored, 1, "the one ping, stored once the declaration is");
    assert_eq!(mentions("harbourmaster").await, pinged, "stored");
    assert!(mentions("pilot-ana").await.is_empty());
}
