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
    assert_eq!(facts.len(), 5, "a count per state: {facts:?}");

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

/// The texts of a view's text blocks, in order.
fn texts(view: &SourceView) -> Vec<&str> {
    view.sections
        .iter()
        .flat_map(|s| &s.blocks)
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
