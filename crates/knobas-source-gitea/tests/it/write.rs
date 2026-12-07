//! M2's Gitea write-back set against the docker-free fake (issue #43).
//!
//! Stream B's contract source is the **real** pinned container (interfaces
//! §4.2) and `tests/live_gitea.rs` certifies these same four ops against it;
//! **on disagreement the fake is wrong.** This file exists because `just check`
//! and CI must stay docker-free (roadmap §3), and because a fake is the only
//! place a *refusal* can be provoked on demand.
//!
//! Every test here asserts **what the far end received** -- the method, the
//! path and the fields Gitea requires in the body -- read back off the mock
//! server's own record of the request. Not what the adapter built: a test that
//! only checked the path would pass for a comment with no text in it, which is
//! a 201 from a lenient server and a lost reply from a real one.
//!
//! A separate file rather than a growth of `support::Fake`: that fake mounts
//! `GET`s and a catch-all 401 for everything else, and the read suites rely on
//! that shape. Writes want a server that records bodies.

use knobas_source::{Source, SourceError, WriteOp};
use serde_json::{Value, json};
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use crate::support::{TOKEN, instance};

/// A Gitea that accepts the four writes and records what it was sent.
///
/// Mounted per test rather than shared, so `received_requests` is this test's
/// requests and nothing else.
async fn accepting() -> MockServer {
    let server = MockServer::builder().start().await;
    let token = format!("token {TOKEN}");
    let authed = |m: wiremock::MockBuilder| m.and(header("Authorization", token.as_str()));

    // Gitea's real answers: 201 for the three creates, 200 for a review.
    authed(
        Mock::given(method("POST")).and(path("/api/v1/repos/tidewater/payout-service/branches")),
    )
    .respond_with(ResponseTemplate::new(201).set_body_json(json!({ "name": "feature/x" })))
    .mount(&server)
    .await;
    authed(Mock::given(method("POST")).and(path("/api/v1/repos/tidewater/payout-service/pulls")))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({ "number": 145 })))
        .mount(&server)
        .await;
    authed(Mock::given(method("POST")).and(path(
        "/api/v1/repos/tidewater/payout-service/issues/142/comments",
    )))
    .respond_with(ResponseTemplate::new(201).set_body_json(json!({ "id": 9001 })))
    .mount(&server)
    .await;
    authed(Mock::given(method("POST")).and(path(
        "/api/v1/repos/tidewater/payout-service/pulls/142/reviews",
    )))
    .respond_with(
        ResponseTemplate::new(200).set_body_json(json!({ "id": 55, "state": "APPROVED" })),
    )
    .mount(&server)
    .await;
    // An edit (#706): Gitea answers 201 with the pull request, as measured.
    authed(
        Mock::given(method("PATCH")).and(path("/api/v1/repos/tidewater/payout-service/pulls/142")),
    )
    .respond_with(ResponseTemplate::new(201).set_body_json(json!({ "number": 142 })))
    .mount(&server)
    .await;
    server
}

/// A Gitea that refuses everything with `status` and its own error envelope.
async fn refusing(status: u16, message: &str) -> MockServer {
    let server = MockServer::builder().start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(status).set_body_json(json!({
            "message": message,
            "url": "https://gitea.example/api/swagger"
        })))
        .mount(&server)
        .await;
    server
}

fn source(server: &MockServer) -> Box<dyn Source> {
    knobas_source_gitea::build(instance(server.uri(), TOKEN, json!({})))
        .expect("the adapter builds")
}

/// The one request the fake was sent, as `(method, path, body)`.
async fn only_request(server: &MockServer) -> (String, String, Value) {
    let received = server
        .received_requests()
        .await
        .expect("the mock server records requests");
    assert_eq!(
        received.len(),
        1,
        "one write is one request: {:?}",
        received.iter().map(|r| r.url.path()).collect::<Vec<_>>()
    );
    let r = &received[0];
    (
        r.method.to_string(),
        r.url.path().to_owned(),
        serde_json::from_slice(&r.body).unwrap_or(Value::Null),
    )
}

