//! `sync.item_search` (migration `0077`): a copy of each mirror row's search
//! vector and its weight-A half, in a narrow table the launcher matches and
//! ranks from.
//!
//! Two things are held here. The copy is the mirror's value after every kind
//! of write, and the launcher's statement answers with the hits it gave, in
//! the order it gave them, when it read `sync.item` alone
//! ([`corpus::LIVE_ITEM_UNSTORED`]), over a corpus written from the scale
//! seed's own words (`testenv/scale/common.py`).
//!
//! Since migration `0084` the copy also holds what the match stage reads of
//! a row beside its vector (its kind, source, date and the words it is named
//! by), and on a mirror whose every copy holds them the stage reads the
//! narrow table alone ([`corpus::LIVE_ITEM_FILLED`]): the columns held to the
//! mirror as the vector is, the stage to the one that joins the mirror
//! ([`LIVE_ITEM`]), and a search to the same answer while some copies are
//! not filled yet. The author is a seventh since `0122`, filled with a mark of
//! its own, since a null is also an item nobody is named on.
//!
//! The database is shared by this crate's tests, so each test reads the rows
//! of a source it made, except the one check that is true of every row at
//! every instant.

use knobas_search::corpus;

async fn pool() -> sqlx::PgPool {
    let pool = knobas_db::test_util::test_pool().await;
    knobas_db::migrate::run(&pool).await.unwrap();
    pool
}

pub(super) fn source(tag: &str) -> String {
    format!("{tag}-{}", &uuid::Uuid::new_v4().simple().to_string()[..10])
}

// -- the scale seed's vocabulary (`testenv/scale/common.py`) -----------------

const COMPONENTS: &[&str] = &[
    "payout scheduler",
    "ledger writer",
    "settlement batch",
    "refund service",
    "card gateway",
    "fraud scoring",
    "invoice renderer",
    "webhook relay",
    "auth proxy",
    "session store",
    "search indexer",
    "pricing engine",
    "checkout flow",
    "rate limiter",
    "billing cron",
    "SEPA connector",
    "FX quotes",
    "KYC checks",
    "deploy pipeline",
    "secrets rotation",
    "Postgres primary",
    "read replica",
    "Redis cache",
    "partner API",
    "dashboard widgets",
];
const VERBS: &[&str] = &[
    "Fix",
    "Add",
    "Remove",
    "Refactor",
    "Investigate",
    "Document",
    "Migrate",
    "Harden",
    "Retry",
    "Validate",
    "Paginate",
    "Cache",
    "Deprecate",
    "Reconcile",
];
const PROBLEMS: &[&str] = &[
    "times out under load",
    "double-counts partial refunds",
    "drops events after a restart",
    "ignores the retry budget",
    "returns 500 on empty input",
    "shows stale totals",
    "is missing an index",
    "rejects valid IBANs",
    "retries forever",
    "skips the last page",
];
const OBJECTS: &[&str] = &[
    "idempotency keys",
    "the retry queue",
    "structured logs",
    "the health endpoint",
    "the batch window",
    "a feature flag",
    "the migration script",
    "the runbook",
    "the backoff policy",
    "pagination tokens",
];
const WORDS: &str = "the a service request queue batch retry ledger payout customer partner window \
    latency error budget deploy rollback cache index query migration schema event \
    consumer producer timeout threshold alert dashboard metric trace span log \
    config flag release branch review test fixture staging production region \
    replica primary failover backlog incident postmortem owner team sprint \
    estimate scope risk dependency contract API endpoint payload response \
    validation edge case regression benchmark throughput capacity quota \
    is was will should must can may needs runs fails passes reads writes \
    sends drops keeps moves checks blocks waits retries handles returns \
    after before during when while because so but and or with without \
    every some most each one two three new old slow fast large small \
    manual automatic nightly hourly weekly critical minor known open closed";

/// A fixed sequence, so every run seeds the same corpus.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(self.0 >> 33).unwrap()
    }
    fn pick<'a>(&mut self, of: &[&'a str]) -> &'a str {
        of[self.next() % of.len()]
    }
    fn sentence(&mut self, words: &[&str]) -> String {
        let n = 6 + self.next() % 13;
        let mut out: Vec<&str> = (0..n).map(|_| self.pick(words)).collect();
        if self.next() % 5 < 2 {
            let at = self.next() % out.len();
            out.insert(at, self.pick(COMPONENTS));
        }
        out.join(" ") + "."
    }
}

