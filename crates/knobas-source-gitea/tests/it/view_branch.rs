//! A branch's source view against the docker-free fake (issue #663,
//! ADR-0020): how far it is from the repository's default branch, its last
//! commit, its open pull request, its commits and its diff against the
//! default branch.
//!
//! The shapes are Gitea 1.27.3's as measured on the pinned container; whether
//! the real server still answers them is `tests/live_gitea.rs`'s to say
//! (`a_seeded_branchs_view_reads_ahead_with_its_seeded_commits`), and on
//! disagreement this fake is what is wrong.

use std::sync::Arc;
use std::time::Duration;

use knobas_source::view::{Block, DiffChange, Fact, SourceView, Tone, ViewRow, ViewSection};
use knobas_source::{Source, SourceError};
use serde_json::{Value, json};
use wiremock::matchers::{header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

use crate::support::{InFlight, TOKEN, instance};

const REPO: &str = "/api/v1/repos/tidewater/payout-service";
const FEATURE: &str = "gitea:tidewater/payout-service@refs/heads/feature/PAY-231-sepa-retry";
/// The branch name as it goes on the wire: one path segment, its `/` escaped.
const FEATURE_WIRE: &str = "feature%2FPAY-231-sepa-retry";
const TIP: &str = "c90d11a3f5e2b7c4d9018e6a2b3c4d5e6f708192";
const FIRST: &str = "7be0e4a3f5e2b7c4d9018e6a2b3c4d5e6f708192";
const MAIN_TIP: &str = "1111111111111111111111111111111111111111";
/// Where the feature branch was cut from main: the merge base, an ancestor of
/// `MAIN_TIP` too.
const FORK: &str = "2222222222222222222222222222222222222222";
/// The commit of main's that the feature branch merged back in (#2608): an
/// ancestor of `MAIN_TIP`, with `FORK` among its own ancestors, so the merge
/// base of a branch that merged it.
const MERGED: &str = "3333333333333333333333333333333333333333";
/// The feature branch's merge of `MERGED`, between `FIRST` and `TIP`.
const MERGE: &str = "4444444444444444444444444444444444444444";

/// The compare's diff: two files, one added.
const DIFF: &str = "diff --git a/src/retry.rs b/src/retry.rs
index 84734ad..6112a3c 100644
--- a/src/retry.rs
+++ b/src/retry.rs
@@ -1,2 +1,3 @@
 let base = 30;
-base * attempts
+let jitter = 3;
+base * attempts + jitter
diff --git a/CHANGELOG.md b/CHANGELOG.md
new file mode 100644
index 0000000..5786b13
--- /dev/null
+++ b/CHANGELOG.md
@@ -0,0 +1 @@
+- jitter in backoff
";

fn repo_record() -> Value {
    json!({
        "full_name": "tidewater/payout-service", "default_branch": "main",
        "html_url": "https://gitea.example/tidewater/payout-service",
        "private": true, "internal": false, "empty": false
    })
}

fn branch_record(name: &str, sha: &str, message: &str, when: &str) -> Value {
    json!({
        "name": name,
        "commit": {
            "id": sha, "message": format!("{message}\n"), "timestamp": when,
            "url": format!("https://gitea.example/tidewater/payout-service/commit/{sha}"),
            "author": { "name": "Mara Lindqvist", "email": "mara@tidewater.example", "username": "mara" }
        }
    })
}

/// One commit as the compare and `/commits` list it, its touched files with it.
fn listed(sha: &str, message: &str, when: &str, files: &[&str]) -> Value {
    json!({
        "sha": sha, "created": when,
        "html_url": format!("https://gitea.example/tidewater/payout-service/commit/{sha}"),
        "commit": {
            "message": format!("{message}\n\nbody line"),
            "author": { "name": "Mara Lindqvist", "email": "mara@tidewater.example", "date": when }
        },
        "files": files.iter().map(|f| json!({ "filename": f, "status": "modified" })).collect::<Vec<_>>()
    })
}

fn pull(number: u64, title: &str, head: &str) -> Value {
    json!({
        "number": number, "title": title, "state": "open", "merged": false,
        "user": { "login": "mara" },
        "html_url": format!("https://gitea.example/tidewater/payout-service/pulls/{number}"),
        "head": { "ref": head, "repo": { "full_name": "tidewater/payout-service" } },
        "base": { "ref": "main", "repo": { "full_name": "tidewater/payout-service" } }
    })
}

/// What one fake serves, so a test can take something away.
struct Served {
    pulls: Vec<Value>,
    /// Holds every answer and counts the requests in flight; none by default.
    flight: Option<Arc<InFlight>>,
    /// Whether Gitea says the feature branch is protected.
    protected: bool,
    /// Whether the repository is a pull mirror.
    mirror: bool,
    /// `None` for Gitea; `Some(public)` for Forgejo (#1195), which answers
    /// `?output=diff` with the compare's JSON and serves the diff itself only
    /// on the web route, and that to a token only for a public repository.
    forgejo: Option<bool>,
    /// Forgejo's compare JSON says no commits and no files, and its web route
    /// answers that with the compare page in HTML (measured on 17.0.0).
    forgejo_nothing_ahead: bool,
    /// Forgejo's compare JSON lists the branch's commits with their parents,
    /// as Forgejo 17.0.0 answers it, so the range meets main at `FORK`.
    forgejo_parents: bool,
    /// As `forgejo_parents`, on a branch that merged main back in (#2608):
    /// `FIRST` on `FORK`, then `MERGE` of `FIRST` and `MERGED`, then `TIP`,
    /// so the range meets main at two commits.
    forgejo_merged_back: bool,
    /// The compare JSON lists its commits oldest first, not newest first.
    oldest_first: bool,
}

impl Default for Served {
    fn default() -> Self {
        Self {
            pulls: vec![
                pull(
                    144,
                    "Add payout CSV export",
                    "feature/PAY-236-payout-csv-export",
                ),
                pull(
                    142,
                    "SEPA retry with exponential backoff",
                    "feature/PAY-231-sepa-retry",
                ),
            ],
            flight: None,
            protected: false,
            mirror: false,
            forgejo: None,
            forgejo_nothing_ahead: false,
            forgejo_parents: false,
            forgejo_merged_back: false,
            oldest_first: false,
        }
    }
}

async fn gitea(served: Served) -> MockServer {
    let server = MockServer::builder().start().await;
    let token = format!("token {TOKEN}");
    let authed = |m: wiremock::MockBuilder| m.and(header("Authorization", token.as_str()));
    if let Some(flight) = &served.flight {
        flight.watch(&server).await;
    }
    let delay = served.flight.as_ref().map_or(Duration::ZERO, |f| f.delay());
    let ok = |body: Value| {
        ResponseTemplate::new(200)
            .set_body_json(body)
            .set_delay(delay)
    };

    let mut record = repo_record();
    record["mirror"] = json!(served.mirror);
    authed(Mock::given(method("GET")).and(path(REPO)))
        .respond_with(ok(record))
        .mount(&server)
        .await;
    let mut feature = branch_record(
        "feature/PAY-231-sepa-retry",
        TIP,
        "PAY-231: jitter in backoff, cap at 5 attempts",
        "2026-08-22T11:42:00Z",
    );
    feature["protected"] = json!(served.protected);
    authed(Mock::given(method("GET")).and(path(format!("{REPO}/branches/{FEATURE_WIRE}"))))
        .respond_with(ok(feature))
        .mount(&server)
        .await;
    // The repository's branches, for a pull request's base: main and two
    // features, the listing in Gitea's own (name) order.
    authed(Mock::given(method("GET")).and(path(format!("{REPO}/branches"))))
        .and(query_param("page", "1"))
        .respond_with(ok(json!([
            branch_record(
                "feature/PAY-231-sepa-retry",
                TIP,
                "PAY-231: jitter",
                "2026-08-22T11:42:00Z"
            ),
            branch_record(
                "feature/PAY-236-payout-csv-export",
                FIRST,
                "PAY-236: csv",
                "2026-08-20T09:00:00Z"
            ),
            branch_record(
                "main",
                MAIN_TIP,
                "PAY-228 partial refund drift",
                "2026-08-21T16:00:00Z"
            ),
        ])))
        .mount(&server)
        .await;
    authed(Mock::given(method("GET")).and(path(format!("{REPO}/branches"))))
        .and(query_param("page", "2"))
        .respond_with(ok(json!([])))
        .mount(&server)
        .await;
    authed(Mock::given(method("GET")).and(path(format!("{REPO}/branches/main"))))
        .respond_with(ok(branch_record(
            "main",
            MAIN_TIP,
            "PAY-228 partial refund drift",
            "2026-08-21T16:00:00Z",
        )))
        .mount(&server)
        .await;
    // Ahead: what the branch carries over main. Two commits, three touches
    // of two files -- the count is files, not touches.
    let compare_json = if served.forgejo_nothing_ahead {
        json!({"total_commits": 0, "commits": [], "files": []})
    } else if served.forgejo_parents {
        let mut tip = listed(TIP, "PAY-231: jitter", "2026-08-22T11:42:00Z", &[]);
        tip["parents"] = json!([{ "sha": FIRST }]);
        let mut first = listed(FIRST, "PAY-231: retry", "2026-08-21T17:30:00Z", &[]);
        first["parents"] = json!([{ "sha": FORK }]);
        json!({"total_commits": 2, "commits": [tip, first], "files": []})
    } else if served.forgejo_merged_back {
        let mut tip = listed(TIP, "PAY-231: jitter", "2026-08-22T11:42:00Z", &[]);
        tip["parents"] = json!([{ "sha": MERGE }]);
        let mut merge = listed(MERGE, "Merge main", "2026-08-22T09:00:00Z", &[]);
        merge["parents"] = json!([{ "sha": FIRST }, { "sha": MERGED }]);
        let mut first = listed(FIRST, "PAY-231: retry", "2026-08-21T17:30:00Z", &[]);
        first["parents"] = json!([{ "sha": FORK }]);
        let mut commits = vec![tip, merge, first];
        if served.oldest_first {
            commits.reverse();
        }
        json!({"total_commits": 3, "commits": commits, "files": []})
    } else {
        json!({"total_commits": 2, "commits": [], "files": []})
    }
    .to_string();
    let diff_body = if served.forgejo.is_some() {
        compare_json
    } else {
        DIFF.to_owned()
    };
    authed(Mock::given(method("GET")).and(path(format!("{REPO}/compare/main...{FEATURE_WIRE}"))))
        .and(query_param("output", "diff"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_string(diff_body)
                .set_delay(delay),
        )
        .with_priority(1)
        .mount(&server)
        .await;
    if let Some(public) = served.forgejo {
        authed(Mock::given(method("GET")).and(path(format!(
            "/tidewater/payout-service/compare/main...{FEATURE_WIRE}.diff"
        ))))
        .respond_with(if served.forgejo_nothing_ahead {
            ResponseTemplate::new(200).set_body_string("<!DOCTYPE html><title>Comparing</title>")
        } else if public {
            ResponseTemplate::new(200).set_body_string(DIFF)
        } else {
            ResponseTemplate::new(404).set_body_string("Not found.")
        })
        .mount(&server)
        .await;
    }
    authed(Mock::given(method("GET")).and(path(format!(
        "{REPO}/compare/main...{FEATURE_WIRE}"
    ))))
    .respond_with(ok(json!({
        "total_commits": 2,
        "commits": [
            listed(TIP, "PAY-231: jitter in backoff, cap at 5 attempts", "2026-08-22T11:42:00Z", &["src/retry.rs", "CHANGELOG.md"]),
            listed(FIRST, "PAY-231: retry SEPA payouts", "2026-08-21T17:30:00Z", &["src/retry.rs"]),
        ]
    })))
    .mount(&server)
    .await;
    // Behind: how many commits main has that the branch does not, as
    // Gitea's own count on a one-commit page (1.27.3 sends it on `/commits`).
    authed(Mock::given(method("GET")).and(path(format!("{REPO}/commits"))))
        .and(query_param("sha", "main"))
        .and(query_param("not", "feature/PAY-231-sepa-retry"))
        .and(query_param("limit", "1"))
        .respond_with(
            ok(json!([listed(
                MAIN_TIP,
                "PAY-228 partial refund drift",
                "2026-08-21T16:00:00Z",
                &[]
            )]))
            .insert_header("X-Total-Count", "1"),
        )
        .with_priority(2)
        .mount(&server)
        .await;
    // The same, as the reverse compare: read only when the count is missing.
    authed(Mock::given(method("GET")).and(path(format!(
        "{REPO}/compare/{FEATURE_WIRE}...main"
    ))))
    .respond_with(ok(json!({
        "total_commits": 1,
        "commits": [listed(MAIN_TIP, "PAY-228 partial refund drift", "2026-08-21T16:00:00Z", &[])]
    })))
    .mount(&server)
    .await;
    authed(Mock::given(method("GET")).and(path(format!("{REPO}/commits"))))
        .and(query_param("sha", "main"))
        .respond_with(ok(json!([listed(
            MAIN_TIP,
            "PAY-228 partial refund drift",
            "2026-08-21T16:00:00Z",
            &[]
        )])))
        .mount(&server)
        .await;
    // The tip's own statuses (#710), asked by the branch's name so the read
    // goes beside the others: none, unless a test mounts some over this.
    for branch in [FEATURE_WIRE, "main"] {
        authed(Mock::given(method("GET")).and(path(format!("{REPO}/commits/{branch}/status"))))
            .respond_with(ok(json!({ "state": "", "total_count": 0, "statuses": [] })))
            .mount(&server)
            .await;
    }
    authed(Mock::given(method("GET")).and(path(format!("{REPO}/pulls"))))
        .and(query_param("state", "open"))
        .and(query_param("page", "1"))
        .respond_with(ok(json!(served.pulls)))
        .mount(&server)
        .await;
    authed(Mock::given(method("GET")).and(path(format!("{REPO}/pulls"))))
        .and(query_param("state", "open"))
        .and(query_param("page", "2"))
        .respond_with(ok(json!([])))
        .mount(&server)
        .await;
    server
}

fn source(server: &MockServer) -> Box<dyn Source> {
    knobas_source_gitea::build(instance(server.uri(), TOKEN, json!({}))).expect("builds")
}

fn section<'v>(view: &'v SourceView, id: &str) -> &'v ViewSection {
    view.sections
        .iter()
        .find(|s| s.id == id)
        .unwrap_or_else(|| panic!("no section {id:?} in {view:#?}"))
}

