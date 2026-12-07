//! The inbox, against a real PostgreSQL.
//!
//! What is asserted here is **what appears in the stream and what happens when
//! the user answers it** -- never how an item was assembled. Each detection
//! rule gets a positive and a negative case in one test, because a rule that
//! fires for everything is as broken as one that never fires and only the
//! negative case catches the first.
//!
//! # Why every test gets a database of its own
//!
//! The derivation is a pass over the **whole** mirror -- that is the point of
//! it -- so the file's shared database cannot isolate these tests the way
//! unique ids isolate the link battery: test A's stream would contain test B's
//! fixtures, and every "and nothing else is in the stream" assertion in this
//! file would be decided by scheduling. `scratch_database` costs one `create
//! database` per test on the same postmaster, and buys assertions that mean
//! what they say. It is the same reasoning `tests/it/suggestions.rs` records.
//!
//! # Why the clock is a fixture
//!
//! Every read takes `now`. A snooze test that read the wall clock would be a
//! coin flip; here "before its date" and "after its date" are two calls with
//! two clocks and nothing sleeps.

use chrono::{DateTime, Duration, TimeZone, Utc};
use knobas_core::entity::EntityRef;
use knobas_core::inbox::{self, Category, Shelf};
use sqlx::PgPool;

/// The accounts this reader is known by -- what `@me` resolves to.
const ME: &str = "mara.lindqvist";

/// Somebody else, for every negative control.
const THEM: &str = "jonas.becker";

fn me() -> Vec<String> {
    vec![ME.to_owned()]
}

/// A fixed clock. Every fixture is dated relative to this, so a test says
/// "eight days ago" rather than doing arithmetic on the wall clock.
fn now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 8, 29, 12, 0, 0).unwrap()
}

fn days_ago(n: i64) -> DateTime<Utc> {
    now() - Duration::days(n)
}

/// A migrated, empty database of this test's own.
async fn scratch() -> PgPool {
    knobas_db::test_util::scratch_database("inbox")
        .await
        .pool(4)
        .await
        .expect("a pool onto this test's own database")
}

/// One mirrored row, as a fixture writes it.
///
/// A struct rather than eight positional arguments, because the three shapes
/// below build it field by field and a test reading `Some(THEM), "", payload`
/// cannot say which of those is the author.
struct Mirrored<'a> {
    source: &'a str,
    kind: &'a str,
    key: &'a str,
    author: Option<&'a str>,
    body: &'a str,
    payload: serde_json::Value,
    updated: DateTime<Utc>,
}

/// One live mirror item: both halves, because every rule reads
/// What the sources in this file declare about where they keep a requested
/// reviewer and an assignee (#277) -- both rules read through the declaration
/// now, so a fixture's source has to have said where its own spellings are,
/// the way its adapter's descriptor does.
///
/// Gitea's `requested_reviewers[].login` and Jira Data Center's
/// `fields.assignee.name`, which are the shapes the fixtures below are written
/// in. A pull request's state and a build's state and pipeline are read
/// through the declaration too (#2364), so `gitea` declares its state as its
/// adapter does, and `teamcity` and `teamcity2` TeamCity's build state and its
/// pipeline: `buildTypeId`, and `buildType.id` second, the spelling
/// [`every_build_mine_names_what_the_per_build_statement_named`] holds.
fn declarations() -> knobas_core::payload::Declarations {
    use knobas_core::payload::{Declarations, KindPaths, ListPath, PayloadPath};
    Declarations::empty()
        .with(
            "gitea",
            vec![KindPaths {
                kind: "pr".to_owned(),
                reviewers: vec![ListPath {
                    at: PayloadPath::of(["requested_reviewers"]),
                    entry: PayloadPath::of(["login"]),
                }],
                state: gitea_pr_state(),
                ..KindPaths::default()
            }],
        )
        .with("teamcity", vec![teamcity_build()])
        .with("teamcity2", vec![teamcity_build()])
        .with("forge", forge_kinds())
        .with("quay", vec![quay_run()])
        .with("loose", vec![loose_build()])
        .with("harbour", vec![harbour_ticket()])
        .with("shipyard", vec![shipyard_build()])
        .with(
            "jira",
            vec![KindPaths {
                kind: "ticket".to_owned(),
                assignee: vec![
                    PayloadPath::of(["fields", "assignee", "name"]),
                    PayloadPath::of(["fields", "assignee", "key"]),
                ],
                created: vec![PayloadPath::of(["fields", "created"])],
                // The thread the mention rule reads each entry's mentions
                // and date in (#2682, #2683), and the accounts the record
                // mentions outside it, where the Jira adapter writes them.
                comments: vec![knobas_core::payload::CommentPath {
                    at: PayloadPath::of(["fields", "comment", "comments"]),
                    body: vec![PayloadPath::of(["body"])],
                    created: vec![PayloadPath::of(["created"])],
                    mentions: vec![ListPath {
                        at: PayloadPath::of(["mentions"]),
                        entry: PayloadPath::default(),
                    }],
                    ..knobas_core::payload::CommentPath::default()
                }],
                mentions: vec![ListPath {
                    at: PayloadPath::of(["mentions"]),
                    entry: PayloadPath::default(),
                }],
                ..KindPaths::default()
            }],
        )
        .with("confluence", vec![confluence_page()])
}

/// A wiki page that declares the accounts it mentions, its body's and its
/// comments' together, and no `created` (#2683): Confluence's declaration.
fn confluence_page() -> knobas_core::payload::KindPaths {
    use knobas_core::payload::{KindPaths, ListPath, PayloadPath};
    KindPaths {
        kind: "page".to_owned(),
        mentions: vec![ListPath {
            at: PayloadPath::of(["mentions"]),
            entry: PayloadPath::default(),
        }],
        ..KindPaths::default()
    }
}

/// The accounts a text names with `@` or between `[~` and `]`: what the
/// Gitea and Jira adapters write beside a text they map (#2683), for a
/// fixture written in their spellings. Not the rule's: the rule reads only
/// what a record declares.
fn names_marked_in(text: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find(['@', '[']) {
        let after = &rest[at..];
        let (name, used) = if let Some(inner) = after.strip_prefix("[~") {
            let end = inner.find(']').unwrap_or(inner.len());
            (&inner[..end], 2 + end)
        } else if let Some(inner) = after.strip_prefix('@') {
            let end = inner
                .find(|c: char| c.is_whitespace() || ",;?!)".contains(c))
                .unwrap_or(inner.len());
            (&inner[..end], 1 + end)
        } else {
            ("", 1)
        };
        if !name.is_empty() {
            names.push(name.to_owned());
        }
        rest = &after[used.max(1)..];
    }
    names
}

/// Gitea's pull request state, as its descriptor declares it: the merged
/// flag first, then `state`.
fn gitea_pr_state() -> Vec<knobas_core::payload::StatePath> {
    use knobas_core::payload::{PayloadPath, StatePath, StateValue};
    use knobas_core::tone::Tone;
    vec![
        StatePath {
            at: PayloadPath::of(["merged"]),
            open: false,
            text_at: None,
            values: vec![StateValue::of(true, Tone::Ok).shown_as("merged")],
        },
        StatePath {
            at: PayloadPath::of(["state"]),
            open: false,
            text_at: None,
            values: vec![
                StateValue::of("open", Tone::Info),
                StateValue::of("closed", Tone::Muted),
            ],
        },
    ]
}

/// A TeamCity build's state and pipeline, as its descriptor declares them,
/// with `buildType.id` as a second pipeline candidate, framed a run as the
/// descriptor frames it: the frame, not the kind's name, is what makes the
/// failed-build rule read it (#2706), and what makes the database keep each
/// build's pipeline (`sync.item_pipeline`, migration `0062`).
fn teamcity_build() -> knobas_core::payload::KindPaths {
    use knobas_core::payload::{Frame, KindPaths, PayloadPath, StatePath, StateValue};
    use knobas_core::tone::Tone;
    KindPaths {
        kind: "build".to_owned(),
        frame: Some(Frame::Run),
        state: vec![
            StatePath {
                at: PayloadPath::of(["state"]),
                open: false,
                text_at: None,
                values: vec![
                    StateValue::of("running", Tone::Info),
                    StateValue::of("queued", Tone::Info),
                ],
            },
            StatePath {
                at: PayloadPath::of(["status"]),
                open: false,
                text_at: None,
                values: vec![
                    StateValue::of("SUCCESS", Tone::Ok),
                    StateValue::of("FAILURE", Tone::Err),
                    StateValue::of("UNKNOWN", Tone::Muted),
                    // No TeamCity status: a source's *passed with warnings*,
                    // for `run_bubble!`'s yellow.
                    StateValue::of("WARNING", Tone::Warn),
                ],
            },
        ],
        pipeline: vec![
            PayloadPath::of(["buildTypeId"]),
            PayloadPath::of(["buildType", "id"]),
        ],
        // What a mark records of its run, and which bubble it stands in
        // (ADR-0063).
        started: vec![PayloadPath::of(["startDate"])],
        finished: vec![PayloadPath::of(["finishDate"])],
        // The one line on how it ended, which the Inbox draws (#2686).
        status_text: vec![PayloadPath::of(["statusText"])],
        ..KindPaths::default()
    }
}

/// A CI server that keeps a build's facts under its own names (#2686):
/// `verdict.tone`, `job`, and the status text at `verdict.note`. No key of
/// it is TeamCity's.
fn shipyard_build() -> knobas_core::payload::KindPaths {
    use knobas_core::payload::{KindPaths, PayloadPath, StatePath, StateValue};
    use knobas_core::tone::Tone;
    KindPaths {
        kind: "build".to_owned(),
        frame: Some(knobas_core::payload::Frame::Run),
        state: vec![StatePath {
            at: PayloadPath::of(["verdict", "tone"]),
            open: false,
            text_at: None,
            values: vec![
                StateValue::of("sunk", Tone::Err),
                StateValue::of("afloat", Tone::Ok),
            ],
        }],
        pipeline: vec![PayloadPath::of(["job"])],
        status_text: vec![PayloadPath::of(["verdict", "note"])],
        ..KindPaths::default()
    }
}

