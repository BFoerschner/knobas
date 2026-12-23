//! Records dated in the future (#3239): a pull request, an issue or a commit
//! stamped in 2099 must not take its repository's position there, and a position
//! an earlier build left there is not resumed from.
//!
//! The fakes answer with the real time as their `Date` unless a test sets one,
//! and their records are from 2026, so only 2099 is ahead. [`support::Fake`]
//! ignores `since=` on commits, as Forgejo 17 does, so the walk's own filter is
//! what runs. The other forge's filter is in the live suite.

use std::collections::BTreeMap;

use knobas_source::contract::{VecSink, Walking};
use knobas_source::{Source, SyncItem};
use serde_json::{Value, json};

use crate::support::{self, Fake, State, source};
use crate::sync_moving::{
    Moving, World, at, emitted, gitea, position, repository, run, sha, tombstoned,
};

const PAYOUT: &str = "tidewater/payout-service";
const FAR: &str = "2099-01-01T00:00:00Z";
const AHEAD_SHA: &str = "a000000000000000000000000000000000000000";

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Pull,
    Issue,
    Commit,
}

const EVERY: [Kind; 3] = [Kind::Pull, Kind::Issue, Kind::Commit];

impl Kind {
    fn id(self) -> &'static str {
        match self {
            Self::Pull => "pr",
            Self::Issue => "ticket",
            Self::Commit => "commit",
        }
    }

    /// The cursor field that holds this kind's watermark.
    fn mark(self) -> &'static str {
        match self {
            Self::Pull => "pulls_updated_to",
            Self::Issue => "issues_updated_to",
            Self::Commit => "commits_since",
        }
    }

    /// The one that holds what is delivered on that instant.
    fn boundary(self) -> &'static str {
        match self {
            Self::Pull => "pulls_seen_at_watermark",
            Self::Issue => "issues_seen_at_watermark",
            Self::Commit => "commits_at_watermark",
        }
    }

    /// `ahead_owed` where a read of this kind alone is owed.
    fn owed(self) -> Value {
        match self {
            Self::Pull => json!({ "pulls": true }),
            Self::Issue => json!({ "issues": true }),
            Self::Commit => json!({ "commits": true }),
        }
    }
}

/// Push `sha` onto `main`, dated `created`.
fn push(state: &mut State, sha: &str, created: &str) {
    let main = format!("{PAYOUT}@main");
    let history = state.commits.get_mut(&main).expect("main has history");
    history.insert(0, support::commit(sha, "work", created));
    let branches = state.branches.get_mut(PAYOUT).expect("branches");
    let head = branches.iter_mut().find(|b| b["name"] == "main");
    *head.expect("main") = support::branch("main", sha, "work", created);
}

/// One record of `kind` dated in 2099.
fn add_ahead(state: &mut State, kind: Kind) {
    match kind {
        Kind::Pull => {
            let pulls = state.pulls.get_mut(PAYOUT).expect("pull requests");
            pulls.insert(0, support::pull(200, "Imported", "", FAR, 0));
        }
        Kind::Issue => {
            let issues = state.issues.get_mut(PAYOUT).expect("issues");
            issues.insert(0, support::issue(20, "Imported", "open", &[], FAR));
        }
        Kind::Commit => push(state, AHEAD_SHA, FAR),
    }
}

/// An ordinary change of a record the first sync saw, or an ordinary push. The
/// key it arrives under.
fn change(state: &mut State, kind: Kind) -> String {
    let when = "2026-08-23T09:00:00Z";
    match kind {
        Kind::Pull => {
            state.touch_pull(PAYOUT, 142, when);
            "142".to_owned()
        }
        Kind::Issue => {
            state.edit_issue(PAYOUT, 3, |issue| issue["updated_at"] = json!(when));
            "3".to_owned()
        }
        Kind::Commit => {
            let sha = "b".repeat(40);
            push(state, &sha, when);
            sha
        }
    }
}

/// The numbers of the pull requests or tickets handed, or the object ids of the
/// commits, sorted.
fn keys(items: &[SyncItem], kind: Kind) -> Vec<String> {
    let mut keys: Vec<String> = items
        .iter()
        .filter(|item| item.kind == kind.id())
        .map(|item| match kind {
            Kind::Commit => item.payload["sha"].as_str().expect("a sha").to_owned(),
            _ => item.payload["number"].to_string(),
        })
        .collect();
    keys.sort();
    keys
}

fn everything(source_url: String) -> Box<dyn Source> {
    source(source_url, json!({}))
}

/// `cursor` with the repository's entry edited.
fn edited(cursor: &str, edit: impl FnOnce(&mut Value)) -> String {
    let mut cursor: Value = serde_json::from_str(cursor).expect("the cursor is JSON");
    edit(&mut cursor["repos"][PAYOUT]);
    cursor.to_string()
}

/// `cursor` as an earlier build left it once a record dated in 2099 came by.
fn taken_to_2099(cursor: &str, kind: Kind) -> String {
    edited(cursor, |entry| {
        entry[kind.mark()] = json!(FAR);
        let entry = entry.as_object_mut().expect("an entry");
        entry.remove(kind.boundary());
    })
}

/// A full sync of the storyline with one record of `kind` dated ahead, then a
/// real change: the change arrives alone, and the run after it is idle.
async fn one_ahead_silences_nothing(kind: Kind) {
    let mut state = State::tidewater();
    add_ahead(&mut state, kind);
    let fake = Fake::start(&state).await;
    let source = everything(fake.base_url());
    let (first, cursor) = run(&*source, None).await;
    let ahead = if kind == Kind::Commit {
        AHEAD_SHA
    } else if kind == Kind::Pull {
        "200"
    } else {
        "20"
    };
    assert!(keys(&first, kind).contains(&ahead.to_owned()), "{kind:?}");
    let mark = position(&cursor, PAYOUT)[kind.mark()].clone();
    assert!(
        mark.as_str()
            .is_some_and(|mark| mark.starts_with("2026-08-22")),
        "{kind:?}: {mark}"
    );

    let changed = change(&mut state, kind);
    fake.remount(&state).await;
    let (second, cursor) = run(&*source, Some(&cursor)).await;
    assert_eq!(keys(&second, kind), [changed], "{kind:?}");
    let (idle, same) = run(&*source, Some(&cursor)).await;
    assert!(idle.is_empty(), "{kind:?}: {idle:?}");
    assert_eq!(same, cursor, "{kind:?}: an idle run returns its cursor");
}

#[tokio::test]
async fn a_pull_request_dated_ahead_does_not_silence_its_repository() {
    one_ahead_silences_nothing(Kind::Pull).await;
}

#[tokio::test]
async fn an_issue_dated_ahead_does_not_silence_its_repository() {
    one_ahead_silences_nothing(Kind::Issue).await;
}

#[tokio::test]
async fn a_commit_dated_ahead_does_not_silence_its_repository() {
    one_ahead_silences_nothing(Kind::Commit).await;
}

/// The fingerprint decides, as on the watermark's second (#764).
#[tokio::test]
async fn a_record_dated_ahead_is_handed_again_when_it_changes() {
    for (kind, number) in [(Kind::Pull, "200"), (Kind::Issue, "20")] {
        let mut state = State::tidewater();
        add_ahead(&mut state, kind);
        let fake = Fake::start(&state).await;
        let source = everything(fake.base_url());
        let (_, cursor) = run(&*source, None).await;
        match kind {
            Kind::Pull => {
                state.pulls.get_mut(PAYOUT).expect("pulls")[0]["title"] = json!("Renamed");
            }
            _ => state.edit_issue(PAYOUT, 20, |issue| issue["title"] = json!("Renamed")),
        }
        fake.remount(&state).await;
        let (items, cursor) = run(&*source, Some(&cursor)).await;
        assert_eq!(keys(&items, kind), [number], "{kind:?}");
        let (idle, _) = run(&*source, Some(&cursor)).await;
        assert!(idle.is_empty(), "{kind:?}: {idle:?}");
    }
}

