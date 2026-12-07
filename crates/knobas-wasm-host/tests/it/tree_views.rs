//! Drawing from a stored tree crosses (#2676, spec #2638): a component built
//! against `knobas:adapter@1.8.0` names what a section draws from the store
//! (`tree-views.tree-ask`) and draws it from the stored levels
//! (`tree-views.tree-view`), two guest calls with no network and the docs
//! projection's short deadline. Its descriptor says how its trees name their
//! sections by path. A component built against 1.7.0 or earlier draws
//! nothing from the store: the trait's defaults.

use std::collections::HashMap;

use knobas_source::Source;
use knobas_source::tree::{HeldTrees, StoredTree, TREE_CAP, TreeRead};
use knobas_source::view::Block;
use serde_json::json;

use crate::memory::{Listener, adapter, build, instance_as};

const REPO: &str = "quay:harbour/quay-ops";
const MAIN_SHA: &str = "4f1c2a9e0b7d3c5a8e6f1b2d4c7a9e0f3b5d8c1a";

/// Holds nothing: every level is read.
struct Nothing;

impl HeldTrees for Nothing {
    fn held(&self, _: &str) -> Option<u64> {
        None
    }

    fn estimate(&self) -> Option<u64> {
        None
    }
}

fn code_host(listener: &Listener, tree: serde_json::Value) -> Box<dyn Source> {
    build(
        &adapter(),
        instance_as(
            "quay",
            &listener.url,
            json!({ "code": true, "tree": tree }),
            "tok-2676",
        ),
    )
}

/// The repository's record, as the mirror holds it.
fn record() -> serde_json::Value {
    json!({ "full_name": "harbour/quay-ops", "name": "quay-ops", "default_branch": "main" })
}

/// `main`'s whole tree at `MAIN_SHA` as the store would hold it, read
/// through the component.
async fn stored(source: &dyn Source) -> StoredTree {
    let Some(TreeRead::Read { root, levels, .. }) = source
        .read_tree(REPO, MAIN_SHA, &Nothing, TREE_CAP)
        .await
        .expect("the read crosses")
    else {
        panic!("a whole read")
    };
    StoredTree {
        commit: MAIN_SHA.to_owned(),
        root,
        levels: levels.into_iter().map(|l| (l.sha, l.entries)).collect(),
        repository_url: None,
        blobs: HashMap::new(),
    }
}

/// Drawn from the stored levels, each section is what the source's own read
/// draws at the same commit: the top, a folder, every file, and a file
/// whose bytes are stored; one whose bytes are not draws nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_section_drawn_from_the_store_is_the_source_s_own_read() {
    let listener = Listener::start().await;
    let source = code_host(&listener, json!({}));
    let mut tree = stored(&*source).await;
    for section in ["files", "files:docs", "paths"] {
        assert_eq!(
            source.tree_view(REPO, Some(section), &record(), &tree),
            source.view(REPO, Some(section)).await.unwrap(),
            "{section}"
        );
    }
    assert_eq!(
        source.tree_view(REPO, Some("file:README.md"), &record(), &tree),
        None,
        "its bytes are not stored"
    );
    let read = source.view(REPO, Some("file:README.md")).await.unwrap();
    let Some(Block::File { text, .. }) = read.as_ref().map(|v| v.sections[0].blocks[0].clone())
    else {
        panic!("the README is a file")
    };
    let readme = tree
        .dir("")
        .unwrap()
        .iter()
        .find(|i| i.name == "README.md")
        .unwrap()
        .sha
        .clone();
    tree.blobs.insert(readme, text.into_bytes());
    assert_eq!(
        source.tree_view(REPO, Some("file:README.md"), &record(), &tree),
        read,
    );
    assert_eq!(
        source.tree_view(REPO, Some("files:nowhere"), &record(), &tree),
        None,
        "a place the levels do not hold"
    );
}
