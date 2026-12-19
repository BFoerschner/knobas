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
async fn explore_a_purge_at_302000() {
    let pool = pool("coverage-purged-302k").await;
    for (source, items, named) in [("purged", 302_000, 302_000), ("nobody", 302_000, 0), ("old", 50_000, 300)] {
        seed(&pool, source, items, named).await;
        println!("SEEDED {source}");
    }
    sqlx::query("delete from sync.item where source_id = 'purged'").execute(&pool).await.unwrap();
    let (named, newest): (i64, i64) = sqlx::query_as("select pg_relation_size('sync.item_named_idx') / 8192, pg_relation_size('sync.item_kind_newest_idx') / 8192").fetch_one(&pool).await.unwrap();
    println!("ITEM after the purge: item_named_idx pages={named} item_kind_newest_idx pages={newest}");
    // The counter's own first call: with none made before, the extra is the first case's, whichever that is.
    for order in [["nobody", "old", "nobody", "old"], ["old", "nobody", "old", "nobody"]] {
        let one = one_connection(&pool, "force_generic_plan").await;
        for source in order {
            let ids = [source.to_owned()];
            let hidden = ["commit".to_owned()];
            testing::left_for_the_grouped_read(&one, &ids, &[], &hidden, true).await.unwrap();
            let before = touched(&one).await;
            testing::left_for_the_grouped_read(&one, &ids, &[], &hidden, true).await.unwrap();
            println!("ORDER {order:?}: {source} {}", touched(&one).await - before);
        }
    }
    held(&pool, &[(&["nobody"], &[], 0), (&["old"], &[], 0), (&["nobody", "old"], &[], 0), (&["nobody"], &["process"], 0)]).await;
}
RS
red=0; ran=0
part() { echo "== $1"; shift; "$@"; code=$?; ran=$((ran + 1)); echo "exit $code"; [ $code = 0 ] || red=1; }
cat /tmp/search.rs >> crates/knobas-search/tests/orchestra_perf.rs
cat /tmp/looks.rs >> crates/knobas-search/tests/it/coverage_looks.rs
echo "== build"; cargo test -p knobas-search --test it --no-run || { echo "NOT BUILT, nothing below would mean anything"; exit 1; }
part "the looks after a purge" cargo test -p knobas-search --test it -- --ignored --nocapture explore_a_purge_at_302000
[ $ran = 1 ] || { echo "$ran of 1 parts ran"; red=1; }
echo "== $ran of 1 parts ran, all $([ $red = 0 ] && echo green || echo RED)"; exit $red
