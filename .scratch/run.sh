#!/usr/bin/env bash
# #3115: an Orchestra-shaped mirror of 302,000 items on the new code: what a search with an author reads,
# then every bound in four states of the tables, the index's size, and what building it reads (the first start's wait).
set -o pipefail
mkdir -p .scratch/out
export CARGO_TERM_COLOR=never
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
async fn explore_author_echo "== the crate"; cargo check -p knobas-search --all-targets --features test-util; a=$?; echo "exit $a"
cat /tmp/search.rs >> crates/knobas-search/tests/orchestra_perf.rs
cat /tmp/looks.rs >> crates/knobas-search/tests/it/coverage_looks.rs
echo "== with the explorations"; cargo check -p knobas-search --all-targets --features test-util; b=$?; echo "exit $b"
[ $a = 0 ] && [ $b = 0 ]
