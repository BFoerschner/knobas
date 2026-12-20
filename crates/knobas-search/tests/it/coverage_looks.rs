//! What the author coverage of a search reads (#3115), in shared buffers and
//! never in time: a source that names nobody, one that names somebody only in
//! old rows, several of both, and one whose named items are all withdrawn.
//!
//! The answers are `tests/coverage.rs`'s. Nothing there can see what they
//! cost, because a source read whole gives the same verdict.
//!
//! The bounds are Fable's of 2026-12-19, for 302,000 items. The fixture is
//! smaller, and a read that grows with the source passes them long before its
//! end: 4,000 items read whole are some 800 buffers without their entities.
//! Each test has a scratch database, since a plan is the whole database's.

use knobas_search::Vouchers;
use knobas_search::testing::{self, PlanCache};
use sqlx::PgPool;

/// What the looks at one source may touch, however many items it holds.
const ONE_SOURCE: i64 = 150;

/// What one kind's 64 withdrawn named rows may add to it.
const WITHDRAWN_KIND: i64 = 500;

/// What asking for the item a source is vouched for by may add to the looks (#3118):
/// twice the most it was measured at, which is 20 at 40,000 items and 18 at 4,000
/// (<https://github.com/BFoerschner/knobas/actions/runs/50615268106>). Half of those
/// are the plan's own, where the tables have statistics.
const VOUCHED: i64 = 40;

/// An Orchestra's kinds by how many of a thousand items are of them
/// (`testing::seed_orchestra`).
const KINDS: &str = "case when g % 1000 < 410 then 'message' when g % 1000 < 780 then 'process' \
                     when g % 1000 < 995 then 'trace' when g % 1000 < 997 then 'channel' \
                     when g % 1000 = 997 then 'scenario' when g % 1000 = 998 then 'timer' \
                     else 'health_check' end";

async fn pool(label: &str) -> PgPool {
    let pool = knobas_db::test_util::scratch_database(label)
        .await
        // One connection, so [`touched`] can have it tell what it did.
        .pool(1)
        .await
        .expect("a pool on the scratch database");
    // No autovacuum: each test says itself what its tables have been through.
    knobas_db::plan_shape::never_analyzed(&pool).await;
    pool
}

/// `items` of `source`, one a second back from a fixed instant, shaped like an
/// Orchestra's; the oldest `named` of them carry an author.
async fn seed(pool: &PgPool, source: &str, items: i64, named: i64) {
    sqlx::query(
        "insert into knobas.source_config (id, kind, display_name, base_url, auth_kind)
         values ($1, 'orchestra', $1, 'http://x', 'Pat')",
    )
    .bind(source)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "insert into knobas.entity (id, kind, title)
         select $1 || ':' || g, {KINDS}, '' from generate_series(1, $2::bigint) g"
    )))
    .bind(source)
    .bind(items)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "insert into sync.item (entity_id, source_id, kind, title, body_text, author,
                                item_updated_at, synced_at, payload)
         select $1 || ':' || g, $1, {KINDS}, 'Item ' || g, '',
                case when g > $2 - $3 then 'mara.lindqvist' end,
                timestamptz '2026-12-01 00:00:00+00' - make_interval(secs => g::int),
                timestamptz '2026-12-01 00:00:00+00', '{{}}'::jsonb
           from generate_series(1, $2::bigint) g"
    )))
    .bind(source)
    .bind(items)
    .bind(named)
    .execute(pool)
    .await
    .unwrap();
}

/// One connection to `pool`'s database that plans as `mode` says, so what it
/// touched is what was asked through it. No worker starts for it: a worker
/// counts its buffers under its own process.
async fn one_connection(pool: &PgPool, mode: &str) -> PgPool {
    sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .connect_with(
            (*pool.connect_options())
                .clone()
                .options([("max_parallel_workers", "0"), ("plan_cache_mode", mode)]),
        )
        .await
        .unwrap()
}