/// Edited after the run read the forge's clock, so it is dated after that run's
/// present. The next run knows it, and takes it for the position.
#[tokio::test]
async fn a_record_changed_while_the_run_walks_is_recognised_by_the_next() {
    for kind in [Kind::Pull, Kind::Issue] {
        let mut state = State::tidewater();
        state.answered_at = Some("Sun, 23 Aug 2026 12:00:00 GMT");
        let during = "2026-08-23T12:00:10Z";
        match kind {
            Kind::Pull => state.touch_pull(PAYOUT, 144, during),
            _ => state.edit_issue(PAYOUT, 7, |issue| issue["updated_at"] = json!(during)),
        }
        let fake = Fake::start(&state).await;
        let source = everything(fake.base_url());
        let (_, cursor) = run(&*source, None).await;

        state.answered_at = Some("Sun, 23 Aug 2026 12:05:00 GMT");
        // Something to hand, so the run stores a position.
        match kind {
            Kind::Pull => state.edit_issue(PAYOUT, 3, |i| i["title"] = json!("Renamed")),
            _ => state.touch_pull(PAYOUT, 142, "2026-08-23T11:00:00Z"),
        }
        if kind == Kind::Pull {
            state.edit_issue(PAYOUT, 3, |i| {
                i["updated_at"] = json!("2026-08-23T11:00:00Z")
            });
        }
        fake.remount(&state).await;
        let (items, cursor) = run(&*source, Some(&cursor)).await;
        assert!(keys(&items, kind).is_empty(), "{kind:?}: {items:?}");
        let entry = position(&cursor, PAYOUT);
        assert_eq!(entry[kind.mark()], json!(during), "{kind:?}");
        assert!(entry.get("pulls_seen_ahead").is_none(), "{entry}");
        assert!(entry.get("issues_seen_ahead").is_none(), "{entry}");
    }
}

/// Not once the clock has passed it: the position stands below it until a later push,
/// and that would hand it again.
#[tokio::test]
async fn a_commit_dated_ahead_leaves_the_set_once_the_position_has_reached_it() {
    let mut state = State::tidewater();
    state.answered_at = Some("Sun, 23 Aug 2026 12:00:00 GMT");
    push(&mut state, AHEAD_SHA, "2026-08-24T00:00:00Z");
    let fake = Fake::start(&state).await;
    let source = everything(fake.base_url());
    let (_, cursor) = run(&*source, None).await;
    let known = json!({ AHEAD_SHA: "2026-08-24T00:00:00Z" });
    assert_eq!(position(&cursor, PAYOUT)["commits_seen_ahead"], known);

    state.answered_at = Some("Tue, 25 Aug 2026 12:00:00 GMT");
    state.touch_pull(PAYOUT, 142, "2026-08-25T09:00:00Z");
    fake.remount(&state).await;
    let (items, cursor) = run(&*source, Some(&cursor)).await;
    assert!(keys(&items, Kind::Commit).is_empty(), "{items:?}");
    assert_eq!(position(&cursor, PAYOUT)["commits_seen_ahead"], known);

    let new = "b".repeat(40);
    push(&mut state, &new, "2026-08-25T10:00:00Z");
    fake.remount(&state).await;
    let (items, cursor) = run(&*source, Some(&cursor)).await;
    assert_eq!(keys(&items, Kind::Commit), [new]);
    let entry = position(&cursor, PAYOUT);
    assert!(entry.get("commits_seen_ahead").is_none(), "{entry}");
}

/// The queries of the issue listing, in order.
async fn issue_queries(fake: &Fake) -> Vec<String> {
    let received = fake.server().received_requests().await.unwrap_or_default();
    received
        .iter()
        .filter(|request| request.url.path().ends_with("/issues"))
        .map(|request| request.url.query().unwrap_or_default().to_owned())
        .collect()
}

/// What changed since the position went to 2099 is unread, and it doesn't say
/// since when. So each kind is read again from the top, once.
#[tokio::test]
async fn a_position_past_the_present_is_read_again_from_the_top() {
    for kind in EVERY {
        let state = State::tidewater();
        let fake = Fake::start(&state).await;
        let source = everything(fake.base_url());
        let (first, cursor) = run(&*source, None).await;
        let healthy = position(&cursor, PAYOUT)[kind.mark()].clone();
        fake.remount(&state).await;

        let (again, after) = run(&*source, Some(&taken_to_2099(&cursor, kind))).await;
        assert_eq!(keys(&again, kind), keys(&first, kind), "{kind:?}");
        for other in EVERY.into_iter().filter(|other| *other != kind) {
            assert!(keys(&again, other).is_empty(), "{kind:?}: {other:?}");
        }
        let entry = position(&after, PAYOUT);
        assert_eq!(entry[kind.mark()], healthy, "{kind:?}");
        assert!(entry["ahead_walked_at"].is_string(), "{entry}");
        if kind == Kind::Issue {
            let asked = issue_queries(&fake).await;
            assert!(asked.iter().all(|q| !q.contains("since=")), "{asked:?}");
        }
        let (idle, same) = run(&*source, Some(&after)).await;
        assert!(idle.is_empty(), "{kind:?}: {idle:?}");
        assert_eq!(same, after);
    }
}

// -- a position left alone within the day (#3227) -------------------------------

/// `cursor` a day after the last read for a position past the present.
fn a_day_later(cursor: &str) -> String {
    edited(cursor, |entry| {
        assert!(entry["ahead_walked_at"].is_string(), "{entry}");
        entry["ahead_walked_at"] = json!("2026-08-22T12:00:00Z");
    })
}

/// A run read `kind` again, and the next found its position past the present once
/// more, before the day was over. The position that one left, and the same once the
/// forge's clock has passed it, so that nothing but the debt tells of it.
async fn left_alone(source: &dyn Source, cursor: &str, kind: Kind) -> (String, String) {
    let (_, walked) = run(source, Some(&taken_to_2099(cursor, kind))).await;
    let healthy = position(&walked, PAYOUT);
    assert!(healthy.get("ahead_owed").is_none(), "{healthy}");
    let (idle, left) = run(source, Some(&taken_to_2099(&walked, kind))).await;
    assert!(idle.is_empty(), "{kind:?}: {idle:?}");
    let passed = edited(&left, |entry| {
        for field in [kind.mark(), kind.boundary()] {
            entry[field] = healthy[field].clone();
        }
    });
    (left, passed)
}

/// Two proxies whose clocks differ would otherwise start the read over on every
/// other run. The debt is stored once.
#[tokio::test]
async fn a_second_run_that_leaves_the_position_alone_returns_its_cursor() {
    for kind in EVERY {
        let fake = Fake::start(&State::tidewater()).await;
        let source = everything(fake.base_url());
        let (_, cursor) = run(&*source, None).await;
        let (left, _) = left_alone(&*source, &cursor, kind).await;
        let entry = position(&left, PAYOUT);
        assert_eq!(entry["ahead_owed"], kind.owed());
        assert_eq!(entry[kind.mark()], json!(FAR));
        let (idle, same) = run(&*source, Some(&left)).await;
        assert!(idle.is_empty(), "{kind:?}: {idle:?}");
        assert_eq!(same, left);
    }
}

/// The forge's clock goes back some hours, less than are left of the day.
#[tokio::test]
async fn a_position_a_little_past_the_present_within_the_day_is_not_walked() {
    for kind in EVERY {
        let mut state = State::tidewater();
        let fake = Fake::start(&state).await;
        let source = everything(fake.base_url());
        let (_, cursor) = run(&*source, None).await;
        let (_, walked) = run(&*source, Some(&taken_to_2099(&cursor, kind))).await;
        state.answered_at = Some("Sat, 22 Aug 2026 08:30:00 GMT");
        fake.remount(&state).await;
        let (idle, left) = run(&*source, Some(&walked)).await;
        assert!(idle.is_empty(), "{kind:?}: {idle:?}");
        let (before, after) = (position(&walked, PAYOUT), position(&left, PAYOUT));
        assert_eq!(after[kind.mark()], before[kind.mark()]);
        assert_eq!(after["ahead_walked_at"], before["ahead_walked_at"]);
    }
}

/// What changed below the position until the clock passed it is in no later run
/// but this one.
#[tokio::test]
async fn the_owed_walk_is_made_once() {
    for kind in EVERY {
        let fake = Fake::start(&State::tidewater()).await;
        let source = everything(fake.base_url());
        let (first, cursor) = run(&*source, None).await;
        let (_, passed) = left_alone(&*source, &cursor, kind).await;
        let (idle, same) = run(&*source, Some(&passed)).await;
        assert!(idle.is_empty(), "{kind:?}, the day is not over: {idle:?}");
        assert_eq!(same, passed);

        let (walked, after) = run(&*source, Some(&a_day_later(&passed))).await;
        assert_eq!(keys(&walked, kind), keys(&first, kind), "{kind:?}");
        let entry = position(&after, PAYOUT);
        assert!(entry.get("ahead_owed").is_none(), "{entry}");
        let later = a_day_later(&after);
        let (idle, same) = run(&*source, Some(&later)).await;
        assert!(idle.is_empty(), "{kind:?}: {idle:?}");
        assert_eq!(same, later);
    }
}

