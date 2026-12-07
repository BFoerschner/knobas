//! The sections knobas holds between sessions, for an external source
//! (#2679, spec #2638): the descriptor's `held_shape` is what
//! `Source::held_shape` answers, so the sync's held-sections pass plans from
//! it as from a built-in's, and the requests a component's read sends count
//! in the pass's request count (`knobas_http::counted`) as a built-in's do.
//! A component built against 1.7.0 or earlier holds nothing.

use knobas_source::Source;
use serde_json::json;

use crate::memory::{Listener, adapter, build, instance_as};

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
