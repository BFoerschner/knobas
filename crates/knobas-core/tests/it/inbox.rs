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

/// **A Confluence page is a mention on the same rule** (#287, #2683): the
/// page declares the accounts its body and its comments mention, and
/// declares no `created`, so the mention is dated by the page's own date,
/// which follows its discussion (`knobas-source-confluence`'s
/// `newest_change`). A page whose body names me in text but declares
/// nobody is no mention.
#[tokio::test]
async fn a_confluence_page_that_declares_me_is_a_mention_dated_by_the_page() {
    let pool = &scratch().await;
    let page = |key: &'static str, mentions: serde_json::Value| Mirrored {
        source: "confluence",
        kind: "page",
        key,
        author: Some(THEM),
        body: "SEPA payout retry design\n\n@mara.lindqvist can you add the SLA?",
        payload: serde_json::json!({ "space": { "key": "ENG" }, "mentions": mentions }),
        updated: days_ago(2),
    };
    let mentioning = item(pool, page("98307", serde_json::json!([ME]))).await;
    let undeclared = item(pool, page("98311", serde_json::json!([]))).await;

    let items = stream(pool).await;
    let keys = keys(&items);
    let found = items
        .iter()
        .find(|i| i.key == format!("mention:{mentioning}"))
        .unwrap_or_else(|| panic!("the page that declares me: {keys:?}"));
    assert_eq!(found.occurred_at, days_ago(2), "dated by the page");
    assert!(
        !keys.contains(&format!("mention:{undeclared}")),
        "a page that declares nobody names nobody: {keys:?}"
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

/// The status text is declared (#2686, TeamCity's `statusText`), and no role
/// requires it, so its miss direction is pinned here. A red build that
/// carries none still raises the item and says only that it failed, never a
/// borrowed or blank tail.
#[tokio::test]
async fn a_failed_build_with_no_status_text_says_only_that_it_failed() {
    let pool = &scratch().await;
    let told = build(
        pool,
        "build:1187",
        "FAILURE",
        "Payout_Tests",
        Some(ME),
        days_ago(1),
    )
    .await;
    let silent = item(
        pool,
        Mirrored {
            source: "teamcity",
            kind: "build",
            key: "build:1190",
            author: Some(ME),
            body: "",
            payload: serde_json::json!({
                "status": "FAILURE",
                "state": "finished",
                "buildTypeId": "Ledger_Tests",
            }),
            updated: days_ago(1),
        },
    )
    .await;

    let items = stream(pool).await;
    let said = |id: &str| {
        items
            .iter()
            .find(|i| i.key == format!("failed_build:{id}"))
            .map(|i| (i.reason.clone(), i.title.clone(), i.detail.clone()))
            .expect("the build is on the stream")
    };
    let (reason, title, detail) = said(&told);
    assert_eq!(
        reason,
        format!("{title} failed"),
        "the subject leads (F-115)"
    );
    assert_eq!(detail.as_deref(), Some("3 tests failed"));
    let (reason, title, detail) = said(&silent);
    assert_eq!(reason, format!("{title} failed"));
    assert_eq!(detail, None, "no status text is no second reading");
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

/// The assignee is the **first** declared candidate that holds a non-blank
/// string, and only that one decides. The rule first asks whether any of a
/// ticket's own source's candidates names me, and reads the first-string rule
/// only for the tickets that pass (#1164), so each case below is one way that
/// shortcut could answer differently from the rule:
///
/// * `name` names somebody else and `key` names me: `key` passes the first
///   question, and the ticket is still not mine;
/// * `name` is blank, or not a string, and `key` names me: `name` is skipped,
///   so the assignee is me;
/// * `name` names me padded with spaces: the rule trims, so it is me;
/// * `name` and `key` both name me: one item, not one per candidate;
/// * a ticket of another source that spells me only at a path *this* source
///   declares and its own does not: each source's own paths, never another's.
#[tokio::test]
async fn the_first_declared_assignee_decides_and_only_for_its_own_source() {
    let pool = &scratch().await;
    let assigned = |key: &'static str, assignee: serde_json::Value| Mirrored {
        source: "jira",
        kind: "ticket",
        key,
        author: Some(THEM),
        body: "",
        payload: serde_json::json!({ "fields": { "assignee": assignee } }),
        updated: days_ago(1),
    };
    let overruled = item(
        pool,
        assigned("PAY-270", serde_json::json!({ "name": THEM, "key": ME })),
    )
    .await;
    let blank_name = item(
        pool,
        assigned("PAY-271", serde_json::json!({ "name": "  ", "key": ME })),
    )
    .await;
    let numeric_name = item(
        pool,
        assigned("PAY-272", serde_json::json!({ "name": 42, "key": ME })),
    )
    .await;
    let padded = item(
        pool,
        assigned("PAY-273", serde_json::json!({ "name": format!(" {ME} ") })),
    )
    .await;
    let twice = item(
        pool,
        assigned("PAY-274", serde_json::json!({ "name": ME, "key": ME })),
    )
    .await;
    let foreign_path = item(
        pool,
        Mirrored {
            source: "jira-eu",
            ..assigned("EU-1", serde_json::json!({ "key": ME }))
        },
    )
    .await;
    let declared = declarations().with(
        "jira-eu",
        vec![knobas_core::payload::KindPaths {
            kind: "ticket".to_owned(),
            assignee: vec![knobas_core::payload::PayloadPath::of([
                "fields", "assignee", "name",
            ])],
            ..knobas_core::payload::KindPaths::default()
        }],
    );

    let items = inbox::items(pool, &me(), now(), Shelf::Stream, &declared)
        .await
        .unwrap();
    let keys = keys(&items);
    let has = |subject: &str| keys.contains(&format!("new_assignment:{subject}"));
    assert!(
        !has(&overruled),
        "the first candidate names somebody else, so a later one naming me does not count: {keys:?}"
    );
    assert!(
        has(&blank_name),
        "a blank first candidate is skipped: {keys:?}"
    );
    assert!(
        has(&numeric_name),
        "a first candidate that is not a string is skipped: {keys:?}"
    );
    assert!(has(&padded), "the assignee is read trimmed: {keys:?}");
    assert_eq!(
        keys.iter()
            .filter(|key| **key == format!("new_assignment:{twice}"))
            .count(),
        1,
        "two candidates naming me are one assignment: {keys:?}"
    );
    assert!(
        !has(&foreign_path),
        "jira-eu declares only `name`; `key` is another source's path: {keys:?}"
    );
    let count = inbox::count(pool, &me(), now(), &declared).await.unwrap();
    assert_eq!(
        usize::try_from(count).unwrap(),
        items.len(),
        "the count is the stream's own rows"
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

/// Story 16, and the reason *done* is a timestamp: an item I handled leaves,
/// and comes back when its subject moves again. Anything else would make
/// *done* mean "mute this for ever", which is the one thing an inbox must not
/// quietly do.
#[tokio::test]
async fn an_item_marked_done_leaves_and_returns_when_its_subject_moves() {
    let pool = &scratch().await;
    let id = ticket(
        pool,
        "PAY-1",
        Some(THEM),
        None,
        "@mara.lindqvist ping?",
        days_ago(2),
    )
    .await;
    let key = format!("mention:{id}");
    assert!(keys(&stream(pool).await).contains(&key));

    inbox::complete(pool, &key, now()).await.unwrap();
    assert!(
        !keys(&stream(pool).await).contains(&key),
        "a handled item leaves the stream"
    );

    sqlx::query("update sync.item set item_updated_at = $2 where entity_id = $1")
        .bind(&id)
        .bind(now() + Duration::hours(1))
        .execute(pool)
        .await
        .unwrap();
    assert!(
        keys(&stream_at(pool, now() + Duration::hours(2)).await).contains(&key),
        "somebody said something new: that is a fresh demand, not a handled one"
    );
}

/// ux18 (`0098`): a failed build whose run the person read is on neither
/// shelf, and *Mark as unread* brings it back, its *Done* taken back with it.
/// The negative control is a second red build of mine, which stays.
#[tokio::test]
async fn a_failed_build_whose_run_was_read_leaves_both_shelves_until_marked_unread() {
    let pool = &scratch().await;
    let read = build(
        pool,
        "build:1187",
        "FAILURE",
        "Payout_Tests",
        Some(ME),
        days_ago(1),
    )
    .await;
    let other = build(
        pool,
        "build:1190",
        "FAILURE",
        "Ledger_Tests",
        Some(ME),
        days_ago(1),
    )
    .await;
    let key = format!("failed_build:{read}");
    inbox::snooze(pool, &key, now() + Duration::days(2))
        .await
        .unwrap();

    knobas_core::run_read::mark_with(pool, &declarations(), &read)
        .await
        .unwrap();
    let snoozed = inbox::items(pool, &me(), now(), Shelf::Snoozed, &declarations())
        .await
        .unwrap();
    assert!(
        !keys(&snoozed).contains(&key),
        "a read run is off the shelf"
    );
    assert!(!keys(&stream(pool).await).contains(&key));
    assert!(
        keys(&stream(pool).await).contains(&format!("failed_build:{other}")),
        "only the run that was read left"
    );
    inbox::complete(pool, &key, now()).await.unwrap();
    let back = knobas_core::run_read::mark_unread(pool, std::slice::from_ref(&read))
        .await
        .unwrap();
    assert_eq!(back, [read], "it was read");
    assert!(
        keys(&stream(pool).await).contains(&key),
        "marked unread, the line is back and its *Done* went with the mark"
    );
}

/// ADR-0063, on both shelves: a failed build marked while it ran asks once it
/// failed, as one opened while it ran does not, and one opened after it
/// failed leaves. The snoozed shelf holds the same three.
#[tokio::test]
async fn a_failed_build_read_by_opening_leaves_both_shelves_and_one_marked_while_running_stays() {
    let pool = &scratch().await;
    let running = |key: &'static str| async move {
        let id = build(pool, key, "FAILURE", "Payout_Tests", Some(ME), days_ago(1)).await;
        sqlx::query(
            "update sync.item set payload = payload - 'finishDate' || '{\"state\": \"running\"}'
              where entity_id = $1",
        )
        .bind(&id)
        .execute(pool)
        .await
        .unwrap();
        id
    };
    let marked = running("build:2001").await;
    let opened_running = running("build:2002").await;
    let opened_failed = build(
        pool,
        "build:2003",
        "FAILURE",
        "Payout_Tests",
        Some(ME),
        days_ago(1),
    )
    .await;
    knobas_core::run_read::mark_with(pool, &declarations(), &marked)
        .await
        .unwrap();
    assert!(
        knobas_core::run_read::mark_opened(pool, &declarations(), &opened_running)
            .await
            .unwrap()
    );
    for id in [&marked, &opened_running] {
        sqlx::query(
            "update sync.item set payload = payload || '{\"state\": \"finished\", \"finishDate\": \"20260822T100917+0000\"}'
              where entity_id = $1",
        )
        .bind(id)
        .execute(pool)
        .await
        .unwrap();
    }
    assert!(
        knobas_core::run_read::mark_opened(pool, &declarations(), &opened_failed)
            .await
            .unwrap()
    );

    let on_stream = keys(&stream(pool).await);
    assert!(
        on_stream.contains(&format!("failed_build:{marked}")),
        "{on_stream:?}"
    );
    assert!(
        !on_stream.contains(&format!("failed_build:{opened_running}")),
        "{on_stream:?}"
    );
    assert!(
        !on_stream.contains(&format!("failed_build:{opened_failed}")),
        "{on_stream:?}"
    );

    for id in [&marked, &opened_running, &opened_failed] {
        inbox::snooze(
            pool,
            &format!("failed_build:{id}"),
            now() + Duration::days(2),
        )
        .await
        .unwrap();
    }
    let snoozed = keys(
        &inbox::items(pool, &me(), now(), Shelf::Snoozed, &declarations())
            .await
            .unwrap(),
    );
    assert!(
        snoozed.contains(&format!("failed_build:{marked}")),
        "{snoozed:?}"
    );
    assert!(
        !snoozed.contains(&format!("failed_build:{opened_running}")),
        "{snoozed:?}"
    );
    assert!(
        !snoozed.contains(&format!("failed_build:{opened_failed}")),
        "{snoozed:?}"
    );
}

/// ADR-0063's five bubbles, by `run_bubble!`, the one place a run's state
/// becomes one: each finished run by its tone, a status the declaration does
/// not name grey, a running run blue whatever its tone, a queued run none.
#[tokio::test]
async fn each_run_stands_in_the_bubble_its_tone_and_progress_say() {
    let pool = &scratch().await;
    let mut wanted = Vec::new();
    for (key, status, bubble) in [
        ("build:3001", "SUCCESS", Some("green")),
        ("build:3002", "WARNING", Some("yellow")),
        ("build:3003", "FAILURE", Some("red")),
        ("build:3004", "UNKNOWN", Some("grey")),
        ("build:3005", "NO_SUCH_STATUS", Some("grey")),
    ] {
        let id = build(pool, key, status, "Payout_Tests", Some(ME), days_ago(1)).await;
        wanted.push((id, bubble.map(str::to_owned)));
    }
    for (key, state, bubble) in [
        ("build:3006", "running", Some("blue")),
        ("build:3007", "queued", None),
    ] {
        let id = build(pool, key, "FAILURE", "Payout_Tests", Some(ME), days_ago(1)).await;
        let unfinished = if state == "running" {
            "update sync.item set payload = payload - 'finishDate' || '{\"state\": \"running\"}'
              where entity_id = $1"
        } else {
            "update sync.item set payload = payload - 'finishDate' - 'startDate' - 'status'
                                            || '{\"state\": \"queued\"}'
              where entity_id = $1"
        };
        sqlx::query(unfinished)
            .bind(&id)
            .execute(pool)
            .await
            .unwrap();
        wanted.push((id, bubble.map(str::to_owned)));
    }
    wanted.sort();
    let got: Vec<(String, Option<String>)> = sqlx::query_as(concat!(
        "with ",
        knobas_core::run_keys!("$1"),
        " select i.entity_id, ",
        knobas_core::run_bubble!(),
        " from sync.item i",
        knobas_core::run_join!("ru", "i"),
        " where i.kind = 'build' order by i.entity_id"
    ))
    .bind(declarations().as_param())
    .fetch_all(pool)
    .await
    .unwrap();
    assert_eq!(got, wanted);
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

/// A mention in the description has no comment to date it: the ticket's own
/// creation date does, as the source declares it. A ticket filed last week
/// naming me is on the stream; one filed months ago that only moved today is
/// not.
#[tokio::test]
async fn a_mention_in_the_description_is_dated_by_the_ticket_and_not_by_its_last_move() {
    let pool = &scratch().await;
    let recent = discussed_ticket(
        pool,
        "PAY-1",
        "[~mara.lindqvist] please own this",
        days_ago(3),
        &[("looks fine", days_ago(1))],
        days_ago(0),
    )
    .await;
    let old = discussed_ticket(
        pool,
        "PAY-2",
        "[~mara.lindqvist] please own this",
        days_ago(90),
        &[("looks fine", days_ago(1))],
        days_ago(0),
    )
    .await;

    let items = stream(pool).await;
    let keys = keys(&items);
    let item = items
        .iter()
        .find(|i| i.key == format!("mention:{recent}"))
        .unwrap_or_else(|| {
            panic!("a ticket filed three days ago naming me is a mention: {keys:?}")
        });
    assert_eq!(item.occurred_at, days_ago(3));
    assert!(
        !keys.contains(&format!("mention:{old}")),
        "a description written ninety days ago is not a new mention: {keys:?}"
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

/// **Both shelves from one run are the two reads** (the query audit of
/// 2026-11-12). The window asked for the stream, the snoozed shelf and the
/// count as three reads, two of which ran every rule;
/// [`inbox::shelves`] runs the derivation once. Its stream is
/// [`Shelf::Stream`]'s rows in their order, its snoozed half
/// [`Shelf::Snoozed`]'s, and the count is the stream's length: with an item
/// on the stream, one snoozed, one done, and one whose snooze has passed and
/// which is therefore back on the stream with no date.
#[tokio::test]
async fn the_two_shelves_from_one_run_are_the_two_reads() {
    let pool = &scratch().await;
    let waiting = pull_request(pool, "acme/payouts#1", &[ME], "open").await;
    let later = pull_request(pool, "acme/payouts#2", &[ME], "open").await;
    let handled = pull_request(pool, "acme/payouts#3", &[ME], "open").await;
    let back = ticket(pool, "PAY-9", Some(THEM), Some(ME), "", days_ago(1)).await;
    ticket(
        pool,
        "PAY-10",
        Some(THEM),
        None,
        "ping @mara.lindqvist please",
        days_ago(3),
    )
    .await;
    inbox::snooze(
        pool,
        &format!("review_request:{later}"),
        now() + Duration::days(2),
    )
    .await
    .unwrap();
    inbox::complete(pool, &format!("review_request:{handled}"), now())
        .await
        .unwrap();
    inbox::snooze(
        pool,
        &format!("new_assignment:{back}"),
        now() - Duration::hours(1),
    )
    .await
    .unwrap();

    let both = inbox::shelves(pool, &me(), now(), &declarations())
        .await
        .unwrap();
    let stream = stream(pool).await;
    let snoozed = inbox::items(pool, &me(), now(), Shelf::Snoozed, &declarations())
        .await
        .unwrap();
    let json = |items: &[inbox::InboxItem]| serde_json::to_value(items).unwrap();
    assert_eq!(json(&both.stream), json(&stream), "the stream half");
    assert_eq!(json(&both.snoozed), json(&snoozed), "the snoozed half");
    assert_eq!(
        inbox::count(pool, &me(), now(), &declarations())
            .await
            .unwrap(),
        i64::try_from(both.stream.len()).unwrap(),
        "the count is the stream's length"
    );

    assert_eq!(keys(&both.snoozed), [format!("review_request:{later}")]);
    assert!(both.snoozed[0].snoozed_until.is_some());
    let on_stream = keys(&both.stream);
    assert_eq!(on_stream.len(), 3, "{on_stream:?}");
    assert!(
        on_stream.contains(&format!("review_request:{waiting}"))
            && on_stream.contains(&format!("new_assignment:{back}")),
        "{on_stream:?}"
    );
    assert!(
        both.stream.iter().all(|i| i.snoozed_until.is_none()),
        "a stream row carries no snooze date, a passed one included"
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

/// With no identity configured, the four rules that ask "is this mine" match
/// nothing -- which is the honest answer, not a silent everything. Credential
/// expiry needs no identity and is still there.
#[tokio::test]
async fn with_no_identity_only_the_rule_that_needs_none_produces_anything() {
    let pool = &scratch().await;
    source(pool, "jira", Some(now() + Duration::days(5)), true).await;
    pull_request(pool, "acme/payouts#144", &[ME], "open").await;
    ticket(
        pool,
        "PAY-1",
        Some(THEM),
        Some(ME),
        "@mara.lindqvist ping?",
        days_ago(1),
    )
    .await;

    let items = inbox::items(pool, &[], now(), Shelf::Stream, &declarations())
        .await
        .unwrap();
    assert_eq!(keys(&items), vec!["credential_expiry:jira".to_owned()]);
}

/// The item carries what a reader needs to judge it without opening it
/// (story 7) and a way in (story 8).
#[tokio::test]
async fn an_item_says_where_it_came_from_and_what_it_is_about() {
    let pool = &scratch().await;
    let pr = pull_request(pool, "acme/payouts#144", &[ME], "open").await;

    let items = stream(pool).await;
    let item = items.first().expect("one review request");
    assert_eq!(item.category, Category::ReviewRequest);
    assert_eq!(item.source_id, "gitea");
    assert_eq!(item.entity_id.as_deref(), Some(pr.as_str()));
    assert_eq!(item.kind.as_deref(), Some("pr"));
    assert_eq!(item.title, "acme/payouts#144");
    assert!(
        item.reason.contains(THEM),
        "the reason names who is waiting: {}",
        item.reason
    );
}

/// A credential expiry is the one item with no entity behind it, and it says
/// so by carrying none rather than by pointing somewhere wrong.
#[tokio::test]
async fn a_credential_expiry_carries_its_source_and_no_entity() {
    let pool = &scratch().await;
    source(pool, "jira", Some(now() + Duration::days(4)), true).await;

    let items = stream(pool).await;
    let item = items.first().expect("one expiry");
    assert_eq!(item.category, Category::CredentialExpiry);
    assert_eq!(item.source_id, "jira");
    assert_eq!(item.entity_id, None);
    assert_eq!(item.kind, None);
    assert!(item.reason.contains("expires"), "{}", item.reason);
}

/// One rule at a time, which is what makes a negative control a statement
/// about *that* rule rather than about the union.
#[tokio::test]
async fn one_rule_sees_only_its_own_category() {
    let pool = &scratch().await;
    pull_request(pool, "acme/payouts#144", &[ME], "open").await;
    ticket(
        pool,
        "PAY-1",
        Some(THEM),
        None,
        "@mara.lindqvist ping?",
        days_ago(1),
    )
    .await;

    let rule = inbox::rule(Category::Mention).expect("a rule for mentions");
    let items = inbox::items_from(pool, rule, &me(), now(), Shelf::Stream, &declarations())
        .await
        .unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].category, Category::Mention);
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

/// Story 62 and story 64, as the *rule* sees them: **ack** is seen and
/// **recovery** is fixed, and both take the item out without anybody deleting
/// one.
///
/// Three alerts on three monitors watching three assets one context holds, so
/// the only difference between them is the two columns under test.
#[tokio::test]
async fn an_acked_alert_and_a_recovered_one_have_both_left_the_stream() {
    let pool = &scratch().await;
    let ids: Vec<String> = {
        let mut out = Vec::new();
        for key in ["a", "b", "c"] {
            out.push(asset(pool, key, key, None).await);
        }
        out
    };
    context(
        pool,
        "payouts",
        &ids.iter().map(String::as_str).collect::<Vec<_>>(),
    )
    .await;

    let open = monitor(pool, "1", "a ping").await;
    let acked = monitor(pool, "2", "b ping").await;
    let recovered = monitor(pool, "3", "c ping").await;
    for (id, asset_id) in [(&open, &ids[0]), (&acked, &ids[1]), (&recovered, &ids[2])] {
        link_as(pool, id, asset_id, "monitored-by", true).await;
    }
    alert(pool, &open, "down", days_ago(1)).await;
    let acked_id = alert(pool, &acked, "down", days_ago(1)).await;
    let closed_id = alert(pool, &recovered, "down", days_ago(2)).await;
    sqlx::query("update knobas.monitor_alert set acked_at = now() where id = $1")
        .bind(acked_id)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("update knobas.monitor_alert set closed_at = now() where id = $1")
        .bind(closed_id)
        .execute(pool)
        .await
        .unwrap();

    let keys = keys(&stream(pool).await);
    assert_eq!(
        keys,
        vec![format!("alert:{open}")],
        "only the open, un-acked alert is a demand: {keys:?}"
    );
}

/// Story 65: *"snooze an alert like any inbox item"*. It is the inbox's
/// snooze and not a second one -- the same key, the same table, the same
/// clock.
#[tokio::test]
async fn an_alert_is_snoozed_and_comes_back_like_any_other_item() {
    let pool = &scratch().await;
    let vm = asset(pool, "db-01", "db-01", None).await;
    context(pool, "payouts", &[&vm]).await;
    let watching = monitor(pool, "1", "db-01 ping").await;
    link_as(pool, &watching, &vm, "monitored-by", true).await;
    alert(pool, &watching, "down", days_ago(1)).await;

    let key = format!("alert:{watching}");
    let until = now() + Duration::days(2);
    inbox::snooze(pool, &key, until).await.unwrap();

    assert!(
        !keys(&stream(pool).await).contains(&key),
        "a snoozed alert is off the stream"
    );
    let shelved = inbox::items(pool, &me(), now(), Shelf::Snoozed, &declarations())
        .await
        .unwrap();
    assert_eq!(keys(&shelved), vec![key.clone()]);
    assert_eq!(shelved[0].snoozed_until, Some(until));
    assert!(
        keys(&stream_at(pool, until + Duration::hours(1)).await).contains(&key),
        "and it is back when the maintenance window is over"
    );
}

/// What the row says: story 7 (judge it without opening it) and story 61 (the
/// way in is the **asset**, not the monitor).
#[tokio::test]
async fn an_alert_names_its_monitor_and_the_path_of_the_asset_it_watches() {
    let pool = &scratch().await;
    let site = asset(pool, "hel", "hel", None).await;
    let vm = asset(pool, "hel1", "hel1", Some(&site)).await;
    context(pool, "payouts", &[&site]).await;
    let watching = monitor(pool, "1", "jira (tunnel)").await;
    link_as(pool, &watching, &vm, "monitored-by", true).await;
    alert(pool, &watching, "warn", days_ago(1)).await;

    let items = stream(pool).await;
    let item = items.first().expect("one alert");
    assert_eq!(item.category, Category::Alert);
    assert_eq!(item.source_id, "kuma");
    assert_eq!(item.title, "jira (tunnel)", "the monitor's name");
    assert_eq!(
        item.entity_id.as_deref(),
        Some(vm.as_str()),
        "opening an alert lands at the affected asset"
    );
    assert_eq!(item.kind.as_deref(), Some("asset"));
    assert_eq!(
        item.reason, "hel1 is slow",
        "the reason leads with the asset and says the trouble it is in, in the chips' word"
    );
    assert_eq!(
        item.detail.as_deref(),
        Some("hel"),
        "the path above the asset is still reachable"
    );
    assert_eq!(item.occurred_at, days_ago(1));
    assert_eq!(item.web_url, None);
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

/// A monitor may watch several assets -- a VM and the container on it can
/// honestly both be behind one HTTP check -- and that is still **one** demand.
#[tokio::test]
async fn an_alert_on_a_monitor_watching_several_assets_is_one_item() {
    let pool = &scratch().await;
    let vm = asset(pool, "hel1", "hel1", None).await;
    let container = asset(pool, "jira", "knobas-jira", Some(&vm)).await;
    context(pool, "payouts", &[&vm]).await;
    let watching = monitor(pool, "1", "jira (tunnel)").await;
    link_as(pool, &watching, &vm, "monitored-by", true).await;
    link_as(pool, &watching, &container, "monitored-by", true).await;
    alert(pool, &watching, "down", days_ago(1)).await;

    let items = stream(pool).await;
    assert_eq!(keys(&items), vec![format!("alert:{watching}")]);
    assert_eq!(
        items[0].entity_id.as_deref(),
        Some(vm.as_str()),
        "and the asset it opens is the same one on every read"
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

/// The failed-build rule as it read before #785, through `sync.live_item`, per
/// build: the oracle the reshaped rule is held to. Kept verbatim in its
/// predicates, so this test compares two statements and not a statement with
/// a second reading of it.
const FAILED_BUILD_BEFORE_785: &str = "
    select i.entity_id
      from sync.live_item i
     where i.kind = 'build'
       and i.payload->>'status' = 'FAILURE'
       and coalesce(i.payload->>'state', 'finished') = 'finished'
       and (   i.author = any($1)
            or exists (
                  select 1
                    from knobas.confirmed_link l
                    join sync.live_item mine
                      on mine.entity_id = case when l.from_id = i.entity_id
                                               then l.to_id else l.from_id end
                   where (l.from_id = i.entity_id or l.to_id = i.entity_id)
                     and mine.author = any($1)))
       and not exists (
             select 1
               from sync.live_item newer
              where newer.kind = 'build'
                and newer.source_id = i.source_id
                and newer.payload->>'status' = 'SUCCESS'
                and coalesce(newer.payload->>'state', 'finished') = 'finished'
                and coalesce(newer.payload->>'buildTypeId',
                             newer.payload->'buildType'->>'id')
                  = coalesce(i.payload->>'buildTypeId',
                             i.payload->'buildType'->>'id')
                and coalesce(i.payload->>'buildTypeId',
                             i.payload->'buildType'->>'id') is not null
                and coalesce(newer.item_updated_at, newer.synced_at)
                  > coalesce(i.item_updated_at, i.synced_at))
     order by 1";

/// **Every build mine, and the answer unchanged** (#785). The reshaped rule
/// reads the newer green build of a configuration once per statement rather
/// than once per failed build, and the confirmed links once rather than per
/// build; on a mirror where every build is the reader's -- the case that read
/// 195 ms -- it must name exactly the builds the per-build statement named.
///
/// The mirror holds each way a red build is resolved or not: a later green of
/// the same configuration in the same source and not in another source, a
/// green that is only running, a green that is older, a tombstoned green, a
/// green of a turned-off source, the configuration spelled under `buildType`,
/// a build with no configuration, and a build reached only through a
/// confirmed link in either direction, a link to itself and a proposal.
#[tokio::test]
async fn every_build_mine_names_what_the_per_build_statement_named() {
    let pool = &scratch().await;
    let mirror = builds_mirror(pool).await;
    let BuildsMirror {
        ids,
        running,
        older,
        elsewhere,
        tombstoned,
        off,
        unconfigured,
        linked,
    } = &mirror;
    let (running, older, elsewhere, tombstoned, off, unconfigured, linked) = (
        *running,
        *older,
        *elsewhere,
        *tombstoned,
        *off,
        *unconfigured,
        *linked,
    );

    let before: Vec<String> = sqlx::query_scalar(FAILED_BUILD_BEFORE_785)
        .bind(me())
        .fetch_all(pool)
        .await
        .unwrap();
    let rule = inbox::rule(Category::FailedBuild).unwrap();
    let mut after: Vec<String> =
        inbox::items_from(pool, rule, &me(), now(), Shelf::Stream, &declarations())
            .await
            .unwrap()
            .into_iter()
            .map(|i| i.entity_id.unwrap())
            .collect();
    after.sort();
    assert_eq!(after, before);
    // Worked by hand from the mirror above, so the comparison cannot pass by
    // both statements naming nothing.
    for (what, i, wanted) in [
        ("the newest red of H, never green again", 55, true),
        ("a red of A that A's next green resolved", 0, false),
        ("a red whose re-run is still running", running, true),
        ("a red with only an older green", older, true),
        ("a red whose green is in another source", elsewhere, true),
        ("a red whose green is tombstoned", tombstoned, true),
        ("a red of a turned-off source", off, false),
        ("a red with no configuration", unconfigured, true),
        ("a red linked from me", linked, true),
        ("a red linked to me", linked + 1, true),
        ("a red only proposed to me", linked + 2, false),
        (
            "a red linked to itself and somebody else",
            linked + 3,
            false,
        ),
    ] {
        assert_eq!(after.contains(&ids[i]), wanted, "{what}: {after:?}");
    }
}

/// [`builds_mirror`]'s builds, and where each case of it sits among them.
struct BuildsMirror {
    ids: Vec<String>,
    running: usize,
    older: usize,
    elsewhere: usize,
    tombstoned: usize,
    off: usize,
    unconfigured: usize,
    linked: usize,
}

/// A mirror of builds holding each way a red one is resolved or not, every
/// one the reader's or linked to their work: what
/// [`every_build_mine_names_what_the_per_build_statement_named`] describes.
async fn builds_mirror(pool: &PgPool) -> BuildsMirror {
    source(pool, "teamcity", None, true).await;
    source(pool, "teamcity2", None, true).await;
    source(pool, "offci", None, false).await;
    let mut n = 0;
    let mut row = |source: &'static str,
                   status: &'static str,
                   state: &'static str,
                   config: Option<&'static str>,
                   nested: bool,
                   author: Option<&'static str>,
                   hours: i64| {
        n += 1;
        let mut payload = serde_json::json!({ "status": status, "state": state });
        match (config, nested) {
            (Some(c), false) => payload["buildTypeId"] = c.into(),
            (Some(c), true) => payload["buildType"] = serde_json::json!({ "id": c }),
            (None, _) => {}
        }
        (
            source,
            format!("build:{n}"),
            author,
            payload,
            now() - Duration::hours(hours),
        )
    };
    let mut rows = Vec::new();
    // Twelve configurations, red and green interleaved, all mine.
    for k in 0..60_i64 {
        let config =
            ["A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L"][(k % 12) as usize];
        let status = if k % 5 == 0 || k % 7 == 0 {
            "FAILURE"
        } else {
            "SUCCESS"
        };
        rows.push(row(
            "teamcity",
            status,
            "finished",
            Some(config),
            k % 3 == 0,
            Some(ME),
            100 - k,
        ));
    }
    // Red builds whose only newer green is running, older, in another source,
    // tombstoned, or in a turned-off source.
    let running = rows.len();
    rows.push(row(
        "teamcity",
        "FAILURE",
        "finished",
        Some("Run"),
        false,
        Some(ME),
        10,
    ));
    rows.push(row(
        "teamcity",
        "SUCCESS",
        "running",
        Some("Run"),
        false,
        Some(ME),
        1,
    ));
    rows.push(row(
        "teamcity",
        "SUCCESS",
        "finished",
        Some("Old"),
        false,
        Some(ME),
        20,
    ));
    let older = rows.len();
    rows.push(row(
        "teamcity",
        "FAILURE",
        "finished",
        Some("Old"),
        false,
        Some(ME),
        10,
    ));
    let elsewhere = rows.len();
    rows.push(row(
        "teamcity",
        "FAILURE",
        "finished",
        Some("Other"),
        false,
        Some(ME),
        10,
    ));
    rows.push(row(
        "teamcity2",
        "SUCCESS",
        "finished",
        Some("Other"),
        false,
        Some(ME),
        1,
    ));
    let tombstoned = rows.len();
    rows.push(row(
        "teamcity",
        "FAILURE",
        "finished",
        Some("Gone"),
        false,
        Some(ME),
        10,
    ));
    let gone = rows.len();
    rows.push(row(
        "teamcity",
        "SUCCESS",
        "finished",
        Some("Gone"),
        false,
        Some(ME),
        1,
    ));
    let off = rows.len();
    rows.push(row(
        "offci",
        "FAILURE",
        "finished",
        Some("Off"),
        false,
        Some(ME),
        10,
    ));
    rows.push(row(
        "offci",
        "SUCCESS",
        "finished",
        Some("Off"),
        false,
        Some(ME),
        1,
    ));
    // No configuration: nothing can resolve it.
    let unconfigured = rows.len();
    rows.push(row(
        "teamcity",
        "FAILURE",
        "finished",
        None,
        false,
        Some(ME),
        10,
    ));
    rows.push(row(
        "teamcity",
        "SUCCESS",
        "finished",
        None,
        false,
        Some(ME),
        1,
    ));
    // Somebody else's, reached only by a link.
    let linked = rows.len();
    for _ in 0..4 {
        rows.push(row(
            "teamcity",
            "FAILURE",
            "finished",
            Some("Link"),
            false,
            Some(THEM),
            10,
        ));
    }
    let mut ids = Vec::new();
    for (source, key, author, payload, updated) in rows {
        ids.push(
            item(
                pool,
                Mirrored {
                    source,
                    kind: "build",
                    key: &key,
                    author,
                    body: "",
                    payload,
                    updated,
                },
            )
            .await,
        );
    }
    sqlx::query("update knobas.entity set deleted_at = now() where id = $1")
        .bind(&ids[gone])
        .execute(pool)
        .await
        .unwrap();
    let mine = ticket(pool, "PAY-1", Some(ME), None, "", days_ago(1)).await;
    let theirs = ticket(pool, "PAY-2", Some(THEM), None, "", days_ago(1)).await;
    link(pool, &ids[linked], &mine, true).await;
    link(pool, &mine, &ids[linked + 1], true).await;
    link(pool, &ids[linked + 2], &mine, false).await;
    link(pool, &ids[linked + 3], &ids[linked + 3], true).await;
    link(pool, &ids[linked + 3], &theirs, true).await;
    BuildsMirror {
        ids,
        running,
        older,
        elsewhere,
        tombstoned,
        off,
        unconfigured,
        linked,
    }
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

/// One rule against the statement it replaced, for `who`, under `declared`:
/// the same rows whole, in the same order. Returns the items they name,
/// sorted.
async fn rule_both_ways(
    pool: &PgPool,
    category: Category,
    walked: &str,
    who: &[String],
    declared: &knobas_core::payload::Declarations,
    when: &str,
) -> Vec<String> {
    let rule = inbox::planned_statements()
        .into_iter()
        .find(|(c, _)| *c == category)
        .unwrap()
        .1;
    let mut answers = Vec::new();
    for sql in [rule, walked] {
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
        "{when}: the rule and the walk it replaced"
    );
    let mut ids: Vec<String> = answers[0]
        .iter()
        .map(|row| row["entity_id"].as_str().unwrap().to_owned())
        .collect();
    ids.sort();
    ids
}

/// What Jira's adapter declares for a ticket, as [`declarations`] binds it.
fn jira_kinds() -> Vec<knobas_core::payload::KindPaths> {
    use knobas_core::payload::{KindPaths, PayloadPath};
    vec![KindPaths {
        kind: "ticket".to_owned(),
        assignee: vec![
            PayloadPath::of(["fields", "assignee", "name"]),
            PayloadPath::of(["fields", "assignee", "key"]),
        ],
        created: vec![PayloadPath::of(["fields", "created"])],
        ..KindPaths::default()
    }]
}

/// **A ticket is mine by the assignee the database stores for it**
/// (`sync.item_field`; the stored-reads pass of 2026-11-12), and the rule
/// names the tickets the walk of every window ticket's payload named: the
/// first candidate naming me, a blank or numeric first candidate skipped, a
/// first candidate naming somebody else with me second (not mine), a padded
/// name, both candidates naming me (one row), one I raised, one outside the
/// window, one with no date of its own, an unassigned one, and a source
/// that declares one candidate where its record names me at another. With
/// the declarations stored, with one source's never stored, after a ticket
/// is rewritten, with the stored candidates moved away from the bound ones,
/// and with none stored.
#[tokio::test]
async fn a_ticket_is_mine_by_the_assignee_the_database_stores() {
    let pool = &scratch().await;
    source(pool, "jira", None, true).await;
    source(pool, "jira-eu", None, true).await;
    // The declarations first, so each ticket's stored assignee is written
    // with it. `jira-eu`'s adapter stores none: its tickets are walked. A
    // second adapter stores a ticket's assignee under `key` alone, so every
    // ticket also has a row under candidates the read does not bind: PAY-4's
    // names me there.
    declare(pool, "jira", &jira_kinds()).await;
    declare(
        pool,
        "forge",
        &[knobas_core::payload::KindPaths {
            kind: "ticket".to_owned(),
            assignee: vec![knobas_core::payload::PayloadPath::of([
                "fields", "assignee", "key",
            ])],
            ..knobas_core::payload::KindPaths::default()
        }],
    )
    .await;
    let assigned = |source: &'static str,
                    key: &'static str,
                    author: &'static str,
                    assignee: serde_json::Value,
                    updated: Option<DateTime<Utc>>| {
        (
            source,
            key,
            author,
            serde_json::json!({ "fields": { "assignee": assignee } }),
            updated,
        )
    };
    let fresh = Some(days_ago(1));
    let rows = [
        assigned(
            "jira",
            "PAY-1",
            THEM,
            serde_json::json!({ "name": ME }),
            fresh,
        ),
        assigned(
            "jira",
            "PAY-2",
            THEM,
            serde_json::json!({ "name": "  ", "key": ME }),
            fresh,
        ),
        assigned(
            "jira",
            "PAY-3",
            THEM,
            serde_json::json!({ "name": 42, "key": ME }),
            fresh,
        ),
        assigned(
            "jira",
            "PAY-4",
            THEM,
            serde_json::json!({ "name": THEM, "key": ME }),
            fresh,
        ),
        assigned(
            "jira",
            "PAY-5",
            THEM,
            serde_json::json!({ "name": format!(" {ME} ") }),
            fresh,
        ),
        assigned(
            "jira",
            "PAY-6",
            THEM,
            serde_json::json!({ "name": ME, "key": ME }),
            fresh,
        ),
        assigned(
            "jira",
            "PAY-7",
            ME,
            serde_json::json!({ "name": ME }),
            fresh,
        ),
        assigned(
            "jira",
            "PAY-8",
            THEM,
            serde_json::json!({ "name": ME }),
            Some(days_ago(40)),
        ),
        assigned(
            "jira",
            "PAY-9",
            THEM,
            serde_json::json!({ "name": ME }),
            None,
        ),
        assigned("jira", "PAY-10", THEM, serde_json::Value::Null, fresh),
        assigned(
            "jira",
            "PAY-11",
            THEM,
            serde_json::json!({ "name": THEM }),
            fresh,
        ),
        assigned(
            "jira-eu",
            "EU-1",
            THEM,
            serde_json::json!({ "key": ME }),
            fresh,
        ),
        assigned(
            "jira-eu",
            "EU-2",
            THEM,
            serde_json::json!({ "name": ME }),
            fresh,
        ),
    ];
    let mut ids = Vec::new();
    for (source, key, author, payload, updated) in rows {
        let id = EntityRef::new(source, key).to_string();
        sqlx::query("insert into knobas.entity (id, kind, title) values ($1, 'ticket', $2)")
            .bind(&id)
            .bind(key)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query(
            "insert into sync.item
                 (entity_id, source_id, kind, title, body_text, author, item_updated_at, payload)
             values ($1, $2, 'ticket', $3, '', $4, $5, $6)",
        )
        .bind(&id)
        .bind(source)
        .bind(key)
        .bind(author)
        .bind(updated)
        .bind(payload)
        .execute(pool)
        .await
        .unwrap();
        ids.push(id);
    }
    let stored: (i64, i64) = sqlx::query_as(
        "select count(*), count(distinct paths) from sync.item_field
          where field = 'assignee' and entity_id like 'jira:%'",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(
        stored,
        (22, 2),
        "each of jira's tickets has its assignee under both stored candidates"
    );
    let elsewhere: Option<String> = sqlx::query_scalar(
        "select value from sync.item_field where field = 'assignee' and entity_id = $1
            and jsonb_array_length(paths) = 1",
    )
    .bind(&ids[3])
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(
        elsewhere.as_deref(),
        Some(ME),
        "PAY-4 names me under the candidates the read does not bind"
    );
    // `jira-eu` binds one candidate, `name`, where the stored rows are under
    // two: nothing is stored under what it binds, so its tickets are walked.
    let declared = declarations().with(
        "jira-eu",
        vec![knobas_core::payload::KindPaths {
            kind: "ticket".to_owned(),
            assignee: vec![knobas_core::payload::PayloadPath::of([
                "fields", "assignee", "name",
            ])],
            ..knobas_core::payload::KindPaths::default()
        }],
    );
    let mine = |when: &'static str| {
        let declared = declared.clone();
        async move {
            rule_both_ways(
                pool,
                Category::NewAssignment,
                inbox::NEW_ASSIGNMENT_WALKED,
                &me(),
                &declared,
                when,
            )
            .await
        }
    };

    let mut want: Vec<String> = [0, 1, 2, 4, 5, 8, 12]
        .into_iter()
        .map(|n: usize| ids[n].clone())
        .collect();
    want.sort();
    assert_eq!(mine("every assignee stored").await, want);
    let theirs = rule_both_ways(
        pool,
        Category::NewAssignment,
        inbox::NEW_ASSIGNMENT_WALKED,
        &[THEM.to_owned()],
        &declared,
        "somebody else",
    )
    .await;
    assert!(
        theirs.is_empty(),
        "every ticket they hold they raised themselves: {theirs:?}"
    );
    // Both names one reader's: the tickets either holds that neither raised.
    let either = rule_both_ways(
        pool,
        Category::NewAssignment,
        inbox::NEW_ASSIGNMENT_WALKED,
        &[ME.to_owned(), THEM.to_owned()],
        &declared,
        "both names",
    )
    .await;
    assert!(
        either.is_empty(),
        "each was raised by one of the two: {either:?}"
    );
    assert!(
        rule_both_ways(
            pool,
            Category::NewAssignment,
            inbox::NEW_ASSIGNMENT_WALKED,
            &[],
            &declared,
            "nobody"
        )
        .await
        .is_empty()
    );

    // A ticket rewritten moves its stored assignee with it.
    sqlx::query("update sync.item set payload = $2 where entity_id = $1")
        .bind(&ids[10])
        .bind(serde_json::json!({ "fields": { "assignee": { "name": ME } } }))
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("update sync.item set payload = $2 where entity_id = $1")
        .bind(&ids[0])
        .bind(serde_json::json!({ "fields": { "assignee": { "name": THEM } } }))
        .execute(pool)
        .await
        .unwrap();
    let mut want: Vec<String> = [1, 2, 4, 5, 8, 10, 12]
        .into_iter()
        .map(|n: usize| ids[n].clone())
        .collect();
    want.sort();
    assert_eq!(mine("two tickets rewritten").await, want);

    // The stored candidates move away from the ones the read binds: every
    // ticket is walked again.
    let mut moved = jira_kinds();
    moved[0].assignee.truncate(1);
    declare(pool, "jira", &moved).await;
    assert_eq!(mine("stored under other candidates").await, want);

    // No declaration stored at all.
    sqlx::query("delete from sync.parent_declaration")
        .execute(pool)
        .await
        .unwrap();
    let left: i64 = sqlx::query_scalar("select count(*) from sync.item_field")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(left, 0);
    assert_eq!(mine("nothing stored").await, want);
}

/// **A build is ruled by the rows the database keeps of it** (`sync.item_row`
/// for its tone, `sync.item_pipeline` for its configuration; the stored-reads
/// pass of 2026-11-12), and the rule names the builds the walk over every
/// build's payload named: with every row stored, with some builds' rows
/// gone and with none, with the pipelines stored for one source alone, with
/// stored declarations that are not the ones the read binds, and with none
/// stored at all. On the mirror
/// [`every_build_mine_names_what_the_per_build_statement_named`] reads, so
/// every way a red build is resolved or not is asked each time.
#[tokio::test]
async fn a_failed_build_is_ruled_by_the_rows_the_database_keeps_of_it() {
    let pool = &scratch().await;
    // The declarations before the builds, so each build is written with its
    // rows, as a sync writes it after bring-up.
    declare(pool, "teamcity", &[teamcity_build()]).await;
    declare(pool, "teamcity2", &[teamcity_build()]).await;
    let mirror = builds_mirror(pool).await;
    let declared = declarations();
    let builds: i64 = sqlx::query_scalar("select count(*) from sync.item where kind = 'build'")
        .fetch_one(pool)
        .await
        .unwrap();
    let stored = |table: &'static str| async move {
        sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(format!(
            "select count(distinct t.entity_id) from {table} t join sync.item i using (entity_id)
              where i.kind = 'build' and i.source_id like 'teamcity%'"
        )))
        .fetch_one(pool)
        .await
        .unwrap()
    };
    // Every build of the two sources has its row, and its pipeline unless
    // it names no configuration, as two do. The turned-off source's two
    // builds are not counted.
    assert_eq!(stored("sync.item_row").await, builds - 2);
    assert_eq!(stored("sync.item_pipeline").await, builds - 4);

    let mine = failed_builds(pool, &me(), &declared, "every row stored").await;
    for (what, i, wanted) in [
        ("the newest red of H, never green again", 55, true),
        ("a red of A that A's next green resolved", 0, false),
        ("a red whose re-run is still running", mirror.running, true),
        ("a red with only an older green", mirror.older, true),
        (
            "a red whose green is in another source",
            mirror.elsewhere,
            true,
        ),
        ("a red whose green is tombstoned", mirror.tombstoned, true),
        ("a red of a turned-off source", mirror.off, false),
        ("a red with no configuration", mirror.unconfigured, true),
        ("a red linked from me", mirror.linked, true),
        ("a red linked to me", mirror.linked + 1, true),
        ("a red only proposed to me", mirror.linked + 2, false),
    ] {
        assert_eq!(mine.contains(&mirror.ids[i]), wanted, "{what}: {mine:?}");
    }
    let theirs = failed_builds(pool, &[THEM.to_owned()], &declared, "somebody else's").await;
    assert_eq!(theirs.len(), 4, "the four builds they triggered");
    assert!(
        failed_builds(pool, &[], &declared, "nobody")
            .await
            .is_empty()
    );
    // Bound without the frame, a build is no run (#2706): the rule reads
    // none of them, whatever their stored rows say.
    let unframed = knobas_core::payload::KindPaths {
        frame: None,
        ..teamcity_build()
    };
    let unframed = declarations()
        .with("teamcity", vec![unframed.clone()])
        .with("teamcity2", vec![unframed]);
    assert!(
        failed_builds(pool, &me(), &unframed, "bound without the frame")
            .await
            .is_empty()
    );

    // Some builds' rows gone, as builds the fill has not reached.
    sqlx::query(
        "delete from sync.item_row where entity_id in (
           select entity_id from sync.item where kind = 'build' order by entity_id offset 3 limit 40)",
    )
    .execute(pool)
    .await
    .unwrap();
    assert_eq!(
        failed_builds(pool, &me(), &declared, "some rows gone").await,
        mine
    );
    sqlx::query("delete from sync.item_row")
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(failed_builds(pool, &me(), &declared, "no row").await, mine);
    knobas_core::item_row::fill(pool).await.unwrap();
    assert_eq!(stored("sync.item_row").await, builds - 2);
    assert_eq!(
        failed_builds(pool, &me(), &declared, "the rows filled again").await,
        mine
    );

    // One source's stored declaration names another pipeline: its builds'
    // stored pipelines are not the bound candidates', so they are walked,
    // and the other source's are still read.
    let mut moved = teamcity_build();
    moved.pipeline = vec![knobas_core::payload::PayloadPath::of(["status"])];
    declare(pool, "teamcity", &[moved]).await;
    let elsewhere: i64 = sqlx::query_scalar(
        "select count(*) from sync.item_pipeline where source_id = 'teamcity' and pkey = 'FAILURE'",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    assert!(
        elsewhere > 0,
        "the stored pipelines moved with the declaration"
    );
    assert_eq!(
        failed_builds(
            pool,
            &me(),
            &declared,
            "a pipeline stored under other candidates"
        )
        .await,
        mine
    );

    // And another state: the stored rows are under a key the read does not
    // bind, so every tone is walked.
    let mut restated = teamcity_build();
    restated.state.truncate(1);
    declare(pool, "teamcity", &[restated]).await;
    knobas_core::item_row::fill(pool).await.unwrap();
    assert_eq!(
        failed_builds(pool, &me(), &declared, "a state stored under another key").await,
        mine
    );

    // No declaration stored at all.
    sqlx::query("delete from sync.parent_declaration")
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(stored("sync.item_row").await, 0);
    assert_eq!(stored("sync.item_pipeline").await, 0);
    assert_eq!(
        failed_builds(pool, &me(), &declared, "nothing stored").await,
        mine
    );
}

/// **The stream, the shelf and the count are planned for their values every
/// time** (#785). Kept as one prepared statement, the stream and the snoozed
/// shelf shared it, and from its sixth execution PostgreSQL ran its generic
/// plan: on the probe's 22,000 items never analyzed the shelf read 70 ms
/// against 12 for the stream's custom plan. What is pinned is the mechanism,
/// the board's (#753): after eight reads of each on one connection, it holds
/// no prepared statement of the inbox's.
#[tokio::test]
async fn the_inbox_statements_are_never_kept_as_prepared_statements() {
    let pool = knobas_db::test_util::scratch_database("inbox")
        .await
        .pool(1)
        .await
        .expect("a one-connection pool");
    build(&pool, "build:1", "FAILURE", "A", Some(ME), days_ago(1)).await;
    for _ in 0..8 {
        for shelf in [Shelf::Stream, Shelf::Snoozed] {
            inbox::items(&pool, &me(), now(), shelf, &declarations())
                .await
                .unwrap();
        }
        inbox::count(&pool, &me(), now(), &declarations())
            .await
            .unwrap();
    }
    let kept: i64 = sqlx::query_scalar(
        "select count(*) from pg_prepared_statements where statement like '%candidate (category%'",
    )
    .persistent(false)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        kept, 0,
        "an inbox statement was kept, and goes generic on its sixth run"
    );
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

/// What the row says: the source, no entity, and which of the two failures it
/// is -- a rejected credential and a missing one ask for the same act but are
/// different sentences, as the sources view's two prompts are.
#[tokio::test]
async fn a_failed_sign_in_names_its_source_and_says_which_failure_it_is() {
    let pool = &scratch().await;
    source(pool, "teamcity", None, true).await;
    verdict(pool, "teamcity", "unauthorized").await;
    source(pool, "kuma", None, true).await;
    verdict(pool, "kuma", "missing_secret").await;

    let items = sign_ins(pool).await;
    let rejected = items
        .iter()
        .find(|i| i.source_id == "teamcity")
        .expect("teamcity");
    assert_eq!(rejected.category, Category::FailedSignIn);
    assert_eq!(rejected.entity_id, None);
    assert_eq!(rejected.kind, None);
    assert_eq!(rejected.title, "teamcity");
    assert_eq!(rejected.reason, "the teamcity sign-in was rejected");
    let absent = items.iter().find(|i| i.source_id == "kuma").expect("kuma");
    assert_eq!(absent.reason, "no credential is stored for kuma");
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

/// An item, not a nag: an episode that is still failing and was never answered
/// stays on the stream, and leaves it the moment the credential works, with no
/// answer from the reader -- the derived inbox's promise (#45, story 17).
#[tokio::test]
async fn a_failed_sign_in_leaves_when_the_sign_in_works_again() {
    let pool = &scratch().await;
    source(pool, "gitea", None, true).await;
    verdict(pool, "gitea", "missing_secret").await;
    assert_eq!(stream(pool).await.len(), 1);

    verdict(pool, "gitea", "ok").await;
    assert!(stream(pool).await.is_empty());
    assert_eq!(
        inbox::count(pool, &me(), now(), &declarations())
            .await
            .unwrap(),
        0
    );
}

/// What the adapter of `gitea` declares for a pull request, as
/// [`declarations`] binds it: what a test writes to
/// `sync.parent_declaration`, so the database stores the reviewers under the
/// candidates the reads bind.
fn gitea_kinds() -> Vec<knobas_core::payload::KindPaths> {
    use knobas_core::payload::{KindPaths, ListPath, PayloadPath};
    vec![KindPaths {
        kind: "pr".to_owned(),
        reviewers: vec![ListPath {
            at: PayloadPath::of(["requested_reviewers"]),
            entry: PayloadPath::of(["login"]),
        }],
        state: gitea_pr_state(),
        ..KindPaths::default()
    }]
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

/// A `forge` pull request: its reviewers are plain names under `asked`.
async fn forge_pull_request(pool: &PgPool, key: &str, asked: &[&str], phase: &str) -> String {
    item(
        pool,
        Mirrored {
            source: "forge",
            kind: "pr",
            key,
            author: Some(THEM),
            body: "",
            payload: serde_json::json!({ "asked": asked, "phase": phase }),
            updated: days_ago(1),
        },
    )
    .await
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

/// The review request rule against the walk it replaced, for `who`: the same
/// rows whole, in the same order. Returns the pull requests they name.
async fn review_requests(pool: &PgPool, who: &[String]) -> Vec<String> {
    let rule = inbox::planned_statements()
        .into_iter()
        .find(|(category, _)| *category == Category::ReviewRequest)
        .unwrap()
        .1;
    let read = rule_rows(pool, rule, who).await;
    let walked = rule_rows(pool, inbox::REVIEW_REQUEST_WALKED, who).await;
    assert_eq!(
        read, walked,
        "the rule and the walk over every pull request"
    );
    let mut ids: Vec<String> = read
        .iter()
        .map(|row| row["entity_id"].as_str().unwrap().to_owned())
        .collect();
    ids.sort();
    ids
}

/// **The pull requests that ask me are found through the names the database
/// stores** (`sync.item_reviewer`, migration `0080`), and they are the ones
/// the walk over every pull request's payload found: with the source's
/// declarations stored, with another source's never stored, after a pull
/// request is rewritten, and after the stored declarations change under the
/// read.
#[tokio::test]
async fn a_review_request_is_found_through_the_names_the_database_stores() {
    let pool = &scratch().await;
    declare(pool, "gitea", &gitea_kinds()).await;
    let asks = pull_request(pool, "acme/payouts#1", &[THEM, ME], "open").await;
    let twice = pull_request(pool, "acme/payouts#2", &[ME, ME], "open").await;
    let closed = pull_request(pool, "acme/payouts#3", &[ME], "closed").await;
    let others = pull_request(pool, "acme/payouts#4", &[THEM], "open").await;
    let nobody = pull_request(pool, "acme/payouts#5", &[], "open").await;
    let withdrawn = pull_request(pool, "acme/payouts#6", &[ME], "open").await;
    sqlx::query("update knobas.entity set deleted_at = now() where id = $1")
        .bind(&withdrawn)
        .execute(pool)
        .await
        .unwrap();
    // A source whose declarations the database never stored: walked.
    let walked = forge_pull_request(pool, "forge/app#1", &[ME], "active").await;
    forge_pull_request(pool, "forge/app#2", &[THEM], "active").await;
    forge_pull_request(pool, "forge/app#3", &[ME], "done").await;
    // A ticket shaped like a pull request that asks me: not a kind the rule
    // reads, and not one a stored declaration gives reviewers.
    item(
        pool,
        Mirrored {
            source: "gitea",
            kind: "ticket",
            key: "acme/payouts#7",
            author: Some(THEM),
            body: "",
            payload: serde_json::json!({
                "state": "open",
                "requested_reviewers": [{ "login": ME }],
            }),
            updated: days_ago(1),
        },
    )
    .await;

    let stored: Vec<(String, String)> =
        sqlx::query_as("select entity_id, reviewer from sync.item_reviewer order by 1, 2")
            .fetch_all(pool)
            .await
            .unwrap();
    let named = |id: &String, who: &str| (id.clone(), who.to_owned());
    assert_eq!(
        stored,
        [
            named(&asks, THEM),
            named(&asks, ME),
            named(&twice, ME),
            named(&closed, ME),
            named(&others, THEM),
            named(&withdrawn, ME),
        ],
        "a row a name a stored declaration reaches, none for {nobody} or the forge's"
    );

    let mut mine = vec![asks.clone(), twice.clone(), walked.clone()];
    mine.sort();
    assert_eq!(review_requests(pool, &me()).await, mine);
    assert_eq!(
        review_requests(pool, &[THEM.to_owned()]).await.len(),
        3,
        "the three that ask somebody else"
    );
    assert!(review_requests(pool, &[]).await.is_empty());
    assert!(
        review_requests(pool, &["nobody".to_owned()])
            .await
            .is_empty()
    );
    // Two names of one reader, both on one pull request: one request.
    assert_eq!(
        review_requests(pool, &[ME.to_owned(), THEM.to_owned()])
            .await
            .len(),
        5
    );

    // A pull request rewritten moves its names with it.
    sqlx::query("update sync.item set payload = $2 where entity_id = $1")
        .bind(&others)
        .bind(serde_json::json!({
            "state": "open",
            "requested_reviewers": [{ "login": ME }],
        }))
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("update sync.item set payload = $2 where entity_id = $1")
        .bind(&asks)
        .bind(serde_json::json!({ "state": "open", "requested_reviewers": [] }))
        .execute(pool)
        .await
        .unwrap();
    let mut mine = vec![others.clone(), twice.clone(), walked.clone()];
    mine.sort();
    assert_eq!(review_requests(pool, &me()).await, mine);

    // The forge's declarations arrive: its pull requests are stored and read
    // from the table, and answer as the walk did.
    declare(pool, "forge", &forge_kinds()).await;
    let forge_rows: i64 = sqlx::query_scalar(
        "select count(*) from sync.item_reviewer where entity_id like 'forge:%'",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(
        forge_rows, 3,
        "the forge's three pull requests, one name each"
    );
    assert_eq!(review_requests(pool, &me()).await, mine);

    // The stored declarations move away from the ones the read binds: the
    // names are stored under other candidates, so the read walks again.
    let mut moved = gitea_kinds();
    moved[0].reviewers[0].at = knobas_core::payload::PayloadPath::of(["assignees"]);
    declare(pool, "gitea", &moved).await;
    let under_bound: i64 = sqlx::query_scalar(
        "select count(*) from sync.item_reviewer where entity_id like 'gitea:%'",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(under_bound, 0, "no gitea payload has `assignees`");
    assert_eq!(review_requests(pool, &me()).await, mine);

    // No declaration stored at all, and a deleted pull request's names gone.
    sqlx::query("truncate sync.parent_declaration")
        .execute(pool)
        .await
        .unwrap();
    let left: i64 = sqlx::query_scalar("select count(*) from sync.item_reviewer")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(left, 0);
    assert_eq!(review_requests(pool, &me()).await, mine);
    declare(pool, "gitea", &gitea_kinds()).await;
    sqlx::query("delete from sync.item where entity_id = $1")
        .bind(&twice)
        .execute(pool)
        .await
        .unwrap();
    let left: i64 =
        sqlx::query_scalar("select count(*) from sync.item_reviewer where entity_id = $1")
            .bind(&twice)
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(left, 0);
    let mut mine = vec![others, walked];
    mine.sort();
    assert_eq!(review_requests(pool, &me()).await, mine);
}

/// `sync.resolve_item_reviewers` (migration `0080`) carries
/// [`knobas_core::declared_list!`]'s expansion: the names it stores are the
/// ones the walk reads, by the same expression.
#[tokio::test]
async fn the_stored_reviewers_are_read_by_the_walks_own_expression() {
    let pool = &scratch().await;
    let stored: String =
        sqlx::query_scalar("select pg_get_functiondef('sync.resolve_item_reviewers'::regproc)")
            .fetch_one(pool)
            .await
            .unwrap();
    let expansion = knobas_core::declared_list!("dd.decl", "reviewers");
    assert!(
        stored.contains(expansion),
        "sync.resolve_item_reviewers no longer carries declared_list!'s expansion; \
         a migration restates it:\n{expansion}"
    );
}
