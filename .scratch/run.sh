#!/usr/bin/env bash
# #3172: the one page more of 50608996991, again: one page held by a read that clears nothing, and eight minutes without autovacuum. On a server of its own, nothing else on the runner.
set -uo pipefail
echo "== commit"; git --no-pager log -1 --format='%H %P %s'
cat >> crates/knobas-sync/tests/it/marked_pages.rs <<'RS'

async fn fresh(f: &Fixture) {
    execute(f, "vacuum full sync.item").await;
    execute(f, "vacuum (analyze, index_cleanup on) sync.item").await;
}

/// One page of the file in somebody's hands over the second stamp: a cursor that has read one row keeps its page.
/// It was opened after the first stamp, so it needs none of the old versions.
#[tokio::test(flavor = "multi_thread")]
async fn one_page_held() {
    let f = filled("marks-pin", 400).await;
    execute(&f, "create extension if not exists pageinspect").await;
    let mut seen = std::collections::BTreeMap::new();
    for hold in [false, true] {
        for _ in 0..20 {
            fresh(&f).await;
            let before = all(&f).await;
            stamped(&f, 0, 100).await;
            let mut holder = f.connector.connect().await.unwrap();
            if hold {
                sqlx::raw_sql("begin; declare c cursor for select entity_id from sync.item where ctid = '(5,3)'").execute(&mut holder).await.unwrap();
                let held: Option<String> = sqlx::query_scalar("fetch 1 from c").fetch_optional(&mut holder).await.unwrap();
                assert!(held.is_some(), "the cursor stands on a row of page 5");
            }
            stamped(&f, 0, 100).await;
            sqlx::raw_sql("rollback").execute(&mut holder).await.unwrap();
            execute(&f, "vacuum (analyze) sync.item").await;
            let after = pages(&f).await;
            let unmarked: Vec<(i64, i64)> = sqlx::query_as(
                "select v.blkno, (select count(*) from heap_page_items(get_raw_page('sync.item', v.blkno::int)) where lp_flags = 3)
                   from pg_visibility_map('sync.item') v where not v.all_visible order by 1")
                .fetch_all(&f.pool).await.unwrap();
            execute(&f, "vacuum (index_cleanup on) sync.item").await;
            let cleaned = pages(&f).await;
            *seen.entry((hold, before, after.all, after.marked, unmarked, cleaned.all, cleaned.marked)).or_insert(0) += 1;
        }
    }
    println!("PIN (page held, pages before, pages after, marked after the vacuum, the unmarked pages and their dead line pointers, pages and marked after a vacuum with index cleanup on), and how many of 20: {seen:?}");
}

/// The same rows stamped again and again for eight minutes, nobody else on the server. A file that grew is made anew.
async fn for_a_while(busy: bool) {
    let f = filled("marks-while", 400).await;
    let mut admin = f.connector.with_database("postgres").connect().await.unwrap();
    for sql in if busy {
        ["alter system set bgwriter_lru_maxpages = 1000", "alter system set bgwriter_delay = '10ms'"]
    } else {
        ["alter system set bgwriter_lru_maxpages = 0", "alter system set checkpoint_timeout = '1h'"]
    } {
        sqlx::query(sql).execute(&mut admin).await.unwrap();
    }
    sqlx::query("alter system set autovacuum = off").execute(&mut admin).await.unwrap();
    sqlx::query("select pg_reload_conf()").execute(&mut admin).await.unwrap();
    tokio::time::timeout(PATIENCE, async {
        while sqlx::query_scalar::<_, bool>("select exists(select from pg_stat_activity where backend_type like 'autovacuum%')").fetch_one(&mut admin).await.unwrap() {
            tokio::time::sleep(Wait::from_millis(50)).await;
        }
    })
    .await
    .expect("autovacuum is gone");
    let over = CancellationToken::new();
    let writes = busy.then(|| {
        let over = over.clone();
        tokio::spawn(async move {
            let mut n = 0;
            while !over.is_cancelled() {
                sqlx::query("checkpoint").execute(&mut admin).await.unwrap();
                n += 1;
            }
            n
        })
    });
    fresh(&f).await;
    let (first, mut stamps, mut grown) = (all(&f).await, 0_u64, std::collections::BTreeMap::new());
    stamped(&f, 0, 100).await;
    let begun = std::time::Instant::now();
    while begun.elapsed() < Wait::from_secs(480) {
        stamped(&f, 0, 100).await;
        stamps += 1;
        let more = all(&f).await - first;
        if more != 0 {
            *grown.entry(more).or_insert(0) += 1;
            fresh(&f).await;
            stamped(&f, 0, 100).await;
        }
    }
    over.cancel();
    let checkpoints = match writes { Some(w) => w.await.unwrap(), None => 0 };
    println!("WHILE no autovacuum, background writer and checkpoints busy {busy}: {stamps} second stamps, {} pages to clear, {checkpoints} checkpoints; pages more, and how often: {grown:?}", stamps * 200);
}

#[tokio::test(flavor = "multi_thread")]
async fn while_nobody_writes() {
    for_a_while(false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn while_the_writers_are_busy() {
    for_a_while(true).await;
}
RS
export CARGO_TERM_COLOR=never
cargo test -p knobas-sync --test it --no-run > /tmp/build.log 2>&1 || { echo "== DOES NOT BUILD"; grep -vE '^ *(Compiling|Downloading|Downloaded) ' /tmp/build.log | head -200; exit 1; }
grep Executable /tmp/build.log
for t in one_page_held; do
  cargo test -p knobas-sync --test it -- --nocapture --exact marked_pages::$t > /tmp/o.log 2>&1; echo "== $t: exit $?"; grep -E '^PIN|^WHILE|panicked|^test result' /tmp/o.log | cut -c1-400
done
