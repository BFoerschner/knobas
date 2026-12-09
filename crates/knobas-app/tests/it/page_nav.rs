//! **An adapter page's nav counts** (spec #2719, #2741): the page's entry
//! counts the mirror's waiting and failed transfers of the sources whose
//! nav switch is on. Read through `nav::page_counts`, which the shell's nav
//! reads.

use std::sync::Arc;

use knobas_app::sources::{Registry, nav};
use knobas_secrets::{MemoryStore, SecretStore};
use sqlx::PgPool;

use crate::external_adapter_install::{add_source, install_fixture, scratch};

const ROLE: &str = "wasm-fixture:survey-desk";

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
    // Expired by hand, so counted again by hand: the engine expires in a
    // run, which moves the kept counts with what expires (#2828).
    knobas_sync::kind_count::recount(&pool, "yard")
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