/// A ticket system that keeps its thread under its own names (#2682):
/// `remarks[]`, each with `says`, `stamped` and the accounts it `pinged`.
/// No key of it is Jira's.
fn harbour_ticket() -> knobas_core::payload::KindPaths {
    use knobas_core::payload::{CommentPath, KindPaths, ListPath, PayloadPath};
    KindPaths {
        kind: "ticket".to_owned(),
        comments: vec![CommentPath {
            at: PayloadPath::of(["remarks"]),
            body: vec![PayloadPath::of(["says"])],
            created: vec![PayloadPath::of(["stamped"])],
            mentions: vec![ListPath {
                at: PayloadPath::of(["pinged"]),
                entry: PayloadPath::of(["handle"]),
            }],
            ..CommentPath::default()
        }],
        ..KindPaths::default()
    }
}

/// A source that spells everything its own way (#2364): a pull request's
/// reviewers at `asked`, its state at `phase` (`active` shown as `open`,
/// `done`), and a build's outcome at `result` and its pipeline at `job`.
/// Neither kind carries Gitea's or TeamCity's keys where it means them.
fn forge_kinds() -> Vec<knobas_core::payload::KindPaths> {
    use knobas_core::payload::{KindPaths, ListPath, PayloadPath, StatePath, StateValue};
    use knobas_core::tone::Tone;
    vec![
        KindPaths {
            kind: "pr".to_owned(),
            reviewers: vec![ListPath {
                at: PayloadPath::of(["asked"]),
                entry: PayloadPath::default(),
            }],
            state: vec![StatePath {
                at: PayloadPath::of(["phase"]),
                open: false,
                text_at: None,
                values: vec![
                    StateValue::of("active", Tone::Info).shown_as("open"),
                    StateValue::of("done", Tone::Muted),
                ],
            }],
            ..KindPaths::default()
        },
        KindPaths {
            kind: "build".to_owned(),
            state: vec![StatePath {
                at: PayloadPath::of(["result"]),
                open: false,
                text_at: None,
                values: vec![
                    StateValue::of("running", Tone::Info),
                    StateValue::of("broken", Tone::Err),
                    StateValue::of("passed", Tone::Ok),
                ],
            }],
            pipeline: vec![PayloadPath::of(["job"])],
            frame: Some(knobas_core::payload::Frame::Run),
            ..KindPaths::default()
        },
    ]
}

/// A CI server that calls its runs `run`, as the fixture adapter does
/// (#2706): its outcome at `outcome`, its job at `job` and its status text
/// at `note`. What makes the
/// kind a run is its frame, as the CI role finds a source's runs
/// (`knobas_source::role`), never the name TeamCity gives its own.
fn quay_run() -> knobas_core::payload::KindPaths {
    knobas_core::payload::KindPaths {
        kind: "run".to_owned(),
        frame: Some(knobas_core::payload::Frame::Run),
        status_text: vec![knobas_core::payload::PayloadPath::of(["note"])],
        ..outcome_kind("run")
    }
}

/// A kind named `build` that frames no run: whatever it is called, it is not
/// a run, and nothing that reads runs reads it.
fn loose_build() -> knobas_core::payload::KindPaths {
    outcome_kind("build")
}

/// A kind whose outcome is at `outcome` (`failed` red, `passed` green) and
/// whose job is at `job`, framed as nothing.
fn outcome_kind(kind: &str) -> knobas_core::payload::KindPaths {
    use knobas_core::payload::{KindPaths, PayloadPath, StatePath, StateValue};
    use knobas_core::tone::Tone;
    KindPaths {
        kind: kind.to_owned(),
        state: vec![StatePath {
            at: PayloadPath::of(["outcome"]),
            open: false,
            text_at: None,
            values: vec![
                StateValue::of("failed", Tone::Err),
                StateValue::of("passed", Tone::Ok),
            ],
        }],
        pipeline: vec![PayloadPath::of(["job"])],
        ..KindPaths::default()
    }
}

/// `sync.live_item`, which is the join of the two.
async fn item(pool: &PgPool, row: Mirrored<'_>) -> String {
    let id = EntityRef::new(row.source, row.key).to_string();
    sqlx::query("insert into knobas.entity (id, kind, title) values ($1,$2,$3)")
        .bind(&id)
        .bind(row.kind)
        .bind(row.key)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "insert into sync.item
             (entity_id, source_id, kind, title, body_text, author, item_updated_at, payload)
         values ($1,$2,$3,$4,$5,$6,$7,$8)",
    )
    .bind(&id)
    .bind(row.source)
    .bind(row.kind)
    .bind(row.key)
    .bind(row.body)
    .bind(row.author)
    .bind(row.updated)
    .bind(row.payload)
    .execute(pool)
    .await
    .unwrap();
    id
}

/// A pull request with a reviewer list.
async fn pull_request(pool: &PgPool, key: &str, reviewers: &[&str], state: &str) -> String {
    item(
        pool,
        Mirrored {
            source: "gitea",
            kind: "pr",
            key,
            author: Some(THEM),
            body: "",
            payload: serde_json::json!({
                "state": state,
                "requested_reviewers": reviewers.iter()
                    .map(|r| serde_json::json!({"login": r}))
                    .collect::<Vec<_>>(),
            }),
            updated: days_ago(1),
        },
    )
    .await
}

/// A TeamCity-shaped build record.
async fn build(
    pool: &PgPool,
    key: &str,
    status: &str,
    config: &str,
    triggered_by: Option<&str>,
    updated: DateTime<Utc>,
) -> String {
    item(
        pool,
        Mirrored {
            source: "teamcity",
            kind: "build",
            key,
            author: triggered_by,
            body: "",
            payload: serde_json::json!({
                "status": status,
                "state": "finished",
                "buildTypeId": config,
                "statusText": "3 tests failed",
                "startDate": "20260822T100500+0000",
                "finishDate": "20260822T100917+0000",
            }),
            updated,
        },
    )
    .await
}

/// A Jira-shaped ticket, with the accounts its body names at somebody
/// declared beside it at `mentions`, where the Jira adapter writes them
/// ([`names_marked_in`]).
async fn ticket(
    pool: &PgPool,
    key: &str,
    reporter: Option<&str>,
    assignee: Option<&str>,
    body: &str,
    updated: DateTime<Utc>,
) -> String {
    item(
        pool,
        Mirrored {
            source: "jira",
            kind: "ticket",
            key,
            author: reporter,
            body,
            payload: serde_json::json!({
                "fields": { "assignee": assignee.map(|name| serde_json::json!({ "name": name })) },
                "mentions": names_marked_in(body),
            }),
            updated,
        },
    )
    .await
}

/// A configured source, with an optional credential expiry.
async fn source(pool: &PgPool, id: &str, expires: Option<DateTime<Utc>>, enabled: bool) {
    sqlx::query(
        "insert into knobas.source_config
             (id, kind, display_name, base_url, auth_kind, secret_expires_at, enabled)
         values ($1,$1,$1,'http://127.0.0.1:1','pat',$2,$3)",
    )
    .bind(id)
    .bind(expires)
    .bind(enabled)
    .execute(pool)
    .await
    .unwrap();
}

/// A link between two entities, confirmed or merely proposed.
async fn link(pool: &PgPool, from: &str, to: &str, confirmed: bool) {
    link_as(pool, from, to, "related", confirmed).await;
}

/// The same, asserting a named relation -- `monitored-by` is what attaches a
/// monitor to the asset it watches (`CONTEXT.md`, **Monitor**).
async fn link_as(pool: &PgPool, from: &str, to: &str, relation: &str, confirmed: bool) {
    sqlx::query(
        "insert into knobas.link
             (from_id, to_id, relation, origin, created_by, confirmed_at,
              rule, rule_class, reason)
         values ($1,$2,$4,'manual','user',
                 case when $3 then now() end,
                 case when $3 then null else 'branch_name_key' end,
                 case when $3 then null else 'exact_key' end,
                 case when $3 then null else 'a reason' end)",
    )
    .bind(from)
    .bind(to)
    .bind(confirmed)
    .bind(relation)
    .execute(pool)
    .await
    .unwrap();
}

// -- the estate, for the alert rule (#446) ----------------------------------

/// One asset, under `parent` or at the top of the estate.
///
/// `path_text` is composed from the parent's the way `knobas_app::assets` does
/// it -- ancestor names, outermost first -- because the alert rule reads it
/// back as the asset's whole path and a fixture that left it empty could not
/// witness that.
async fn asset(pool: &PgPool, key: &str, name: &str, parent: Option<&str>) -> String {
    let id = EntityRef::new("asset", key).to_string();
    let path_text: String = match parent {
        None => String::new(),
        Some(parent) => sqlx::query_scalar(
            "select case when path_text = '' then name else path_text || ' / ' || name end
               from knobas.asset where id = $1",
        )
        .bind(parent)
        .fetch_one(pool)
        .await
        .unwrap(),
    };
    sqlx::query("insert into knobas.entity (id, kind, title) values ($1,'asset',$2)")
        .bind(&id)
        .bind(name)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "insert into knobas.asset (id, parent_id, type_id, name, path_text)
         values ($1,$2,'vm',$3,$4)",
    )
    .bind(&id)
    .bind(parent)
    .bind(name)
    .bind(&path_text)
    .execute(pool)
    .await
    .unwrap();
    id
}

/// One mirrored Uptime Kuma monitor: the entity carries the *name* the alert
/// row is drawn with, which is what makes the title assertion below mean
/// something.
async fn monitor(pool: &PgPool, key: &str, name: &str) -> String {
    item(
        pool,
        Mirrored {
            source: "kuma",
            kind: "monitor",
            key,
            author: None,
            body: "",
            payload: serde_json::json!({ "active": true }),
            updated: days_ago(1),
        },
    )
    .await;
    let id = EntityRef::new("kuma", key).to_string();
    sqlx::query("update knobas.entity set title = $2 where id = $1")
        .bind(&id)
        .bind(name)
        .execute(pool)
        .await
        .unwrap();
    id
}

