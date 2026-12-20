//! The pass behind a run marks `sync.item`'s pages all visible again (#3172).
//!
//! A run stamps every row it saw, and the stamp takes the mark off the row's
//! page. Autovacuum gives it back only once a fifth of the table is dead, which
//! a reader or the next run prevents by clearing dead rows away. Each test has a
//! database of its own with autovacuum off on `sync.item`, and asks the catalog
//! and the visibility map, never a clock.
//!
//! **Not independent of each other by that alone.** The databases are on one
//! server, and a snapshot is as old as the oldest transaction id running anywhere on
//! it. So another test's open writer and a query of this test that is open when the
//! vacuum begins keep every page unmarked together, though neither does alone. Before
//! a test lets a vacuum begin whose marks it asserts, it therefore waits until no
//! other database has a transaction older than what it wrote itself
//! ([`undisturbed`]). New ones may begin then: they are newer than its rows and hold
//! none of them back. That hides nothing of the pass: what it does beside such a
//! writer has tests of its own, which open one ([`marks_beside_a_writer_elsewhere`],
//! [`the_vacuums_end_beside_a_writer_the_pass_cannot_see`]).
//!
//! **No test waits while it keeps a writer open itself.** Two of them would wait for
//! each other, and it would be somebody older for the tests of every other file, for as
//! long as it waits. It opens its writer and writes its rows at a moment when nobody
//! older is there ([`beside`]).
//!
//! A test that fails prints who was open on the server meanwhile, and whose
//! transactions wrote the rows ([`Filled`]).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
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

/// How long a test waits for other databases' writers before it fails and names them.
/// Only a wait that never ends is to fail: the fill of another file's test took over a
/// minute on a slow machine.
const OTHERS_AT_MOST: Wait = Wait::from_secs(600);

/// From how long on a wait is said in the output, so that it shows how near to
/// [`OTHERS_AT_MOST`] a gate came.
const SAID_FROM: Wait = Wait::from_secs(10);

/// A line in the test binary's output though the test is green: `println!` would be
/// kept back.
fn says(what: &str) {
    use std::io::Write as _;
    let test = std::thread::current().name().unwrap_or("-").to_owned();
    let _ = std::io::stderr().write_all(format!("SAID {test}: {what}\n").as_bytes());
}

/// Who in another database has an id older than `$1`, but for the session `$2`.
const OLDER_ELSEWHERE: &str =
    "select format('%s, pid %s, %s, id %s: %s', a.datname, a.pid, a.state, a.backend_xid,
                left(regexp_replace(a.query, '[[:space:]]+', ' ', 'g'), 200))
  from pg_stat_activity a
  where a.datname <> current_database() and a.pid <> $2
    and age(a.backend_xid) > age($1::bigint::text::xid8::xid)";

/// Until no other database has a transaction that is older than what this test has
/// written so far. From then on none can be: an id that is given later is newer.
async fn undisturbed(f: &Fixture) {
    undisturbed_since(f, std::time::Instant::now()).await;
}

async fn undisturbed_since(f: &Fixture, begun: std::time::Instant) {
    let next = next_id(f).await;
    let waits = std::time::Instant::now();
    let mut last = Vec::new();
    loop {
        let open = older_elsewhere(f, next, 0).await;
        if open.is_empty() {
            let waited = waits.elapsed();
            if waited >= SAID_FROM {
                says(&format!(
                    "waited {} ms, at last for {last:?}",
                    waited.as_millis()
                ));
            }
            return;
        }
        assert!(
            begun.elapsed() < OTHERS_AT_MOST,
            "another database's transaction stays open, and this test's marks would depend on it: {open:#?}"
        );
        last = open;
        tokio::time::sleep(Wait::from_millis(10)).await;
    }
}

/// The next transaction id of the server.
async fn next_id(f: &Fixture) -> i64 {
    sqlx::query_scalar(
        "select x.seen::text::bigint + age(x.seen::xid)
           from (select pg_snapshot_xmax(pg_current_snapshot()) as seen) x",
    )
    .fetch_one(&f.pool)
    .await
    .unwrap()
}

/// The id of the transaction that wrote to `sync.item` last, by the rows that are there.
async fn newest_row(f: &Fixture) -> i64 {
    sqlx::query_scalar("select xmin::text::bigint from sync.item order by age(xmin) limit 1")
        .fetch_one(&f.pool)
        .await
        .unwrap()
}

async fn older_elsewhere(f: &Fixture, than: i64, but_for: i32) -> Vec<String> {
    sqlx::query_scalar(OLDER_ELSEWHERE)
        .bind(than)
        .bind(but_for)
        .fetch_all(&f.pool)
        .await
        .unwrap()
}

