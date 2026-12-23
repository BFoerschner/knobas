//! **The view of an address on an adapter page** (#2726, spec #2719,
//! ADR-0066): the fixture installed from its manifest, a source of it added
//! with its yard on and its clock pinned, and the page's addresses read
//! through `sources::crud::page_view`, as the page's command asks. The
//! answer is the one source's, read live.

use std::sync::Arc;

use knobas_app::sources::{Registry, SourcesError};
use knobas_secrets::{MemoryStore, SecretStore};
use knobas_source::page::PageAddress;
use knobas_source::view::{Block, SourceView};
use knobas_sync::scheduler::AdapterRegistry;
use sqlx::PgPool;

use crate::external_adapter_install::{add_source, install_fixture, scratch};

const PAGE: &str = "wasm-fixture:survey-desk";

/// The fixture installed, and source `id` of it added with `config`,
/// keyless so the read asks no keychain.
async fn page_source(
    label: &str,
    sources: &[(&str, serde_json::Value)],
) -> (PgPool, Arc<dyn AdapterRegistry>, tempfile::TempDir) {
    let (pool, _connector) = scratch(label).await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    install_fixture(&pool, &registry, store.path()).await;
    for (id, config) in sources {
        add_source(&pool, &registry, id, config.clone()).await;
        sqlx::query("update knobas.source_config set auth_kind = 'none' where id = $1")
            .bind(id)
            .execute(&pool)
            .await
            .unwrap();
    }
    (pool, Arc::new(registry), store)
}

async fn read(
    pool: &PgPool,
    registry: &Arc<dyn AdapterRegistry>,
    source: &str,
    address: &PageAddress,
) -> Result<Option<SourceView>, SourcesError> {
    let secrets: Arc<dyn SecretStore> = Arc::new(MemoryStore::new());
    knobas_app::sources::crud::page_view(
        pool,
        &secrets,
        registry,
        &knobas_app::sources::live::LiveSources::default(),
        source,
        address,
    )
    .await
}

fn title(view: &SourceView) -> &str {
    match &view.sections[0].blocks[0] {
        Block::PageHead { title, .. } => title,
        other => panic!("a page head first: {other:?}"),
    }
}

/// A long trace opens at its newest end, and its way back answers (#2861):
/// the transfer of 527 entries shows 27 to 526, and the address its `earlier`
/// link names, with the view state as the app hands it on (a key the page
/// does not name is dropped), shows 0 to 499, whose `later` link shows the
/// newest end again.
#[tokio::test]
async fn a_long_trace_s_earlier_link_answers_the_entries_before() {
    let yard = serde_json::json!({ "lanes": true, "now": "2026-12-01T12:00:00Z" });
    let (pool, registry, _store) = page_source("long-trace", &[("yard", yard)]).await;
    // The rail transfer that weighs 130 boxes at that instant (`lanes::LOOPED`).
    let mut address = PageAddress::new(PAGE, "transfer/rail-19956954");
    address.state.insert("tab".into(), vec!["trace".into()]);
    let shown = async |address: &PageAddress| {
        let view = read(&pool, &registry, "yard", address)
            .await
            .expect("the read runs")
            .expect("the fixture brings the page");
        let found = view
            .every_block()
            .into_iter()
            .find_map(|block| match block {
                Block::Timeline {
                    entries,
                    start,
                    total,
                    earlier,
                    later,
                    ..
                } => Some((
                    entries.clone(),
                    (*start, *total),
                    earlier.clone(),
                    later.clone(),
                )),
                _ => None,
            });
        found.expect("a timeline")
    };
    let (newest, window, earlier, later) = shown(&address).await;
    assert_eq!((newest.len(), window), (500, (Some(27), Some(527))));
    assert_eq!(later, None);
    address.state = earlier.expect("the way to the entries before").state;
    let (before, window, earlier, later) = shown(&address).await;
    assert_eq!((before.len(), window), (500, (Some(0), Some(527))));
    assert_eq!(earlier, None);
    assert_eq!(before[27], newest[0], "the two windows overlap");
    address.state = later.expect("the way back to the newest").state;
    let (again, window, ..) = shown(&address).await;
    assert_eq!((again, window), (newest, (Some(27), Some(527))));
}