#[tokio::test]
async fn the_owed_walk_starts_a_new_day() {
    for kind in EVERY {
        let fake = Fake::start(&State::tidewater()).await;
        let source = everything(fake.base_url());
        let (_, cursor) = run(&*source, None).await;
        let (_, passed) = left_alone(&*source, &cursor, kind).await;
        let (_, after) = run(&*source, Some(&a_day_later(&passed))).await;
        let (idle, left) = run(&*source, Some(&taken_to_2099(&after, kind))).await;
        assert!(idle.is_empty(), "{kind:?}: {idle:?}");
        assert_eq!(position(&left, PAYOUT)["ahead_owed"], kind.owed());
    }
}

#[tokio::test]
async fn a_run_that_hands_a_record_keeps_the_walk_owed() {
    for kind in EVERY {
        let mut state = State::tidewater();
        let fake = Fake::start(&state).await;
        let source = everything(fake.base_url());
        let (first, cursor) = run(&*source, None).await;
        let (_, passed) = left_alone(&*source, &cursor, kind).await;
        let changed = change(&mut state, kind);
        fake.remount(&state).await;
        let (handed, after) = run(&*source, Some(&passed)).await;
        assert_eq!(
            keys(&handed, kind),
            std::slice::from_ref(&changed),
            "{kind:?}"
        );
        assert_eq!(position(&after, PAYOUT)["ahead_owed"], kind.owed());

        let (walked, _) = run(&*source, Some(&a_day_later(&after))).await;
        let mut every = keys(&first, kind);
        every.push(changed);
        every.sort();
        every.dedup();
        assert_eq!(keys(&walked, kind), every, "{kind:?}");
    }
}

#[tokio::test]
async fn only_the_kinds_seen_ahead_are_owed() {
    let state = State::tidewater();
    let fake = Fake::start(&state).await;
    let source = everything(fake.base_url());
    let (first, cursor) = run(&*source, None).await;
    let (_, passed) = left_alone(&*source, &cursor, Kind::Issue).await;
    fake.remount(&state).await;
    let (walked, _) = run(&*source, Some(&a_day_later(&passed))).await;
    let asked = issue_queries(&fake).await;
    assert!(asked.iter().all(|q| !q.contains("since=")), "{asked:?}");
    assert_eq!(keys(&walked, Kind::Issue), keys(&first, Kind::Issue));
    for other in [Kind::Pull, Kind::Commit] {
        assert!(keys(&walked, other).is_empty(), "{other:?}: {walked:?}");
    }
}

#[tokio::test]
async fn a_kind_past_the_present_within_the_day_of_another_kinds_walk_is_owed() {
    let fake = Fake::start(&State::tidewater()).await;
    let source = everything(fake.base_url());
    let (first, cursor) = run(&*source, None).await;
    let (_, walked) = run(&*source, Some(&taken_to_2099(&cursor, Kind::Commit))).await;
    let (idle, left) = run(&*source, Some(&taken_to_2099(&walked, Kind::Issue))).await;
    assert!(idle.is_empty(), "{idle:?}");
    assert_eq!(position(&left, PAYOUT)["ahead_owed"], Kind::Issue.owed());
    let (items, _) = run(&*source, Some(&a_day_later(&left))).await;
    assert_eq!(keys(&items, Kind::Issue), keys(&first, Kind::Issue));
    assert!(keys(&items, Kind::Commit).is_empty(), "{items:?}");
}

// -- a kind that is not read ----------------------------------------------------

/// It is judged by the first run that reads it.
#[tokio::test]
async fn a_kind_that_is_not_read_keeps_its_position_past_the_present() {
    let mut state = State::tidewater();
    let fake = Fake::start(&state).await;
    let (_, cursor) = run(&*everything(fake.base_url()), None).await;
    let past = EVERY
        .into_iter()
        .fold(cursor, |cursor, kind| taken_to_2099(&cursor, kind));
    // The repository's own record changes with it, so the run stores a position.
    state.repos[0]["has_issues"] = json!(false);
    fake.remount(&state).await;
    let nothing = source(
        fake.base_url(),
        json!({ "prs_per_repo": 0, "commits_per_repo": 0 }),
    );
    let (items, after) = run(&*nothing, Some(&past)).await;
    assert_eq!(emitted(&items, "repo").len(), 1, "{items:?}");
    let entry = position(&after, PAYOUT);
    for kind in EVERY {
        assert_eq!(entry[kind.mark()], json!(FAR), "{kind:?}");
    }
    assert!(entry.get("ahead_walked_at").is_none(), "{entry}");
    // The clock may pass the position before the kind is switched on again.
    let every = json!({ "pulls": true, "issues": true, "commits": true });
    assert_eq!(entry["ahead_owed"], every);
}

/// Dropped meanwhile, the position would leave the budget's newest alone.
#[tokio::test]
async fn pull_requests_switched_on_again_are_read_to_the_end() {
    let (server, moving, source, cursor) = pulls_under_a_budget(5).await;
    moving.with(|world| world.repos[0]["description"] = json!("Reworded"));
    let off = gitea(&server, json!({ "prs_per_repo": 0, "commits_per_repo": 0 }));
    let past = taken_to_2099(&cursor, Kind::Pull);
    let (items, after) = run(&*off, Some(&past)).await;
    assert_eq!(items.len(), 1, "{items:?}");
    let (handed, _) = until_idle(&*source, after, Kind::Pull).await;
    assert_eq!(handed, ["1", "2", "3", "4", "5"]);
}

#[tokio::test]
async fn a_refused_issue_listing_keeps_the_issue_position() {
    let mut state = State::tidewater();
    let fake = Fake::start(&state).await;
    let source = everything(fake.base_url());
    let (_, cursor) = run(&*source, None).await;
    let past = edited(&cursor, |entry| entry["issues_updated_to"] = json!(FAR));
    state.issues_status.insert(PAYOUT.to_owned(), 403);
    let changed = change(&mut state, Kind::Pull);
    fake.remount(&state).await;
    let (items, after) = run(&*source, Some(&past)).await;
    assert_eq!(keys(&items, Kind::Pull), [changed]);
    let (before, entry) = (position(&past, PAYOUT), position(&after, PAYOUT));
    for field in ["issues_updated_to", "issues_seen_at_watermark"] {
        assert!(!entry[field].is_null(), "{entry}");
        assert_eq!(entry[field], before[field]);
    }
    assert!(entry.get("ahead_walked_at").is_none(), "{entry}");
    assert_eq!(entry["ahead_owed"], Kind::Issue.owed());
}

/// An issue listing without an end, newest created first. `since=` admits nothing.
struct Endless;

impl wiremock::Respond for Endless {
    fn respond(&self, request: &wiremock::Request) -> wiremock::ResponseTemplate {
        let query: BTreeMap<String, String> = request.url.query_pairs().into_owned().collect();
        let page: u64 = query.get("page").and_then(|p| p.parse().ok()).unwrap_or(1);
        let issues: Vec<Value> = (1..=50)
            .filter(|_| !query.contains_key("since"))
            .map(|n| support::issue((page - 1) * 50 + n, "Old", "open", &[], ENDLESS_AT))
            .collect();
        wiremock::ResponseTemplate::new(200).set_body_json(issues)
    }
}

const ENDLESS_AT: &str = "2026-08-22T09:00:00Z";

async fn without_an_end(fake: &Fake) {
    wiremock::Mock::given(wiremock::matchers::path(format!(
        "/api/v1/repos/{PAYOUT}/issues"
    )))
    .respond_with(Endless)
    .with_priority(1)
    .mount(fake.server())
    .await;
}

/// The position had hidden those issues. A run that fails on them instead would
/// keep every other repository from syncing, on every run.
#[tokio::test]
async fn issues_read_again_past_the_cap_end_there_and_the_run_succeeds() {
    let mut state = State::tidewater().with_elsewhere();
    let fake = Fake::start(&state).await;
    let source = everything(fake.base_url());
    let (_, cursor) = run(&*source, None).await;

    let elsewhere = state.branches.get_mut("elsewhere/unrelated");
    elsewhere.expect("its branches")[0] =
        support::branch("main", &"b".repeat(40), "work", "2026-08-23T09:00:00Z");
    fake.remount(&state).await;
    without_an_end(&fake).await;
    let (items, after) = run(&*source, Some(&taken_to_2099(&cursor, Kind::Issue))).await;
    assert!(keys(&items, Kind::Issue).len() >= 10_000);
    assert_eq!(
        emitted(&items, "branch"),
        ["gitea:elsewhere/unrelated@refs/heads/main"]
    );
    let entry = position(&after, PAYOUT);
    assert_eq!(entry["issues_updated_to"], json!(ENDLESS_AT));

    fake.remount(&state).await;
    without_an_end(&fake).await;
    let (idle, same) = run(&*source, Some(&after)).await;
    assert!(idle.is_empty(), "{}", idle.len());
    assert_eq!(same, after);
    let asked = issue_queries(&fake).await;
    assert!(
        asked.iter().any(|query| query.contains("since=")),
        "{asked:?}"
    );
}