fn facts(section: &ViewSection) -> Vec<(String, String)> {
    let Some(facts) = section.blocks.iter().find_map(|b| match b {
        Block::Facts { facts } => Some(facts),
        _ => None,
    }) else {
        panic!("the section has facts: {section:#?}");
    };
    facts
        .iter()
        .map(|f| (f.label.clone(), f.value.clone()))
        .collect()
}

/// The entity list titled `title` in `section`.
fn list<'s>(section: &'s ViewSection, title: Option<&str>) -> &'s [ViewRow] {
    section
        .blocks
        .iter()
        .find_map(|b| match b {
            Block::Entities { title: t, rows } if t.as_deref() == title => Some(rows.as_slice()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no list {title:?} in {section:#?}"))
}

#[tokio::test]
async fn a_feature_branch_reads_ahead_and_behind_its_default_branch() {
    let server = gitea(Served::default()).await;
    let view = source(&server)
        .view(FEATURE, None)
        .await
        .expect("the read succeeds")
        .expect("Gitea draws a branch");

    let ids: Vec<_> = view.sections.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["overview", "commits", "diff", "files"]);

    let overview = section(&view, "overview");
    assert_eq!(
        facts(overview),
        [
            ("Base".to_owned(), "main".to_owned()),
            ("Ahead".to_owned(), "2".to_owned()),
            ("Behind".to_owned(), "1".to_owned()),
        ]
    );
    assert_eq!(
        list(overview, Some("Last commit")),
        [ViewRow {
            entity_id: Some(format!("gitea:tidewater/payout-service@{TIP}")),
            title: "PAY-231: jitter in backoff, cap at 5 attempts".into(),
            meta: Some("Mara Lindqvist · 2026-08-22".into()),
            tone: None,
            chip: Some("c90d11a3f5".into()),
            url: Some(format!(
                "https://gitea.example/tidewater/payout-service/commit/{TIP}"
            )),
            commit: None,
            author: Some("Mara Lindqvist".into()),
        }]
    );
    assert_eq!(
        list(overview, Some("Pull request")),
        [ViewRow {
            entity_id: Some("gitea:tidewater/payout-service#142".into()),
            title: "SEPA retry with exponential backoff".into(),
            meta: Some("#142 · feature/PAY-231-sepa-retry → main · mara".into()),
            tone: Some(Tone::Info),
            chip: Some("open".into()),
            url: Some("https://gitea.example/tidewater/payout-service/pulls/142".into()),
            commit: None,
            author: None,
        }],
        "the open pull request whose head is this branch, and no other"
    );

    let commits = section(&view, "commits");
    assert_eq!(
        commits.count,
        Some(2),
        "the count is what it lists: all it is ahead"
    );
    assert!(!commits.deferred);
    let rows = list(commits, None);
    let titles: Vec<_> = rows
        .iter()
        .map(|r| (r.entity_id.as_deref().unwrap(), r.title.as_str()))
        .collect();
    assert_eq!(
        titles,
        [
            (
                "gitea:tidewater/payout-service@c90d11a3f5e2b7c4d9018e6a2b3c4d5e6f708192",
                "PAY-231: jitter in backoff, cap at 5 attempts"
            ),
            (
                "gitea:tidewater/payout-service@7be0e4a3f5e2b7c4d9018e6a2b3c4d5e6f708192",
                "PAY-231: retry SEPA payouts"
            ),
        ],
        "each commit an address, titled by its message's first line"
    );

    let diff = section(&view, "diff");
    assert!(diff.deferred, "a branch's diff is read when its tab opens");
    assert!(diff.blocks.is_empty());
    assert_eq!(diff.count, Some(2), "files changed, not file touches");
    // The diff is the compare with `?output=diff`: its path is the JSON
    // compare's, so only the query tells the two reads apart.
    let diff_reads = server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|r| {
            r.url
                .query_pairs()
                .any(|(k, v)| k == "output" && v == "diff")
        })
        .count();
    assert_eq!(diff_reads, 0, "the whole view reads no diff");
}

/// The deferred read: the compare's own diff, from the API (`?output=diff`),
/// which a token can read on a private repository -- the web route's
/// `compare/…diff` answers a token 404 there (measured on 1.27.3).
#[tokio::test]
async fn the_diff_tab_reads_the_compares_diff() {
    let server = gitea(Served::default()).await;
    let view = source(&server)
        .view(FEATURE, Some("diff"))
        .await
        .unwrap()
        .expect("drawn");
    assert_eq!(view.sections.len(), 1);
    let diff = &view.sections[0];
    assert_eq!(diff.id, "diff");
    assert!(
        !diff.deferred,
        "the deferred read answers the blocks it deferred"
    );
    let Block::Diff {
        files, truncated, ..
    } = &diff.blocks[0]
    else {
        panic!("a diff: {diff:#?}");
    };
    assert!(!truncated);
    let summary: Vec<_> = files
        .iter()
        .map(|f| (f.path.as_str(), f.change, f.additions, f.deletions))
        .collect();
    assert_eq!(
        summary,
        [
            ("src/retry.rs", DiffChange::Modified, 2, 1),
            ("CHANGELOG.md", DiffChange::Added, 1, 0),
        ]
    );
    assert_eq!(diff.count, Some(2));
}

/// Forgejo (#1195) ignores `?output=diff` and answers the compare as JSON;
/// read as a diff that is no files, *no changes* over a branch with some. The
/// diff is then read from the web route, which serves it to a token for a
/// public repository.
#[tokio::test]
async fn a_server_that_answers_the_compare_as_json_is_read_from_the_web_route() {
    let server = gitea(Served {
        forgejo: Some(true),
        ..Served::default()
    })
    .await;
    let view = source(&server)
        .view(FEATURE, Some("diff"))
        .await
        .unwrap()
        .expect("drawn");
    let Block::Diff { files, .. } = &view.sections[0].blocks[0] else {
        panic!("a diff: {view:#?}");
    };
    let paths: Vec<_> = files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["src/retry.rs", "CHANGELOG.md"]);
}