/// An open alert on `monitor`, opened at `at`.
async fn alert(pool: &PgPool, monitor: &str, state: &str, at: DateTime<Utc>) -> i64 {
    sqlx::query_scalar(
        "insert into knobas.monitor_alert (entity_id, state, opened_at)
         values ($1,$2,$3) returning id",
    )
    .bind(monitor)
    .bind(state)
    .bind(at)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// A context, and -- with `holds` -- what it was told to hold.
async fn context(pool: &PgPool, key: &str, holds: &[&str]) -> String {
    let id = format!("ctx:{key}");
    sqlx::query("insert into knobas.entity (id, kind, title) values ($1,'ctx',$2)")
        .bind(&id)
        .bind(key)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("insert into knobas.context (id, kind, title) values ($1,'adhoc',$2)")
        .bind(&id)
        .bind(key)
        .execute(pool)
        .await
        .unwrap();
    for held in holds {
        link(pool, &id, held, true).await;
    }
    id
}

/// The stream, as the reader sees it.
async fn stream(pool: &PgPool) -> Vec<inbox::InboxItem> {
    inbox::items(pool, &me(), now(), Shelf::Stream, &declarations())
        .await
        .unwrap()
}

/// The stream at another moment -- what a snooze test moves.
async fn stream_at(pool: &PgPool, at: DateTime<Utc>) -> Vec<inbox::InboxItem> {
    inbox::items(pool, &me(), at, Shelf::Stream, &declarations())
        .await
        .unwrap()
}

/// Every key on the stream, so an assertion can read as a set.
fn keys(items: &[inbox::InboxItem]) -> Vec<String> {
    items.iter().map(|i| i.key.clone()).collect()
}

// -- the five detection rules, each with its negative control ---------------

/// Story 2. The positive is a review requested from one of my accounts; the
/// negative is the same pull request asking somebody else, which is the shape
/// a rule that fired on "has any reviewer at all" would also return.
#[tokio::test]
async fn a_review_request_names_me_and_not_merely_somebody() {
    let pool = &scratch().await;
    let mine = pull_request(pool, "acme/payouts#144", &[ME], "open").await;
    let theirs = pull_request(pool, "acme/payouts#145", &[THEM], "open").await;
    let nobody = pull_request(pool, "acme/payouts#146", &[], "open").await;

    let keys = keys(&stream(pool).await);
    assert!(
        keys.contains(&format!("review_request:{mine}")),
        "a review asked of me is in the stream: {keys:?}"
    );
    assert!(
        !keys.contains(&format!("review_request:{theirs}")),
        "a review asked of somebody else is not mine to answer: {keys:?}"
    );
    assert!(
        !keys.contains(&format!("review_request:{nobody}")),
        "a pull request nobody was asked about is not a review request: {keys:?}"
    );
}

/// Story 17, for the category where the source resolves it by editing the
/// record: a closed pull request is not still waiting on a review.
#[tokio::test]
async fn a_review_request_on_a_closed_pull_request_has_left_the_stream() {
    let pool = &scratch().await;
    let open = pull_request(pool, "acme/payouts#144", &[ME], "open").await;
    let closed = pull_request(pool, "acme/payouts#140", &[ME], "closed").await;

    let keys = keys(&stream(pool).await);
    assert!(keys.contains(&format!("review_request:{open}")));
    assert!(
        !keys.contains(&format!("review_request:{closed}")),
        "the inbox must not accumulate work that no longer exists: {keys:?}"
    );
}

/// Story 3, and the rule with the sharpest negative control: *what counts as a
/// mention* (#2683).
///
/// A mention is an account the record **declares** it mentions. A name in
/// the text is not one, whatever it is spelled with: knobas reads no name
/// out of a body, so a ticket whose text says `@mara.lindqvist` and whose
/// adapter declared nobody is no mention. Somebody else's declared mention
/// is not mine.
#[tokio::test]
async fn a_mention_is_an_account_the_record_declares_and_not_a_name_in_its_text() {
    let pool = &scratch().await;
    let declared = |key: &'static str, body: &'static str, mentions: serde_json::Value| Mirrored {
        source: "jira",
        kind: "ticket",
        key,
        author: Some(THEM),
        body,
        payload: serde_json::json!({ "fields": {}, "mentions": mentions }),
        updated: days_ago(1),
    };
    // A spelling neither Gitea's nor Jira's: the adapter said who it is.
    let mine = item(
        pool,
        declared("PAY-1", "hey harbour master", serde_json::json!([ME])),
    )
    .await;
    let text = item(
        pool,
        declared(
            "PAY-2",
            "@mara.lindqvist ping? asked [~mara.lindqvist] too",
            serde_json::json!([]),
        ),
    )
    .await;
    let other = item(
        pool,
        declared("PAY-3", "@mara.lindqvist", serde_json::json!([THEM])),
    )
    .await;

    let keys = keys(&stream(pool).await);
    assert!(keys.contains(&format!("mention:{mine}")), "{keys:?}");
    assert!(
        !keys.contains(&format!("mention:{text}")),
        "a name in the text the adapter did not declare is no mention: {keys:?}"
    );
    assert!(
        !keys.contains(&format!("mention:{other}")),
        "somebody else's mention is not mine: {keys:?}"
    );
}

/// The prefix case, on its own because it is the one a reader will doubt: an
/// account called `mara` is not mentioned by a declared `mara.lindqvist`.
/// The account is compared whole.
#[tokio::test]
async fn a_mention_of_a_longer_name_is_not_a_mention_of_its_prefix() {
    let pool = &scratch().await;
    let longer = ticket(
        pool,
        "PAY-1",
        Some(THEM),
        None,
        "@mara.lindqvist ping?",
        days_ago(1),
    )
    .await;
    let exact = ticket(pool, "PAY-2", Some(THEM), None, "@mara ping?", days_ago(1)).await;

    let items = inbox::items(
        pool,
        &["mara".to_owned()],
        now(),
        Shelf::Stream,
        &declarations(),
    )
    .await
    .unwrap();
    let keys = keys(&items);
    assert!(keys.contains(&format!("mention:{exact}")), "{keys:?}");
    assert!(
        !keys.contains(&format!("mention:{longer}")),
        "mara.lindqvist is not a mention of mara: {keys:?}"
    );
}

/// **A name is matched as the characters it is** (#1170): a domain-style
/// account `corp\mara_l` is mentioned by itself, and an underscore in it is
/// no wildcard for somebody else's.
#[tokio::test]
async fn a_name_with_pattern_characters_is_matched_literally() {
    let pool = &scratch().await;
    let mine = ticket(
        pool,
        "PAY-1",
        Some(THEM),
        None,
        r"@corp\mara_l ping?",
        days_ago(1),
    )
    .await;
    let theirs = ticket(
        pool,
        "PAY-2",
        Some(THEM),
        None,
        r"@corp\maraXl ping?",
        days_ago(1),
    )
    .await;

    let items = inbox::items(
        pool,
        &[r"corp\mara_l".to_owned(), "50%".to_owned()],
        now(),
        Shelf::Stream,
        &declarations(),
    )
    .await
    .unwrap();
    let keys = keys(&items);
    assert!(keys.contains(&format!("mention:{mine}")), "{keys:?}");
    assert!(
        !keys.contains(&format!("mention:{theirs}")),
        "an underscore in a name is not a wildcard: {keys:?}"
    );
}

/// Story 4, first arm of "on my work": a build I triggered. The negative
/// control is the same configuration going green, which is what a rule keyed
/// on "is a build" would also return.
#[tokio::test]
async fn a_failed_build_i_triggered_is_mine_and_a_green_one_is_nobodys() {
    let pool = &scratch().await;
    let red = build(
        pool,
        "build:1187",
        "FAILURE",
        "Payout_Tests",
        Some(ME),
        days_ago(1),
    )
    .await;
    let green = build(
        pool,
        "build:1188",
        "SUCCESS",
        "Payout_Lint",
        Some(ME),
        days_ago(1),
    )
    .await;
    let theirs = build(
        pool,
        "build:1189",
        "FAILURE",
        "Ledger_Tests",
        Some(THEM),
        days_ago(1),
    )
    .await;

    let keys = keys(&stream(pool).await);
    assert!(keys.contains(&format!("failed_build:{red}")), "{keys:?}");
    assert!(
        !keys.contains(&format!("failed_build:{green}")),
        "a build that passed is not a demand: {keys:?}"
    );
    assert!(
        !keys.contains(&format!("failed_build:{theirs}")),
        "somebody else's red build is not on my work: {keys:?}"
    );
}

/// The status text is read where the build's kind declares it (#2686): a
/// build whose record shares no key name with TeamCity's draws its own
/// declared line, and a TeamCity-shaped record under that source draws none,
/// since nothing reads `statusText` by name any more.
#[tokio::test]
async fn a_failed_build_s_status_text_is_read_where_its_kind_declares_it() {
    let pool = &scratch().await;
    let mirrored = |key: &'static str, payload: serde_json::Value| Mirrored {
        source: "shipyard",
        kind: "build",
        key,
        author: Some(ME),
        body: "",
        payload,
        updated: days_ago(1),
    };
    let own = item(
        pool,
        mirrored(
            "hull:7",
            serde_json::json!({
                "verdict": { "tone": "sunk", "note": "Ballast check failed: 2 of 9" },
                "job": "Hull_Checks",
            }),
        ),
    )
    .await;
    let teamcity_shaped = item(
        pool,
        mirrored(
            "hull:8",
            serde_json::json!({
                "verdict": { "tone": "sunk" },
                "job": "Keel_Checks",
                "statusText": "3 tests failed",
            }),
        ),
    )
    .await;

    let items = stream(pool).await;
    let detail = |id: &str| {
        items
            .iter()
            .find(|i| i.key == format!("failed_build:{id}"))
            .map(|i| i.detail.clone())
            .expect("the build is on the stream")
    };
    assert_eq!(
        detail(&own).as_deref(),
        Some("Ballast check failed: 2 of 9")
    );
    assert_eq!(
        detail(&teamcity_shaped),
        None,
        "TeamCity's key is not this source's status text"
    );
}