/// The receipt names the pull request Gitea opened by its **key** (#1949),
/// the local part of its entity id, so the app takes `gitea:<key>` as this
/// write's pull request rather than whichever one is open on the head.
#[tokio::test]
async fn a_pull_request_opened_is_named_by_its_key() {
    let server = accepting().await;
    let receipt = source(&server)
        .write(WriteOp::CreatePullRequest {
            entity: "gitea:tidewater/payout-service".to_owned(),
            title: "SEPA retry with exponential backoff".to_owned(),
            body: "Retries transient PSP errors.".to_owned(),
            head: "feature/PAY-231-sepa-retry".to_owned(),
            base: "main".to_owned(),
        })
        .await
        .expect("a declared op is performed");
    assert_eq!(
        receipt.remote_id.as_deref(),
        Some("tidewater/payout-service#145")
    );
}

/// Story 8: an approval is an approval, not a draft.
///
/// `event: "APPROVED"` is the whole difference: `POST .../reviews` with no
/// event files a `PENDING` review, which nobody is notified of and which
/// unblocks nobody -- a write that looks successful and does nothing.
#[tokio::test]
async fn an_approval_says_approved_rather_than_filing_a_pending_review() {
    let server = accepting().await;
    source(&server)
        .write(WriteOp::Approve {
            entity: "gitea:tidewater/payout-service#142".to_owned(),
            body: "looks right".to_owned(),
        })
        .await
        .expect("a declared op is performed");

    let (verb, path, body) = only_request(&server).await;
    assert_eq!(verb, "POST");
    assert_eq!(
        path,
        "/api/v1/repos/tidewater/payout-service/pulls/142/reviews"
    );
    assert_eq!(body, json!({ "event": "APPROVED", "body": "looks right" }));
}

/// ADR-0004 on the write path: **the status reaches the queue**, which is what
/// its retry decision rests on -- a refusal read as a blip is retried every
/// five seconds forever, and a blip read as a refusal throws away the user's
/// edit. The rule itself lives in `knobas_sync::write_queue::retryable` and is
/// pinned there; what this asserts is that the status it reads survives the
/// write path at all.
///
/// The message carries Gitea's own sentence and **not** the `url` beside it in
/// the envelope, which is a link to its API docs and of no use to anyone
/// reading a failed write.
#[tokio::test]
async fn a_refusal_and_a_blip_arrive_as_different_faults() {
    for (status, message) in [
        (409, "branch already exists"),
        (404, "the base branch does not exist"),
        // Gitea's refusal of a branch on a mirror (#722): a refusal of the
        // write, not of the token, so it carries its sentence like the rest.
        (403, "Git Repository is a mirror."),
        (503, "gitea is restarting"),
    ] {
        let server = refusing(status, message).await;
        let error = source(&server)
            .write(WriteOp::CreateBranch {
                entity: "gitea:tidewater/payout-service".to_owned(),
                name: "feature/x".to_owned(),
                from_ref: "main".to_owned(),
            })
            .await
            .expect_err("the server refused");

        assert_eq!(error.status(), Some(status), "{status}: {error:?}");
        match (status, &error) {
            (_, SourceError::Protocol { message: m, .. }) => {
                assert!(m.contains(message), "{status}: {m}");
                assert!(
                    !m.contains("swagger"),
                    "the API-doc link must not reach the message: {m}"
                );
            }
            _ => panic!("{status} arrived as {error:?}"),
        }
    }
}

/// #1122: a write Gitea would do again if it arrived twice -- a comment, an
/// approval, a review -- is sent once even on a busy answer, since a POST
/// that failed may still have landed. A branch create keeps the transport's
/// retries: Gitea refuses a second one with 409, so a resend cannot double it.
#[tokio::test]
async fn a_write_gitea_would_repeat_is_sent_once_and_a_guarded_one_is_retried() {
    let pr = || "gitea:tidewater/payout-service#142".to_owned();
    let once = [
        WriteOp::Comment {
            entity: pr(),
            body: "bounded".to_owned(),
        },
        WriteOp::Approve {
            entity: pr(),
            body: String::new(),
        },
        WriteOp::SubmitReview {
            entity: pr(),
            verdict: knobas_source::ReviewVerdict::Comment,
            body: "why 30 s?".to_owned(),
            comments: vec![],
        },
    ];
    for op in once {
        let server = refusing(503, "gitea is restarting").await;
        let label = format!("{op:?}");
        source(&server).write(op).await.expect_err("503");
        let sent = server.received_requests().await.unwrap().len();
        assert_eq!(sent, 1, "{label}");
    }

    let server = refusing(503, "gitea is restarting").await;
    source(&server)
        .write(WriteOp::CreateBranch {
            entity: "gitea:tidewater/payout-service".to_owned(),
            name: "feature/x".to_owned(),
            from_ref: "main".to_owned(),
        })
        .await
        .expect_err("503");
    assert_eq!(
        server.received_requests().await.unwrap().len(),
        knobas_http::MAX_ATTEMPTS as usize
    );
}

