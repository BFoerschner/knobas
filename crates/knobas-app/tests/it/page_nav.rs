//! **An adapter page's nav entry** (spec #2719, #2727): the entry stands only
//! while an enabled source fills the page's role, a switch in Settings hides
//! it, two adapters' entries stand in the order the adapters were installed,
//! and the switch is a setting row that a backup carries and an uninstall
//! drops. Read through `sources::crud::installed_pages`, which the shell's
//! nav and Settings read.

use std::sync::Arc;

use knobas_app::sources::installed::{self, Removal};
use knobas_app::sources::{InstalledPage, Registry, nav};
use knobas_secrets::{MemoryStore, SecretStore};
use sqlx::PgPool;

use crate::external_adapter_install::{add_source, install_fixture, scratch};

const ROLE: &str = "wasm-fixture:survey-desk";

async fn pages(pool: &PgPool, registry: &Registry) -> Vec<InstalledPage> {
    knobas_app::sources::crud::installed_pages(pool, registry)
        .await
        .unwrap()
}

async fn hidden_rows(pool: &PgPool) -> Vec<(String, serde_json::Value)> {
    sqlx::query_as(
        "select key, value from knobas.setting where key like 'page.hidden.%' order by key",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

/// The switch hides the page's entry and nothing else: the page is still
/// answered with its sources (its addresses open), marked hidden. It is one
/// setting row keyed by the page's role, which a page no installed adapter
/// brings cannot have, and which goes when the adapter is uninstalled: a
/// reinstall shows the entry again.
#[tokio::test]
async fn a_page_s_entry_is_hidden_by_its_switch_and_the_switch_goes_with_its_adapter() {
    let (pool, _connector) = scratch("page-nav-hidden").await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    install_fixture(&pool, &registry, store.path()).await;
    add_source(
        &pool,
        &registry,
        "yard",
        serde_json::json!({ "fault": "none" }),
    )
    .await;

    let page = &pages(&pool, &registry).await[0];
    assert!(!page.hidden, "shown until the reader hides it");

    assert!(
        nav::set_page_hidden(&pool, &registry, ROLE, true)
            .await
            .unwrap()
    );
    let page = &pages(&pool, &registry).await[0];
    assert!(page.hidden, "hidden by the switch");
    assert_eq!(
        page.sources
            .iter()
            .map(|s| s.id.as_str())
            .collect::<Vec<_>>(),
        ["yard"],
        "a hidden page still has its sources, so its addresses open"
    );
    assert_eq!(
        hidden_rows(&pool).await,
        [(format!("page.hidden.{ROLE}"), serde_json::json!(true))],
        "one setting row keyed by the page's role, which a backup carries"
    );

    let Err(error) = nav::set_page_hidden(&pool, &registry, "harbour:berths", true).await else {
        panic!("a page no installed adapter brings has no switch");
    };
    assert_eq!(error.code, knobas_app::IpcErrorCode::NotFound, "{error:?}");
    assert_eq!(hidden_rows(&pool).await.len(), 1, "and no row");

    assert!(
        !nav::set_page_hidden(&pool, &registry, ROLE, false)
            .await
            .unwrap()
    );
    assert!(hidden_rows(&pool).await.is_empty(), "shown again is no row");
    assert!(!pages(&pool, &registry).await[0].hidden);

    nav::set_page_hidden(&pool, &registry, ROLE, true)
        .await
        .unwrap();
    let secrets: Arc<dyn SecretStore> = Arc::new(MemoryStore::new());
    installed::uninstall(
        &pool,
        &secrets,
        &knobas_app::sources::live::LiveSources::default(),
        &registry,
        store.path(),
        "wasm-fixture",
        &[Removal {
            source_id: "yard".to_owned(),
            purge_items: true,
        }],
    )
    .await
    .expect("uninstalled");
    assert!(
        pages(&pool, &registry).await.is_empty(),
        "no adapter, no page"
    );
    assert!(
        hidden_rows(&pool).await.is_empty(),
        "the switch went with its adapter"
    );

    install_fixture(&pool, &registry, store.path()).await;
    assert!(
        !pages(&pool, &registry).await[0].hidden,
        "installed again, the page is shown"
    );
}

/// The fixture's component with its kind and page renamed (the same
/// lengths, so it still loads): a second adapter that brings a page, whose
/// name sorts before the fixture's.
fn second_adapter() -> Vec<u8> {
    let bytes = crate::external_adapter_install::fixture_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    // Every `wasm-fixture` but the source paths' `knobas-wasm-fixture`: the
    // descriptor's kind and the custom role's namespace.
    while at < bytes.len() {
        if bytes[at..].starts_with(b"wasm-fixture") && !bytes[..at].ends_with(b"knobas-") {
            out.extend_from_slice(b"wasm-anchors");
            at += b"wasm-fixture".len();
        } else if bytes[at..].starts_with(b"Survey desk") {
            out.extend_from_slice(b"Anchor deck");
            at += b"Survey desk".len();
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    out
}

/// Two adapters that each bring a page: their entries stand in the order
/// the adapters were installed, not by name, so an install adds its entry
/// after the ones the reader already has.
#[tokio::test]
async fn two_adapters_pages_stand_in_the_order_they_were_installed() {
    let (pool, _connector) = scratch("page-nav-order").await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    install_fixture(&pool, &registry, store.path()).await;

    let artifact = second_adapter();
    let mut manifest = crate::external_adapter_install::manifest_for(&artifact);
    manifest["adapter_kind"] = "wasm-anchors".into();
    let (_dir, path) = crate::external_adapter_install::release(&artifact, &manifest.to_string());
    if let Err(error) =
        knobas_app::sources::install::install(&pool, &registry, store.path(), &path).await
    {
        panic!("the second adapter must install: {error}");
    }

    let names = |pages: Vec<InstalledPage>| {
        pages
            .into_iter()
            .map(|page| (page.name, page.role))
            .collect::<Vec<_>>()
    };
    let installed_order = [
        ("Survey desk".to_owned(), ROLE.to_owned()),
        (
            "Anchor deck".to_owned(),
            "wasm-anchors:survey-desk".to_owned(),
        ),
    ];
    assert_eq!(names(pages(&pool, &registry).await), installed_order);

    // A restart loads the adapters in its own order; the pages keep theirs.
    let restarted = Registry::default();
    knobas_app::sources::install::load_installed(&pool, &restarted, store.path())
        .await
        .unwrap();
    assert_eq!(names(pages(&pool, &restarted).await), installed_order);
}