/// Where that web route refuses (Forgejo serves it to no token for a private
/// repository), the read says why; it never draws the JSON as an empty diff.
#[tokio::test]
async fn a_forgejo_private_repository_diff_is_refused_not_drawn_empty() {
    let server = gitea(Served {
        forgejo: Some(false),
        ..Served::default()
    })
    .await;
    let error = source(&server)
        .view(FEATURE, Some("diff"))
        .await
        .expect_err("no diff to draw");
    assert!(
        matches!(&error, SourceError::Protocol { message, .. } if message.contains("Forgejo")),
        "{error:?}"
    );
}

/// Nothing ahead on Forgejo is the empty diff, read from the compare's JSON:
/// its web route answers that case with the compare page, which is no diff.
#[tokio::test]
async fn a_forgejo_compare_with_nothing_ahead_is_the_empty_diff() {
    let server = gitea(Served {
        forgejo: Some(true),
        forgejo_nothing_ahead: true,
        ..Served::default()
    })
    .await;
    let view = source(&server)
        .view(FEATURE, Some("diff"))
        .await
        .unwrap()
        .expect("drawn");
    let Block::Diff { files, .. } = &view.sections[0].blocks[0] else {
        panic!("a diff: {view:#?}");
    };
    assert!(files.is_empty(), "{files:#?}");
}

