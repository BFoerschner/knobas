//! The pass behind a run marks `sync.item`'s pages all visible again (#3172).
//!
//! A run stamps every row it saw, and the stamp takes the mark off the row's
//! page. Autovacuum gives it back only once a fifth of the table is dead, which
//! a reader or the next run prevents by clearing dead rows away. Each test has a
//! database of its own with autovacuum off on `sync.item`, and asks the catalog
//! and the visibility map, never a clock.

use std::sync::Arc;
use std::time::Duration as Wait;

use knobas_sync::analyze::Analyzer;
use knobas_sync::expired_rows::{ExpiredRows, MARK_LIMIT, MarkLimit};
use knobas_sync::run_log::SyncTrigger;
use knobas_sync::scheduler::SchedulerTiming;
use tokio_util::sync::CancellationToken;

use super::expired_rows::{Conns, PATIENCE, a_pass_of, scheduler, scheduler_that};
use super::expiry::{Fixture, run};

/// Small enough for the small tables here. The share is the app's.
const FEW: MarkLimit = MarkLimit {
    at_least: 10,
    ..MARK_LIMIT
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, sqlx::FromRow)]
struct Pages {
    /// All of the file.
    all: i64,
    /// What the visibility map marks, which a scan asks.
    marked: i64,
    /// What the planner counts on.
    known: i64,
    /// Rows written since the last analyze: past a tenth, autovacuum owes one.
    unanalyzed: i64,
    vacuums: i64,
}

async fn pages(f: &Fixture) -> Pages {
    execute(f, "create extension if not exists pg_visibility").await;
    sqlx::query_as(
        "select pg_relation_size(c.oid) / current_setting('block_size')::bigint as all,
                m.all_visible as marked, c.relallvisible::bigint as known,
                s.n_mod_since_analyze as unanalyzed,
                s.vacuum_count as vacuums
           from pg_class c
           join pg_stat_user_tables s on s.relid = c.oid,
                lateral pg_visibility_map_summary(c.oid::regclass) m
          where c.oid = 'sync.item'::regclass",
    )
    .fetch_one(&f.pool)
    .await
    .unwrap()
}

impl Pages {
    /// Every page marked, the planner knows it, and no analyze is owed.
    fn whole(self) -> bool {
        self.marked == self.all && self.known == self.all && self.unanalyzed == 0
    }
}

async fn execute(f: &Fixture, sql: &'static str) {
    written(f, sqlx::query(sql)).await;
}

/// `write` made, and its counts handed over with it. A backend keeps them back for
/// up to a second, and what came after an analyze would read as written since.
async fn written(
    f: &Fixture,
    write: sqlx::query::Query<'_, sqlx::Postgres, sqlx::postgres::PgArguments>,
) {
    let mut conn = f.pool.acquire().await.unwrap();
    write.execute(&mut *conn).await.unwrap();
    sqlx::query("select pg_stat_force_next_flush()")
        .execute(&mut *conn)
        .await
        .unwrap();
}

/// `items` mirrored items, about two a page, every page marked.
async fn filled(label: &str, items: i32) -> Fixture {
    let f = Fixture::alone(label).await;
    // On every table: an analyze of autovacuum's of any of them is a transaction
    // in this database too, and may hold a vacuum back.
    execute(
        &f,
        "do $$ declare t text; begin
           for t in select format('%I.%I', schemaname, tablename) from pg_tables
                     where schemaname in ('knobas', 'sync')
           loop execute 'alter table ' || t || ' set (autovacuum_enabled = false)'; end loop;
         end $$",
    )
    .await;
    for sql in [
        "insert into knobas.entity (id, kind) select 'm:' || g, 'run' from generate_series(1, $1) g",
        "insert into sync.item (entity_id, source_id, kind, title, payload)
         select 'm:' || g, 'm', 'run', 'm:' || g, jsonb_build_object('pad', repeat('x', 1500))
           from generate_series(1, $1) g",
    ] {
        written(&f, sqlx::query(sql).bind(items)).await;
    }
    execute(&f, "vacuum (analyze, index_cleanup on) sync.item").await;
    f
}

/// What a run does to the rows it saw unchanged, on the pages from the `from`th
/// to the `to`th hundredth of the file.
async fn stamped(f: &Fixture, from: i64, to: i64) {
    let file = all(f).await;
    written(
        f,
        sqlx::query(
            "update sync.item set synced_at = timestamptz '2026-12-20T12:00:00Z'
              where (ctid::text::point)[0] * 100 >= $1 * $3
                and (ctid::text::point)[0] * 100 < $2 * $3",
        )
        .bind(from)
        .bind(to)
        .bind(file),
    )
    .await;
}

async fn all(f: &Fixture) -> i64 {
    sqlx::query_scalar(
        "select pg_relation_size('sync.item') / current_setting('block_size')::bigint",
    )
    .fetch_one(&f.pool)
    .await
    .unwrap()
}