/// What a test keeps open beside a vacuum.
trait Writer {
    /// Its backend, where that is in another database and would be waited for.
    fn elsewhere(&self) -> i32 {
        0
    }
    async fn ends(self);
}

impl Writer for sqlx::Transaction<'static, sqlx::Postgres> {
    async fn ends(self) {
        self.rollback().await.unwrap();
    }
}

impl<A: Writer, B: Writer> Writer for (A, B) {
    async fn ends(self) {
        self.0.ends().await;
        self.1.ends().await;
    }
}

/// `opens` a writer and then `writes` the test's rows, so that this writer is older than
/// them and nobody in another database is. Where somebody came in between, it ends its
/// own, waits with nothing open and does both over.
///
/// That alone decides it, and no pass may run meanwhile: it is for the time before a
/// test asks for one or starts a scheduler, or between two passes it has waited for.
async fn beside<W: Writer>(f: &Fixture, opens: impl AsyncFn() -> W, writes: impl AsyncFn()) -> W {
    let begun = std::time::Instant::now();
    let mut round = 0;
    loop {
        round += 1;
        undisturbed_since(f, begun).await;
        let writer = opens().await;
        writes().await;
        // Who is newer than these rows may be open, and in a whole gate somebody is.
        let rows = newest_row(f).await;
        if older_elsewhere(f, rows, writer.elsewhere())
            .await
            .is_empty()
        {
            if round > 1 {
                says(&format!("set up in {round} rounds"));
            }
            return writer;
        }
        writer.ends().await;
    }
}

/// Everybody with an id anywhere on the server, or a snapshot in the database `$1`.
const OPEN: &str =
    "select format('%s | pid %s | %s | id %s | snapshot %s | %s', a.datname, a.pid, a.backend_type,
                coalesce(a.backend_xid::text, '-'), coalesce(a.backend_xmin::text, '-'),
                left(regexp_replace(a.query, '[[:space:]]+', ' ', 'g'), 80)),
       to_char(clock_timestamp(), 'HH24:MI:SS.MS')
  from pg_stat_activity a
  where a.pid <> pg_backend_pid()
    and (a.backend_xid is not null or (a.datname = $1 and a.backend_xmin is not null))";

/// What the rows and the vacuums say once a test has failed.
const AFTERWARDS: &str = "(select format('the rows of sync.item: %s written by %s', count(*), xmin::text)
   from sync.item group by xmin::text order by count(*) desc limit 5)
  union all
  select format('sync.item: %s vacuums, the last at %s', vacuum_count, to_char(last_vacuum, 'HH24:MI:SS.MS'))
    from pg_stat_user_tables where relid = 'sync.item'::regclass";

/// Who was open, with when it was first and last seen.
type Seen = Arc<Mutex<HashMap<String, (String, String)>>>;

/// A test's [`Fixture`], and who was open on the server while the test ran. Printed
/// if the test fails.
struct Filled {
    f: Fixture,
    seen: Seen,
    watch: tokio::task::JoinHandle<()>,
}

impl std::ops::Deref for Filled {
    type Target = Fixture;
    fn deref(&self) -> &Fixture {
        &self.f
    }
}

impl Filled {
    async fn watching(f: Fixture) -> Self {
        let seen = Seen::default();
        // From the maintenance database, where its snapshots hold nothing back here.
        let mut asks = f
            .connector
            .with_database("postgres")
            .connect()
            .await
            .unwrap();
        let database = f.connector.database().expect("a name").to_owned();
        let watch = tokio::spawn({
            let seen = Arc::clone(&seen);
            async move {
                loop {
                    let open: Vec<(String, String)> = sqlx::query_as(OPEN)
                        .bind(&database)
                        .fetch_all(&mut asks)
                        .await
                        .unwrap_or_default();
                    for (one, at) in open {
                        let mut seen = seen.lock().unwrap_or_else(PoisonError::into_inner);
                        let (_, last) = seen
                            .entry(one)
                            .or_insert_with(|| (at.clone(), String::new()));
                        *last = at;
                    }
                    tokio::time::sleep(Wait::from_millis(25)).await;
                }
            }
        });
        Self { f, seen, watch }
    }
}

