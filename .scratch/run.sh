#!/usr/bin/env bash
# #3172, throwaway, on the head: somebody's transaction older than the stamps ends while the pass's own vacuum is half way. What does the map
# look like, and does the scheduler's tick bring the rest of the marks with no run?
set -uo pipefail
cat >> crates/knobas-sync/tests/it/marked_pages.rs <<'RS'

#[tokio::test(flavor = "multi_thread")]
async fn staged_recovery() {
    let f = filled("staged-recovery", 2_600).await;
    sqlx::query("update knobas.source_config set enabled = false").execute(&f.pool).await.unwrap();
    let mut older = f.connector.connect().await.unwrap();
    sqlx::raw_sql("begin isolation level repeatable read; select count(*) from knobas.entity;").execute(&mut older).await.unwrap();
    stamped(&f, 0, 100).await;
    // Every connection from here on vacuums slowly, the pass's own too.
    execute(&f, "do $$ begin
        execute format('alter database %I set vacuum_cost_delay = ''20ms''', current_database());
        execute format('alter database %I set vacuum_cost_limit = 100', current_database());
      end $$").await;
    let scheduler = scheduler_that(&f, SchedulerTiming { startup_delay: Wait::from_millis(10), tick: Wait::from_millis(20), ..SchedulerTiming::default() }).await;
    let until = async |sql: &'static str| tokio::time::timeout(PATIENCE, async {
        while !sqlx::query_scalar::<_, bool>(sql).fetch_one(&f.pool).await.unwrap() { tokio::time::sleep(Wait::from_millis(2)).await; }
    }).await.unwrap_or_else(|_| panic!("never: {sql}"));
    until("select coalesce((select heap_blks_scanned * 2 > heap_blks_total from pg_stat_progress_vacuum where datname = current_database()), false)").await;
    sqlx::raw_sql("commit").execute(&mut older).await.unwrap();
    until("select vacuum_count >= 2 from pg_stat_user_tables where relid = 'sync.item'::regclass").await;
    // Until the pass itself is over, its analyze and its look at the marks with it.
    tokio::time::timeout(PATIENCE, async { while scheduler.expired_rows().passes() == 0 { tokio::time::sleep(Wait::from_millis(1)).await; } }).await.expect("a pass");
    println!("STAGED the pass's first vacuum: {:?}, passes {}, held back {}", pages(&f).await, scheduler.expired_rows().passes(), scheduler.expired_rows().held_back());
    tokio::time::timeout(PATIENCE, async { while !pages(&f).await.whole() || scheduler.expired_rows().held_back() { tokio::time::sleep(Wait::from_millis(10)).await; } }).await.expect("the tick never brought them");
    let runs: i64 = sqlx::query_scalar("select count(*) from knobas.sync_run").fetch_one(&f.pool).await.unwrap();
    let after = pages(&f).await;
    println!("STAGED after the tick's passes: {after:?}, {runs} runs");
    assert!(after.whole() && runs == 0);
    scheduler.shutdown().await;
}
RS
red=0
for _ in 1 2 3 4 5; do
  cargo test -p knobas-sync --test it -- --nocapture --exact marked_pages::staged_recovery > /tmp/o.log 2>&1 || red=1
  grep -E '^error|^ +-->|STAGED|panicked|never|test result' /tmp/o.log | cut -c1-400
done
echo "== red $red"; exit $red