/// A transaction that has written, as a run's is from its first batch on.
async fn open_run(f: &Fixture) -> sqlx::Transaction<'static, sqlx::Postgres> {
    let mut run = f.pool.begin().await.unwrap();
    sqlx::query(
        "insert into knobas.entity (id, kind) values ('open:' || gen_random_uuid(), 'run')",
    )
    .execute(&mut *run)
    .await
    .unwrap();
    run
}

/// Somebody who keeps every vacuum and analyze off `sync.item`, and no writer.
async fn held(f: &Fixture) -> sqlx::Transaction<'static, sqlx::Postgres> {
    let mut holder = f.pool.begin().await.unwrap();
    sqlx::query("lock table sync.item in share update exclusive mode")
        .execute(&mut *holder)
        .await
        .unwrap();
    holder
}

const VACUUM_WAITS: &str = "select $1 > 0 and exists(select from pg_stat_activity
  where datname = current_database() and wait_event_type = 'Lock'
    and query like 'vacuum%')";

/// Until `sql` answers yes for `id`.
async fn answers(f: &Fixture, id: i64, sql: &'static str) {
    tokio::time::timeout(PATIENCE, async {
        while !sqlx::query_scalar::<_, bool>(sql)
            .bind(id)
            .fetch_one(&f.pool)
            .await
            .unwrap()
        {
            tokio::time::sleep(Wait::from_millis(10)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("never: {sql}"));
}

fn passes(f: &Fixture, limit: MarkLimit, quit: CancellationToken) -> ExpiredRows {
    let connections: Arc<dyn knobas_sync::scheduler::RunConnections> =
        Arc::new(Conns(f.connector.clone()));
    ExpiredRows::with_mark_limit(
        Arc::clone(&connections),
        Analyzer::new(connections),
        quit,
        limit,
    )
}

async fn a_pass(rows: &ExpiredRows) {
    rows.request();
    tokio::time::timeout(PATIENCE, rows.idle())
        .await
        .expect("a pass ends");
}

/// A scheduler that looks at once and often.
const QUICK: SchedulerTiming = SchedulerTiming {
    startup_delay: Wait::from_millis(10),
    tick: Wait::from_millis(20),
    shutdown_grace: Wait::from_secs(10),
};

/// How often the search copies were vacuumed, and how many dead rows they hold.
async fn copies(f: &Fixture) -> (i64, i64) {
    sqlx::query_as(
        "select vacuum_count, n_dead_tup from pg_stat_user_tables
          where relid = 'sync.item_search'::regclass",
    )
    .fetch_one(&f.pool)
    .await
    .unwrap()
}

/// What the scheduler's tick asks for, over and done.
async fn a_tick(rows: &ExpiredRows) {
    rows.request_held_back();
    tokio::time::timeout(PATIENCE, rows.idle())
        .await
        .expect("a pass ends");
}

/// Ticks until nothing is waited for.
async fn no_longer_held_back(rows: &ExpiredRows) {
    tokio::time::timeout(PATIENCE, async {
        while rows.held_back() {
            a_tick(rows).await;
            tokio::time::sleep(Wait::from_millis(10)).await;
        }
    })
    .await
    .expect("whoever held the marks back is over");
}

/// **Small runs add up**, though each of them alone is under the limit and
/// neither leaves enough dead for autovacuum. Only `sync.item` is vacuumed.
#[tokio::test(flavor = "multi_thread")]
async fn what_small_runs_unmarked_adds_up_to_a_vacuum() {
    let f = filled("marks-add-up", 400).await;
    let before = copies(&f).await.0;
    let rows = passes(
        &f,
        MarkLimit {
            at_least: all(&f).await / 5,
            ..MARK_LIMIT
        },
        CancellationToken::new(),
    );
    stamped(&f, 0, 15).await;
    a_pass(&rows).await;
    let one = pages(&f).await;
    assert!(
        one.vacuums == 1 && one.marked < one.all,
        "one run's fifteen hundredths are under the limit: {one:?}"
    );
    stamped(&f, 15, 30).await;
    a_pass(&rows).await;
    no_longer_held_back(&rows).await;
    let both = pages(&f).await;
    assert!(both.whole(), "{both:?}");
    assert_eq!(
        copies(&f).await.0,
        before,
        "the stamp leaves the copies alone"
    );
}

/// **Reading the table doesn't hide it.** A reader clears the dead rows away, and
/// the count autovacuum goes by with them, and marks nothing.
#[tokio::test(flavor = "multi_thread")]
async fn what_a_reader_cleared_is_marked_all_the_same() {
    let f = filled("marks-read", 400).await;
    stamped(&f, 0, 100).await;
    // Read until it did: unlike a vacuum, a read clears nothing that is newer than
    // the oldest transaction of any database of the server, and other tests have
    // theirs open on this one.
    let mut reader = f.connector.connect().await.unwrap();
    for sql in [
        "set enable_indexscan = off",
        "set enable_indexonlyscan = off",
        "set enable_bitmapscan = off",
    ] {
        sqlx::query(sql).execute(&mut reader).await.unwrap();
    }
    tokio::time::timeout(PATIENCE, async {
        loop {
            for sql in [
                "select sum(length(title)) from sync.item",
                "select pg_stat_force_next_flush()",
            ] {
                sqlx::query(sql).execute(&mut reader).await.unwrap();
            }
            let dead: i64 = sqlx::query_scalar(
                "select n_dead_tup from pg_stat_user_tables where relid = 'sync.item'::regclass",
            )
            .fetch_one(&f.pool)
            .await
            .unwrap();
            if dead < 80 {
                break;
            }
            tokio::time::sleep(Wait::from_millis(10)).await;
        }
    })
    .await
    .expect("a read clears the dead rows");
    sqlx::Connection::close(reader).await.unwrap();
    assert_eq!(pages(&f).await.marked, 0);

    let rows = passes(&f, FEW, CancellationToken::new());
    a_pass(&rows).await;
    no_longer_held_back(&rows).await;
    let after = pages(&f).await;
    assert!(after.whole(), "{after:?}");
}

/// **A quit between a run and its pass loses nothing**: the next start's pass
/// reads what is unmarked off the table, and knobas counts nothing itself. The
/// pass creates the extension it asks with.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_start_marks_what_the_last_one_left() {
    let f = filled("marks-start", 400).await;
    let last = passes(&f, FEW, CancellationToken::new());
    a_pass(&last).await;
    drop(last);
    stamped(&f, 0, 100).await;
    // As a start does before its first pass (`knobas_search::warm`).
    execute(&f, "analyze sync.item").await;
    let rows = passes(&f, FEW, CancellationToken::new());
    a_pass(&rows).await;
    no_longer_held_back(&rows).await;
    let after = pages(&f).await;
    assert!(after.whole(), "{after:?}");
}

/// **The planner's count is put right too**, where it is far from the marks: a
/// vacuum that was cut left it as it was.
#[tokio::test(flavor = "multi_thread")]
async fn a_count_the_planner_has_wrong_is_put_right() {
    let f = filled("marks-known", 400).await;
    execute(
        &f,
        "update pg_class set relallvisible = 0 where oid = 'sync.item'::regclass",
    )
    .await;
    let cut = pages(&f).await;
    assert!(cut.marked == cut.all && cut.known == 0, "{cut:?}");
    let rows = passes(&f, FEW, CancellationToken::new());
    a_pass(&rows).await;
    no_longer_held_back(&rows).await;
    let after = pages(&f).await;
    assert!(after.whole(), "{after:?}");
}

/// **A share of the file, and a small one**: in a file two thirds empty a run
/// that stamps every item unmarks a third of the pages.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_shrank_is_marked_again_too() {
    let f = filled("marks-shrank", 600).await;
    let file = all(&f).await;
    written(
        &f,
        sqlx::query("delete from sync.item where (ctid::text::point)[0] * 3 < $1 * 2").bind(file),
    )
    .await;
    execute(&f, "vacuum (analyze, index_cleanup on) sync.item").await;
    let shrunk = pages(&f).await;
    assert!(shrunk.whole(), "{shrunk:?}");
    stamped(&f, 0, 100).await;
    let after_run = pages(&f).await;
    assert!(
        after_run.marked * 2 > after_run.all && after_run.marked < after_run.all,
        "only the pages with items lost their mark: {after_run:?}"
    );
    let rows = passes(&f, FEW, CancellationToken::new());
    a_pass(&rows).await;
    no_longer_held_back(&rows).await;
    let after = pages(&f).await;
    assert!(after.whole(), "{after:?}");
}

/// **Nothing is vacuumed where too little is unmarked**: on a table all marked,
/// and after a run that stamped fewer pages than the limit, or a smaller share of
/// the file. Nor after the quit.
#[tokio::test(flavor = "multi_thread")]
async fn too_little_and_a_quit_vacuum_nothing() {
    let f = filled("marks-idle", 400).await;
    let rows = passes(&f, FEW, CancellationToken::new());
    a_pass(&rows).await;
    stamped(&f, 0, 3).await;
    a_pass(&rows).await;
    let share = MarkLimit {
        at_least: 1,
        share: 0.05,
    };
    a_pass(&passes(&f, share, CancellationToken::new())).await;
    let little = pages(&f).await;
    assert!(
        little.marked < little.all && little.vacuums == 1,
        "{little:?}"
    );

    stamped(&f, 0, 100).await;
    let quit = CancellationToken::new();
    quit.cancel();
    a_pass(&passes(&f, FEW, quit)).await;
    assert_eq!(pages(&f).await.vacuums, 1, "the quit came first");
}

/// **Beside an open transaction it vacuums once.** A vacuum marks no page whose
/// rows that one may still see in their old version, and a run is one across its
/// network work. Once it is over, the next pass marks them.
#[tokio::test(flavor = "multi_thread")]
async fn beside_an_open_run_it_vacuums_once_and_marks_after_it() {
    let f = filled("marks-beside", 400).await;
    let other = open_run(&f).await;
    stamped(&f, 0, 100).await;
    let rows = passes(&f, FEW, CancellationToken::new());
    for pass in 1..=3 {
        a_pass(&rows).await;
        let beside = pages(&f).await;
        assert_eq!(
            (beside.marked, beside.known, beside.vacuums),
            (0, 0, 2),
            "pass {pass}"
        );
    }
    other.commit().await.unwrap();
    a_pass(&rows).await;
    no_longer_held_back(&rows).await;
    let after = pages(&f).await;
    assert!(after.whole(), "{after:?}");
}

/// **It waits for the transaction that holds it back**, which is the one with the
/// oldest id and not the one that began first: a run fetches before it writes.
#[tokio::test(flavor = "multi_thread")]
async fn it_waits_for_the_oldest_id_and_not_the_first_to_begin() {
    let f = filled("marks-oldest", 400).await;
    let mut fetching = f.pool.begin().await.unwrap();
    sqlx::query("select 1")
        .execute(&mut *fetching)
        .await
        .unwrap();
    let writing = open_run(&f).await;
    stamped(&f, 0, 100).await;
    sqlx::query("select pg_current_xact_id()")
        .execute(&mut *fetching)
        .await
        .unwrap();
    let rows = passes(&f, FEW, CancellationToken::new());
    a_pass(&rows).await;
    assert_eq!(pages(&f).await.marked, 0, "the writing one holds it back");
    writing.commit().await.unwrap();
    a_pass(&rows).await;
    no_longer_held_back(&rows).await;
    let after = pages(&f).await;
    assert!(after.whole(), "{after:?}");
    fetching.rollback().await.unwrap();
}

/// **One vacuum for each transaction that held the stamps back, and the first.**
/// One that began after the first vacuum can't have, and none is made for it.
#[tokio::test(flavor = "multi_thread")]
async fn each_holder_costs_one_vacuum_and_a_later_one_none() {
    let f = filled("marks-holders", 400).await;
    let first = open_run(&f).await;
    let second = open_run(&f).await;
    stamped(&f, 0, 100).await;
    let rows = passes(&f, FEW, CancellationToken::new());
    a_pass(&rows).await;
    assert_eq!(pages(&f).await.vacuums, 2);
    assert!(rows.held_back());
    let later = open_run(&f).await;
    a_pass(&rows).await;
    assert_eq!(pages(&f).await.vacuums, 2, "the first is still open");

    first.commit().await.unwrap();
    for pass in 1..=2 {
        a_pass(&rows).await;
        assert_eq!(
            pages(&f).await.vacuums,
            3,
            "the second holds it, pass {pass}"
        );
    }
    assert!(rows.held_back());
    second.commit().await.unwrap();
    a_pass(&rows).await;
    no_longer_held_back(&rows).await;
    let after = pages(&f).await;
    assert!(after.whole(), "{after:?}");
    assert!(!rows.held_back(), "nothing to wait for");
    later.rollback().await.unwrap();
}

/// Whatever is unmarked is too much.
const ANY: MarkLimit = MarkLimit {
    at_least: 0,
    share: 0.0,
};

/// **A file that can't be marked costs two vacuums and then rest**: where nobody
/// holds the marks back one more try is owed, and that one owes no other. Somebody
/// who began after the first vacuum is not waited for either.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_can_not_be_marked_costs_one_more_vacuum() {
    let f = filled("marks-nobody", 400).await;
    let rows = passes(&f, ANY, CancellationToken::new());
    a_pass(&rows).await;
    assert_eq!(pages(&f).await.vacuums, 2, "one a pass");
    assert!(rows.held_back(), "one more is owed");
    a_pass(&rows).await;
    assert_eq!(pages(&f).await.vacuums, 3);
    assert!(!rows.held_back(), "and no other");

    let holder = open_run(&f).await;
    a_pass(&rows).await;
    let later = open_run(&f).await;
    holder.commit().await.unwrap();
    a_pass(&rows).await;
    assert_eq!(pages(&f).await.vacuums, 5);
    assert!(rows.held_back(), "one more is owed after the holder too");
    // With the later one still open, which held nothing back.
    a_pass(&rows).await;
    assert_eq!(pages(&f).await.vacuums, 6);
    assert!(!rows.held_back());
    later.rollback().await.unwrap();
}

