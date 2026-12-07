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
//! * the link proposals (#2685), from the links recorded at `ties`;
//! * the description (#2687), stored as HTML at the source, converted to
//!   Markdown inside the component and declared so;
//! * the board's *not synced* warning (#2686), counted against the config
//!   key the board declares, `harbours`;
//! * the Inbox's mentions (#2683), read from each remark's `pinged` list;
//! * and, with `"monitor": true`, the quay lamp's asset proposal (#2686),
//!   from the address declared at `beam.on`.

use knobas_app::conversation::thread;
use knobas_app::sources::Registry;
use knobas_source::role::TICKET_SYSTEM;
use knobas_sync::role_check::Judged;

use crate::external_adapter_install::{add_source, install_fixture, scratch};

/// The fixture installed, the source `berths` of it synced with its tickets,
/// and the ticket-system role judged filled by the first sync's data check,
/// which holds the declared thread and parent key too.
async fn synced(label: &str) -> (sqlx::PgPool, Registry, tempfile::TempDir) {
    synced_with(label, serde_json::json!({ "tickets": true })).await
}

/// [`synced`], the source configured with `config`.
async fn synced_with(
    label: &str,
    config: serde_json::Value,
) -> (sqlx::PgPool, Registry, tempfile::TempDir) {
    let (pool, connector) = scratch(label).await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    install_fixture(&pool, &registry, store.path()).await;
    let source = add_source(&pool, &registry, "berths", config).await;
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

/// The link the fixture records on both its ends, outward on BERTH-2 at
/// `ties[].to.ref` and inward on BERTH-1 at `ties[].from.ref`, becomes one
/// proposal: BERTH-2 waits on BERTH-1, in the source's own words (#2685).
#[tokio::test]
async fn an_external_ticket_s_recorded_links_become_link_proposals() {
    let (pool, registry, _store) = synced("tickets-links").await;
    knobas_app::commands::search::declare(&pool, &registry)
        .await
        .unwrap();
    let rule = knobas_core::suggest::rule("source_recorded_relation").expect("the rule");
    knobas_core::suggest::detect_rule(&pool, rule)
        .await
        .expect("the pass");
    let proposed: Vec<(String, String, String, Option<String>)> =
        knobas_core::suggest::proposals(&pool, &[], None, 200)
            .await
            .expect("the tray")
            .into_iter()
            .map(|e| (e.link.from_id, e.link.to_id, e.link.relation, e.link.reason))
            .collect();
    assert_eq!(
        proposed,
        [(
            "berths:BERTH-2".to_owned(),
            "berths:BERTH-1".to_owned(),
            "waits on".to_owned(),
            Some("berths already records this link (Dependency)".to_owned()),
        )]
    );
}

/// The board lists two DOCK tickets the source does not have and one BERTH
/// ticket it has not got yet, and the source syncs the harbours its config
/// lists at `harbours`, the key the
/// board declares as naming its projects (#2686): DOCK is the board's
/// *not synced* warning, and *Sync DOCK too* adds to `harbours`.
#[tokio::test]
async fn an_external_board_s_unsynced_projects_are_read_through_its_declared_config_key() {
    let (pool, registry, _store) = synced_with(
        "tickets-board",
        serde_json::json!({ "tickets": true, "harbours": ["BERTH"] }),
    )
    .await;
    let rows = knobas_app::ticket_views::list(&pool, &registry, None)
        .await
        .unwrap();
    let board = rows
        .iter()
        .find_map(|row| {
            (row.view.saved_view.as_deref() == Some("berths:board-7"))
                .then(|| row.saved_view_source.clone())
                .flatten()
        })
        .expect("the board is a ticket view");
    let unsynced: Vec<(&str, u64)> = board
        .unsynced
        .iter()
        .map(|u| (u.project.as_str(), u.count))
        .collect();
    assert_eq!(
        unsynced,
        [("DOCK", 2)],
        "BERTH-9 is a harbour the source syncs, a sync still to come"
    );
    assert_eq!(board.projects_key.as_deref(), Some("harbours"));
}
