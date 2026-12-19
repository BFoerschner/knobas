#!/usr/bin/env bash
# #3115 beside #3110's second pull request (#3120): both merged, then #3120 alone, over 302,000 items of a source that
# names nobody, and the tests of both on the merged code.
set -o pipefail
mkdir -p .scratch/out
export CARGO_TERM_COLOR=never
OTHER=d1aa42cf218e4aaa6ae95a63cef07b1f5841f23d
MERGED=$(git rev-parse HEAD)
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
red=0; ran=0
part() { echo "== $1"; shift; "$@"; code=$?; ran=$((ran + 1)); echo "exit $code"; [ $code = 0 ] || red=1; }
echo "== build"; cargo test -p knobas-search --lib --test it --test coverage --test perf --test orchestra_perf --no-run || { echo "NOT BUILT, nothing below would mean anything"; exit 1; }
part "both: the looks" cargo test -p knobas-search --test it -- coverage_looks::
part "both: the verdicts" cargo test -p knobas-search --test coverage
part "both: the search copy" cargo test -p knobas-search --test it -- item_search:: long_words::
part "both: the checksums" cargo test -p knobas-db --lib -- migrate
part "both: #3110's bounds for an author" cargo test -p knobas-search --test perf -- --ignored --nocapture --test-threads=1 author
cat /tmp/search.rs >> crates/knobas-search/tests/orchestra_perf.rs
part "both: searches" cargo test -p knobas-search --test orchestra_perf -- --ignored --nocapture explore_author_searches
git checkout -q "$MERGED" -- crates
git fetch -q --depth 1 origin "$OTHER"; git checkout -q "$OTHER" -- crates
rm -f crates/knobas-db/migrations/0123_the_items_that_name_somebody.sql crates/knobas-search/tests/it/coverage_looks.rs
cat /tmp/search.rs >> crates/knobas-search/tests/orchestra_perf.rs
part "#3120 alone: searches" cargo test -p knobas-search --test orchestra_perf -- --ignored --nocapture explore_author_searches
[ $ran = 7 ] || { echo "$ran of 7 parts ran"; red=1; }
echo "== $ran of 7 parts ran, all $([ $red = 0 ] && echo green || echo RED)"; exit $red