/// **A tick during the one more try starts nothing over.** It finds something
/// waited for and asks, and the try settles it before that pass begins.
#[tokio::test(flavor = "multi_thread")]
async fn a_tick_during_the_one_more_try_owes_no_other() {
    let f = filled("marks-during", 400).await;
    let rows = passes(&f, ANY, CancellationToken::new());
    a_pass(&rows).await;
    assert!(rows.held_back());
    let holder = held(&f).await;
    rows.request_held_back();
    answers(&f, 1, VACUUM_WAITS).await;
    assert!(rows.held_back(), "so the tick asks again");
    rows.request_held_back();
    holder.rollback().await.unwrap();
    tokio::time::timeout(PATIENCE, rows.idle()).await.unwrap();
    assert_eq!(pages(&f).await.vacuums, 3);
    assert!(!rows.held_back());
}

/// **A vacuum that fails is the try it was**, so the tick doesn't repeat it for
/// good: here one that may not wait for the table, which somebody holds.
#[tokio::test(flavor = "multi_thread")]
async fn a_vacuum_that_fails_is_not_tried_for_ever() {
    let f = filled("marks-fails", 400).await;
    stamped(&f, 0, 100).await;
    execute(
        &f,
        "do $$ begin execute format('alter database %I set lock_timeout = 50', current_database()); end $$",
    )
    .await;
    let holder = held(&f).await;
    let rows = passes(&f, FEW, CancellationToken::new());
    a_pass(&rows).await;
    assert!(rows.held_back(), "one more is owed");
    a_tick(&rows).await;
    assert!(!rows.held_back(), "and no other");
    assert_eq!(pages(&f).await.vacuums, 1);
    holder.rollback().await.unwrap();
}

