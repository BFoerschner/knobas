#!/usr/bin/env bash
# #3115: what migration 0123 costs the first start at 302,000 items, against Fable's 2 s: one mirror after another, on a
# server with the app's settings, nothing else running. And the size of a search's future, before any clock runs.
set -o pipefail
mkdir -p .scratch/out
export CARGO_TERM_COLOR=never
cat > /tmp/build.rs <<'RS'

/// The first start after the upgrade: migration 0123 through the app's own migrator, on a server with the app's own
/// settings (`fsync` on, 256 MB of shared buffers), once cold and three times warm.
async fn build_0123(label: &str, orchestra: bool, sources: &[(&str, i64, i64)]) {
    let dir = tempfile::tempdir().unwrap();
    let cfg = knobas_db::embedded::DbConfig { root_dir: dir.path().to_path_buf(), existing_url: None };
    let unhurried = async |db: &knobas_db::embedded::EmbeddedDb| -> PgPool {
        sqlx::postgres::PgPoolOptions::new().max_connections(2)
            .connect_with((*db.pool().connect_options()).clone().options([("statement_timeout", "0")])).await.unwrap()
    };
    let without = async |pool: &PgPool| {
        sqlx::query("drop index sync.item_named_idx").execute(pool).await.unwrap();
        sqlx::query("delete from public._sqlx_migrations where version = 123").execute(pool).await.unwrap();
    };
    let db = knobas_db::embedded::EmbeddedDb::start(cfg.clone()).await.unwrap();
    let pool = unhurried(&db).await;
    knobas_db::migrate::run(&pool).await.unwrap();
    if orchestra { testing::seed_orchestra(&pool, 302_000).await.unwrap(); }
    for (source, items, named) in sources { seed(&pool, source, *items, *named).await; }
    sqlx::query("vacuum (analyze)").execute(&pool).await.unwrap();
    let (rows, named, pages): (i64, i64, i64) = sqlx::query_as("select count(*), count(nullif(author, '')), pg_relation_size('sync.item') / 8192 from sync.item").fetch_one(&pool).await.unwrap();
    for name in ["fsync", "shared_buffers", "maintenance_work_mem", "max_parallel_maintenance_workers"] {
        let value: String = sqlx::query_scalar("select current_setting($1)").bind(name).fetch_one(&pool).await.unwrap();
        println!("INDEX {label}: {name}={value}");
    }
    println!("INDEX {label}: rows={rows} named={named} heap pages={pages}");
    without(&pool).await;
    pool.close().await;
    db.stop().await.unwrap();
    let dropped = std::process::Command::new("sudo").args(["sh", "-c", "sync; echo 3 > /proc/sys/vm/drop_caches"]).status().is_ok_and(|s| s.success());
    let db = knobas_db::embedded::EmbeddedDb::start(cfg).await.unwrap();
    let pool = unhurried(&db).await;
    let timed = async |what: &str| {
        let at = std::time::Instant::now();
        knobas_db::migrate::run(&pool).await.unwrap();
        println!("INDEX {label}: {what}: {} ms", at.elapsed().as_millis());
    };
    timed(if dropped { "migration 0123, cold (server restarted, the system's cache dropped)" } else { "migration 0123, server restarted, the system's cache NOT dropped" }).await;
    for round in 1..=3 {
        without(&pool).await;
        timed(&format!("migration 0123, warm {round}")).await;
    }
    timed("nothing pending").await;
    sqlx::query("drop index sync.item_named_idx").execute(&pool).await.unwrap();
    let one = one_connection(&pool, "auto").await;
    sqlx::query("set max_parallel_maintenance_workers = 0").execute(&one).await.unwrap();
    touched(&one).await;
    let before = touched(&one).await;
    let at = std::time::Instant::now();
    sqlx::query("create index item_named_idx on sync.item (source_id, kind, item_updated_at desc nulls last, entity_id) where nullif(author, '') is not null").execute(&one).await.unwrap();
    let ms = at.elapsed().as_millis();
    let buffers = touched(&one).await - before;
    let bytes: i64 = sqlx::query_scalar("select pg_relation_size('sync.item_named_idx')").fetch_one(&one).await.unwrap();
    println!("INDEX {label}: alone with no worker: {ms} ms, {buffers} buffers, the index {bytes} bytes");
    one.close().await;
    pool.close().await;
    db.stop().await.unwrap();
}

#[tokio::test]
#[ignore = "exploration"]
async fn build_where_nobody_is_named() { build_0123("nobody", false, &[("nobody", 302_000, 0)]).await; }

#[tokio::test]
#[ignore = "exploration"]
async fn build_where_everybody_is_named() { build_0123("everybody", false, &[("named", 302_000, 302_000)]).await; }

#[tokio::test]
#[ignore = "exploration"]
async fn build_for_an_orchestra_beside_tickets() { build_0123("orchestra and tickets", true, &[("tickets", 40_000, 40_000)]).await; }

#[tokio::test]
#[ignore = "exploration"]
async fn size_of_the_search_futures() {
    let pool = sqlx::postgres::PgPoolOptions::new().connect_lazy("postgres://knobas@127.0.0.1:1/knobas").unwrap();
    let searcher = knobas_search::Searcher::new(pool).with_picker(knobas_search::picker::Picker::default());
    let search = std::mem::size_of_val(&searcher.search(knobas_search::SearchQuery { titles: false, raw: "p".to_owned(), limit: 40, filters: knobas_search::SearchFilters::default() }));
    let docs = std::mem::size_of_val(&searcher.page_search("p", None, 40));
    println!("FUTURE search={search} docs={docs} most={}", knobas_search::FUTURE_MOST);
    assert!(search <= knobas_search::FUTURE_MOST && docs <= knobas_search::FUTURE_MOST);
}
RS
red=0; ran=0
part() { echo "== $1"; shift; "$@"; code=$?; ran=$((ran + 1)); echo "exit $code"; [ $code = 0 ] || red=1; }
cat /tmp/build.rs >> crates/knobas-search/tests/it/coverage_looks.rs
nproc; free -m | head -2; df -h . | tail -1
echo "== build"; cargo test -p knobas-search --test it --no-run || { echo "NOT BUILT, nothing below would mean anything"; exit 1; }
part "the futures" cargo test -p knobas-search --test it -- --ignored --nocapture size_of_the_search_futures
part "nobody named" cargo test -p knobas-search --test it -- --ignored --nocapture build_where_nobody_is_named
part "everybody named" cargo test -p knobas-search --test it -- --ignored --nocapture build_where_everybody_is_named
part "an Orchestra beside tickets" cargo test -p knobas-search --test it -- --ignored --nocapture build_for_an_orchestra_beside_tickets
[ $ran = 4 ] || { echo "$ran of 4 parts ran"; red=1; }
echo "== $ran of 4 parts ran, all $([ $red = 0 ] && echo green || echo RED)"; exit $red