#[tokio::test]
async fn a_branch_with_no_pull_request_says_so() {
    // A fork's branch of the same name is not this branch, and neither is
    // one whose repository Gitea no longer names (a deleted fork).
    let mut from_fork = pull(150, "From a fork", "feature/PAY-231-sepa-retry");
    from_fork["head"]["repo"] = json!({ "full_name": "jonas/payout-service" });
    let mut from_gone = pull(151, "From a deleted fork", "feature/PAY-231-sepa-retry");
    from_gone["head"]["repo"] = Value::Null;
    let server = gitea(Served {
        pulls: vec![
            pull(
                144,
                "Add payout CSV export",
                "feature/PAY-236-payout-csv-export",
            ),
            from_fork,
            from_gone,
        ],
        ..Served::default()
    })
    .await;
    let view = source(&server).view(FEATURE, None).await.unwrap().unwrap();
    let overview = section(&view, "overview");
    let Some(Block::Facts { facts }) = overview.blocks.first() else {
        panic!("with no pull request the overview opens on its facts: {overview:#?}");
    };
    assert_eq!(
        facts.last(),
        Some(&Fact {
            label: "Pull request".into(),
            value: "none".into(),
            tone: Some(Tone::Muted),
            account: None,
        })
    );
    assert!(
        !overview.blocks.iter().any(
            |b| matches!(b, Block::Entities { title, .. } if title.as_deref() == Some("Pull request"))
        ),
        "no empty list under the fact"
    );
}