/// A 403 is two different answers on Gitea (#722), told apart by its body
/// alone (measured on 1.27.3, 2026-10-13): a token lacking the scope a write
/// needs is the credential's fault, and waits for a new one as `Unauthorized`;
/// every other 403 refuses *this write* -- a mirror, a protected branch, the
/// default branch -- and arrives as a refusal carrying Gitea's sentence, so
/// the queue records why instead of asking for a token that is fine. A bad
/// token is a 401 on Gitea, never a 403.
#[tokio::test]
async fn a_403_refusing_the_write_and_a_403_refusing_the_token_are_different_faults() {
    let write = || WriteOp::CreateBranch {
        entity: "gitea:tidewater/payout-service".to_owned(),
        name: "feature/x".to_owned(),
        from_ref: "main".to_owned(),
    };

    for sentence in [
        "Git Repository is a mirror.",
        "branch protected",
        "can not delete default or pull request target branch",
    ] {
        let server = refusing(403, sentence).await;
        let error = source(&server).write(write()).await.unwrap_err();
        assert!(
            matches!(&error, SourceError::Protocol { status: Some(403), message }
                     if message.contains(sentence) && !message.contains("swagger")),
            "{sentence}: {error:?}"
        );
    }

    let server = refusing(
        403,
        "token does not have at least one of required scope(s), required=[write:repository], \
         token scope=read:repository,read:user",
    )
    .await;
    let error = source(&server).write(write()).await.unwrap_err();
    assert!(
        matches!(error, SourceError::Unauthorized { status: Some(403) }),
        "{error:?}"
    );

    // A 403 that is not Gitea's envelope at all -- a proxy's page -- is not
    // read as a refusal: what it refuses is unknown, and the token is the
    // conservative guess.
    let server = MockServer::builder().start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(403).set_body_string("<html>Forbidden</html>"))
        .mount(&server)
        .await;
    let error = source(&server).write(write()).await.unwrap_err();
    assert!(
        matches!(error, SourceError::Unauthorized { status: Some(403) }),
        "{error:?}"
    );
}

/// The merge, as the queue's flush makes it.
async fn merge_142(server: &MockServer) -> Result<(), SourceError> {
    source(server)
        .write(WriteOp::MergePullRequest {
            entity: "gitea:tidewater/payout-service#142".to_owned(),
            style: knobas_source::MergeStyle::Merge,
            delete_branch: false,
            message: None,
        })
        .await
        .map(|_| ())
}

/// Answer the merge POST with Gitea's 405 envelope saying `message`, at most
/// `times` times where given.
async fn merge_refused(server: &MockServer, message: &str, times: Option<u64>) {
    let mock = Mock::given(method("POST"))
        .and(path(
            "/api/v1/repos/tidewater/payout-service/pulls/142/merge",
        ))
        .respond_with(ResponseTemplate::new(405).set_body_json(json!({
            "message": message,
            "url": "https://gitea.example/api/swagger"
        })));
    match times {
        Some(n) => mock.up_to_n_times(n).with_priority(1).mount(server).await,
        None => mock.mount(server).await,
    }
}

/// Issue #721: Gitea answers a merge **405** *"Please try again later"* while
/// it is still working out whether the pull request can merge -- for a second
/// or two after it was opened or its head moved, even after it has already
/// answered `mergeable: true` (measured live: 3 merges in 5 sent at once). So
/// that answer is tried again, and the merge lands once Gitea has looked.
#[tokio::test]
async fn a_merge_gitea_is_still_checking_is_tried_again_until_it_lands() {
    let server = MockServer::builder().start().await;
    merge_refused(&server, "Please try again later", Some(2)).await;
    Mock::given(method("POST"))
        .and(path(
            "/api/v1/repos/tidewater/payout-service/pulls/142/merge",
        ))
        .respond_with(ResponseTemplate::new(200))
        .with_priority(2)
        .mount(&server)
        .await;

    merge_142(&server)
        .await
        .expect("the merge lands once Gitea has checked");
    assert_eq!(server.received_requests().await.unwrap().len(), 3);
}

