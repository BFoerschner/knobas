#!/usr/bin/env bash
# #3110 PR 2: what counting an author's items costs by the state of sync.item's pages, what the first searches of a
# connection cost, and what a search costs an author around the bound, with the bound at 2,000, 1,000, 500 and none.
red=0; mkdir -p .scratch/out
python3 - <<'PY'
p = 'crates/knobas-search/src/corpus.rs'; s = open(p).read()
a = 'pub const WRITTEN_SQL: &str'; assert s.count(a) == 1
s = s.replace(a, 'pub static MOST: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(2000);\n' + a); open(p, 'w').write(s)
p = 'crates/knobas-search/src/lib.rs'; s = open(p).read()
a = '&filters.authors(), self.bounds.0)'; assert s.count(a) == 1
s = s.replace(a, '&filters.authors(), corpus::MOST.load(std::sync::atomic::Ordering::Relaxed))'); open(p, 'w').write(s)
PY
cat >> crates/knobas-search/tests/perf.rs <<'RS'

async fn explain_written(one: &sqlx::PgPool, state: &str, author: &str, bound: i64) {
    for _ in 0..2 {
        let plan: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("explain (analyze, buffers, costs off, timing off, summary off) {}", corpus::WRITTEN_SQL)))
            .bind(vec![author.to_owned()]).bind(bound).fetch_all(one).await.unwrap();
        let said: Vec<&str> = plan.iter().map(|l| l.trim()).filter(|l| l.contains("Index Only Scan") || l.contains("Heap Fetches") || l.starts_with("Buffers")).collect();
        println!("EXPLAIN {state} {author} bound {bound}: {}", said.join(" | "));
    }
}

async fn pages(pool: &sqlx::PgPool, state: &str) {
    let (all, visible, dead): (i32, i32, i64) = sqlx::query_as("select c.relpages, c.relallvisible, s.n_dead_tup from pg_class c join pg_stat_user_tables s on s.relid = c.oid where c.oid = 'sync.item'::regclass").fetch_one(pool).await.unwrap();
    println!("PAGES {state}: {all} pages, {visible} all visible, {dead} dead rows");
    if sqlx::query("create extension if not exists pg_visibility").execute(pool).await.is_ok() {
        let (held, seen): (i64, i64) = sqlx::query_as("select count(*), count(*) filter (where v.all_visible) from (select distinct (ctid::text::point)[0]::bigint b from sync.item where author = 'rare.person') p cross join lateral pg_visibility_map('sync.item', p.b) v").fetch_one(pool).await.unwrap();
        println!("PAGES {state}: rare.person is on {held} pages, {seen} all visible");
    } else { println!("PAGES {state}: no pg_visibility here"); }
}

#[tokio::test]
#[ignore = "exploration"]
async fn explore_count_state() {
    let pool = knobas_db::test_util::scratch_database("explore_count_state").await.pool(5).await.unwrap();
    testing::seed_sources(&pool).await.unwrap();
    testing::seed_corpus(&pool, 100_000).await.unwrap();
    for table in ["item", "item_search", "item_initial"] {
        sqlx::query(sqlx::AssertSqlSafe(format!("alter table sync.{table} set (autovacuum_enabled = false)"))).execute(&pool).await.unwrap();
    }
    sqlx::query("update sync.item set author = 'rare.person' where entity_id in (select 'bench:' || g * 200 from generate_series(1, 100) g) or entity_id in ('bench:3', 'bench:8')").execute(&pool).await.unwrap();
    testing::prepare(&pool).await.unwrap();
    let one = one_connection(&pool).await;
    for state in ["prepared", "index_cleanup"] {
        if state == "index_cleanup" { sqlx::query("vacuum (index_cleanup on) sync.item").execute(&pool).await.unwrap(); }
        pages(&pool, state).await;
        for author in ["nobody", "rare.person", "mara.lindqvist"] { explain_written(&one, state, author, 2000).await; }
    }
    // The first searches of a connection, one word and then another.
    let fresh = one_connection(&pool).await;
    let searcher = Searcher::new(fresh.clone());
    let mut said = Vec::new();
    for n in 0..14 {
        let raw = if n % 2 == 0 { "by:nobody ledger" } else { "by:nobody payout" };
        let before = touched(&fresh).await;
        searcher.search(q(raw)).await.unwrap();
        said.push(touched(&fresh).await - before);
    }
    println!("SESSION by:nobody ledger and payout in turn, from a connection's first: {said:?}");
}