/// How many blocks of the mirror's tables and their indexes have been touched so
/// far, found in the cache or read from disk.
///
/// Not the catalog's: a connection whose caches the server threw away, as it does to
/// one that fell behind on what other databases' tests create and drop, reads the
/// catalog again, some 200 blocks that no look asked for. What such a connection's
/// next plans read again of the mirror's indexes, the first page of each, is still
/// counted, and the bounds have room for it: 12 blocks, measured on #3118. The counts
/// are the whole database's, which here is `pool`'s one connection and `one`'s, with
/// autovacuum off.
async fn touched(pool: &PgPool, one: &PgPool) -> i64 {
    // A connection tells what it counted at most once a second, and up to ten
    // seconds late, unless it is made to.
    for connection in [pool, one] {
        sqlx::query("select pg_stat_force_next_flush()")
            .execute(connection)
            .await
            .unwrap();
    }
    sqlx::query_scalar(
        "select sum(heap_blks_hit + heap_blks_read
                    + coalesce(idx_blks_hit + idx_blks_read, 0)
                    + coalesce(toast_blks_hit + toast_blks_read, 0)
                    + coalesce(tidx_blks_hit + tidx_blks_read, 0))::bigint
           from pg_statio_user_tables",
    )
    .fetch_one(one)
    .await
    .unwrap()
}

fn owned(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

/// What the looks at `sources` touch for a query with these kinds, by author or
/// by `under:` alone, once warm, and the sources they leave to be read whole.
async fn reads(
    pool: &PgPool,
    one: &PgPool,
    sources: &[&str],
    kinds: &[&str],
    by_author: bool,
    vouchers: &Vouchers,
) -> (i64, Vec<String>) {
    let (ids, kinds, hidden) = (owned(sources), owned(kinds), owned(&["commit"]));
    testing::left_for_the_grouped_read(one, &ids, &kinds, &hidden, by_author, vouchers)
        .await
        .unwrap();
    let before = touched(pool, one).await;
    let left = testing::left_for_the_grouped_read(one, &ids, &kinds, &hidden, by_author, vouchers)
        .await
        .unwrap();
    (touched(pool, one).await - before, left)
}

/// The sources, each with how many of its kinds hold withdrawn named rows, and
/// the kind scope: what [`held`] asks in every state the planner can be in.
type Case = (&'static [&'static str], &'static [&'static str], i64);

/// What the tables have been through when a case is asked, one after the other.
/// A sync stamps `synced_at` on every item it sees, so a mirror is seldom as a
/// vacuum left it: the stamp takes the pages off the visibility map, an index
/// read goes to the table for each entry, and the next analyze tells the planner
/// so. A count in #3110 that stopped at its limit on a vacuumed table read all of
/// a stamped one, because the plan had changed. A mirror's first searches come
/// before any vacuum at all.
const STATES: [(&str, &str); 5] = [
    ("as the writes left them, never vacuumed", "select 1"),
    (
        "vacuumed, no statistics",
        "vacuum sync.item, knobas.entity, knobas.source_config",
    ),
    (
        "vacuumed and analyzed",
        "vacuum (analyze) sync.item, knobas.entity, knobas.source_config",
    ),
    (
        "stamped by a sync",
        "update sync.item set synced_at = synced_at + interval '1 minute'",
    ),
    (
        "stamped, then only analyzed",
        "analyze sync.item, knobas.entity, knobas.source_config",
    ),
];

/// Hold every case to its bound, with none left to be read whole, in each of
/// [`STATES`], with custom plans and generic ones. #2500 is the other reason: a
/// probe that held without statistics became a scan of the table with them.
async fn held(pool: &PgPool, cases: &[Case]) {
    held_by(pool, cases, &Vouchers::default()).await;
}

/// What the looks at `sources` touch with the items `vouchers` holds, what asking for
/// those items adds, and the sources left to be read whole.
async fn vouched_once(
    pool: &PgPool,
    one: &PgPool,
    sources: &[&str],
    kinds: &[&str],
    by_author: bool,
    vouchers: &Vouchers,
) -> (i64, i64, Vec<String>) {
    let (with, left) = reads(pool, one, sources, kinds, by_author, vouchers).await;
    let none = Vouchers::default();
    let (without, _) = reads(pool, one, sources, kinds, by_author, &none).await;
    (with, with - without, left)
}