impl Drop for Filled {
    fn drop(&mut self) {
        self.watch.abort();
        if !std::thread::panicking() {
            return;
        }
        let mut seen: Vec<_> = self
            .seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .drain()
            .collect();
        seen.sort_by(|a, b| a.1.cmp(&b.1));
        for (one, (first, last)) in seen {
            println!("OPEN {first} to {last}: {one}");
        }
        // On a runtime of its own: this one may be what failed.
        let connector = self.f.connector.clone();
        let after = std::thread::spawn(move || {
            let asked = async {
                let mut conn = connector.connect().await?;
                sqlx::query_scalar::<_, String>(AFTERWARDS)
                    .fetch_all(&mut conn)
                    .await
            };
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("a runtime")
                // The limit is made inside: it needs the runtime's clock.
                .block_on(async { tokio::time::timeout(Wait::from_secs(10), asked).await })
        });
        match after.join() {
            Ok(Ok(Ok(lines))) => {
                for line in lines {
                    println!("OPEN {line}");
                }
            }
            other => println!("OPEN whose rows they are could not be asked: {other:?}"),
        }
    }
}

/// `items` mirrored items, about two a page, every page marked.
async fn filled(label: &str, items: i32) -> Filled {
    let f = Filled::watching(Fixture::alone(label).await).await;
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
    undisturbed(&f).await;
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
    holds(f, MIRROR).await
}

const MIRROR: &str = "lock table sync.item in share update exclusive mode";

/// The same for the search copies, which the deletes' own vacuum takes first.
const COPIES: &str = "lock table sync.item_search in share update exclusive mode";

