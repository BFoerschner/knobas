#!/usr/bin/env bash
# #3172, throwaway, on the head: the same with a CANDIDATE that waits for another database's writer too. A fact for the ruling, not to land.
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

/// A writer in another database of the server, a query in this one that begins after the pass asked who is open and
/// before its vacuum begins, then the pass and the tick. The table's lock sets the order, so no clock decides.
async fn staged(what: &str, writer: bool, query: bool) -> (Pages, bool, Pages, Pages) {
    let f = filled("staged-order", 400).await;
    let there = knobas_db::test_util::scratch_database("staged-writer").await;
    let mut other = there.connect().await.unwrap();
    if writer {
        sqlx::raw_sql("begin; insert into knobas.entity (id, kind) values ('open:other', 'run')")
            .execute(&mut other)
            .await
            .unwrap();
    }
    stamped(&f, 0, 100).await;
    let ids: String = sqlx::query_scalar(
        "select format('stamped by %s, next id %s', (select xmin::text from sync.item limit 1),
                       pg_snapshot_xmax(pg_current_snapshot())::text)",
    )
    .fetch_one(&f.pool)
    .await
    .unwrap();
    println!("STAGED {what}: {ids}, before {:?}", pages(&f).await);
    let mut asks = f.connector.with_database("postgres").connect().await.unwrap();
    let rows = passes(&f, FEW, CancellationToken::new());
    let watch = watched(&f).await;
    let candidate = std::env::var_os("CANDIDATE").is_some();
    for turn in ["the pass", "the tick"] {
        if turn == "the tick" && !rows.held_back() {
            println!("STAGED {what}, {turn}: nothing is remembered, so it asks for nothing");
            break;
        }
        if turn == "the tick" && candidate {
            for _ in 0..3 {
                a_tick(&rows).await;
            }
            println!("STAGED {what}, three ticks: {:?}, remembered {}", pages(&f).await, rows.held_back());
            break;
        }
        let holder = held(&f).await;
        if turn == "the pass" {
            rows.request();
        } else {
            rows.request_held_back();
        }
        answers(&f, 1, VACUUM_WAITS).await;
        let mut reading = None;
        if query {
            let mut reader = f.connector.connect().await.unwrap();
            let pid: i32 = sqlx::query_scalar("select pg_backend_pid()")
                .fetch_one(&mut reader)
                .await
                .unwrap();
            let read = tokio::spawn(async move {
                sqlx::query("select pg_sleep(1.5), (select count(*) from knobas.entity)")
                    .execute(&mut reader)
                    .await
                    .unwrap();
            });
            tokio::time::timeout(PATIENCE, async {
                while !sqlx::query_scalar::<_, bool>(
                    "select exists(select from pg_stat_activity where pid = $1 and state = 'active'
                        and backend_xmin is not null and query like '%pg_sleep%')",
                )
                .bind(pid)
                .fetch_one(&mut asks)
                .await
                .unwrap()
                {
                    tokio::time::sleep(Wait::from_millis(5)).await;
                }
            })
            .await
            .expect("the query has its snapshot");
            reading = Some((pid, read));
        }
        holder.rollback().await.unwrap();
        tokio::time::timeout(PATIENCE, rows.idle()).await.expect("a pass ends");
        if let Some((pid, read)) = reading {
            let open: bool = sqlx::query_scalar(
                "select exists(select from pg_stat_activity where pid = $1 and backend_xmin is not null)",
            )
            .bind(pid)
            .fetch_one(&mut asks)
            .await
            .unwrap();
            println!("STAGED {what}, {turn}: the query was open until the pass ended: {open}");
            assert!(open, "the staging missed");
            read.await.unwrap();
        }
        println!("STAGED {what}, {turn}: {:?}, remembered {}", pages(&f).await, rows.held_back());
    }
    let (end, remembered) = (pages(&f).await, rows.held_back());
    if writer {
        sqlx::raw_sql("commit").execute(&mut other).await.unwrap();
    }
    for _ in 0..3 {
        a_tick(&rows).await;
    }
    let ticked = pages(&f).await;
    println!("STAGED {what}, the writer over, three ticks: {ticked:?}, remembered {}", rows.held_back());
    a_pass(&rows).await;
    let run = pages(&f).await;
    println!("STAGED {what}, the next run's end: {run:?}");
    watch.print(what).await;
    sqlx::Connection::close(other).await.unwrap();
    (end, remembered, ticked, run)
}

#[tokio::test(flavor = "multi_thread")]
async fn staged_in_order() {
    let all = |p: Pages| p.marked == p.all;
    let (end, remembered, ..) = staged("the query alone", false, true).await;
    assert!(all(end) && !remembered);
    let (end, remembered, ..) = staged("the writer alone", true, false).await;
    assert!(all(end) && !remembered);
    let (end, remembered, ticked, run) = staged("writer and query", true, true).await;
    assert_eq!(end.marked, 0);
    if std::env::var_os("CANDIDATE").is_some() {
        assert!(remembered && all(ticked));
    } else {
        assert!(!remembered && ticked.marked == 0);
    }
    assert!(all(run));
}