/// **The holder is remembered and not a query beside it**, which is as old as the
/// holder if it started meanwhile. It ends, and the holder is still there.
#[tokio::test(flavor = "multi_thread")]
async fn a_query_beside_the_holder_is_not_taken_for_it() {
    let f = filled("marks-query", 400).await;
    // Connected before the holder and after it, so that neither order picks it.
    let mut early = f.connector.connect().await.unwrap();
    let mut holder = f.connector.connect().await.unwrap();
    let mut late = f.connector.connect().await.unwrap();
    // With a snapshot of its own, taken first: one counts what is open in every
    // database of the server, and a query's could otherwise be older than it.
    sqlx::raw_sql(
        "begin isolation level repeatable read; select id from knobas.entity limit 1;
         insert into knobas.entity (id, kind) values ('open:holder', 'run')",
    )
    .execute(&mut holder)
    .await
    .unwrap();
    const READS: &str =
        "begin isolation level repeatable read; select id from knobas.entity limit 1";
    for query in [&mut early, &mut late] {
        sqlx::raw_sql(READS).execute(query).await.unwrap();
    }
    stamped(&f, 0, 100).await;
    let rows = passes(&f, FEW, CancellationToken::new());
    a_pass(&rows).await;
    for query in [&mut early, &mut late] {
        sqlx::raw_sql("commit").execute(query).await.unwrap();
    }
    a_tick(&rows).await;
    assert_eq!(pages(&f).await.vacuums, 2, "the holder is still open");
    assert!(rows.held_back());
    sqlx::raw_sql("commit").execute(&mut holder).await.unwrap();
    no_longer_held_back(&rows).await;
    let after = pages(&f).await;
    assert!(after.whole(), "{after:?}");
}