/// A Gitea holding `tidewater/payout-service` (default branch `main`) and one
/// branch `name`, protected or not, that answers a delete with Gitea's 204.
async fn holding_branch(name: &str, protected: bool) -> MockServer {
    let server = MockServer::builder().start().await;
    let token = format!("token {TOKEN}");
    Mock::given(method("GET"))
        .and(path("/api/v1/repos/tidewater/payout-service"))
        .and(header("Authorization", token.as_str()))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": 7,
            "full_name": "tidewater/payout-service",
            "name": "payout-service",
            "owner": { "login": "tidewater" },
            "default_branch": "main"
        })))
        .mount(&server)
        .await;
    let escaped = name.replace('/', "%2F");
    Mock::given(method("GET"))
        .and(path(format!(
            "/api/v1/repos/tidewater/payout-service/branches/{escaped}"
        )))
        .and(header("Authorization", token.as_str()))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "name": name,
            "protected": protected,
            "commit": { "id": "c90d11aa" }
        })))
        .mount(&server)
        .await;
    Mock::given(method("DELETE"))
        .and(header("Authorization", token.as_str()))
        .respond_with(ResponseTemplate::new(204))
        .mount(&server)
        .await;
    server
}

/// The requests that were not reads.
async fn writes_received(server: &MockServer) -> Vec<(String, String)> {
    server
        .received_requests()
        .await
        .expect("the mock server records requests")
        .iter()
        .filter(|r| r.method.as_str() != "GET")
        .map(|r| (r.method.to_string(), r.url.path().to_owned()))
        .collect()
}

/// The default branch is refused by name before anything is deleted: Gitea
/// answers that one 403, which the shared fault mapping reads as a dead
/// credential, so the adapter says why itself.
#[tokio::test]
async fn the_default_branch_is_refused_before_a_delete() {
    let server = holding_branch("main", false).await;
    let error = source(&server)
        .write(WriteOp::DeleteBranch {
            entity: "gitea:tidewater/payout-service@refs/heads/main".to_owned(),
        })
        .await
        .expect_err("the default branch is not deleted");
    assert!(
        matches!(&error, SourceError::Protocol { status: None, message } if message.contains("default branch")),
        "{error:?}"
    );
    assert!(writes_received(&server).await.is_empty());
}

/// A protected branch is refused by name before anything is deleted.
#[tokio::test]
async fn a_protected_branch_is_refused_before_a_delete() {
    let server = holding_branch("release/2026.08", true).await;
    let error = source(&server)
        .write(WriteOp::DeleteBranch {
            entity: "gitea:tidewater/payout-service@refs/heads/release/2026.08".to_owned(),
        })
        .await
        .expect_err("a protected branch is not deleted");
    assert!(
        matches!(&error, SourceError::Protocol { status: None, message } if message.contains("protected")),
        "{error:?}"
    );
    assert!(writes_received(&server).await.is_empty());
}

/// A repository whose record names no default branch is not guessed at: the
/// delete is refused rather than taking `main` on trust, which on a `master`
/// repository would let the real default go.
#[tokio::test]
async fn a_delete_where_gitea_names_no_default_branch_is_refused() {
    let server = MockServer::builder().start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/repos/tidewater/payout-service"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "full_name": "tidewater/payout-service", "default_branch": ""
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path(
            "/api/v1/repos/tidewater/payout-service/branches/master",
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "name": "master", "protected": false
        })))
        .mount(&server)
        .await;
    Mock::given(method("DELETE"))
        .respond_with(ResponseTemplate::new(204))
        .mount(&server)
        .await;
    let error = source(&server)
        .write(WriteOp::DeleteBranch {
            entity: "gitea:tidewater/payout-service@refs/heads/master".to_owned(),
        })
        .await
        .expect_err("no default branch named, no delete");
    assert!(
        matches!(&error, SourceError::Protocol { status: None, message } if message.contains("default branch")),
        "{error:?}"
    );
    assert!(writes_received(&server).await.is_empty());
}