/// The page's first address is each source's own answer: the source with
/// its yard on draws the yard, the one without says it has none. A path
/// the fixture does not know is its own answer; a page it does not bring
/// is none; a source nobody configured is not found.
#[tokio::test]
async fn each_source_answers_the_view_of_its_own_address() {
    let (pool, registry, _store) = page_source(
        "page-view",
        &[
            (
                "yard",
                serde_json::json!({ "lanes": true, "now": "2026-12-01T12:00:00Z" }),
            ),
            ("quay", serde_json::json!({ "fault": "none" })),
        ],
    )
    .await;
    let first = PageAddress::new(PAGE, "");

    let yard = read(&pool, &registry, "yard", &first)
        .await
        .expect("the read runs")
        .expect("the fixture brings the page");
    assert_eq!(title(&yard), "Yard");
    let Block::PageHead { chip, facts, .. } = &yard.sections[0].blocks[0] else {
        unreachable!()
    };
    assert_eq!(chip.as_deref(), Some("failed"));
    // A count per state, and the gate (#2749).
    assert_eq!(facts.len(), 6, "a count per state and the gate: {facts:?}");

    let quay = read(&pool, &registry, "quay", &first)
        .await
        .expect("the read runs")
        .expect("the fixture brings the page");
    let Block::PageHead { chip, sub, .. } = &quay.sections[0].blocks[0] else {
        panic!("a page head first: {quay:?}")
    };
    assert_eq!(
        (chip.as_deref(), sub.as_deref()),
        (Some("off"), Some("This source has no yard."))
    );

    let lost = read(&pool, &registry, "yard", &PageAddress::new(PAGE, "lane/x"))
        .await
        .expect("the read runs")
        .expect("an unknown path is answered");
    assert_eq!(title(&lost), "No such place");

    assert_eq!(
        read(
            &pool,
            &registry,
            "yard",
            &PageAddress::new("wasm-fixture:other", "")
        )
        .await
        .expect("the read runs"),
        None
    );
    assert!(matches!(
        read(&pool, &registry, "nobody", &first).await,
        Err(SourcesError::NotFound(id)) if id == "nobody"
    ));
}

/// A read the source fails is an error naming it, which the page draws
/// under its crumbs; the IPC error keeps the source's id.
#[tokio::test]
async fn a_read_the_source_fails_is_an_error() {
    let (pool, registry, _store) = page_source(
        "page-view-down",
        &[("down", serde_json::json!({ "fault": "unreachable" }))],
    )
    .await;
    let error = read(&pool, &registry, "down", &PageAddress::new(PAGE, ""))
        .await
        .expect_err("the source is unreachable");
    let ipc = knobas_app::sources::to_ipc(&error, Some("down"));
    assert_eq!(ipc.code, knobas_app::IpcErrorCode::Unreachable);
    assert_eq!(ipc.source_id.as_deref(), Some("down"));
}

/// The address `path` with `state`, one value per key.
fn at(path: &str, state: &[(&str, &[&str])]) -> PageAddress {
    let mut address = PageAddress::new(PAGE, path);
    for (key, values) in state {
        address.state.insert(
            (*key).to_owned(),
            values.iter().map(|&v| v.to_owned()).collect(),
        );
    }
    address
}

/// A session of the app: its own live sources, holding reads in `pool`.
fn session(pool: &PgPool) -> knobas_app::sources::live::LiveSources {
    let live = knobas_app::sources::live::LiveSources::default();
    live.hold_in(pool.clone());
    live
}

