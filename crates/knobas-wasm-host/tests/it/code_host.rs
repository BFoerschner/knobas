//! The fixture fills the code-host role (#2671, spec #2638): a repository,
//! two branches, a pull request and its commits, over the functions that
//! cross today. The role's reads are answered through `view`: the
//! repository's tree, a file, a pull request's diff with a line thread, and a
//! commit's diff. Only the 1.8.0 build claims the role; the corpus is synced
//! when the config says `"code": true`, so every other test's stays as it was.

use knobas_source::contract::{Fault, VecSink, battery};
use knobas_source::instance::SourceInstance;
use knobas_source::role::data::DataCheck;
use knobas_source::{AuthMethod, Source};
use knobas_wasm_host::load_fixture;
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