/// A branch of a pull mirror is refused by name before anything is deleted:
/// Gitea answers that delete 403 (*Git Repository is a mirror.*), which the
/// shared fault mapping reads as a dead credential.
#[tokio::test]
async fn a_branch_of_a_mirror_is_refused_before_a_delete() {
    let server = MockServer::builder().start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/repos/tidewater/payout-service"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "full_name": "tidewater/payout-service", "default_branch": "main", "mirror": true
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path(
            "/api/v1/repos/tidewater/payout-service/branches/upstream-topic",
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "name": "upstream-topic", "protected": false
        })))
        .mount(&server)
        .await;
    Mock::given(method("DELETE"))
        .respond_with(ResponseTemplate::new(403).set_body_json(json!({
            "message": "Git Repository is a mirror."
        })))
        .mount(&server)
        .await;
    let error = source(&server)
        .write(WriteOp::DeleteBranch {
            entity: "gitea:tidewater/payout-service@refs/heads/upstream-topic".to_owned(),
        })
        .await
        .expect_err("a mirror's branch is not deleted");
    assert!(
        matches!(&error, SourceError::Protocol { status: None, message } if message.contains("mirror")),
        "{error:?}"
    );
    assert!(writes_received(&server).await.is_empty());
}

// -- edit_pull_request (issue #706) ------------------------------------------

/// Workflow 8 of spec #701 (issue #706): an edit is one `PATCH` on the pull
/// request carrying **only the fields given** -- an edit of the title must not
/// send a description, which would overwrite one somebody else changed since
/// the view was read (the deputy's ruling on #706). Close and reopen are the
/// same `PATCH` with only `state`.
#[tokio::test]
async fn an_edit_patches_only_the_fields_it_was_given() {
    use knobas_source::PullRequestState;
    for (title, body, state, sent) in [
        (
            Some("Bound the jitter"),
            None,
            None,
            json!({ "title": "Bound the jitter" }),
        ),
        (None, Some(""), None, json!({ "body": "" })),
        (
            Some("t"),
            Some("b"),
            None,
            json!({ "title": "t", "body": "b" }),
        ),
        (
            None,
            None,
            Some(PullRequestState::Closed),
            json!({ "state": "closed" }),
        ),
        (
            None,
            None,
            Some(PullRequestState::Open),
            json!({ "state": "open" }),
        ),
    ] {
        let server = accepting().await;
        source(&server)
            .write(WriteOp::EditPullRequest {
                entity: "gitea:tidewater/payout-service#142".to_owned(),
                title: title.map(str::to_owned),
                body: body.map(str::to_owned),
                state,
            })
            .await
            .expect("a declared op is performed");

        let (verb, path, received) = only_request(&server).await;
        assert_eq!(verb, "PATCH");
        assert_eq!(path, "/api/v1/repos/tidewater/payout-service/pulls/142");
        assert_eq!(received, sent);
    }
}

// -- commit_file (issue #822) -------------------------------------------------

/// The blob the tests' file is at when it was read, and the one somebody
/// else's commit left it at.
const READ_AT: &str = "986f74b729a686f111e61e07635d01e9bf265198";
const MOVED_TO: &str = "da0c4eb8d9a48d171a33574b380752e183286751";

/// A Gitea holding `main` (protected or not, and whether this token may push
/// to it all the same) and `docs/retry.md` on it at `at`, whose contents `PUT`
/// answers `put_status` -- 200 with the commit it made, or Gitea's sentence.
async fn holding_file(protected: bool, at: &str, put_status: u16, said: &str) -> MockServer {
    // "Retry twice.\n" -- what somebody else committed, wrapped the way a
    // long base64 body may be.
    holding_text(protected, at, "UmV0cnkg\ndHdpY2UuCg==", put_status, said).await
}

