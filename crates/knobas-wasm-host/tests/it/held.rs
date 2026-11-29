//! The sections knobas holds between sessions, for an external source
//! (#2679, spec #2638): the descriptor's `held_shape` is what
//! `Source::held_shape` answers, so the sync's held-sections pass plans from
//! it as from a built-in's, and the requests a component's read sends count
//! in the pass's request count (`knobas_http::counted`) as a built-in's do.
//! A component built against 1.7.0 or earlier holds nothing.

use knobas_source::Source;
use knobas_wasm_host::{WasmAdapter, load_fixture};
use serde_json::json;

use crate::memory::{Listener, adapter, build, instance_as};

const PULL: &str = "quay:harbour/quay-ops#1";

fn code_host(listener: &Listener, config: serde_json::Value) -> Box<dyn Source> {
    let mut all = json!({ "code": true });
    all.as_object_mut()
        .unwrap()
        .extend(config.as_object().unwrap().clone());
    build(
        &adapter(),
        instance_as("quay", &listener.url, all, "tok-2679"),
    )
}

/// The descriptor's held shape is what `held_shape` answers: each open
/// pull request's *Files*, from its merge base, head and comment count.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_descriptor_s_held_shape_is_what_the_source_answers() {
    let listener = Listener::start().await;
    let source = code_host(&listener, json!({}));
    let shape = source
        .held_shape()
        .expect("the fixture declares a held shape");
    assert_eq!((shape.kind, shape.section), ("pr", "diff"));
    assert_eq!((shape.state, shape.open), (&["state"][..], "open"));
    assert_eq!(
        (shape.base, shape.head),
        (&["base_sha"][..], &["head_sha"][..])
    );
    assert_eq!(shape.count, Some(&["comments"][..]));
    assert_eq!(
        source.descriptor().held_shape,
        Some(shape.declared()),
        "the descriptor's key is the method's answer"
    );
}

/// A component's requests count where the work counts its requests, as an
/// `HttpClient`'s do: each one the read sends, and none outside the count.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_component_s_requests_count_in_the_work_s_request_count() {
    let listener = Listener::start().await;
    let source = code_host(&listener, json!({ "diff_gets": 3 }));
    let (view, sent) = knobas_http::counted::counted(source.view(PULL, Some("diff"))).await;
    assert!(view.expect("the read crosses").is_some());
    assert_eq!(sent, 3, "every request the read sent");
    assert_eq!(listener.times("/pulls/1/diff"), 3);
    let (_, none) = knobas_http::counted::counted(source.view(PULL, None)).await;
    assert_eq!(none, 0, "a read that sends nothing counts nothing");
}

/// A component built against any frozen world declares no held shape (the
/// host drops the key the fixture writes in every build): it loads, and the
/// pass asks it nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn older_components_load_and_hold_nothing() {
    for path in [
        knobas_wasm_host::fixture_component_v1_0(),
        knobas_wasm_host::fixture_component_v1_3(),
        knobas_wasm_host::fixture_component_v1_5(),
        knobas_wasm_host::fixture_component_v1_6(),
        knobas_wasm_host::fixture_component_v1_7(),
    ] {
        let old = WasmAdapter::load(&path).expect("an older 1.x loads");
        assert_eq!(old.template().held_shape, None, "{}", path.display());
        let source = old
            .build(instance_as("quay", "", json!({}), "tok"))
            .expect("it builds");
        assert_eq!(source.descriptor().held_shape, None, "{}", path.display());
        assert!(source.held_shape().is_none(), "{}", path.display());
    }
    assert!(
        load_fixture().template().held_shape.is_some(),
        "the 1.8.0 build declares it, so the older ones' are dropped, not missing"
    );
}