/// The forge's clock is wrong once. Without a position the next run would read that
/// listing as a first sync does, meet the cap and fail, and so would every later one.
#[tokio::test]
async fn issues_read_again_past_the_cap_that_believe_no_stamp_keep_their_position() {
    let mut state = State::tidewater();
    let fake = Fake::start(&state).await;
    let source = source(
        fake.base_url(),
        json!({ "prs_per_repo": 0, "commits_per_repo": 0 }),
    );
    let (_, cursor) = run(&*source, None).await;
    let stood = position(&cursor, PAYOUT);

    state.answered_at = Some("Thu, 01 Jan 1970 00:00:00 GMT");
    fake.remount(&state).await;
    without_an_end(&fake).await;
    let (items, after) = run(&*source, Some(&cursor)).await;
    assert!(keys(&items, Kind::Issue).len() >= 10_000);
    let entry = position(&after, PAYOUT);
    for field in ["issues_updated_to", "issues_seen_at_watermark"] {
        assert!(!entry[field].is_null(), "{field}");
        assert_eq!(entry[field], stood[field]);
    }
    assert_eq!(entry["ahead_owed"], Kind::Issue.owed());
    assert!(entry["ahead_walked_at"].is_string());

    state.answered_at = None;
    fake.remount(&state).await;
    without_an_end(&fake).await;
    let (idle, same) = run(&*source, Some(&after)).await;
    assert!(idle.is_empty(), "{}", idle.len());
    assert_eq!(same, after);
    let asked = issue_queries(&fake).await;
    assert!(asked.iter().all(|q| q.contains("since=")), "{asked:?}");
}

/// Every issue is gone, so the read hands nothing. Not stored, it would be made on
/// every run.
#[tokio::test]
async fn a_read_again_that_hands_nothing_is_stored_once() {
    let mut state = State::tidewater();
    let fake = Fake::start(&state).await;
    let source = source(
        fake.base_url(),
        json!({ "prs_per_repo": 0, "commits_per_repo": 0 }),
    );
    let (_, cursor) = run(&*source, None).await;
    state.issues.insert(PAYOUT.to_owned(), Vec::new());
    fake.remount(&state).await;

    let stored_once = async |cursor: String| {
        let (idle, after) = run(&*source, Some(&cursor)).await;
        assert!(idle.is_empty(), "{idle:?}");
        assert_ne!(after, cursor);
        let (idle, same) = run(&*source, Some(&after)).await;
        assert!(idle.is_empty(), "{idle:?}");
        assert_eq!(same, after);
        after
    };
    let read = stored_once(taken_to_2099(&cursor, Kind::Issue)).await;
    let entry = position(&read, PAYOUT);
    assert!(entry.get("issues_updated_to").is_none(), "{entry}");
    assert!(entry["ahead_walked_at"].is_string(), "{entry}");
    let left = stored_once(taken_to_2099(&read, Kind::Issue)).await;
    assert_eq!(position(&left, PAYOUT)["ahead_owed"], Kind::Issue.owed());
    let paid = stored_once(a_day_later(&left)).await;
    let entry = position(&paid, PAYOUT);
    assert!(entry.get("ahead_owed").is_none(), "{entry}");
}

/// The clock passed the position while nobody read the kind.
#[tokio::test]
async fn a_kind_switched_on_after_the_clock_passed_its_position_is_read_again() {
    let (server, moving, source, cursor) = pulls_under_a_budget(5).await;
    let healthy = position(&cursor, PAYOUT);
    moving.with(|world| world.repos[0]["description"] = json!("Reworded"));
    let off = gitea(&server, json!({ "prs_per_repo": 0, "commits_per_repo": 0 }));
    let (_, left) = run(&*off, Some(&taken_to_2099(&cursor, Kind::Pull))).await;
    let passed = edited(&left, |entry| {
        assert_eq!(entry["ahead_owed"], Kind::Pull.owed());
        for field in [Kind::Pull.mark(), Kind::Pull.boundary()] {
            entry[field] = healthy[field].clone();
        }
    });
    let (handed, _) = until_idle(&*source, passed, Kind::Pull).await;
    assert_eq!(handed, ["1", "2", "3", "4", "5"]);
}

#[tokio::test]
async fn a_first_sync_past_the_issue_cap_still_fails() {
    let fake = Fake::start(&State::tidewater()).await;
    without_an_end(&fake).await;
    let mut sink = VecSink(Vec::new());
    let error = everything(fake.base_url())
        .sync(None, &mut sink)
        .await
        .expect_err("the cap fails the run");
    assert!(
        format!("{error:?}").contains("issues in one repository"),
        "{error:?}"
    );
}

/// The branches and the repository's own record have positions that are no time.
#[tokio::test]
async fn reading_one_kind_again_keeps_the_branches_and_the_other_kinds() {
    let mut state = State::tidewater();
    let fake = Fake::start(&state).await;
    let source = everything(fake.base_url());
    let (_, cursor) = run(&*source, None).await;
    let branches = state.branches.get_mut(PAYOUT).expect("branches");
    branches.retain(|branch| branch["name"] == "main");
    fake.remount(&state).await;

    let mut sink = Walking::default();
    source
        .sync(Some(taken_to_2099(&cursor, Kind::Commit)), &mut sink)
        .await
        .expect("the run succeeds");
    assert!(
        emitted(&sink.items, "branch").is_empty(),
        "{:?}",
        sink.items
    );
    assert!(emitted(&sink.items, "repo").is_empty(), "{:?}", sink.items);
    assert_eq!(tombstoned(&sink.items, "branch").len(), 1);
    assert!(keys(&sink.items, Kind::Pull).is_empty());
    assert!(sink.whole.is_empty(), "{:?}", sink.whole);
}

// -- under the budget ---------------------------------------------------------

/// `n` pull requests a second apart and a budget of two a run, synced in full.
async fn pulls_under_a_budget(n: u64) -> (wiremock::MockServer, Moving, Box<dyn Source>, String) {
    let world = World {
        repos: vec![repository(1, "payout-service", &at(0))],
        pulls: BTreeMap::from([(
            PAYOUT.to_owned(),
            (1..=n).map(|n| pull(n, &second(n))).collect(),
        )]),
        ..World::default()
    };
    let (server, moving) = Moving::start(world).await;
    let source = gitea(&server, json!({ "prs_per_repo": 2, "commits_per_repo": 0 }));
    let (_, cursor) = run(&*source, None).await;
    (server, moving, source, cursor)
}

fn second(n: u64) -> String {
    at(i64::try_from(n).expect("small"))
}

fn pull(n: u64, updated: &str) -> Value {
    support::pull(n, "Work", "", updated, 0)
}

/// What the runs from `cursor` hand until one is idle, and where they end. An idle
/// run may store that a read was made or is owed, and the next returns its cursor.
async fn until_idle(source: &dyn Source, mut cursor: String, kind: Kind) -> (Vec<String>, String) {
    let mut handed = Vec::new();
    for _ in 0..8 {
        let (items, next) = run(source, Some(&cursor)).await;
        if items.is_empty() {
            if next != cursor {
                let (idle, same) = run(source, Some(&next)).await;
                assert!(idle.is_empty(), "{idle:?}");
                assert_eq!(same, next, "stored once");
            }
            handed.sort();
            return (handed, next);
        }
        handed.extend(keys(&items, kind));
        cursor = next;
    }
    panic!("the source never settles: {handed:?}");
}

/// A pull request merged during the silence and beyond the budget would stay
/// open in the mirror, so the walk reads on to the end of the listing.
#[tokio::test]
async fn a_cut_walk_from_a_position_past_the_present_reads_on_to_the_end() {
    let (_server, _moving, source, cursor) = pulls_under_a_budget(5).await;
    let (first, after) = run(&*source, Some(&taken_to_2099(&cursor, Kind::Pull))).await;
    assert_eq!(keys(&first, Kind::Pull), ["4", "5"]);
    let entry = position(&after, PAYOUT);
    assert!(entry.get("pulls_updated_to").is_none(), "{entry}");
    assert_eq!(entry["pulls_catching_up"]["newest"], json!(second(5)));

    let (rest, settled) = until_idle(&*source, after, Kind::Pull).await;
    assert_eq!(rest, ["1", "2", "3"], "each once");
    let entry = position(&settled, PAYOUT);
    assert_eq!(entry["pulls_updated_to"], json!(second(5)));
    assert!(entry.get("pulls_catching_up").is_none(), "{entry}");
}

