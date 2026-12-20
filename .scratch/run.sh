#!/usr/bin/env bash
# #3172, throwaway, on the head: the two red tests with a watch and the stamps' id, twelve tests at once, forty times, runner 2 of four. Ends green.
set -uo pipefail
echo "== commit"; git --no-pager log -1 --format='%H %P %s'
cat >> crates/knobas-sync/tests/it/marked_pages.rs <<'RS'

/// Who has an id, anywhere on the server, or a snapshot in this database, while the pass's vacuum waits or works.
/// Asked from the maintenance database, so the asking holds nothing back here.
const WHO: &str = "with v as (select pid, query_start, coalesce(wait_event_type, '') = 'Lock' as waits
                     from pg_stat_activity
                    where datname = $1 and state = 'active' and query like 'vacuum (analyze) sync.item%'
                    order by query_start limit 1)
  select format('vacuum of %s %s | %s | pid %s | %s | id %s | xmin %s | %s',
                to_char(v.query_start, 'HH24:MI:SS.MS'), case when v.waits then 'waiting' else 'working' end,
                case when a.datname = $1 then 'THIS database' else 'other database ' || coalesce(a.datname::text, '-') end,
                a.pid, a.backend_type, coalesce(a.backend_xid::text, '-'), coalesce(a.backend_xmin::text, '-'),
                left(regexp_replace(a.query, '[[:space:]]+', ' ', 'g'), 60))
    from v, pg_stat_activity a
   where a.pid <> v.pid and a.pid <> pg_backend_pid()
     and (a.backend_xid is not null or (a.datname = $1 and a.backend_xmin is not null))";

struct Watch {
    over: CancellationToken,
    seen: tokio::task::JoinHandle<Vec<String>>,
}

async fn watched(f: &Fixture) -> Watch {
    let database = f.connector.database().expect("a database").to_owned();
    let mut there = f.connector.with_database("postgres").connect().await.unwrap();
    let over = CancellationToken::new();
    let seen = tokio::spawn({
        let over = over.clone();
        async move {
            let mut seen: Vec<String> = Vec::new();
            while !over.is_cancelled() {
                let now: Result<Vec<String>, sqlx::Error> = sqlx::query_scalar(WHO)
                    .bind(database.as_str())
                    .fetch_all(&mut there)
                    .await;
                for one in now.unwrap_or_else(|error| vec![format!("the watch failed: {error}")]) {
                    if !seen.contains(&one) {
                        seen.push(one);
                    }
                }
                tokio::time::sleep(Wait::from_millis(1)).await;
            }
            seen
        }
    });
    Watch { over, seen }
}

impl Watch {
    async fn print(self, what: &str) {
        self.over.cancel();
        for one in self.seen.await.unwrap() {
            println!("WATCH {what}: {one}");
        }
    }
}

/// Whose transactions wrote the rows that are in `sync.item` now, and how many rows each.
async fn whose_rows(f: &Fixture, what: &str) {
    let rows: Vec<(String, i64)> = sqlx::query_as(
        "select xmin::text, count(*) from sync.item group by 1 order by 2 desc limit 5",
    )
    .fetch_all(&f.pool)
    .await
    .unwrap();
    println!("WATCH {what}: the rows were written by {rows:?}, {:?}", pages(f).await);
}
RS
python3 - <<'PY' || exit 1
p = 'crates/knobas-sync/tests/it/marked_pages.rs'
s = open(p).read()
def within(name, pairs):
    global s
    i = s.index("async fn " + name + "(")
    j = s.index("\n}\n", i)
    b = s[i:j]
    for old, new in pairs:
        assert b.count(old) == 1, (name, old)
        b = b.replace(old, new)
    s = s[:i] + b + s[j:]
def watched(name, label, shown, check, bad):
    fill = f'    let f = filled("{label}", 2_600).await;\n'
    within(name, [
        (fill, fill + "    let watch = watched(&f).await;\n"),
        (check, "    if " + bad + " {\n        watch.print(\"" + shown + "\").await;\n        whose_rows(&f, \"" + shown + "\").await;\n    }\n" + check),
    ])
watched("the_tick_makes_the_one_more_try_and_rests", "marks-once-more", "once more",
        '    assert!(after.whole() && after.vacuums == 3, "{after:?}");\n', "!after.whole()")
watched("a_run_is_over_before_its_pages_are_marked", "marks-behind", "a run is over",
        '    assert!(after.all - after.marked < FEW.at_least, "{after:?}");\n', "after.all - after.marked >= FEW.at_least")
open(p, "w").write(s)
PY
cargo test -p knobas-sync --test it --no-run > /tmp/build.log 2>&1; code=$?
grep -E -A9 '^error|Executable' /tmp/build.log | head -80; [ $code = 0 ] || { echo "== does not build"; exit 1; }
red=0
for n in $(seq 40); do
  if cargo test -p knobas-sync --test it -- marked_pages --test-threads=12 > /tmp/o.log 2>&1; then continue; fi
  red=$((red+1)); echo "-- time $n: $(grep '^test result' /tmp/o.log | cut -c1-60)"
  grep -E '^test .* FAILED|panicked|Pages \{|never' /tmp/o.log | cut -c1-240
  grep -E '^WATCH' /tmp/o.log | cut -c1-260 | head -80
done
echo "== red $red times of 40"
