//! A view says whether knobas may keep it (#2674, spec #2638): a component
//! built against `knobas:adapter@1.8.0` answers `views.view-with-standing`
//! with its view and what it stands at, so nothing is asked before the read.
//! A component built against 1.7.0 or earlier has no such export, loads, and
//! answers its view with no standing, the trait's default.

use knobas_source::instance::SourceInstance;
use knobas_source::view::Standing;
use knobas_wasm_host::{WasmAdapter, load_fixture};
use serde_json::json;

const SURVEY: &str = "wiki:survey-1";

fn instance(config: serde_json::Value) -> SourceInstance {
    SourceInstance {
        id: "wiki".to_owned(),
        kind: "wasm-fixture".to_owned(),
        display_name: "Harbour wiki".to_owned(),
        base_url: String::new(),
        auth: None,
        secret: None,
        account: None,
        config,
    }
}

/// Each standing the component says crosses as said, beside the same view
/// `view` answers, and one that says none crosses as none. Asked before the
/// read, the standing says nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_view_s_standing_crosses_as_the_component_says_it() {
    for (said, crossed) in [
        ("live", Some(Standing::Live)),
        ("fixed", Some(Standing::Fixed)),
        ("moving", Some(Standing::Moving)),
        ("unsaid", None),
    ] {
        let source = load_fixture()
            .build(instance(json!({ "view_standing": said })))
            .expect("the fixture builds");
        let answer = source
            .view_with_standing(SURVEY, None)
            .await
            .expect("the read crosses");
        assert_eq!(answer.standing, crossed, "{said}");
        let view = answer.answer.expect("the survey's view");
        assert_eq!(view.sections[0].title, "Quay crane 4 inspection", "{said}");
        assert_eq!(
            Some(view),
            source.view(SURVEY, None).await.unwrap(),
            "{said}: the same view"
        );
        assert_eq!(source.view_standing(SURVEY, None), Standing::Live, "{said}");
    }
}

/// A component built against any frozen world exports no `views`: it loads
/// and answers its view with no standing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn older_components_load_and_answer_their_view_with_no_standing() {
    for path in [
        knobas_wasm_host::fixture_component_v1_0(),
        knobas_wasm_host::fixture_component_v1_3(),
        knobas_wasm_host::fixture_component_v1_5(),
        knobas_wasm_host::fixture_component_v1_6(),
        knobas_wasm_host::fixture_component_v1_7(),
    ] {
        let old = WasmAdapter::load(&path).expect("an older 1.x loads");
        let source = old.build(instance(json!({}))).expect("it builds");
        let answer = source
            .view_with_standing(SURVEY, None)
            .await
            .expect("the default answers");
        assert_eq!(answer.standing, None, "{}", path.display());
        assert!(answer.answer.is_some(), "{}", path.display());
    }
}