#[tokio::test]
async fn a_catch_up_never_adopts_a_stamp_past_the_present() {
    let (_server, moving, source, cursor) = pulls_under_a_budget(4).await;
    moving.with(|world| {
        let pulls = world.pulls.get_mut(PAYOUT).expect("pulls");
        for changed in pulls.iter_mut() {
            let n = changed["number"].as_u64().expect("a number");
            changed["updated_at"] = json!(second(1000 + n));
        }
        pulls.push(pull(6, FAR));
    });
    let (first, after) = run(&*source, Some(&cursor)).await;
    assert_eq!(keys(&first, Kind::Pull), ["4", "6"]);
    let entry = position(&after, PAYOUT);
    assert_eq!(entry["pulls_catching_up"]["newest"], json!(second(1004)));
    let (rest, settled) = until_idle(&*source, after, Kind::Pull).await;
    assert_eq!(rest, ["1", "2", "3"], "6 is known all the way");
    let entry = position(&settled, PAYOUT);
    assert_eq!(entry["pulls_updated_to"], json!(second(1004)));
}

/// `cursor` with the catch-up in `field` as an earlier build left it, its `newest`
/// taken from a record dated in 2099.
fn newest_in_2099(cursor: &str, field: &str) -> String {
    edited(cursor, |entry| {
        assert!(entry[field]["newest"].is_string(), "{entry}");
        entry[field]["newest"] = json!(FAR);
    })
}

/// The watermark beside it says what is unread, so nothing below that is read. #1
/// was beyond the budget of the first sync, and never changed.
#[tokio::test]
async fn a_pull_catch_up_whose_newest_is_past_the_present_keeps_its_watermark() {
    let (_server, moving, source, cursor) = pulls_under_a_budget(4).await;
    moving.with(|world| {
        for changed in world.pulls.get_mut(PAYOUT).expect("pulls") {
            let n = changed["number"].as_u64().expect("a number");
            if n > 1 {
                changed["updated_at"] = json!(second(1000 + n));
            }
        }
    });
    let (first, after) = run(&*source, Some(&cursor)).await;
    assert_eq!(keys(&first, Kind::Pull), ["3", "4"]);
    let stored = newest_in_2099(&after, "pulls_catching_up");
    let (rest, settled) = until_idle(&*source, stored, Kind::Pull).await;
    assert_eq!(
        rest,
        ["2", "3", "4"],
        "what the cut walk handed comes again"
    );
    let entry = position(&settled, PAYOUT);
    assert_eq!(entry["pulls_updated_to"], json!(second(1004)));
    assert!(entry.get("ahead_walked_at").is_none(), "{entry}");
}

/// The cut fell among the ones dated ahead. Forgotten, the rest of them are handed
/// again by the walk from the top after.
#[tokio::test]
async fn a_window_walk_remembers_the_records_it_meets_dated_ahead() {
    let (_server, moving, source, cursor) = pulls_under_a_budget(3).await;
    moving.with(|world| {
        let pulls = world.pulls.get_mut(PAYOUT).expect("pulls");
        pulls[0]["updated_at"] = json!(second(1001));
        pulls.extend([
            pull(6, "2099-03-01T00:00:00Z"),
            pull(7, "2099-02-01T00:00:00Z"),
            pull(8, "2099-01-01T00:00:00Z"),
        ]);
    });
    let (handed, _) = until_idle(&*source, cursor, Kind::Pull).await;
    assert_eq!(handed, ["1", "6", "7", "8"], "each once");
}

/// The cut walk met only records dated ahead, so its `newest` is the watermark. The
/// window holds the real changes, in the run that closes it or the one before.
#[tokio::test]
async fn a_catch_up_takes_the_newest_believable_stamp_of_its_window() {
    for changes in [1, 3] {
        let (_server, moving, source, cursor) = pulls_under_a_budget(3).await;
        moving.with(|world| {
            let pulls = world.pulls.get_mut(PAYOUT).expect("pulls");
            for n in 1..=changes {
                let changed = pulls.iter_mut().find(|pull| pull["number"] == n);
                changed.expect("the pull request")["updated_at"] = json!(second(1000 + n));
            }
            pulls.extend([pull(6, FAR), pull(7, "2098-01-01T00:00:00Z")]);
        });
        let (handed, settled) = until_idle(&*source, cursor, Kind::Pull).await;
        let mut expected: Vec<String> = (1..=changes).map(|n| n.to_string()).collect();
        expected.extend(["6".to_owned(), "7".to_owned()]);
        assert_eq!(handed, expected, "each once");
        let entry = position(&settled, PAYOUT);
        assert_eq!(entry["pulls_updated_to"], json!(second(1000 + changes)));
    }
}

/// The forge's clock is set back while the read to the end is under way. #1 is merged
/// then, dated before `newest` and above the window. Taken for the watermark,
/// `newest` would pass over it for good.
#[tokio::test]
async fn a_read_to_the_end_seen_past_the_present_reads_again_what_stood_above_its_window() {
    for (closes_at, the_date) in [
        ("Thu, 01 Oct 2026 11:20:00 GMT", "2026-10-01T11:20:00Z"),
        ("Thu, 01 Oct 2026 12:05:00 GMT", "2026-10-01T12:05:00Z"),
    ] {
        let (_server, moving, source, cursor) = pulls_under_a_budget(5).await;
        let restamp = |n: usize, when: &str, answered_at: &'static str| {
            moving.with(|world| {
                let pulls = world.pulls.get_mut(PAYOUT).expect("pulls");
                pulls[n - 1]["updated_at"] = json!(when);
                world.answered_at = Some(answered_at);
            });
        };
        restamp(5, "2026-10-01T11:59:00Z", "Thu, 01 Oct 2026 12:00:00 GMT");
        let (first, after) = run(&*source, Some(&taken_to_2099(&cursor, Kind::Pull))).await;
        assert_eq!(keys(&first, Kind::Pull), ["4", "5"]);

        restamp(1, "2026-10-01T11:10:00Z", "Thu, 01 Oct 2026 11:15:00 GMT");
        let (next, after) = run(&*source, Some(&after)).await;
        assert_eq!(keys(&next, Kind::Pull), ["2", "3"]);
        let entry = position(&after, PAYOUT);
        assert_eq!(entry["pulls_catching_up"]["newest"], json!(second(4)));

        moving.with(|world| world.answered_at = Some(closes_at));
        let believable = |cursor: &str| {
            let entry = position(cursor, PAYOUT);
            for stored in [
                &entry["pulls_updated_to"],
                &entry["pulls_catching_up"]["newest"],
            ] {
                let believable = stored.as_str().is_none_or(|date| date <= the_date);
                assert!(believable, "{stored} at {closes_at}");
            }
        };
        let (mut rest, mut cursor) = (Vec::new(), after);
        // Two more hand something, and the third is idle.
        for _ in 0..3 {
            let (items, next) = run(&*source, Some(&cursor)).await;
            believable(&next);
            rest.extend(keys(&items, Kind::Pull));
            cursor = next;
        }
        let (idle, same) = run(&*source, Some(&cursor)).await;
        assert!(idle.is_empty(), "{idle:?}");
        assert_eq!(same, cursor);
        rest.sort();
        assert_eq!(rest, ["1", "5"], "{closes_at}");
    }
}

/// Seventy pull requests, two to a page, so one walk reads forty of them. The second
/// cut falls on the first row of page 21, because one opened meanwhile moved every row
/// down. Started over from page 1, the third run would meet the page cap above the
/// window, hand nothing, and so would each one after it.
#[tokio::test]
async fn a_read_to_the_end_goes_on_where_the_cut_fell_on_the_first_row_of_a_deep_page() {
    let world = World {
        cap: Some(2),
        repos: vec![repository(1, "payout-service", &at(0))],
        pulls: BTreeMap::from([(
            PAYOUT.to_owned(),
            (1..=70).map(|n| pull(n, &second(n))).collect(),
        )]),
        ..World::default()
    };
    let (server, moving) = Moving::start(world).await;
    let source = gitea(
        &server,
        json!({ "prs_per_repo": 20, "commits_per_repo": 0 }),
    );
    let (_, cursor) = run(&*source, None).await;
    let (first, after) = run(&*source, Some(&taken_to_2099(&cursor, Kind::Pull))).await;
    assert_eq!(keys(&first, Kind::Pull).len(), 20);

    moving.with(|world| {
        let pulls = world.pulls.get_mut(PAYOUT).expect("pulls");
        pulls.push(pull(71, &second(1000)));
    });
    let (next, after) = run(&*source, Some(&after)).await;
    assert_eq!(keys(&next, Kind::Pull).len(), 20);
    let entry = position(&after, PAYOUT);
    assert_eq!(entry["pulls_catching_up"]["page"], json!(21));
    assert_eq!(entry["pulls_catching_up"]["below"], json!(second(31)));

    let (rest, settled) = until_idle(&*source, after, Kind::Pull).await;
    let mut expected: Vec<String> = (1..=30).chain([71]).map(|n: u64| n.to_string()).collect();
    expected.sort();
    assert_eq!(rest, expected, "each once");
    let entry = position(&settled, PAYOUT);
    assert!(entry.get("pulls_catching_up").is_none(), "{entry}");
}