async fn holds(f: &Fixture, lock: &'static str) -> sqlx::Transaction<'static, sqlx::Postgres> {
    let mut holder = f.pool.begin().await.unwrap();
    sqlx::query(lock).execute(&mut *holder).await.unwrap();
    holder
}

/// For every connection from here on: a vacuum that has to wait for a table fails.
const LOCKS_FAIL: &str = "do $$ begin
  execute format('alter database %I set lock_timeout = 50', current_database()); end $$";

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
    undisturbed(&f).await;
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
    // Unlike a vacuum, a read clears nothing that is newer than the oldest transaction
    // of any database of the server, and other tests have theirs open on this one.
    undisturbed(&f).await;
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
    undisturbed(&f).await;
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
    undisturbed(&f).await;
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
    undisturbed(&f).await;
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
    undisturbed(&f).await;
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
    undisturbed(&f).await;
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
    undisturbed(&f).await;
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
    let writing = beside(
        &f,
        async || open_run(&f).await,
        async || stamped(&f, 0, 100).await,
    )
    .await;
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
    let (first, second) = beside(
        &f,
        async || (open_run(&f).await, open_run(&f).await),
        async || stamped(&f, 0, 100).await,
    )
    .await;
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
    a_tick(&rows).await;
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
    a_tick(&rows).await;
    assert_eq!(pages(&f).await.vacuums, 6);
    assert!(!rows.held_back());
    later.rollback().await.unwrap();
    // Nothing took a mark away since the fixture's vacuum.
    let after = pages(&f).await;
    assert!(after.marked == after.all, "{after:?}");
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
    let after = pages(&f).await;
    assert!(after.marked == after.all, "{after:?}");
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
    undisturbed(&f).await;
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
    undisturbed(&f).await;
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
    let holder = beside(
        &f,
        async || open_run(&f).await,
        async || stamped(&f, 0, 100).await,
    )
    .await;
    let rows = passes(&f, FEW, CancellationToken::new());
    a_pass(&rows).await;
    let mut backup = f.connector.connect().await.unwrap();
    sqlx::raw_sql("begin isolation level repeatable read; select id from knobas.entity limit 1")
        .execute(&mut backup)
        .await
        .unwrap();
    holder.commit().await.unwrap();
    for tick in 1..=6 {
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
    undisturbed(&f).await;
    a_pass(&rows).await;
    assert_eq!(pages(&f).await.vacuums, 2, "the deletes' own");
    assert!(rows.held_back());
    undisturbed(&f).await;
    a_tick(&rows).await;
    assert_eq!(pages(&f).await.vacuums, 3);
    assert!(!rows.held_back());
    let after = pages(&f).await;
    assert!(after.marked == after.all, "{after:?}");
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
    undisturbed(&f).await;
    execute(&f, "vacuum (analyze, index_cleanup on) sync.item").await;
    a_tick(&rows).await;
    let after = pages(&f).await;
    assert!(after.whole() && after.vacuums == 3, "{after:?}");
    assert!(!rows.held_back());
}

/// **A run that ends while one more try is owed starts over**: that try belongs to the
/// stamps before. So one more is owed after its pass too, and the tick makes it.
#[tokio::test(flavor = "multi_thread")]
async fn a_run_that_ends_while_one_more_is_owed_starts_over() {
    let f = filled("marks-over", 400).await;
    let rows = passes(&f, ANY, CancellationToken::new());
    a_pass(&rows).await;
    assert!(rows.held_back(), "one more is owed");
    a_pass(&rows).await;
    assert_eq!(pages(&f).await.vacuums, 3);
    assert!(rows.held_back(), "and behind the second run as well");
    a_tick(&rows).await;
    assert_eq!(pages(&f).await.vacuums, 4);
    assert!(!rows.held_back());
    let after = pages(&f).await;
    assert!(after.marked == after.all, "{after:?}");
}

/// **Who holds that run's stamps back is waited for**, though one more try was owed
/// when it ended.
#[tokio::test(flavor = "multi_thread")]
async fn a_holder_is_waited_for_though_one_more_was_owed() {
    let f = filled("marks-owed-held", 400).await;
    unmarkable(&f).await;
    let rows = passes(&f, FEW, CancellationToken::new());
    a_pass(&rows).await;
    assert_eq!(pages(&f).await.marked, 0);
    assert!(rows.held_back(), "one more is owed");
    execute(&f, "alter table sync.item reset (vacuum_index_cleanup)").await;

    let holder = open_run(&f).await;
    stamped(&f, 0, 100).await;
    a_pass(&rows).await;
    let beside = pages(&f).await;
    assert_eq!((beside.marked, beside.vacuums), (0, 3));
    assert!(rows.held_back(), "the holder is waited for");
    a_tick(&rows).await;
    assert_eq!(pages(&f).await.vacuums, 3, "none while it is open");
    holder.commit().await.unwrap();
    undisturbed(&f).await;
    a_tick(&rows).await;
    let after = pages(&f).await;
    assert!(after.whole() && after.vacuums == 4, "{after:?}");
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
    undisturbed(&f).await;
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
    undisturbed(&f).await;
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
    let reader = beside(
        &f,
        async || open_run(&f).await,
        async || stamped(&f, 0, 100).await,
    )
    .await;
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
    undisturbed(&f).await;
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
    undisturbed(&f).await;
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

    undisturbed(&f).await;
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
    undisturbed(&f).await;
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

/// Enough expired that the deletes' own vacuum is due: a thousand.
const EXPIRES: &str = "update knobas.entity set deleted_at = now(), expired = true
  where id in (select 'm:' || g from generate_series(1, 1100) g)";

/// Somebody's open transaction in another database of the server, which has written.
struct Elsewhere {
    conn: sqlx::PgConnection,
    pid: i32,
    /// The database is another test's once this is gone.
    _database: knobas_db::embedded::Connector,
}

impl Elsewhere {
    /// The database it is to write in, made before anything is open.
    async fn database() -> knobas_db::embedded::Connector {
        knobas_db::test_util::scratch_database("marks-elsewhere").await
    }

    async fn writes(database: &knobas_db::embedded::Connector) -> Self {
        let mut conn = database.connect().await.unwrap();
        let pid = sqlx::query_scalar("select pg_backend_pid()")
            .fetch_one(&mut conn)
            .await
            .unwrap();
        sqlx::raw_sql(
            "begin; insert into knobas.entity (id, kind) values ('open:' || gen_random_uuid(), 'run')",
        )
        .execute(&mut conn)
        .await
        .unwrap();
        Self {
            conn,
            pid,
            _database: database.clone(),
        }
    }
}

impl Writer for Elsewhere {
    fn elsewhere(&self) -> i32 {
        self.pid
    }
    async fn ends(mut self) {
        sqlx::raw_sql("commit")
            .execute(&mut self.conn)
            .await
            .unwrap();
        sqlx::Connection::close(self.conn).await.unwrap();
    }
}

/// One pass whose vacuum begins while a query is open that did not yet run when the
/// pass asked who is open: `ask` asks for the pass, and the table's lock keeps the
/// vacuum waiting until the query has its snapshot. The query ends after the pass.
async fn a_vacuum_beside_a_query(f: &Fixture, rows: &ExpiredRows, ask: impl Fn(&ExpiredRows)) {
    let mut asks = f
        .connector
        .with_database("postgres")
        .connect()
        .await
        .unwrap();
    let database = f.connector.database().expect("a name");
    let holder = held(f).await;
    ask(rows);
    // Asked from the other database as well: a query here while the pass looks who is
    // open would be the one it remembers.
    tokio::time::timeout(PATIENCE, async {
        while !sqlx::query_scalar::<_, bool>(
            "select exists(select from pg_stat_activity
              where datname = $1 and wait_event_type = 'Lock' and query like 'vacuum%')",
        )
        .bind(database)
        .fetch_one(&mut asks)
        .await
        .unwrap()
        {
            tokio::time::sleep(Wait::from_millis(10)).await;
        }
    })
    .await
    .expect("the vacuum waits for the table");
    let mut reader = f.connector.connect().await.unwrap();
    let pid: i32 = sqlx::query_scalar("select pg_backend_pid()")
        .fetch_one(&mut reader)
        .await
        .unwrap();
    let query = tokio::spawn(async move {
        sqlx::query("select pg_sleep(600)")
            .execute(&mut reader)
            .await
    });
    // Once it is seen asleep it is inside the query, and keeps its snapshot until it is
    // cancelled. A snapshot alone would not say so: the server takes one to parse the
    // statement too, and gives it back before the query begins.
    const SLEEPS: &str = "select exists(select from pg_stat_activity
      where pid = $1 and backend_xmin is not null and wait_event = 'PgSleep')";
    tokio::time::timeout(PATIENCE, async {
        while !sqlx::query_scalar::<_, bool>(SLEEPS)
            .bind(pid)
            .fetch_one(&mut asks)
            .await
            .unwrap()
        {
            tokio::time::sleep(Wait::from_millis(10)).await;
        }
    })
    .await
    .expect("the query has its snapshot");
    holder.rollback().await.unwrap();
    tokio::time::timeout(PATIENCE, rows.idle())
        .await
        .expect("a pass ends");
    let open: bool = sqlx::query_scalar(SLEEPS)
        .bind(pid)
        .fetch_one(&mut asks)
        .await
        .unwrap();
    assert!(open, "the query was open for the whole vacuum");
    sqlx::query("select pg_cancel_backend($1)")
        .bind(pid)
        .execute(&mut asks)
        .await
        .unwrap();
    query
        .await
        .unwrap()
        .expect_err("the query ends by being cancelled");
}

