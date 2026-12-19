#!/usr/bin/env bash
# #3115, the new code on 302,000 items: what a search with an author reads, every bound in four states of the tables,
# the index's size and what building it reads (the first start's wait). The old code's searches: run 50413464066.
set -o pipefail
mkdir -p .scratch/out
export CARGO_TERM_COLOR=never
cat > /tmp/search.rs <<'RS'

async fn explore_touched(one: &sqlx::PgPool) -> i64 {
    sqlx::query("select pg_stat_force_next_flush()").execute(one).await.unwrap();
    sqlx::query_scalar("select (sum(hits) + sum(read_bytes) / current_setting('block_size')::int)::bigint from pg_stat_get_backend_io(pg_backend_pid()) where object = 'relation'")
        .fetch_one(one).await.unwrap()
}

#[tokio::test]
#[ignore = "exploration"]
async fn explore_author_searches() {
    let pool = knobas_db::test_util::test_pool().await;
    knobas_db::migrate::run(&pool).await.unwrap();
    testing::seed_orchestra(&pool, ITEMS).await.unwrap();
    for (state, sql) in [
        ("vacuumed and analyzed", "vacuum (analyze)"),
        ("stamped", "update sync.item set synced_at = synced_at + interval '1 minute'"),
        ("stamped, only analyzed", "analyze"),
    ] {
        sqlx::query(sql).execute(&pool).await.unwrap();
        let one = sqlx::postgres::PgPoolOptions::new().max_connections(1)
            .connect_with((*pool.connect_options()).clone().options([("max_parallel_workers", "0")])).await.unwrap();
        let searcher = Searcher::new(one.clone());
        for raw in ["trace", "by:nobody trace", "by:nobody itokeb", "@me trace", "by:nobody", "kind:ticket by:nobody trace", "kind:process by:nobody trace", "under:nothing trace"] {
            for _ in 0..7 { searcher.search(q(raw)).await.unwrap(); }
            let before = explore_touched(&one).await;
            let found = searcher.search(q(raw)).await.unwrap();
            let n = explore_touched(&one).await - before;
            println!("SEARCH {state}: {raw:?} buffers={n} total={} coverage={:?}", found.total, found.coverage);
        }
    }
}
RS
cat > /tmp/looks.rs <<'RS'

#[tokio::test]
#[ignore = "exploration"]
async fn explore_the_bounds_at_302000() {
    let pool = pool("coverage-302k").await;
    for (source, items, named) in [
        ("nobody-a", 302_000, 0), ("old-a", 302_000, 10), ("named", 302_000, 302_000),
        ("nobody-b", 50_000, 0), ("old-b", 50_000, 10), ("within", 50_000, 60),
    ] {
        seed(&pool, source, items, named).await;
        println!("SEEDED {source}");
    }
    withdraw_the_named(&pool, "within").await;
    let (heap, rows): (i64, i64) = sqlx::query_as("select pg_relation_size('sync.item') / 8192, (select count(*) from sync.item)").fetch_one(&pool).await.unwrap();
    println!("ITEM heap pages={heap} rows={rows}");
    sqlx::query("vacuum (analyze) sync.item").execute(&pool).await.unwrap();
    {
        let one = one_connection(&pool, "auto").await;
        for round in 0..3 {
            sqlx::query("drop index sync.item_named_idx").execute(&one).await.unwrap();
            let before = touched(&one).await;
            let at = std::time::Instant::now();
            sqlx::query("create index item_named_idx on sync.item (source_id, kind, item_updated_at desc nulls last, entity_id) where nullif(author, '') is not null").execute(&one).await.unwrap();
            let ms = at.elapsed().as_millis();
            let buffers = touched(&one).await - before;
            let bytes: i64 = sqlx::query_scalar("select pg_relation_size('sync.item_named_idx')").fetch_one(&one).await.unwrap();
            println!("BUILD round {round}: buffers={buffers} ms={ms} (a runner's) index bytes={bytes}");
        }
    }
    held(&pool, &[
        (&["nobody-a"], &[], 0), (&["old-a"], &[], 0), (&["named"], &[], 0), (&["named"], &["process"], 0),
        (&["nobody-a", "nobody-b", "old-a", "old-b"], &[], 0),
        (&["nobody-a"], &["ticket"], 0), (&["nobody-a"], &["process"], 0), (&["within"], &[], 1),
    ]).await;
}
RS
red=0; ran=0
part() { echo "== $1"; shift; "$@"; code=$?; ran=$((ran + 1)); echo "exit $code"; [ $code = 0 ] || red=1; }
cat /tmp/search.rs >> crates/knobas-search/tests/orchestra_perf.rs
cat /tmp/looks.rs >> crates/knobas-search/tests/it/coverage_looks.rs
echo "== build"; cargo test -p knobas-search --test orchestra_perf --no-run || { echo "NOT BUILT, nothing below would mean anything"; exit 1; }
part "searches" cargo test -p knobas-search --test orchestra_perf -- --ignored --nocapture explore_author_searches
[ $ran = 1 ] || { echo "$ran of 1 parts ran"; red=1; }
echo "== $ran of 1 parts ran, all $([ $red = 0 ] && echo green || echo RED)"; exit $red