/// Story 4, second arm: a build CI triggered on my pull request finds me
/// through the link graph -- and **only** through a confirmed link.
///
/// A proposed link is a guess nobody has accepted. An inbox built on guesses
/// is one the reader stops trusting, and reading `knobas.link` rather than
/// `knobas.confirmed_link` is exactly the mistake #161 records elsewhere in
/// this codebase.
#[tokio::test]
async fn a_failed_build_reaches_me_through_a_confirmed_link_and_not_through_a_proposal() {
    let pool = &scratch().await;
    let mine = ticket(pool, "PAY-231", Some(ME), None, "", days_ago(2)).await;
    let guess = ticket(pool, "PAY-999", Some(ME), None, "", days_ago(2)).await;

    let confirmed = build(pool, "build:1187", "FAILURE", "A", None, days_ago(1)).await;
    let proposed = build(pool, "build:1188", "FAILURE", "B", None, days_ago(1)).await;
    link(pool, &confirmed, &mine, true).await;
    link(pool, &proposed, &guess, false).await;

    let keys = keys(&stream(pool).await);
    assert!(
        keys.contains(&format!("failed_build:{confirmed}")),
        "a red build on something I wrote is on my work: {keys:?}"
    );
    assert!(
        !keys.contains(&format!("failed_build:{proposed}")),
        "an unconfirmed guess must not put work in my inbox: {keys:?}"
    );
}

/// The link's other direction (#800): my work linked to the red build reaches
/// me as the build linked to my work does, and a red build linked to
/// somebody else's work does not.
#[tokio::test]
async fn a_failed_build_reaches_me_through_a_link_from_my_work() {
    let pool = &scratch().await;
    let mine = ticket(pool, "PAY-231", Some(ME), None, "", days_ago(2)).await;
    let theirs = ticket(pool, "PAY-232", Some("someone-else"), None, "", days_ago(2)).await;

    let on_mine = build(pool, "build:1187", "FAILURE", "A", None, days_ago(1)).await;
    let on_theirs = build(pool, "build:1188", "FAILURE", "B", None, days_ago(1)).await;
    link(pool, &mine, &on_mine, true).await;
    link(pool, &theirs, &on_theirs, true).await;

    let keys = keys(&stream(pool).await);
    assert!(
        keys.contains(&format!("failed_build:{on_mine}")),
        "a red build my work links to is on my work: {keys:?}"
    );
    assert!(
        !keys.contains(&format!("failed_build:{on_theirs}")),
        "a red build on somebody else's work is not mine: {keys:?}"
    );
}

/// Story 17, for the category the source can never resolve on its own: a build
/// record is immutable once finished, so what clears a red build is a **later
/// green build of the same configuration**.
#[tokio::test]
async fn a_failed_build_leaves_when_the_same_configuration_goes_green_again() {
    let pool = &scratch().await;
    let fixed = build(
        pool,
        "build:1187",
        "FAILURE",
        "Payout_Tests",
        Some(ME),
        days_ago(2),
    )
    .await;
    let still = build(
        pool,
        "build:1180",
        "FAILURE",
        "Ledger_Tests",
        Some(ME),
        days_ago(2),
    )
    .await;
    build(
        pool,
        "build:1190",
        "SUCCESS",
        "Payout_Tests",
        Some(ME),
        days_ago(1),
    )
    .await;

    // The negative control's negative control: a re-run that is merely
    // *running* has not resolved anything. The mirror holds queued and running
    // builds too, and TeamCity gives a running build an interim `status` --
    // green *so far* -- so without the finished guard the red build would
    // vanish the moment its re-run started and flicker back if it failed.
    let inflight = build(
        pool,
        "build:1178",
        "FAILURE",
        "Fx_Tests",
        Some(ME),
        days_ago(2),
    )
    .await;
    item(
        pool,
        Mirrored {
            source: "teamcity",
            kind: "build",
            key: "build:1195",
            author: Some(ME),
            body: "",
            payload: serde_json::json!({
                "status": "SUCCESS",
                "state": "running",
                "buildTypeId": "Fx_Tests",
            }),
            updated: days_ago(0),
        },
    )
    .await;

    let keys = keys(&stream(pool).await);
    assert!(
        !keys.contains(&format!("failed_build:{fixed}")),
        "a configuration that has since gone green is not still asking: {keys:?}"
    );
    assert!(
        keys.contains(&format!("failed_build:{still}")),
        "a different configuration is still red: {keys:?}"
    );
    assert!(
        keys.contains(&format!("failed_build:{inflight}")),
        "a re-run that is still running has not resolved its red build: {keys:?}"
    );
}

/// A failed run is found by its kind's frame, as the CI role finds a source's
/// runs (#2706), not by the kind name `build`: `quay` calls its runs `run`
/// and they raise the item, resolved by a newer green of the same job as
/// TeamCity's are, on the planned rule and on the walk it replaced, with the
/// rows stored and without, and saying the status text the run kind declares. `loose` calls a kind `build` that frames no run,
/// and its red is nobody's demand.
#[tokio::test]
async fn a_failed_run_is_found_by_its_frame_whatever_its_kind_is_called() {
    let pool = &scratch().await;
    source(pool, "quay", None, true).await;
    source(pool, "loose", None, true).await;
    // Stored as bring-up stores them, so the runs are written with their rows.
    declare(pool, "quay", &[quay_run()]).await;
    declare(pool, "loose", &[loose_build()]).await;
    let run = |source, kind, key, outcome, job, days| Mirrored {
        source,
        kind,
        key,
        author: Some(ME),
        body: "",
        payload: serde_json::json!({ "outcome": outcome, "job": job, "note": "brake test failed" }),
        updated: days_ago(days),
    };
    let red = item(pool, run("quay", "run", "run:7", "failed", "Crane", 2)).await;
    let fixed = item(pool, run("quay", "run", "run:8", "failed", "Hoist", 3)).await;
    item(pool, run("quay", "run", "run:9", "passed", "Hoist", 1)).await;
    let unframed = item(pool, run("loose", "build", "build:7", "failed", "Crane", 2)).await;
    let stored: i64 =
        sqlx::query_scalar("select count(*) from sync.item_pipeline where source_id = 'quay'")
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(stored, 3, "the database keeps each run's job");

    let items = stream(pool).await;
    let on_stream = keys(&items);
    assert!(
        on_stream.contains(&format!("failed_build:{red}")),
        "a red run is a failed build whatever its kind is called: {on_stream:?}"
    );
    let detail = items
        .iter()
        .find(|i| i.key == format!("failed_build:{red}"))
        .and_then(|i| i.detail.clone());
    assert_eq!(
        detail.as_deref(),
        Some("brake test failed"),
        "the status text its run kind declares"
    );
    assert!(
        !on_stream.contains(&format!("failed_build:{fixed}")),
        "a newer green of its job resolves it: {on_stream:?}"
    );
    assert!(
        !on_stream.contains(&format!("failed_build:{unframed}")),
        "a kind called build that frames no run is no run: {on_stream:?}"
    );
    assert_eq!(
        failed_builds(pool, &me(), &declarations(), "rows stored").await,
        std::slice::from_ref(&red)
    );
    sqlx::query("delete from sync.parent_declaration")
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(
        failed_builds(pool, &me(), &declarations(), "nothing stored").await,
        [red]
    );
}

/// A pull request's state and a build's outcome and pipeline are read where
/// the kind **declares** them (#2364), not at Gitea's `state` or TeamCity's
/// `status`, `state` and `buildTypeId`. Every `forge` record carries those
/// keys too, saying the opposite of its declared ones, so a rule that still
/// read them answers every case here the other way round.
#[tokio::test]
async fn a_review_request_and_a_failed_build_are_read_where_their_kind_declares_them() {
    let pool = &scratch().await;
    let forge = |key: &'static str, kind: &'static str, payload: serde_json::Value, days| {
        (key, kind, payload, days)
    };
    let rows = [
        forge(
            "forge:pr-1",
            "pr",
            serde_json::json!({ "asked": [ME], "phase": "active", "state": "closed" }),
            1,
        ),
        forge(
            "forge:pr-2",
            "pr",
            serde_json::json!({ "asked": [ME], "phase": "done", "state": "open" }),
            1,
        ),
        // Red, and nothing newer of its job is green: still asking.
        forge(
            "forge:b-1",
            "build",
            serde_json::json!({ "result": "broken", "job": "lint",
                                "status": "SUCCESS", "buildTypeId": "tests" }),
            3,
        ),
        // Red, and its own job went green a day later: resolved.
        forge(
            "forge:b-2",
            "build",
            serde_json::json!({ "result": "broken", "job": "tests",
                                "status": "SUCCESS", "buildTypeId": "lint" }),
            3,
        ),
        forge(
            "forge:b-3",
            "build",
            serde_json::json!({ "result": "passed", "job": "tests",
                                "status": "FAILURE", "state": "finished",
                                "buildTypeId": "deploy" }),
            2,
        ),
    ];
    let mut ids = Vec::new();
    for (key, kind, payload, days) in rows {
        ids.push(
            item(
                pool,
                Mirrored {
                    source: "forge",
                    kind,
                    key,
                    author: Some(ME),
                    body: "",
                    payload,
                    updated: days_ago(days),
                },
            )
            .await,
        );
    }

    let mut got = keys(&stream(pool).await);
    got.sort();
    let mut want = vec![
        format!("review_request:{}", ids[0]),
        format!("failed_build:{}", ids[2]),
    ];
    want.sort();
    assert_eq!(
        got, want,
        "the open pull request and the red build of a job nothing has fixed, by the declared \
         paths alone"
    );
}

/// Story 5, and *which assignment is new*: assigned to me, not raised by me,
/// and inside the window. All three negatives are here because each is a
/// different way the rule could fire for everything.
#[tokio::test]
async fn a_ticket_assigned_to_me_arrives_unless_i_raised_it_or_it_is_old() {
    let pool = &scratch().await;
    let arrived = ticket(pool, "PAY-240", Some(THEM), Some(ME), "", days_ago(1)).await;
    let my_own = ticket(pool, "PAY-241", Some(ME), Some(ME), "", days_ago(1)).await;
    let theirs = ticket(pool, "PAY-242", Some(THEM), Some(THEM), "", days_ago(1)).await;
    let ancient = ticket(pool, "PAY-100", Some(THEM), Some(ME), "", days_ago(90)).await;

    let keys = keys(&stream(pool).await);
    assert!(
        keys.contains(&format!("new_assignment:{arrived}")),
        "{keys:?}"
    );
    assert!(
        !keys.contains(&format!("new_assignment:{my_own}")),
        "assigning my own ticket to myself is not news: {keys:?}"
    );
    assert!(
        !keys.contains(&format!("new_assignment:{theirs}")),
        "somebody else's ticket is not my assignment: {keys:?}"
    );
    assert!(
        !keys.contains(&format!("new_assignment:{ancient}")),
        "a ticket nothing has touched in three months did not just arrive: {keys:?}"
    );
}

