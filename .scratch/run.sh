#!/usr/bin/env bash
# #3172, throwaway, on the head: a transaction that has an id and wrote nothing commits asynchronously, whatever synchronous_commit says, and the
# commit log keeps one flush position for 32 neighbouring ids. Does its commit keep a vacuum from marking pages a NEIGHBOUR's commit wrote?
set -uo pipefail
cat >> crates/knobas-sync/tests/it/marked_pages.rs <<'RS'

/// `writes`: the control, a neighbour that wrote a row and so commits flushed. `waits`: until the log is flushed past it.
async fn neighbour(what: &str, writes: bool, waits: bool) {
    let f = filled("async", 2_600).await;
    execute(&f, "create table scratch_neighbour (n int)").await;
    // Before the stamp: the pass would create it just before its vacuum, and that commit flushes the log.
    execute(&f, "create extension if not exists pg_visibility").await;
    // The raw page: reading the rows themselves would confirm them, and leave the vacuum nothing to wait for.
    execute(&f, "create extension if not exists pageinspect").await;
    let shared: bool = loop {
        let mut other = f.connector.connect().await.unwrap();
        sqlx::raw_sql("begin").execute(&mut other).await.unwrap();
        if writes { sqlx::raw_sql("insert into scratch_neighbour values (1)").execute(&mut other).await.unwrap(); }
        let theirs: i64 = sqlx::query_scalar("select pg_current_xact_id()::text::bigint").fetch_one(&mut other).await.unwrap();
        stamped(&f, 0, 100).await;
        let stamp: i64 = sqlx::query_scalar("select max(t_xmin::text::bigint) from heap_page_items(get_raw_page('sync.item', 0))").fetch_one(&f.pool).await.unwrap();
        if theirs / 32 == stamp / 32 {
            // Nothing else open, so the vacuum's cut-off is past both.
            sqlx::raw_sql("commit").execute(&mut other).await.unwrap();
            break true;
        }
        sqlx::raw_sql("rollback").execute(&mut other).await.unwrap();
    };
    if waits { execute(&f, "select pg_switch_wal()").await; execute(&f, "checkpoint").await; }
    let log: String = sqlx::query_scalar("select format('written to %s, flushed to %s', pg_current_wal_insert_lsn(), pg_current_wal_flush_lsn())").fetch_one(&f.pool).await.unwrap();
    let confirmed: i64 = sqlx::query_scalar("select count(*) from generate_series(0, 1299) b, lateral heap_page_items(get_raw_page('sync.item', b)) i where i.lp_flags = 1 and i.t_xmax = 0 and i.t_infomask & 256 <> 0").fetch_one(&f.pool).await.unwrap();
    println!("ASYNC {what}: {confirmed} of 2600 live rows confirmed before the vacuum");
    let rows = passes(&f, FEW, CancellationToken::new());
    a_pass(&rows).await;
    println!("ASYNC {what}: neighbours {shared}; {log}; after the pass {:?}, held back {}; flushed to {} by then", pages(&f).await, rows.held_back(),
        sqlx::query_scalar::<_, String>("select pg_current_wal_flush_lsn()::text").fetch_one(&f.pool).await.unwrap());
    execute(&f, "checkpoint").await;
    a_pass(&rows).await;
    println!("ASYNC {what}: after the next pass {:?}", pages(&f).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn async_neighbour() {
    let f = Fixture::alone("async-settings").await;
    // Only so that the moment lasts: the writer flushes every 200 ms otherwise.
    for sql in ["alter system set wal_writer_delay = '10s'", "select pg_reload_conf()"] { sqlx::query(sql).execute(&f.pool).await.unwrap(); }
    tokio::time::sleep(Wait::from_secs(1)).await;
    let on: String = sqlx::query_scalar("select current_setting('synchronous_commit') || ', writer delay ' || current_setting('wal_writer_delay')").fetch_one(&f.pool).await.unwrap();
    println!("ASYNC synchronous_commit {on}");
    neighbour("one that wrote nothing", false, false).await;
    neighbour("one that wrote a row (control)", true, false).await;
    neighbour("one that wrote nothing, flushed before the vacuum (control)", false, true).await;
    sqlx::query("alter system reset wal_writer_delay").execute(&f.pool).await.unwrap();
    sqlx::query("select pg_reload_conf()").execute(&f.pool).await.unwrap();
    tokio::time::sleep(Wait::from_secs(1)).await;
    for _ in 0..5 { neighbour("one that wrote nothing, the writer as it is", false, false).await; }
}
RS
for _ in 1 2 3; do cargo test -p knobas-sync --test it -- --nocapture --exact marked_pages::async_neighbour 2>&1 | grep -E '^error|^ +-->|ASYNC|panicked|test result' | cut -c1-420; done
echo "== done"
