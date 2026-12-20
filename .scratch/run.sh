#!/usr/bin/env bash
# #3172, throwaway, on the head: the same writers without end, with the CANDIDATE. A fact for the ruling, not to land.
set -uo pipefail
echo "== commit"; git --no-pager log -1 --format='%H %P %s'
python3 - <<'PY' || exit 1
p = 'crates/knobas-sync/src/expired_rows.rs'
s = open(p).read()
old = '  where a.datname = current_database() and a.pid <> pg_backend_pid()\n    and a.xact_start is not null\n    and greatest(age(a.backend_xid), age(a.backend_xmin)) > age($1::bigint::text::xid8::xid)\n  order by greatest(age(a.backend_xid), age(a.backend_xmin)) desc,'
new = '  where (a.datname = current_database() or a.backend_xid is not null) and a.pid <> pg_backend_pid()\n    and a.xact_start is not null\n    and greatest(age(a.backend_xid), case when a.datname = current_database() then age(a.backend_xmin) end) > age($1::bigint::text::xid8::xid)\n  order by greatest(age(a.backend_xid), case when a.datname = current_database() then age(a.backend_xmin) end) desc,'
assert s.count(old) == 1
open(p, "w").write(s.replace(old, new))
PY
export CANDIDATE=1
cat >> crates/knobas-sync/tests/it/marked_pages.rs <<'RS'

/// A transaction that has written, on a connection of its own in another database.
async fn writer_in(there: &knobas_db::embedded::Connector) -> sqlx::PgConnection {
    let mut conn = there.connect().await.unwrap();
    sqlx::raw_sql("begin; insert into knobas.entity (id, kind) values ('open:' || gen_random_uuid(), 'run')")
        .execute(&mut conn)
        .await
        .unwrap();
    conn
}

/// Writers in another database that follow one another without end: the next one is always open before the last one
/// ends. `older` of them are older than the stamps. Four readers here ask without a pause, so that nearly every
/// vacuum meets one, and the tick asks all the time. How many vacuums, and do the marks come while writers go on?
async fn chain(older: usize) -> (Pages, bool) {
    let f = filled("staged-chain", 400).await;
    let there = knobas_db::test_util::scratch_database("staged-chain-writers").await;
    let mut open = std::collections::VecDeque::new();
    for _ in 0..older {
        open.push_back(writer_in(&there).await);
    }
    stamped(&f, 0, 100).await;
    pages(&f).await;
    let over = CancellationToken::new();
    let mut readers = Vec::new();
    for _ in 0..4 {
        let mut reader = f.connector.connect().await.unwrap();
        let over = over.clone();
        readers.push(tokio::spawn(async move {
            while !over.is_cancelled() {
                sqlx::query("select count(*) from knobas.entity, pg_sleep(0.003)")
                    .execute(&mut reader)
                    .await
                    .unwrap();
            }
        }));
    }
    let rows = passes(&f, FEW, CancellationToken::new());
    a_pass(&rows).await;
    println!("CHAIN {older} older, the pass: {:?}, remembered {}", pages(&f).await, rows.held_back());
    for ended in 1..=older + 12 {
        open.push_back(writer_in(&there).await);
        let mut first = open.pop_front().unwrap();
        sqlx::raw_sql("commit").execute(&mut first).await.unwrap();
        sqlx::Connection::close(first).await.unwrap();
        for _ in 0..5 {
            a_tick(&rows).await;
            tokio::time::sleep(Wait::from_millis(5)).await;
        }
        println!(
            "CHAIN {older} older, {ended} ended and {} open: {:?}, remembered {}",
            open.len(),
            pages(&f).await,
            rows.held_back()
        );
    }
    let end = (pages(&f).await, rows.held_back());
    over.cancel();
    for reader in readers {
        reader.await.unwrap();
    }
    for conn in open {
        sqlx::Connection::close(conn).await.unwrap();
    }
    end
}

#[tokio::test(flavor = "multi_thread")]
async fn staged_chain() {
    for older in 1..=3 {
        let (end, remembered) = chain(older).await;
        assert!(!remembered, "nothing is waited for while later writers go on: {end:?}");
        // The fixture's own, the first, one for each older writer, one more.
        assert!(end.vacuums <= 1 + 1 + older as i64 + 1, "{older} older: {end:?}");
        if std::env::var_os("CANDIDATE").is_some() {
            assert_eq!(end.marked, end.all, "{older} older");
        }
    }
}
RS
cargo test -p knobas-sync --test it --no-run > /tmp/build.log 2>&1; code=$?
grep -E -A9 '^error|Executable' /tmp/build.log | head -80; [ $code = 0 ] || { echo "== does not build"; exit 1; }
red=0
for n in 1 2 3 4 5; do
  echo "== time $n"
  cargo test -p knobas-sync --test it -- --nocapture --exact marked_pages::staged_chain > /tmp/o.log 2>&1 || red=1
  grep -E 'CHAIN|panicked|older: Pages|^ +left|^ +right|never|^test result' /tmp/o.log | cut -c1-260
done
echo "== red $red"; exit $red
