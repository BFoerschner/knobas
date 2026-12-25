//! Walks over a Gitea whose listings change while they are read (#1624, spec
//! #1618): a push reorders the repository and branch listings between two
//! pages, and an incremental run meets more changes than its budget affords.
//!
//! The fake here sorts every answer the way Gitea does, by the request's own
//! `sort`/`order`, and runs a hook after a named page has been served -- so a
//! walk over an order that a push can move shows the push, and a walk over an
//! order it cannot move does not. `support::Fake` serves fixed pages, which
//! is why these tests carry their own.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use knobas_source::contract::VecSink;
use knobas_source::{Source, SyncItem};
use serde_json::{Value, json};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

use crate::support::{self, TOKEN, source};

/// A change the remote makes once the walk has read `page` of `path`.
type Change = Box<dyn FnOnce(&mut World) + Send>;

/// Everything the fake serves, mutable between pages and between runs.
#[derive(Default)]
pub struct World {
    pub repos: Vec<Value>,
    /// `owner/repo` -> branch records, served newest commit first as Gitea
    /// orders its branch listing.
    pub branches: BTreeMap<String, Vec<Value>>,
    /// `owner/repo` -> pull requests, served `sort=recentupdate`.
    pub pulls: BTreeMap<String, Vec<Value>>,
    /// `owner/repo@branch` -> commits, newest first, filtered by `since` and
    /// `until` (both inclusive, on `created`).
    pub commits: BTreeMap<String, Vec<Value>>,
    /// Every listing request served, as `path?page=N`.
    pub served: Vec<String>,
    /// At most this many records a page whatever the request asked for, as
    /// a Gitea with a lowered `MAX_RESPONSE_ITEMS` answers (issue #81). Keeps
    /// a three-page listing small enough to walk under the rate limiter.
    pub cap: Option<usize>,
    /// The `Date` `GET /user` answers with; `None` is the real time (#3239).
    pub answered_at: Option<&'static str>,
    /// Set through [`World::after`]. `pub` so that another module can build a
    /// `World` from its default.
    pub hooks: Vec<(String, u32, Change)>,
}

impl World {
    /// Run `change` once the walk has read `page` of `path` (under `/api/v1`).
    pub fn after(
        &mut self,
        path: &str,
        page: u32,
        change: impl FnOnce(&mut World) + Send + 'static,
    ) {
        self.hooks.push((path.to_owned(), page, Box::new(change)));
    }
}

#[derive(Clone)]
pub struct Moving(Arc<Mutex<World>>);

impl Moving {
    pub async fn start(world: World) -> (MockServer, Self) {
        let server = MockServer::builder().start().await;
        let moving = Self(Arc::new(Mutex::new(world)));
        Mock::given(wiremock::matchers::any())
            .respond_with(moving.clone())
            .mount(&server)
            .await;
        (server, moving)
    }

    pub fn with<T>(&self, f: impl FnOnce(&mut World) -> T) -> T {
        f(&mut self.0.lock().expect("the world is not poisoned"))
    }
}

fn ok(body: Value) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(body)
}

fn not_found() -> ResponseTemplate {
    ResponseTemplate::new(404).set_body_json(json!({ "message": "not found" }))
}

fn text<'a>(record: &'a Value, pointer: &str) -> &'a str {
    record
        .pointer(pointer)
        .and_then(Value::as_str)
        .unwrap_or_default()
}

fn page_of(records: Vec<Value>, page: u32, size: usize) -> Value {
    json!(
        records
            .chunks(size)
            .nth(page as usize - 1)
            .map(<[Value]>::to_vec)
            .unwrap_or_default()
    )
}

impl wiremock::Respond for Moving {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let authed = request
            .headers
            .get("Authorization")
            .is_some_and(|v| v.to_str().ok() == Some(&format!("token {TOKEN}")));
        if !authed {
            return ResponseTemplate::new(401)
                .set_body_json(json!({ "message": "token does not exist" }));
        }
        let query: BTreeMap<String, String> = request.url.query_pairs().into_owned().collect();
        let page: u32 = query.get("page").and_then(|p| p.parse().ok()).unwrap_or(1);
        let asked: usize = query
            .get("limit")
            .and_then(|l| l.parse().ok())
            .unwrap_or(50);
        let path = request.url.path().trim_start_matches("/api/v1/").to_owned();
        let segments: Vec<String> = path.split('/').map(|s| s.replace("%2F", "/")).collect();
        let mut world = self.0.lock().expect("the world is not poisoned");
        let size = world.cap.map_or(asked, |cap| cap.min(asked));

        let answer = match segments
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["user"] => {
                let user = ok(json!({ "login": "mara", "id": 7 }));
                match world.answered_at {
                    Some(date) => user.insert_header("Date", date),
                    None => user,
                }
            }
            ["repos", "search"] => {
                let mut repos = world.repos.clone();
                let key = query.get("sort").map_or("alpha", String::as_str).to_owned();
                repos.sort_by(|a, b| match key.as_str() {
                    "id" => a["id"].as_u64().cmp(&b["id"].as_u64()),
                    "updated" => text(a, "/updated_at").cmp(text(b, "/updated_at")),
                    "created" => text(a, "/created_at").cmp(text(b, "/created_at")),
                    _ => text(a, "/full_name").cmp(text(b, "/full_name")),
                });
                if query.get("order").map(String::as_str) == Some("desc") {
                    repos.reverse();
                }
                ok(json!({ "ok": true, "data": page_of(repos, page, size) }))
            }
            ["repos", owner, name] => world
                .repos
                .iter()
                .find(|r| text(r, "/full_name") == format!("{owner}/{name}"))
                .map_or_else(not_found, |r| ok(r.clone())),
            ["repos", owner, name, "branches"] => {
                let mut branches = world
                    .branches
                    .get(&format!("{owner}/{name}"))
                    .cloned()
                    .unwrap_or_default();
                branches.sort_by(|a, b| {
                    text(b, "/commit/timestamp")
                        .cmp(text(a, "/commit/timestamp"))
                        .then_with(|| text(a, "/name").cmp(text(b, "/name")))
                });
                // Gitea counts the whole listing on every page (1.27.3).
                let total = branches.len().to_string();
                ok(page_of(branches, page, size)).insert_header("X-Total-Count", total.as_str())
            }
            ["repos", owner, name, "branches", branch] => world
                .branches
                .get(&format!("{owner}/{name}"))
                .and_then(|all| all.iter().find(|b| text(b, "/name") == *branch))
                .map_or_else(not_found, |b| ok(b.clone())),
            // Read from git, not the paged table: every branch at once, in
            // name order, whatever `limit`/`page` say, and 404 where there
            // are none (Gitea 1.27.3, measured for #1716).
            ["repos", owner, name, "git", "refs", "heads"] => {
                let mut refs: Vec<Value> = world
                    .branches
                    .get(&format!("{owner}/{name}"))
                    .into_iter()
                    .flatten()
                    .map(|b| {
                        json!({
                            "ref": format!("refs/heads/{}", text(b, "/name")),
                            "object": { "type": "commit", "sha": text(b, "/commit/id") },
                        })
                    })
                    .collect();
                refs.sort_by(|a, b| text(a, "/ref").cmp(text(b, "/ref")));
                if refs.is_empty() {
                    not_found()
                } else {
                    ok(json!(refs))
                }
            }
            ["repos", owner, name, "pulls"] => {
                let mut pulls = world
                    .pulls
                    .get(&format!("{owner}/{name}"))
                    .cloned()
                    .unwrap_or_default();
                pulls.sort_by(|a, b| {
                    text(b, "/updated_at")
                        .cmp(text(a, "/updated_at"))
                        .then_with(|| b["number"].as_u64().cmp(&a["number"].as_u64()))
                });
                ok(page_of(pulls, page, size))
            }
            ["repos", owner, name, "commits"] => {
                let sha = query.get("sha").cloned().unwrap_or_default();
                let since = query.get("since").cloned();
                let until = query.get("until").cloned();
                let commits: Vec<Value> = world
                    .commits
                    .get(&format!("{owner}/{name}@{sha}"))
                    .cloned()
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|c| {
                        let at = text(c, "/created").to_owned();
                        since.as_ref().is_none_or(|s| at >= *s)
                            && until.as_ref().is_none_or(|u| at <= *u)
                    })
                    .collect();
                ok(page_of(commits, page, size))
            }
            // Teams, issues and anything else: nothing to list.
            _ => ok(json!([])),
        };

        world.served.push(format!("{path}?page={page}"));
        let due: Vec<Change> = {
            let hooks = std::mem::take(&mut world.hooks);
            let (now, later): (Vec<_>, Vec<_>) = hooks
                .into_iter()
                .partition(|(at, p, _)| *at == path && *p == page);
            world.hooks = later;
            now.into_iter().map(|(_, _, change)| change).collect()
        };
        for change in due {
            change(&mut world);
        }
        answer
    }
}

