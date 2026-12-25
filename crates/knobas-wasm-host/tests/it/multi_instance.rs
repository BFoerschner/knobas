//! Multi-instance WASM adapter behaviour: many configured sources built from
//! one [`WasmAdapter`] share one compiled component and warm pure-draw instance
//! pool while keeping isolated persisted `kept_memory` slots across restarts,
//! and serve concurrent `page_draw`, `rail_draw`, and `project` calls on the
//! shared WASM runtime.

use std::sync::Arc;

use knobas_source::contract::VecSink;
use knobas_source::instance::SourceInstance;
use knobas_source::page::{PageAddress, PageRecord};
use knobas_source::view::Block;
use knobas_source::{Source, SyncItem};
use knobas_wasm_host::{WasmAdapter, load_fixture};
use serde_json::json;

const PAGE: &str = "wasm-fixture:survey-desk";
const INSTANCE_COUNT: usize = 6;

fn instance(id: &str) -> SourceInstance {
    SourceInstance {
        id: id.to_owned(),
        kind: "wasm-fixture".to_owned(),
        display_name: format!("Instance {id}"),
        base_url: format!("https://{id}.example"),
        auth: None,
        secret: None,
        account: None,
        config: json!({
            "lanes": true,
            "now": "2026-12-01T12:00:00Z",
            "kept_script": true,
        }),
    }
}

fn build_instances(adapter: &WasmAdapter) -> Vec<(String, Arc<dyn Source>)> {
    (1..=INSTANCE_COUNT)
        .map(|i| {
            let id = format!("orc-{i}");
            let source: Arc<dyn Source> = Arc::from(
                adapter
                    .build(instance(&id))
                    .unwrap_or_else(|e| panic!("instance {id} must build: {e:?}")),
            );
            (id, source)
        })
        .collect()
}

async fn run_kept(source: &dyn Source, script: &str) -> Vec<String> {
    source
        .reachable_transitions(&format!("kept:{script}"))
        .await
        .expect("a kept script answers")
}

async fn transfer_records(source: &dyn Source) -> Vec<PageRecord> {
    let mut sink = VecSink(Vec::new());
    source.sync(None, &mut sink).await.expect("the yard syncs");
    sink.0
        .into_iter()
        .filter(|item: &SyncItem| item.kind == "transfer")
        .map(|item| PageRecord {
            id: item.entity.to_string(),
            kind: item.kind,
            payload: item.payload,
        })
        .collect()
}

/// Six instances built from one [`WasmAdapter`] share one compiled component
/// and `pure_pool`, keep isolated `kept_memory` slots (`Slots::in_dir`) across
/// restarts, and handle concurrent `page_draw`, `rail_draw`, and `project`
/// calls cleanly on the shared WASM runtime.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn six_instances_share_compiled_component_and_pool_with_isolated_persisted_memory() {
    let dir = tempfile::tempdir().expect("tempdir creates");

    // First lifecycle: build 6 instances from one adapter, verify they share
    // the compiled component, and write distinct kept-memory values per source.
    {
        let adapter = load_fixture().with_kept_dir(dir.path());
        let cloned = adapter.clone();
        assert!(
            adapter.shares_compiled_with(&cloned),
            "clones of one adapter share the compiled component and pure_pool"
        );
        let sources = build_instances(&adapter);

        let mut writes = tokio::task::JoinSet::new();
        for (id, source) in &sources {
            let id = id.clone();
            let source = Arc::clone(source);
            writes.spawn(async move {
                assert_eq!(
                    run_kept(&*source, &format!("set token token-{id}")).await,
                    ["ok"]
                );
            });
        }
        while let Some(res) = writes.join_next().await {
            res.expect("kept write task succeeds");
        }

        // Each instance reads only its own token before restart.
        for (id, source) in &sources {
            assert_eq!(
                run_kept(&**source, "get token").await,
                [format!("token-{id}")],
                "kept memory is isolated per source id ({id})"
            );
        }
        // Dropping `sources` and `adapter` flushes each slot synchronously to `dir`.
    }

    // Second lifecycle (simulated restart): reload from `dir`, verify all 6
    // instances recover their own isolated tokens, and exercise concurrent
    // `page_draw`, `rail_draw`, and `project` calls on the shared runtime.
    let reloaded = load_fixture().with_kept_dir(dir.path());
    let sources = build_instances(&reloaded);

    for (id, source) in &sources {
        assert_eq!(
            run_kept(&**source, "get token").await,
            [format!("token-{id}")],
            "kept memory persists per source id across restarts ({id})"
        );
    }

    let records = Arc::new(transfer_records(&*sources[0].1).await);
    assert!(!records.is_empty(), "sync produced transfer records");
    let page_payload = Arc::new(json!({
        "key": "page-multi",
        "space": { "key": "HARB" },
        "body": "<h2>Berths</h2><p>Six instances drawing at once.</p>",
    }));

    let mut draws = tokio::task::JoinSet::new();
    for (idx, (id, source)) in sources.iter().enumerate() {
        let id = id.clone();
        let source = Arc::clone(source);
        let records = Arc::clone(&records);
        let adapter = reloaded.clone();
        let payload = Arc::clone(&page_payload);
        if idx.is_multiple_of(2) {
            // Directly from a Tokio multi-thread async worker.
            draws.spawn(async move {
                let drawn = source
                    .page_draw(&PageAddress::new(PAGE, ""), &records)
                    .unwrap_or_else(|| panic!("{id} page_draw must succeed"));
                assert!(
                    matches!(
                        drawn.sections.first().and_then(|s| s.blocks.first()),
                        Some(Block::PageHead { title, .. }) if title == "Yard"
                    ),
                    "{id} drew the Yard page head"
                );
                let rail = source
                    .rail_draw(PAGE, &records)
                    .unwrap_or_else(|| panic!("{id} rail_draw must succeed"));
                assert!(
                    rail.counts.iter().any(|c| c.count > 0),
                    "{id} rail counted transfers"
                );
                let projected = adapter
                    .project("page", &payload)
                    .unwrap_or_else(|| panic!("{id} project must succeed"));
                assert!(!projected.blocks.is_empty(), "{id} projected blocks");
            });
        } else {
            // From `spawn_blocking`, mirroring how `knobas-app` invokes draws.
            draws.spawn_blocking(move || {
                let drawn = source
                    .page_draw(&PageAddress::new(PAGE, ""), &records)
                    .unwrap_or_else(|| panic!("{id} page_draw must succeed"));
                assert!(
                    matches!(
                        drawn.sections.first().and_then(|s| s.blocks.first()),
                        Some(Block::PageHead { title, .. }) if title == "Yard"
                    ),
                    "{id} drew the Yard page head"
                );
                let rail = source
                    .rail_draw(PAGE, &records)
                    .unwrap_or_else(|| panic!("{id} rail_draw must succeed"));
                assert!(
                    rail.counts.iter().any(|c| c.count > 0),
                    "{id} rail counted transfers"
                );
                let projected = adapter
                    .project("page", &payload)
                    .unwrap_or_else(|| panic!("{id} project must succeed"));
                assert!(!projected.blocks.is_empty(), "{id} projected blocks");
            });
        }
    }
    while let Some(res) = draws.join_next().await {
        res.expect("concurrent draw/project task succeeds");
    }

    let pooled = reloaded.pure_pool_len();
    assert!(
        (1..=12).contains(&pooled),
        "shared pure_pool retains warm instances within cap (got {pooled})"
    );
}