/// **What the deletes left is freed though somebody else brought the marks** while
/// the one that is waited for is still open: it holds nothing any more.
#[tokio::test(flavor = "multi_thread")]
async fn the_deletes_vacuum_is_made_up_for_when_the_marks_come_by_themselves() {
    let f = filled("marks-made-up", 1_500).await;
    let mut holder = f.connector.connect().await.unwrap();
    sqlx::raw_sql("begin; declare c cursor for select id from knobas.entity; fetch 1 from c")
        .execute(&mut holder)
        .await
        .unwrap();
    stamped(&f, 0, 100).await;
    let connections: Arc<dyn knobas_sync::scheduler::RunConnections> =
        Arc::new(Conns(f.connector.clone()));
    let analyzer = Analyzer::new(Arc::clone(&connections));
    let rows =
        ExpiredRows::with_mark_limit(connections, analyzer.clone(), CancellationToken::new(), FEW);
    a_pass(&rows).await;
    assert!(rows.held_back());
    execute(
        &f,
        "update knobas.entity set deleted_at = now(), expired = true
          where id in (select 'm:' || g from generate_series(1, 1100) g)",
    )
    .await;
    a_pass(&rows).await;
    assert!(rows.held_back());
    // The analyze pass the deletes asked for, and their count, which a backend may
    // keep back until it ends.
    analyzer.idle().await;
    tokio::time::timeout(PATIENCE, async {
        while copies(&f).await.1 < 1_100 {
            tokio::time::sleep(Wait::from_millis(10)).await;
        }
    })
    .await
    .expect("their dead rows are counted");
    // Its transaction stays open, and no snapshot of it.
    sqlx::raw_sql("close c").execute(&mut holder).await.unwrap();
    execute(&f, "vacuum (analyze, index_cleanup on) sync.item").await;
    let made = pages(&f).await;
    assert!(made.whole(), "{made:?}");
    a_tick(&rows).await;
    assert!(!rows.held_back());
    assert_eq!(copies(&f).await.1, 0, "the dead rows are gone");
    sqlx::raw_sql("rollback")
        .execute(&mut holder)
        .await
        .unwrap();
}

/// **Somebody who began later may hold the same stamps back**: a backup that starts
/// while the holder is open counts it as open and is as old as it.
#[tokio::test(flavor = "multi_thread")]
async fn a_later_one_as_old_as_the_holder_is_waited_for() {
    let f = filled("marks-backup", 400).await;
    let holder = open_run(&f).await;
    stamped(&f, 0, 100).await;
    let rows = passes(&f, FEW, CancellationToken::new());
    a_pass(&rows).await;
    let mut backup = f.connector.connect().await.unwrap();
    sqlx::raw_sql("begin isolation level repeatable read; select id from knobas.entity limit 1")
        .execute(&mut backup)
        .await
        .unwrap();
    holder.commit().await.unwrap();
    for tick in 1..=3 {
        a_tick(&rows).await;
        let beside = pages(&f).await;
        assert_eq!((beside.marked, beside.vacuums), (0, 3), "tick {tick}");
        assert!(rows.held_back(), "the backup is waited for");
    }
    // Newer than the stamps, so it holds none of them and is waited for by nobody.
    let newer = open_run(&f).await;
    sqlx::raw_sql("commit").execute(&mut backup).await.unwrap();
    no_longer_held_back(&rows).await;
    let after = pages(&f).await;
    assert!(after.whole(), "{after:?}");
    newer.rollback().await.unwrap();
}