/// Twenty rounds with nothing put in order: short queries of this database, one after the other with `pause`
/// between them, beside the pass and the ticks. How often every page is marked, how often not and somebody is
/// still waited for, and how often not and nothing is remembered.
async fn rounds(what: &str, writer: bool, pause: Option<u64>) -> (u32, u32, u32) {
    let f = filled("staged-rounds", 2_600).await;
    let there = knobas_db::test_util::scratch_database("staged-writers").await;
    let mut other = there.connect().await.unwrap();
    pages(&f).await;
    let (mut marked, mut waited, mut left) = (0, 0, 0);
    for _ in 0..20 {
        if writer {
            sqlx::raw_sql("begin; insert into knobas.entity (id, kind) values ('open:' || gen_random_uuid(), 'run')")
                .execute(&mut other)
                .await
                .unwrap();
        }
        stamped(&f, 0, 100).await;
        let rows = passes(&f, FEW, CancellationToken::new());
        let over = CancellationToken::new();
        let mut reading = None;
        if let Some(pause) = pause {
            let mut reader = f.connector.connect().await.unwrap();
            let over = over.clone();
            reading = Some(tokio::spawn(async move {
                while !over.is_cancelled() {
                    sqlx::query(
                        "select s.vacuum_count, m.all_visible from pg_class c join pg_stat_user_tables s on s.relid = c.oid,
                                lateral pg_visibility_map_summary(c.oid::regclass) m where c.oid = 'sync.item'::regclass",
                    )
                    .execute(&mut reader)
                    .await
                    .unwrap();
                    if pause > 0 {
                        tokio::time::sleep(Wait::from_millis(pause)).await;
                    }
                }
            }));
        }
        a_pass(&rows).await;
        for _ in 0..10 {
            if !rows.held_back() {
                break;
            }
            tokio::time::sleep(Wait::from_millis(20)).await;
            a_tick(&rows).await;
        }
        let remembered = rows.held_back();
        over.cancel();
        if let Some(reading) = reading {
            reading.await.unwrap();
        }
        let now = pages(&f).await;
        if now.marked == now.all {
            marked += 1;
        } else if remembered {
            waited += 1;
        } else {
            left += 1;
        }
        if writer {
            sqlx::raw_sql("commit").execute(&mut other).await.unwrap();
        }
        tokio::time::timeout(PATIENCE, async {
            loop {
                execute(&f, "vacuum (analyze, index_cleanup on) sync.item").await;
                let now = pages(&f).await;
                if now.marked == now.all {
                    break;
                }
            }
        })
        .await
        .expect("the next round begins with every page marked");
    }
    println!("ROUNDS {what}: every page marked {marked}, still waiting {waited}, unmarked and nothing remembered {left}");
    sqlx::Connection::close(other).await.unwrap();
    (marked, waited, left)
}

#[tokio::test(flavor = "multi_thread")]
async fn staged_freely() {
    let alone = rounds("the writer alone", true, None).await;
    let queries = rounds("queries without a pause alone", false, Some(0)).await;
    let dense = rounds("the writer and queries without a pause", true, Some(0)).await;
    let polls = rounds("the writer and a query every 10 ms, as the red tests ask", true, Some(10)).await;
    assert_eq!((alone.0, queries.0), (20, 20), "the controls");
    if std::env::var_os("CANDIDATE").is_some() {
        assert_eq!((dense.2, polls.2), (0, 0));
    } else {
        assert!(dense.2 > 0, "it never came");
    }
}
RS
cargo test -p knobas-sync --test it --no-run > /tmp/build.log 2>&1; code=$?
grep -E -A9 '^error|Executable' /tmp/build.log | head -80; [ $code = 0 ] || { echo "== does not build"; exit 1; }
red=0
for n in 1 2 3 4 5; do
  echo "== in order, time $n"
  cargo test -p knobas-sync --test it -- --nocapture --exact marked_pages::staged_in_order > /tmp/o.log 2>&1 || red=1
  grep -E 'STAGED|WATCH|panicked|^ +left|^ +right|never|^test result' /tmp/o.log | cut -c1-330
done
for n in 1 2 3; do
  echo "== freely, time $n"
  cargo test -p knobas-sync --test it -- --nocapture --exact marked_pages::staged_freely > /tmp/o.log 2>&1 || red=1
  grep -E 'ROUNDS|panicked|^ +left|^ +right|never|^test result' /tmp/o.log | cut -c1-330
done
echo "== red $red"; exit $red
