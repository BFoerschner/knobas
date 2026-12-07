//! The commit's source view against the docker-free fake (issue #661,
//! ADR-0020).
//!
//! The mapping and the error classification live here; whether the real
//! server answers these shapes is `tests/live_gitea.rs`'s to say
//! (`a_seeded_commits_view_carries_the_diff_the_seed_pushed`), and on
//! disagreement this fake is what is wrong.

use knobas_source::view::{Block, SourceView, Tone};
use knobas_source::{Source, SourceError};
use serde_json::json;
use wiremock::matchers::{header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

use crate::support::{TOKEN, instance};

const REPO: &str = "/api/v1/repos/tidewater/payout-service";
const SHA: &str = "c90d11a3f5e2b7c4d9018e6a2b3c4d5e6f708192";
const PARENT: &str = "a41f2c8b7d6e5f403192837465a0b1c2d3e4f506";
const COMMIT: &str = "gitea:tidewater/payout-service@c90d11a3f5e2b7c4d9018e6a2b3c4d5e6f708192";

/// What `git diff` printed for this commit: one file modified, one added.
const DIFF: &str = "diff --git a/src/retry.rs b/src/retry.rs
index 84734ad..6112a3c 100644
--- a/src/retry.rs
+++ b/src/retry.rs
@@ -1,3 +1,4 @@ pub fn backoff() {
     let base = 30;
-    base * attempts
+    let jitter = 3;
+    base * attempts + jitter
 }
diff --git a/CHANGELOG.md b/CHANGELOG.md
new file mode 100644
index 0000000..5786b13
--- /dev/null
+++ b/CHANGELOG.md
@@ -0,0 +1 @@
+- jitter in backoff
";

/// Gitea's single-commit record, as `/git/commits/{sha}` answers it.
fn commit_record() -> serde_json::Value {
    json!({
        "sha": SHA,
        "html_url": format!("https://gitea.example/tidewater/payout-service/commit/{SHA}"),
        "author": { "login": "mara" },
        "commit": {
            "message": "PAY-231: jitter in backoff, cap at 5 attempts\n\nBounded to +/-10 %.\n<b>not markup</b>\n",
            "author": { "name": "Mara Lindqvist", "email": "mara@tidewater.example", "date": "2026-08-22T11:42:00+02:00" },
            "committer": { "name": "Gitea", "email": "noreply@gitea.example", "date": "2026-08-22T12:05:30Z" }
        },
        "parents": [{ "sha": PARENT, "url": "ignored", "created": "2026-08-22T10:02:00Z" }]
    })
}

/// A Gitea that answers the commit and its diff, `diff` with `status`, and
/// whose combined status for the commit has no statuses in it.
async fn gitea(diff_status: u16) -> MockServer {
    gitea_full(diff_status, json!([]), false).await
}

/// [`gitea`], with `statuses` as the commit's combined status (#710) and
/// `mirror` as whether the repository is a pull mirror (#722).
async fn gitea_full(diff_status: u16, statuses: serde_json::Value, mirror: bool) -> MockServer {
    let server = MockServer::builder().start().await;
    let token = format!("token {TOKEN}");
    let authed = |m: wiremock::MockBuilder| m.and(header("Authorization", token.as_str()));
    authed(Mock::given(method("GET")).and(path(REPO)))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "name": "payout-service",
            "full_name": "tidewater/payout-service",
            "owner": { "login": "tidewater" },
            "default_branch": "main",
            "mirror": mirror,
        })))
        .mount(&server)
        .await;
    authed(Mock::given(method("GET")).and(path(format!("{REPO}/git/commits/{SHA}"))))
        // The listing projections Gitea defaults to on are turned off here as
        // they are for `/commits`: a view reads its diff from `.diff`.
        .and(query_param("files", "false"))
        .respond_with(ResponseTemplate::new(200).set_body_json(commit_record()))
        .mount(&server)
        .await;
    let diff = if diff_status == 200 {
        ResponseTemplate::new(200).set_body_string(DIFF)
    } else {
        ResponseTemplate::new(diff_status).set_body_json(json!({ "message": "not found" }))
    };
    authed(Mock::given(method("GET")).and(path(format!("{REPO}/git/commits/{SHA}.diff"))))
        .respond_with(diff)
        .mount(&server)
        .await;
    authed(Mock::given(method("GET")).and(path(format!("{REPO}/commits/{SHA}/status"))))
        .respond_with(ResponseTemplate::new(200).set_body_json(combined_status(&statuses)))
        .mount(&server)
        .await;
    server
}

