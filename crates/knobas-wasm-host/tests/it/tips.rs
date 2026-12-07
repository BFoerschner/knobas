//! A branch's view at the tip the mirror holds crosses (#2678, spec #2638):
//! the branch a section reads the head of is the one the component's tree
//! ask names (one export serves both), and `views.view-at-tip` reads the
//! view at a given commit without the reads that learn the tip. A component
//! built against 1.7.0 or earlier reads no view so: the trait's defaults.

use knobas_source::{Source, SourceError};
use serde_json::json;

use crate::memory::{Listener, adapter, build, instance_as};

const TOPIC: &str = "quay:harbour/quay-ops@refs/heads/crane-telemetry";

fn code_host(listener: &Listener) -> Box<dyn Source> {
    build(
        &adapter(),
        instance_as("quay", &listener.url, json!({ "code": true }), "tok-2678"),
    )
}

fn record() -> serde_json::Value {
    json!({ "full_name": "harbour/quay-ops", "name": "quay-ops", "default_branch": "main" })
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
