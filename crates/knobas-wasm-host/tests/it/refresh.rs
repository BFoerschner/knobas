//! Refresh's read crosses the boundary (#2101, ADR-0031): a component built
//! against `knobas:adapter@1.4.0` or later answers the read of one item by id as the
//! item its sync emits, and *gone* for one deleted at the source. One built
//! against 1.3.0, the minor before it, still installs and syncs, and
//! answers *not offered*, which is what sends its source to a run after a
//! landed write.

use knobas_source::contract::VecSink;
use knobas_source::instance::SourceInstance;
use knobas_source::{RefreshAnswer, Source};
use knobas_wasm_host::{WasmAdapter, load_fixture};

fn instance(config: serde_json::Value) -> SourceInstance {
    SourceInstance {
        id: "surveys".to_owned(),
        kind: "wasm-fixture".to_owned(),
        display_name: "Harbour surveys".to_owned(),
        base_url: "https://surveys.example".to_owned(),
        auth: None,
        secret: None,
        account: None,
        config,
    }
}

fn build(adapter: &WasmAdapter, config: serde_json::Value) -> Box<dyn Source> {
    adapter
        .build(instance(config))
        .unwrap_or_else(|e| panic!("the fixture must build: {e:?}"))
}

async fn synced(source: &dyn Source) -> Vec<knobas_source::SyncItem> {
    let mut sink = VecSink(Vec::new());
    source
        .sync(None, &mut sink)
        .await
        .expect("the fixture syncs");
    sink.0
}

fn json(item: &knobas_source::SyncItem) -> serde_json::Value {
    serde_json::to_value(item).expect("an item serializes")
}

/// Every item the sync emitted, read back by its id, is the item the sync
/// emitted, field for field: the read crosses as `sink.item` does.
#[tokio::test]
async fn a_refresh_crosses_as_the_item_the_sync_emits_for_that_id() {
    let source = build(&load_fixture(), serde_json::json!({}));
    assert!(source.descriptor().refreshes());
    let items = synced(source.as_ref()).await;
    assert_eq!(
        items.len(),
        7,
        "the surveys, the pipeline, the run and the pages"
    );
    for item in &items {
        let id = item.entity.to_string();
        match source.refresh(&id).await {
            Ok(RefreshAnswer::Item(read)) => assert_eq!(json(&read), json(item), "{id}"),
            other => panic!("refresh of {id} answered {other:?}"),
        }
    }
}

/// A survey deleted at the source: the sync no longer emits it, and its
/// refresh answers *gone*, while its neighbours still answer.
#[tokio::test]
async fn a_refresh_of_an_item_deleted_at_the_source_answers_gone() {
    let adapter = load_fixture();
    let before = synced(build(&adapter, serde_json::json!({})).as_ref()).await;
    assert!(
        before
            .iter()
            .any(|i| i.entity.to_string() == "surveys:survey-2")
    );

    let source = build(&adapter, serde_json::json!({ "deleted": "survey-2" }));
    let after = synced(source.as_ref()).await;
    assert!(
        after
            .iter()
            .all(|i| i.entity.to_string() != "surveys:survey-2"),
        "the sync no longer emits it"
    );
    let gone = source.refresh("surveys:survey-2").await;
    assert!(matches!(gone, Ok(RefreshAnswer::Gone)), "{gone:?}");
    let live = source.refresh("surveys:survey-1").await;
    assert!(matches!(live, Ok(RefreshAnswer::Item(_))), "{live:?}");
}

/// A read that fails crosses as the sync's fault, never as *gone*.
#[tokio::test]
async fn a_failed_refresh_is_an_error_not_gone() {
    let source = build(
        &load_fixture(),
        serde_json::json!({ "fault": "unauthorized" }),
    );
    let answer = source.refresh("surveys:survey-1").await;
    assert!(
        matches!(
            answer,
            Err(knobas_source::SourceError::Unauthorized { status: Some(401) })
        ),
        "{answer:?}"
    );
}