/// **The deletes' own vacuum is the pass's vacuum**: one more is owed after it, and
/// not made at once.
#[tokio::test(flavor = "multi_thread")]
async fn behind_the_deletes_own_vacuum_one_more_is_owed() {
    let f = filled("marks-owed", 1_500).await;
    execute(
        &f,
        "update knobas.entity set deleted_at = now(), expired = true
          where id in (select 'm:' || g from generate_series(1, 1100) g)",
    )
    .await;
    let rows = passes(&f, ANY, CancellationToken::new());
    a_pass(&rows).await;
    assert_eq!(pages(&f).await.vacuums, 2, "the deletes' own");
    assert!(rows.held_back());
    a_pass(&rows).await;
    assert_eq!(pages(&f).await.vacuums, 3);
    assert!(!rows.held_back());
}

/// Every page with a row that died and that a vacuum leaves there, so it marks
/// none, with nobody open: until the table's option is reset.
async fn unmarkable(f: &Fixture) {
    execute(f, "alter table sync.item set (vacuum_index_cleanup = off)").await;
    execute(f, "delete from sync.item where (ctid::text::point)[1] = 1").await;
}

/// **An owed try finds the marks there**: it vacuums nothing and owes nothing.
#[tokio::test(flavor = "multi_thread")]
async fn an_owed_try_vacuums_nothing_where_the_marks_came() {
    let f = filled("marks-came", 400).await;
    unmarkable(&f).await;
    let rows = passes(&f, FEW, CancellationToken::new());
    a_pass(&rows).await;
    let first = pages(&f).await;
    assert_eq!((first.marked, first.vacuums), (0, 2), "{first:?}");
    assert!(rows.held_back());
    execute(&f, "vacuum (analyze, index_cleanup on) sync.item").await;
    a_pass(&rows).await;
    let after = pages(&f).await;
    assert!(after.whole() && after.vacuums == 3, "{after:?}");
    assert!(!rows.held_back());
}

/// **The tick makes the one more try**, with no run and nobody open, and rests
/// after it. What kept the marks away is gone between the two vacuums: the table's
/// lock hands it to whoever asked first.
#[tokio::test(flavor = "multi_thread")]
async fn the_tick_makes_the_one_more_try_and_rests() {
    let f = filled("marks-once-more", 2_600).await;
    sqlx::query("update knobas.source_config set enabled = false")
        .execute(&f.pool)
        .await
        .unwrap();
    unmarkable(&f).await;
    let holder = held(&f).await;
    let scheduler = scheduler_that(&f, QUICK).await;
    answers(&f, 1, VACUUM_WAITS).await;
    let mut mends = f.connector.connect().await.unwrap();
    let mended = tokio::spawn(async move {
        sqlx::query("alter table sync.item reset (vacuum_index_cleanup)")
            .execute(&mut mends)
            .await
            .unwrap();
    });
    answers(
        &f,
        1,
        "select $1 > 0 and exists(select from pg_stat_activity
          where datname = current_database() and wait_event_type = 'Lock'
            and query like 'alter table%')",
    )
    .await;
    holder.rollback().await.unwrap();
    mended.await.unwrap();

    tokio::time::timeout(PATIENCE, async {
        while pages(&f).await.vacuums < 3 || scheduler.expired_rows().held_back() {
            tokio::time::sleep(Wait::from_millis(10)).await;
        }
    })
    .await
    .expect("the tick asks for the one more try");
    scheduler.expired_rows().idle().await;
    let after = pages(&f).await;
    assert!(after.whole() && after.vacuums == 3, "{after:?}");
    // The tick may have asked once more just before it saw that nothing is waited for.
    tokio::time::sleep(QUICK.tick * 3).await;
    scheduler.expired_rows().idle().await;
    let passes = scheduler.expired_rows().passes();
    // Ten ticks. A slow machine sees fewer, and that can only pass.
    tokio::time::sleep(QUICK.tick * 10).await;
    assert_eq!(scheduler.expired_rows().passes(), passes, "it rests");
    let runs: i64 = sqlx::query_scalar("select count(*) from knobas.sync_run")
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(runs, 0, "no run asked");
    scheduler.shutdown().await;
}

