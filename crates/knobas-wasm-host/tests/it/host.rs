//! The WASM host, tested at the SPI: the contract battery over a
//! `dyn Source` that wraps the fixture component, and the version check at
//! load. Nothing here looks at how a call crosses the boundary.

use knobas_source::contract::{Fault, VecSink, battery};
use knobas_source::instance::SourceInstance;
use knobas_source::{AuthMethod, SourceError, WriteOp};
use knobas_wasm_host::{LoadError, Version, WasmAdapter, load_fixture};

fn instance(id: &str, config: serde_json::Value) -> SourceInstance {
    SourceInstance {
        id: id.to_owned(),
        kind: "wasm-fixture".to_owned(),
        display_name: "Harbour surveys".to_owned(),
        base_url: "https://surveys.example".to_owned(),
        auth: Some(AuthMethod::Pat),
        secret: Some("never-crosses".to_owned()),
        account: None,
        config,
    }
}

fn fault_config(fault: Fault) -> serde_json::Value {
    let fault = match fault {
        Fault::None => "none",
        Fault::Unauthorized => "unauthorized",
        Fault::Unreachable => "unreachable",
    };
    serde_json::json!({ "fault": fault })
}

#[tokio::test]
async fn the_host_wrapping_the_fixture_passes_the_contract_battery() {
    let adapter = load_fixture();
    battery(
        |fault| match adapter.build(instance("surveys", fault_config(fault))) {
            Ok(source) => source,
            Err(e) => panic!("the fixture must build: {e:?}"),
        },
    )
    .await;
}

/// Battery clause 5 at runtime (#1950): a guest that performs every op it is
/// handed, though it declares one source action, is never handed another.
/// The host refuses an undeclared op, and a source action of an undeclared
/// id, by name before the call crosses; the declared one still reaches the
/// guest, which answers it with its own receipt.
#[tokio::test]
async fn a_guest_is_never_handed_a_write_it_does_not_declare() {
    let config = serde_json::json!({ "performs_undeclared": true });
    let source = match load_fixture().build(instance("surveys", config)) {
        Ok(source) => source,
        Err(e) => panic!("the fixture must build: {e:?}"),
    };
    let fields = std::collections::BTreeMap::from([("day".to_owned(), "Tuesday".to_owned())]);

    let comment = source
        .write(WriteOp::Comment {
            entity: "surveys:survey-1".to_owned(),
            body: "fender cracked".to_owned(),
        })
        .await;
    assert_eq!(
        comment.map_err(|e| e.to_string()),
        Err(
            "protocol: source \"surveys\" does not declare the write \"comment\", so it was not \
             sent"
                .to_owned()
        )
    );
    let scrap = source
        .write(WriteOp::SourceAction {
            entity: "surveys:survey-1".to_owned(),
            id: "scrap_crane".to_owned(),
            fields: fields.clone(),
        })
        .await;
    assert_eq!(
        scrap.map_err(|e| e.to_string()),
        Err(
            "protocol: source \"surveys\" does not declare the source action \"scrap_crane\", so \
             it was not sent"
                .to_owned()
        )
    );

    let booked = source
        .write(WriteOp::SourceAction {
            entity: "surveys:survey-1".to_owned(),
            id: "book_repair".to_owned(),
            fields,
        })
        .await
        .expect("the declared action crosses");
    assert_eq!(
        booked.remote_id.as_deref(),
        Some("performed source_action"),
        "the guest performed it"
    );
}

#[tokio::test]
async fn a_sync_emits_the_fixed_corpus_and_resumes_from_its_cursor() {
    let source = match load_fixture().build(instance("surveys", serde_json::json!({}))) {
        Ok(source) => source,
        Err(e) => panic!("the fixture must build: {e:?}"),
    };
    let mut sink = VecSink(Vec::new());
    let cursor = source.sync(None, &mut sink).await.unwrap();
    assert_eq!(cursor, "7");
    let ids: Vec<String> = sink.0.iter().map(|i| i.entity.to_string()).collect();
    assert_eq!(
        ids,
        [
            "surveys:survey-1",
            "surveys:survey-2",
            "surveys:survey-3",
            "surveys:pipeline-1",
            "surveys:run-1",
            "surveys:page-handbook",
            "surveys:page-rules"
        ]
    );
    assert_eq!(sink.0[1].title, "Berth 7 fender survey");
    assert_eq!(sink.0[1].payload["key"], "survey-2");
    assert_eq!(
        sink.0[1].updated_at.map(|t| t.to_rfc3339()).as_deref(),
        Some("2026-10-18T09:00:00+00:00")
    );

    let mut rest = VecSink(Vec::new());
    let again = source.sync(Some("3".into()), &mut rest).await.unwrap();
    assert_eq!(again, "7");
    let ids: Vec<String> = rest.0.iter().map(|i| i.entity.to_string()).collect();
    assert_eq!(
        ids,
        [
            "surveys:pipeline-1",
            "surveys:run-1",
            "surveys:page-handbook",
            "surveys:page-rules"
        ]
    );
}