/// What the scale seed's `summary` writes: a component and its problem, or
/// a verb and what it is done to.
fn title(rng: &mut Rng) -> String {
    if rng.next() % 10 < 3 {
        format!("{} {}", rng.pick(COMPONENTS), rng.pick(PROBLEMS))
    } else {
        format!(
            "{} {} in the {}",
            rng.pick(VERBS),
            rng.pick(OBJECTS),
            rng.pick(COMPONENTS)
        )
    }
}

/// The corpus: `tickets` tickets with a key, a third as many pull requests
/// under `owner/repo` titles' key cells, and a fifth as many pages, each
/// page's body long enough that its vector is stored out of line (over
/// 2 kB), as a real page's is. The source they were written under.
pub(super) async fn seed_scale_words(pool: &sqlx::PgPool, tickets: usize) -> String {
    let source = source("scalewords");
    let words: Vec<&str> = WORDS.split_whitespace().collect();
    let mut rng = Rng(0x5ca1e);
    let (mut ids, mut kinds, mut titles, mut bodies, mut payloads) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for n in 0..tickets {
        let project = ["PAY", "OPS", "WEB"][n % 3];
        ids.push(format!("{source}:{project}-{}", n + 1));
        kinds.push("ticket");
        titles.push(title(&mut rng));
        let sentences = 2 + rng.next() % 6;
        bodies.push(
            (0..sentences)
                .map(|_| rng.sentence(&words))
                .collect::<Vec<_>>()
                .join(" "),
        );
        payloads.push(serde_json::json!({}));
    }
    for n in 0..tickets / 3 {
        let repo = rng.pick(COMPONENTS).replace(' ', "-").to_lowercase();
        ids.push(format!("{source}:tidewater/{repo}#{}", n + 1));
        kinds.push("pr");
        titles.push(title(&mut rng));
        bodies.push(rng.sentence(&words));
        payloads.push(serde_json::json!({}));
    }
    for n in 0..tickets / 5 {
        ids.push(format!("{source}:page-{}", n + 1));
        kinds.push("page");
        titles.push(format!("{} runbook", rng.pick(COMPONENTS)));
        let sentences = 150 + rng.next() % 150;
        bodies.push(
            (0..sentences)
                .map(|_| rng.sentence(&words))
                .collect::<Vec<_>>()
                .join(" "),
        );
        payloads.push(serde_json::json!({}));
    }
    sqlx::query(
        "insert into knobas.entity (id, kind, title)
         select * from unnest($1::text[], $2::text[], $3::text[])",
    )
    .bind(&ids)
    .bind(&kinds)
    .bind(&titles)
    .execute(pool)
    .await
    .unwrap();
    // Times a few seconds apart and in runs of equal ones, so the order's
    // third key and its tie on the id are both exercised.
    sqlx::query(
        "insert into sync.item (entity_id, source_id, kind, title, body_text, payload, item_updated_at)
         select t.id, $6, t.kind, t.title, t.body, t.payload,
                timestamptz '2026-11-01 12:00+00' - make_interval(secs => ((t.n / 4) * 7)::int)
           from unnest($1::text[], $2::text[], $3::text[], $4::text[], $5::jsonb[])
                with ordinality as t(id, kind, title, body, payload, n)",
    )
    .bind(&ids)
    .bind(&kinds)
    .bind(&titles)
    .bind(&bodies)
    .bind(&payloads)
    .bind(&source)
    .execute(pool)
    .await
    .unwrap();
    source
}