/// [`vouched_once`] three times: the most that was touched, and each difference, of
/// which [`middle`] is the one to hold to a bound.
///
/// **One difference alone says nothing sure**, because its two readings may find the
/// tables in two states. A withdrawn item is in its table twice, and a look visits both
/// copies until a read has marked the old one's index entry as dead. No read may, while
/// a transaction that has written and is older than the withdrawal stands, in whatever
/// database of the server. Where it ends between the two readings, the first has 64
/// blocks more, one for each item the look meets (#3118,
/// <https://github.com/BFoerschner/knobas/actions/runs/50629062495>). It ends once, so it
/// moves one of three differences.
async fn vouched(
    pool: &PgPool,
    one: &PgPool,
    sources: &[&str],
    kinds: &[&str],
    by_author: bool,
    vouchers: &Vouchers,
) -> (i64, [i64; 3], Vec<String>) {
    let (mut most, mut added, mut open) = (0, [0; 3], Vec::new());
    for added in &mut added {
        let (with, adds, left) = vouched_once(pool, one, sources, kinds, by_author, vouchers).await;
        (most, *added) = (most.max(with), adds);
        open.extend(left);
    }
    (most, added, open)
}

/// The middle one of three.
fn middle(mut of: [i64; 3]) -> i64 {
    of.sort_unstable();
    of[1]
}

/// [`held`], with the live items `vouchers` remembers. What asking for them adds to the
/// looks is held to [`VOUCHED`] by itself, so that no slack of the looks hides it.
async fn held_by(pool: &PgPool, cases: &[Case], vouchers: &Vouchers) {
    let mut over = Vec::new();
    for (state, sql) in STATES {
        sqlx::query(sql).execute(pool).await.unwrap();
        for (mode, cache) in [
            ("force_custom_plan", PlanCache::Custom),
            ("force_generic_plan", PlanCache::Generic),
        ] {
            let one = one_connection(pool, mode).await;
            for (sources, kinds, withdrawn) in cases {
                let kept: Vec<String> = sources.iter().flat_map(|s| vouchers.held(s)).collect();
                let most = ONE_SOURCE * i64::try_from(sources.len()).unwrap()
                    + WITHDRAWN_KIND * withdrawn
                    + if kept.is_empty() { 0 } else { VOUCHED };
                for by_author in [true, false] {
                    let (buffers, added, left) = if kept.is_empty() {
                        let (buffers, left) =
                            reads(pool, &one, sources, kinds, by_author, vouchers).await;
                        (buffers, [0; 3], left)
                    } else {
                        vouched(pool, &one, sources, kinds, by_author, vouchers).await
                    };
                    let line = format!(
                        "{sources:?} kinds {kinds:?}, by author {by_author}, {state}, {mode}: \
                         {buffers} buffers of {most}, {added:?} for what vouches, left to \
                         read whole {left:?}"
                    );
                    println!("{line}");
                    if buffers > most || middle(added) > VOUCHED || !left.is_empty() {
                        over.push(line);
                        let (ids, kinds, hidden) =
                            (owned(sources), owned(kinds), owned(&["commit"]));
                        let plans =
                            testing::coverage_look_plans(&one, &ids, &kinds, &hidden, &kept, cache);
                        for plan in plans.await.unwrap() {
                            println!("{plan}");
                        }
                    }
                }
            }
        }
    }
    assert!(over.is_empty(), "{}", over.join("\n"));
}