/// Takes the first item and refuses the second, counting every call.
struct RefusesTheSecond(usize);

#[async_trait::async_trait]
impl knobas_source::Sink for RefusesTheSecond {
    async fn item(&mut self, _item: knobas_source::SyncItem) -> Result<(), SourceError> {
        self.0 += 1;
        if self.0 == 2 {
            Err(SourceError::Sink("the mirror is full".into()))
        } else {
            Ok(())
        }
    }
}

#[tokio::test]
async fn a_sink_error_the_component_swallows_still_fails_the_sync() {
    // The `swallow_sink` fixture ignores what `sink.item` answers and hands
    // back cursor "7", which would skip the item the engine never stored.
    let source = match load_fixture().build(instance(
        "surveys",
        serde_json::json!({ "fault": "swallow_sink" }),
    )) {
        Ok(source) => source,
        Err(e) => panic!("the fixture must build: {e:?}"),
    };
    let mut sink = RefusesTheSecond(0);
    let answer = source.sync(None, &mut sink).await;
    assert!(
        matches!(&answer, Err(SourceError::Sink(m)) if m == "the mirror is full"),
        "{answer:?}"
    );
    // Once refused, the host answers every item after it itself.
    assert_eq!(sink.0, 2);
}

#[tokio::test]
async fn a_saved_view_s_query_crosses_to_the_component_and_its_translation_back() {
    let source = load_fixture()
        .build(instance("surveys", fault_config(Fault::None)))
        .unwrap();
    let copy = source
        .translate_query(&serde_json::json!({ "survey_query": "crane 4" }))
        .await
        .unwrap()
        .expect("the fixture translates a survey query");
    assert_eq!(
        serde_json::to_value(copy).unwrap(),
        serde_json::json!({
            "conditions": [{ "key": "label", "negated": false, "values": ["crane 4"] }],
            "kept": 1,
            "left_out": [],
        })
    );
    let none = source
        .translate_query(&serde_json::json!({}))
        .await
        .unwrap();
    assert_eq!(none, None, "a view it does not translate is `none`");
}

/// A component that exports `knobas:adapter/source` at `version` and
/// nothing in it: enough for the version check, which runs first.
fn exporting(version: &str) -> Vec<u8> {
    wat::parse_str(format!(
        r#"(component
             (instance $source)
             (export "knobas:adapter/source@{version}" (instance $source)))"#
    ))
    .unwrap()
}

fn load_error(bytes: &[u8]) -> LoadError {
    match WasmAdapter::from_bytes(bytes) {
        Ok(adapter) => panic!("{adapter:?} loaded"),
        Err(e) => e,
    }
}

#[test]
fn a_component_built_against_another_major_version_is_refused_at_load() {
    let error = load_error(&exporting("2.0.0"));
    assert!(
        matches!(
            error,
            LoadError::Unsupported {
                found: Version {
                    major: 2,
                    minor: 0,
                    patch: 0
                }
            }
        ),
        "{error:?}"
    );
    assert_eq!(
        error.to_string(),
        "the component is built against knobas:adapter@2.0.0, and this knobas hosts \
         knobas:adapter@1.x up to 1.22.0"
    );
}

#[test]
fn a_component_built_against_a_newer_minor_version_is_refused_at_load() {
    let error = load_error(&exporting("1.23.0"));
    assert!(matches!(error, LoadError::Unsupported { .. }), "{error:?}");
}

