#!/usr/bin/env bash
# #3172, throwaway: why a read clears nothing beside other tests. Does a transaction in ANOTHER database keep a read from
# clearing dead rows, and does it keep a vacuum from marking?
set -o pipefail
cat >> crates/knobas-sync/tests/it/marked_pages.rs <<'RS'

async fn one_read(f: &Fixture, what: &str) {
    execute(f, "create extension if not exists pageinspect").await;
    let mut reader = f.connector.connect().await.unwrap();
    for sql in ["set enable_indexscan = off", "set enable_indexonlyscan = off", "set enable_bitmapscan = off",
                "select sum(length(title)) from sync.item", "select pg_stat_force_next_flush()"] {
        sqlx::query(sql).execute(&mut reader).await.unwrap();
    }
    sqlx::Connection::close(reader).await.unwrap();
    let (dead, versions): (i64, i64) = sqlx::query_as(
        "select (select n_dead_tup from pg_stat_user_tables where relid = 'sync.item'::regclass),
                (select count(*) from generate_series(0, pg_relation_size('sync.item') / 8192 - 1) b,
                        lateral heap_page_items(get_raw_page('sync.item', b::int)) i where i.lp_flags = 1)")
        .fetch_one(&f.pool).await.unwrap();
    let open: Vec<(String, String, i32, i32)> = sqlx::query_as(
        "select coalesce(datname, '-'), coalesce(state, '-'), coalesce(age(backend_xid), -1), coalesce(age(backend_xmin), -1)
           from pg_stat_activity where pid <> pg_backend_pid() and (backend_xid is not null or backend_xmin is not null)")
        .fetch_all(&f.pool).await.unwrap();
    println!("WHY {what}: {dead} dead by the counter, {versions} row versions on the pages; open on the server: {open:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn why_alone() {
    let f = filled("why-alone", 400).await;
    stamped(&f, 0, 100).await;
    one_read(&f, "nothing else open").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn why_elsewhere() {
    let f = filled("why-here", 400).await;
    let g = Fixture::alone("why-there").await;
    let there = open_run(&g).await;
    stamped(&f, 0, 100).await;
    one_read(&f, "a transaction open in another database").await;
    execute(&f, "vacuum (analyze) sync.item").await;
    println!("WHY a vacuum beside it: {:?}", pages(&f).await);
    stamped(&f, 0, 100).await;
    there.commit().await.unwrap();
    one_read(&f, "that transaction over").await;
}
RS
echo "== each staged case, by itself"
for t in why_alone why_elsewhere; do cargo test -p knobas-sync --test it -- --nocapture --exact marked_pages::$t 2>&1 | grep -E '^error|WHY|panicked|test result'; done
echo "== the red test by itself, five times"
for _ in 1 2 3 4 5; do cargo test -p knobas-sync --test it -- --exact marked_pages::what_a_reader_cleared_is_marked_all_the_same 2>&1 | grep -E 'cleared them|test result'; done
echo "== done"