/// Three pull requests share the cut's second. Deletions above the window shift one
/// unread pull request of that second onto page 1 while page 2 still starts on that
/// second (`first == upper`). Trusting page 2 would miss the one that shifted up;
/// stepping back one page delivers it.
#[tokio::test]
async fn a_catch_up_steps_back_when_its_page_starts_on_the_windows_top() {
    let world = World {
        cap: Some(2),
        repos: vec![repository(1, "payout-service", &at(0))],
        pulls: BTreeMap::from([(
            PAYOUT.to_owned(),
            vec![
                pull(1, &second(1)),
                pull(2, &second(2)),
                pull(3, &second(4)),
                pull(4, &second(4)),
                pull(5, &second(4)),
                pull(6, &second(6)),
                pull(7, &second(7)),
                pull(8, &second(8)),
            ],
        )]),
        ..World::default()
    };
    let (server, moving) = Moving::start(world).await;
    let source = gitea(&server, json!({ "prs_per_repo": 2, "commits_per_repo": 0 }));
    let (_, cursor) = run(&*source, None).await;
    let (first, after) = run(&*source, Some(&taken_to_2099(&cursor, Kind::Pull))).await;
    assert_eq!(keys(&first, Kind::Pull), ["7", "8"]);

    let (next, after) = run(&*source, Some(&after)).await;
    assert_eq!(keys(&next, Kind::Pull), ["5", "6"]);
    let entry = position(&after, PAYOUT);
    assert_eq!(entry["pulls_catching_up"]["page"], json!(2));
    assert_eq!(entry["pulls_catching_up"]["below"], json!(second(4)));

    moving.with(|world| {
        let pulls = world.pulls.get_mut(PAYOUT).expect("pulls");
        pulls.retain(|pr| pr["number"].as_u64().is_some_and(|n| n <= 5));
    });
    let (rest, settled) = until_idle(&*source, after, Kind::Pull).await;
    assert_eq!(rest, ["1", "2", "3", "4"], "each once");
    let entry = position(&settled, PAYOUT);
    assert!(entry.get("pulls_catching_up").is_none(), "{entry}");
}

/// Deletions above the window shift an unread pull request onto page 1 so that page 2
/// now starts strictly below the window's top (`first < upper`). The walk must restart
/// from page 1 rather than trusting page 2.
#[tokio::test]
async fn a_catch_up_restarts_from_page_one_when_its_page_starts_below_the_window() {
    let world = World {
        cap: Some(2),
        repos: vec![repository(1, "payout-service", &at(0))],
        pulls: BTreeMap::from([(
            PAYOUT.to_owned(),
            (1..=8).map(|n| pull(n, &second(n))).collect(),
        )]),
        ..World::default()
    };
    let (server, moving) = Moving::start(world).await;
    let source = gitea(&server, json!({ "prs_per_repo": 2, "commits_per_repo": 0 }));
    let (_, cursor) = run(&*source, None).await;
    let (first, after) = run(&*source, Some(&taken_to_2099(&cursor, Kind::Pull))).await;
    assert_eq!(keys(&first, Kind::Pull), ["7", "8"]);

    let (next, after) = run(&*source, Some(&after)).await;
    assert_eq!(keys(&next, Kind::Pull), ["5", "6"]);
    let entry = position(&after, PAYOUT);
    assert_eq!(entry["pulls_catching_up"]["page"], json!(2));
    assert_eq!(entry["pulls_catching_up"]["below"], json!(second(5)));

    moving.with(|world| {
        let pulls = world.pulls.get_mut(PAYOUT).expect("pulls");
        pulls.retain(|pr| pr["number"].as_u64().is_some_and(|n| n <= 5));
    });
    let (rest, settled) = until_idle(&*source, after, Kind::Pull).await;
    assert_eq!(rest, ["1", "2", "3", "4"], "each once");
    let entry = position(&settled, PAYOUT);
    assert!(entry.get("pulls_catching_up").is_none(), "{entry}");
}

/// The forge's clock is set back while nobody reads the pull requests, and has passed
/// `newest` by the time somebody does. #1 is merged in between, above the window. Left
/// as it was, `newest` would pass over it for good.
#[tokio::test]
async fn a_catch_up_past_the_present_is_lowered_by_a_run_that_does_not_read_its_kind() {
    for something_changed in [true, false] {
        let (server, moving, source, cursor) = pulls_under_a_budget(5).await;
        let restamp = |n: usize, when: &str, answered_at: &'static str| {
            moving.with(|world| {
                let pulls = world.pulls.get_mut(PAYOUT).expect("pulls");
                pulls[n - 1]["updated_at"] = json!(when);
                world.answered_at = Some(answered_at);
            });
        };
        restamp(4, "2026-10-01T11:10:00Z", "Thu, 01 Oct 2026 12:00:00 GMT");
        restamp(5, "2026-10-01T11:59:00Z", "Thu, 01 Oct 2026 12:00:00 GMT");
        let (first, after) = run(&*source, Some(&cursor)).await;
        assert_eq!(keys(&first, Kind::Pull), ["4", "5"]);

        moving.with(|world| {
            world.answered_at = Some("Thu, 01 Oct 2026 11:15:00 GMT");
            if something_changed {
                world.repos[0]["description"] = json!("Reworded");
            }
        });
        let off = gitea(&server, json!({ "prs_per_repo": 0, "commits_per_repo": 0 }));
        let (items, lowered) = run(&*off, Some(&after)).await;
        assert_eq!(items.len(), usize::from(something_changed), "{items:?}");
        let entry = position(&lowered, PAYOUT);
        assert_eq!(entry["pulls_catching_up"]["newest"], json!(second(5)));
        assert_eq!(entry["pulls_updated_to"], json!(second(5)));
        assert!(entry.get("ahead_owed").is_none(), "{entry}");
        let (idle, same) = run(&*off, Some(&lowered)).await;
        assert!(idle.is_empty(), "{idle:?}");
        assert_eq!(same, lowered);

        restamp(1, "2026-10-01T11:20:00Z", "Thu, 01 Oct 2026 12:05:00 GMT");
        let (rest, _) = until_idle(&*source, lowered, Kind::Pull).await;
        assert_eq!(rest, ["1", "4", "5"], "{something_changed}");
    }
}

/// `main` and `feature` at one commit, a budget of two a run, synced in full.
async fn commits_under_a_budget() -> (wiremock::MockServer, Moving, Box<dyn Source>, String) {
    let base = support::commit(&sha(1), "start", &at(0));
    let world = World {
        repos: vec![repository(1, "payout-service", &at(0))],
        branches: BTreeMap::from([(
            PAYOUT.to_owned(),
            vec![
                support::branch("main", &sha(1), "start", &at(0)),
                support::branch("feature", &sha(1), "start", &at(0)),
            ],
        )]),
        commits: BTreeMap::from([
            (format!("{PAYOUT}@main"), vec![base.clone()]),
            (format!("{PAYOUT}@feature"), vec![base]),
        ]),
        ..World::default()
    };
    let (server, moving) = Moving::start(world).await;
    let source = gitea(&server, json!({ "prs_per_repo": 0, "commits_per_repo": 2 }));
    let (_, cursor) = run(&*source, None).await;
    (server, moving, source, cursor)
}

/// Push the commits `numbers` onto `branch`, oldest first, each dated by `when`.
fn push_onto(moving: &Moving, branch: &str, numbers: &[u64], when: impl Fn(u64) -> String) {
    moving.with(|world| {
        for n in numbers {
            let history = world.commits.get_mut(&format!("{PAYOUT}@{branch}"));
            let commit = support::commit(&sha(*n), "work", &when(*n));
            history.expect("a history").insert(0, commit);
            let branches = world.branches.get_mut(PAYOUT).expect("branches");
            let head = branches.iter_mut().find(|b| b["name"] == branch);
            *head.expect("the branch") = support::branch(branch, &sha(*n), "work", &when(*n));
        }
    });
}

