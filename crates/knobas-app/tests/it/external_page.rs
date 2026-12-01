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

/// The texts of a view's text blocks, in order, those an arrangement holds
/// too (#2731).
fn texts(view: &SourceView) -> Vec<&str> {
    view.every_block()
        .into_iter()
        .filter_map(|block| match block {
            Block::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

/// The view state is handed to the read, and the fixture's answer changes
/// with it (#2729): the yard's head has two tabs, addresses on the key
/// `tab`, and the *Lanes* tab draws the lanes where the first draws the
/// yard's line.
#[tokio::test]
async fn the_view_state_is_handed_to_the_read_and_changes_its_answer() {
    let (pool, registry, _store) = page_source(
        "page-view-state",
        &[(
            "yard",
            serde_json::json!({ "lanes": true, "now": "2026-12-01T12:00:00Z" }),
        )],
    )
    .await;
    let first = read(&pool, &registry, "yard", &at("", &[]))
        .await
        .unwrap()
        .unwrap();
    let Block::PageHead { tabs, .. } = &first.sections[0].blocks[0] else {
        unreachable!()
    };
    let tabs: Vec<_> = tabs
        .iter()
        .map(|t| (t.name.as_str(), t.key.as_str(), t.value.as_deref()))
        .collect();
    assert_eq!(
        tabs,
        [("Transfers", "tab", None), ("Lanes", "tab", Some("lanes"))]
    );
    let lanes = read(&pool, &registry, "yard", &at("", &[("tab", &["lanes"])]))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        texts(&lanes),
        [
            "A transfer takes a step every 10 seconds. The yard keeps each for 30 minutes.",
            "Reefer lane: a transfer starts every 20 seconds.",
            "Feeder lane: a transfer starts every 45 seconds.",
            "Rail lane: a transfer starts every 90 seconds.",
        ]
    );
    assert_ne!(texts(&first), texts(&lanes));
}

/// A key the page did not name never reaches the adapter, nor a value past
/// the bound (#2729): the fixture's answer for a path it does not know
/// names the view state it was handed, as a fact per key.
#[tokio::test]
async fn a_key_the_page_did_not_name_is_dropped_and_a_value_is_bounded() {
    let (pool, registry, _store) = page_source(
        "page-view-keys",
        &[(
            "yard",
            serde_json::json!({ "lanes": true, "now": "2026-12-01T12:00:00Z" }),
        )],
    )
    .await;
    let long = "x".repeat(knobas_source::page::STATE_VALUE_MAX + 1);
    let lost = read(
        &pool,
        &registry,
        "yard",
        &at(
            "nowhere",
            &[("tab", &["lanes", long.as_str()]), ("zz", &["1"])],
        ),
    )
    .await
    .unwrap()
    .unwrap();
    let Block::PageHead { facts, .. } = &lost.sections[0].blocks[0] else {
        unreachable!()
    };
    let facts: Vec<_> = facts
        .iter()
        .map(|f| (f.label.as_str(), f.value.as_str()))
        .collect();
    assert_eq!(facts, [("tab", "lanes")]);
}

/// The fixture keeps nothing of the reader's between two reads (#2729):
/// the first address read again after another is answered as it was the
/// first time, through the same built source.
#[tokio::test]
async fn the_fixture_keeps_nothing_between_two_reads() {
    let (pool, registry, _store) = page_source(
        "page-view-stateless",
        &[(
            "yard",
            serde_json::json!({ "lanes": true, "now": "2026-12-01T12:00:00Z" }),
        )],
    )
    .await;
    let secrets: Arc<dyn SecretStore> = Arc::new(MemoryStore::new());
    let live = knobas_app::sources::live::LiveSources::default();
    let mut answers = Vec::new();
    for address in [at("", &[]), at("", &[("tab", &["lanes"])]), at("", &[])] {
        answers.push(
            knobas_app::sources::crud::page_view(
                &pool, &secrets, &registry, &live, "yard", &address,
            )
            .await
            .unwrap()
            .unwrap(),
        );
    }
    assert_eq!(answers[0], answers[2]);
    assert_ne!(answers[0], answers[1]);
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
    knobas_app::sources::crud::page_view(pool, &secrets, registry, live, "yard", address)
        .await
        .expect("the read runs")
        .expect("the fixture brings the page")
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

/// The last answer read for an address is held by its address and view
/// state, between sessions (#2730): a new session answers it with when it
/// was read; an address never read, or another state, has none; the same
/// screen asked with its values in another order, or with a key the page
/// does not name, is the same address.
#[tokio::test]
async fn an_address_read_before_is_held_between_sessions_with_when() {
    let (pool, registry, _store) = page_source(
        "page-held",
        &[(
            "yard",
            serde_json::json!({ "lanes": true, "now": "2026-12-01T12:00:00Z" }),
        )],
    )
    .await;
    let before = chrono::Utc::now();
    let lanes = at("nowhere", &[("tab", &["lanes", "x"])]);
    let read = read_in(&pool, &registry, &session(&pool), &lanes).await;

    let later = session(&pool);
    let held = held_in(&pool, &registry, &later, &lanes)
        .await
        .expect("the address read before is held");
    assert_eq!(held.view, read);
    assert!(held.held_at.is_some_and(|at| at >= before), "{held:?}");
    let same = at("nowhere", &[("tab", &["x", "lanes", "x"]), ("zz", &["1"])]);
    assert_eq!(
        held_in(&pool, &registry, &later, &same)
            .await
            .map(|h| h.view),
        Some(read)
    );
    assert_eq!(
        held_in(&pool, &registry, &later, &at("nowhere", &[])).await,
        None
    );
    assert_eq!(held_in(&pool, &registry, &later, &at("", &[])).await, None);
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

/// A page's held answers are bounded by count, the oldest out first
/// (#2730): past [`PAGE_HELD_COUNT`] addresses the first read is gone and
/// the last is held.
///
/// [`PAGE_HELD_COUNT`]: knobas_app::sources::held::PAGE_HELD_COUNT
#[tokio::test]
async fn a_page_s_held_answers_are_bounded_by_count_oldest_first() {
    let (pool, registry, _store) = page_source(
        "page-held-count",
        &[(
            "yard",
            serde_json::json!({ "lanes": true, "now": "2026-12-01T12:00:00Z" }),
        )],
    )
    .await;
    let live = session(&pool);
    let count = knobas_app::sources::held::PAGE_HELD_COUNT;
    for n in 0..=count {
        read_in(&pool, &registry, &live, &at(&format!("place-{n}"), &[])).await;
    }
    assert_eq!(
        held_in(&pool, &registry, &live, &at("place-0", &[])).await,
        None
    );
    for n in 1..=count {
        assert!(
            held_in(&pool, &registry, &live, &at(&format!("place-{n}"), &[]))
                .await
                .is_some(),
            "place-{n} is held"
        );
    }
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

/// The reader's pace for a source's page (#2743, ADR-0067): unset until
/// chosen, then kept as a setting row keyed by the source, which a backup
/// carries; a row that names no pace reads as unset; choosing none deletes
/// it; and it goes with its source.
#[tokio::test]
async fn a_source_s_chosen_pace_is_kept_and_goes_with_the_source() {
    use knobas_app::sources::pace::{page_pace, set_page_pace};
    use knobas_source::page::Pace;
    let (pool, _registry, _store) = page_source(
        "page-pace",
        &[
            ("yard", serde_json::json!({ "lanes": true })),
            ("quay", serde_json::json!({})),
        ],
    )
    .await;
    assert_eq!(page_pace(&pool, "yard").await.unwrap(), None);
    assert_eq!(
        set_page_pace(&pool, "yard", Some(Pace::TwoSeconds))
            .await
            .unwrap(),
        Some(Pace::TwoSeconds)
    );
    assert_eq!(
        page_pace(&pool, "yard").await.unwrap(),
        Some(Pace::TwoSeconds)
    );
    assert_eq!(page_pace(&pool, "quay").await.unwrap(), None, "per source");
    let rows: Vec<(String, serde_json::Value)> =
        sqlx::query_as("select key, value from knobas.setting where key like 'page.pace.%'")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        rows,
        [("page.pace.yard".to_owned(), serde_json::json!("2s"))]
    );

    sqlx::query("update knobas.setting set value = '\"3s\"' where key = 'page.pace.yard'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        page_pace(&pool, "yard").await.unwrap(),
        None,
        "no pace the menu offers"
    );
    set_page_pace(&pool, "yard", Some(Pace::Minute))
        .await
        .unwrap();
    assert_eq!(set_page_pace(&pool, "yard", None).await.unwrap(), None);
    assert_eq!(
        page_pace(&pool, "yard").await.unwrap(),
        None,
        "none chosen: the source's default"
    );

    set_page_pace(&pool, "quay", Some(Pace::OnPress))
        .await
        .unwrap();
    let secrets: Arc<dyn SecretStore> = Arc::new(MemoryStore::new());
    knobas_app::sources::crud::delete(
        &pool,
        &secrets,
        &knobas_app::sources::live::LiveSources::default(),
        "quay",
        true,
    )
    .await
    .unwrap();
    let left: i64 =
        sqlx::query_scalar("select count(*) from knobas.setting where key like 'page.pace.%'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(left, 0, "the source's row went with it");

    // A source that is not configured is not found, and leaves no row that
    // nothing would ever forget (#2770).
    let Err(error) = set_page_pace(&pool, "quay", Some(Pace::Minute)).await else {
        panic!("a pace for a source that is gone");
    };
    assert_eq!(error.code, knobas_app::IpcErrorCode::NotFound, "{error:?}");
    let left: i64 =
        sqlx::query_scalar("select count(*) from knobas.setting where key like 'page.pace.%'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(left, 0, "no row for a source that is not there");
}