/// An instant on the fixture's clock, `seconds` after its start.
pub fn at(seconds: i64) -> String {
    (chrono::DateTime::parse_from_rfc3339("2026-10-01T08:00:00Z").expect("RFC 3339")
        + chrono::Duration::seconds(seconds))
    .with_timezone(&chrono::Utc)
    .to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

pub fn sha(n: u64) -> String {
    format!("{n:040x}")
}

pub async fn run(source: &dyn Source, cursor: Option<&str>) -> (Vec<SyncItem>, String) {
    let mut sink = VecSink(Vec::new());
    let next = source
        .sync(cursor.map(str::to_owned), &mut sink)
        .await
        .expect("the run succeeds");
    (sink.0, next)
}

/// The entities of `kind` emitted, each as often as it was emitted.
pub fn emitted(items: &[SyncItem], kind: &str) -> Vec<String> {
    let mut out: Vec<String> = items
        .iter()
        .filter(|i| i.kind == kind && !i.deleted)
        .map(|i| i.entity.to_string())
        .collect();
    out.sort();
    out
}

pub fn tombstoned(items: &[SyncItem], kind: &str) -> BTreeSet<String> {
    items
        .iter()
        .filter(|i| i.kind == kind && i.deleted)
        .map(|i| i.entity.to_string())
        .collect()
}

/// One repository's position in a cursor, as stored.
pub fn position(cursor: &str, full_name: &str) -> Value {
    let cursor: Value = serde_json::from_str(cursor).expect("the cursor is JSON");
    cursor["repos"][full_name].clone()
}

pub fn gitea(server: &MockServer, config: Value) -> Box<dyn Source> {
    source(server.uri(), config)
}

pub fn repository(id: u64, name: &str, updated: &str) -> Value {
    let mut record = support::repo("tidewater", name, updated);
    record["id"] = json!(id);
    record["created_at"] = json!(at(i64::try_from(id).expect("small")));
    record
}

/// 30 repositories, `svc-001` to `svc-030`, ids in that order and each
/// updated a minute after the one before, listed ten to a page.
fn thirty() -> World {
    World {
        cap: Some(10),
        repos: (1..=30)
            .map(|id| {
                repository(
                    id,
                    &format!("svc-{id:03}"),
                    &at(60 * i64::try_from(id).expect("small")),
                )
            })
            .collect(),
        ..World::default()
    }
}

fn repo_entity(id: u64) -> String {
    format!("gitea:tidewater/svc-{id:03}")
}

/// ADPT-3, the reproduction. A push lands in `svc-005` while page 1 of the
/// listing is being read. Under `sort=updated&order=desc` that moves it to the
/// top, onto the page already read, and shifts `svc-021` onto page 2: the run
/// would walk `svc-021` twice and `svc-005` not at all, return `Ok`, and hand
/// the sweep a corpus without it. Over a key a push cannot move, every
/// repository is walked once.
#[tokio::test]
async fn a_push_during_the_repository_walk_hides_no_repository() {
    let mut world = thirty();
    world.after("repos/search", 1, |world| {
        let pushed = world
            .repos
            .iter_mut()
            .find(|r| r["full_name"] == "tidewater/svc-005")
            .expect("svc-005 is in the fixture");
        pushed["updated_at"] = json!(at(100_000));
    });
    let (server, _) = Moving::start(world).await;

    let (items, _) = run(&*gitea(&server, json!({})), None).await;
    let expected: Vec<String> = {
        let mut all: Vec<String> = (1..=30).map(repo_entity).collect();
        all.sort();
        all
    };
    assert_eq!(
        emitted(&items, "repo"),
        expected,
        "every repository, once each"
    );
}

/// **A repository deleted during the listing hides no other** (#1979).
/// `svc-003`, on page 1, is deleted once page 1 is read; `svc-011`, the
/// first row of page 2, shifts onto page 1, which the walk has passed, and
/// one listing over `sort=id` never returns it. A full sync lists twice and
/// walks both: the second listing has it. (`svc-003` itself was listed by
/// the first, and this fake answers its branch listing; a real Gitea answers
/// 404 and the walk skips it as deleted since the listing.)
#[tokio::test]
async fn a_repository_deleted_during_the_listing_hides_no_other() {
    let mut world = thirty();
    world.after("repos/search", 1, |world| {
        world
            .repos
            .retain(|r| r["full_name"] != "tidewater/svc-003");
    });
    let (server, _) = Moving::start(world).await;

    let (items, _) = run(&*gitea(&server, json!({})), None).await;
    let walked = emitted(&items, "repo");
    assert!(walked.contains(&repo_entity(11)), "{walked:?}");
    let expected: Vec<String> = {
        let mut all: Vec<String> = (1..=30).map(repo_entity).collect();
        all.sort();
        all
    };
    assert_eq!(walked, expected, "every repository listed, once each");
}

/// A row the walk meets on two pages is walked once. Here a repository older
/// than every other one (`id` 0) is shared with the token while page 1 is
/// read: it lands ahead of the page already read and pushes `svc-010` onto
/// page 2, where the walk meets it again. The full sync's second listing
/// (#1979) has the new one, so this run walks it too.
#[tokio::test]
async fn a_repository_met_on_two_pages_is_walked_once() {
    let mut world = thirty();
    world.after("repos/search", 1, |world| {
        world.repos.push(repository(0, "svc-000", &at(0)));
    });
    let (server, moving) = Moving::start(world).await;

    let (items, cursor) = run(&*gitea(&server, json!({})), None).await;
    let walked = emitted(&items, "repo");
    assert_eq!(
        walked.iter().filter(|e| **e == repo_entity(10)).count(),
        1,
        "svc-010 is met on pages 1 and 2 and walked once"
    );
    assert_eq!(walked.len(), 31, "{walked:?}");
    assert!(walked.contains(&repo_entity(0)), "{walked:?}");

    // Nothing is left for the next run.
    let (next, _) = run(&*gitea(&server, json!({})), Some(&cursor)).await;
    assert_eq!(emitted(&next, "repo"), Vec::<String>::new());
    assert!(
        moving.with(|w| w.served.iter().any(|s| s == "repos/search?page=4")),
        "the walk ends on the empty page past the last"
    );
}

const MONOREPO: &str = "tidewater/monorepo";

/// `tidewater/monorepo` with 25 branches, `b-00` to `b-24`, each a minute
/// newer than the one before, listed ten to a page newest commit first.
fn twenty_five_branches() -> World {
    World {
        cap: Some(10),
        repos: vec![repository(1, "monorepo", &at(0))],
        branches: BTreeMap::from([(
            MONOREPO.to_owned(),
            (0..25u64)
                .map(|k| {
                    support::branch(
                        &format!("b-{k:02}"),
                        &sha(k + 1),
                        "work",
                        &at(60 * i64::try_from(k).expect("small")),
                    )
                })
                .collect(),
        )]),
        ..World::default()
    }
}

/// A push to `b-08`, which page 2 lists, newer than every other head: Gitea
/// then lists it first, on page 1.
fn push_b08(world: &mut World) {
    let pushed = world
        .branches
        .get_mut(MONOREPO)
        .and_then(|all| all.iter_mut().find(|b| b["name"] == "b-08"))
        .expect("b-08 is in the fixture");
    *pushed = support::branch("b-08", &sha(900), "pushed", &at(100_000));
}

fn branch_entity(name: &str) -> String {
    format!("gitea:{MONOREPO}@refs/heads/{name}")
}

/// A push to `b-08`, which page 2 would list, while page 1 is read: Gitea's
/// branch listing is ordered by commit time, so `b-08` moves onto page 1 and
/// the walk never meets it. It is in the previous cursor, so it is read on
/// its own before anything is said about it -- and it is there, at its new
/// head: emitted, not tombstoned, and remembered.
#[tokio::test]
async fn a_branch_a_push_moved_off_the_listing_is_re_read_and_not_tombstoned() {
    let (server, moving) = Moving::start(twenty_five_branches()).await;
    let gitea = gitea(&server, json!({}));
    let (_, cursor) = run(&*gitea, None).await;

    moving.with(|world| {
        world.after(&format!("repos/{MONOREPO}/branches"), 1, push_b08);
    });
    let (items, after) = run(&*gitea, Some(&cursor)).await;

    assert!(
        tombstoned(&items, "branch").is_empty(),
        "{:?}",
        tombstoned(&items, "branch")
    );
    assert_eq!(
        emitted(&items, "branch"),
        vec![branch_entity("b-08")],
        "it moved"
    );
    assert_eq!(
        position(&after, MONOREPO)["branches"]["b-08"],
        json!(sha(900)),
        "and its new head is remembered"
    );
    assert!(
        moving.with(|w| w
            .served
            .iter()
            .any(|s| s.starts_with(&format!("repos/{MONOREPO}/branches/b-08")))),
        "read on its own"
    );
}

/// A branch the walk meets twice with two heads -- `b-24`, read on page 1,
/// force-pushed to an older commit that sorts it onto page 3 -- is mirrored at
/// the head the cursor remembers: the mirror is never left on one head while
/// the cursor holds the other, which would leave the move unnoticed for good.
/// `b-00` takes an ordinary push in the same run.
#[tokio::test]
async fn a_branch_met_twice_with_two_heads_is_mirrored_at_the_head_remembered() {
    let (server, moving) = Moving::start(twenty_five_branches()).await;
    let gitea = gitea(&server, json!({}));
    let (_, cursor) = run(&*gitea, None).await;

    moving.with(|world| {
        world.after(&format!("repos/{MONOREPO}/branches"), 1, |world| {
            let forced = world
                .branches
                .get_mut(MONOREPO)
                .and_then(|all| all.iter_mut().find(|b| b["name"] == "b-24"))
                .expect("b-24 is in the fixture");
            *forced = support::branch("b-24", &sha(700), "rewound", &at(60 * 2 + 30));
            // And an ordinary push on page 3, so the run emits something and
            // its cursor is written (an idle run returns the one it was
            // handed).
            let pushed = world
                .branches
                .get_mut(MONOREPO)
                .and_then(|all| all.iter_mut().find(|b| b["name"] == "b-00"))
                .expect("b-00 is in the fixture");
            *pushed = support::branch("b-00", &sha(800), "work", &at(1));
        });
    });
    let (during, cursor) = run(&*gitea, Some(&cursor)).await;
    let (after, cursor) = run(&*gitea, Some(&cursor)).await;

    let last = during
        .iter()
        .chain(&after)
        .rfind(|i| i.entity.to_string() == branch_entity("b-24"))
        .expect("the force-push is mirrored by one of the two runs");
    assert_eq!(last.payload["commit"]["id"], json!(sha(700)));
    assert_eq!(
        position(&cursor, MONOREPO)["branches"]["b-24"],
        json!(sha(700))
    );
}

/// Every branch of [`twenty_five_branches`] but `skip`, as emitted.
fn every_branch_but(skip: &[&str]) -> Vec<String> {
    let mut all: Vec<String> = (0..25u64)
        .map(|k| format!("b-{k:02}"))
        .filter(|name| !skip.contains(&name.as_str()))
        .map(|name| branch_entity(&name))
        .collect();
    all.sort();
    all
}

/// #1716: a branch *deleted* while page 1 is read moves nothing by commit
/// time, but every branch below it shifts up one place, so `b-14`, first on
/// page 2, slides onto page 1 and the walk never meets it. A trigger on "a
/// listed head newer than the walk's start" sees nothing here (measured on
/// the pinned container: deleting the first page's second branch hid the
/// eleventh). Every branch still there is emitted, and the deleted one is
/// left to the sweep, as a full sync leaves every vanished branch.
#[tokio::test]
async fn a_deletion_during_a_full_sync_branch_walk_hides_no_other_branch() {
    let (server, moving) = Moving::start(twenty_five_branches()).await;
    let gitea = gitea(&server, json!({}));
    moving.with(|world| {
        world.after(&format!("repos/{MONOREPO}/branches"), 1, |world| {
            world
                .branches
                .get_mut(MONOREPO)
                .expect("the fixture has branches")
                .retain(|b| b["name"] != "b-24");
        });
    });
    let (items, after) = run(&*gitea, None).await;

    assert_eq!(
        emitted(&items, "branch"),
        every_branch_but(&[]),
        "b-24 too: page 1 returned it before the deletion"
    );
    assert!(tombstoned(&items, "branch").is_empty());
    assert!(position(&after, MONOREPO)["branches"].get("b-14").is_some());
}

const PAYOUT: &str = "tidewater/payout-service";
const DAY: i64 = 86_400;

fn instant(value: &Value) -> chrono::DateTime<chrono::Utc> {
    chrono::DateTime::parse_from_rfc3339(value.as_str().expect("a timestamp"))
        .expect("RFC 3339")
        .with_timezone(&chrono::Utc)
}

fn pr_entity(number: u64) -> String {
    format!("gitea:{PAYOUT}#{number}")
}

fn seconds(n: u64) -> i64 {
    i64::try_from(n).expect("small")
}

/// When each of the 260 was last updated after the week away: 1-40 merged on
/// day one, 41-260 updated across days two to six.
fn edited(n: u64) -> String {
    if n <= 40 {
        at(DAY + seconds(n))
    } else {
        at(2 * DAY + 600 * seconds(n))
    }
}

/// 260 pull requests synced once (the budget of 200 kept the newest), then a
/// week away in which every one of them changed. The cursor is the one the
/// full sync left.
async fn a_week_away(cap: Option<usize>) -> (MockServer, Moving, Box<dyn Source>, String) {
    let world = World {
        cap,
        repos: vec![repository(1, "payout-service", &at(0))],
        pulls: BTreeMap::from([(
            PAYOUT.to_owned(),
            (1..=260u64)
                .map(|n| support::pull(n, "Work", "", &at(seconds(n)), 0))
                .collect(),
        )]),
        ..World::default()
    };
    let (server, moving) = Moving::start(world).await;
    let gitea = gitea(
        &server,
        json!({ "prs_per_repo": 200, "commits_per_repo": 0 }),
    );
    let (_, cursor) = run(&*gitea, None).await;
    moving.with(|world| {
        for pull in world.pulls.get_mut(PAYOUT).expect("the fixture has pulls") {
            let n = pull["number"].as_u64().expect("a number");
            pull["updated_at"] = json!(edited(n));
            if n <= 40 {
                pull["state"] = json!("closed");
                pull["merged"] = json!(true);
                pull["merged_at"] = json!(edited(n));
            }
        }
    });
    (server, moving, gitea, cursor)
}

fn every_pr() -> Vec<String> {
    let mut all: Vec<String> = (1..=260).map(pr_entity).collect();
    all.sort();
    all
}

/// ADPT-4 for pull requests. A week away: 260 pull requests updated since the
/// watermark, the 40 merged on day one the oldest of them, and a budget of
/// 200. The first incremental run reads the newest 200 and stops; its
/// position continues from the oldest it examined, so the second reads the
/// other 60 -- the 40 merged ones among them -- and the third is idle.
#[tokio::test]
async fn an_incremental_run_the_budget_stopped_is_continued_by_the_next() {
    let (_server, _moving, gitea, cursor) = a_week_away(None).await;

    let (first, cursor) = run(&*gitea, Some(&cursor)).await;
    let first_prs = emitted(&first, "pr");
    assert_eq!(first_prs.len(), 200, "the budget bounds the run");
    assert!(
        !first_prs.contains(&pr_entity(60)) && first_prs.contains(&pr_entity(61)),
        "the newest 200: 61 to 260"
    );
    assert_eq!(
        instant(&position(&cursor, PAYOUT)["pulls_catching_up"]["below"]),
        instant(&json!(edited(61))),
        "the next run continues below the oldest record this one examined"
    );
    assert_eq!(
        instant(&position(&cursor, PAYOUT)["pulls_updated_to"]),
        instant(&json!(at(260))),
        "and the watermark stays until the 60 below it are read"
    );

    let (second, cursor) = run(&*gitea, Some(&cursor)).await;
    let mut all: Vec<String> = first_prs;
    all.extend(emitted(&second, "pr"));
    all.sort();
    assert_eq!(all, every_pr(), "all 260 mirrored, each once");
    for n in 1..=40 {
        let item = second
            .iter()
            .find(|i| i.entity.to_string() == pr_entity(n))
            .unwrap_or_else(|| panic!("#{n} is read on the second run"));
        assert_eq!(item.payload["merged"], json!(true), "#{n} reads as merged");
    }

    let (idle, same) = run(&*gitea, Some(&cursor)).await;
    assert!(
        emitted(&idle, "pr").is_empty(),
        "{:?}",
        emitted(&idle, "pr")
    );
    assert_eq!(same, cursor, "an idle run returns its cursor");
    assert_eq!(
        instant(&position(&cursor, PAYOUT)["pulls_updated_to"]),
        instant(&json!(edited(260))),
        "caught up: the watermark is the newest delivered"
    );
    assert!(position(&cursor, PAYOUT).get("pulls_catching_up").is_none());
}

/// A hint the server no longer honours is not trusted: the same week, but
/// the instance stops capping its pages between the two runs, so page 20 is
/// past the end of the listing. The catch-up starts again from page 1 and
/// still reads the 60.
#[tokio::test]
async fn a_catch_up_whose_page_moved_starts_from_the_first_page() {
    let (_server, moving, gitea, cursor) = a_week_away(Some(10)).await;
    let (first, cursor) = run(&*gitea, Some(&cursor)).await;
    moving.with(|world| world.cap = None);

    let (second, _) = run(&*gitea, Some(&cursor)).await;
    let mut all = emitted(&first, "pr");
    all.extend(emitted(&second, "pr"));
    all.sort();
    assert_eq!(all, every_pr());
}

/// A pull request updated while the catch-up is under way is not held back
/// by it: the run that closes the window walks on from the top with what is
/// left of its budget.
#[tokio::test]
async fn the_run_that_closes_a_catch_up_also_reads_what_changed_since() {
    let (_server, moving, gitea, cursor) = a_week_away(None).await;
    let (_, cursor) = run(&*gitea, Some(&cursor)).await;
    moving.with(|world| {
        let pull = world
            .pulls
            .get_mut(PAYOUT)
            .and_then(|all| all.iter_mut().find(|p| p["number"] == 250))
            .expect("#250 is in the fixture");
        pull["updated_at"] = json!(at(9 * DAY));
        pull["title"] = json!("Work, reviewed");
    });

    let (second, cursor) = run(&*gitea, Some(&cursor)).await;
    let second_prs = emitted(&second, "pr");
    assert_eq!(second_prs.len(), 61, "the 60 and #250: {second_prs:?}");
    assert!(second_prs.contains(&pr_entity(250)));
    assert_eq!(
        instant(&position(&cursor, PAYOUT)["pulls_updated_to"]),
        instant(&json!(at(9 * DAY)))
    );
}

/// ADPT-4 for commits: a push of 150 commits on `main` against a budget of
/// 100. The first incremental run reads the newest 100 and stops; the second
/// reads the other 50 although `main`'s head has not moved since; the third
/// is idle.
#[tokio::test]
async fn an_incremental_commit_walk_the_budget_stopped_is_continued_by_the_next() {
    let key = format!("{PAYOUT}@main");
    let world = World {
        repos: vec![repository(1, "payout-service", &at(0))],
        branches: BTreeMap::from([(
            PAYOUT.to_owned(),
            vec![support::branch("main", &sha(1), "start", &at(0))],
        )]),
        commits: BTreeMap::from([(key.clone(), vec![support::commit(&sha(1), "start", &at(0))])]),
        ..World::default()
    };
    let (server, moving) = Moving::start(world).await;
    let gitea = gitea(
        &server,
        json!({ "prs_per_repo": 0, "commits_per_repo": 100 }),
    );
    let (_, cursor) = run(&*gitea, None).await;

    let pushed = |k: u64| (sha(1000 + k), at(60 * seconds(k)));
    moving.with(|world| {
        let history = world.commits.get_mut(&key).expect("main has history");
        for k in 1..=150 {
            let (id, when) = pushed(k);
            history.insert(0, support::commit(&id, "work", &when));
        }
        let (head, when) = pushed(150);
        world.branches.insert(
            PAYOUT.to_owned(),
            vec![support::branch("main", &head, "work", &when)],
        );
    });

    let (first, cursor) = run(&*gitea, Some(&cursor)).await;
    let first_commits = emitted(&first, "commit");
    assert_eq!(first_commits.len(), 100, "the budget bounds the run");
    let pending = &position(&cursor, PAYOUT)["commits_catching_up"]["pending"];
    assert_eq!(
        pending[0]["resume_after"],
        json!(pushed(51).0),
        "the next run resumes after the last commit this one delivered"
    );
    assert_eq!(
        pending[0]["stop"],
        json!(sha(1)),
        "and stops at the previously synced head"
    );

    let (second, cursor) = run(&*gitea, Some(&cursor)).await;
    let mut all: Vec<String> = first_commits;
    all.extend(emitted(&second, "commit"));
    all.sort();
    let mut expected: Vec<String> = (1..=150)
        .map(|k| format!("gitea:{PAYOUT}@{}", pushed(k).0))
        .collect();
    expected.sort();
    assert_eq!(all, expected, "all 150 mirrored, each once");

    let (idle, same) = run(&*gitea, Some(&cursor)).await;
    assert!(idle.is_empty(), "{idle:?}");
    assert_eq!(same, cursor);
    assert!(
        position(&cursor, PAYOUT)
            .get("commits_catching_up")
            .is_none()
    );
    assert_eq!(
        position(&cursor, PAYOUT)["branches"]["main"],
        json!(pushed(150).0)
    );
}

/// The same cut, with a second branch the cut-short walk never started and a
/// push to `main` while the catch-up is pending. The next run finishes `main`'s
/// window, walks `feature` from its head, and then reads `main`'s new commit
/// from where the cut-short walk's newest commit stood -- not from `feature`'s
/// newer commits, which would pass over it.
#[tokio::test]
async fn a_commit_catch_up_finishes_every_branch_and_then_reads_what_moved() {
    let main = format!("{PAYOUT}@main");
    let feature = format!("{PAYOUT}@feature");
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
            (main.clone(), vec![base.clone()]),
            (feature.clone(), vec![base]),
        ]),
        ..World::default()
    };
    let (server, moving) = Moving::start(world).await;
    let gitea = gitea(
        &server,
        json!({ "prs_per_repo": 0, "commits_per_repo": 100 }),
    );
    let (_, cursor) = run(&*gitea, None).await;

    // 150 on main up to 09:30, 30 on feature after that.
    let on_main = |k: u64| (sha(1000 + k), at(60 * seconds(k)));
    let on_feature = |j: u64| (sha(2000 + j), at(9_000 + 60 * seconds(j)));
    moving.with(|world| {
        for (key, name, pushed) in [
            (&main, "main", (1..=150).map(on_main).collect::<Vec<_>>()),
            (
                &feature,
                "feature",
                (1..=30).map(on_feature).collect::<Vec<_>>(),
            ),
        ] {
            let history = world.commits.get_mut(key).expect("a history");
            for (id, when) in &pushed {
                history.insert(0, support::commit(id, "work", when));
            }
            let (head, when) = pushed.last().expect("pushed").clone();
            let branches = world.branches.get_mut(PAYOUT).expect("branches");
            let branch = branches
                .iter_mut()
                .find(|b| b["name"] == name)
                .expect("listed");
            *branch = support::branch(name, &head, "work", &when);
        }
    });
    let (first, cursor) = run(&*gitea, Some(&cursor)).await;
    assert_eq!(emitted(&first, "commit").len(), 100);
    let pos = position(&cursor, PAYOUT);
    let pending_branches: Vec<&str> = pos["commits_catching_up"]["pending"]
        .as_array()
        .expect("pending catch-up legs")
        .iter()
        .map(|entry| entry["branch"].as_str().expect("a branch name"))
        .collect();
    assert_eq!(pending_branches, vec!["main", "feature"]);

    // A commit on main dated between main's newest and feature's.
    let late = (sha(3000), at(9_500));
    moving.with(|world| {
        world
            .commits
            .get_mut(&main)
            .expect("main")
            .insert(0, support::commit(&late.0, "late", &late.1));
        let branches = world.branches.get_mut(PAYOUT).expect("branches");
        let branch = branches
            .iter_mut()
            .find(|b| b["name"] == "main")
            .expect("main");
        *branch = support::branch("main", &late.0, "late", &late.1);
    });
    let (second, cursor) = run(&*gitea, Some(&cursor)).await;

    let mut all = emitted(&first, "commit");
    all.extend(emitted(&second, "commit"));
    all.sort();
    let mut expected: Vec<String> = (1..=150)
        .map(|k| on_main(k).0)
        .chain((1..=30).map(|j| on_feature(j).0))
        .chain([late.0.clone()])
        .map(|id| format!("gitea:{PAYOUT}@{id}"))
        .collect();
    expected.sort();
    assert_eq!(all, expected, "every commit, once each");
    assert!(
        position(&cursor, PAYOUT)
            .get("commits_catching_up")
            .is_none()
    );

    let (idle, same) = run(&*gitea, Some(&cursor)).await;
    assert!(idle.is_empty(), "{idle:?}");
    assert_eq!(same, cursor);
}

