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

// -- The nav's counts (#2741) ---------------------------------------------------

const NOON: &str = "2026-12-01T12:00:00Z";

/// A source of the fixture with its yard on and its clock at [`NOON`],
/// synced once.
async fn synced_yard(
    pool: &PgPool,
    connector: &knobas_db::embedded::Connector,
    registry: &Registry,
    id: &str,
) {
    let source = add_source(
        pool,
        registry,
        id,
        serde_json::json!({ "lanes": true, "now": NOON }),
    )
    .await;
    let mut conn = connector.connect().await.unwrap();
    knobas_sync::expiry::at(
        NOON.parse().unwrap(),
        knobas_sync::run_from_stored_cursor(&mut conn, pool, source.as_ref()),
    )
    .await
    .unwrap();
}

/// The mirror's live transfers of `sources` in state `word`: the oracle,
/// read by the word the fixture's map gives each tone (waiting is `warn`,
/// failed is `err`), not through the declaration.
async fn transfers(pool: &PgPool, sources: &[&str], word: &str) -> u32 {
    let n: i64 = sqlx::query_scalar(
        "select count(*) from sync.live_item
          where kind = 'transfer' and source_id = any($1) and payload->>'state' = $2",
    )
    .bind(sources)
    .bind(word)
    .fetch_one(pool)
    .await
    .unwrap();
    u32::try_from(n).unwrap()
}

/// The fixture page's counts as the nav reads them, `(warn, err)`.
async fn counts(pool: &PgPool, registry: &Registry) -> (u32, u32) {
    let pages = nav::page_counts(pool, registry).await.unwrap();
    assert_eq!(
        pages.iter().map(|p| p.role.as_str()).collect::<Vec<_>>(),
        [ROLE]
    );
    let of = |tone: knobas_source::Tone| {
        pages[0]
            .counts
            .iter()
            .find(|c| c.tone == tone)
            .map_or(0, |c| c.count)
    };
    assert_eq!(
        pages[0].counts.iter().map(|c| c.tone).collect::<Vec<_>>(),
        [knobas_source::Tone::Warn, knobas_source::Tone::Err],
        "the declared tones, in the declaration's order"
    );
    (of(knobas_source::Tone::Warn), of(knobas_source::Tone::Err))
}

/// The page's entry counts the transfers that wait (`warn`) and the ones
/// that failed (`err`) from the mirror, summed over its sources whose
/// switch is on. Switched off, a source's transfers leave the counts; a
/// reader's tone for a state word moves its transfers with the chip; an
/// expired transfer is no live item and does not count. The switch is one
/// setting row per source, on by default, which goes with its source.
#[tokio::test]
async fn the_nav_counts_the_mirror_s_waiting_and_failed_transfers_of_the_sources_switched_on() {
    let (pool, connector) = scratch("page-nav-counts").await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    install_fixture(&pool, &registry, store.path()).await;
    synced_yard(&pool, &connector, &registry, "yard").await;
    synced_yard(&pool, &connector, &registry, "quay").await;

    let both = ["yard", "quay"];
    let (waiting, failed) = (
        transfers(&pool, &both, "waiting").await,
        transfers(&pool, &both, "failed").await,
    );
    assert!(waiting > 0 && failed > 0, "the yard at noon has both");
    assert_eq!(counts(&pool, &registry).await, (waiting, failed));

    assert!(
        nav::counted_on_nav(&pool, "quay").await.unwrap(),
        "on by default"
    );
    assert!(!nav::set_counted_on_nav(&pool, "quay", false).await.unwrap());
    assert!(!nav::counted_on_nav(&pool, "quay").await.unwrap());
    assert_eq!(
        counts(&pool, &registry).await,
        (
            transfers(&pool, &["yard"], "waiting").await,
            transfers(&pool, &["yard"], "failed").await
        ),
        "the quay's transfers left the counts"
    );
    assert!(nav::set_counted_on_nav(&pool, "quay", true).await.unwrap());
    assert_eq!(counts(&pool, &registry).await, (waiting, failed));
    let Err(error) = nav::set_counted_on_nav(&pool, "berth", false).await else {
        panic!("no such source");
    };
    assert_eq!(error.code, knobas_app::IpcErrorCode::NotFound, "{error:?}");

    knobas_core::state_colours::set(
        &pool,
        "transfer",
        "waiting",
        knobas_core::state_colours::ToneChoice::Err,
    )
    .await
    .unwrap();
    assert_eq!(
        counts(&pool, &registry).await,
        (0, waiting + failed),
        "the reader's red for waiting moves the waiting transfers to the red count"
    );
    knobas_core::state_colours::clear(&pool, "transfer", Some("waiting"))
        .await
        .unwrap();

    sqlx::query(
        "update knobas.entity set deleted_at = now(), expired = true
          where id = (select entity_id from sync.item
                       where source_id = 'yard' and kind = 'transfer' and payload->>'state' = 'failed'
                       limit 1)",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(
        counts(&pool, &registry).await,
        (waiting, failed - 1),
        "an expired transfer does not count"
    );

    nav::set_counted_on_nav(&pool, "quay", false).await.unwrap();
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
    let rows: i64 =
        sqlx::query_scalar("select count(*) from knobas.setting where key like 'page.nav_count.%'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(rows, 0, "the switch went with its source");
}