/// **The setup itself, where somebody older comes in between**: it is done over, and then
/// nobody in another database is older than the rows but the test's own writer.
#[tokio::test(flavor = "multi_thread")]
async fn a_setup_that_somebody_older_came_into_is_done_over() {
    let f = filled("marks-rounds", 400).await;
    let there = Elsewhere::database().await;
    let another = Elsewhere::database().await;
    let rounds = std::sync::atomic::AtomicU32::new(0);
    let writer = beside(
        &f,
        async || {
            let writer = Elsewhere::writes(&there).await;
            if rounds.fetch_add(1, std::sync::atomic::Ordering::Relaxed) == 0 {
                // Older than the rows, and open until this round's writer is over.
                let between = Elsewhere::writes(&another).await;
                let mut asks = another.connect().await.unwrap();
                let first = writer.pid;
                tokio::spawn(async move {
                    while sqlx::query_scalar::<_, bool>(
                        "select exists(select from pg_stat_activity
                          where pid = $1 and backend_xid is not null)",
                    )
                    .bind(first)
                    .fetch_one(&mut asks)
                    .await
                    .unwrap()
                    {
                        tokio::time::sleep(Wait::from_millis(10)).await;
                    }
                    between.ends().await;
                });
            }
            writer
        },
        async || stamped(&f, 0, 100).await,
    )
    .await;
    // Another test's writer may make it three.
    assert!(rounds.into_inner() >= 2);
    let rows = newest_row(&f).await;
    assert_eq!(
        older_elsewhere(&f, rows, writer.pid).await,
        Vec::<String>::new()
    );
    assert_eq!(older_elsewhere(&f, rows, 0).await.len(), 1, "its own");
    writer.ends().await;
}

/// **Neither of the two holds the marks back alone**: a writer in another database,
/// and a query here that begins after the pass asked who is open.
#[tokio::test(flavor = "multi_thread")]
async fn a_writer_elsewhere_or_a_query_here_alone_holds_nothing_back() {
    let f = filled("marks-apart", 400).await;
    let rows = passes(&f, FEW, CancellationToken::new());

    stamped(&f, 0, 100).await;
    undisturbed(&f).await;
    a_vacuum_beside_a_query(&f, &rows, ExpiredRows::request).await;
    let query = pages(&f).await;
    assert!(query.whole() && query.vacuums == 2, "{query:?}");
    assert!(!rows.held_back());

    let there = Elsewhere::database().await;
    let writer = beside(
        &f,
        async || Elsewhere::writes(&there).await,
        async || stamped(&f, 0, 100).await,
    )
    .await;
    a_pass(&rows).await;
    let beside = pages(&f).await;
    assert!(beside.whole() && beside.vacuums == 3, "{beside:?}");
    assert!(!rows.held_back());
    writer.ends().await;
}

