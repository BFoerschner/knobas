//! The refresh under a parent crosses (#2681, ADR-0047, spec #2638):
//! `walks.refresh-under` answers the items a run would emit for one parent
//! from where it stood, with the position moved where it has one, or that
//! it does not walk the kind. The fixture walks a page with `"walks": true`
//! (its refresh by id then answers *not offered* for pages): the page and
//! the pages under it that a landed `update_page` moved. A component built
//! against 1.7.0 or earlier walks nothing: the trait's default.

use knobas_source::contract::{Fault, battery};
use knobas_source::{RefreshAnswer, Source, UnderAnswer, WriteOp};
use knobas_wasm_host::WasmAdapter;
use serde_json::json;

use crate::memory::{Listener, adapter, build, instance_as};

const HANDBOOK: &str = "harbour:page-handbook";
const RULES: &str = "harbour:page-rules";

fn walking(listener: &Listener) -> Box<dyn Source> {
    build(
        &adapter(),
        instance_as(
            "harbour",
            &listener.url,
            json!({ "walks": true }),
            "tok-2681",
        ),
    )
}

/// The entity, payload version and body of each walked item.
fn walked(answer: UnderAnswer) -> (Vec<(String, u64, String)>, Option<String>) {
    match answer {
        UnderAnswer::Walked { items, cursor } => (
            items
                .into_iter()
                .map(|item| {
                    (
                        item.entity.to_string(),
                        item.payload["version"].as_u64().unwrap_or_default(),
                        item.payload["body"].as_str().unwrap_or_default().to_owned(),
                    )
                })
                .collect(),
            cursor,
        ),
        UnderAnswer::NotOffered => panic!("a walk, got not offered"),
    }
}

/// A page is not read by id but walked: from the run's own position the
/// walk finds nothing and leaves the position; after a page edit landed it
/// brings the edited page, crossed as `sink.item` crosses it, with the
/// position it walked from. A walk with no position, or of a kind it does
/// not walk, is not offered.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_page_is_walked_with_what_a_landed_edit_moved() {
    let listener = Listener::start().await;
    let source = walking(&listener);
    assert!(matches!(
        source.refresh(HANDBOOK).await,
        Ok(RefreshAnswer::NotOffered)
    ));
    assert!(matches!(
        source.refresh_under(HANDBOOK, None).await,
        Ok(UnderAnswer::NotOffered)
    ));
    assert!(matches!(
        source.refresh_under("harbour:survey-1", Some("7")).await,
        Ok(UnderAnswer::NotOffered)
    ));
    assert_eq!(
        walked(source.refresh_under(HANDBOOK, Some("7")).await.unwrap()),
        (vec![], None),
        "nothing moved since the run"
    );

    source
        .write(WriteOp::UpdatePage {
            entity: RULES.to_owned(),
            base_version: 3,
            body: "<p>Six knots.</p>".to_owned(),
        })
        .await
        .expect("the edit lands");
    assert_eq!(
        walked(source.refresh_under(HANDBOOK, Some("7")).await.unwrap()),
        (
            vec![(RULES.to_owned(), 4, "<p>Six knots.</p>".to_owned())],
            Some("7".to_owned())
        ),
        "the rules stand under the handbook"
    );
    assert_eq!(
        walked(source.refresh_under(RULES, Some("7")).await.unwrap()).0,
        [(RULES.to_owned(), 4, "<p>Six knots.</p>".to_owned())]
    );
}

/// The walking fixture holds to the battery: clause 13's walk from the
/// run's own position emits nothing and leaves the position.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_walking_fixture_passes_the_contract_battery() {
    let adapter = adapter();
    battery(|fault| {
        let fault = match fault {
            Fault::None => "none",
            Fault::Unauthorized => "unauthorized",
            Fault::Unreachable => "unreachable",
        };
        adapter
            .build(instance_as(
                "harbour",
                "",
                json!({ "fault": fault, "walks": true }),
                "tok",
            ))
            .expect("the fixture builds")
    })
    .await;
}

/// A component built against any frozen world walks nothing: it loads and
/// answers the default, not offered.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn older_components_load_and_walk_nothing() {
    for path in [
        knobas_wasm_host::fixture_component_v1_0(),
        knobas_wasm_host::fixture_component_v1_3(),
        knobas_wasm_host::fixture_component_v1_5(),
        knobas_wasm_host::fixture_component_v1_6(),
        knobas_wasm_host::fixture_component_v1_7(),
    ] {
        let old = WasmAdapter::load(&path).expect("an older 1.x loads");
        let source = old
            .build(instance_as("harbour", "", json!({}), "tok"))
            .expect("it builds");
        let answer = source
            .refresh_under(HANDBOOK, Some("7"))
            .await
            .expect("the default answers");
        assert!(
            matches!(answer, UnderAnswer::NotOffered),
            "{}",
            path.display()
        );
    }
}
