//! The fixture fills the code-host role (#2671, spec #2638): a repository,
//! two branches, a pull request and its commits, over the functions that
//! cross today. The role's reads are answered through `view`: the
//! repository's tree, a file, a pull request's diff with a line thread, and a
//! commit's diff. Only the 1.8.0 build claims the role; the corpus is synced
//! when the config says `"code": true`, so every other test's stays as it was.

use knobas_source::contract::{Fault, VecSink, battery};
use knobas_source::diff::DiffChange;
use knobas_source::instance::SourceInstance;
use knobas_source::role::data::DataCheck;
use knobas_source::view::{Block, EntryKind, SourceView};
use knobas_source::{AuthMethod, Source};
use knobas_wasm_host::{WasmAdapter, load_fixture};
use serde_json::json;

const REPO: &str = "quay:harbour/quay-ops";
const PR: &str = "quay:harbour/quay-ops#1";

fn instance(config: serde_json::Value) -> SourceInstance {
    SourceInstance {
        id: "quay".to_owned(),
        kind: "wasm-fixture".to_owned(),
        display_name: "Quay code".to_owned(),
        base_url: "https://code.example".to_owned(),
        auth: Some(AuthMethod::Pat),
        secret: Some("never-crosses".to_owned()),
        account: None,
        config,
    }
}

fn code_host() -> Box<dyn Source> {
    load_fixture()
        .build(instance(json!({ "code": true })))
        .expect("the fixture builds")
}

/// The one block of the one section `view` answered.
fn only_block(view: Option<SourceView>, what: &str) -> Block {
    let view = view.unwrap_or_else(|| panic!("{what} is drawn"));
    assert_eq!(view.sections.len(), 1, "{what}: {view:?}");
    let mut blocks = view.sections.into_iter().next().unwrap().blocks;
    assert_eq!(blocks.len(), 1, "{what}: {blocks:?}");
    blocks.remove(0)
}

#[tokio::test]
async fn the_fixture_claims_the_code_host_and_passes_install_s_role_check() {
    let descriptor = code_host().descriptor();
    let claim = descriptor
        .roles
        .iter()
        .find(|c| c.role == knobas_source::role::CODE_HOST)
        .expect("the 1.8.0 fixture claims the code host");
    let minimum = knobas_source::role::minimum(knobas_source::role::CODE_HOST).unwrap();
    for read in minimum.reads {
        assert!(claim.reads.iter().any(|r| r == read), "{read} is claimed");
    }
    knobas_source::role::check(&descriptor).expect("install's role check passes");
}

#[tokio::test]
async fn the_first_sync_emits_the_code_corpus_and_its_data_check_passes() {
    let source = code_host();
    let mut sink = VecSink(Vec::new());
    source.sync(None, &mut sink).await.expect("the sync runs");
    let code: Vec<(String, String)> = sink
        .0
        .iter()
        .filter(|i| ["repo", "branch", "pr", "commit"].contains(&i.kind.as_str()))
        .map(|i| (i.kind.clone(), i.entity.to_string()))
        .collect();
    let of = |kind: &str| code.iter().filter(|(k, _)| k == kind).count();
    assert_eq!(
        (of("repo"), of("branch"), of("pr"), of("commit")),
        (1, 2, 1, 2),
        "{code:?}"
    );
    assert!(code.iter().any(|(_, id)| id == REPO));
    assert!(code.iter().any(|(_, id)| id == PR));

    let mut check = DataCheck::new(&source.descriptor());
    for item in &sink.0 {
        check.observe(&item.kind, &item.payload);
    }
    let verdict = check
        .finish()
        .into_iter()
        .find(|v| v.role == knobas_source::role::CODE_HOST)
        .expect("the code host is judged");
    assert_eq!(verdict.miss, None);
    assert!(verdict.complete, "every kind was seen: {:?}", verdict.seen);
}

#[tokio::test]
async fn without_the_code_key_the_corpus_is_as_it_was() {
    let source = load_fixture().build(instance(json!({}))).unwrap();
    let mut sink = VecSink(Vec::new());
    assert_eq!(source.sync(None, &mut sink).await.unwrap(), "7");
}