#[tokio::test]
#[ignore = "exploration"]
async fn explore_the_bound() {
    let pool = knobas_db::test_util::scratch_database("explore_the_bound").await.pool(5).await.unwrap();
    testing::seed_sources(&pool).await.unwrap();
    testing::seed_corpus(&pool, 100_000).await.unwrap();
    for table in ["item", "item_search", "item_initial"] {
        sqlx::query(sqlx::AssertSqlSafe(format!("alter table sync.{table} set (autovacuum_enabled = false)"))).execute(&pool).await.unwrap();
    }
    let sizes = [100_i32, 300, 500, 700, 1_000, 1_500, 1_999, 2_001, 3_000];
    let mut from = 0_i32;
    for wrote in sizes {
        sqlx::query("update sync.item set author = $1 where entity_id in (select 'bench:' || (1 + ((n::bigint * 7919) % 100000)) from generate_series($2::int, $3::int) n)")
            .bind(format!("wrote{wrote}")).bind(from).bind(from + wrote - 1).execute(&pool).await.unwrap();
        from += wrote;
    }
    let mut authors: Vec<String> = sizes.iter().map(|n| format!("wrote{n}")).collect();
    authors.push("mara.lindqvist".to_owned());
    let mut differ = 0;
    for state in ["all-visible", "stamped"] {
        if state == "stamped" {
            // What a full sync of an unchanged mirror does to it (0064), before an autovacuum has come by.
            sqlx::query("update sync.item set synced_at = now()").execute(&pool).await.unwrap();
            sqlx::query("analyze sync.item, sync.item_search, sync.item_initial").execute(&pool).await.unwrap();
        } else {
            sqlx::query("vacuum (analyze, index_cleanup on) sync.item, sync.item_search, sync.item_initial").execute(&pool).await.unwrap();
            sqlx::query("analyze knobas.entity").execute(&pool).await.unwrap();
        }
        pages(&pool, state).await;
        let one = one_connection(&pool).await;
        let searcher = Searcher::new(one.clone());
        for _ in 0..6 { searcher.search(q("by:nobody settlement")).await.unwrap(); }
        for author in &authors {
            for bound in [0_i64, 500, 1_000, 2_000] { explain_written(&one, state, author, bound).await; }
            let guess = "select (s.most_common_freqs::real[])[array_position(s.most_common_vals::text::text[], $1)] * c.reltuples from pg_stats s join pg_class c on c.oid = 'sync.item'::regclass where s.schemaname = 'sync' and s.tablename = 'item' and s.attname = 'author'";
            for _ in 0..6 { let _: Option<f64> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("select ({guess})::float8"))).bind(author).fetch_one(&one).await.unwrap(); }
            let before = touched(&one).await;
            let held: Option<f64> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("select ({guess})::float8"))).bind(author).fetch_one(&one).await.unwrap();
            println!("STATS {state} {author}: {held:?} rows by the statistics, {} buffers", touched(&one).await - before);
            for word in ["ledger", "payout", "settlement", "tombstone", "pay"] {
                let raw = format!("by:{author} {word}");
                let mut line = format!("BOUND {state:<11} {raw:<26}");
                let mut answer: Option<String> = None;
                for bound in ["mirror", "2000", "1000", "500", "0"] {
                    if bound == "mirror" { sqlx::query("delete from sync.item_search_author_whole").execute(&pool).await.unwrap(); }
                    else { corpus::MOST.store(bound.parse().unwrap(), std::sync::atomic::Ordering::Relaxed); }
                    searcher.search(q(&raw)).await.unwrap();
                    let before = touched(&one).await;
                    let found = searcher.search(q(&raw)).await.unwrap();
                    let buffers = touched(&one).await - before;
                    if bound == "mirror" { sqlx::query("insert into sync.item_search_author_whole default values").execute(&pool).await.unwrap(); }
                    line += &format!(" {bound} {buffers:>6}");
                    let said = format!("{} {:?}", found.total, found.groups);
                    if bound == "mirror" { line += &format!(" ({} rows)", found.total); }
                    match &answer { None => answer = Some(said), Some(first) if *first != said => {
                        line += " DIFFERS";
                        if author != "mara.lindqvist" && author != "wrote2001" && author != "wrote3000" { differ += 1; } }, Some(_) => {} }
                }
                println!("{line}");
            }
        }
    }
    assert_eq!(differ, 0, "an author within the bound is answered otherwise");
}
RS
cargo check -p knobas-search --tests > .scratch/out/check.log 2>&1 || { grep -E -A12 '^error' .scratch/out/check.log | head -80; echo "== does not compile"; exit 1; }
for t in explore_count_state explore_the_bound; do
  echo "== $t"; cargo test -p knobas-search --test perf -- --ignored --nocapture --test-threads=1 "$t" > ".scratch/out/$t.log" 2>&1; code=$?
  grep -E 'EXPLAIN|PAGES|SESSION|STATS|BOUND|test result|panicked|^error|differ' ".scratch/out/$t.log"; echo "exit $code"; [ $code = 0 ] || red=1
done
echo "== all $([ $red = 0 ] && echo green || echo RED)"; exit $red