/// A branch Gitea no longer has is a failed read, which the detail draws as
/// *Showing the mirror* -- never a view of nothing.
#[tokio::test]
async fn a_branch_gitea_does_not_have_is_an_error() {
    let server = gitea(Served::default()).await;
    let gone = source(&server)
        .view(
            "gitea:tidewater/payout-service@refs/heads/feature/gone",
            None,
        )
        .await;
    assert!(
        matches!(gone, Err(SourceError::Protocol { .. })),
        "{gone:?}"
    );
}

/// A server that sends no count still gets a *Behind*: from the reverse
/// compare, which lists what the count would have counted.
#[tokio::test]
async fn behind_falls_back_to_the_reverse_compare_without_a_count() {
    let server = gitea(Served::default()).await;
    Mock::given(method("GET"))
        .and(path(format!("{REPO}/commits")))
        .and(query_param("not", "feature/PAY-231-sepa-retry"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .with_priority(1)
        .mount(&server)
        .await;
    let view = source(&server)
        .view(FEATURE, None)
        .await
        .expect("the read succeeds")
        .expect("Gitea draws a branch");
    assert!(
        facts(section(&view, "overview")).contains(&("Behind".to_owned(), "1".to_owned())),
        "{view:#?}"
    );
}

/// Forgejo's web route diffs `main...branch` from main's tip, not from where
/// the branch was cut (measured on 17.0.0, #2540): every file main gained
/// since is drawn as one the branch deletes. Where the compare's JSON settles
/// the merge base, the diff is read from it to the branch's tip, which is the
/// branch's own changes.
#[tokio::test]
async fn a_forgejo_diff_is_read_from_the_merge_base_not_from_mains_tip() {
    let server = gitea(Served {
        forgejo: Some(true),
        forgejo_parents: true,
        ..Served::default()
    })
    .await;
    let from_main_tip = format!(
        "{DIFF}diff --git a/schemas/partner-order-2.xsd b/schemas/partner-order-2.xsd
deleted file mode 100644
index 5786b13..0000000
--- a/schemas/partner-order-2.xsd
+++ /dev/null
@@ -1 +0,0 @@
-<xs:schema/>
"
    );
    Mock::given(method("GET"))
        .and(path(format!(
            "/tidewater/payout-service/compare/main...{FEATURE_WIRE}.diff"
        )))
        .respond_with(ResponseTemplate::new(200).set_body_string(from_main_tip))
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path(format!(
            "/tidewater/payout-service/compare/{FORK}...{TIP}.diff"
        )))
        .respond_with(ResponseTemplate::new(200).set_body_string(DIFF))
        .mount(&server)
        .await;
    let view = source(&server)
        .view(FEATURE, Some("diff"))
        .await
        .unwrap()
        .expect("drawn");
    let Block::Diff { files, .. } = &view.sections[0].blocks[0] else {
        panic!("a diff: {view:#?}");
    };
    let paths: Vec<_> = files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["src/retry.rs", "CHANGELOG.md"], "the branch's own");
}