/// [`holding_file`] with the file's text given, in base64.
async fn holding_text(
    protected: bool,
    at: &str,
    text: &str,
    put_status: u16,
    said: &str,
) -> MockServer {
    let server = MockServer::builder().start().await;
    let token = format!("token {TOKEN}");
    Mock::given(method("GET"))
        .and(path("/api/v1/repos/tidewater/payout-service/branches/main"))
        .and(header("Authorization", token.as_str()))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "name": "main",
            "protected": protected,
            "user_can_push": !protected,
            "commit": { "id": "c90d11aa" }
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path(
            "/api/v1/repos/tidewater/payout-service/contents/docs/retry.md",
        ))
        .and(header("Authorization", token.as_str()))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "name": "retry.md", "path": "docs/retry.md", "type": "file", "sha": at,
            "encoding": "base64", "content": text,
            "last_commit_sha": "657b2a74a98aeb5f75bdb4fb47ba5cf8c25acb1d"
        })))
        .mount(&server)
        .await;
    let answer = if put_status == 200 {
        ResponseTemplate::new(200).set_body_json(json!({
            "content": { "path": "docs/retry.md", "sha": "0e1d2c" },
            "commit": { "sha": "657b2a74a98aeb5f75bdb4fb47ba5cf8c25acb1d" }
        }))
    } else {
        ResponseTemplate::new(put_status).set_body_json(json!({
            "message": said, "url": "https://gitea.example/api/swagger"
        }))
    };
    Mock::given(method("PUT"))
        .and(path(
            "/api/v1/repos/tidewater/payout-service/contents/docs/retry.md",
        ))
        .and(header("Authorization", token.as_str()))
        .respond_with(answer)
        .mount(&server)
        .await;
    server
}

fn commit_file(new_branch: Option<&str>) -> WriteOp {
    WriteOp::CommitFile {
        repo: "gitea:tidewater/payout-service".to_owned(),
        branch: "main".to_owned(),
        new_branch: new_branch.map(str::to_owned),
        path: "docs/retry.md".to_owned(),
        content: "Retry three times.\n".to_owned(),
        message: "PAY-231: say how often a payout is retried".to_owned(),
        base_sha: READ_AT.to_owned(),
    }
}

/// The `PUT`s the fake was sent, as `(path, body)`.
async fn puts(server: &MockServer) -> Vec<(String, Value)> {
    server
        .received_requests()
        .await
        .expect("the mock server records requests")
        .iter()
        .filter(|r| r.method.as_str() == "PUT")
        .map(|r| (r.url.path().to_owned(), r.body_json().expect("a JSON body")))
        .collect()
}

/// R-8.6 (#822): an edit is one `PUT /repos/{o}/{r}/contents/{path}` carrying
/// the whole new text in base64, the message, the branch, and the blob the
/// edit was made against as Gitea's `sha` -- the check that makes a race a
/// hold rather than an overwrite. The receipt names the commit Gitea made.
#[tokio::test]
async fn a_file_is_committed_through_the_contents_api_against_the_blob_it_was_read_at() {
    let server = holding_file(false, READ_AT, 200, "").await;
    let receipt = source(&server)
        .write(commit_file(None))
        .await
        .expect("a declared op is performed");
    assert_eq!(
        receipt.remote_id.as_deref(),
        Some("tidewater/payout-service@657b2a74a98aeb5f75bdb4fb47ba5cf8c25acb1d")
    );
    assert_eq!(
        puts(&server).await,
        vec![(
            "/api/v1/repos/tidewater/payout-service/contents/docs/retry.md".to_owned(),
            json!({
                // "Retry three times.\n"
                "content": "UmV0cnkgdGhyZWUgdGltZXMuCg==",
                "message": "PAY-231: say how often a payout is retried",
                "branch": "main",
                "sha": READ_AT
            })
        )]
    );
}

/// A protected branch this token may not push to is refused before the
/// commit, saying why and what to do instead: Gitea's own 403 says only
/// *user cannot commit to repo* (measured on 1.27.3).
#[tokio::test]
async fn a_commit_to_a_protected_branch_is_refused_with_the_reason() {
    let server = holding_file(true, READ_AT, 200, "").await;
    let error = source(&server)
        .write(commit_file(None))
        .await
        .expect_err("a protected branch takes no commit");
    assert!(
        matches!(&error, SourceError::Protocol { status: None, message }
            if message.contains("protected") && message.contains("new branch")),
        "{error:?}"
    );
    assert!(puts(&server).await.is_empty());
}

