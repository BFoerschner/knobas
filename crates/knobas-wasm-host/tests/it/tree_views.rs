//! Drawing from a stored tree crosses (#2676, spec #2638): a component built
//! against `knobas:adapter@1.8.0` names what a section draws from the store
//! (`tree-views.tree-ask`) and draws it from the stored levels
//! (`tree-views.tree-view`), two guest calls with no network and the docs
//! projection's short deadline. Its descriptor says how its trees name their
//! sections by path. A component built against 1.7.0 or earlier draws
//! nothing from the store: the trait's defaults.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use knobas_source::Source;
use knobas_source::tree::{HeldTrees, StoredTree, TREE_CAP, TreeAsk, TreePlace, TreeRead};
use knobas_source::view::{Block, SourceView, TreeSections};
use knobas_wasm_host::WasmAdapter;
use knobas_wasm_host::limits::PROJECTION_DEADLINE;
use serde_json::json;

use crate::memory::{Listener, adapter, build, instance_as};

const REPO: &str = "quay:harbour/quay-ops";
const MAIN: &str = "quay:harbour/quay-ops@refs/heads/main";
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

/// The ask crosses: a repository's tree at its default branch, a branch's at
/// itself, a folder, every file and a file by path; the whole view and a
/// section of no tree draw nothing from the store.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_ask_names_the_branch_and_the_place() {
    let listener = Listener::start().await;
    let source = code_host(&listener, json!({}));
    let ask = |entity: &str, section: Option<&str>| source.tree_ask(entity, section, &record());
    let at = |place| TreeAsk {
        branch: MAIN.to_owned(),
        commit: None,
        place,
    };
    assert_eq!(
        ask(REPO, Some("files")),
        Some(at(TreePlace::Dir(String::new())))
    );
    assert_eq!(
        ask(MAIN, Some("files:docs")),
        Some(at(TreePlace::Dir("docs".into())))
    );
    assert_eq!(ask(REPO, Some("paths")), Some(at(TreePlace::Every)));
    assert_eq!(
        ask(REPO, Some("file:README.md")),
        Some(at(TreePlace::File("README.md".into())))
    );
    assert_eq!(ask(REPO, None), None, "the whole view is the source's");
    assert_eq!(ask("quay:harbour/quay-ops#1", Some("diff")), None);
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

/// A drawing call that tries to send a request has it refused before it
/// leaves, and answers all the same: the listener is never asked.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_drawing_call_that_tries_to_send_a_request_is_refused() {
    let listener = Listener::start().await;
    let source = code_host(&listener, json!({ "send": true }));
    assert!(source.tree_ask(REPO, Some("files"), &record()).is_some());
    let tree = stored(&*source).await;
    assert!(
        source
            .tree_view(REPO, Some("files"), &record(), &tree)
            .is_some()
    );
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(listener.times("/trees/ask"), 0, "{:?}", listener.asked());
    assert_eq!(listener.times("/trees/view"), 0, "{:?}", listener.asked());
}

/// *Go to file* over a stored tree of a hundred thousand entries answers
/// within the call's deadline, every file listed. The time is printed for
/// the PR's record.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn go_to_file_over_a_hundred_thousand_entries_answers_inside_the_deadline() {
    let listener = Listener::start().await;
    // README.md, docs/ and its two files, wide/ and its files.
    let wide = TREE_CAP - 5;
    let source = code_host(&listener, json!({ "wide_files": wide }));
    let tree = stored(&*source).await;
    let entries: usize = tree.levels.values().map(Vec::len).sum();
    assert_eq!(entries as u64, TREE_CAP);
    let started = Instant::now();
    let view: Option<SourceView> = source.tree_view(REPO, Some("paths"), &record(), &tree);
    let took = started.elapsed();
    eprintln!("go to file over {entries} entries: {took:?} (deadline {PROJECTION_DEADLINE:?})");
    let Some(view) = view else {
        panic!("answered inside the deadline, took {took:?}")
    };
    let Block::Tree { entries: files, .. } = &view.sections[0].blocks[0] else {
        panic!("a tree")
    };
    assert_eq!(files.len() as u64, wide + 3);
    assert!(took < PROJECTION_DEADLINE);
}

/// The descriptor says how a deep link names a file's and a folder's
/// section, for the repository's and a branch's tree.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_descriptor_names_the_tree_s_sections_by_path() {
    let listener = Listener::start().await;
    let source = code_host(&listener, json!({}));
    let declared = source.descriptor().tree_sections.expect("declared");
    let sections = TreeSections {
        dir: "files:".to_owned(),
        file: "file:".to_owned(),
    };
    assert_eq!(declared.of("repo"), Some(sections.clone()));
    assert_eq!(declared.of("branch"), Some(sections));
    assert_eq!(declared.of("pr"), None);
}

/// A component built against any frozen world declares no tree sections and
/// exports no drawing call: it loads and draws nothing from the store.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn older_components_load_and_draw_nothing_from_the_store() {
    let listener = Listener::start().await;
    let tree = stored(&*code_host(&listener, json!({}))).await;
    for path in [
        knobas_wasm_host::fixture_component_v1_0(),
        knobas_wasm_host::fixture_component_v1_3(),
        knobas_wasm_host::fixture_component_v1_5(),
        knobas_wasm_host::fixture_component_v1_6(),
        knobas_wasm_host::fixture_component_v1_7(),
    ] {
        let old = WasmAdapter::load(&path).expect("an older 1.x loads");
        assert_eq!(old.template().tree_sections, None, "{}", path.display());
        let source = old
            .build(instance_as("quay", "", json!({}), "tok"))
            .expect("it builds");
        assert_eq!(source.tree_ask(REPO, Some("files"), &record()), None);
        assert_eq!(
            source.tree_view(REPO, Some("files"), &record(), &tree),
            None
        );
    }
}
