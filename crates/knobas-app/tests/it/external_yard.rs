//! **The fixture's yard** (#2724, spec #2719): the fixture installed from
//! its manifest, a source of it added with `"lanes": true` and its clock
//! pinned by `"now"`, and synced. The launcher finds the transfers under
//! their kind's name, their chips in the five tones; a run from the stored
//! cursor ninety seconds later, no full sync, shows a transfer that was
//! running as having come to rest; and a refresh reads one by its id.

use knobas_app::sources::Registry;
use knobas_source::Tone;
use knobas_sync::scheduler::AdapterRegistry as _;

use crate::external_adapter_install::{add_source, install_fixture, scratch};

const NOON: &str = "2026-12-01T12:00:00Z";
const LATER: &str = "2026-12-01T12:01:30Z";

fn yard_at(registry: &Registry, now: &str) -> Box<dyn knobas_source::Source> {
    registry
        .build(knobas_source::instance::SourceInstance {
            id: "yard".to_owned(),
            kind: "wasm-fixture".to_owned(),
            display_name: "Harbour surveys".to_owned(),
            base_url: "https://surveys.example".to_owned(),
            auth: Some(knobas_source::AuthMethod::Pat),
            secret: None,
            account: None,
            config: serde_json::json!({ "lanes": true, "now": now }),
        })
        .unwrap()
}

/// The launcher's answer for `raw` among the yard's transfers.
async fn launcher(
    pool: &sqlx::PgPool,
    registry: &Registry,
    raw: &str,
) -> knobas_search::SearchResponse {
    knobas_app::commands::search::search_inner(
        pool,
        registry,
        knobas_search::SearchQuery {
            titles: false,
            raw: raw.to_owned(),
            limit: 50,
            filters: knobas_search::SearchFilters {
                sources: vec!["yard".to_owned()],
                ..knobas_search::SearchFilters::default()
            },
        },
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn the_yard_s_transfers_are_found_in_five_tones_and_come_to_rest_without_a_full_sync() {
    let (pool, connector) = scratch("yard").await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    install_fixture(&pool, &registry, store.path()).await;
    let source = add_source(
        &pool,
        &registry,
        "yard",
        serde_json::json!({ "lanes": true, "now": NOON }),
    )
    .await;
    let mut conn = connector.connect().await.unwrap();
    let first = knobas_sync::run_from_stored_cursor(&mut conn, &pool, source.as_ref())
        .await
        .unwrap();
    // The first sync's data checks: no claimed role missed a path.
    let judged = knobas_sync::role_check::load(&mut conn, "yard")
        .await
        .unwrap();
    assert!(
        judged
            .values()
            .all(|j| matches!(j, knobas_sync::role_check::Judged::Filled)),
        "{judged:?}"
    );

    // Every transfer's body names its state, so the state's word finds the
    // transfers resting in it, under their kind's name, in its tone.
    let mut running = None;
    for (word, tone) in [
        ("running", Tone::Info),
        ("done", Tone::Ok),
        ("waiting", Tone::Warn),
        ("failed", Tone::Err),
        ("paused", Tone::Muted),
    ] {
        let found = launcher(&pool, &registry, word).await;
        let group = found
            .groups
            .iter()
            .find(|g| g.kind == "transfer")
            .unwrap_or_else(|| panic!("{word:?} finds transfers: {found:?}"));
        assert_eq!(group.label, "Transfer");
        assert!(!group.hits.is_empty(), "{word:?}");
        for hit in &group.hits {
            let chip = hit.row.state.as_ref().expect("a transfer draws a chip");
            assert_eq!(
                (chip.text.as_str(), chip.tone),
                (word, Some(tone)),
                "{}",
                hit.row.entity_id
            );
        }
        if word == "running" {
            running = Some(group.hits[0].row.clone());
        }
    }
    let running = running.unwrap();

    // Ninety seconds on, a run from the stored cursor: not a full sync.
    let later = yard_at(&registry, LATER);
    let second = knobas_sync::run_from_stored_cursor(&mut conn, &pool, later.as_ref())
        .await
        .unwrap();
    assert!(
        second.upserted > 0 && second.upserted < first.upserted,
        "the second run handed what moved, {} of the first's {}",
        second.upserted,
        first.upserted
    );
    let container = running.title.split_once(' ').unwrap().1;
    let found = launcher(&pool, &registry, container).await;
    let now = found
        .groups
        .iter()
        .flat_map(|g| &g.hits)
        .find(|h| h.row.entity_id == running.entity_id)
        .unwrap_or_else(|| panic!("{} is found again: {found:?}", running.entity_id));
    let chip = now.row.state.as_ref().unwrap();
    assert_ne!(
        chip.tone,
        Some(Tone::Info),
        "{} came to rest",
        running.entity_id
    );

    // One transfer is read by its id.
    let read = later.refresh(&running.entity_id).await.unwrap();
    let knobas_source::RefreshAnswer::Item(item) = read else {
        panic!("{} is read by its id: {read:?}", running.entity_id);
    };
    assert_eq!(item.payload["state"], chip.text.as_str());
}