/// **Accepted: both together, twice, and the marks wait for the next run's end**
/// (#3172, the fifth ruling; #3190). The query carries the writer's id, the pass sees
/// neither of them, and its one more try meets the next query.
#[tokio::test(flavor = "multi_thread")]
async fn marks_beside_a_writer_elsewhere() {
    let f = filled("marks-together", 400).await;
    let there = Elsewhere::database().await;
    let writer = beside(
        &f,
        async || Elsewhere::writes(&there).await,
        async || stamped(&f, 0, 100).await,
    )
    .await;
    let rows = passes(&f, FEW, CancellationToken::new());

    a_vacuum_beside_a_query(&f, &rows, ExpiredRows::request).await;
    let first = pages(&f).await;
    assert_eq!((first.marked, first.vacuums), (0, 2));
    assert!(rows.held_back(), "one more is owed");
    a_vacuum_beside_a_query(&f, &rows, ExpiredRows::request_held_back).await;
    let second = pages(&f).await;
    assert_eq!((second.marked, second.vacuums), (0, 3));
    assert!(!rows.held_back(), "and no other");

    writer.ends().await;
    for _ in 0..3 {
        a_tick(&rows).await;
    }
    let over = pages(&f).await;
    assert_eq!((over.marked, over.vacuums), (0, 3), "nobody asks");
    undisturbed(&f).await;
    a_pass(&rows).await;
    let after = pages(&f).await;
    assert!(after.whole(), "a run's end does: {after:?}");
}

/// **The vacuums end, whoever holds the marks back.** A writer in another database
/// stays open, and a query here is open whenever the pass looks, each time another
/// one. The pass takes each for the holder, and would vacuum at every tick. It stops
/// at five, and the tick asks no more. A run's end starts the count again.
#[tokio::test(flavor = "multi_thread")]
async fn the_vacuums_end_beside_a_writer_the_pass_cannot_see() {
    five_and_no_more("marks-five", false, None).await;
}

/// The deletes' own vacuum counts as the pass's.
#[tokio::test(flavor = "multi_thread")]
async fn the_deletes_vacuums_end_beside_a_writer_the_pass_cannot_see() {
    five_and_no_more("marks-five-deletes", true, None).await;
}

/// A vacuum that fails counts too, here one that may not wait for the table.
#[tokio::test(flavor = "multi_thread")]
async fn vacuums_that_fail_end_beside_a_writer_the_pass_cannot_see() {
    five_and_no_more("marks-five-fail", false, Some(MIRROR)).await;
}

/// Both of a pass's vacuums fail, and the pass counts once.
#[tokio::test(flavor = "multi_thread")]
async fn passes_whose_two_vacuums_fail_end_too() {
    five_and_no_more("marks-five-both-fail", true, Some(MIRROR)).await;
}

/// The deletes' own fails for good, and `sync.item`'s behind it leaves marks missing:
/// five of the one sort, however many of the other.
#[tokio::test(flavor = "multi_thread")]
async fn the_marks_own_vacuums_behind_failed_ones_end_at_five() {
    five_and_no_more("marks-five-copies-fail", true, Some(COPIES)).await;
}

/// **The vacuums end where each of them costs the pass its connection**: here the
/// server ends the session in the deletes' own, so nothing can be asked after it. The
/// one that held the marks back is gone, and the tick asks as long as it is remembered.
#[tokio::test(flavor = "multi_thread")]
async fn the_vacuums_end_where_each_one_costs_the_connection() {
    let f = filled("marks-dies", 1_500).await;
    let mut reader = f.connector.connect().await.unwrap();
    sqlx::raw_sql("begin isolation level repeatable read; select id from knobas.entity limit 1")
        .execute(&mut reader)
        .await
        .unwrap();
    execute(
        &f,
        "update knobas.entity set deleted_at = now(), expired = true
          where id in (select 'm:' || g from generate_series(1, 1100) g)",
    )
    .await;
    let connections: Arc<dyn knobas_sync::scheduler::RunConnections> =
        Arc::new(Conns(f.connector.clone()));
    let analyzer = Analyzer::new(Arc::clone(&connections));
    let rows =
        ExpiredRows::with_mark_limit(connections, analyzer.clone(), CancellationToken::new(), FEW);
    a_pass(&rows).await;
    // The analyze pass the deletes asked for is somebody to wait for as well.
    analyzer.idle().await;
    assert!(rows.held_back(), "the reader is waited for");
    sqlx::raw_sql("commit").execute(&mut reader).await.unwrap();

    let holder = holds(&f, COPIES).await;
    let database = f.connector.database().expect("a name").to_owned();
    let mut ends = f
        .connector
        .with_database("postgres")
        .connect()
        .await
        .unwrap();
    let ending = tokio::spawn(async move {
        loop {
            sqlx::query(
                "select pg_terminate_backend(pid) from pg_stat_activity
                  where datname = $1 and wait_event_type = 'Lock' and query like 'vacuum%'",
            )
            .bind(&database)
            .execute(&mut ends)
            .await
            .unwrap();
            tokio::time::sleep(Wait::from_millis(10)).await;
        }
    });
    let mut asked = 0;
    for _ in 0..40 {
        // As the scheduler's tick does.
        if rows.held_back() {
            asked += 1;
            a_tick(&rows).await;
        }
    }
    assert_eq!(asked, 2, "one behind the reader and the one more");

    ending.abort();
    holder.rollback().await.unwrap();
    undisturbed(&f).await;
    a_pass(&rows).await;
    no_longer_held_back(&rows).await;
    let after = pages(&f).await;
    assert!(after.marked == after.all, "{after:?}");
    assert_eq!(copies(&f).await.1, 0, "what the deletes left is freed");
}