/// The miss direction of the growth (#277), for both declared rules: a source
/// that has not said where its assignee or its requested reviewers live
/// produces **no** items of those categories, however Jira- or Gitea-shaped
/// its records happen to be.
///
/// This is the clause that makes "a kind that declares no path is a miss,
/// never a guess" visible from the outside. The two fixtures below are the
/// same rows the two positive tests above use -- an assignment and a review
/// request that both fire -- read against a declaration that names neither, so
/// what changes between the two answers is the declaration and nothing else.
/// A reader that fell back on a shape it recognised would keep producing them.
#[tokio::test]
async fn a_source_that_declares_no_paths_produces_no_assignments_and_no_review_requests() {
    let pool = &scratch().await;
    let assigned = ticket(pool, "PAY-250", Some(THEM), Some(ME), "", days_ago(1)).await;
    let review = pull_request(pool, "payout-service#7", &[ME], "open").await;

    let declared = keys(
        &inbox::items(pool, &me(), now(), Shelf::Stream, &declarations())
            .await
            .unwrap(),
    );
    assert!(
        declared.contains(&format!("new_assignment:{assigned}"))
            && declared.contains(&format!("review_request:{review}")),
        "the fixture has to produce both, or the silence below proves nothing: {declared:?}"
    );

    let silent = keys(
        &inbox::items(
            pool,
            &me(),
            now(),
            Shelf::Stream,
            &knobas_core::payload::Declarations::empty(),
        )
        .await
        .unwrap(),
    );
    assert!(
        !silent
            .iter()
            .any(|key| key.starts_with("new_assignment:") || key.starts_with("review_request:")),
        "a source that declares nothing has no assignee and no reviewers to read, whatever its \
         records look like: {silent:?}"
    );
}

/// An assignee at a path the declaration does not reach contributes nothing --
/// the failure direction ADR-0007 requires pinned, now that the path is the
/// source's to name. Jira Data Center's own second candidate, `assignee.key`,
/// is the control: it is declared, so it fires, which is what makes the first
/// half a statement about the *path* rather than about the shape.
#[tokio::test]
async fn an_assignee_the_declaration_does_not_reach_contributes_nothing() {
    let pool = &scratch().await;
    let elsewhere = item(
        pool,
        Mirrored {
            source: "jira",
            kind: "ticket",
            key: "PAY-260",
            author: Some(THEM),
            body: "",
            payload: serde_json::json!({ "fields": { "assignee": { "displayName": ME } } }),
            updated: days_ago(1),
        },
    )
    .await;
    let by_key = item(
        pool,
        Mirrored {
            source: "jira",
            kind: "ticket",
            key: "PAY-261",
            author: Some(THEM),
            body: "",
            payload: serde_json::json!({ "fields": { "assignee": { "key": ME } } }),
            updated: days_ago(1),
        },
    )
    .await;

    let keys = keys(&stream(pool).await);
    assert!(
        !keys.contains(&format!("new_assignment:{elsewhere}")),
        "an account spelled at a path nothing declares is not an assignment: {keys:?}"
    );
    assert!(
        keys.contains(&format!("new_assignment:{by_key}")),
        "the declaration's second candidate is a path, so it fires: {keys:?}"
    );
}

/// Story 6. The negative controls are an expiry far enough out that it is not
/// yet news, and a source the user switched off.
#[tokio::test]
async fn a_credential_expiring_soon_is_in_the_stream_and_a_distant_one_is_not() {
    let pool = &scratch().await;
    source(pool, "jira", Some(now() + Duration::days(9)), true).await;
    source(pool, "gitea", Some(now() + Duration::days(60)), true).await;
    source(pool, "teamcity", Some(now() + Duration::days(3)), false).await;
    source(pool, "mock", None, true).await;

    let keys = keys(&stream(pool).await);
    assert_eq!(
        keys,
        vec!["credential_expiry:jira".to_owned()],
        "only a credential expiring inside the window, on a source that is on"
    );
}

// -- what the user does about an item ---------------------------------------

/// Stories 13 and 15: a snoozed item is absent before its date and back after
/// it. Snoozing is deferral, not deletion -- so it is on the snoozed shelf in
/// the meantime, with the date it returns on.
#[tokio::test]
async fn a_snoozed_item_is_absent_before_its_date_and_present_after() {
    let pool = &scratch().await;
    let pr = pull_request(pool, "acme/payouts#144", &[ME], "open").await;
    let key = format!("review_request:{pr}");

    let until = now() + Duration::days(2);
    inbox::snooze(pool, &key, until).await.unwrap();

    assert!(
        !keys(&stream(pool).await).contains(&key),
        "a snoozed item is not on the stream"
    );
    let shelf = inbox::items(pool, &me(), now(), Shelf::Snoozed, &declarations())
        .await
        .unwrap();
    assert_eq!(
        keys(&shelf),
        vec![key.clone()],
        "it is deferred, not deleted"
    );
    assert_eq!(
        shelf[0].snoozed_until,
        Some(until),
        "the shelf says when it comes back"
    );

    assert!(
        keys(&stream_at(pool, until + Duration::minutes(1)).await).contains(&key),
        "it returns on its date without anybody doing anything"
    );
}

/// Story 20: the answer survives a restart. A second pool onto the same
/// database is what a restart is from this module's side -- the state is in
/// the database and nowhere else.
#[tokio::test]
async fn a_snooze_survives_the_database_being_reopened() {
    let db = knobas_db::test_util::scratch_database("inbox-restart").await;
    let pool = db.pool(2).await.unwrap();
    let pr = pull_request(&pool, "acme/payouts#144", &[ME], "open").await;
    let key = format!("review_request:{pr}");
    inbox::snooze(&pool, &key, now() + Duration::days(2))
        .await
        .unwrap();
    pool.close().await;

    let reopened = db.pool(2).await.unwrap();
    assert!(
        !keys(&stream(&reopened).await).contains(&key),
        "a snooze that did not survive the restart is not a snooze"
    );
}

/// Story 19, and the one the spec names as load-bearing: **the count excludes
/// snoozed items**, because the number means "needs me now".
#[tokio::test]
async fn the_count_excludes_snoozed_items() {
    let pool = &scratch().await;
    let a = pull_request(pool, "acme/payouts#144", &[ME], "open").await;
    pull_request(pool, "acme/payouts#145", &[ME], "open").await;
    assert_eq!(
        inbox::count(pool, &me(), now(), &declarations())
            .await
            .unwrap(),
        2
    );

    inbox::snooze(
        pool,
        &format!("review_request:{a}"),
        now() + Duration::days(1),
    )
    .await
    .unwrap();
    assert_eq!(
        inbox::count(pool, &me(), now(), &declarations())
            .await
            .unwrap(),
        1,
        "a snoozed item is not something that needs me now"
    );
    assert_eq!(
        inbox::count(pool, &me(), now(), &declarations())
            .await
            .unwrap() as usize,
        stream(pool).await.len(),
        "the count and the stream are one predicate, so they cannot disagree"
    );
}

/// Jira Data Center's stamp, `2026-08-12T09:14:00.000+0200`: an offset with
/// no colon, in a zone that is not UTC.
fn jira_time(at: DateTime<Utc>) -> String {
    at.with_timezone(&chrono::FixedOffset::east_opt(2 * 3600).unwrap())
        .format("%Y-%m-%dT%H:%M:%S%.3f%z")
        .to_string()
}

/// A Jira ticket with a description, a creation date and dated comments, as
/// Jira Data Center's search answers it: `body_text` is title, description and
/// comment bodies joined, the way `knobas-source-jira`'s `map` builds it, and
/// each comment's and the description's `[~name]` accounts declared beside
/// them at `mentions`, as that `map` writes them (#2683).
async fn discussed_ticket(
    pool: &PgPool,
    key: &str,
    description: &str,
    created: DateTime<Utc>,
    comments: &[(&str, DateTime<Utc>)],
    updated: DateTime<Utc>,
) -> String {
    let body = std::iter::once(key)
        .chain(std::iter::once(description))
        .chain(comments.iter().map(|(text, _)| *text))
        .collect::<Vec<_>>()
        .join("\n\n");
    let comments: Vec<_> = comments
        .iter()
        .map(|(text, at)| {
            serde_json::json!({
                "author": { "name": THEM },
                "body": text,
                "created": jira_time(*at),
                "mentions": names_marked_in(text),
            })
        })
        .collect();
    item(
        pool,
        Mirrored {
            source: "jira",
            kind: "ticket",
            key,
            author: Some(THEM),
            body: &body,
            payload: serde_json::json!({
                "fields": {
                    "assignee": serde_json::Value::Null,
                    "description": description,
                    "created": jira_time(created),
                    "comment": { "comments": comments, "total": comments.len() },
                },
                "mentions": names_marked_in(description),
            }),
            updated,
        },
    )
    .await
}

/// Move a ticket at the source without a word of new text -- a worklog, a
/// transition, a field edit: Jira bumps `updated` and nothing else.
async fn touch(pool: &PgPool, id: &str, at: DateTime<Utc>) {
    sqlx::query("update sync.item set item_updated_at = $2 where entity_id = $1")
        .bind(id)
        .bind(at)
        .execute(pool)
        .await
        .unwrap();
}

