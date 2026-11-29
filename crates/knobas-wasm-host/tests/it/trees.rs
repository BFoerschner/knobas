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
use knobas_source::tree::{HeldTrees, REQUESTS_PER_RUN, TREE_CAP, TreeLevel, TreeRead};
use knobas_wasm_host::{WasmAdapter, load_fixture};
use serde_json::json;

use crate::memory::{Listener, adapter, build, instance_as};

const REPO: &str = "quay:harbour/quay-ops";
const MAIN_SHA: &str = "4f1c2a9e0b7d3c5a8e6f1b2d4c7a9e0f3b5d8c1a";
const TOPIC_SHA: &str = "9b3e7d1f5a2c8e4b6d0f3a7c1e5b9d2f4a8c6e0b";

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

/// `(root, levels)` of a whole read.
fn read(answer: Option<TreeRead>) -> (String, Vec<TreeLevel>, u32) {
    match answer {
        Some(TreeRead::Read {
            root,
            levels,
            requests,
        }) => (root, levels, requests),
        other => panic!("a whole read, got {other:?}"),
    }
}

/// The paths the read asked the listener for its levels.
fn level_gets(listener: &Listener) -> Vec<String> {
    listener
        .asked()
        .into_iter()
        .filter(|path| path.starts_with("/trees/") && path != "/trees/extra")
        .collect()
}

/// The descriptor's tree shape is what `tree_shape` answers, as the tree
/// pass plans from it: Gitea's grammar, the fixture's payload keys.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_descriptor_s_tree_shape_is_what_the_source_answers() {
    let listener = Listener::start().await;
    let source = code_host(&listener, json!({}));
    let shape = source
        .tree_shape()
        .expect("the fixture declares a tree shape");
    assert_eq!(shape.repository, "repo");
    assert_eq!(shape.default_branch, ["default_branch"]);
    assert_eq!(shape.branch, "branch");
    assert_eq!(shape.branch_name, ["name"]);
    assert_eq!(shape.branch_commit, ["head_sha"]);
    let pull = shape.pull.as_ref().expect("a pull request kind");
    assert_eq!(
        (pull.kind, pull.head, pull.state, pull.open),
        ("pr", &["head"][..], &["state"][..], "open")
    );
    assert_eq!(
        source.descriptor().tree_shape,
        Some(shape.declared()),
        "the descriptor's key is the method's answer"
    );
}

/// A commit's whole tree crosses through the `Source` object: the root and
/// every level, a file's mode, size and sha, a folder by its level's sha;
/// each level read is one request, which the host counted.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_commit_s_tree_crosses_level_by_level_counted_by_the_host() {
    let listener = Listener::start().await;
    let source = code_host(&listener, json!({}));
    let held = Held::default();
    let (root, levels, requests) = read(
        source
            .read_tree(REPO, MAIN_SHA, &held, TREE_CAP)
            .await
            .expect("the read crosses"),
    );
    assert_eq!(levels.len(), 2, "the top and docs/: {levels:?}");
    let top = levels
        .iter()
        .find(|l| l.sha == root)
        .expect("the root's level");
    let names: Vec<(&str, u32)> = top
        .entries
        .iter()
        .map(|e| (e.name.as_str(), e.mode))
        .collect();
    assert_eq!(names, [("README.md", 0o100_644), ("docs", 0o040_000)]);
    let docs = &top.entries[1];
    let below = levels
        .iter()
        .find(|l| l.sha == docs.sha)
        .expect("docs/ is read");
    let files: Vec<(&str, u64)> = below
        .entries
        .iter()
        .map(|e| (e.name.as_str(), e.size))
        .collect();
    assert_eq!(
        files,
        [("berth-manual.pdf", 672), ("crane-4.png", 255)],
        "the real assets' lengths"
    );
    assert!(below.entries.iter().all(|e| e.sha.len() == 40));
    assert_eq!(level_gets(&listener).len(), 2);
    assert_eq!(requests, 2, "the host's count of what was sent");
    assert_eq!(
        held.asked.lock().unwrap().len(),
        2,
        "held-trees was asked of each level before it was read"
    );
}