async fn read_in(
    pool: &PgPool,
    registry: &Arc<dyn AdapterRegistry>,
    live: &knobas_app::sources::live::LiveSources,
    address: &PageAddress,
) -> SourceView {
    let secrets: Arc<dyn SecretStore> = Arc::new(MemoryStore::new());
    let view =
        knobas_app::sources::crud::page_view(pool, &secrets, registry, live, "yard", address)
            .await
            .expect("the read runs")
            .expect("the fixture brings the page");
    // Its held copy is written behind the answer (#3056).
    live.settled().await;
    view
}

async fn held_in(
    pool: &PgPool,
    registry: &Arc<dyn AdapterRegistry>,
    live: &knobas_app::sources::live::LiveSources,
    address: &PageAddress,
) -> Option<knobas_app::sources::live::ShownView> {
    let secrets: Arc<dyn SecretStore> = Arc::new(MemoryStore::new());
    knobas_app::sources::crud::page_held(pool, &secrets, registry, live, "yard", address)
        .await
        .expect("the held read runs")
}

/// A held answer is dropped with what read it (#2730): an edit of the
/// source's configuration answers none of it, and a new credential deletes
/// it (`held::forget`, which `crud::set_secret` calls).
#[tokio::test]
async fn a_held_answer_goes_when_the_source_s_configuration_or_credential_changes() {
    let (pool, registry, _store) = page_source(
        "page-held-gone",
        &[(
            "yard",
            serde_json::json!({ "lanes": true, "now": "2026-12-01T12:00:00Z" }),
        )],
    )
    .await;
    let first = at("", &[]);
    read_in(&pool, &registry, &session(&pool), &first).await;
    assert!(
        held_in(&pool, &registry, &session(&pool), &first)
            .await
            .is_some()
    );

    sqlx::query(
        "update knobas.source_config set base_url = 'https://other.example' where id = 'yard'",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(
        held_in(&pool, &registry, &session(&pool), &first).await,
        None
    );

    read_in(&pool, &registry, &session(&pool), &first).await;
    assert!(
        held_in(&pool, &registry, &session(&pool), &first)
            .await
            .is_some()
    );
    knobas_app::sources::held::forget(&pool, "yard").await;
    assert_eq!(
        held_in(&pool, &registry, &session(&pool), &first).await,
        None
    );
}

/// The rail of each source's page (#2735), read through the command's
/// path one source at a time: the source with its yard on answers its
/// lanes, the one without answers no rows, and neither answer names the
/// other source, which the adapter is never told of. A page the fixture
/// does not bring has no rail; a source nobody configured is not found.
#[tokio::test]
async fn each_source_answers_its_own_rail() {
    let (pool, registry, _store) = page_source(
        "page-rail",
        &[
            (
                "yard",
                serde_json::json!({ "lanes": true, "now": "2026-12-01T12:00:00Z" }),
            ),
            ("quay", serde_json::json!({ "fault": "none" })),
        ],
    )
    .await;
    let secrets: Arc<dyn SecretStore> = Arc::new(MemoryStore::new());
    let live = knobas_app::sources::live::LiveSources::default();
    let rail = |source: &'static str, page: &'static str| {
        let (pool, registry, secrets, live) = (&pool, &registry, &secrets, &live);
        async move {
            knobas_app::sources::crud::page_rail(pool, secrets, registry, live, source, page).await
        }
    };

    let yard = rail("yard", PAGE)
        .await
        .expect("the read runs")
        .expect("the fixture brings a rail");
    assert_eq!(yard.rows[0].label, "Lanes");
    assert_eq!(
        yard.rows[0]
            .rows
            .iter()
            .map(|row| row.label.as_str())
            .collect::<Vec<_>>(),
        ["Reefer lane", "Feeder lane", "Rail lane"]
    );
    let quay = rail("quay", PAGE)
        .await
        .expect("the read runs")
        .expect("the fixture brings a rail");
    assert!(quay.rows.is_empty(), "no yard, no rows: {quay:?}");
    let spelled = serde_json::to_string(&yard).unwrap();
    assert!(
        !spelled.contains("quay"),
        "the yard's rail names no sibling: {spelled}"
    );

    assert_eq!(
        rail("yard", "wasm-fixture:other")
            .await
            .expect("the read runs"),
        None
    );
    assert!(matches!(
        rail("nobody", PAGE).await,
        Err(SourcesError::NotFound(_))
    ));
}

/// **The view of a *values by step* block picked on a page is the page's**
/// (spec #2857, #2863): kept under its role, refused for a role no adapter
/// brings a page for, and gone with the adapter that brings it.
#[tokio::test]
async fn the_values_view_picked_on_a_page_is_kept_until_its_adapter_goes() {
    use knobas_app::sources::{installed, values_view};

    const DESK: &str = "wasm-fixture:survey-desk";
    let (pool, _connector) = scratch("values-view").await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    install_fixture(&pool, &registry, store.path()).await;

    assert_eq!(values_view::picked(&pool, DESK).await.unwrap(), None);
    let kept = values_view::pick(&pool, &registry, DESK, values_view::ValuesView::Changes)
        .await
        .unwrap();
    assert_eq!(kept, Some(values_view::ValuesView::Changes));
    assert_eq!(values_view::picked(&pool, DESK).await.unwrap(), kept);

    let refused = values_view::pick(
        &pool,
        &registry,
        "wasm-fixture:no-page",
        values_view::ValuesView::Grid,
    )
    .await
    .unwrap_err();
    assert_eq!(refused.code, knobas_app::IpcErrorCode::NotFound);

    let secrets: std::sync::Arc<dyn knobas_secrets::SecretStore> =
        std::sync::Arc::new(knobas_secrets::MemoryStore::new());
    let live = knobas_app::sources::live::LiveSources::default();
    installed::uninstall(
        &pool,
        &secrets,
        &live,
        &registry,
        store.path(),
        "wasm-fixture",
        &[],
    )
    .await
    .unwrap();
    assert_eq!(values_view::picked(&pool, DESK).await.unwrap(), None);
}

/// Settled `page_branch` answers are cached in `sync.held_read` across
/// sessions and invalidated when `held::forget` runs.
#[tokio::test]
async fn a_settled_page_branch_is_held_across_sessions() {
    let (pool, registry, _store) = page_source(
        "page-branch-held",
        &[(
            "yard",
            serde_json::json!({ "lanes": true, "now": "2026-12-01T12:00:00Z" }),
        )],
    )
    .await;
    let secrets: Arc<dyn SecretStore> = Arc::new(MemoryStore::new());
    let address = at("transfer/reefer-89806311", &[]);
    let first_live = session(&pool);
    let rows = knobas_app::sources::crud::page_branch(
        &pool,
        &secrets,
        &registry,
        &first_live,
        "yard",
        &address,
        "feeder-39913917",
    )
    .await
    .expect("first branch read")
    .expect("fixture returns branch rows");
    assert!(!rows.is_empty());
    first_live.settled().await;

    // Verify a row was written under `branch:` in `sync.held_read` and served on a fresh session.
    let count: i64 = sqlx::query_scalar(
        "select count(*) from sync.held_read where source_id = 'yard' and ask like 'branch:%'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(count, 1);

    let second_live = session(&pool);
    let cached = knobas_app::sources::crud::page_branch(
        &pool,
        &secrets,
        &registry,
        &second_live,
        "yard",
        &address,
        "feeder-39913917",
    )
    .await
    .expect("cached branch read")
    .expect("cached rows");
    assert_eq!(cached, rows);

    knobas_app::sources::held::forget(&pool, "yard").await;
    let count_after: i64 = sqlx::query_scalar(
        "select count(*) from sync.held_read where source_id = 'yard' and ask like 'branch:%'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(count_after, 0);
}
