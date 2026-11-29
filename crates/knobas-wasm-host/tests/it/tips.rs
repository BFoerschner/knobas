//! A branch's view at the tip the mirror holds crosses (#2678, spec #2638):
//! the branch a section reads the head of is the one the component's tree
//! ask names (one export serves both), and `views.view-at-tip` reads the
//! view at a given commit without the reads that learn the tip. A component
//! built against 1.7.0 or earlier reads no view so: the trait's defaults.

use knobas_source::view::{Block, SourceView};
use knobas_source::{Source, SourceError};
use knobas_wasm_host::WasmAdapter;
use serde_json::json;

use crate::memory::{Listener, adapter, build, instance_as};

const REPO: &str = "quay:harbour/quay-ops";
const MAIN: &str = "quay:harbour/quay-ops@refs/heads/main";
const TOPIC: &str = "quay:harbour/quay-ops@refs/heads/crane-telemetry";
const MAIN_SHA: &str = "4f1c2a9e0b7d3c5a8e6f1b2d4c7a9e0f3b5d8c1a";
const TOPIC_SHA: &str = "9b3e7d1f5a2c8e4b6d0f3a7c1e5b9d2f4a8c6e0b";
/// The commit `crane-telemetry` moves to, which no sync emits.
const MOVED_SHA: &str = "c7d2e4f6a8b0c1d3e5f7a9b2c4d6e8f0a1b3c5d7";

fn code_host(listener: &Listener) -> Box<dyn Source> {
    build(
        &adapter(),
        instance_as("quay", &listener.url, json!({ "code": true }), "tok-2678"),
    )
}

fn record() -> serde_json::Value {
    json!({ "full_name": "harbour/quay-ops", "name": "quay-ops", "default_branch": "main" })
}

/// The names in a view's one tree block.
fn names(view: Option<SourceView>) -> Vec<String> {
    match view.map(|v| v.sections[0].blocks[0].clone()) {
        Some(Block::Tree { entries, .. }) => entries.into_iter().map(|e| e.name).collect(),
        other => panic!("a tree, got {other:?}"),
    }
}

/// The branch whose head a section reads is the tree ask's: a repository's
/// default branch, a branch itself, for a folder or a file by its path;
/// none for the whole view or a section that is no tree's.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_tip_branch_is_the_branch_the_tree_ask_names() {
    let listener = Listener::start().await;
    let source = code_host(&listener);
    let tip = |entity: &str, section: Option<&str>| source.tip_branch(entity, section, &record());
    assert_eq!(tip(REPO, Some("files")).as_deref(), Some(MAIN));
    assert_eq!(tip(REPO, Some("file:README.md")).as_deref(), Some(MAIN));
    assert_eq!(tip(TOPIC, Some("files:telemetry")).as_deref(), Some(TOPIC));
    assert_eq!(tip(REPO, None), None);
    assert_eq!(tip("quay:harbour/quay-ops#1", Some("diff")), None);
}

/// The view at a tip is the tree that commit holds, as the source's own
/// read draws the branch standing there; the tip it was asked at reached
/// the instance. A branch moved to a commit no sync emitted yet is read at
/// that commit. A tip that is no commit of the repository is the source's
/// error.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_view_is_read_at_the_tip_it_is_given() {
    let listener = Listener::start().await;
    let source = code_host(&listener);
    assert_eq!(
        source
            .view_at_tip(REPO, Some("files"), &record(), MAIN_SHA)
            .await
            .expect("the read crosses"),
        source.view(REPO, Some("files")).await.unwrap(),
        "main at its head is main's own read"
    );
    assert_eq!(listener.times(&format!("/tips/{MAIN_SHA}")), 1);

    let at_topic = source
        .view_at_tip(TOPIC, Some("files:telemetry"), &record(), TOPIC_SHA)
        .await
        .unwrap();
    assert_eq!(names(at_topic), ["crane.toml"]);
    let moved = source
        .view_at_tip(TOPIC, Some("files:telemetry"), &record(), MOVED_SHA)
        .await
        .unwrap();
    assert_eq!(names(moved), ["crane.toml", "hoist.toml"]);

    let error = source
        .view_at_tip(TOPIC, Some("files"), &record(), &"0".repeat(40))
        .await
        .expect_err("no such commit");
    assert!(
        matches!(
            error,
            SourceError::Protocol {
                status: Some(404),
                ..
            }
        ),
        "{error:?}"
    );
}

/// A component may put the source's secret in the view's error (one handed
/// the credential can): the error comes back without it, as every other
/// call's does, since its text reaches the log and the health line.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_view_at_a_tip_s_error_comes_back_without_the_secret() {
    let listener = Listener::start().await;
    let source = code_host(&listener);
    let error = source
        .view_at_tip(TOPIC, Some("files"), &record(), "tok-2678")
        .await
        .expect_err("no such commit");
    assert!(
        matches!(&error, SourceError::Protocol { status: Some(404), message }
            if message.contains("has no commit [redacted]") && !message.contains("tok-2678")),
        "{error:?}"
    );
}

/// A component built against any frozen world names no tip branch and
/// reads no view at a tip: it loads and gets the defaults.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn older_components_load_and_read_no_view_at_a_tip() {
    for path in [
        knobas_wasm_host::fixture_component_v1_0(),
        knobas_wasm_host::fixture_component_v1_3(),
        knobas_wasm_host::fixture_component_v1_5(),
        knobas_wasm_host::fixture_component_v1_6(),
        knobas_wasm_host::fixture_component_v1_7(),
    ] {
        let old = WasmAdapter::load(&path).expect("an older 1.x loads");
        let source = old
            .build(instance_as("quay", "", json!({}), "tok"))
            .expect("it builds");
        assert_eq!(source.tip_branch(REPO, Some("files"), &record()), None);
        let answer = source
            .view_at_tip(REPO, Some("files"), &record(), MAIN_SHA)
            .await
            .expect("the default answers");
        assert_eq!(answer, None, "{}", path.display());
    }
}