/// **Marks that can't be asked for after a vacuum count as missing**, and not as a
/// reason to vacuum at every tick: here what asks for them is dropped meanwhile.
#[tokio::test(flavor = "multi_thread")]
async fn the_vacuums_end_where_the_marks_cannot_be_asked_for_after_them() {
    let f = filled("marks-unasked", 400).await;
    let mut reader = f.connector.connect().await.unwrap();
    sqlx::raw_sql("begin isolation level repeatable read; select id from knobas.entity limit 1")
        .execute(&mut reader)
        .await
        .unwrap();
    stamped(&f, 0, 100).await;
    let rows = passes(&f, FEW, CancellationToken::new());
    a_pass(&rows).await;
    assert!(rows.held_back(), "the reader is waited for");
    sqlx::raw_sql("commit").execute(&mut reader).await.unwrap();
    let mut asked = 0;
    for _ in 0..8 {
        if rows.held_back() {
            asked += 1;
            // Each vacuum finds marks missing, and may well bring them all.
            stamped(&f, 0, 100).await;
            undisturbed(&f).await;
            let holder = held(&f).await;
            rows.request_held_back();
            answers(&f, 1, VACUUM_WAITS).await;
            execute(&f, "drop extension pg_visibility").await;
            holder.rollback().await.unwrap();
            tokio::time::timeout(PATIENCE, rows.idle())
                .await
                .expect("a pass ends");
        }
    }
    assert_eq!(asked, 2, "one behind the reader and the one more");
    let after = pages(&f).await;
    assert!(after.marked == after.all, "{after:?}");
}

/// The same behind the deletes' own vacuum, which goes through: what asks for the marks
/// is missing. A query is open at each vacuum, so that one stays due.
#[tokio::test(flavor = "multi_thread")]
async fn the_deletes_vacuums_end_where_the_marks_cannot_be_asked_for_after_them() {
    let f = filled("marks-deletes-unasked", 1_500).await;
    let there = Elsewhere::database().await;
    let writer = beside(
        &f,
        async || Elsewhere::writes(&there).await,
        async || execute(&f, EXPIRES).await,
    )
    .await;
    let connections: Arc<dyn knobas_sync::scheduler::RunConnections> =
        Arc::new(Conns(f.connector.clone()));
    let analyzer = Analyzer::new(Arc::clone(&connections));
    let rows =
        ExpiredRows::with_mark_limit(connections, analyzer.clone(), CancellationToken::new(), FEW);
    let mut reader = f.connector.connect().await.unwrap();
    sqlx::raw_sql(READS).execute(&mut reader).await.unwrap();
    a_pass(&rows).await;
    // The analyze pass the deletes asked for is somebody to wait for as well.
    analyzer.idle().await;
    assert!(rows.held_back(), "the query is waited for");
    let before = copies(&f).await.0;

    execute(
        &f,
        "alter function pg_visibility_map_summary(regclass) rename to not_there",
    )
    .await;
    let mut asked = 0;
    for _ in 0..40 {
        sqlx::raw_sql(READS_ON).execute(&mut reader).await.unwrap();
        // As the scheduler's tick does.
        if rows.held_back() {
            asked += 1;
            a_tick(&rows).await;
        }
    }
    assert_eq!(
        (asked, copies(&f).await.0 - before),
        (2, 2),
        "one behind the query and the one more, and each went through"
    );
    execute(
        &f,
        "alter function not_there(regclass) rename to pg_visibility_map_summary",
    )
    .await;

    sqlx::raw_sql("commit").execute(&mut reader).await.unwrap();
    writer.ends().await;
    undisturbed(&f).await;
    a_pass(&rows).await;
    no_longer_held_back(&rows).await;
    let after = pages(&f).await;
    assert!(after.marked == after.all, "{after:?}");
    assert_eq!(copies(&f).await.1, 0, "what the deletes left is freed");
}