/// Gitea's `CombinedStatus` for [`SHA`] around `statuses`, as
/// `/commits/{ref}/status` answers it.
fn combined_status(statuses: &serde_json::Value) -> serde_json::Value {
    let count = statuses.as_array().map_or(0, Vec::len);
    json!({
        "state": if count == 0 { "" } else { "failure" },
        "sha": SHA,
        "total_count": count,
        "statuses": statuses,
    })
}

fn source(server: &MockServer) -> Box<dyn Source> {
    knobas_source_gitea::build(instance(server.uri(), TOKEN, json!({}))).expect("builds")
}

fn section<'v>(view: &'v SourceView, id: &str) -> &'v knobas_source::view::ViewSection {
    view.sections
        .iter()
        .find(|s| s.id == id)
        .unwrap_or_else(|| panic!("no section {id:?} in {view:#?}"))
}

/// An id that is not this source's is refused rather than read. (Every Gitea
/// kind draws a view since #663, so none is left to answer `None`.)
#[tokio::test]
async fn a_foreign_id_is_refused() {
    let server = gitea(200).await;
    let source = source(&server);
    let foreign = source
        .view("gitea-eu:tidewater/payout-service@abc", None)
        .await;
    assert!(
        matches!(foreign, Err(SourceError::Protocol { ref message, .. }) if message.contains("gitea-eu")),
        "{foreign:?}"
    );
    assert!(server.received_requests().await.unwrap().is_empty());
}

/// A diff Gitea will not give is a failed read, never an empty diff: an
/// empty one would draw *no changes* over a commit that has some.
#[tokio::test]
async fn a_diff_gitea_refuses_is_an_error_and_not_an_empty_diff() {
    let server = gitea(404).await;
    let failed = source(&server).view(COMMIT, Some("diff")).await;
    assert!(
        matches!(
            failed,
            Err(SourceError::Protocol {
                status: Some(404),
                ..
            })
        ),
        "{failed:?}"
    );
}

/// A status read that fails does not fail the commit's view (#710 ruling):
/// checks are secondary, so the view draws without them and says why in one
/// muted line in their place, right after the facts.
#[tokio::test]
async fn a_commit_whose_statuses_cannot_be_read_still_draws_and_says_so() {
    let server = gitea(200).await;
    Mock::given(method("GET"))
        .and(path(format!("{REPO}/commits/{SHA}/status")))
        .respond_with(ResponseTemplate::new(500))
        .with_priority(1)
        .mount(&server)
        .await;
    let view = source(&server).view(COMMIT, None).await.unwrap().unwrap();
    let overview = section(&view, "overview");
    assert!(
        matches!(overview.blocks[0], Block::Facts { .. }),
        "{overview:#?}"
    );
    let Block::Entities { title, rows } = &overview.blocks[1] else {
        panic!("the line sits where the checks would: {overview:#?}");
    };
    assert_eq!(title, &None);
    assert_eq!(rows.len(), 1);
    assert!(
        rows[0].title.starts_with("Checks could not be read: "),
        "{:?}",
        rows[0].title
    );
    assert_eq!(rows[0].tone, Some(Tone::Muted));
    assert_eq!((&rows[0].chip, &rows[0].url), (&None, &None));
}
