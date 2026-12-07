//! The run's walk crosses the boundary (#1380): a component built against
//! `knobas:adapter@1.3.0` calls `sink.walked`, and its reading reaches the
//! engine's progress sink as a compiled-in adapter's does. A 1.0.0 component
//! still installs and syncs, and reports nothing.

use knobas_source::instance::SourceInstance;
use knobas_source::{Sink, SourceError, SyncItem};
use knobas_wasm_host::{WasmAdapter, manifest};

fn instance() -> SourceInstance {
    SourceInstance {
        id: "surveys".to_owned(),
        kind: "wasm-fixture".to_owned(),
        display_name: "Harbour surveys".to_owned(),
        base_url: "https://surveys.example".to_owned(),
        auth: None,
        secret: None,
        account: None,
        config: serde_json::json!({}),
    }
}

/// `artifact` through install's static checks, under a manifest that names
/// `interface`: what an installed adapter is.
fn install(artifact: &std::path::Path, interface: &str) -> WasmAdapter {
    let bytes = std::fs::read(artifact).unwrap_or_else(|e| {
        panic!(
            "the fixture at {} is not there ({e}); `just wasm-fixture` builds it",
            artifact.display()
        )
    });
    let manifest = manifest::Manifest::parse(
        &serde_json::json!({
            "adapter_kind": "wasm-fixture",
            "adapter_version": "0.1.0",
            "interface_version": interface,
            "artifact": { "file": "fixture.wasm", "sha256": manifest::sha256(&bytes) },
            "hosts": ["{base_url}"],
        })
        .to_string(),
    )
    .expect("the manifest is well formed");
    match manifest::check(manifest, bytes) {
        Ok(checked) => checked.adapter,
        Err(refusal) => panic!("the {interface} fixture must install: {refusal}"),
    }
}

/// What the adapter handed its sink, in order: an item as its entity, a
/// walk reading as `done/of unit`.
#[derive(Default)]
struct Handed(Vec<String>);

#[async_trait::async_trait]
impl Sink for Handed {
    async fn item(&mut self, item: SyncItem) -> Result<(), SourceError> {
        self.0.push(item.entity.to_string());
        Ok(())
    }

    async fn walked(&mut self, done: u64, of: Option<u64>, unit: &str) {
        let of = of.map_or_else(|| "?".to_owned(), |n| n.to_string());
        self.0.push(format!("{done}/{of} {unit}"));
    }
}

/// Takes the first item, refuses the second, and records what it was handed
/// as [`Handed`] does: the refused item is not recorded.
#[derive(Default)]
struct RefusesTheSecond(Handed, usize);

#[async_trait::async_trait]
impl Sink for RefusesTheSecond {
    async fn item(&mut self, item: SyncItem) -> Result<(), SourceError> {
        self.1 += 1;
        if self.1 == 2 {
            return Err(SourceError::Sink("the mirror is full".into()));
        }
        self.0.item(item).await
    }

    async fn walked(&mut self, done: u64, of: Option<u64>, unit: &str) {
        self.0.walked(done, of, unit).await;
    }
}

/// The §10.8 amendment's "after the sync's sink refused an item, [a reading]
/// is dropped": the `swallow_sink` fixture walks on past the refusal, and the
/// engine's sink hears nothing of it.
#[tokio::test]
async fn a_reading_after_the_sink_refused_an_item_is_dropped() {
    let adapter = install(&knobas_wasm_host::fixture_component_v1_3(), "1.3.0");
    let mut config = instance();
    config.config = serde_json::json!({ "fault": "swallow_sink" });
    let source = adapter.build(config).expect("the fixture builds");

    let mut sink = RefusesTheSecond::default();
    let answer = source.sync(None, &mut sink).await;
    assert!(
        matches!(&answer, Err(SourceError::Sink(m)) if m == "the mirror is full"),
        "{answer:?}"
    );
    assert_eq!(
        sink.0.0,
        ["0/5 items", "surveys:survey-1", "1/5 items"],
        "nothing after the refused second item"
    );
}