/// **A mention is dated by the comment that holds it**, not by the ticket.
/// An old comment naming me is not a new demand because somebody logged work
/// on the ticket today: before this, every move of a ticket that had ever
/// named me raised "you are mentioned here" afresh, and opening it showed no
/// new mention.
#[tokio::test]
async fn an_old_mention_on_a_ticket_that_moved_today_is_not_a_new_mention() {
    let pool = &scratch().await;
    let old = discussed_ticket(
        pool,
        "PAY-1",
        "Retry failed payouts",
        days_ago(60),
        &[("[~mara.lindqvist] can you look?", days_ago(40))],
        days_ago(0),
    )
    .await;
    let fresh = discussed_ticket(
        pool,
        "PAY-2",
        "Retry failed payouts",
        days_ago(60),
        &[
            ("[~mara.lindqvist] can you look?", days_ago(40)),
            ("still waiting, [~mara.lindqvist]", days_ago(1)),
        ],
        days_ago(0),
    )
    .await;

    let items = stream(pool).await;
    let keys = keys(&items);
    assert!(
        !keys.contains(&format!("mention:{old}")),
        "a mention forty days old is outside the window however recently the ticket moved: {keys:?}"
    );
    let item = items
        .iter()
        .find(|i| i.key == format!("mention:{fresh}"))
        .unwrap_or_else(|| panic!("yesterday's mention is on the stream: {keys:?}"));
    assert_eq!(
        item.occurred_at,
        days_ago(1),
        "the item is dated by the newest comment that names me"
    );
}

/// **A mention is read and dated in the thread its kind declares, whatever
/// its keys are called** (#2682, #2683, spec #2638's two payload shapes).
/// The harbour ticket's remark mentions me in neither `@` nor `[~`
/// spelling: it says who it `pinged`. Each ticket also
/// carries the other shape's thread, dated differently and naming me too, so
/// only the declared path can explain which date comes back: the Jira ticket
/// is dated by `fields.comment.comments`, the harbour ticket by `remarks`.
#[tokio::test]
async fn a_mention_is_dated_by_the_thread_its_kind_declares_whatever_its_keys_are_called() {
    let pool = &scratch().await;
    let jira_thread = |at: DateTime<Utc>| serde_json::json!({ "comments": [{ "body": "[~mara.lindqvist] look", "created": jira_time(at), "mentions": [ME] }] });
    let remarks = |at: DateTime<Utc>| serde_json::json!([{ "says": "hey harbour master", "stamped": jira_time(at), "pinged": [{ "handle": ME }] }]);
    let jira = item(
        pool,
        Mirrored {
            source: "jira",
            kind: "ticket",
            key: "PAY-1",
            author: Some(THEM),
            body: "PAY-1\n\n[~mara.lindqvist] look",
            payload: serde_json::json!({
                "fields": { "created": jira_time(days_ago(60)), "comment": jira_thread(days_ago(4)) },
                "remarks": remarks(days_ago(2)),
            }),
            updated: days_ago(0),
        },
    )
    .await;
    let harbour = item(
        pool,
        Mirrored {
            source: "harbour",
            kind: "ticket",
            key: "BERTH-1",
            author: Some(THEM),
            body: "BERTH-1\n\n[~mara.lindqvist] look",
            payload: serde_json::json!({
                "fields": { "comment": jira_thread(days_ago(2)) },
                "remarks": remarks(days_ago(3)),
            }),
            updated: days_ago(0),
        },
    )
    .await;

    let items = stream(pool).await;
    let dated = |id: &str| {
        items
            .iter()
            .find(|i| i.key == format!("mention:{id}"))
            .unwrap_or_else(|| panic!("{id}'s mention is on the stream: {:?}", keys(&items)))
            .occurred_at
    };
    assert_eq!(
        dated(&jira),
        days_ago(4),
        "Jira's ticket by its declared thread"
    );
    assert_eq!(
        dated(&harbour),
        days_ago(3),
        "the harbour ticket by `remarks`"
    );
}

/// *Done* holds until somebody names me again. A worklog, a transition or a
/// comment that does not mention me moves the ticket and leaves the item
/// handled; a new comment that does mention me brings it back.
#[tokio::test]
async fn a_handled_mention_returns_for_a_new_mention_and_not_for_a_moved_ticket() {
    let pool = &scratch().await;
    let id = discussed_ticket(
        pool,
        "PAY-1",
        "Retry failed payouts",
        days_ago(10),
        &[("[~mara.lindqvist] can you look?", days_ago(2))],
        days_ago(2),
    )
    .await;
    let key = format!("mention:{id}");
    inbox::complete(pool, &key, now()).await.unwrap();

    touch(pool, &id, now() + Duration::hours(1)).await;
    assert!(
        !keys(&stream_at(pool, now() + Duration::hours(2)).await).contains(&key),
        "nobody named me again: the ticket only moved"
    );

    let comments = serde_json::json!([
        { "author": { "name": THEM }, "body": "[~mara.lindqvist] can you look?",
          "created": jira_time(days_ago(2)), "mentions": [ME] },
        { "author": { "name": THEM }, "body": "ping [~mara.lindqvist]",
          "created": jira_time(now() + Duration::hours(3)), "mentions": [ME] },
    ]);
    sqlx::query(
        "update sync.item
            set item_updated_at = $2,
                body_text = body_text || E'\\n\\nping [~mara.lindqvist]',
                payload = jsonb_set(payload, '{fields,comment,comments}', $3)
          where entity_id = $1",
    )
    .bind(&id)
    .bind(now() + Duration::hours(3))
    .bind(comments)
    .execute(pool)
    .await
    .unwrap();
    assert!(
        keys(&stream_at(pool, now() + Duration::hours(4)).await).contains(&key),
        "a new comment naming me is a fresh demand"
    );
}

/// **A mention is in the window by its own date** (#2683): the comment's,
/// the record's `created`, or, where neither is dated, the item's own date,
/// by the source's date or, where the source gave none, by knobas' own.
/// Since the date is stored with the name (`sync.item_mention`), a comment
/// dated ahead of its item's own date is found at once and dated by the
/// comment; under `0079`'s stored names it waited for the item to move.
#[tokio::test]
async fn a_mention_is_in_the_window_by_its_own_date() {
    let pool = &scratch().await;
    let moved = discussed_ticket(
        pool,
        "PAY-1",
        "Retry failed payouts",
        days_ago(60),
        &[("[~mara.lindqvist] can you look?", days_ago(2))],
        days_ago(2),
    )
    .await;
    // No date from the source: knobas' own clock dates the item.
    let undated = ticket(
        pool,
        "PAY-2",
        Some(THEM),
        None,
        "ping @mara.lindqvist please",
        days_ago(0),
    )
    .await;
    let stale = ticket(
        pool,
        "PAY-3",
        Some(THEM),
        None,
        "ping @mara.lindqvist please",
        days_ago(0),
    )
    .await;
    for (id, synced) in [(&undated, days_ago(1)), (&stale, days_ago(30))] {
        sqlx::query(
            "update sync.item set item_updated_at = null, synced_at = $2 where entity_id = $1",
        )
        .bind(id)
        .bind(synced)
        .execute(pool)
        .await
        .unwrap();
    }
    let ahead = discussed_ticket(
        pool,
        "PAY-4",
        "Retry failed payouts",
        days_ago(60),
        &[("[~mara.lindqvist] can you look?", days_ago(1))],
        days_ago(20),
    )
    .await;

    let found = keys(&stream(pool).await);
    assert!(
        found.contains(&format!("mention:{moved}"))
            && found.contains(&format!("mention:{undated}")),
        "an item dated inside the window, by its source or by knobas: {found:?}"
    );
    assert!(
        !found.contains(&format!("mention:{stale}")),
        "an undated item knobas last saw a month ago: {found:?}"
    );
    let items = stream(pool).await;
    let item = items
        .iter()
        .find(|i| i.key == format!("mention:{ahead}"))
        .unwrap_or_else(|| {
            panic!(
                "a comment dated after its item is found at once: {:?}",
                keys(&items)
            )
        });
    assert_eq!(item.occurred_at, days_ago(1), "dated by the comment");
}

/// The mention rule against the walk over every item, for `who`: the same
/// rows whole, in the same order. Returns the items they name.
async fn mentions_of(pool: &PgPool, who: &[String]) -> Vec<String> {
    let rule = inbox::planned_statements()
        .into_iter()
        .find(|(category, _)| *category == Category::Mention)
        .unwrap()
        .1;
    let read = rule_rows(pool, rule, who).await;
    let walked = rule_rows(pool, inbox::MENTION_WALKED, who).await;
    assert_eq!(read, walked, "the rule and the walk over every item");
    let mut ids: Vec<String> = read
        .iter()
        .map(|row| row["entity_id"].as_str().unwrap().to_owned())
        .collect();
    ids.sort();
    ids
}

