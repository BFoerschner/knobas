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

use knobas_search::testing::{self, PlanCache};
use sqlx::PgPool;

/// What the looks at one source may touch, however many items it holds.
const ONE_SOURCE: i64 = 150;

/// What one kind's 64 withdrawn named rows may add to it.
const WITHDRAWN_KIND: i64 = 500;

/// An Orchestra's kinds by how many of a thousand items are of them
/// (`testing::seed_orchestra`).
const KINDS: &str = "case when g % 1000 < 410 then 'message' when g % 1000 < 780 then 'process' \
                     when g % 1000 < 995 then 'trace' when g % 1000 < 997 then 'channel' \
                     when g % 1000 = 997 then 'scenario' when g % 1000 = 998 then 'timer' \
                     else 'health_check' end";

async fn pool(label: &str) -> PgPool {
    let pool = knobas_db::test_util::scratch_database(label)
        .await
        .pool(4)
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

/// How many buffers `one`'s connection has touched so far, found in the cache
/// or read from disk.
async fn touched(one: &PgPool) -> i64 {
    // The counts reach the view when a statement ends, at most once a second
    // unless the next flush is forced.
    sqlx::query("select pg_stat_force_next_flush()")
        .execute(one)
        .await
        .unwrap();
    sqlx::query_scalar(
        "select (sum(hits) + sum(read_bytes) / current_setting('block_size')::int)::bigint
           from pg_stat_get_backend_io(pg_backend_pid())
          where object = 'relation'",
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
    one: &PgPool,
    sources: &[&str],
    kinds: &[&str],
    by_author: bool,
) -> (i64, Vec<String>) {
    let (ids, kinds, hidden) = (owned(sources), owned(kinds), owned(&["commit"]));
    // The counter's own first call on a connection reads the catalog, some 200
    // buffers, and the next call would count them.
    touched(one).await;
    testing::left_for_the_grouped_read(one, &ids, &kinds, &hidden, by_author)
        .await
        .unwrap();
    let before = touched(one).await;
    let left = testing::left_for_the_grouped_read(one, &ids, &kinds, &hidden, by_author)
        .await
        .unwrap();
    (touched(one).await - before, left)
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
    let mut over = Vec::new();
    for (state, sql) in STATES {
        sqlx::query(sql).execute(pool).await.unwrap();
        for (mode, cache) in [
            ("force_custom_plan", PlanCache::Custom),
            ("force_generic_plan", PlanCache::Generic),
        ] {
            let one = one_connection(pool, mode).await;
            for (sources, kinds, withdrawn) in cases {
                let most =
                    ONE_SOURCE * i64::try_from(sources.len()).unwrap() + WITHDRAWN_KIND * withdrawn;
                for by_author in [true, false] {
                    let (buffers, left) = reads(&one, sources, kinds, by_author).await;
                    let line = format!(
                        "{sources:?} kinds {kinds:?}, by author {by_author}, {state}, {mode}: \
                         {buffers} buffers of {most}, left to read whole {left:?}"
                    );
                    println!("{line}");
                    if buffers > most || !left.is_empty() {
                        over.push(line);
                        let (ids, kinds, hidden) =
                            (owned(sources), owned(kinds), owned(&["commit"]));
                        let plans =
                            testing::coverage_look_plans(&one, &ids, &kinds, &hidden, cache);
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
/// tell, and says so: the source is read whole, as it was before (#3115 names
/// what would end that).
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
    let (_, left) = reads(&one, &["past", "within"], &[], true).await;
    assert_eq!(left, ["past"], "a look that stopped short is no proof");
}

/// Blocks of `item_named_idx` touched by running `sql`, which is rolled back. A
/// plan over the table is made first: a connection's first one reads each index's
/// first page, whatever the statement does. For an insert that is a plan in its
/// triggers, since the table inserted into is not planned over.
///
/// **Over `most`, it runs again, three times in all, and the least counts.** A
/// connection that falls too far behind what other tests create and drop on the
/// same server forgets its whole cache, and then reads that first page once more:
/// one or two blocks, in the gate on a slow machine. What the statement itself
/// touches it touches every time.
async fn index_blocks(pool: &PgPool, sql: &'static str, most: i64) -> i64 {
    let read = "select (idx_blks_hit + idx_blks_read)::bigint from pg_statio_all_indexes
                 where schemaname = 'sync' and indexrelname = 'item_named_idx'";
    let one = one_connection(pool, "auto").await;
    let count = async || -> i64 {
        touched(&one).await;
        sqlx::query_scalar(read)
            .fetch_optional(&one)
            .await
            .unwrap()
            .expect("the index of the named items")
    };
    sqlx::query("explain select from sync.item")
        .execute(&one)
        .await
        .unwrap();
    let mut least = i64::MAX;
    for _ in 0..3 {
        let before = count().await;
        let mut written = one.begin().await.unwrap();
        sqlx::query(sql).execute(&mut *written).await.unwrap();
        written.rollback().await.unwrap();
        least = least.min(count().await - before);
        if least <= most {
            break;
        }
    }
    least
}

/// What the index costs a sync: nothing for an item that names nobody and for
/// one that did not change, and at most four blocks for a named one.
#[tokio::test]
async fn an_item_that_names_nobody_costs_the_index_of_the_named_nothing() {
    let pool = pool("coverage-writes").await;
    seed(&pool, "nobody", 2_000, 0).await;
    seed(&pool, "named", 2_000, 2_000).await;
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
        let blocks = index_blocks(&pool, sql, most).await;
        let line = format!("{what}: {blocks} blocks of {most}");
        println!("{line}");
        if blocks > most {
            over.push(line);
        }
    }
    assert!(over.is_empty(), "{}", over.join("\n"));
}