/// **Nothing is waited for once the marks are there**, whoever made them: here
/// somebody else's vacuum, after the holder was over. The tick would otherwise ask
/// for a pass for good.
#[tokio::test(flavor = "multi_thread")]
async fn marks_somebody_else_made_are_not_waited_for() {
    let f = filled("marks-else", 400).await;
    let holder = open_run(&f).await;
    stamped(&f, 0, 100).await;
    let rows = passes(&f, FEW, CancellationToken::new());
    a_pass(&rows).await;
    assert!(rows.held_back());
    holder.commit().await.unwrap();
    execute(&f, "vacuum (analyze) sync.item").await;
    let made = pages(&f).await;
    assert!(made.whole(), "{made:?}");

    a_pass(&rows).await;
    assert!(!rows.held_back(), "the marks are there");
    assert_eq!(pages(&f).await.vacuums, made.vacuums, "none was due");
}

/// **What holds it back need not be a run**, whose end asks for a pass. The
/// scheduler's tick asks while something does: here no source is due and none runs.
#[tokio::test(flavor = "multi_thread")]
async fn the_tick_asks_until_the_holder_is_over() {
    let f = filled("marks-tick", 2_600).await;
    sqlx::query("update knobas.source_config set enabled = false")
        .execute(&f.pool)
        .await
        .unwrap();
    let reader = open_run(&f).await;
    stamped(&f, 0, 100).await;
    let scheduler = scheduler_that(&f, QUICK).await;
    let until = async |what: &str, waits: bool| {
        tokio::time::timeout(PATIENCE, async {
            while scheduler.expired_rows().passes() == 0
                || scheduler.expired_rows().held_back() != waits
            {
                tokio::time::sleep(Wait::from_millis(10)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("never: {what}"));
    };
    until("the start's pass waits for the reader", true).await;
    assert_eq!(pages(&f).await.marked, 0);
    reader.commit().await.unwrap();
    until("the tick's pass made the marks", false).await;
    let after = pages(&f).await;
    assert!(after.whole(), "{after:?}");
    let runs: i64 = sqlx::query_scalar("select count(*) from knobas.sync_run")
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(runs, 0, "no run asked");
    scheduler.shutdown().await;
}

/// **The quit cuts a vacuum short**: here one that waits for the table, which the
/// pass would otherwise wait for as well.
#[tokio::test(flavor = "multi_thread")]
async fn a_quit_ends_a_pass_that_is_vacuuming() {
    let f = filled("marks-quit", 400).await;
    stamped(&f, 0, 100).await;
    let holder = held(&f).await;
    let quit = CancellationToken::new();
    let rows = passes(&f, FEW, quit.clone());
    rows.request();
    answers(&f, 1, VACUUM_WAITS).await;
    quit.cancel();
    tokio::time::timeout(PATIENCE, rows.idle())
        .await
        .expect("the quit ends it while the table is still held");
    assert_eq!(pages(&f).await.vacuums, 1);
    holder.rollback().await.unwrap();
}

/// **No vacuum at all while the remembered one is open**, the deletes' own
/// included: it could free nothing, stays due, and the tick asks every few seconds.
/// What expires meanwhile is deleted all the same. Once the holder is over the
/// marks come and the dead rows go.
#[tokio::test(flavor = "multi_thread")]
async fn beside_the_holder_the_deletes_do_not_vacuum_at_every_pass() {
    let f = filled("marks-deleted", 1_500).await;
    let expire = "update knobas.entity set deleted_at = now(), expired = true
          where id in (select 'm:' || g from generate_series($1::int, $2::int) g)";
    written(&f, sqlx::query(expire).bind(1).bind(1_100)).await;
    let other = open_run(&f).await;
    stamped(&f, 0, 100).await;
    let rows = passes(&f, FEW, CancellationToken::new());
    for pass in 1..=5 {
        if pass == 3 {
            written(&f, sqlx::query(expire).bind(1_101).bind(1_110)).await;
        }
        a_pass(&rows).await;
        let beside = pages(&f).await;
        let copies = copies(&f).await;
        assert_eq!(
            (beside.marked, beside.vacuums, copies.0),
            (0, 2, 1),
            "pass {pass}"
        );
        assert!(rows.held_back(), "it is waited for all the same");
    }
    let expired: i64 = sqlx::query_scalar("select count(*) from knobas.entity where expired")
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(expired, 0, "they are deleted beside it");

    other.commit().await.unwrap();
    // The analyze pass the deletes asked for may still be open, and hold it back.
    no_longer_held_back(&rows).await;
    let after = pages(&f).await;
    assert!(after.marked == after.all, "{after:?}");
    assert_eq!(copies(&f).await.1, 0, "what the deletes left is freed");
}

/// Connections of which the first doesn't open.
struct AfterOne(Conns, std::sync::atomic::AtomicBool);

#[async_trait::async_trait]
impl knobas_sync::scheduler::RunConnections for AfterOne {
    async fn open(&self) -> Result<sqlx::PgConnection, sqlx::Error> {
        if self.1.swap(true, std::sync::atomic::Ordering::Relaxed) {
            self.0.open().await
        } else {
            Err(sqlx::Error::PoolTimedOut)
        }
    }
}

/// **A pass that got no connection is still owed to the run that asked**, and the
/// tick asks for it: all of it, what expired is deleted too.
#[tokio::test(flavor = "multi_thread")]
async fn a_pass_without_a_connection_is_asked_for_again() {
    let f = filled("marks-connection", 400).await;
    stamped(&f, 0, 100).await;
    execute(
        &f,
        "update knobas.entity set deleted_at = now(), expired = true where id = 'm:1'",
    )
    .await;
    let connections: Arc<dyn knobas_sync::scheduler::RunConnections> = Arc::new(AfterOne(
        Conns(f.connector.clone()),
        std::sync::atomic::AtomicBool::new(false),
    ));
    let rows = ExpiredRows::with_mark_limit(
        Arc::clone(&connections),
        Analyzer::new(connections),
        CancellationToken::new(),
        FEW,
    );
    a_pass(&rows).await;
    assert_eq!(pages(&f).await.marked, 0);
    assert!(rows.held_back(), "so the tick asks");
    no_longer_held_back(&rows).await;
    let after = pages(&f).await;
    // But for the page of the one deleted row: a vacuum leaves dead rows on so few
    // pages to a later one, and those pages unmarked.
    assert!(after.all - after.marked < FEW.at_least, "{after:?}");
    let expired: i64 = sqlx::query_scalar("select count(*) from knobas.entity where expired")
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(expired, 0);
}

/// **The quit cuts the deletes' own vacuum short as well.**
#[tokio::test(flavor = "multi_thread")]
async fn a_quit_ends_the_deletes_vacuum_too() {
    let f = filled("marks-quit-too", 1_500).await;
    execute(
        &f,
        "update knobas.entity set deleted_at = now(), expired = true
          where id in (select 'm:' || g from generate_series(1, 1100) g)",
    )
    .await;
    let holder = held(&f).await;
    let quit = CancellationToken::new();
    let rows = passes(&f, FEW, quit.clone());
    rows.request();
    answers(&f, 1, VACUUM_WAITS).await;
    quit.cancel();
    tokio::time::timeout(PATIENCE, rows.idle())
        .await
        .expect("the quit ends it while the table is still held");
    holder.rollback().await.unwrap();
}

/// **No run waits for it.** Somebody holds the table's vacuum off. The run ends
/// all the same: the next press gets a run of its own, which a press during the
/// first one's ending waits for.
#[tokio::test(flavor = "multi_thread")]
async fn a_run_is_over_before_its_pages_are_marked() {
    // Past the app's own limit, which the scheduler's passes have.
    let f = filled("marks-behind", 2_600).await;
    sqlx::query("update knobas.source_config set auth_kind = 'none' where id = $1")
        .bind(&f.source.id)
        .execute(&f.pool)
        .await
        .unwrap();
    stamped(&f, 0, 100).await;
    let unmarked = pages(&f).await;
    assert!(
        unmarked.all - unmarked.marked >= 1_000,
        "the fixture moved: {unmarked:?}"
    );
    f.hands(vec![run("on", "running", None)]);
    let holder = held(&f).await;

    let scheduler = scheduler(&f, Wait::from_secs(3_600)).await;
    let press = async || {
        tokio::time::timeout(
            PATIENCE,
            scheduler.trigger(&f.source.id, SyncTrigger::Manual, None),
        )
        .await
        .expect("a press waits for no vacuum")
        .unwrap()
    };
    const ENDED: &str =
        "select exists(select from knobas.sync_run where id = $1 and outcome = 'ok')";
    let first = press().await;
    answers(&f, first, ENDED).await;
    answers(&f, first, VACUUM_WAITS).await;
    let second = press().await;
    assert_ne!(first, second);
    answers(&f, second, ENDED).await;
    assert_eq!(scheduler.expired_rows().passes(), 0, "the pass still waits");
    assert_eq!(pages(&f).await.vacuums, 1);

    holder.rollback().await.unwrap();
    a_pass_of(&scheduler).await;
    no_longer_held_back(scheduler.expired_rows()).await;
    let after = pages(&f).await;
    // But for a page or two the second run has just written: the analyze pass
    // behind the first one may be older than that.
    assert!(after.all - after.marked < FEW.at_least, "{after:?}");
    scheduler.shutdown().await;
}

/// **A run that fails asks for a pass as well.** It may be the one the last vacuum
/// could mark nothing beside, and its own stamps took marks away though they were
/// rolled back.
#[tokio::test(flavor = "multi_thread")]
async fn behind_a_run_that_failed_the_pages_are_marked_too() {
    let f = filled("marks-failed", 2_600).await;
    stamped(&f, 0, 100).await;
    // No credential in the empty store: the run ends before it reads the source.
    let scheduler = scheduler(&f, Wait::from_secs(3_600)).await;
    let id = scheduler
        .trigger(&f.source.id, SyncTrigger::Manual, None)
        .await
        .unwrap();
    answers(
        &f,
        id,
        "select exists(select from knobas.sync_run where id = $1 and outcome <> 'ok')",
    )
    .await;
    a_pass_of(&scheduler).await;
    // The tick's part, which is not running here.
    no_longer_held_back(scheduler.expired_rows()).await;
    let after = pages(&f).await;
    assert!(after.whole(), "{after:?}");
    scheduler.shutdown().await;
}