/// Push `commits` (oldest first, each `(sha_num, timestamp)`) onto `branch`.
fn push_commits(world: &mut World, branch: &str, commits: &[(u64, String)]) {
    let key = format!("{PAYOUT}@{branch}");
    let history = world.commits.entry(key).or_default();
    for (id, when) in commits {
        history.insert(0, support::commit(&sha(*id), "work", when));
    }
    let (head, when) = commits.last().expect("at least one commit");
    let branches = world.branches.entry(PAYOUT.to_owned()).or_default();
    if let Some(existing) = branches.iter_mut().find(|b| b["name"] == branch) {
        *existing = support::branch(branch, &sha(*head), "work", when);
    } else {
        branches.push(support::branch(branch, &sha(*head), "work", when));
    }
}

fn commit_entities(ids: &[u64]) -> Vec<String> {
    let mut out: Vec<String> = ids
        .iter()
        .map(|id| format!("gitea:{PAYOUT}@{}", sha(*id)))
        .collect();
    out.sort();
    out
}

/// #3272: a second push to a branch whose first push is cut by the budget must
/// not be missed.
///
/// Exact scenario from the issue with `commits_per_repo: 2`:
/// 1. `main` gains 11..=15. Run 1 delivers 15 and 14 and is cut.
/// 2. Commit 16 is pushed to `main`.
/// 3. Run 2 delivers 13 and 12 and is cut on `main` again; 16 is queued behind
///    the cut instead of being dropped because `main` is already in catch-up.
/// 4. Run 3 delivers 11 and 16 and closes the catch-up.
/// 5. Run 4 is idle.
#[tokio::test]
async fn a_second_push_to_a_cut_branch_is_not_missed() {
    let base = support::commit(&sha(10), "base", &at(0));
    let world = World {
        repos: vec![repository(1, "payout-service", &at(0))],
        branches: BTreeMap::from([(
            PAYOUT.to_owned(),
            vec![support::branch("main", &sha(10), "base", &at(0))],
        )]),
        commits: BTreeMap::from([(format!("{PAYOUT}@main"), vec![base])]),
        ..World::default()
    };
    let (server, moving) = Moving::start(world).await;
    let source = gitea(&server, json!({ "prs_per_repo": 0, "commits_per_repo": 2 }));
    let (_, cursor) = run(&*source, None).await;

    moving.with(|world| {
        let batch: Vec<(u64, String)> = (11..=15).map(|n| (n, at(60 * seconds(n)))).collect();
        push_commits(world, "main", &batch);
    });
    let (run1, cursor) = run(&*source, Some(&cursor)).await;
    assert_eq!(emitted(&run1, "commit"), commit_entities(&[14, 15]));

    moving.with(|world| {
        push_commits(world, "main", &[(16, at(60 * 16))]);
    });
    let (run2, cursor) = run(&*source, Some(&cursor)).await;
    assert_eq!(emitted(&run2, "commit"), commit_entities(&[12, 13]));

    let (run3, cursor) = run(&*source, Some(&cursor)).await;
    assert_eq!(emitted(&run3, "commit"), commit_entities(&[11, 16]));
    assert!(
        position(&cursor, PAYOUT)
            .get("commits_catching_up")
            .is_none(),
        "{}",
        position(&cursor, PAYOUT)
    );

    let (idle, same) = run(&*source, Some(&cursor)).await;
    assert!(idle.is_empty(), "{idle:?}");
    assert_eq!(same, cursor);
}

