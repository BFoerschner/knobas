#!/usr/bin/env bash
# #3115: an Orchestra-shaped mirror of 302,000 items on the old code and the new: what a search with an author reads,
# then on the new code every bound, the index's size, and what building it reads (the first start's wait).
set -o pipefail
mkdir -p .scratch/out
OLD=ce5a2ca86e116253f835b5fafdb04973b151dd7e
HEAD_SHA=$(git rev-parse HEAD)
red=0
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
    sqlx::query("vacuum (analyze)").execute(&pool).await.unwrap();
    let one = sqlx::postgres::PgPoolOptions::new().max_connections(1)
        .connect_with((*pool.connect_options()).clone().options([("max_parallel_workers", "0")])).await.unwrap();
    let searcher = Searcher::new(one.clone());
    for raw in ["trace", "by:nobody trace", "by:nobody itokeb", "@me trace", "by:nobody", "kind:ticket by:nobody trace", "kind:process by:nobody trace", "under:nothing trace"] {
        for _ in 0..7 { searcher.search(q(raw)).await.unwrap(); }
        let before = explore_touched(&one).await;
        let found = searcher.search(q(raw)).await.unwrap();
        let n = explore_touched(&one).await - before;
        println!("SEARCH {raw:?} buffers={n} total={} coverage={:?}", found.total, found.coverage);
    }
}
RS
cat > /tmp/looks.rs <<'RS'

#[tokio::test]
#[ignore = "exploration"]
async fn explore_the_bounds_at_302000() {
    let pool = pool("coverage-302k").await;
    for (source, items, named) in [("nobody-a", 302_000, 0), ("old-a", 302_000, 10), ("nobody-b", 50_000, 0), ("old-b", 50_000, 10), ("within", 50_000, 60)] {
        seed(&pool, source, items, named).await;
        println!("SEEDED {source}");
    }
    withdraw_the_named(&pool, "within").await;
    let (heap, rows): (i64, i64) = sqlx::query_as("select pg_relation_size('sync.item') / 8192, (select count(*) from sync.item)").fetch_one(&pool).await.unwrap();
    println!("ITEM heap pages={heap} rows={rows}");
    for (state, named) in [("ten named", false), ("every old-a item named", true)] {
        if named { sqlx::query("update sync.item set author = 'mara.lindqvist' where source_id = 'old-a'").execute(&pool).await.unwrap(); }
        sqlx::query("vacuum (analyze) sync.item").execute(&pool).await.unwrap();
        let one = one_connection(&pool, "auto").await;
        sqlx::query("drop index sync.item_named_idx").execute(&one).await.unwrap();
        for round in 0..3 {
            let before = touched(&one).await;
            let at = std::time::Instant::now();
            sqlx::query("create index item_named_idx on sync.item (source_id, kind, item_updated_at desc nulls last, entity_id) where nullif(author, '') is not null").execute(&one).await.unwrap();
            let ms = at.elapsed().as_millis();
            let buffers = touched(&one).await - before;
            let bytes: i64 = sqlx::query_scalar("select pg_relation_size('sync.item_named_idx')").fetch_one(&one).await.unwrap();
            println!("BUILD {state}, round {round}: buffers={buffers} ms={ms} (a runner's) index bytes={bytes}");
            if round < 2 { sqlx::query("drop index sync.item_named_idx").execute(&one).await.unwrap(); }
        }
    }
    sqlx::query("update sync.item set author = null where source_id = 'old-a' and entity_id not in (select 'old-a:' || g from generate_series(301991, 302000) g)").execute(&pool).await.unwrap();
    let one = one_connection(&pool, "force_custom_plan").await;
    let plans = testing::coverage_look_plans(&one, &["nobody-a".to_owned(), "old-a".to_owned()], &[], &["commit".to_owned()], PlanCache::Generic).await.unwrap();
    for plan in plans { println!("PLAN\n{plan}"); }
    held(&pool, &[
        (&["nobody-a"], &[], 0), (&["old-a"], &[], 0), (&["nobody-a", "nobody-b", "old-a", "old-b"], &[], 0),
        (&["nobody-a"], &["ticket"], 0), (&["nobody-a"], &["process"], 0), (&["within"], &[], 1),
    ]).await;
}
RS
searches() {
  cat /tmp/search.rs >> crates/knobas-search/tests/orchestra_perf.rs
  cargo test -p knobas-search --test orchestra_perf -- --ignored --nocapture explore_author_searches 2>&1 | tee ".scratch/out/search-$1.log" | grep -E '^(SEARCH|error|test )|panicked'; code=$?; echo "$1 searches exit $code"; [ $code = 0 ] || red=1
  git checkout -q "$HEAD_SHA" -- crates
}
echo "== the old code"
git fetch -q --depth 1 origin "$OLD"; echo "fetch exit $?"
git checkout -q "$OLD" -- crates; git rm -q --cached crates/knobas-db/migrations/0123_the_items_that_name_somebody.sql; rm -f crates/knobas-db/migrations/0123_the_items_that_name_somebody.sql
searches old
echo "== the new code"; git status --short; searches new
echo "== the bounds at 302,000"
cat /tmp/looks.rs >> crates/knobas-search/tests/it/coverage_looks.rs
cargo test -p knobas-search --test it -- --ignored --nocapture explore_the_bounds_at_302000 2>&1 | tee .scratch/out/looks.log; code=$?; echo "bounds exit $code"; [ $code = 0 ] || red=1
echo "== all $([ $red = 0 ] && echo green || echo RED)"; exit $red