/// A source that names nobody, one that names somebody only in its oldest rows
/// and one that always does are settled by a look, alone and side by side; and so
/// is a kind a source doesn't hold, which puts it out of the corpus.
#[tokio::test]
async fn a_source_that_names_nobody_is_settled_without_reading_it() {
    let pool = pool("coverage-nobody").await;
    for (source, named) in [
        ("nobody-a", 0),
        ("nobody-b", 0),
        ("old-a", 10),
        ("old-b", 10),
        ("named", 4_000),
    ] {
        seed(&pool, source, 4_000, named).await;
    }
    held(
        &pool,
        &[
            (&["nobody-a"], &[], 0),
            (&["old-a"], &[], 0),
            (&["named"], &[], 0),
            (&["named"], &["process"], 0),
            (&["nobody-a", "nobody-b", "old-a", "old-b"], &[], 0),
            (&["nobody-a"], &["ticket"], 0),
            (&["nobody-a"], &["process"], 0),
        ],
    )
    .await;
}

/// A source with many named items has left the mirror, and the index of the named
/// keeps the size it had, with the ten entries of another source in it. The looks
/// still ask it, and not another index with the author as a filter, which reads all
/// of a source that names nobody.
#[tokio::test]
async fn an_index_a_purge_left_nearly_empty_is_still_asked() {
    let pool = pool("coverage-purged").await;
    seed(&pool, "purged", 20_000, 20_000).await;
    seed(&pool, "nobody", 4_000, 0).await;
    seed(&pool, "old", 4_000, 10).await;
    sqlx::query("delete from sync.item where source_id = 'purged'")
        .execute(&pool)
        .await
        .unwrap();
    held(
        &pool,
        &[
            (&["nobody"], &[], 0),
            (&["old"], &[], 0),
            (&["nobody"], &["process"], 0),
        ],
    )
    .await;
}

/// Withdraw the named items of `source`, as a sweep does: the mirror keeps the
/// rows.
async fn withdraw_the_named(pool: &PgPool, source: &str) {
    sqlx::query(
        "update knobas.entity e set deleted_at = timestamptz '2026-12-02 00:00:00+00'
           from sync.item i
          where i.entity_id = e.id and i.source_id = $1 and i.author is not null",
    )
    .bind(source)
    .execute(pool)
    .await
    .unwrap();
}

/// A source whose every named item is withdrawn is proved to name nobody by
/// reading those items, up to 64 of a kind. With more of them the look can't
/// tell, and says so: the source is read whole, as it was before.
#[tokio::test]
async fn withdrawn_named_items_are_looked_at_up_to_a_bound() {
    let pool = pool("coverage-withdrawn").await;
    // The oldest hundred: 94 traces, and one or two of each other kind.
    seed(&pool, "past", 4_000, 100).await;
    // The oldest sixty: 54 traces, and one or two of each other kind.
    seed(&pool, "within", 4_000, 60).await;
    withdraw_the_named(&pool, "past").await;
    withdraw_the_named(&pool, "within").await;
    held(&pool, &[(&["within"], &[], 1)]).await;

    let one = one_connection(&pool, "auto").await;
    let (_, left) = reads(
        &pool,
        &one,
        &["past", "within"],
        &[],
        true,
        &Vouchers::default(),
    )
    .await;
    assert_eq!(left, ["past"], "a look that stopped short is no proof");
}

/// Withdraw the newest hundred processes of `source`, the named of them alone or
/// all, and answer a live one behind them.
async fn withdraw_the_newest_processes(pool: &PgPool, source: &str, named: bool) -> String {
    const OF_THE_SOURCE: &str = "from sync.item i
          where i.source_id = $1 and i.kind = 'process' and (i.author is not null or not $2)
          order by i.item_updated_at desc";
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "update knobas.entity set deleted_at = timestamptz '2026-12-02 00:00:00+00'
          where id in (select i.entity_id {OF_THE_SOURCE} limit 100)"
    )))
    .bind(source)
    .bind(named)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "select i.entity_id {OF_THE_SOURCE} limit 1 offset 100"
    )))
    .bind(source)
    .bind(named)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// **A source read whole once is settled by the live item that read met**