/// A level knobas already holds is not read again: the topic branch shares
/// `docs/` with `main`, so with `main`'s levels held only the topic's new
/// top and `telemetry/` are read; with its root held, nothing is.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_tree_knobas_already_holds_is_not_read_again() {
    let listener = Listener::start().await;
    let source = code_host(&listener, json!({}));
    let (main_root, main_levels, _) = read(
        source
            .read_tree(REPO, MAIN_SHA, &Held::default(), TREE_CAP)
            .await
            .expect("main reads"),
    );
    let held = Held {
        totals: main_levels
            .iter()
            .map(|level| (level.sha.clone(), level.entries.len() as u64))
            .collect(),
        estimate: Some(5),
        asked: Mutex::default(),
    };
    let before = level_gets(&listener).len();
    let (topic_root, topic_levels, requests) = read(
        source
            .read_tree(REPO, TOPIC_SHA, &held, TREE_CAP)
            .await
            .expect("the topic reads"),
    );
    assert_ne!(topic_root, main_root);
    let docs = main_levels
        .iter()
        .find(|l| l.sha != main_root)
        .expect("main's docs/");
    assert!(
        topic_levels.iter().all(|l| l.sha != docs.sha),
        "docs/ is held, so it is neither read nor answered"
    );
    assert_eq!(topic_levels.len(), 2, "the new top and telemetry/");
    assert_eq!(level_gets(&listener).len() - before, 2);
    assert_eq!(requests, 2);

    let all_held = Held {
        totals: HashMap::from([(topic_root.clone(), 9)]),
        ..Held::default()
    };
    let before = level_gets(&listener).len();
    let (root, levels, requests) = read(
        source
            .read_tree(REPO, TOPIC_SHA, &all_held, TREE_CAP)
            .await
            .expect("a held tree reads"),
    );
    assert_eq!((root, levels.len(), requests), (topic_root, 0, 0));
    assert_eq!(level_gets(&listener).len(), before, "nothing was read");
}

/// A tree of more entries than the cap is too large with its count, read no
/// further.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_tree_past_the_cap_is_too_large() {
    let listener = Listener::start().await;
    let source = code_host(&listener, json!({ "wide_files": TREE_CAP }));
    let answer = source
        .read_tree(REPO, MAIN_SHA, &Held::default(), TREE_CAP)
        .await
        .expect("the read crosses");
    assert_eq!(
        answer,
        Some(TreeRead::TooLarge {
            // README.md, docs/ and its two files, wide/ and its files.
            entries: TREE_CAP + 5,
            requests: 0
        })
    );
    assert!(level_gets(&listener).is_empty());
}

/// A read that asks to send more than the tree pass's request cap has the
/// rest refused before they leave, and fails naming the cap: the listener
/// is asked the cap's number of times and no more.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_read_past_the_request_cap_is_refused_and_fails() {
    let listener = Listener::start().await;
    let source = code_host(&listener, json!({ "extra_gets": REQUESTS_PER_RUN + 5 }));
    let error = source
        .read_tree(REPO, MAIN_SHA, &Held::default(), TREE_CAP)
        .await
        .expect_err("a read past the cap fails");
    assert!(
        matches!(&error, SourceError::Protocol { status: Some(429), message }
            if message.contains(&format!("the {REQUESTS_PER_RUN} requests one tree read may"))),
        "{error:?}"
    );
    let sent = listener.times("/trees/extra");
    assert_eq!(sent, REQUESTS_PER_RUN as usize, "the rest never left");
}

/// A commit the repository does not have is the read's protocol error, as
/// Gitea's 404 is: the tree pass skips that branch.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_commit_the_repository_does_not_have_fails_that_read() {
    let listener = Listener::start().await;
    let source = code_host(&listener, json!({}));
    let error = source
        .read_tree(REPO, &"0".repeat(40), &Held::default(), TREE_CAP)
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

/// A component built against any frozen world declares no tree shape (the
/// host drops the key the fixture writes in every build) and exports no
/// tree read: it loads and gets the defaults.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn older_components_load_and_store_no_tree() {
    for path in [
        knobas_wasm_host::fixture_component_v1_0(),
        knobas_wasm_host::fixture_component_v1_3(),
        knobas_wasm_host::fixture_component_v1_5(),
        knobas_wasm_host::fixture_component_v1_6(),
        knobas_wasm_host::fixture_component_v1_7(),
    ] {
        let old = WasmAdapter::load(&path).expect("an older 1.x loads");
        assert_eq!(old.template().tree_shape, None, "{}", path.display());
        let source = old
            .build(instance_as("quay", "", json!({}), "tok"))
            .expect("it builds");
        assert_eq!(source.descriptor().tree_shape, None, "{}", path.display());
        assert!(source.tree_shape().is_none(), "{}", path.display());
        let answer = source
            .read_tree(REPO, MAIN_SHA, &Held::default(), TREE_CAP)
            .await
            .expect("the default answers");
        assert_eq!(answer, None, "{}", path.display());
    }
    assert!(
        load_fixture().template().tree_shape.is_some(),
        "the 1.8.0 build declares it, so the older ones' are dropped, not missing"
    );
}