fn shas(numbers: &[u64]) -> Vec<String> {
    numbers.iter().map(|n| sha(*n)).collect()
}

/// The push used the budget up exactly, so the window is empty and every run closes it
/// without handing anything. Not stored, `newest` would be believed once the clock has
/// passed it, and a branch that moved meanwhile read from there.
#[tokio::test]
async fn a_lowered_commit_catch_up_is_stored_by_a_run_that_hands_nothing() {
    let (_server, moving, source, cursor) = commits_under_a_budget().await;
    let answered_at = |date| moving.with(|world| world.answered_at = Some(date));
    answered_at("Thu, 01 Oct 2026 12:00:00 GMT");
    push_onto(&moving, "main", &[50, 59], |minute| {
        format!("2026-10-01T11:{minute}:00Z")
    });
    let (first, after) = run(&*source, Some(&cursor)).await;
    assert_eq!(keys(&first, Kind::Commit), shas(&[50, 59]));
    assert!(position(&after, PAYOUT)["commits_catching_up"].is_object());

    answered_at("Thu, 01 Oct 2026 11:15:00 GMT");
    let (idle, lowered) = run(&*source, Some(&after)).await;
    assert!(idle.is_empty(), "{idle:?}");
    let entry = position(&lowered, PAYOUT);
    assert_eq!(entry["commits_since"], json!(at(0)));
    assert!(entry.get("commits_catching_up").is_none(), "{entry}");
    let (idle, same) = run(&*source, Some(&lowered)).await;
    assert!(idle.is_empty(), "{idle:?}");
    assert_eq!(same, lowered);

    push_onto(&moving, "feature", &[57], |minute| {
        format!("2026-10-01T11:{minute}:00Z")
    });
    answered_at("Thu, 01 Oct 2026 12:00:00 GMT");
    let (handed, _) = until_idle(&*source, lowered, Kind::Commit).await;
    assert_eq!(handed, shas(&[57]));
}

/// 31 and 32 are dated in one second, on two branches. The boundary set holds 32
/// alone, and `since=` lists 31 again.
#[tokio::test]
async fn a_commit_dated_ahead_stays_known_on_the_watermarks_own_second() {
    let (_server, moving, source, cursor) = commits_under_a_budget().await;
    let answered_at = |date| moving.with(|world| world.answered_at = Some(date));
    let ten = "2026-10-01T10:00:00Z";
    answered_at("Thu, 01 Oct 2026 09:59:00 GMT");
    push_onto(&moving, "feature", &[31], |_| ten.to_owned());
    let (handed, after) = run(&*source, Some(&cursor)).await;
    assert_eq!(keys(&handed, Kind::Commit), shas(&[31]));

    answered_at("Thu, 01 Oct 2026 10:05:00 GMT");
    push_onto(&moving, "main", &[32], |_| ten.to_owned());
    let (handed, after) = run(&*source, Some(&after)).await;
    assert_eq!(keys(&handed, Kind::Commit), shas(&[32]));
    let entry = position(&after, PAYOUT);
    assert_eq!(entry["commits_since"], json!(ten));
    assert_eq!(entry["commits_seen_ahead"], json!({ sha(31): ten }));

    push_onto(&moving, "feature", &[33], |_| {
        "2026-10-01T10:03:00Z".to_owned()
    });
    let (handed, after) = run(&*source, Some(&after)).await;
    assert_eq!(keys(&handed, Kind::Commit), shas(&[33]));
    let entry = position(&after, PAYOUT);
    assert!(entry.get("commits_seen_ahead").is_none(), "{entry}");
}

/// Taken for a position past the present, `newest` would have every branch read from
/// its head, and the rest of the push would stay below the cut.
#[tokio::test]
async fn a_commit_catch_up_is_finished_though_its_newest_is_past_the_present() {
    let (_server, moving, source, cursor) = commits_under_a_budget().await;
    push_onto(&moving, "main", &[11, 12, 13, 14, 15], second);
    let (first, after) = run(&*source, Some(&cursor)).await;
    assert_eq!(keys(&first, Kind::Commit), shas(&[14, 15]));
    let stored = newest_in_2099(&after, "commits_catching_up");
    let (rest, settled) = until_idle(&*source, stored, Kind::Commit).await;
    assert_eq!(rest, shas(&[11, 12, 13]), "each once");
    let entry = position(&settled, PAYOUT);
    assert!(entry.get("ahead_walked_at").is_none(), "{entry}");
}

/// Lowered to the present, `newest` would have the branch read from there.
#[tokio::test]
async fn a_commit_pushed_while_such_a_catch_up_stood_arrives() {
    let (_server, moving, source, cursor) = commits_under_a_budget().await;
    push_onto(&moving, "main", &[11, 12, 13], second);
    let (first, after) = run(&*source, Some(&cursor)).await;
    assert_eq!(keys(&first, Kind::Commit), shas(&[12, 13]));
    push_onto(&moving, "feature", &[20], second);
    let stored = newest_in_2099(&after, "commits_catching_up");
    let (rest, _) = until_idle(&*source, stored, Kind::Commit).await;
    assert_eq!(rest, shas(&[11, 20]));
}

/// Read again at once, the newest two would use up the budget and the push would
/// lose its oldest. The run that finishes the catch-up has one commit left to hand.
#[tokio::test]
async fn commits_are_not_read_again_while_a_catch_up_stands() {
    let (_server, moving, source, cursor) = commits_under_a_budget().await;
    push_onto(&moving, "main", &[11, 12, 13, 14, 15], |n| {
        format!("2099-02-{n}T00:00:00Z")
    });
    let past = taken_to_2099(&cursor, Kind::Commit);
    let (first, after) = run(&*source, Some(&past)).await;
    assert_eq!(keys(&first, Kind::Commit), shas(&[14, 15]));
    let entry = position(&after, PAYOUT);
    assert_eq!(entry["commits_since"], json!(FAR));
    assert!(entry.get("ahead_walked_at").is_none(), "{entry}");
    assert_eq!(entry["ahead_owed"], Kind::Commit.owed());

    let (rest, settled) = until_idle(&*source, after, Kind::Commit).await;
    assert_eq!(rest, shas(&[1, 11, 12, 13]), "then every branch");
    let entry = position(&settled, PAYOUT);
    assert_eq!(entry["commits_since"], json!(at(0)));
    assert!(entry["ahead_walked_at"].is_string(), "{entry}");
    assert!(entry.get("ahead_owed").is_none(), "{entry}");
}

/// The forge's clock went back two minutes, and the push is dated after the
/// position. No date is believed, and the position has to stand all the same: without
/// one the second push would be cut as a first sync is.
#[tokio::test]
async fn a_commit_position_just_past_the_present_hands_a_push_over_the_budget() {
    let (_server, moving, source, cursor) = commits_under_a_budget().await;
    moving.with(|world| world.answered_at = Some("Thu, 01 Oct 2026 07:58:00 GMT"));
    push_onto(&moving, "main", &[11, 12, 13, 14, 15], second);
    let (handed, after) = until_idle(&*source, cursor, Kind::Commit).await;
    assert_eq!(handed, shas(&[11, 12, 13, 14, 15]), "each once");
    let entry = position(&after, PAYOUT);
    assert_eq!(entry["commits_since"], json!(at(0)));
    assert_eq!(entry["commits_at_watermark"], json!(shas(&[1])));
    assert!(entry.get("commits_catching_up").is_none(), "{entry}");
    assert!(entry["ahead_walked_at"].is_string(), "{entry}");
    assert_eq!(entry["ahead_owed"], Kind::Commit.owed());

    moving.with(|world| world.answered_at = Some("Thu, 01 Oct 2026 08:30:00 GMT"));
    let pushed = |n: u64| at(1200 + i64::try_from(n).expect("small"));
    push_onto(&moving, "main", &[21, 22, 23, 24, 25], pushed);
    let (handed, after) = until_idle(&*source, after, Kind::Commit).await;
    assert_eq!(handed, shas(&[21, 22, 23, 24, 25]), "each once");
    let entry = position(&after, PAYOUT);
    assert_eq!(entry["commits_since"], json!(pushed(25)));
    assert!(entry.get("commits_seen_ahead").is_none(), "{entry}");
    assert_eq!(entry["ahead_owed"], Kind::Commit.owed());

    let (handed, paid) = run(&*source, Some(&a_day_later(&after))).await;
    assert_eq!(keys(&handed, Kind::Commit).len(), 2, "under the budget");
    let entry = position(&paid, PAYOUT);
    assert!(entry.get("ahead_owed").is_none(), "{entry}");
    assert_eq!(entry["commits_since"], json!(pushed(25)));
}

