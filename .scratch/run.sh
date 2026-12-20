#!/usr/bin/env bash
# #3172, throwaway, on the head: the same long writer with the CANDIDATE. A fact for the ruling, not to land.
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
python3 - <<'PY' || exit 1
p = 'crates/knobas-sync/src/expired_rows.rs'
s = open(p).read()
old = "        let waiting = self.mark(conn, held, vacuumed).await?;\n"
assert s.count(old) == 1
open(p, "w").write(s.replace(old, old + '        eprintln!("REMEMBERS held {held}, now {waiting:?}");\n'))
PY
cat >> crates/knobas-sync/tests/it/marked_pages.rs <<'RS'

/// One writer in another database, open for forty ticks, and `readers` here that ask one short query after the
/// other, with `pause` between them. How many vacuums do the ticks make, and whom does each one remember?
async fn long(what: &str, readers: usize, pause: u64) -> (i64, i64) {
    let f = filled("staged-long", 400).await;
    let there = knobas_db::test_util::scratch_database("staged-long-writer").await;
    let mut writer = there.connect().await.unwrap();
    let id: i32 = sqlx::query_scalar("select pg_backend_pid()").fetch_one(&mut writer).await.unwrap();
    sqlx::raw_sql("begin; insert into knobas.entity (id, kind) values ('open:long', 'run')")
        .execute(&mut writer)
        .await
        .unwrap();
    stamped(&f, 0, 100).await;
    let begun = pages(&f).await.vacuums;
    let over = CancellationToken::new();
    let mut reading = Vec::new();
    let mut pids = Vec::new();
    for _ in 0..readers {
        let mut reader = f.connector.connect().await.unwrap();
        let pid: i32 = sqlx::query_scalar("select pg_backend_pid()").fetch_one(&mut reader).await.unwrap();
        pids.push(pid);
        let over = over.clone();
        reading.push(tokio::spawn(async move {
            while !over.is_cancelled() {
                sqlx::query("select count(*) from knobas.entity, pg_sleep(0.003)")
                    .execute(&mut reader)
                    .await
                    .unwrap();
                if pause > 0 {
                    tokio::time::sleep(Wait::from_millis(pause)).await;
                }
            }
        }));
    }
    println!("LONG {what}: the writer elsewhere is pid {id}, the readers here {pids:?}");
    let rows = passes(&f, FEW, CancellationToken::new());
    a_pass(&rows).await;
    let mut at = Vec::new();
    for tick in 1..=40 {
        a_tick(&rows).await;
        tokio::time::sleep(Wait::from_millis(5)).await;
        if tick % 10 == 0 {
            at.push(pages(&f).await.vacuums - begun);
        }
    }
    let open = pages(&f).await;
    println!("LONG {what}: the passes' vacuums after 10, 20, 30 and 40 ticks: {at:?}, then {open:?}, remembered {}", rows.held_back());
    sqlx::raw_sql("commit").execute(&mut writer).await.unwrap();
    sqlx::Connection::close(writer).await.unwrap();
    for _ in 0..5 {
        a_tick(&rows).await;
        tokio::time::sleep(Wait::from_millis(5)).await;
    }
    let end = pages(&f).await;
    println!("LONG {what}, the writer over and five ticks: {end:?}, remembered {}", rows.held_back());
    over.cancel();
    for one in reading {
        one.await.unwrap();
    }
    (open.vacuums - begun, end.all - end.marked)
}

#[tokio::test(flavor = "multi_thread")]
async fn staged_long() {
    let none = long("nobody asks", 0, 0).await;
    let four = long("four readers without a pause", 4, 0).await;
    let one = long("one reader, 10 ms between its queries", 1, 10).await;
    println!("LONG vacuums while the writer was open, and pages unmarked at the end: {none:?} {four:?} {one:?}");
}
RS
cargo test -p knobas-sync --test it --no-run > /tmp/build.log 2>&1; code=$?
grep -E -A9 '^error|Executable' /tmp/build.log | head -80; [ $code = 0 ] || { echo "== does not build"; exit 1; }
red=0
for n in 1 2 3; do
  echo "== time $n"
  cargo test -p knobas-sync --test it -- --nocapture --exact marked_pages::staged_long > /tmp/o.log 2>&1 || red=1
  grep -E '^LONG|panicked|^test result' /tmp/o.log | cut -c1-260
  echo "-- what the passes remembered, how often: first of all three cases, in order"
  grep -oE 'REMEMBERS held (true|false), now (None|Some\((OneMore|For \{ by: \([0-9]+))' /tmp/o.log | uniq -c | head -90
done
echo "== red $red"; exit $red
