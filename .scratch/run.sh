#!/usr/bin/env bash
# #3172: the reds of 50603590586 and 50603588969. The test acts exactly between Parse and Execute of the query it takes for open. With the old condition it has to
# see (200, 2) or (200, 3), with the new one (0, 2) and (0, 3). And how often parsing alone looks like an open query.
set -uo pipefail
echo "== commit"; git --no-pager log -1 --format='%H %P %s'
cat > /tmp/staged.rs <<'RS'
    if CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed).to_string() == std::env::var("AT").unwrap() {
        const HAD: &str = "select exists(select from pg_stat_activity
          where pid = $1 and backend_xmin is not null and query like '%pg_sleep%')";
        const SLEEPS: &str = "select exists(select from pg_stat_activity
          where pid = $1 and backend_xmin is not null and wait_event = 'PgSleep')";
        const TEXT: &str = "select pg_sleep(600) from (select count(*) from public.gate) g";
        async fn says(asks: &mut sqlx::PgConnection, pid: i32, sql: &'static str) -> bool {
            sqlx::query_scalar(sql).bind(pid).fetch_one(asks).await.unwrap()
        }
        async fn until(asks: &mut sqlx::PgConnection, pid: i32, sql: &'static str) {
            tokio::time::timeout(PATIENCE, async {
                while !says(asks, pid, sql).await {
                    tokio::time::sleep(Wait::from_millis(10)).await;
                }
            })
            .await
            .unwrap();
        }
        let old = std::env::var("STAGE").unwrap() == "old";
        execute(f, "create table public.gate (a int)").await;
        let mut gate = f.pool.begin().await.unwrap();
        sqlx::query("lock table public.gate in access exclusive mode").execute(&mut *gate).await.unwrap();
        let (parsed, is_parsed) = tokio::sync::oneshot::channel::<()>();
        let (go, gone) = tokio::sync::oneshot::channel::<()>();
        let query = tokio::spawn(async move {
            sqlx::Executor::prepare(&mut reader, sqlx::SqlSafeStr::into_sql_str(TEXT)).await.unwrap();
            parsed.send(()).unwrap();
            gone.await.unwrap();
            sqlx::query(TEXT).execute(&mut reader).await
        });
        until(&mut asks, pid, HAD).await;
        println!("GAP while it parses: old condition {}, new {}", says(&mut asks, pid, HAD).await, says(&mut asks, pid, SLEEPS).await);
        gate.rollback().await.unwrap();
        is_parsed.await.unwrap();
        println!("GAP between Parse and Execute: old condition {}, new {}", says(&mut asks, pid, HAD).await, says(&mut asks, pid, SLEEPS).await);
        let mut go = Some(go);
        if !old {
            // The new condition has not been true yet, so the test goes on waiting and the query begins.
            go.take().unwrap().send(()).unwrap();
            until(&mut asks, pid, SLEEPS).await;
        }
        // The old one was true while it parsed, so the test goes on here, in the gap.
        holder.rollback().await.unwrap();
        tokio::time::timeout(PATIENCE, rows.idle()).await.expect("a pass ends");
        if let Some(go) = go.take() {
            go.send(()).unwrap();
            until(&mut asks, pid, SLEEPS).await;
        }
        let open = says(&mut asks, pid, if old { HAD } else { SLEEPS }).await;
        println!("GAP after the pass: the condition says the query was open {open}");
        assert!(open, "the query was open for the whole vacuum");
        sqlx::query("select pg_cancel_backend($1)").bind(pid).execute(&mut asks).await.unwrap();
        query.await.unwrap().expect_err("the query ends by being cancelled");
        return;
    }
RS
cat > /tmp/often.rs <<'RS'

/// No query runs here, only parsing: how often does a look take it for an open query?
#[tokio::test(flavor = "multi_thread")]
async fn how_often_parsing_looks_open() {
    let f = filled("marks-parse", 400).await;
    let mut asks = f.connector.with_database("postgres").connect().await.unwrap();
    let mut reader = f.connector.connect().await.unwrap();
    let pid: i32 = sqlx::query_scalar("select pg_backend_pid()").fetch_one(&mut reader).await.unwrap();
    let over = CancellationToken::new();
    let parsing = tokio::spawn({
        let over = over.clone();
        async move {
            for n in 0..20_000 {
                let sql = sqlx::AssertSqlSafe(format!("select pg_sleep(600) /* {n} */"));
                sqlx::Executor::prepare(&mut reader, sqlx::SqlSafeStr::into_sql_str(sql)).await.unwrap();
            }
            over.cancel();
        }
    });
    let (mut looks, mut had, mut slept) = (0, 0, 0);
    while !over.is_cancelled() {
        let (a, b): (bool, bool) = sqlx::query_as(
            "select coalesce(bool_or(backend_xmin is not null and query like '%pg_sleep%'), false),
                    coalesce(bool_or(backend_xmin is not null and wait_event = 'PgSleep'), false)
               from pg_stat_activity where pid = $1",
        )
        .bind(pid)
        .fetch_one(&mut asks)
        .await
        .unwrap();
        looks += 1;
        had += i32::from(a);
        slept += i32::from(b);
    }
    parsing.await.unwrap();
    println!("GAP of {looks} looks at 20000 statements parsed and never run: open by the old condition {had}, by the new {slept}");
    assert_eq!(slept, 0);
}
RS
python3 - <<'PY' || exit 1
p = "crates/knobas-sync/tests/it/marked_pages.rs"
s = open(p).read()
i = s.index("async fn a_vacuum_beside_a_query(")
at = "    let query = tokio::spawn(async move {\n"
j = s.index(at, i)
s = s[:j] + open("/tmp/staged.rs").read() + s[j:]
s = s.replace("/// One pass whose vacuum begins while a query is open", "static CALLS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);\n\n/// One pass whose vacuum begins while a query is open", 1)
s += open("/tmp/often.rs").read()
assert s.count("static CALLS") == 1
open(p, "w").write(s)
PY
export CARGO_TERM_COLOR=never
cargo test -p knobas-sync --test it --no-run > /tmp/build.log 2>&1 || { echo "== DOES NOT BUILD"; grep -vE '^ *(Compiling|Downloading|Downloaded) ' /tmp/build.log | head -200; exit 1; }
grep Executable /tmp/build.log
bad=0
for n in 1 2 3; do for at in 0 1; do for which in old new; do
  AT=$at STAGE=$which cargo test -p knobas-sync --test it -- --nocapture --exact marked_pages::marks_beside_a_writer_elsewhere > /tmp/o.log 2>&1; code=$?
  echo "== the $which condition, the gap at vacuum $((at+1)), time $n: exit $code"; grep -E '^GAP|panicked|^  left|^ right|^test result' /tmp/o.log | cut -c1-200
  if [ $which = new ]; then [ $code = 0 ] || bad=1; else grep -q "^  left: (200, $((at+2)))" /tmp/o.log || bad=1; fi
done; done; done
cargo test -p knobas-sync --test it -- --nocapture --exact marked_pages::how_often_parsing_looks_open > /tmp/o.log 2>&1 || bad=1
grep -E '^GAP|panicked|^test result' /tmp/o.log | cut -c1-200
echo "== bad $bad"; exit $bad