/// **The items that mention me are found through the names the database
/// stores** (`sync.item_mention`, migration `0109`), with each name's date,
/// and they are the ones the walk over every item's payload found: with the
/// source's declarations stored, with another source's never stored, after a
/// ticket is rewritten, after the stored declarations change under the read,
/// and after an item is deleted. A body that writes a name and declares none
/// stores nothing.
#[tokio::test]
async fn a_mention_is_found_through_the_names_the_database_stores() {
    let pool = &scratch().await;
    let jira: Vec<_> = declarations().of_source("jira").cloned().collect();
    declare(pool, "jira", &jira).await;
    let commented = discussed_ticket(
        pool,
        "PAY-1",
        "Retry failed payouts",
        days_ago(60),
        &[("[~mara.lindqvist] can you look?", days_ago(2))],
        days_ago(2),
    )
    .await;
    let described = discussed_ticket(
        pool,
        "PAY-2",
        "[~mara.lindqvist] please own this",
        days_ago(3),
        &[("[~jonas.becker] fyi", days_ago(1))],
        days_ago(1),
    )
    .await;
    let twice = discussed_ticket(
        pool,
        "PAY-3",
        "Retry failed payouts",
        days_ago(60),
        &[
            ("[~mara.lindqvist] first", days_ago(5)),
            ("[~mara.lindqvist] again", days_ago(1)),
        ],
        days_ago(1),
    )
    .await;
    let nobody = discussed_ticket(
        pool,
        "PAY-4",
        "@mara.lindqvist in a text nobody declared",
        days_ago(60),
        &[],
        days_ago(1),
    )
    .await;
    sqlx::query("update sync.item set payload = payload - 'mentions' where entity_id = $1")
        .bind(&nobody)
        .execute(pool)
        .await
        .unwrap();
    // A comment whose stamp is no time: stored undated, dated by the item.
    let undated = item(
        pool,
        Mirrored {
            source: "jira",
            kind: "ticket",
            key: "PAY-5",
            author: Some(THEM),
            body: "",
            payload: serde_json::json!({ "fields": { "comment": { "comments": [
                { "body": "look", "created": "not a time", "mentions": [ME] },
            ] } } }),
            updated: days_ago(4),
        },
    )
    .await;
    // One entry naming me is dated and one is not: dated by the dated one,
    // stored and walked alike, not by the item's later date.
    let half_dated = item(
        pool,
        Mirrored {
            source: "jira",
            kind: "ticket",
            key: "PAY-6",
            author: Some(THEM),
            body: "",
            payload: serde_json::json!({ "fields": { "comment": { "comments": [
                { "body": "look", "created": jira_time(days_ago(6)), "mentions": [ME] },
                { "body": "again", "created": "not a time", "mentions": [ME] },
            ] } } }),
            updated: days_ago(1),
        },
    )
    .await;
    // A source whose declarations the database never stored: walked.
    let walked = item(
        pool,
        Mirrored {
            source: "harbour",
            kind: "ticket",
            key: "BERTH-1",
            author: Some(THEM),
            body: "",
            payload: serde_json::json!({ "remarks": [
                { "says": "hey", "stamped": jira_time(days_ago(2)), "pinged": [{ "handle": ME }] },
            ] }),
            updated: days_ago(2),
        },
    )
    .await;

    let stored: Vec<(String, String, Option<DateTime<Utc>>)> =
        sqlx::query_as("select entity_id, mention, at from sync.item_mention order by 1, 2")
            .fetch_all(pool)
            .await
            .unwrap();
    let named =
        |id: &String, who: &str, at: Option<DateTime<Utc>>| (id.clone(), who.to_owned(), at);
    assert_eq!(
        stored,
        [
            named(&commented, ME, Some(days_ago(2))),
            named(&described, THEM, Some(days_ago(1))),
            named(&described, ME, Some(days_ago(3))),
            named(&twice, ME, Some(days_ago(1))),
            named(&undated, ME, None),
            named(&half_dated, ME, Some(days_ago(6))),
        ],
        "a row a name a stored declaration reaches, dated by its newest entry; \
         none for {nobody} or the harbour's {walked}"
    );

    let mut mine = vec![
        commented.clone(),
        described.clone(),
        twice.clone(),
        undated.clone(),
        half_dated.clone(),
        walked.clone(),
    ];
    mine.sort();
    assert_eq!(mentions_of(pool, &me()).await, mine);
    assert_eq!(
        mentions_of(pool, &[THEM.to_owned()]).await,
        std::slice::from_ref(&described)
    );
    assert!(mentions_of(pool, &[]).await.is_empty());

    // A ticket rewritten moves its names with it.
    sqlx::query(
        "update sync.item set payload = jsonb_set(payload, '{mentions}', $2) where entity_id = $1",
    )
    .bind(&described)
    .bind(serde_json::json!([THEM]))
    .execute(pool)
    .await
    .unwrap();
    let mut mine = vec![
        commented.clone(),
        twice.clone(),
        undated.clone(),
        half_dated.clone(),
        walked.clone(),
    ];
    mine.sort();
    assert_eq!(mentions_of(pool, &me()).await, mine);

    // The harbour's declarations arrive: its tickets are stored and read
    // from the table, and answer as the walk did.
    declare(pool, "harbour", &[harbour_ticket()]).await;
    let harbour_rows: i64 =
        sqlx::query_scalar("select count(*) from sync.item_mention where entity_id = $1")
            .bind(&walked)
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(harbour_rows, 1, "the harbour's remark, one name");
    assert_eq!(mentions_of(pool, &me()).await, mine);

    // The stored declarations move away from the ones the read binds: the
    // names are stored under other paths, so the read walks again.
    let mut moved = jira.clone();
    moved[0].mentions[0].at = knobas_core::payload::PayloadPath::of(["named"]);
    declare(pool, "jira", &moved).await;
    let under_bound: i64 = sqlx::query_scalar(
        "select count(*) from sync.item_mention where entity_id like 'jira:%'
            and paths = sync.mention_paths($1::jsonb)",
    )
    .bind(serde_json::to_value(&jira[0]).unwrap())
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(under_bound, 0, "nothing is stored under the bound paths");
    assert_eq!(mentions_of(pool, &me()).await, mine);

    // No declaration stored at all, and a deleted item's names gone.
    sqlx::query("truncate sync.parent_declaration")
        .execute(pool)
        .await
        .unwrap();
    let left: i64 = sqlx::query_scalar("select count(*) from sync.item_mention")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(left, 0);
    assert_eq!(mentions_of(pool, &me()).await, mine);
    declare(pool, "jira", &jira).await;
    sqlx::query("delete from sync.item where entity_id = $1")
        .bind(&twice)
        .execute(pool)
        .await
        .unwrap();
    let left: i64 =
        sqlx::query_scalar("select count(*) from sync.item_mention where entity_id = $1")
            .bind(&twice)
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(left, 0);
    let mut mine = vec![commented, undated, half_dated, walked];
    mine.sort();
    assert_eq!(mentions_of(pool, &me()).await, mine);
}

/// `sync.resolve_item_mentions` (migration `0109`) carries
/// [`knobas_core::declared_mentions!`]'s expansion: the names it stores are
/// the ones the walk reads, by the same expression.
#[tokio::test]
async fn the_stored_mentions_are_read_by_the_walks_own_expression() {
    let pool = &scratch().await;
    let stored: String =
        sqlx::query_scalar("select pg_get_functiondef('sync.resolve_item_mentions'::regproc)")
            .fetch_one(pool)
            .await
            .unwrap();
    let expansion = knobas_core::declared_mentions!("dd.decl");
    assert!(
        stored.contains(expansion),
        "sync.resolve_item_mentions no longer carries declared_mentions!'s expansion; \
         a migration restates it:\n{expansion}"
    );
}

/// Story 17 in its plainest form: the entity is withdrawn upstream and the
/// item leaves on the next read, with nobody acting.
#[tokio::test]
async fn an_item_leaves_when_its_entity_is_tombstoned_at_the_source() {
    let pool = &scratch().await;
    let pr = pull_request(pool, "acme/payouts#144", &[ME], "open").await;
    assert!(keys(&stream(pool).await).contains(&format!("review_request:{pr}")));

    sqlx::query("update knobas.entity set deleted_at = now() where id = $1")
        .bind(&pr)
        .execute(pool)
        .await
        .unwrap();
    assert!(
        stream(pool).await.is_empty(),
        "the inbox does not accumulate work that no longer exists"
    );
}

/// Story 24: one broken source does not empty the stream. The derivation reads
/// the mirror rather than the sources, so a rejected credential changes
/// nothing about what is already known -- including that source's own items.
#[tokio::test]
async fn a_source_whose_credential_is_rejected_does_not_empty_the_stream() {
    let pool = &scratch().await;
    source(pool, "gitea", None, true).await;
    let pr = pull_request(pool, "acme/payouts#144", &[ME], "open").await;
    let assigned = ticket(pool, "PAY-240", Some(THEM), Some(ME), "", days_ago(1)).await;

    sqlx::query("update knobas.source_config set auth_state = 'unauthorized' where id = 'gitea'")
        .execute(pool)
        .await
        .unwrap();

    let keys = keys(&stream(pool).await);
    assert!(
        keys.contains(&format!("review_request:{pr}")),
        "the broken source's last-known items are still what knobas knows: {keys:?}"
    );
    assert!(
        keys.contains(&format!("new_assignment:{assigned}")),
        "and every other source is untouched: {keys:?}"
    );
}

// -- the sixth rule: an alert, and only when a context holds its asset -------

/// Story 59 and its negative control, story 60: *"an alert in my inbox only
/// when some context holds the affected asset"*, and *"a fresh install with no
/// contexts shows alerts in the Assets view and the top strip and never in the
/// inbox"*.
///
/// Four monitors, all of them in trouble, and one item. The three that stay
/// out are the three ways a rule reading "is there an open alert" would be
/// wrong: an asset nobody has put in a context, a monitor attached to no asset
/// at all, and a monitor whose link to a held asset is only *proposed* -- the
/// same distinction the failed-build rule draws, and for the same reason (#41,
/// #161: an inbox built on guesses is one the reader stops trusting).
#[tokio::test]
async fn an_alert_is_in_the_stream_only_when_a_context_holds_its_asset() {
    let pool = &scratch().await;
    let held = asset(pool, "db-01", "db-01", None).await;
    let loose = asset(pool, "spare", "spare", None).await;
    let guessed = asset(pool, "guess", "guess", None).await;
    context(pool, "payouts", &[&held, &guessed]).await;

    let watched = monitor(pool, "1", "db-01 ping").await;
    let unheld = monitor(pool, "2", "spare ping").await;
    let orphan = monitor(pool, "3", "nothing at all").await;
    let proposed = monitor(pool, "4", "guess ping").await;
    link_as(pool, &watched, &held, "monitored-by", true).await;
    link_as(pool, &unheld, &loose, "monitored-by", true).await;
    link_as(pool, &proposed, &guessed, "monitored-by", false).await;
    for id in [&watched, &unheld, &orphan, &proposed] {
        alert(pool, id, "down", days_ago(1)).await;
    }

    let keys = keys(&stream(pool).await);
    assert!(
        keys.contains(&format!("alert:{watched}")),
        "an alert on an asset a context holds is in the stream: {keys:?}"
    );
    assert!(
        !keys.contains(&format!("alert:{unheld}")),
        "an alert on an asset no context holds is not mine to answer: {keys:?}"
    );
    assert!(
        !keys.contains(&format!("alert:{orphan}")),
        "a monitor watching nothing reaches no inbox: {keys:?}"
    );
    assert!(
        !keys.contains(&format!("alert:{proposed}")),
        "a proposed monitored-by link is a guess, not a routing rule: {keys:?}"
    );
}