/// The second run hands exactly what is left, and counts as cut all the same. The
/// third finds nothing in the window, and would leave 20, dated below the position,
/// unread for as long as the source is quiet.
#[tokio::test]
async fn the_run_that_finishes_a_commit_catch_up_makes_the_read_it_owes() {
    let (_server, moving, source, cursor) = commits_under_a_budget().await;
    push_onto(&moving, "main", &[11, 12, 13, 14], |n| {
        format!("2099-02-{n}T00:00:00Z")
    });
    push_onto(&moving, "feature", &[20], second);
    let past = taken_to_2099(&cursor, Kind::Commit);
    let (handed, settled) = until_idle(&*source, past, Kind::Commit).await;
    assert_eq!(handed, shas(&[1, 11, 12, 13, 14, 20]), "each once");
    let entry = position(&settled, PAYOUT);
    assert_eq!(entry["commits_since"], json!(second(20)));
    assert!(entry.get("commits_catching_up").is_none(), "{entry}");
    assert!(entry["ahead_walked_at"].is_string(), "{entry}");
    assert!(entry.get("ahead_owed").is_none(), "{entry}");
}

/// A run that closes a commit catch-up and still has budget for the owed read again
/// must not deliver the catch-up window's own commits a second time.
#[tokio::test]
async fn the_run_that_closes_a_commit_catch_up_hands_its_window_once() {
    let (server, moving, source, cursor) = commits_under_a_budget().await;
    push_onto(&moving, "main", &[11, 12, 13], second);
    let past = edited(&cursor, |entry| {
        entry["commits_since"] = json!(second(10));
        entry["ahead_owed"] = Kind::Commit.owed();
    });
    let (first, after) = run(&*source, Some(&past)).await;
    assert_eq!(keys(&first, Kind::Commit), shas(&[12, 13]));
    assert!(
        position(&after, PAYOUT)
            .get("commits_catching_up")
            .is_some()
    );

    let wide = gitea(
        &server,
        json!({ "prs_per_repo": 0, "commits_per_repo": 10 }),
    );
    let (second_run, _) = run(&*wide, Some(&after)).await;
    assert_eq!(keys(&second_run, Kind::Commit), shas(&[1, 11, 12, 13]));
}

/// A pull-request walk cut short by the budget keeps the future-dated pull requests it
/// did not reach yet in `pulls_seen_ahead`, so the next run does not hand them again.
#[tokio::test]
async fn a_cut_walk_keeps_unreached_pull_requests_dated_ahead() {
    let world = World {
        repos: vec![repository(1, "payout-service", &at(0))],
        pulls: BTreeMap::from([(
            PAYOUT.to_owned(),
            vec![
                pull(1, &second(1)),
                pull(200, "2099-01-01T00:00:00Z"),
                pull(201, "2099-01-02T00:00:00Z"),
            ],
        )]),
        ..World::default()
    };
    let (server, moving) = Moving::start(world).await;
    let wide = gitea(
        &server,
        json!({ "prs_per_repo": 10, "commits_per_repo": 0 }),
    );
    let (_, cursor) = run(&*wide, None).await;
    assert!(position(&cursor, PAYOUT)["pulls_seen_ahead"]["200"].is_string());
    assert!(position(&cursor, PAYOUT)["pulls_seen_ahead"]["201"].is_string());

    moving.with(|world| {
        let pulls = world.pulls.get_mut(PAYOUT).expect("pulls");
        pulls.push(pull(202, "2099-01-03T00:00:00Z"));
    });
    let one = gitea(&server, json!({ "prs_per_repo": 1, "commits_per_repo": 0 }));
    let (cut, after) = run(&*one, Some(&cursor)).await;
    assert_eq!(keys(&cut, Kind::Pull), ["202"]);
    let seen_ahead = &position(&after, PAYOUT)["pulls_seen_ahead"];
    assert!(seen_ahead["200"].is_string(), "{seen_ahead}");
    assert!(seen_ahead["201"].is_string(), "{seen_ahead}");
    assert!(seen_ahead["202"].is_string(), "{seen_ahead}");

    let (rest, _) = run(&*wide, Some(&after)).await;
    assert!(keys(&rest, Kind::Pull).is_empty(), "{rest:?}");
}

/// The branch that moved is read down to the position first, and what that handed
/// ends no branch: the commit dated below the position lies behind a whole page
/// of it.
#[tokio::test]
async fn commits_read_again_go_past_the_ones_just_handed() {
    let (server, moving, _, cursor) = commits_under_a_budget().await;
    let source = gitea(
        &server,
        json!({ "prs_per_repo": 0, "commits_per_repo": 100 }),
    );
    push_onto(&moving, "main", &[10], second);
    let pushed: Vec<u64> = (100..160).collect();
    push_onto(&moving, "main", &pushed, |n| second(1000 + n));
    let past = edited(&cursor, |entry| {
        entry["commits_since"] = json!(second(1000));
        entry["ahead_walked_at"] = json!("2026-08-22T12:00:00Z");
        entry["ahead_owed"] = Kind::Commit.owed();
    });
    let (handed, _) = run(&*source, Some(&past)).await;
    let mut expected = shas(&[1, 10]);
    expected.extend(shas(&pushed));
    assert_eq!(keys(&handed, Kind::Commit), expected);
}

/// It can vouch for no change but that it ran then.
#[tokio::test]
async fn a_cut_walk_that_met_only_records_dated_ahead_ends_at_the_present() {
    let (_server, moving, source, cursor) = pulls_under_a_budget(3).await;
    moving.with(|world| {
        world.answered_at = Some("Thu, 01 Oct 2026 12:00:00 GMT");
        let pulls = world.pulls.get_mut(PAYOUT).expect("pulls");
        pulls.extend([pull(6, FAR), pull(7, "2098-01-01T00:00:00Z")]);
    });
    let (first, after) = run(&*source, Some(&taken_to_2099(&cursor, Kind::Pull))).await;
    assert_eq!(keys(&first, Kind::Pull), ["6", "7"]);
    let entry = position(&after, PAYOUT);
    assert_eq!(
        entry["pulls_catching_up"]["newest"],
        json!("2026-10-01T12:00:00Z")
    );
    let (rest, _) = until_idle(&*source, after, Kind::Pull).await;
    assert_eq!(rest, ["1", "2", "3"]);
}

// -- a backfill ---------------------------------------------------------------

async fn backfill(source: &dyn Source, discarded: &str) -> (Vec<SyncItem>, String) {
    let mut sink = VecSink(Vec::new());
    let next = source
        .sync_anew(discarded.to_owned(), &mut sink)
        .await
        .expect("the backfill succeeds");
    (sink.0, next)
}

/// The reader's way out: before, its walk landed on 2099 again.
#[tokio::test]
async fn a_backfill_over_a_record_dated_ahead_ends_before_the_present() {
    for kind in EVERY {
        let mut state = State::tidewater();
        add_ahead(&mut state, kind);
        let fake = Fake::start(&state).await;
        let source = everything(fake.base_url());
        let (_, cursor) = run(&*source, None).await;
        let (_, after) = backfill(&*source, &taken_to_2099(&cursor, kind)).await;
        assert_eq!(
            position(&after, PAYOUT)[kind.mark()],
            position(&cursor, PAYOUT)[kind.mark()],
            "{kind:?}"
        );
        let (idle, _) = run(&*source, Some(&after)).await;
        assert!(idle.is_empty(), "{kind:?}: {idle:?}");
    }
}

/// Over a position past the present, over the catch-up a run from one left, and over
/// one that was past it on a run that left it alone.
#[tokio::test]
async fn a_backfill_over_a_position_past_the_present_owes_the_rest_of_the_pull_requests() {
    let (_server, _moving, source, cursor) = pulls_under_a_budget(5).await;
    let past = taken_to_2099(&cursor, Kind::Pull);
    let (_, unfinished) = run(&*source, Some(&past)).await;
    let left_alone = edited(&cursor, |entry| {
        entry["ahead_owed"] = Kind::Pull.owed();
    });
    for discarded in [past, unfinished, left_alone] {
        let (handed, after) = backfill(&*source, &discarded).await;
        assert_eq!(keys(&handed, Kind::Pull), ["4", "5"]);
        let (rest, _) = until_idle(&*source, after, Kind::Pull).await;
        assert_eq!(rest, ["1", "2", "3"]);
    }
}