/// Story 93 (#822): the file changed since it was read. Gitea answers the
/// stale `sha` with a 422; the adapter reads the file as `branch` holds it now
/// and answers [`SourceError::Moved`] with that blob and its text, which the
/// queue holds with the reader's own beside it.
#[tokio::test]
async fn a_stale_base_comes_back_moved_with_what_gitea_holds_now() {
    let server = holding_file(
        false,
        MOVED_TO,
        422,
        &format!("sha does not match [given: {READ_AT}, expected: {MOVED_TO}]"),
    )
    .await;
    let error = source(&server)
        .write(commit_file(None))
        .await
        .expect_err("a moved file is not overwritten");
    assert!(
        matches!(&error, SourceError::Moved { base, current }
            if base == MOVED_TO && current == "Retry twice.\n"),
        "{error:?}"
    );
}

/// A 409 over a file that did not move stays the server's refusal, as the 422
/// does: the status alone never makes a commit "moved".
#[tokio::test]
async fn a_409_over_a_file_that_did_not_move_is_a_refusal() {
    let server = holding_file(false, READ_AT, 409, "branch already exists").await;
    let error = source(&server)
        .write(commit_file(Some("feature/PAY-231-retry-doc")))
        .await
        .expect_err("the server refused");
    assert_eq!(error.status(), Some(409), "{error:?}");
}

/// A re-send of a commit that already landed (ADR-0012: its answer was lost,
/// or knobas stopped before the settle) meets Gitea's 422 on the stale
/// `sha`, and the file already holds this commit's text: delivered, with the
/// commit that made it -- not the reader's own text held as *theirs*. The
/// same on a new branch, whose re-send Gitea answers *branch already exists*.
#[tokio::test]
async fn a_resent_commit_that_already_landed_is_delivered_not_held() {
    // "Retry three times.\n", which is what `commit_file` sends.
    for new_branch in [None, Some("feature/PAY-231-retry-doc")] {
        let server = holding_text(
            false,
            MOVED_TO,
            "UmV0cnkgdGhyZWUgdGltZXMuCg==",
            422,
            "sha does not match",
        )
        .await;
        let receipt = source(&server)
            .write(commit_file(new_branch))
            .await
            .unwrap_or_else(|e| panic!("{new_branch:?}: already landed, not {e:?}"));
        assert_eq!(
            receipt.remote_id.as_deref(),
            Some("tidewater/payout-service@657b2a74a98aeb5f75bdb4fb47ba5cf8c25acb1d"),
            "{new_branch:?}"
        );
    }
}

/// A commit goes into a **repository**: a pull request's or a branch's id is
/// refused before a request leaves, and so is a path that could leave the
/// route it is put in.
#[tokio::test]
async fn a_commit_aimed_at_anything_but_a_repository_is_refused_before_a_request() {
    let server = refusing(500, "must not be reached").await;
    for repo in [
        "gitea:tidewater/payout-service#142",
        "gitea:tidewater/payout-service@refs/heads/main",
    ] {
        let WriteOp::CommitFile {
            branch,
            new_branch,
            path,
            content,
            message,
            base_sha,
            ..
        } = commit_file(None)
        else {
            unreachable!()
        };
        let error = source(&server)
            .write(WriteOp::CommitFile {
                repo: repo.to_owned(),
                branch,
                new_branch,
                path,
                content,
                message,
                base_sha,
            })
            .await
            .expect_err("only a repository takes a commit");
        assert!(
            matches!(&error, SourceError::Protocol { status: None, message } if message.contains("not a repository")),
            "{repo}: {error:?}"
        );
    }
    for path in ["../etc/passwd", "docs//retry.md", ""] {
        let error = source(&server)
            .write(WriteOp::CommitFile {
                repo: "gitea:tidewater/payout-service".to_owned(),
                branch: "main".to_owned(),
                new_branch: Some("x".to_owned()),
                path: path.to_owned(),
                content: "c".to_owned(),
                message: "m".to_owned(),
                base_sha: READ_AT.to_owned(),
            })
            .await
            .expect_err("not a usable path");
        assert!(
            matches!(&error, SourceError::Protocol { status: None, .. }),
            "{path:?}: {error:?}"
        );
    }
    assert!(server.received_requests().await.unwrap().is_empty());
}