/// *"directly or through an ancestor"* -- `CONTEXT.md`, **Alert**, over
/// ADR-0008's asset clause and ADR-0014's parent column.
///
/// The context holds the **site**; the monitor watches a container three
/// levels below it. The negative control is a whole sibling subtree, deep
/// enough to be reached by any rule that expanded over links instead of over
/// the parent field.
#[tokio::test]
async fn an_alert_reaches_the_stream_through_the_assets_ancestors() {
    let pool = &scratch().await;
    let site = asset(pool, "hel", "hel", None).await;
    let vm = asset(pool, "hel1", "hel1", Some(&site)).await;
    let container = asset(pool, "jira", "knobas-jira", Some(&vm)).await;
    let elsewhere = asset(pool, "fsn", "fsn", None).await;
    let sibling = asset(pool, "fsn1", "fsn1", Some(&elsewhere)).await;
    context(pool, "payouts", &[&site]).await;

    let deep = monitor(pool, "1", "jira (tunnel)").await;
    let away = monitor(pool, "2", "fsn1 ping").await;
    link_as(pool, &deep, &container, "monitored-by", true).await;
    link_as(pool, &away, &sibling, "monitored-by", true).await;
    alert(pool, &deep, "down", days_ago(1)).await;
    alert(pool, &away, "down", days_ago(1)).await;

    let keys = keys(&stream(pool).await);
    assert!(
        keys.contains(&format!("alert:{deep}")),
        "a context holding the site holds what is inside it: {keys:?}"
    );
    assert!(
        !keys.contains(&format!("alert:{away}")),
        "a sibling subtree is not in the context: {keys:?}"
    );
}

/// A context the reader archived is one they put away, and an alert must not
/// go on interrupting them because of it.
///
/// The one place `held_by_any_context!` and `member_ids` differ on purpose --
/// see the macro's own note. The positive half is in the same test so this is
/// a statement about *archiving* and not about the fixture.
#[tokio::test]
async fn an_alert_leaves_the_stream_when_the_only_context_holding_it_is_archived() {
    let pool = &scratch().await;
    let vm = asset(pool, "db-01", "db-01", None).await;
    let ctx = context(pool, "payouts", &[&vm]).await;
    let watching = monitor(pool, "1", "db-01 ping").await;
    link_as(pool, &watching, &vm, "monitored-by", true).await;
    alert(pool, &watching, "down", days_ago(1)).await;

    let key = format!("alert:{watching}");
    assert!(keys(&stream(pool).await).contains(&key));

    sqlx::query("update knobas.context set archived_at = now() where id = $1")
        .bind(&ctx)
        .execute(pool)
        .await
        .unwrap();
    assert!(
        !keys(&stream(pool).await).contains(&key),
        "an archived context holds nothing anybody is still working on"
    );
}

/// The sixth category is an addition and not a rewrite: one item of each of
/// the six, all six on the stream, and the count over them.
#[tokio::test]
async fn the_five_existing_categories_are_untouched_by_the_sixth() {
    let pool = &scratch().await;
    source(pool, "jira", Some(now() + Duration::days(4)), true).await;
    let pr = pull_request(pool, "acme/payouts#144", &[ME], "open").await;
    let mention = ticket(
        pool,
        "PAY-9",
        Some(THEM),
        None,
        "@mara.lindqvist ping?",
        days_ago(1),
    )
    .await;
    let assigned = ticket(pool, "PAY-1", Some(THEM), Some(ME), "", days_ago(1)).await;
    let red = build(
        pool,
        "teamcity:Payouts_Build:9",
        "FAILURE",
        "Payouts_Build",
        Some(ME),
        days_ago(1),
    )
    .await;
    let vm = asset(pool, "db-01", "db-01", None).await;
    context(pool, "payouts", &[&vm]).await;
    let watching = monitor(pool, "1", "db-01 ping").await;
    link_as(pool, &watching, &vm, "monitored-by", true).await;
    alert(pool, &watching, "down", days_ago(1)).await;

    let mut keys = keys(&stream(pool).await);
    keys.sort();
    let mut want = vec![
        format!("review_request:{pr}"),
        format!("mention:{mention}"),
        format!("new_assignment:{assigned}"),
        format!("failed_build:{red}"),
        "credential_expiry:jira".to_owned(),
        format!("alert:{watching}"),
    ];
    want.sort();
    assert_eq!(keys, want);
    assert_eq!(
        inbox::count(pool, &me(), now(), &declarations())
            .await
            .unwrap(),
        6,
        "and the count is the same statement, counted"
    );
}

/// The failed-build rule against the walk it replaced, for `who`, under
/// `declared`: the same rows whole, in the same order. Returns the builds
/// they name, sorted.
async fn failed_builds(
    pool: &PgPool,
    who: &[String],
    declared: &knobas_core::payload::Declarations,
    when: &str,
) -> Vec<String> {
    let rule = inbox::planned_statements()
        .into_iter()
        .find(|(category, _)| *category == Category::FailedBuild)
        .unwrap()
        .1;
    let mut answers = Vec::new();
    for sql in [rule, inbox::FAILED_BUILD_WALKED] {
        let wrapped = format!("select to_jsonb(q) from ({sql}) q");
        let rows: Vec<serde_json::Value> = sqlx::query_scalar(sqlx::AssertSqlSafe(wrapped))
            .persistent(false)
            .bind(who)
            .bind(now())
            .bind(false)
            .bind(declared.as_param())
            .fetch_all(pool)
            .await
            .unwrap();
        answers.push(rows);
    }
    assert_eq!(
        answers[0], answers[1],
        "{when}: the rule and the walk over every build's payload"
    );
    let mut ids: Vec<String> = answers[0]
        .iter()
        .map(|row| row["entity_id"].as_str().unwrap().to_owned())
        .collect();
    ids.sort();
    ids
}

// -- the seventh rule: a failed sign-in, once per episode (#1571) ------------

/// Record a credential verdict as the one writer does: `auth_state` and
/// `auth_checked_at` move together (`knobas_sync::config::set_health`). The
/// episode's start is not written here -- migration `0055`'s trigger keeps it.
async fn verdict(pool: &PgPool, id: &str, state: &str) {
    sqlx::query(
        "update knobas.source_config
            set auth_state = $2, auth_checked_at = now()
          where id = $1",
    )
    .bind(id)
    .bind(state)
    .execute(pool)
    .await
    .unwrap();
}

/// The failed sign-in rule, alone.
async fn sign_ins(pool: &PgPool) -> Vec<inbox::InboxItem> {
    let rule = inbox::rule(Category::FailedSignIn).expect("a rule for failed sign-ins");
    inbox::items_from(pool, rule, &me(), now(), Shelf::Stream, &declarations())
        .await
        .unwrap()
}

/// A sign-in fails when the credential was rejected or none is stored -- the
/// shell's `signInFails` -- and in no other state. The negatives are the three
/// states that are not a failed sign-in (`ok`, `unreachable`, which is retried
/// on its own, and `unknown`) and a rejected source the user switched off.
#[tokio::test]
async fn a_rejected_or_missing_credential_is_an_item_and_nothing_else_is() {
    let pool = &scratch().await;
    for (id, state, enabled) in [
        ("rejected", "unauthorized", true),
        ("absent", "missing_secret", true),
        ("fine", "ok", true),
        ("down", "unreachable", true),
        ("untested", "unknown", true),
        ("off", "unauthorized", false),
    ] {
        source(pool, id, None, enabled).await;
        verdict(pool, id, state).await;
    }

    let mut keys = keys(&sign_ins(pool).await);
    keys.sort();
    assert_eq!(
        keys,
        vec![
            "failed_sign_in:absent".to_owned(),
            "failed_sign_in:rejected".to_owned()
        ]
    );
}

/// **Once per episode.** An episode is the run of consecutive failing
/// verdicts; the item is dated at its first, so a second rejection inside it
/// (a retry, *Test connection*) neither moves the row nor brings back an item
/// the reader marked done -- and a rejection changing into a missing secret is
/// the same episode. A verdict that is not a failure ends it and takes the
/// item with it by construction; the next failure is a new episode and comes
/// back past the old *done*.
#[tokio::test]
async fn a_failed_sign_in_is_raised_once_per_episode() {
    let pool = &scratch().await;
    source(pool, "jira", None, true).await;
    verdict(pool, "jira", "unauthorized").await;

    let first = sign_ins(pool).await;
    assert_eq!(keys(&first), vec!["failed_sign_in:jira".to_owned()]);
    let began = first[0].occurred_at;

    verdict(pool, "jira", "unauthorized").await;
    verdict(pool, "jira", "missing_secret").await;
    let same = sign_ins(pool).await;
    assert_eq!(
        same[0].occurred_at, began,
        "a repeated failure is the same episode, dated at its start"
    );

    inbox::complete(pool, "failed_sign_in:jira", began)
        .await
        .unwrap();
    verdict(pool, "jira", "unauthorized").await;
    assert!(
        sign_ins(pool).await.is_empty(),
        "done holds for the rest of the episode"
    );

    verdict(pool, "jira", "ok").await;
    assert!(sign_ins(pool).await.is_empty(), "a working sign-in ends it");

    verdict(pool, "jira", "unauthorized").await;
    let again = sign_ins(pool).await;
    assert_eq!(keys(&again), vec!["failed_sign_in:jira".to_owned()]);
    assert!(
        again[0].occurred_at > began,
        "the next failure is a new episode, past the old done"
    );
}

/// Writes an adapter's declarations to `sync.parent_declaration`, as bring-up
/// does, replacing what it held.
async fn declare(pool: &PgPool, adapter: &str, kinds: &[knobas_core::payload::KindPaths]) {
    sqlx::query(
        "insert into sync.parent_declaration (adapter_kind, payload_paths) values ($1, $2)
         on conflict (adapter_kind) do update set payload_paths = excluded.payload_paths",
    )
    .bind(adapter)
    .bind(sqlx::types::Json(kinds))
    .execute(pool)
    .await
    .unwrap();
}

/// One rule's rows as [`inbox::items`] binds them, each row whole.
async fn rule_rows(pool: &PgPool, sql: &str, who: &[String]) -> Vec<serde_json::Value> {
    let wrapped = format!("select to_jsonb(q) from ({sql}) q");
    sqlx::query_scalar(sqlx::AssertSqlSafe(wrapped))
        .persistent(false)
        .bind(who)
        .bind(now())
        .bind(false)
        .bind(declarations().as_param())
        .fetch_all(pool)
        .await
        .unwrap()
}