/// **`sync.item` gets its own vacuum where the deletes' one failed**, in the same pass:
/// somebody holds the search copies, which that one takes first. A fault there that
/// lasts would otherwise keep every page unmarked.
#[tokio::test(flavor = "multi_thread")]
async fn the_marks_come_though_the_deletes_own_vacuum_failed() {
    let f = filled("marks-deletes-fail", 1_500).await;
    execute(
        &f,
        "update knobas.entity set deleted_at = now(), expired = true
          where id in (select 'm:' || g from generate_series(1, 1100) g)",
    )
    .await;
    execute(&f, LOCKS_FAIL).await;
    let holder = holds(&f, COPIES).await;
    let connections: Arc<dyn knobas_sync::scheduler::RunConnections> =
        Arc::new(Conns(f.connector.clone()));
    let analyzer = Analyzer::new(Arc::clone(&connections));
    let rows =
        ExpiredRows::with_mark_limit(connections, analyzer.clone(), CancellationToken::new(), FEW);
    undisturbed(&f).await;
    a_pass(&rows).await;
    analyzer.idle().await;
    let after = pages(&f).await;
    assert!(after.marked == after.all, "{after:?}");
    assert_eq!(after.vacuums, 2, "the fixture's and its own");
    assert!(!rows.held_back(), "nothing to wait for");

    holder.rollback().await.unwrap();
    undisturbed(&f).await;
    a_pass(&rows).await;
    assert_eq!(copies(&f).await.1, 0, "the next run's pass frees the rest");
}

/// A query that is open from here on, with a snapshot as old as the oldest writer.
const READS: &str = "begin isolation level repeatable read; select id from knobas.entity limit 1";

/// The next one in its place.
const READS_ON: &str =
    "commit; begin isolation level repeatable read; select id from knobas.entity limit 1";

/// `deletes`: the deletes' own vacuum is due. `lock`: what somebody holds, so that a
/// vacuum of it fails.
async fn five_and_no_more(label: &str, deletes: bool, lock: Option<&'static str>) {
    // The deletes' own vacuum takes a thousand to be due.
    let f = filled(label, if deletes { 1_500 } else { 400 }).await;
    let there = Elsewhere::database().await;
    let writer = beside(
        &f,
        async || Elsewhere::writes(&there).await,
        async || {
            stamped(&f, 0, 100).await;
            if deletes {
                execute(&f, EXPIRES).await;
            }
        },
    )
    .await;
    let connections: Arc<dyn knobas_sync::scheduler::RunConnections> =
        Arc::new(Conns(f.connector.clone()));
    let analyzer = Analyzer::new(Arc::clone(&connections));
    let rows =
        ExpiredRows::with_mark_limit(connections, analyzer.clone(), CancellationToken::new(), FEW);
    let mut holder = None;
    if let Some(lock) = lock {
        execute(&f, LOCKS_FAIL).await;
        holder = Some(holds(&f, lock).await);
    }
    // A query as old as the writer, until the next one takes its place.
    let mut reader = f.connector.connect().await.unwrap();
    sqlx::raw_sql(READS).execute(&mut reader).await.unwrap();

    let vacuums = async || pages(&f).await.vacuums - 1;
    let made = |n: i64| if lock == Some(MIRROR) { 0 } else { n };
    a_pass(&rows).await;
    // The analyze pass the deletes asked for is somebody to wait for as well.
    analyzer.idle().await;
    assert_eq!(vacuums().await, made(1));
    for _ in 0..6 {
        a_tick(&rows).await;
    }
    assert_eq!(
        vacuums().await,
        made(1),
        "none while the same query is open"
    );
    assert!(rows.held_back(), "and a pass without one doesn't count");
    let mut asked = 0;
    for _ in 0..40 {
        sqlx::raw_sql(READS_ON).execute(&mut reader).await.unwrap();
        // As the scheduler's tick does.
        if rows.held_back() {
            asked += 1;
            a_tick(&rows).await;
        }
    }
    assert_eq!(
        (asked, vacuums().await),
        (4, made(5)),
        "five, and then rest"
    );
    assert_eq!(pages(&f).await.marked, 0);
    a_pass(&rows).await;
    assert!(rows.held_back(), "a run's end starts the count again");
    assert_eq!(vacuums().await, made(6));

    sqlx::raw_sql("commit").execute(&mut reader).await.unwrap();
    writer.ends().await;
    if let Some(holder) = holder {
        holder.rollback().await.unwrap();
        execute(
            &f,
            "do $$ begin execute format('alter database %I reset lock_timeout', current_database()); end $$",
        )
        .await;
    }
    undisturbed(&f).await;
    a_pass(&rows).await;
    no_longer_held_back(&rows).await;
    let after = pages(&f).await;
    assert!(after.marked == after.all, "{after:?}");
}
