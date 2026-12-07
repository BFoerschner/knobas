//! What the token may write outside a view (#2054, spec #1192 story 10):
//! `Source::refused_writes` answered from the empty-bodied probes a view
//! sends (#2030, `crate::grants`).

use knobas_source::Source;
use knobas_source::grants::{RefusedWrite, WriteAsk};
use knobas_source_gitea::keys;
use wiremock::MockServer;

use crate::support::{TOKEN, instance, write_probe};

const REPO: &str = "/api/v1/repos/tidewater/payout-service";

const SCOPE_ISSUE: &str = "token does not have at least one of required scope(s), \
                           required=[write:issue], token scope=read:issue,read:repository";
const SCOPE_REPOSITORY: &str = "token does not have at least one of required scope(s), \
                                required=[write:repository], token scope=read:repository";

fn source(server: &MockServer) -> Box<dyn Source> {
    knobas_source_gitea::build(instance(server.uri(), TOKEN, serde_json::json!({})))
        .expect("the adapter builds")
}

fn ask(entity: String, op: &str) -> WriteAsk {
    WriteAsk {
        entity,
        op: op.to_owned(),
        field: None,
    }
}

fn id(key: String) -> String {
    format!("gitea:{key}")
}

fn issue() -> String {
    id(keys::issue_key("tidewater", "payout-service", 7))
}

fn pull() -> String {
    id(keys::pr_key("tidewater", "payout-service", 142))
}

fn repository() -> String {
    id(keys::repo_key("tidewater", "payout-service"))
}

/// The writes a shell surface draws for a Gitea ticket and pull request.
fn asks() -> Vec<WriteAsk> {
    vec![
        ask(issue(), "comment"),
        ask(issue(), "transition"),
        ask(repository(), "create_ticket"),
        ask(pull(), "comment"),
        ask(pull(), "approve"),
        ask(pull(), "merge_pull_request"),
    ]
}

async fn posts(server: &MockServer) -> Vec<String> {
    server
        .received_requests()
        .await
        .unwrap()
        .into_iter()
        .filter(|r| r.method == wiremock::http::Method::POST)
        .map(|r| r.url.path().to_owned())
        .collect()
}

/// A token minted with read scopes only is refused each write it is asked
/// about, naming the scope the write's route needs, in the order asked.
#[tokio::test]
async fn a_read_only_token_is_refused_each_write_saying_which_scope() {
    let server = MockServer::builder().start().await;
    write_probe(&server, format!("{REPO}/issues"), 403, SCOPE_ISSUE).await;
    write_probe(&server, format!("{REPO}/branches"), 403, SCOPE_REPOSITORY).await;

    let refused = source(&server).refused_writes(&asks()).await.unwrap();

    let issue_scope = "This token cannot write: it lacks the write:issue scope";
    let repository_scope = "This token cannot write: it lacks the write:repository scope";
    let want = |entity: String, op: &str, reason: &str| RefusedWrite {
        entity,
        op: op.to_owned(),
        field: None,
        reason: reason.to_owned(),
    };
    assert_eq!(
        refused,
        [
            want(issue(), "comment", issue_scope),
            want(issue(), "transition", issue_scope),
            want(repository(), "create_ticket", issue_scope),
            want(pull(), "comment", issue_scope),
            want(pull(), "approve", repository_scope),
            want(pull(), "merge_pull_request", repository_scope),
        ]
    );
    let mut sent = posts(&server).await;
    sent.sort();
    assert_eq!(
        sent,
        [format!("{REPO}/branches"), format!("{REPO}/issues")],
        "one probe per category for the repository, however many asks"
    );
}

/// **A probe that meets anything but the measured answers is no verdict,
/// and no verdict is an error, never "taken"** (#2306): the app keeps a
/// grants answer and asks it again behind, so a failure answered as taken
/// would be kept, or replace a kept refusal. A 5xx, a 502 and a 401 each
/// fail the call.
#[tokio::test]
async fn a_probe_without_a_verdict_fails_the_ask() {
    for (status, message) in [
        (500, "internal error"),
        (502, "bad gateway"),
        (401, "token is required"),
    ] {
        let server = MockServer::builder().start().await;
        write_probe(&server, format!("{REPO}/issues"), status, message).await;
        let answer = source(&server)
            .refused_writes(&[ask(issue(), "comment")])
            .await;
        assert!(answer.is_err(), "{status}: {answer:?}");
    }
}