/// (#3118), however many withdrawn ones a look meets before it: one whose newest
/// named processes are withdrawn under live ones that name nobody, and one that
/// names nobody whose newest processes are all withdrawn. By `under:` alone the first is
/// settled by its live ones, and asks for nothing more.
///
/// The sources are large, because what it must not do is walk an index over one of them,
/// or over its items of a kind: that was 27 buffers for a source of 4,000 and 200 for one
/// of 40,000, planned for the values at hand.
#[tokio::test]
async fn a_live_item_behind_the_withdrawn_spares_the_source_the_next_read() {
    let pool = pool("coverage-vouched").await;
    seed(&pool, "named", 20_000, 10_000).await;
    seed(&pool, "nobody", 20_000, 0).await;
    let named = withdraw_the_newest_processes(&pool, "named", true).await;
    let nobody = withdraw_the_newest_processes(&pool, "nobody", false).await;
    let vouchers = Vouchers::default();
    let one = one_connection(&pool, "auto").await;
    for source in ["named", "nobody"] {
        let (_, left) = reads(&pool, &one, &[source], &["process"], true, &vouchers).await;
        assert_eq!(left, [source], "nothing is kept yet");
    }
    vouchers.keep("named", named);
    vouchers.keep("nobody", nobody);
    held_by(
        &pool,
        &[
            (&["named"], &["process"], 1),
            (&["nobody"], &["process"], 1),
        ],
        &vouchers,
    )
    .await;
}

/// **What the item costs is told apart from what a withdrawal leaves behind**
/// ([`vouched`]). A transaction in another database, older than the withdrawal, ends
/// between the first two readings, and their difference alone is 74, over the bound.
/// Where another test's transaction is older still, the first difference is like the
/// others, and this shows nothing.
#[tokio::test]
async fn an_older_transaction_s_end_is_not_taken_for_what_vouches() {
    let elsewhere = pool("coverage-elsewhere").await;
    let pool = pool("coverage-older").await;
    seed(&pool, "named", 4_000, 2_000).await;
    let an_id = "select pg_current_xact_id()::text::bigint";
    let mut older = elsewhere.begin().await.unwrap();
    // With an id, as one that has written: without it, a transaction in another
    // database keeps no old copy from being marked.
    let _: i64 = sqlx::query_scalar(an_id)
        .fetch_one(&mut *older)
        .await
        .unwrap();
    let vouchers = Vouchers::default();
    let live = withdraw_the_newest_processes(&pool, "named", true).await;
    vouchers.keep("named", live);
    let after_it: i64 = sqlx::query_scalar(an_id).fetch_one(&pool).await.unwrap();

    let one = one_connection(&pool, "force_custom_plan").await;
    let (sources, kinds) = (["named"], ["process"]);
    let (with, _) = reads(&pool, &one, &sources, &kinds, true, &vouchers).await;
    older.commit().await.unwrap();
    let oldest: i64 =
        sqlx::query_scalar("select pg_snapshot_xmin(pg_current_snapshot())::text::bigint")
            .fetch_one(&pool)
            .await
            .unwrap();
    let (without, _) = reads(&pool, &one, &sources, &kinds, true, &Vouchers::default()).await;
    let mut added = [with - without, 0, 0];
    for added in &mut added[1..] {
        (_, *added, _) = vouched_once(&pool, &one, &sources, &kinds, true, &vouchers).await;
    }
    println!(
        "an older transaction ended after the first reading, the last one: {}, {added:?} for \
         what vouches",
        oldest > after_it
    );
    if oldest > after_it {
        assert!(added[0] > VOUCHED, "its end shows: {added:?}");
    }
    assert!(middle(added) <= VOUCHED, "{added:?}");
}