/// How many mirror rows have no copy, or a copy that is not their vector
/// and its weight-A half, or whose six columns of migration `0084` are not
/// the mirror row's: of `source`, or of the whole mirror. A copy whose
/// `kind` is null holds none of the six yet (a row the fill has not
/// reached, which one test here makes on purpose) and is in step.
async fn out_of_step(pool: &sqlx::PgPool, source: Option<&str>) -> i64 {
    sqlx::query_scalar(
        "select count(*) from sync.item i
           left join sync.item_search s on s.entity_id = i.entity_id
          where ($1::text is null or i.source_id = $1)
            and (s.entity_id is null
                 or s.fts is distinct from i.fts
                 or s.fts_a is distinct from ts_filter(i.fts, '{a}')
                 or (s.kind is not null
                     and (s.kind, s.source_id, s.item_updated_at,
                          s.title_words, s.title_tail_words, s.key_words, s.author)
                         is distinct from
                         (i.kind, i.source_id, i.item_updated_at,
                          i.title_words, i.title_tail_words, i.key_words, i.author)))",
    )
    .bind(source)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// How many of `source`'s copies hold none of the six columns yet.
async fn unfilled(pool: &sqlx::PgPool, source: &str) -> i64 {
    sqlx::query_scalar(
        "select count(*) from sync.item_search s
          where s.entity_id like $1 || ':%' and s.kind is null",
    )
    .bind(source)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// The copy is the mirror's vector, and its six columns the mirror row's,
/// after every kind of write: an insert, a retitle, a new body, a payload
/// that leaves the vector alone, a stamp, a date that moves or goes with no
/// word changed, a kind that changes and a delete. A stamp rewrites no copy.
/// And at any instant no row of the whole mirror is out of step with its
/// copy, whatever the other tests of this file are writing.
#[tokio::test]
async fn the_copy_follows_the_mirror_under_every_write() {
    let pool = pool().await;
    let source = seed_scale_words(&pool, 60).await;
    assert_eq!(out_of_step(&pool, Some(&source)).await, 0, "inserted");
    let copies = |pool: sqlx::PgPool, source: String| async move {
        sqlx::query_scalar::<_, i64>(
            "select count(*) from sync.item_search s where s.entity_id like $1 || ':%'",
        )
        .bind(source)
        .fetch_one(&pool)
        .await
        .unwrap()
    };
    let rows = copies(pool.clone(), source.clone()).await;
    assert_eq!(rows, 60 + 20 + 12);

    for (what, statement) in [
        (
            "retitled",
            "update sync.item set title = title || ' zzrenamed' where source_id = $1 and kind = 'ticket'",
        ),
        (
            "a new body",
            "update sync.item set body_text = 'zzbody ' || body_text where source_id = $1 and kind = 'page'",
        ),
        (
            "a payload that changes no word",
            "update sync.item set payload = '{\"n\": 1}' where source_id = $1",
        ),
        (
            "stamped",
            "update sync.item set synced_at = now() + interval '1 second' where source_id = $1",
        ),
        // The six columns beside the vector (migration `0084`): a date that
        // moves with no word changed, one that goes, a kind that changes.
        (
            "a date that moved",
            "update sync.item set item_updated_at = item_updated_at + interval '3 hours' where source_id = $1 and kind = 'ticket'",
        ),
        (
            "a date that went",
            "update sync.item set item_updated_at = null where source_id = $1 and kind = 'page'",
        ),
        // The author alone (`0122`): an item written before its person was
        // known is given one, it moves to another, and goes again.
        (
            "an author where there was none",
            "update sync.item set author = 'mara' where source_id = $1 and kind <> 'page'",
        ),
        (
            "another author",
            "update sync.item set author = 'jonas' where source_id = $1 and kind = 'ticket'",
        ),
        (
            "an author with a new title",
            "update sync.item set author = 'priya', title = title || ' zzagain' where source_id = $1 and kind = 'pr'",
        ),
        (
            "an author that went",
            "update sync.item set author = null where source_id = $1 and kind = 'pr'",
        ),
        (
            "another kind",
            "update sync.item set kind = 'pull_request' where source_id = $1 and kind = 'pr'",
        ),
    ] {
        sqlx::query(statement)
            .bind(&source)
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(out_of_step(&pool, Some(&source)).await, 0, "{what}");
        assert_eq!(unfilled(&pool, &source).await, 0, "{what}");
    }
    // The date reached the copy, and a stamp writes no copy at all: the same
    // row versions before it and after.
    let moved: i64 = sqlx::query_scalar(
        "select count(*) from sync.item_search s join sync.item i on i.entity_id = s.entity_id
          where i.source_id = $1 and i.kind = 'ticket'
            and s.item_updated_at > timestamptz '2026-11-01 14:00+00'",
    )
    .bind(&source)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(moved, 60);
    let jonas: i64 = sqlx::query_scalar(
        "select count(*) from sync.item_search where entity_id like $1 || ':%' and author = 'jonas'",
    )
    .bind(&source)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(jonas, 60);
    let versions = |pool: sqlx::PgPool, source: String| async move {
        sqlx::query_scalar::<_, Vec<String>>(
            "select array_agg(s.ctid::text || ' ' || s.xmin::text order by s.entity_id)
               from sync.item_search s where s.entity_id like $1 || ':%'",
        )
        .bind(source)
        .fetch_one(&pool)
        .await
        .unwrap()
    };
    let before = versions(pool.clone(), source.clone()).await;
    sqlx::query(
        "update sync.item set synced_at = now() + interval '2 seconds' where source_id = $1",
    )
    .bind(&source)
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(
        versions(pool.clone(), source.clone()).await,
        before,
        "a stamp rewrites no search copy"
    );
    // The retitle reached the weight-A half, and only the tickets'.
    let renamed: i64 = sqlx::query_scalar(
        "select count(*) from sync.item_search s
          where s.entity_id like $1 || ':%' and s.fts_a @@ to_tsquery('english', 'zzrenamed')",
    )
    .bind(&source)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(renamed, 60);

    sqlx::query("delete from sync.item where source_id = $1 and kind = 'pull_request'")
        .bind(&source)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(copies(pool.clone(), source.clone()).await, rows - 20);
    assert_eq!(out_of_step(&pool, None).await, 0, "the whole mirror");
}

/// The app's fill (`knobas_core::item_search::fill`, run behind bring-up):
/// every copy written before `0084` filled, a batch at a time, the table
/// vacuumed, and a second run finds nothing to do. On a database of its own:
/// it fills every row there is, and the test above keeps some unfilled.
#[tokio::test]
async fn the_fill_fills_every_copy_once() {
    let pool = knobas_db::test_util::scratch_database("item_search_fill")
        .await
        .pool(4)
        .await
        .expect("a pool on the scratch database");
    let source = seed_scale_words(&pool, 450).await;
    let rows: i64 = sqlx::query_scalar("select count(*) from sync.item_search")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, 450 + 150 + 90);
    assert_eq!(
        knobas_core::item_search::fill(&pool).await.unwrap(),
        0,
        "the triggers filled every copy: nothing to do"
    );
    sqlx::query(
        "update sync.item_search
            set kind = null, source_id = null, item_updated_at = null,
                title_words = null, title_tail_words = null, key_words = null",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(unfilled(&pool, &source).await, rows);
    assert!(
        !corpus::mirror(&pool).await.unwrap().relation_is_narrowed(),
        "unfilled: the mirror is read joined"
    );
    let batches = knobas_core::item_search::fill(&pool).await.unwrap();
    assert_eq!(
        i64::from(batches),
        (rows + i64::from(knobas_core::item_search::BATCH) - 1)
            / i64::from(knobas_core::item_search::BATCH),
        "every copy, a batch at a time"
    );
    assert_eq!(unfilled(&pool, &source).await, 0);
    assert_eq!(out_of_step(&pool, None).await, 0);
    assert!(corpus::mirror(&pool).await.unwrap().relation_is_narrowed());
    assert_eq!(knobas_core::item_search::fill(&pool).await.unwrap(), 0);
}

/// What `raw` answers over `source`: each kind's total, and its rows with their
/// ranks in order. Asked at a bound fewer items than Mara wrote below, so her
/// searches are the copy's to answer ([`corpus::written`]), and more than hold
/// any of the words with her, so each is ranked whole before the fill and after.
async fn answered(pool: &sqlx::PgPool, source: &str, raw: &str) -> String {
    let searcher = knobas_search::Searcher::new(pool.clone()).bounded_at(200, 500);
    super::one_letter::said(
        &searcher
            .search(super::one_letter::query(source, raw, false))
            .await
            .unwrap(),
    )
}

/// What an author is asked with below: a word many of the rows hold, one few
/// do, two, a kind beside it, a word's first characters, and no word at all.
const BY_MARA: &[&str] = &[
    "by:mara payout",
    "by:mara iban",
    "by:mara retry queue",
    "by:mara #t ledger",
    "by:mara pa",
    "by:mara p",
    "by:mara",
    "by:nobody payout",
    // Beside a filter of another kind, the mirror's own row's or a key's.
    "by:mara name:*payout* payout",
    "by:mara status:open payout",
    "by:mara -status:open payout",
    "by:mara under:nothing payout",
    "by:mara reach:PAY-1 payout",
];

/// Every third row is Mara's, every third Jonas's, and the last third nobody's.
async fn give_authors(pool: &sqlx::PgPool, source: &str) {
    sqlx::query(
        "update sync.item i set author = case n.n % 3 when 0 then 'mara' when 1 then 'jonas' end
           from (select entity_id, row_number() over (order by entity_id) as n
                   from sync.item where source_id = $1) n
          where i.entity_id = n.entity_id",
    )
    .bind(source)
    .execute(pool)
    .await
    .unwrap();
}

/// **A database at the migration before `0122` starts under this build, and an
/// author's searches answer the same before the fill and after it.** The
/// migration writes no row of the copy. The fill gives each copy its author a
/// batch at a time behind the app, steps past an item a sync holds, goes on
/// where it was cut off, and has nothing to do once the mark is set.
#[tokio::test]
async fn an_older_mirror_is_given_its_authors_behind_the_app() {
    let pool = knobas_db::test_util::scratch_database("item_search_author")
        .await
        .pool(4)
        .await
        .expect("a pool on the scratch database");
    let stored = corpus::stored(&pool).await.unwrap();
    assert!(
        stored.authors && stored.whole(),
        "a mirror that holds nothing at the migration is whole at once"
    );

    // An install that predates `0122`: everything the migrations made taken
    // away, then the ones before it run again, and a mirror written under them.
    for statement in [
        "drop schema knobas cascade",
        "drop schema sync cascade",
        "drop extension if exists pg_trgm cascade",
        "delete from public._sqlx_migrations",
    ] {
        sqlx::query(sqlx::AssertSqlSafe(statement))
            .execute(&pool)
            .await
            .unwrap();
    }
    let mut before = sqlx::migrate!("../knobas-db/migrations");
    before.migrations = before
        .migrations
        .iter()
        .filter(|migration| migration.version < 122)
        .cloned()
        .collect::<Vec<_>>()
        .into();
    knobas_db::migrate::run_with(&before, &pool).await.unwrap();
    let mirrored = seed_scale_words(&pool, 450).await;
    give_authors(&pool, &mirrored).await;
    let rows: i64 = sqlx::query_scalar("select count(*) from sync.item_search")
        .fetch_one(&pool)
        .await
        .unwrap();
    let versions = async || -> Vec<String> {
        sqlx::query_scalar(
            "select ctid::text || ' ' || xmin::text from sync.item_search order by entity_id",
        )
        .fetch_all(&pool)
        .await
        .unwrap()
    };
    assert_eq!(
        corpus::written(&pool, &["mara".to_owned()], 200)
            .await
            .unwrap(),
        corpus::Written::Many,
        "her searches are not read from her own items"
    );
    let before = versions().await;
    knobas_db::migrate::run(&pool)
        .await
        .expect("a database at the migration before 0122 starts");
    assert_eq!(versions().await, before, "the migration writes no copy");

    let stored = corpus::stored(&pool).await.unwrap();
    assert!(!stored.authors, "not whole until the fill has passed");
    assert!(stored.whole(), "the plain word does not wait for it");
    let mut whole = Vec::new();
    for raw in BY_MARA {
        whole.push(answered(&pool, &mirrored, raw).await);
    }
    assert!(whole[0].contains(&mirrored), "{}", whole[0]);

    // One batch while a sync holds an item it wrote: that one is stepped past.
    let held: String = sqlx::query_scalar(
        "select entity_id from sync.item where author = 'mara' order by entity_id limit 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let mut sync = pool.begin().await.unwrap();
    sqlx::query("select 1 from sync.item where entity_id = $1 for update")
        .bind(&held)
        .execute(&mut *sync)
        .await
        .unwrap();
    let (last, skipped): (Option<String>, i32) =
        sqlx::query_as("select last, skipped from sync.fill_item_search_author_beside('', 100)")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(last.is_some());
    assert_eq!(skipped, 1);
    let of_held: Option<String> =
        sqlx::query_scalar("select author from sync.item_search where entity_id = $1")
            .bind(&held)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        of_held, None,
        "the one a sync holds is left to another pass"
    );
    sync.rollback().await.unwrap();
    // Cut off there: what is done stays, and no search takes it for whole.
    let done: i64 =
        sqlx::query_scalar("select count(*) from sync.item_search where author is not null")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(done > 0 && done < rows, "{done}");
    assert!(!corpus::stored(&pool).await.unwrap().authors);

    let batches = knobas_core::item_search::fill(&pool).await.unwrap();
    assert!(batches > 0);
    assert_eq!(out_of_step(&pool, None).await, 0);
    assert!(corpus::stored(&pool).await.unwrap().authors);
    for (raw, expected) in BY_MARA.iter().zip(&whole) {
        assert_eq!(&answered(&pool, &mirrored, raw).await, expected, "{raw}");
    }
    assert_eq!(knobas_core::item_search::fill(&pool).await.unwrap(), 0);

    // What is purged leaves no copy, and what is mirrored again is whole.
    sqlx::query("delete from sync.item where source_id = $1")
        .bind(&mirrored)
        .execute(&pool)
        .await
        .unwrap();
    let left: i64 = sqlx::query_scalar("select count(*) from sync.item_search")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(left, 0);
    let again = seed_scale_words(&pool, 60).await;
    give_authors(&pool, &again).await;
    assert_eq!(out_of_step(&pool, None).await, 0);
    assert!(
        corpus::stored(&pool).await.unwrap().authors,
        "whole stays whole"
    );
}