/// The fixture is built against every frozen world as well as the current
/// one, and each build loads as the version it was built against (#2648).
/// The 1.11.0 build on exports the views handed the payload (#2808,
/// frozen in 1.11.0 by #2825): a build against an older world is asked the
/// views without it. The 1.12.0 build on exports `backfill` and
/// `rail-counts` (#2821, #2826, frozen in 1.12.0 by #2839). The
/// 1.13.0 build on reads loose files (#2842, frozen in 1.13.0 by #2858):
/// one built against an older world names none. The 1.14.0 build is
/// frozen by #2871, and the 1.15.0 build by #2937, whose 1.16.0 build on
/// exports the page view handed the shown item's children (`payload-items`),
/// the 1.16.0 build by #2935, the 1.17.0 build by #3019, the 1.18.0
/// build by #3039, the 1.19.0 build by #3050, the 1.20.0 build by #2855, and
/// the 1.21.0 build by #3145.
/// The 1.20.0 build on exports `page-counts` (#3060).
#[test]
fn the_fixture_built_against_each_frozen_world_loads_as_that_version() {
    for (path, version) in [
        (knobas_wasm_host::fixture_component_v1_0(), "1.0.0"),
        (knobas_wasm_host::fixture_component_v1_3(), "1.3.0"),
        (knobas_wasm_host::fixture_component_v1_5(), "1.5.0"),
        (knobas_wasm_host::fixture_component_v1_6(), "1.6.0"),
        (knobas_wasm_host::fixture_component_v1_7(), "1.7.0"),
        (knobas_wasm_host::fixture_component_v1_8(), "1.8.0"),
        (knobas_wasm_host::fixture_component_v1_9(), "1.9.0"),
        (knobas_wasm_host::fixture_component_v1_10(), "1.10.0"),
        (knobas_wasm_host::fixture_component_v1_11(), "1.11.0"),
        (knobas_wasm_host::fixture_component_v1_12(), "1.12.0"),
        (knobas_wasm_host::fixture_component_v1_13(), "1.13.0"),
        (knobas_wasm_host::fixture_component_v1_14(), "1.14.0"),
        (knobas_wasm_host::fixture_component_v1_15(), "1.15.0"),
        (knobas_wasm_host::fixture_component_v1_16(), "1.16.0"),
        (knobas_wasm_host::fixture_component_v1_17(), "1.17.0"),
        (knobas_wasm_host::fixture_component_v1_18(), "1.18.0"),
        (knobas_wasm_host::fixture_component_v1_19(), "1.19.0"),
        (knobas_wasm_host::fixture_component_v1_20(), "1.20.0"),
        (knobas_wasm_host::fixture_component_v1_21(), "1.21.0"),
        (knobas_wasm_host::fixture_component(), "1.22.0"),
    ] {
        let adapter = knobas_wasm_host::load_fixture_at(&path);
        assert_eq!(adapter.version().to_string(), version);
        assert_eq!(adapter.kind(), "wasm-fixture", "{version}");
        assert_eq!(
            adapter.views_with_payload(),
            [
                "1.11.0", "1.12.0", "1.13.0", "1.14.0", "1.15.0", "1.16.0", "1.17.0", "1.18.0",
                "1.19.0", "1.20.0", "1.21.0", "1.22.0"
            ]
            .contains(&version),
            "{version} exports payload-views"
        );
        assert_eq!(
            adapter.syncs_anew(),
            [
                "1.12.0", "1.13.0", "1.14.0", "1.15.0", "1.16.0", "1.17.0", "1.18.0", "1.19.0",
                "1.20.0", "1.21.0", "1.22.0"
            ]
            .contains(&version),
            "{version} exports backfill"
        );
        assert_eq!(
            adapter.draws_rail_with_counts(),
            [
                "1.12.0", "1.13.0", "1.14.0", "1.15.0", "1.16.0", "1.17.0", "1.18.0", "1.19.0",
                "1.20.0", "1.21.0", "1.22.0"
            ]
            .contains(&version),
            "{version} exports rail-counts"
        );
        assert_eq!(
            adapter.draws_lists_with_counts(),
            ["1.20.0", "1.21.0", "1.22.0"].contains(&version),
            "{version} exports page-counts"
        );
        assert_eq!(
            adapter.reads_loose_files(),
            [
                "1.13.0", "1.14.0", "1.15.0", "1.16.0", "1.17.0", "1.18.0", "1.19.0", "1.20.0",
                "1.21.0", "1.22.0"
            ]
            .contains(&version),
            "{version} exports loose-files"
        );
        assert_eq!(
            adapter.views_with_items(),
            [
                "1.16.0", "1.17.0", "1.18.0", "1.19.0", "1.20.0", "1.21.0", "1.22.0"
            ]
            .contains(&version),
            "{version} exports payload-items"
        );
    }
}