/// Blocks of `item_named_idx` that running `sql` touches for its own sake.
///
/// Counted by the connection that runs it, inside its transaction, so no other
/// connection is in it. And less what it reads of `item_witness_idx`
/// ([`with_a_witness`]): a plan over the table reads the first page of each of
/// its indexes, once, and once more whenever the server has thrown the
/// connection's caches away. The once is done before the count begins.
async fn index_blocks(pool: &PgPool, sql: &'static str) -> i64 {
    let one = one_connection(pool, "auto").await;
    let mut tx = one.begin().await.unwrap();
    let read = "select pg_stat_get_xact_blocks_fetched('sync.item_named_idx'::regclass)
                     - pg_stat_get_xact_blocks_fetched('sync.item_witness_idx'::regclass)";
    sqlx::query("explain select from sync.item")
        .execute(&mut *tx)
        .await
        .unwrap();
    let before: i64 = sqlx::query_scalar(read).fetch_one(&mut *tx).await.unwrap();
    sqlx::query(sql).execute(&mut *tx).await.unwrap();
    // What would wait for the commit is part of it.
    sqlx::query("set constraints all immediate")
        .execute(&mut *tx)
        .await
        .unwrap();
    let after: i64 = sqlx::query_scalar(read).fetch_one(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
    after - before
}

/// An index of `sync.item` that holds one row, which no statement here writes:
/// all that is ever read of it is what planning reads of any index. Made after
/// `item_named_idx`, so a plan opens it second: caches thrown away between the
/// two make it read this one again at once and the other only at the next plan, so
/// the difference is never too large for it. (Thrown away twice, just before the
/// first is opened and again before the second, it could be, by one block.)
async fn with_a_witness(pool: &PgPool) {
    sqlx::query(
        "create index item_witness_idx on sync.item (source_id) where entity_id = 'nobody:2000'",
    )
    .execute(pool)
    .await
    .unwrap();
}

/// What the index costs a sync: nothing for an item that names nobody and for
/// one that did not change, and at most four blocks for a named one.
#[tokio::test]
async fn an_item_that_names_nobody_costs_the_index_of_the_named_nothing() {
    let pool = pool("coverage-writes").await;
    seed(&pool, "nobody", 2_000, 0).await;
    seed(&pool, "named", 2_000, 2_000).await;
    with_a_witness(&pool).await;
    sqlx::query("vacuum (analyze) sync.item")
        .execute(&pool)
        .await
        .unwrap();
    let mut over = Vec::new();
    for (what, most, sql) in [
        (
            "new items, nobody named",
            0,
            "with g as (select g from generate_series(5001, 6000) g),
                  e as (insert into knobas.entity (id, kind, title)
                        select 'nobody:' || g, 'process', '' from g)
             insert into sync.item (entity_id, source_id, kind, title, body_text, author,
                                    item_updated_at, synced_at, payload)
             select 'nobody:' || g, 'nobody', 'process', 'Item ' || g, '', null,
                    timestamptz '2026-12-01', timestamptz '2026-12-01', '{}'::jsonb from g",
        ),
        (
            "new items, somebody named",
            4_000,
            "with g as (select g from generate_series(5001, 6000) g),
                  e as (insert into knobas.entity (id, kind, title)
                        select 'named:' || g, 'process', '' from g)
             insert into sync.item (entity_id, source_id, kind, title, body_text, author,
                                    item_updated_at, synced_at, payload)
             select 'named:' || g, 'named', 'process', 'Item ' || g, '', 'mara.lindqvist',
                    timestamptz '2026-12-01', timestamptz '2026-12-01', '{}'::jsonb from g",
        ),
        (
            "a changed title, nobody named",
            0,
            "update sync.item set title = title || ' b' where source_id = 'nobody'
                and entity_id in (select 'nobody:' || g from generate_series(1, 1000) g)",
        ),
        (
            "a stamp of unchanged named items",
            0,
            "update sync.item set synced_at = timestamptz '2026-12-02 00:00:00+00'
              where source_id = 'named'
                and entity_id in (select 'named:' || g from generate_series(1, 1000) g)",
        ),
        (
            "a changed title, somebody named",
            4_000,
            "update sync.item set title = title || ' b' where source_id = 'named'
                and entity_id in (select 'named:' || g from generate_series(1, 1000) g)",
        ),
        (
            "an author taken off",
            0,
            "update sync.item set author = null where source_id = 'named'
                and entity_id in (select 'named:' || g from generate_series(1001, 2000) g)",
        ),
    ] {
        let blocks = index_blocks(&pool, sql).await;
        let line = format!("{what}: {blocks} blocks of {most}");
        println!("{line}");
        if blocks > most {
            over.push(line);
        }
    }
    assert!(over.is_empty(), "{}", over.join("\n"));
}
