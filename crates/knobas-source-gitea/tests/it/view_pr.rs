//! The pull request's source view against the docker-free fake (issue #662,
//! ADR-0020).
//!
//! The mapping and the deferral live here; whether the real server answers
//! these shapes is `tests/live_gitea.rs`'s to say
//! (`a_seeded_pull_requests_view_carries_its_files_commits_and_discussion`),
//! and on disagreement this fake is what is wrong.

use std::sync::Arc;
use std::time::Duration;

use knobas_source::ReviewSide;
use knobas_source::view::{
    ActionField, Block, DiffLine, DiffLineKind, Fact, FieldKind, FileThread, Hunk, LineComment,
    LineThread, SourceView, Tone, ViewAction, ViewRow, ViewSection,
};
use knobas_source::{Source, SourceError};
use serde_json::{Value, json};
use wiremock::matchers::{header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

use crate::support::{InFlight, TOKEN, instance, write_probe};

const REPO: &str = "/api/v1/repos/tidewater/payout-service";
const PR: &str = "gitea:tidewater/payout-service#142";
const HEAD_SHA: &str = "c90d11a3f5e2b7c4d9018e6a2b3c4d5e6f708192";
/// The account the token belongs to: not the pull request's author.
///
/// The adapter remembers who a token is for the life of the process, by
/// instance, base URL and token (#705), and wiremock hands one test's port to
/// the next. So every test here whose `/user` answers anything but `VIEWER`
/// to [`TOKEN`] -- another login, a failure -- or counts the `/user` reads,
/// uses a token of its own.
const VIEWER: &str = "knobas";
const FIRST_SHA: &str = "7be0e4c1d2e3f405162738495a6b7c8d9e0f1a2b";

/// What `git diff` printed for the pull request: two files added.
const DIFF: &str = "diff --git a/src/sepa/retry.rs b/src/sepa/retry.rs
new file mode 100644
index 0000000..6112a3c
--- /dev/null
+++ b/src/sepa/retry.rs
@@ -0,0 +1,2 @@
+pub fn backoff() {}
+pub fn jitter() {}
diff --git a/docs/backoff.md b/docs/backoff.md
new file mode 100644
index 0000000..5786b13
--- /dev/null
+++ b/docs/backoff.md
@@ -0,0 +1 @@
+Bounded to +/-10 %.
";

/// Gitea's pull-request record, as `/pulls/{n}` answers it, open and
/// not mergeable.
fn open_pull() -> Value {
    json!({
        "number": 142,
        "title": "SEPA retry with exponential backoff",
        "body": "Refs PAY-231\n\n<b>not markup</b>",
        "state": "open",
        "merged": false,
        "mergeable": false,
        "user": { "login": "mara.lindqvist" },
        "head": { "ref": "feature/PAY-231-sepa-retry", "sha": HEAD_SHA,
                  "repo": { "full_name": "tidewater/payout-service" } },
        "base": { "ref": "main", "repo": { "full_name": "tidewater/payout-service" } },
        "created_at": "2026-08-21T17:41:00Z",
        "updated_at": "2026-08-22T10:20:00Z",
        "html_url": "https://gitea.example/tidewater/payout-service/pulls/142",
        "changed_files": 2,
        "comments": 2,
        "labels": [{ "id": 3, "name": "bug" }]
    })
}

/// Reviews, oldest first, as Gitea lists them. Priya asks for changes and
/// then approves; Jonas is asked and has not answered; Olu approves and then
/// comments, which does not take the approval back; a draft review is
/// nobody's verdict yet; Rae's dismissed review takes her earlier approval
/// with it, as Gitea's dismissal leaves her no standing verdict; Lee's request
/// for changes stands.
fn reviews() -> Value {
    json!([
        { "id": 1, "user": { "login": "priya.nair" }, "state": "REQUEST_CHANGES",
          "submitted_at": "2026-08-22T09:00:00Z", "body": "Bound the jitter." },
        { "id": 2, "user": { "login": "jonas.becker" }, "state": "REQUEST_REVIEW", "body": "" },
        { "id": 3, "user": { "login": "priya.nair" }, "state": "APPROVED",
          "submitted_at": "2026-08-22T11:00:00Z", "body": "" },
        { "id": 4, "user": { "login": "olu" }, "state": "APPROVED",
          "submitted_at": "2026-08-22T11:05:00Z" },
        { "id": 5, "user": { "login": "olu" }, "state": "COMMENT",
          "submitted_at": "2026-08-22T11:10:00Z", "body": "nit: name it `jitter_bound`" },
        { "id": 6, "user": { "login": "kai" }, "state": "PENDING", "body": "draft" },
        { "id": 7, "user": { "login": "rae" }, "state": "APPROVED",
          "submitted_at": "2026-08-22T08:00:00Z" },
        { "id": 8, "user": { "login": "rae" }, "state": "REQUEST_CHANGES", "dismissed": true,
          "submitted_at": "2026-08-22T08:30:00Z" },
        { "id": 9, "user": { "login": "sam" }, "state": "COMMENT",
          "submitted_at": "2026-08-22T10:00:00+02:00" },
        { "id": 10, "user": { "login": "lee" }, "state": "REQUEST_CHANGES",
          "submitted_at": "2026-08-22T12:00:00Z" }
    ])
}

/// The pull request's commits, newest first: Gitea 1.27 and Forgejo 17 both
/// list `/pulls/{n}/commits` that way (measured #2321, certified by
/// `live_gitea`'s seeded pull request test).
fn pr_commits() -> Value {
    json!([
        {
            "sha": HEAD_SHA,
            "created": "2026-08-22T11:42:00Z",
            "commit": {
                "message": "PAY-231: jitter in backoff",
                "author": { "name": "Mara Lindqvist", "date": "2026-08-22T11:42:00Z" }
            }
        },
        {
            "sha": FIRST_SHA,
            "created": "2026-08-21T17:30:00Z",
            "html_url": format!("https://gitea.example/tidewater/payout-service/commit/{FIRST_SHA}"),
            "author": { "login": "mara.lindqvist" },
            "commit": {
                "message": "PAY-231: retry SEPA payouts on transient PSP errors\n\nlong body",
                "author": { "name": "Mara Lindqvist", "date": "2026-08-21T17:30:00Z" }
            }
        }
    ])
}

fn comments() -> Value {
    json!([
        { "id": 11, "user": { "login": "jonas.becker" }, "created_at": "2026-08-22T09:30:00Z",
          "body": "Should the jitter be bounded? <i>+/-20 %</i> feels wide." },
        { "id": 12, "user": { "login": "mara.lindqvist" }, "created_at": "2026-08-22T10:20:00Z",
          "body": "Bounded to +/-10 % in c90d11." }
    ])
}

/// A Gitea that answers every read the view makes, with `pull` as the
/// pull request's record and `reviews` as its reviews.
async fn gitea(pull: Value, reviews: Value) -> MockServer {
    slow_gitea(pull, reviews, None, TOKEN).await
}

/// [`gitea`], with `flight` holding every answer and counting the requests in
/// flight.
async fn slow_gitea(
    pull: Value,
    reviews: Value,
    flight: Option<&Arc<InFlight>>,
    token: &str,
) -> MockServer {
    let server = MockServer::builder().start().await;
    if let Some(flight) = flight {
        flight.watch(&server).await;
    }
    let delay = flight.map_or(Duration::ZERO, |f| f.delay());
    let token = format!("token {token}");
    let get = |p: String| {
        Mock::given(method("GET"))
            .and(path(p))
            .and(header("Authorization", token.as_str()))
    };
    get(format!("{REPO}/pulls/142"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(pull)
                .set_delay(delay),
        )
        .mount(&server)
        .await;
    get(format!("{REPO}/pulls/142/reviews"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(reviews)
                .set_delay(delay),
        )
        .mount(&server)
        .await;
    get(format!("{REPO}/pulls/142/commits"))
        // As for `/commits`: the projections Gitea defaults to on are off.
        .and(query_param("files", "false"))
        .and(query_param("verification", "false"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("X-Total-Count", "2")
                .set_body_json(pr_commits())
                .set_delay(delay),
        )
        .mount(&server)
        .await;
    get(format!("{REPO}/issues/142/comments"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(comments())
                .set_delay(delay),
        )
        .mount(&server)
        .await;
    // Who the token is: the review actions are not offered on its own pull
    // requests (#705).
    get("/api/v1/user".to_owned())
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({ "login": VIEWER }))
                .set_delay(delay),
        )
        .mount(&server)
        .await;
    // The repository's labels, which *Add label…* offers (#1194): `bug` is on
    // the pull request already. Gitea counts them (#1235).
    get(format!("{REPO}/labels"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("X-Total-Count", "2")
                .set_body_json(json!([{ "id": 3, "name": "bug" }, { "id": 7, "name": "needs-qa" }]))
                .set_delay(delay),
        )
        .mount(&server)
        .await;
    // The head commit's own statuses (#710): none, unless a test mounts some
    // over this.
    get(format!("{REPO}/commits/{HEAD_SHA}/status"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({ "state": "", "sha": HEAD_SHA, "total_count": 0,
                                       "statuses": [] }))
                .set_delay(delay),
        )
        .mount(&server)
        .await;
    get(format!("{REPO}/pulls/142.diff"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_string(DIFF)
                .set_delay(delay),
        )
        .mount(&server)
        .await;
    // What landing reads (#708): the base and the head branch, unprotected
    // and asking for no approvals, and whether the base has a commit the
    // head lacks -- none, so the head is level.
    get(format!("{REPO}/branches/main"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(branch("main", false))
                .set_delay(delay),
        )
        .mount(&server)
        .await;
    get(format!("{REPO}/branches/{HEAD_WIRE}"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(branch("feature/PAY-231-sepa-retry", false))
                .set_delay(delay),
        )
        .mount(&server)
        .await;
    get(format!("{REPO}/commits"))
        .and(query_param("sha", "main"))
        .and(query_param("not", HEAD_SHA))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!([]))
                .set_delay(delay),
        )
        .mount(&server)
        .await;
    server
}

/// The head branch's name as one escaped path segment.
const HEAD_WIRE: &str = "feature%2FPAY-231-sepa-retry";

/// Gitea's `Branch` record, as `/branches/{name}` answers it.
fn branch(name: &str, protected: bool) -> Value {
    json!({
        "name": name,
        "commit": { "id": HEAD_SHA },
        "protected": protected,
        "required_approvals": 0,
        "effective_branch_protection_name": if protected { name } else { "" },
    })
}

/// Answer `GET p` with `status` and `body`, over the fake's own answer.
async fn answer(server: &MockServer, p: String, status: u16, body: Value) {
    Mock::given(method("GET"))
        .and(path(p))
        .respond_with(ResponseTemplate::new(status).set_body_json(body))
        .with_priority(2)
        .mount(server)
        .await;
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

fn facts_of(section: &ViewSection) -> &[Fact] {
    let Block::Facts { facts } = &section.blocks[0] else {
        panic!("{} opens on facts: {section:#?}", section.id);
    };
    facts
}

async fn paths(server: &MockServer) -> Vec<String> {
    server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .map(|r| r.url.path().to_owned())
        .collect()
}

#[tokio::test]
async fn a_pull_request_view_is_overview_files_commits_and_conversation() {
    let server = gitea(open_pull(), reviews()).await;
    let view = source(&server)
        .view(PR, None)
        .await
        .expect("the read succeeds")
        .expect("Gitea draws a pull request");

    let tabs: Vec<_> = view
        .sections
        .iter()
        .map(|s| (s.id.as_str(), s.title.as_str(), s.count, s.deferred))
        .collect();
    assert_eq!(
        tabs,
        [
            ("overview", "Overview", None, false),
            ("files", "Files", Some(2), true),
            ("commits", "Commits", Some(2), false),
            ("conversation", "Conversation", Some(10), false),
        ]
    );

    let overview = section(&view, "overview");
    let facts: Vec<_> = facts_of(overview)
        .iter()
        .map(|f| (f.label.as_str(), f.value.as_str(), f.tone))
        .collect();
    assert_eq!(
        facts,
        [
            ("State", "open", Some(Tone::Info)),
            ("Author", "mara.lindqvist", None),
            ("Branches", "feature/PAY-231-sepa-retry → main", None),
            (
                "Mergeable",
                "no: Gitea is still checking whether this can merge, or it conflicts with main",
                Some(Tone::Warn)
            ),
            // #994: what *Ready to merge?* reads without taking the sentence
            // apart. No protection here, so no approval is required.
            ("Approvals", "none required", Some(Tone::Ok)),
            ("Conflicts", "conflicts with main", Some(Tone::Warn)),
            ("Created", "2026-08-21 17:41 +00:00", None),
            ("Updated", "2026-08-22 10:20 +00:00", None),
            ("Review", "approved by priya.nair", Some(Tone::Ok)),
            ("Review", "requested from jonas.becker", Some(Tone::Muted)),
            ("Review", "approved by olu", Some(Tone::Ok)),
            ("Review", "commented by sam", None),
            ("Review", "changes requested by lee", Some(Tone::Warn)),
        ]
    );
    assert_eq!(
        overview.blocks[1],
        Block::Text {
            text: "Refs PAY-231\n\n<b>not markup</b>".into(),
            markdown: true,
        },
        "the description, as text"
    );

    // Files is deferred: a stub, and the whole-view read never asked for the
    // diff.
    assert!(section(&view, "files").blocks.is_empty());
    let asked = paths(&server).await;
    assert!(
        !asked.iter().any(|p| p.ends_with(".diff")),
        "the first read asked for the diff: {asked:?}"
    );

    let commits = &section(&view, "commits").blocks;
    assert_eq!(
        commits.len(),
        1,
        "a whole listing says nothing more: {commits:#?}"
    );
    let Block::Entities { title, rows } = &commits[0] else {
        panic!("commits are an entity list: {view:#?}");
    };
    assert_eq!(title, &None);
    assert_eq!(
        rows,
        &[
            ViewRow {
                entity_id: Some(format!("gitea:tidewater/payout-service@{HEAD_SHA}")),
                title: "PAY-231: jitter in backoff".into(),
                meta: Some("Mara Lindqvist · 2026-08-22".into()),
                tone: None,
                chip: Some("c90d11a3f5".into()),
                url: None,
                commit: None,
                author: Some("Mara Lindqvist".into()),
            },
            ViewRow {
                entity_id: Some(format!("gitea:tidewater/payout-service@{FIRST_SHA}")),
                title: "PAY-231: retry SEPA payouts on transient PSP errors".into(),
                meta: Some("Mara Lindqvist · 2026-08-21".into()),
                tone: None,
                chip: Some("7be0e4c1d2".into()),
                url: Some(format!(
                    "https://gitea.example/tidewater/payout-service/commit/{FIRST_SHA}"
                )),
                commit: None,
                author: Some("Mara Lindqvist".into()),
            },
        ]
    );

    let conversation = &section(&view, "conversation").blocks;
    let drawn: Vec<_> = conversation
        .iter()
        .map(|b| match b {
            Block::Facts { facts } => facts
                .iter()
                .map(|f| format!("{}={}", f.label, f.value))
                .collect::<Vec<_>>()
                .join(" "),
            Block::Text { text, markdown } => format!("text({markdown}): {text}"),
            other => panic!("a conversation is facts and text: {other:?}"),
        })
        .collect();
    assert_eq!(
        drawn,
        [
            "rae=2026-08-22 08:00 +00:00 Review=approved",
            // 10:00 at +02:00 is 08:00 UTC: ordered by the instant, drawn
            // with the offset the server sent; a tie keeps Gitea's order.
            "sam=2026-08-22 10:00 +02:00 Review=commented",
            "rae=2026-08-22 08:30 +00:00 Review=changes requested, dismissed",
            "priya.nair=2026-08-22 09:00 +00:00 Review=changes requested",
            "text(true): Bound the jitter.",
            "jonas.becker=2026-08-22 09:30 +00:00",
            "text(true): Should the jitter be bounded? <i>+/-20 %</i> feels wide.",
            "mara.lindqvist=2026-08-22 10:20 +00:00",
            "text(true): Bounded to +/-10 % in c90d11.",
            "priya.nair=2026-08-22 11:00 +00:00 Review=approved",
            "olu=2026-08-22 11:05 +00:00 Review=approved",
            "olu=2026-08-22 11:10 +00:00 Review=commented",
            "text(true): nit: name it `jitter_bound`",
            "lee=2026-08-22 12:00 +00:00 Review=changes requested",
        ],
        "reviews among the comments, in time order; a draft and a review request are not \
         part of the conversation"
    );
}

// -- line comments on the diff (issue #709) ----------------------------------

/// A pull request that changes one line of one file: old line 2 removed, new
/// line 2 added in its place, lines 1 and 3 kept.
const CHANGED_DIFF: &str = "diff --git a/src/sepa/retry.rs b/src/sepa/retry.rs
index 1111111..2222222 100644
--- a/src/sepa/retry.rs
+++ b/src/sepa/retry.rs
@@ -1,3 +1,3 @@
 pub fn backoff() -> u64 {
-    30
+    30 + jitter()
 }
";

/// One of Gitea's `PullReviewComment`s, as `/reviews/{id}/comments` answers it
/// (shape taken from the real 1.27.3 server, #709): `position` is the new
/// side's line and `original_position` the old side's, the other `0`;
/// `diff_hunk` is the diff up to and including the commented line, as it was
/// when the comment was made, and `commit_id` the head it was made on (#2318).
fn line_comment(who: &str, at: &str, new: u32, old: u32, hunk_tail: &str, body: &str) -> Value {
    json!({
        "user": { "login": who },
        "created_at": at,
        "path": "src/sepa/retry.rs",
        "position": new,
        "original_position": old,
        "diff_hunk": format!("@@ -1,3 +1,3 @@\n pub fn backoff() -> u64 {{\n{hunk_tail}"),
        "commit_id": FIRST_SHA,
        "body": body,
    })
}

/// A Gitea answering the *Files* tab of `pull`: [`CHANGED_DIFF`], and three
/// reviews -- Priya's request for changes with two line comments, Olu's
/// comment with four (one on a file the diff no longer holds), and Kai's draft (`PENDING`), whose comment is nobody's
/// yet -- whose comments are answered by review id.
async fn gitea_with_line_comments(pull: Value) -> MockServer {
    let server = MockServer::builder().start().await;
    let get = |p: String| {
        Mock::given(method("GET"))
            .and(path(p))
            .and(header("Authorization", format!("token {TOKEN}").as_str()))
    };
    let reviews = json!([
        { "id": 21, "user": { "login": "priya.nair" }, "state": "REQUEST_CHANGES",
          "submitted_at": "2026-08-22T09:00:00Z", "body": "", "comments_count": 2 },
        { "id": 22, "user": { "login": "jonas.becker" }, "state": "APPROVED",
          "submitted_at": "2026-08-22T09:10:00Z", "body": "", "comments_count": 0 },
        { "id": 23, "user": { "login": "olu" }, "state": "COMMENT",
          "submitted_at": "2026-08-22T11:00:00Z", "body": "", "comments_count": 4 },
        { "id": 24, "user": { "login": "kai" }, "state": "PENDING", "body": "",
          "comments_count": 1 }
    ]);
    let mut on_dropped_file = line_comment(
        "olu",
        "2026-08-22T11:00:00Z",
        7,
        0,
        "+    loop {}",
        "A second retry loop?",
    );
    on_dropped_file["path"] = json!("src/sepa/legacy.rs");
    on_dropped_file["id"] = json!(204);
    // Gitea's comment ids (#2277), and Olu's resolve of Priya's thread on
    // new line 2, which Gitea keeps on the comment that opened it.
    let with_id = |mut c: Value, id: u64| {
        c["id"] = json!(id);
        c
    };
    let mut opened = with_id(
        line_comment(
            "priya.nair",
            "2026-08-22T09:00:00Z",
            2,
            0,
            "-    30\n+    30 + jitter()",
            "Bound the jitter.",
        ),
        101,
    );
    opened["resolver"] = json!({ "login": "olu" });
    let by_review = [
        (
            21,
            json!([
                opened,
                with_id(
                    line_comment(
                        "priya.nair",
                        "2026-08-22T09:00:00Z",
                        0,
                        2,
                        "-    30",
                        "Why drop the <b>constant</b>?"
                    ),
                    102
                ),
            ]),
        ),
        (
            23,
            json!([
                // A reply on Priya's line, later.
                with_id(
                    line_comment(
                        "olu",
                        "2026-08-22T11:00:00Z",
                        2,
                        0,
                        "-    30\n+    30 + jitter()",
                        "Agreed: `±10 %`."
                    ),
                    201
                ),
                // Written on a new line 3 that read `    35`; it reads `}` now.
                with_id(
                    line_comment(
                        "olu",
                        "2026-08-22T11:00:00Z",
                        3,
                        0,
                        "-    30\n+    35",
                        "Why 35?"
                    ),
                    202
                ),
                // A line the diff no longer has at all.
                with_id(
                    line_comment(
                        "olu",
                        "2026-08-22T11:00:00Z",
                        40,
                        0,
                        "+    gone",
                        "And this?"
                    ),
                    203
                ),
                // A file a later push dropped from the pull request.
                on_dropped_file,
            ]),
        ),
        (
            24,
            json!([line_comment(
                "kai",
                "2026-08-22T12:00:00Z",
                1,
                0,
                "",
                "draft"
            )]),
        ),
    ];
    get(format!("{REPO}/pulls/142"))
        .respond_with(ResponseTemplate::new(200).set_body_json(pull))
        .mount(&server)
        .await;
    get(format!("{REPO}/pulls/142/reviews"))
        .respond_with(ResponseTemplate::new(200).set_body_json(reviews))
        .mount(&server)
        .await;
    get(format!("{REPO}/pulls/142.diff"))
        .respond_with(ResponseTemplate::new(200).set_body_string(CHANGED_DIFF))
        .mount(&server)
        .await;
    for (id, comments) in by_review {
        get(format!("{REPO}/pulls/142/reviews/{id}/comments"))
            .respond_with(ResponseTemplate::new(200).set_body_json(comments))
            .mount(&server)
            .await;
    }
    server
}

/// The hunk [`line_comment`] sends, as the adapter answers it: numbered from
/// the commented line, its last (#2318), so its first line is `first` on both
/// sides, then `tail` as (kind, old number, new number, text).
fn at_first(
    header: &str,
    first: u32,
    tail: &[(DiffLineKind, Option<u32>, Option<u32>, &str)],
) -> Hunk {
    let mut lines = vec![DiffLine {
        kind: DiffLineKind::Context,
        old: Some(first),
        new: Some(first),
        text: "pub fn backoff() -> u64 {".into(),
    }];
    lines.extend(tail.iter().map(|&(kind, old, new, text)| DiffLine {
        kind,
        old,
        new,
        text: text.into(),
    }));
    Hunk {
        header: header.into(),
        lines,
    }
}

fn said(author: &str, at: &str, body: &str) -> LineComment {
    LineComment {
        author: author.into(),
        body: body.into(),
        at: Some(at.into()),
        author_name: None,
    }
}

/// Workflow 6 of spec #701 (#709): the *Files* tab places each review's line
/// comments on the line they were written on, by side -- a removed line's on
/// the old side, an added line's on the new -- one thread per line with the
/// replies in time order. A comment whose line is gone from the diff, or holds
/// another text since a later push, is outdated: drawn apart, never on a line
/// it was not written about. One on a file the diff no longer holds is
/// outdated too and kept in the diff's own list, never dropped. A draft
/// review's comments are nobody's yet, and a review with none is not asked
/// for them.
#[tokio::test]
async fn line_comments_sit_on_their_lines_and_outdated_ones_apart() {
    let server = gitea_with_line_comments(open_pull()).await;
    let view = source(&server)
        .view(PR, Some("files"))
        .await
        .unwrap()
        .expect("drawn");
    let Block::Diff { files, gone, .. } = &view.sections[0].blocks[0] else {
        panic!("the files tab is a diff: {view:#?}");
    };
    assert_eq!(
        gone,
        &[FileThread {
            path: "src/sepa/legacy.rs".into(),
            thread: LineThread {
                side: ReviewSide::New,
                line: 7,
                outdated: true,
                comments: vec![said("olu", "2026-08-22T11:00:00Z", "A second retry loop?")],
                id: Some("204".into()),
                resolved_by: None,
                replies: false,
                commit: Some(FIRST_SHA.into()),
                hunk: Some(at_first(
                    "@@ -6,1 +6,2 @@",
                    6,
                    &[(DiffLineKind::Add, None, Some(7), "    loop {}")]
                )),
                resolved_by_name: None,
            },
        }],
        "{view:#?}"
    );
    assert_eq!(
        files[0].threads,
        [
            LineThread {
                side: ReviewSide::Old,
                line: 2,
                outdated: false,
                comments: vec![said(
                    "priya.nair",
                    "2026-08-22T09:00:00Z",
                    "Why drop the <b>constant</b>?"
                )],
                id: Some("102".into()),
                resolved_by: None,
                replies: true,
                commit: None,
                hunk: None,
                resolved_by_name: None,
            },
            LineThread {
                side: ReviewSide::New,
                line: 2,
                outdated: false,
                comments: vec![
                    said("priya.nair", "2026-08-22T09:00:00Z", "Bound the jitter."),
                    said("olu", "2026-08-22T11:00:00Z", "Agreed: `±10 %`."),
                ],
                // The opening comment's id and its resolver (#2277).
                id: Some("101".into()),
                resolved_by: Some("olu".into()),
                replies: true,
                commit: None,
                hunk: None,
                resolved_by_name: None,
            },
            LineThread {
                side: ReviewSide::New,
                line: 3,
                outdated: true,
                comments: vec![said("olu", "2026-08-22T11:00:00Z", "Why 35?")],
                // Outdated: Gitea would place a reply on today's line 3.
                id: Some("202".into()),
                resolved_by: None,
                replies: false,
                commit: Some(FIRST_SHA.into()),
                hunk: Some(at_first(
                    "@@ -2,2 +2,2 @@",
                    2,
                    &[
                        (DiffLineKind::Del, Some(3), None, "    30"),
                        (DiffLineKind::Add, None, Some(3), "    35"),
                    ]
                )),
                resolved_by_name: None,
            },
            LineThread {
                side: ReviewSide::New,
                line: 40,
                outdated: true,
                comments: vec![said("olu", "2026-08-22T11:00:00Z", "And this?")],
                id: Some("203".into()),
                resolved_by: None,
                replies: false,
                commit: Some(FIRST_SHA.into()),
                hunk: Some(at_first(
                    "@@ -39,1 +39,2 @@",
                    39,
                    &[(DiffLineKind::Add, None, Some(40), "    gone")]
                )),
                resolved_by_name: None,
            },
        ],
        "{view:#?}"
    );
    let asked = paths(&server).await;
    for unasked in [22, 24] {
        assert!(
            !asked.contains(&format!("{REPO}/pulls/142/reviews/{unasked}/comments")),
            "review {unasked} was asked for line comments: {asked:?}"
        );
    }
}

/// Resolve is offered where the server resolves threads (#2277): Gitea
/// 1.27.3 does, Forgejo 17 has no endpoint for it (405, the fact note of
/// 2026-10-30), and says what it is in its version.
#[tokio::test]
async fn resolve_is_offered_on_gitea_and_not_on_forgejo() {
    for (version, resolve) in [
        ("1.27.3", Some("resolve_thread".to_owned())),
        ("17.0.0+gitea-1.22.0", None),
    ] {
        let server = gitea_with_line_comments(open_pull()).await;
        Mock::given(method("GET"))
            .and(path("/api/v1/version"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "version": version })))
            .mount(&server)
            .await;
        let view = source(&server)
            .view(PR, Some("files"))
            .await
            .unwrap()
            .unwrap();
        let Block::Diff { commentable, .. } = &view.sections[0].blocks[0] else {
            panic!("a diff: {view:#?}");
        };
        assert_eq!(
            commentable.as_ref().and_then(|c| c.resolve.clone()),
            resolve,
            "{version}"
        );
    }
}

/// A tab name the pull request's view does not have is refused, and so is a
/// pull request Gitea will not give: a failed read, never an empty view.
#[tokio::test]
async fn an_unknown_tab_and_a_refused_read_are_errors() {
    let server = gitea(open_pull(), reviews()).await;
    let source = source(&server);
    let refused = source.view(PR, Some("diff")).await;
    assert!(
        matches!(refused, Err(SourceError::Protocol { ref message, .. }) if message.contains("diff")),
        "{refused:?}"
    );
    let missing = source
        .view("gitea:tidewater/payout-service#999", None)
        .await;
    assert!(
        matches!(
            missing,
            Err(SourceError::Protocol {
                status: Some(404),
                ..
            })
        ),
        "{missing:?}"
    );
}

/// The toolbar's action for `write_op` -- found by op rather than by place,
/// so the order the toolbar grows in (#705-#708) does not move these tests.
fn action(view: &SourceView, write_op: &str) -> ViewAction {
    no_fixed_value_is_a_field(view);
    view.actions
        .iter()
        .find(|a| a.write_op == write_op)
        .cloned()
        .unwrap_or_else(|| panic!("no {write_op} in the toolbar: {view:#?}"))
}

/// The toolbar's action labelled `label`: two actions share `submit_review`.
fn labelled(view: &SourceView, label: &str) -> ViewAction {
    no_fixed_value_is_a_field(view);
    view.actions
        .iter()
        .find(|a| a.label == label)
        .cloned()
        .unwrap_or_else(|| panic!("no {label} in the toolbar: {view:#?}"))
}

/// A fixed value is never also a field (the #705 ruling): the reader could
/// otherwise type over what the source fixed, and which wins would be the
/// shell's guess.
fn no_fixed_value_is_a_field(view: &SourceView) {
    for action in &view.actions {
        for name in action.values.keys() {
            assert!(
                !action.fields.iter().any(|f| &f.name == name),
                "{}: {name:?} is both fixed and asked for",
                action.label
            );
        }
    }
}

// -- Landing: the merge's reasons, its delete flag, Update branch… (#708) ----

/// An open pull request Gitea says it can merge, everything else as `pull`.
fn mergeable_pull() -> Value {
    let mut pull = open_pull();
    pull["mergeable"] = json!(true);
    pull
}

/// `main` protected by a rule with `rule`'s fields (Gitea's
/// `BranchProtection`), requiring no approvals.
async fn protect_main_with(server: &MockServer, rule: Value) {
    answer(
        server,
        format!("{REPO}/branches/main"),
        200,
        branch("main", true),
    )
    .await;
    let mut protection = json!({ "rule_name": "main", "required_approvals": 0 });
    protection
        .as_object_mut()
        .unwrap()
        .extend(rule.as_object().unwrap().clone());
    answer(
        server,
        format!("{REPO}/branch_protections/main"),
        200,
        protection,
    )
    .await;
}

/// Answer the head commit's combined status with `statuses` (Gitea's
/// `CommitStatus`, its state in `status`).
async fn head_statuses(server: &MockServer, statuses: Value) {
    answer(
        server,
        format!("{REPO}/commits/{HEAD_SHA}/status"),
        200,
        json!({ "sha": HEAD_SHA, "statuses": statuses }),
    )
    .await;
}

fn status(context: &str, state: &str) -> Value {
    json!({ "context": context, "status": state })
}

/// Gitea's required status checks (`enable_status_check`, its contexts
/// glob patterns), as its `MergeRequiredContextsCommitStatus` decides them
/// (#721): each required context must have reported on the head commit and
/// every one matched must be a success; with no contexts named, every status
/// reported must be, and at least one must have. *Merge…* names what failed,
/// what is pending and what never reported.
#[tokio::test]
async fn required_status_checks_block_until_they_pass() {
    let cases = [
        (
            "required and passed",
            json!(["ci/build"]),
            json!([status("ci/build", "success"), status("ci/lint", "failure")]),
            None,
        ),
        (
            "required and failed",
            json!(["ci/build"]),
            json!([status("ci/build", "failure")]),
            Some("Required check ci/build failed"),
        ),
        (
            "an error and a warning are failures too",
            json!(["ci/*"]),
            json!([status("ci/build", "error"), status("ci/lint", "warning")]),
            Some("Required checks ci/build failed, ci/lint failed"),
        ),
        (
            "never reported",
            json!(["ci/build"]),
            json!([]),
            Some("Required check ci/build has not reported"),
        ),
        (
            "a glob, one of its matches still pending",
            json!(["ci/*"]),
            json!([status("ci/build", "success"), status("ci/lint", "pending")]),
            Some("Required check ci/lint is pending"),
        ),
        (
            "a state Gitea sent null is pending, and a null context reads",
            json!(["ci/build"]),
            json!([{ "context": "ci/build", "status": null }, { "context": null, "status": "success" }]),
            Some("Required check ci/build is pending"),
        ),
        (
            "a skipped check passes",
            json!(["ci/*"]),
            json!([status("ci/build", "success"), status("ci/docs", "skipped")]),
            None,
        ),
        (
            "no contexts named: every status must pass",
            json!([]),
            json!([status("deploy", "success"), status("ci/lint", "error")]),
            Some("Required check ci/lint failed"),
        ),
        (
            "no contexts named and nothing reported",
            json!([]),
            json!([]),
            Some("Required checks have not reported"),
        ),
    ];
    for (what, contexts, statuses, reason) in cases {
        let server = gitea(mergeable_pull(), json!([])).await;
        protect_main_with(
            &server,
            json!({ "enable_status_check": true, "status_check_contexts": contexts }),
        )
        .await;
        head_statuses(&server, statuses).await;
        let view = source(&server).view(PR, None).await.unwrap().unwrap();
        assert_eq!(
            action(&view, "merge_pull_request").disabled.as_deref(),
            reason,
            "{what}"
        );
        // *Checks* and *Merge…* are drawn from one read of the head's
        // statuses, not one each.
        let status_reads = paths(&server)
            .await
            .iter()
            .filter(|p| **p == format!("{REPO}/commits/{HEAD_SHA}/status"))
            .count();
        assert_eq!(status_reads, 1, "{what}: the head's statuses read once");
    }
}

// -- Comment… and the review actions (issue #705) ----------------------------

// -- Edit…, Close and Reopen (issue #706) ------------------------------------

/// *Edit…* as the toolbar draws it: the title one required line, the
/// description a long text, both prefilled with what Gitea holds today, so
/// the shell can send only what the reader changed (the #706 ruling).
fn edit_action(title: &str, body: Option<&str>) -> ViewAction {
    ViewAction {
        fields: vec![
            ActionField {
                value: Some(title.to_owned()),
                required: true,
                ..ActionField::new(
                    "title",
                    "Title",
                    FieldKind::Text {
                        suggestions: vec![],
                    },
                )
            },
            ActionField {
                value: body.map(str::to_owned),
                ..ActionField::new("body", "Description", FieldKind::LongText)
            },
        ],
        ..ViewAction::new("edit_pull_request", "Edit…")
    }
}

/// The description is prefilled exactly as Gitea holds it -- trailing
/// newline included -- or the shell would read an untouched one as changed
/// and send it back; a pull request with none prefills nothing.
#[tokio::test]
async fn the_edit_is_prefilled_with_the_description_as_gitea_holds_it() {
    let mut trailing = open_pull();
    trailing["body"] = json!("Refs PAY-231\r\n");
    let mut none = open_pull();
    none["body"] = Value::Null;
    for (pull, body) in [(trailing, Some("Refs PAY-231\r\n")), (none, None)] {
        let server = gitea(pull, json!([])).await;
        let view = source(&server).view(PR, None).await.unwrap().unwrap();
        assert_eq!(
            labelled(&view, "Edit…"),
            edit_action("SEPA retry with exponential backoff", body)
        );
    }
}

/// A file the ceiling cut (#709, #2269): a comment on a line past the cut is not called
/// outdated -- the line may be there, unshown -- while one on a shown line
/// still sits on it.
#[tokio::test]
async fn a_comment_past_a_files_cut_is_not_called_outdated() {
    let lines = knobas_source::diff::MAX_LINES_PER_VIEW + 100;
    let mut diff = format!(
        "diff --git a/big.txt b/big.txt\nnew file mode 100644\nindex 0000000..1111111\n\
         --- /dev/null\n+++ b/big.txt\n@@ -0,0 +1,{lines} @@\n"
    );
    for n in 1..=lines {
        diff.push_str(&format!("+line {n}\n"));
    }
    let server = MockServer::builder().start().await;
    let reviews = json!([{ "id": 41, "user": { "login": "olu" }, "state": "COMMENT",
                           "submitted_at": "2026-08-22T11:00:00Z", "comments_count": 2 }]);
    let comment = |line: usize| {
        json!({ "user": { "login": "olu" }, "created_at": "2026-08-22T11:00:00Z",
                "path": "big.txt", "position": line, "original_position": 0,
                "diff_hunk": format!("@@ -0,0 +1,{line} @@\n+line {line}"), "body": format!("on {line}") })
    };
    for (p, answer) in [
        (
            format!("{REPO}/pulls/142"),
            ResponseTemplate::new(200).set_body_json(open_pull()),
        ),
        (
            format!("{REPO}/pulls/142/reviews"),
            ResponseTemplate::new(200).set_body_json(reviews),
        ),
        (
            format!("{REPO}/pulls/142.diff"),
            ResponseTemplate::new(200).set_body_string(diff),
        ),
        (
            format!("{REPO}/pulls/142/reviews/41/comments"),
            ResponseTemplate::new(200).set_body_json(json!([comment(3), comment(lines)])),
        ),
    ] {
        Mock::given(method("GET"))
            .and(path(p))
            .respond_with(answer)
            .mount(&server)
            .await;
    }
    let view = source(&server)
        .view(PR, Some("files"))
        .await
        .unwrap()
        .unwrap();
    let Block::Diff { files, .. } = &view.sections[0].blocks[0] else {
        panic!("a diff: {view:#?}");
    };
    assert!(files[0].truncated, "the fixture is past the cap");
    let threads: Vec<(u32, bool)> = files[0]
        .threads
        .iter()
        .map(|t| (t.line, t.outdated))
        .collect();
    assert_eq!(threads, [(3, false), (lines as u32, false)]);
}

/// An outdated comment as Gitea 1.27.3 answered it live (#2318): its hunk with
/// a `\ No newline` note, whose `@@` line starts one short on both sides.
/// The thread carries the commit it was written on, and the hunk numbered
/// from the commented line, which Gitea's `position` gives exactly.
#[tokio::test]
async fn an_outdated_threads_hunk_is_numbered_from_its_line() {
    let written_on = "5e2eaee59d13a2ebfeb91a50a5ff3cbc8479b07a";
    let server = MockServer::builder().start().await;
    let reviews = json!([{ "id": 41, "user": { "login": "olu" }, "state": "COMMENT",
                           "submitted_at": "2026-08-22T11:00:00Z", "comments_count": 1 }]);
    let comment = json!({ "id": 7, "user": { "login": "olu" }, "created_at": "2026-08-22T11:00:00Z",
        "path": "README.md", "position": 2, "original_position": 0,
        "commit_id": written_on, "original_commit_id": "",
        "diff_hunk": "@@ -1,3 +1,2 @@\n-\n-Rust\n\\ No newline at end of file\n+reviewed from knobas",
        "body": "say what reviewed it" });
    for (p, answer) in [
        (
            format!("{REPO}/pulls/142"),
            ResponseTemplate::new(200).set_body_json(open_pull()),
        ),
        (
            format!("{REPO}/pulls/142/reviews"),
            ResponseTemplate::new(200).set_body_json(reviews),
        ),
        (
            format!("{REPO}/pulls/142.diff"),
            ResponseTemplate::new(200).set_body_string(CHANGED_DIFF),
        ),
        (
            format!("{REPO}/pulls/142/reviews/41/comments"),
            ResponseTemplate::new(200).set_body_json(json!([comment])),
        ),
    ] {
        Mock::given(method("GET"))
            .and(path(p))
            .respond_with(answer)
            .mount(&server)
            .await;
    }
    let view = source(&server)
        .view(PR, Some("files"))
        .await
        .unwrap()
        .unwrap();
    let Block::Diff { gone, .. } = &view.sections[0].blocks[0] else {
        panic!("a diff: {view:#?}");
    };
    let line = |kind, old, new, text: &str| DiffLine {
        kind,
        old,
        new,
        text: text.into(),
    };
    assert_eq!(gone[0].thread.commit.as_deref(), Some(written_on));
    assert_eq!(
        gone[0].thread.hunk,
        Some(Hunk {
            header: "@@ -2,2 +2,1 @@".into(),
            lines: vec![
                line(DiffLineKind::Del, Some(2), None, ""),
                line(DiffLineKind::Del, Some(3), None, "Rust"),
                line(DiffLineKind::Add, None, Some(2), "reviewed from knobas"),
            ],
        }),
        "{view:#?}"
    );
}

// -- Checks (issue #710) -----------------------------------------------------

// -- the source action (#1194, ADR-0029) -------------------------------------

// -- what the token may write (issue #2030) ----------------------------------

const SCOPE_REFUSAL: &str = "token does not have at least one of required scope(s)";

/// Each toolbar action's label and reason, the ones in `refused` replaced by
/// `reason` and every other as `drawn` has it.
fn expected(drawn: &SourceView, refused: &[&str], reason: &str) -> Vec<(String, Option<String>)> {
    drawn
        .actions
        .iter()
        .map(|a| {
            let why = if refused.contains(&a.label.as_str()) {
                Some(reason.to_owned())
            } else {
                a.disabled.clone()
            };
            (a.label.clone(), why)
        })
        .collect()
}

fn reasons(view: &SourceView) -> Vec<(String, Option<String>)> {
    view.actions
        .iter()
        .map(|a| (a.label.clone(), a.disabled.clone()))
        .collect()
}

/// Issue #2030, against the measured answers (`view::grants`): a token
/// without `write:issue` cannot comment or label, which go through the
/// issue of the same index, and may still review and merge; one without
/// `write:repository` may do neither, and its diff takes no line comments;
/// an account that may not push cannot merge and may still comment and
/// review. Where Gitea gives no verdict the view is as the entity drew it.
#[tokio::test]
async fn what_the_token_may_not_write_is_drawn_disabled_saying_why() {
    let plain = gitea(open_pull(), reviews()).await;
    let drawn = source(&plain).view(PR, None).await.unwrap().unwrap();
    let labels: Vec<&str> = drawn.actions.iter().map(|a| a.label.as_str()).collect();
    assert!(
        labels.contains(&"Comment…") && labels.contains(&"Merge…"),
        "{labels:?}"
    );

    let no_issue = gitea(open_pull(), reviews()).await;
    write_probe(
        &no_issue,
        format!("{REPO}/branches"),
        422,
        "[BranchName]: Required",
    )
    .await;
    write_probe(&no_issue, format!("{REPO}/issues"), 403, SCOPE_REFUSAL).await;
    let view = source(&no_issue).view(PR, None).await.unwrap().unwrap();
    assert_eq!(
        reasons(&view),
        expected(
            &drawn,
            &["Comment…", "Add label…"],
            "This token cannot write: it lacks the write:issue scope"
        )
    );

    let read_only = gitea(open_pull(), reviews()).await;
    write_probe(&read_only, format!("{REPO}/branches"), 403, SCOPE_REFUSAL).await;
    write_probe(&read_only, format!("{REPO}/issues"), 403, SCOPE_REFUSAL).await;
    let view = source(&read_only).view(PR, None).await.unwrap().unwrap();
    for (label, why) in reasons(&view) {
        assert!(
            why.as_deref()
                .is_some_and(|w| w.starts_with("This token cannot write: ")),
            "{label}: {why:?}"
        );
    }
    let files = source(&read_only)
        .view(PR, Some("files"))
        .await
        .unwrap()
        .unwrap();
    let Block::Diff { commentable, .. } = &files.sections[0].blocks[0] else {
        panic!("{files:#?}");
    };
    assert_eq!(commentable, &None, "no line comments it cannot send");
    assert_eq!(files.sections[0].count, Some(2), "the diff reads as before");

    let reader = gitea(open_pull(), reviews()).await;
    write_probe(
        &reader,
        format!("{REPO}/branches"),
        403,
        "user should have a permission to write to a repo",
    )
    .await;
    write_probe(&reader, format!("{REPO}/issues"), 422, "[Title]: Required").await;
    let view = source(&reader).view(PR, None).await.unwrap().unwrap();
    assert_eq!(
        reasons(&view),
        expected(
            &drawn,
            &["Merge…"],
            "This account cannot push to this repository"
        )
    );
}

// -- what the token may not read (issue #2042) --------------------------------

/// Only the scope refusal is drawn as a line: a discussion Gitea fails to
/// serve for any other reason fails the view as before, so a blip is never
/// drawn as a pull request nobody commented on (#2042).
#[tokio::test]
async fn a_discussion_gitea_fails_to_serve_fails_the_view() {
    for (status, body) in [
        (500, json!({ "message": "boom" })),
        (403, json!({ "message": "user does not have access" })),
    ] {
        let server = gitea(open_pull(), reviews()).await;
        answer(&server, format!("{REPO}/issues/142/comments"), status, body).await;
        for asked in [None, Some("conversation")] {
            let view = source(&server).view(PR, asked).await;
            assert_eq!(
                view.as_ref().err().and_then(SourceError::status),
                Some(status),
                "{asked:?}: {view:?}"
            );
        }
    }
}

// -- Request… (issue #2303) ---------------------------------------------------

// -- a pull request's diff, kept at what its .diff stands at (#2321) ---------

// -- People by name (the live run on #2479, F-107) ---------------------------

/// **From the mirror's record** (ADR-0042): a pull request opened for the
/// first time is drawn from the record the sync wrote, with no request --
/// its state, author, branches, times and description, and *Files*' count --
/// and says the tabs only Gitea's reads fill are not held. No action.
#[tokio::test]
async fn a_pull_request_is_drawn_from_its_record_with_no_request() {
    let server = MockServer::builder().start().await;
    let source = knobas_source_gitea::build(instance(server.uri(), TOKEN, json!({}))).unwrap();
    let view = source
        .mirror_view(PR, None, &open_pull())
        .expect("a pull request's record draws");
    assert!(
        server
            .received_requests()
            .await
            .unwrap_or_default()
            .is_empty()
    );
    assert!(view.actions.is_empty(), "no write before Gitea is read");
    let ids: Vec<&str> = view.sections.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["overview", "files", "commits", "conversation"]);
    let Block::Facts { facts } = &view.sections[0].blocks[0] else {
        panic!("facts first: {:?}", view.sections[0]);
    };
    let value = |label: &str| {
        facts
            .iter()
            .find(|f| f.label == label)
            .map(|f| f.value.clone())
    };
    assert_eq!(value("State").as_deref(), Some("open"));
    assert_eq!(
        value("Branches").as_deref(),
        Some("feature/PAY-231-sepa-retry → main")
    );
    assert!(
        matches!(&view.sections[0].blocks[1], Block::Text { text, .. } if text.starts_with("Refs PAY-231")),
        "the description"
    );
    assert_eq!(view.sections[1].count, Some(2), "Files' count");
    assert!(
        source
            .mirror_view(PR, Some("files"), &open_pull())
            .is_none()
    );
    assert!(
        source
            .mirror_view(PR, None, &json!({ "not": "a pull request" }))
            .is_none()
    );
}
