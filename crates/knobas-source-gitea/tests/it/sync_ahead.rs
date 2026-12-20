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
    Moving, World, at, emitted, gitea, position, repository, run, tombstoned,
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
        let boundary = match kind {
            Kind::Pull => "pulls_seen_at_watermark",
            Kind::Issue => "issues_seen_at_watermark",
            Kind::Commit => "commits_at_watermark",
        };
        entry.as_object_mut().expect("an entry").remove(boundary);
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

#[tokio::test]
async fn a_commit_no_longer_ahead_leaves_the_set() {
    let mut state = State::tidewater();
    state.answered_at = Some("Sun, 23 Aug 2026 12:00:00 GMT");
    push(&mut state, AHEAD_SHA, "2026-08-24T00:00:00Z");
    let fake = Fake::start(&state).await;
    let source = everything(fake.base_url());
    let (_, cursor) = run(&*source, None).await;
    assert_eq!(
        position(&cursor, PAYOUT)["commits_seen_ahead"],
        json!({ AHEAD_SHA: "2026-08-24T00:00:00Z" })
    );

    state.answered_at = Some("Tue, 25 Aug 2026 12:00:00 GMT");
    state.touch_pull(PAYOUT, 142, "2026-08-25T09:00:00Z");
    fake.remount(&state).await;
    let (items, cursor) = run(&*source, Some(&cursor)).await;
    assert!(keys(&items, Kind::Commit).is_empty(), "{items:?}");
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

/// Two proxies whose clocks differ would otherwise start the walk over on every
/// other run.
#[tokio::test]
async fn a_position_past_the_present_again_within_a_day_is_left_alone() {
    for kind in EVERY {
        let fake = Fake::start(&State::tidewater()).await;
        let source = everything(fake.base_url());
        let (first, cursor) = run(&*source, None).await;
        let (_, after) = run(&*source, Some(&taken_to_2099(&cursor, kind))).await;
        let again = taken_to_2099(&after, kind);
        let (idle, same) = run(&*source, Some(&again)).await;
        assert!(idle.is_empty(), "{kind:?}: {idle:?}");
        assert_eq!(same, again);

        let a_day_later = edited(&again, |entry| {
            entry["ahead_walked_at"] = json!("2026-08-22T12:00:00Z");
        });
        let (items, _) = run(&*source, Some(&a_day_later)).await;
        assert_eq!(keys(&items, kind), keys(&first, kind), "{kind:?}");
    }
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

/// What the runs from `cursor` hand until one is idle, and where they end.
async fn until_idle(source: &dyn Source, mut cursor: String) -> (Vec<String>, String) {
    let mut handed = Vec::new();
    for _ in 0..8 {
        let (items, next) = run(source, Some(&cursor)).await;
        if items.is_empty() {
            assert_eq!(next, cursor, "an idle run returns its cursor");
            handed.sort();
            return (handed, cursor);
        }
        handed.extend(keys(&items, Kind::Pull));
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

    let (rest, settled) = until_idle(&*source, after).await;
    assert_eq!(rest, ["1", "2", "3"], "each once");
    let entry = position(&settled, PAYOUT);
    assert_eq!(entry["pulls_updated_to"], json!(second(5)));
    assert!(entry.get("pulls_catching_up").is_none(), "{entry}");
}

/// Neither one a walk is cut on, nor one an earlier build stored.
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
    let (rest, settled) = until_idle(&*source, after.clone()).await;
    assert_eq!(rest, ["1", "2", "3"], "6 is known all the way");
    let entry = position(&settled, PAYOUT);
    assert_eq!(entry["pulls_updated_to"], json!(second(1004)));

    let stored = edited(&after, |entry| {
        entry["pulls_catching_up"]["newest"] = json!(FAR);
    });
    let (_, read_again) = run(&*source, Some(&stored)).await;
    let entry = position(&read_again, PAYOUT);
    assert_eq!(entry["pulls_catching_up"]["newest"], json!(second(1004)));
    assert!(entry.get("pulls_updated_to").is_none(), "{entry}");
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
    let (rest, _) = until_idle(&*source, after).await;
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

/// Over a position past the present, and over the catch-up a run from one left.
#[tokio::test]
async fn a_backfill_over_a_position_past_the_present_owes_the_rest_of_the_pull_requests() {
    let (_server, _moving, source, cursor) = pulls_under_a_budget(5).await;
    let past = taken_to_2099(&cursor, Kind::Pull);
    let (_, unfinished) = run(&*source, Some(&past)).await;
    for discarded in [past, unfinished] {
        let (handed, after) = backfill(&*source, &discarded).await;
        assert_eq!(keys(&handed, Kind::Pull), ["4", "5"]);
        let (rest, _) = until_idle(&*source, after).await;
        assert_eq!(rest, ["1", "2", "3"]);
    }
}