/// #3272: multiple pushes arriving across consecutive runs while a branch is
/// cut (alongside another branch in catch-up) all arrive once each.
#[tokio::test]
async fn multiple_pushes_to_a_cut_branch_and_another_branch_all_arrive_once() {
    let base = support::commit(&sha(10), "base", &at(0));
    let world = World {
        repos: vec![repository(1, "payout-service", &at(0))],
        branches: BTreeMap::from([(
            PAYOUT.to_owned(),
            vec![
                support::branch("main", &sha(10), "base", &at(0)),
                support::branch("feature", &sha(10), "base", &at(0)),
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

    moving.with(|world| {
        let main_batch: Vec<(u64, String)> = (11..=15).map(|n| (n, at(60 * seconds(n)))).collect();
        let feat_batch: Vec<(u64, String)> = (21..=23).map(|n| (n, at(60 * seconds(n)))).collect();
        push_commits(world, "main", &main_batch);
        push_commits(world, "feature", &feat_batch);
    });
    let (run1, cursor) = run(&*source, Some(&cursor)).await;
    let mut delivered = emitted(&run1, "commit");

    // Second push to `main` while `main` is still cut.
    moving.with(|world| push_commits(world, "main", &[(16, at(60 * 16))]));
    let (run2, cursor) = run(&*source, Some(&cursor)).await;
    delivered.extend(emitted(&run2, "commit"));

    // Third push to `main` while both `main`'s cut leg and its queued leg stand.
    moving.with(|world| {
        push_commits(world, "main", &[(17, at(60 * 17)), (18, at(60 * 18))]);
    });
    let mut cursor = cursor;
    for _ in 0..8 {
        let (items, next) = run(&*source, Some(&cursor)).await;
        if items.is_empty() {
            assert_eq!(next, cursor, "idle run returns cursor unchanged");
            break;
        }
        delivered.extend(emitted(&items, "commit"));
        cursor = next;
    }
    delivered.sort();
    assert_eq!(
        delivered,
        commit_entities(&[11, 12, 13, 14, 15, 16, 17, 18, 21, 22, 23]),
        "every commit from both branches and all pushes delivered once each"
    );
    assert!(
        position(&cursor, PAYOUT)
            .get("commits_catching_up")
            .is_none()
    );
}

/// #3250: a commit made before the last sync and pushed after it is mirrored
/// because moved branches are walked by ancestry rather than by committer date.
#[tokio::test]
async fn an_old_dated_commit_pushed_after_last_sync_is_mirrored() {
    let base = support::commit(&sha(1), "base", &at(10_000));
    let world = World {
        repos: vec![repository(1, "payout-service", &at(10_000))],
        branches: BTreeMap::from([(
            PAYOUT.to_owned(),
            vec![support::branch("main", &sha(1), "base", &at(10_000))],
        )]),
        commits: BTreeMap::from([(format!("{PAYOUT}@main"), vec![base])]),
        ..World::default()
    };
    let (server, moving) = Moving::start(world).await;
    let source = gitea(
        &server,
        json!({ "prs_per_repo": 0, "commits_per_repo": 50 }),
    );
    let (_, cursor) = run(&*source, None).await;

    // Push two commits whose committer dates predate the last sync (`at(10_000)`),
    // plus a newer one behind an older one (which `git log --since` would hide).
    moving.with(|world| {
        push_commits(
            world,
            "main",
            &[(2, at(12_000)), (3, at(0)), (4, at(5_000))],
        );
    });
    let (items, cursor) = run(&*source, Some(&cursor)).await;
    assert_eq!(
        emitted(&items, "commit"),
        commit_entities(&[2, 3, 4]),
        "every commit up to the old head arrives regardless of committer date"
    );
    let (idle, same) = run(&*source, Some(&cursor)).await;
    assert!(idle.is_empty(), "{idle:?}");
    assert_eq!(same, cursor);
}

/// #3250: a brand-new branch branched off an existing synced branch with
/// old-dated commits delivers only its own commits and stops at the synced head.
#[tokio::test]
async fn a_new_branch_with_old_dated_commits_delivers_only_its_own_commits() {
    let older = support::commit(&sha(1), "older", &at(5_000));
    let main_head = support::commit(&sha(2), "main", &at(10_000));
    let world = World {
        repos: vec![repository(1, "payout-service", &at(10_000))],
        branches: BTreeMap::from([(
            PAYOUT.to_owned(),
            vec![support::branch("main", &sha(2), "main", &at(10_000))],
        )]),
        commits: BTreeMap::from([(
            format!("{PAYOUT}@main"),
            vec![main_head.clone(), older.clone()],
        )]),
        ..World::default()
    };
    let (server, moving) = Moving::start(world).await;
    let source = gitea(
        &server,
        json!({ "prs_per_repo": 0, "commits_per_repo": 50 }),
    );
    let (_, cursor) = run(&*source, None).await;

    moving.with(|world| {
        world
            .commits
            .insert(format!("{PAYOUT}@feature/old-work"), vec![main_head, older]);
        push_commits(world, "feature/old-work", &[(3, at(100)), (4, at(200))]);
    });
    let (items, cursor) = run(&*source, Some(&cursor)).await;
    assert_eq!(
        emitted(&items, "commit"),
        commit_entities(&[3, 4]),
        "stops at main's synced head without re-delivering main's history"
    );
    let (idle, same) = run(&*source, Some(&cursor)).await;
    assert!(idle.is_empty(), "{idle:?}");
    assert_eq!(same, cursor);
}

/// #3250: a first sync in which every commit is dated in the future still
/// records every branch's head SHA, so the first push over the budget is
/// caught up instead of being cut as a first sync.
#[tokio::test]
async fn a_first_sync_with_only_future_dated_commits_still_catches_up_the_first_push() {
    let future = "2099-01-01T00:00:00Z";
    let base = support::commit(&sha(1), "future", future);
    let world = World {
        repos: vec![repository(1, "payout-service", &at(0))],
        branches: BTreeMap::from([(
            PAYOUT.to_owned(),
            vec![support::branch("main", &sha(1), "future", future)],
        )]),
        commits: BTreeMap::from([(format!("{PAYOUT}@main"), vec![base])]),
        ..World::default()
    };
    let (server, moving) = Moving::start(world).await;
    let source = gitea(&server, json!({ "prs_per_repo": 0, "commits_per_repo": 2 }));
    let (first, cursor) = run(&*source, None).await;
    assert_eq!(emitted(&first, "commit"), commit_entities(&[1]));

    moving.with(|world| {
        push_commits(
            world,
            "main",
            &[
                (11, at(0)),
                (12, at(10)),
                (13, at(20)),
                (14, at(30)),
                (15, at(40)),
            ],
        );
    });
    let mut delivered = Vec::new();
    let mut cursor = cursor;
    for _ in 0..5 {
        let (items, next) = run(&*source, Some(&cursor)).await;
        if items.is_empty() {
            assert_eq!(next, cursor);
            break;
        }
        delivered.extend(emitted(&items, "commit"));
        cursor = next;
    }
    delivered.sort();
    assert_eq!(
        delivered,
        commit_entities(&[11, 12, 13, 14, 15]),
        "all 5 commits delivered via catch-up despite future-dated first sync"
    );
    assert!(
        position(&cursor, PAYOUT)
            .get("commits_catching_up")
            .is_none()
    );
}

/// #3250 / #3239 supplement 1 finding 4: a commit below a budget cut whose
/// committer date is later than the commit where the cut fell is delivered.
#[tokio::test]
async fn a_commit_below_a_cut_dated_later_than_the_cut_is_delivered() {
    let base = support::commit(&sha(1), "base", &at(0));
    let world = World {
        repos: vec![repository(1, "payout-service", &at(0))],
        branches: BTreeMap::from([(
            PAYOUT.to_owned(),
            vec![support::branch("main", &sha(1), "base", &at(0))],
        )]),
        commits: BTreeMap::from([(format!("{PAYOUT}@main"), vec![base])]),
        ..World::default()
    };
    let (server, moving) = Moving::start(world).await;
    let source = gitea(&server, json!({ "prs_per_repo": 0, "commits_per_repo": 2 }));
    let (_, cursor) = run(&*source, None).await;

    // 13 sits below the cut (after 14 and 15) yet carries a later timestamp.
    moving.with(|world| {
        push_commits(
            world,
            "main",
            &[(12, at(100)), (13, at(900)), (14, at(200)), (15, at(300))],
        );
    });
    let (run1, cursor) = run(&*source, Some(&cursor)).await;
    assert_eq!(emitted(&run1, "commit"), commit_entities(&[14, 15]));
    let (run2, cursor) = run(&*source, Some(&cursor)).await;
    assert_eq!(emitted(&run2, "commit"), commit_entities(&[12, 13]));
    let (idle, same) = run(&*source, Some(&cursor)).await;
    assert!(idle.is_empty(), "{idle:?}");
    assert_eq!(same, cursor);
}

/// A deep commit catch-up resumes via its page hint and recovers cleanly both
/// when new pushes shift `resume_after` onto a later page and when a server's
/// page cap grows and shifts `resume_after` onto an earlier page.
#[tokio::test]
async fn a_deep_commit_catch_up_resumes_when_pushes_or_page_size_shift_its_page() {
    for lift_cap in [false, true] {
        let base = support::commit(&sha(1), "base", &at(0));
        let world = World {
            cap: Some(10),
            repos: vec![repository(1, "payout-service", &at(0))],
            branches: BTreeMap::from([(
                PAYOUT.to_owned(),
                vec![support::branch("main", &sha(1), "base", &at(0))],
            )]),
            commits: BTreeMap::from([(format!("{PAYOUT}@main"), vec![base])]),
            ..World::default()
        };
        let (server, moving) = Moving::start(world).await;
        let source = gitea(
            &server,
            json!({ "prs_per_repo": 0, "commits_per_repo": 100 }),
        );
        let (_, cursor) = run(&*source, None).await;

        moving.with(|world| {
            let batch: Vec<(u64, String)> = (1001..=1150).map(|n| (n, at(seconds(n)))).collect();
            push_commits(world, "main", &batch);
        });
        let (run1, cursor) = run(&*source, Some(&cursor)).await;
        assert_eq!(emitted(&run1, "commit").len(), 100);
        assert_eq!(
            position(&cursor, PAYOUT)["commits_catching_up"]["pending"][0]["page"],
            json!(10)
        );

        moving.with(|world| {
            if lift_cap {
                world.cap = None;
            }
            let extra: Vec<(u64, String)> = (1151..=1155).map(|n| (n, at(seconds(n)))).collect();
            push_commits(world, "main", &extra);
        });
        let (run2, cursor) = run(&*source, Some(&cursor)).await;
        let mut all = emitted(&run1, "commit");
        all.extend(emitted(&run2, "commit"));
        all.sort();
        let expected: Vec<u64> = (1001..=1155).collect();
        assert_eq!(all, commit_entities(&expected), "lift_cap={lift_cap}");
        assert!(
            position(&cursor, PAYOUT)
                .get("commits_catching_up")
                .is_none()
        );
        let (idle, same) = run(&*source, Some(&cursor)).await;
        assert!(idle.is_empty(), "{idle:?}");
        assert_eq!(same, cursor);
    }
}

/// #3269 scenario A (incremental sync): a branch sharing an entire listing
/// page with a branch walked earlier in the same run (either on page 2 after a
/// merge commit, or right on page 1) must keep paging past the shared page and
/// deliver its own older commit behind it.
#[tokio::test]
async fn a_commit_behind_a_page_shared_with_another_branch_is_not_missed() {
    let base = support::commit(&sha(1), "base", &at(0));
    let main_prev = support::commit(&sha(2), "main-prev", &at(10));
    let world = World {
        cap: Some(5),
        repos: vec![repository(1, "payout-service", &at(0))],
        branches: BTreeMap::from([(
            PAYOUT.to_owned(),
            vec![
                support::branch("main", &sha(2), "main-prev", &at(10)),
                support::branch("feature", &sha(1), "base", &at(0)),
                support::branch("release", &sha(1), "base", &at(0)),
            ],
        )]),
        commits: BTreeMap::from([
            (format!("{PAYOUT}@main"), vec![main_prev, base.clone()]),
            (format!("{PAYOUT}@feature"), vec![base.clone()]),
            (format!("{PAYOUT}@release"), vec![base]),
        ]),
        ..World::default()
    };
    let (server, moving) = Moving::start(world).await;
    let source = gitea(
        &server,
        json!({ "prs_per_repo": 0, "commits_per_repo": 50 }),
    );
    let (_, cursor) = run(&*source, None).await;

    // `main` gains 101..=110 (two full pages of 5) above `sha(2)`.
    // `feature` has older unique commit 201 behind 101..=110 and merge 202 on
    // top, so page 2 of `feature` (106..=102) is 100% in `seen`.
    // `release` shares 106..=110 right on page 1 (100% in `seen`) with older
    // unique commit 301 on page 2 behind it.
    moving.with(|world| {
        let shared: Vec<(u64, String)> = (101..=110).map(|n| (n, at(60 * seconds(n)))).collect();
        push_commits(world, "main", &shared);

        let mut feature_commits = vec![(201, at(5))];
        feature_commits.extend(shared.clone());
        feature_commits.push((202, at(60 * 111)));
        push_commits(world, "feature", &feature_commits);

        let mut release_commits = vec![(301, at(6))];
        release_commits.extend(shared[5..].iter().cloned());
        push_commits(world, "release", &release_commits);
    });

    let (items, cursor) = run(&*source, Some(&cursor)).await;
    let mut expected: Vec<u64> = (101..=110).collect();
    expected.extend([201, 202, 301]);
    assert_eq!(
        emitted(&items, "commit"),
        commit_entities(&expected),
        "every commit delivered once, including older commits behind full shared pages"
    );
    assert!(
        position(&cursor, PAYOUT)
            .get("commits_catching_up")
            .is_none()
    );

    let (idle, same) = run(&*source, Some(&cursor)).await;
    assert!(idle.is_empty(), "{idle:?}");
    assert_eq!(same, cursor);
}

/// #3269 scenario A (first sync): on a full sync with no prior branch heads,
/// a branch whose first or middle page consists entirely of commits already
/// walked on `main` still reaches its own older commit behind that page.
#[tokio::test]
async fn a_first_sync_does_not_miss_a_commit_behind_a_shared_page() {
    let mut main_history: Vec<Value> = (101..=110)
        .rev()
        .map(|n| support::commit(&sha(n), "shared", &at(60 * seconds(n))))
        .collect();
    main_history.push(support::commit(&sha(1), "base", &at(0)));

    let mut feature_history = vec![support::commit(&sha(202), "merge", &at(60 * 111))];
    feature_history.extend(
        (101..=110)
            .rev()
            .map(|n| support::commit(&sha(n), "shared", &at(60 * seconds(n)))),
    );
    feature_history.push(support::commit(&sha(201), "older-feature", &at(5)));
    feature_history.push(support::commit(&sha(1), "base", &at(0)));

    let world = World {
        cap: Some(5),
        repos: vec![repository(1, "payout-service", &at(60 * 111))],
        branches: BTreeMap::from([(
            PAYOUT.to_owned(),
            vec![
                support::branch("main", &sha(110), "shared", &at(60 * 110)),
                support::branch("feature", &sha(202), "merge", &at(60 * 111)),
            ],
        )]),
        commits: BTreeMap::from([
            (format!("{PAYOUT}@main"), main_history),
            (format!("{PAYOUT}@feature"), feature_history),
        ]),
        ..World::default()
    };
    let (server, _moving) = Moving::start(world).await;
    let source = gitea(
        &server,
        json!({ "prs_per_repo": 0, "commits_per_repo": 50 }),
    );
    let (items, cursor) = run(&*source, None).await;
    let mut expected: Vec<u64> = (101..=110).collect();
    expected.extend([1, 201, 202]);
    assert_eq!(
        emitted(&items, "commit"),
        commit_entities(&expected),
        "first sync delivers every shared and unique commit once"
    );

    let (idle, same) = run(&*source, Some(&cursor)).await;
    assert!(idle.is_empty(), "{idle:?}");
    assert_eq!(same, cursor);
}

/// #3269 scenario B: when the budget cuts a push and other branches wait in
/// `pending` catch-up for later runs, commits they share with an earlier
/// branch -- whether at the earlier branch's head (when that branch itself was
/// cut) or at an interior commit -- are not delivered a second time.
#[tokio::test]
async fn a_pending_branch_does_not_re_deliver_commits_shared_with_an_earlier_branch() {
    let base = support::commit(&sha(1), "base", &at(0));
    let world = World {
        cap: Some(5),
        repos: vec![repository(1, "payout-service", &at(0))],
        branches: BTreeMap::from([(
            PAYOUT.to_owned(),
            vec![
                support::branch("main", &sha(1), "base", &at(0)),
                support::branch("feature", &sha(1), "base", &at(0)),
                support::branch("hotfix", &sha(1), "base", &at(0)),
            ],
        )]),
        commits: BTreeMap::from([
            (format!("{PAYOUT}@main"), vec![base.clone()]),
            (format!("{PAYOUT}@feature"), vec![base.clone()]),
            (format!("{PAYOUT}@hotfix"), vec![base]),
        ]),
        ..World::default()
    };
    let (server, moving) = Moving::start(world).await;
    let source = gitea(&server, json!({ "prs_per_repo": 0, "commits_per_repo": 3 }));
    let (_, cursor) = run(&*source, None).await;

    // `main` gains 11..=15.
    // `feature` branches off `main`'s head (15) and adds 21.
    // `hotfix` branches off `main`'s interior commit (13) and adds 31..=32.
    moving.with(|world| {
        let on_main: Vec<(u64, String)> = (11..=15).map(|n| (n, at(60 * seconds(n)))).collect();
        push_commits(world, "main", &on_main);

        let mut on_feature = on_main.clone();
        on_feature.push((21, at(60 * 21)));
        push_commits(world, "feature", &on_feature);

        let mut on_hotfix = on_main[..3].to_vec();
        on_hotfix.push((31, at(60 * 31)));
        on_hotfix.push((32, at(60 * 32)));
        push_commits(world, "hotfix", &on_hotfix);
    });

    let mut delivered = Vec::new();
    let mut cursor = cursor;
    for _ in 0..6 {
        let (items, next) = run(&*source, Some(&cursor)).await;
        if items.is_empty() {
            assert_eq!(next, cursor, "idle run returns cursor unchanged");
            break;
        }
        delivered.extend(emitted(&items, "commit"));
        cursor = next;
    }
    delivered.sort();
    assert_eq!(
        delivered,
        commit_entities(&[11, 12, 13, 14, 15, 21, 31, 32]),
        "each commit across main, feature, and hotfix delivered exactly once"
    );
    assert!(
        position(&cursor, PAYOUT)
            .get("commits_catching_up")
            .is_none()
    );
}

/// #3269 scenarios A and B together: `main` finishes in run 1 while `feature`
/// (which merged `main` on top of an older unique commit) is cut right before
/// the shared page. Run 2 must skip the shared commits without stopping
/// prematurely at `main`'s head and deliver `feature`'s older unique commit
/// once.
#[tokio::test]
async fn a_pending_branch_delivers_its_older_commit_behind_a_shared_page_without_duplicates() {
    let base = support::commit(&sha(1), "base", &at(0));
    let world = World {
        cap: Some(5),
        repos: vec![repository(1, "payout-service", &at(0))],
        branches: BTreeMap::from([(
            PAYOUT.to_owned(),
            vec![
                support::branch("main", &sha(1), "base", &at(0)),
                support::branch("feature", &sha(1), "base", &at(0)),
            ],
        )]),
        commits: BTreeMap::from([
            (format!("{PAYOUT}@main"), vec![base.clone()]),
            (format!("{PAYOUT}@feature"), vec![base]),
        ]),
        ..World::default()
    };
    let (server, moving) = Moving::start(world).await;
    let source = gitea(&server, json!({ "prs_per_repo": 0, "commits_per_repo": 6 }));
    let (_, cursor) = run(&*source, None).await;

    moving.with(|world| {
        let shared: Vec<(u64, String)> = (101..=105).map(|n| (n, at(60 * seconds(n)))).collect();
        push_commits(world, "main", &shared);

        let mut on_feature = vec![(201, at(5))];
        on_feature.extend(shared);
        on_feature.push((202, at(60 * 106)));
        push_commits(world, "feature", &on_feature);
    });

    // Run 1 (budget 6): delivers 101..=105 on `main` (finishing `main`) and
    // merge 202 on `feature`, cutting right before the shared page 105..=101.
    let (run1, cursor) = run(&*source, Some(&cursor)).await;
    assert_eq!(
        emitted(&run1, "commit"),
        commit_entities(&[101, 102, 103, 104, 105, 202])
    );

    // Run 2: skips 105..=101 via persisted `seen` (without stopping at
    // `main`'s synced head 105) and delivers 201 alone.
    let (run2, cursor) = run(&*source, Some(&cursor)).await;
    assert_eq!(emitted(&run2, "commit"), commit_entities(&[201]));
    assert!(
        position(&cursor, PAYOUT)
            .get("commits_catching_up")
            .is_none()
    );

    let (idle, same) = run(&*source, Some(&cursor)).await;
    assert!(idle.is_empty(), "{idle:?}");
    assert_eq!(same, cursor);
}

// -- a walk from the top that the budget cut short (#3153) -------------------

/// Five pull requests synced once, then all five changed, the oldest change a
/// merge. The budget is two a run. `owners` scopes the second source; the
/// cursor is the one the first, unscoped one left.
async fn five_changed(owners: Value) -> (MockServer, Moving, Box<dyn Source>, String) {
    let world = World {
        repos: vec![
            repository(1, "payout-service", &at(0)),
            support::repo("elsewhere", "unrelated", &at(0)),
        ],
        pulls: BTreeMap::from([(
            PAYOUT.to_owned(),
            (1..=5u64)
                .map(|n| support::pull(n, "Work", "", &at(seconds(n)), 0))
                .collect(),
        )]),
        ..World::default()
    };
    let (server, moving) = Moving::start(world).await;
    let budget = json!({ "prs_per_repo": 2, "commits_per_repo": 0 });
    let (_, cursor) = run(&*gitea(&server, budget.clone()), None).await;
    moving.with(|world| change_pulls(world, 1..=5));
    let mut scoped = budget;
    scoped["owners"] = owners;
    let source = gitea(&server, scoped);
    (server, moving, source, cursor)
}

/// Change these pull requests a day on, in the order of their numbers. The
/// first is merged.
fn change_pulls(world: &mut World, numbers: std::ops::RangeInclusive<u64>) {
    let first = *numbers.start();
    for pull in world.pulls.get_mut(PAYOUT).expect("the fixture has pulls") {
        let n = pull["number"].as_u64().expect("a number");
        if numbers.contains(&n) {
            pull["updated_at"] = json!(at(DAY + seconds(n)));
        }
        if n == first {
            pull["state"] = json!("closed");
            pull["merged"] = json!(true);
        }
    }
}

/// A backfill that is handed `discarded`: what it handed, and its position.
async fn backfill(source: &dyn Source, discarded: &str) -> (Vec<SyncItem>, String) {
    let mut sink = VecSink(Vec::new());
    let next = source
        .sync_anew(discarded.to_owned(), &mut sink)
        .await
        .expect("the backfill succeeds");
    assert!(sink.0.iter().all(|i| !i.deleted), "{:?}", sink.0);
    (sink.0, next)
}

fn prs(numbers: &[u64]) -> Vec<String> {
    numbers.iter().copied().map(pr_entity).collect()
}

/// The runs from `cursor` hand the pull requests 1 to 3, the merge among
/// them, each once. Then one is idle, on the newest change as its watermark.
async fn reads_the_other_three(source: &dyn Source, mut cursor: String) {
    let mut read = Vec::new();
    for _ in 0..2 {
        let (items, next) = run(source, Some(&cursor)).await;
        read.extend(items.into_iter().filter(|i| i.kind == "pr"));
        cursor = next;
    }
    assert_eq!(emitted(&read, "pr"), prs(&[1, 2, 3]));
    let merged = read
        .iter()
        .find(|i| i.entity.to_string() == pr_entity(1))
        .expect("#1 is read");
    assert_eq!(merged.payload["merged"], json!(true));
    let (idle, same) = run(source, Some(&cursor)).await;
    assert!(idle.is_empty(), "{idle:?}");
    assert_eq!(same, cursor);
    let settled = position(&cursor, PAYOUT);
    assert_eq!(
        instant(&settled["pulls_updated_to"]),
        instant(&json!(at(DAY + 5)))
    );
    assert!(settled.get("pulls_catching_up").is_none(), "{settled}");
}

/// A backfill reads the newest of the budget and no further. Where that ends
/// above the watermark of the position it discards, the changes in between
/// were read by nobody, and a pull request merged there would stay open in
/// the mirror. So its position keeps that watermark and a catch-up down to
/// it, as an incremental run the budget stopped leaves one (#1624).
#[tokio::test]
async fn a_backfill_cut_short_above_the_old_watermark_leaves_a_catch_up_down_to_it() {
    let (_server, _moving, source, cursor) = five_changed(json!([])).await;
    let (handed, after) = backfill(&*source, &cursor).await;
    assert_eq!(emitted(&handed, "pr"), prs(&[4, 5]));
    let owed = position(&after, PAYOUT);
    assert_eq!(
        owed["pulls_updated_to"],
        position(&cursor, PAYOUT)["pulls_updated_to"]
    );
    assert_eq!(
        instant(&owed["pulls_catching_up"]["below"]),
        instant(&json!(at(DAY + 4)))
    );
    reads_the_other_three(&*source, after).await;
}

/// One that got down to the old watermark owes nothing: its position is the
/// walk's own, and the next run is idle.
#[tokio::test]
async fn a_backfill_that_reached_the_old_watermark_leaves_no_catch_up() {
    let (_server, moving, source, _) = five_changed(json!([])).await;
    // Synced again from the top, so the old watermark is the fifth's change.
    let (_, cursor) = run(&*source, None).await;
    moving.with(|world| {
        let pulls = world.pulls.get_mut(PAYOUT).expect("the fixture has pulls");
        pulls
            .iter_mut()
            .find(|pull| pull["number"] == json!(3))
            .expect("#3")["updated_at"] = json!(at(2 * DAY));
    });
    let (handed, after) = backfill(&*source, &cursor).await;
    assert_eq!(emitted(&handed, "pr"), prs(&[3, 5]));
    let settled = position(&after, PAYOUT);
    assert!(settled.get("pulls_catching_up").is_none(), "{settled}");
    assert_eq!(
        instant(&settled["pulls_updated_to"]),
        instant(&json!(at(2 * DAY)))
    );
    let (idle, same) = run(&*source, Some(&after)).await;
    assert!(idle.is_empty(), "{idle:?}");
    assert_eq!(same, after);
}

#[tokio::test]
async fn a_second_backfill_still_owes_the_window() {
    let (_server, _moving, source, cursor) = five_changed(json!([])).await;
    let (_, after) = backfill(&*source, &cursor).await;
    let (handed, after) = backfill(&*source, &after).await;
    assert_eq!(emitted(&handed, "pr"), prs(&[4, 5]), "handed again");
    reads_the_other_three(&*source, after).await;
}

/// The position a backfill discards may itself be catching up. Its watermark
/// is the one before the cut, so the new window reaches down to it and
/// contains the old one.
#[tokio::test]
async fn a_backfill_over_an_unfinished_catch_up_owes_down_to_its_watermark() {
    let (_server, _moving, source, cursor) = five_changed(json!([])).await;
    let (_, cut) = run(&*source, Some(&cursor)).await;
    assert!(
        position(&cut, PAYOUT)["pulls_catching_up"].is_object(),
        "{cut}"
    );
    let (_, after) = backfill(&*source, &cut).await;
    assert_eq!(
        position(&after, PAYOUT)["pulls_updated_to"],
        position(&cursor, PAYOUT)["pulls_updated_to"]
    );
    reads_the_other_three(&*source, after).await;
}

/// The cut one of the two catch-ups names other pull requests than the
/// backfill left unread, once something changed in between. The backfill
/// reads the newest two, so the window it leaves starts right below those and
/// holds what the cut run had read as well. The old window would skip them,
/// and a backfill is there to hand them again.
#[tokio::test]
async fn a_backfill_over_an_unfinished_catch_up_opens_a_window_of_its_own() {
    let (_server, moving, source, cursor) = five_changed(json!([])).await;
    let (first, cut) = run(&*source, Some(&cursor)).await;
    assert_eq!(emitted(&first, "pr"), prs(&[4, 5]));
    moving.with(|world| {
        for pull in world.pulls.get_mut(PAYOUT).expect("the fixture has pulls") {
            let n = pull["number"].as_u64().expect("a number");
            if (2..=3).contains(&n) {
                pull["updated_at"] = json!(at(2 * DAY + seconds(n)));
            }
        }
    });

    let (handed, after) = backfill(&*source, &cut).await;
    assert_eq!(emitted(&handed, "pr"), prs(&[2, 3]));
    let owed = position(&after, PAYOUT);
    assert_eq!(
        owed["pulls_updated_to"],
        position(&cursor, PAYOUT)["pulls_updated_to"],
        "the watermark from before the cut"
    );
    assert_eq!(
        instant(&owed["pulls_catching_up"]["below"]),
        instant(&json!(at(2 * DAY + 2)))
    );

    let mut read = Vec::new();
    let mut next = after;
    for _ in 0..2 {
        let (items, moved) = run(&*source, Some(&next)).await;
        read.extend(items);
        next = moved;
    }
    assert_eq!(emitted(&read, "pr"), prs(&[1, 4, 5]));
    let (idle, same) = run(&*source, Some(&next)).await;
    assert!(idle.is_empty(), "{idle:?}");
    assert_eq!(same, next);
}

/// A narrowed scope drops the position too, and the run that follows walks
/// from the top. What it owes of a repository still in scope is the same.
#[tokio::test]
async fn a_narrowed_run_cut_short_above_the_old_watermark_leaves_a_catch_up() {
    let (_server, _moving, source, cursor) = five_changed(json!(["tidewater"])).await;
    let (handed, after) = run(&*source, Some(&cursor)).await;
    assert_eq!(emitted(&handed, "pr"), prs(&[4, 5]));
    assert!(position(&after, "elsewhere/unrelated").is_null(), "{after}");
    reads_the_other_three(&*source, after).await;
}

/// A repository the old position does not hold was never synced, so a walk
/// the budget cut short owes it nothing: the budget bounds what is mirrored
/// (ADR-0003).
#[tokio::test]
async fn a_repository_the_old_position_did_not_hold_owes_nothing() {
    let (_server, _moving, source, cursor) = five_changed(json!([])).await;
    let mut without: Value = serde_json::from_str(&cursor).expect("JSON");
    without["repos"]
        .as_object_mut()
        .expect("the repositories")
        .remove(PAYOUT);
    let (handed, after) = backfill(&*source, &without.to_string()).await;
    assert_eq!(emitted(&handed, "pr"), prs(&[4, 5]));
    let blank = position(&after, PAYOUT);
    assert!(blank.get("pulls_catching_up").is_none(), "{blank}");
    assert_eq!(
        instant(&blank["pulls_updated_to"]),
        instant(&json!(at(DAY + 5)))
    );
}

/// The same beside a repository the position does hold. What that one was
/// synced up to says nothing about the new one.
#[tokio::test]
async fn a_new_repository_owes_nothing_of_another_ones_watermark() {
    const ELSEWHERE: &str = "elsewhere/unrelated";
    let world = World {
        repos: vec![support::repo("elsewhere", "unrelated", &at(0))],
        pulls: BTreeMap::from([(
            ELSEWHERE.to_owned(),
            vec![support::pull(9, "Old work", "", &at(5), 0)],
        )]),
        ..World::default()
    };
    let (server, moving) = Moving::start(world).await;
    let source = gitea(&server, json!({ "prs_per_repo": 2, "commits_per_repo": 0 }));
    let (_, cursor) = run(&*source, None).await;
    assert_eq!(
        instant(&position(&cursor, ELSEWHERE)["pulls_updated_to"]),
        instant(&json!(at(5)))
    );
    moving.with(|world| {
        world.repos.push(repository(2, "payout-service", &at(DAY)));
        let pulls = (1..=5u64)
            .map(|n| support::pull(n, "Work", "", &at(DAY + seconds(n)), 0))
            .collect();
        world.pulls.insert(PAYOUT.to_owned(), pulls);
    });

    let (_, after) = backfill(&*source, &cursor).await;
    let new = position(&after, PAYOUT);
    assert!(new.get("pulls_catching_up").is_none(), "{new}");
    assert_eq!(
        instant(&new["pulls_updated_to"]),
        instant(&json!(at(DAY + 5)))
    );
}
