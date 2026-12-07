//! The stored tree's read crosses (#2675, spec #2638): a component built
//! against `knobas:adapter@1.8.0` declares its tree shape in its descriptor
//! and reads a commit's tree through `trees.read-tree`, asking the host which
//! levels knobas already holds through `held-trees`. The host counts the
//! requests the read sends and refuses those past the tree pass's cap. A
//! component built against 1.7.0 or earlier declares no shape and reads no
//! tree: the trait's defaults.

use std::collections::HashMap;
use std::sync::Mutex;

use knobas_source::Source;
use knobas_source::SourceError;
use knobas_source::tree::{HeldTrees, TREE_CAP};
use serde_json::json;

use crate::memory::{Listener, adapter, build, instance_as};

const REPO: &str = "quay:harbour/quay-ops";

/// What the store holds, as the tree pass hands it to a read, and what the
/// read asked of it.
#[derive(Default)]
struct Held {
    totals: HashMap<String, u64>,
    estimate: Option<u64>,
    asked: Mutex<Vec<String>>,
}

impl HeldTrees for Held {
    fn held(&self, sha: &str) -> Option<u64> {
        self.asked.lock().unwrap().push(sha.to_owned());
        self.totals.get(sha).copied()
    }

    fn estimate(&self) -> Option<u64> {
        self.estimate
    }
}

/// The fixture's code host on `listener`, with `tree` its `"tree"` knobs.
fn code_host(listener: &Listener, tree: serde_json::Value) -> Box<dyn Source> {
    build(
        &adapter(),
        instance_as(
            "quay",
            &listener.url,
            json!({ "code": true, "tree": tree, "rate_per_sec": 1000, "rate_burst": 1000 }),
            "tok-2675",
        ),
    )
}

/// A component may put the source's secret in a tree read's error (one
/// handed the credential can): the error comes back without it, as every
/// other call's does, since its text reaches the log and the health line.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_tree_read_s_error_comes_back_without_the_secret() {
    let listener = Listener::start().await;
    let source = code_host(&listener, json!({}));
    let error = source
        .read_tree(REPO, "tok-2675", &Held::default(), TREE_CAP)
        .await
        .expect_err("no such commit");
    assert!(
        matches!(&error, SourceError::Protocol { status: Some(404), message }
            if message.contains("has no commit [redacted]") && !message.contains("tok-2675")),
        "{error:?}"
    );
}