/// `repository_tree` and `file_contents`: the README with its image, the
/// image, and a PDF, walked from the repository's tree.
#[tokio::test]
async fn the_repository_s_tree_holds_a_readme_with_an_image_and_a_pdf() {
    let source = code_host();
    let Block::Tree { entries, .. } = only_block(source.view(REPO, None).await.unwrap(), "repo")
    else {
        panic!("the repository draws its tree")
    };
    let names: Vec<(&str, EntryKind)> = entries.iter().map(|e| (e.name.as_str(), e.kind)).collect();
    assert_eq!(
        names,
        [("docs", EntryKind::Dir), ("README.md", EntryKind::File)]
    );
    let docs = entries[0].section.clone().expect("a folder opens");
    let Block::Tree { entries, .. } =
        only_block(source.view(REPO, Some(&docs)).await.unwrap(), "docs")
    else {
        panic!("the folder draws its tree")
    };
    let docs: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(docs, ["berth-manual.pdf", "crane-4.png"]);
    for entry in &entries {
        let section = entry.section.clone().expect("a file opens");
        let Block::File { binary, text, .. } = only_block(
            source.view(REPO, Some(&section)).await.unwrap(),
            &entry.name,
        ) else {
            panic!("{} draws as a file", entry.name)
        };
        assert!(binary && text.is_empty(), "{} is binary", entry.name);
    }

    let readme = source.view(REPO, Some("file:README.md")).await.unwrap();
    let Block::File { text, binary, .. } = only_block(readme, "README") else {
        panic!("the README draws as a file")
    };
    assert!(!binary);
    assert!(text.contains("](docs/crane-4.png)"), "{text}");
}

/// `pull_request_diff` and `line_threads`: two changed files, a thread on one.
/// `commit_diff`: a commit's own diff.
#[tokio::test]
async fn the_pull_request_s_diff_has_two_files_and_a_line_thread() {
    let source = code_host();
    let view = source.view(PR, None).await.unwrap().expect("the pr draws");
    let diff = view
        .sections
        .iter()
        .find(|s| s.id == "diff")
        .expect("a diff tab");
    assert!(diff.deferred);
    assert_eq!(diff.count, Some(2));
    let Block::Diff { files, .. } =
        only_block(source.view(PR, Some("diff")).await.unwrap(), "diff")
    else {
        panic!("the diff tab draws a diff")
    };
    let changed: Vec<(&str, DiffChange)> =
        files.iter().map(|f| (f.path.as_str(), f.change)).collect();
    assert_eq!(
        changed,
        [
            ("README.md", DiffChange::Modified),
            ("telemetry/crane.toml", DiffChange::Added)
        ]
    );
    assert_eq!(
        files.iter().map(|f| f.threads.len()).sum::<usize>(),
        1,
        "one line thread"
    );

    let mut sink = VecSink(Vec::new());
    source.sync(None, &mut sink).await.unwrap();
    for commit in sink.0.iter().filter(|i| i.kind == "commit") {
        let id = commit.entity.to_string();
        let view = source
            .view(&id, None)
            .await
            .unwrap()
            .expect("a commit draws");
        assert!(
            view.sections
                .iter()
                .flat_map(|s| &s.blocks)
                .any(|b| matches!(b, Block::Diff { files, .. } if !files.is_empty())),
            "{id} draws its diff"
        );
    }
}

#[tokio::test]
async fn the_code_host_fixture_passes_the_contract_battery() {
    let adapter = load_fixture();
    battery(|fault| {
        let fault = match fault {
            Fault::None => "none",
            Fault::Unauthorized => "unauthorized",
            Fault::Unreachable => "unreachable",
        };
        adapter
            .build(instance(json!({ "fault": fault, "code": true })))
            .expect("the fixture builds")
    })
    .await;
}

#[test]
fn the_fixture_built_in_an_older_world_claims_no_code_host() {
    for (path, version) in [
        (knobas_wasm_host::fixture_component_v1_0(), "1.0.0"),
        (knobas_wasm_host::fixture_component_v1_3(), "1.3.0"),
        (knobas_wasm_host::fixture_component_v1_5(), "1.5.0"),
        (knobas_wasm_host::fixture_component_v1_6(), "1.6.0"),
        (knobas_wasm_host::fixture_component_v1_7(), "1.7.0"),
    ] {
        let adapter = WasmAdapter::load(&path).unwrap_or_else(|e| panic!("{version}: {e}"));
        let source = adapter.build(instance(json!({}))).expect("it builds");
        let descriptor = source.descriptor();
        assert!(
            !descriptor
                .roles
                .iter()
                .any(|c| c.role == knobas_source::role::CODE_HOST),
            "{version} claims no code host"
        );
        assert!(
            !descriptor.entity_kinds.iter().any(|k| k.id == "repo"),
            "{version} declares no repository"
        );
        assert!(
            descriptor.clone_from.is_empty(),
            "{version} names nothing to clone from"
        );
    }
}