/// A file under `path` that `diff` adds, as `git diff` prints it.
fn added(path: &str) -> String {
    format!(
        "diff --git a/{path} b/{path}
new file mode 100644
index 0000000..5786b13
--- /dev/null
+++ b/{path}
@@ -0,0 +1 @@
+x
"
    )
}

/// A branch that merged main back in (#2608) meets main's history at two
/// commits: where it was cut (`FORK`) and the commit it merged (`MERGED`).
/// The merge base is the one the other is an ancestor of, which a compare
/// between the two tells (`total_commits` 0: nothing the other lacks). The
/// diff is read from there: not from main's tip (every file main gained since
/// drawn as deleted), and not from the fork (main's files the merge brought
/// in drawn as the branch's). Whichever order the compare lists its commits.
#[tokio::test]
async fn a_forgejo_branch_that_merged_main_back_diffs_from_the_merged_commit() {
    for oldest_first in [false, true] {
        let paths = merged_back_diff(oldest_first).await;
        assert_eq!(
            paths,
            ["src/retry.rs", "CHANGELOG.md"],
            "the branch's own (oldest first: {oldest_first})"
        );
    }
}

async fn merged_back_diff(oldest_first: bool) -> Vec<String> {
    let server = gitea(Served {
        forgejo: Some(true),
        forgejo_merged_back: true,
        oldest_first,
        ..Served::default()
    })
    .await;
    let token = format!("token {TOKEN}");
    let ancestry = [
        (MERGED, FORK, 0, vec![]),
        (
            FORK,
            MERGED,
            1,
            vec![listed(MERGED, "PAY-228", "2026-08-21T16:00:00Z", &[])],
        ),
    ];
    for (from, to, total, commits) in ancestry {
        Mock::given(method("GET"))
            .and(path(format!("{REPO}/compare/{from}...{to}")))
            .and(header("Authorization", token.as_str()))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(
                    json!({ "total_commits": total, "commits": commits, "files": [] }),
                ),
            )
            .mount(&server)
            .await;
    }
    let deleted = "diff --git a/schemas/partner-order-2.xsd b/schemas/partner-order-2.xsd
deleted file mode 100644
index 5786b13..0000000
--- a/schemas/partner-order-2.xsd
+++ /dev/null
@@ -1 +0,0 @@
-<xs:schema/>
";
    let web = |base: &str, head: &str| {
        Mock::given(method("GET")).and(path(format!(
            "/tidewater/payout-service/compare/{base}...{head}.diff"
        )))
    };
    web("main", FEATURE_WIRE)
        .respond_with(ResponseTemplate::new(200).set_body_string(format!("{DIFF}{deleted}")))
        .with_priority(1)
        .mount(&server)
        .await;
    web(FORK, TIP)
        .respond_with(
            ResponseTemplate::new(200).set_body_string(format!("{DIFF}{}", added("src/merged.rs"))),
        )
        .mount(&server)
        .await;
    web(MERGED, TIP)
        .respond_with(ResponseTemplate::new(200).set_body_string(DIFF))
        .mount(&server)
        .await;
    let view = source(&server)
        .view(FEATURE, Some("diff"))
        .await
        .unwrap()
        .expect("drawn");
    let Block::Diff { files, .. } = &view.sections[0].blocks[0] else {
        panic!("a diff: {view:#?}");
    };
    files.iter().map(|f| f.path.clone()).collect()
}
