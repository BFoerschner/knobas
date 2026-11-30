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
