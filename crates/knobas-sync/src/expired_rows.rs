//! **An expired item's rows are deleted** (#3138, ADR-0068 as amended
//! 2026-12-20; ruled by Björn).
//!
//! A run marks an item expired ([`crate::expiry`]) and no more. Until #3138
//! its two rows, `knobas.entity` and `sync.item`, stayed for good, and every
//! search read all of them. A pass behind the runs now deletes them, a batch
//! at a time ([`delete_batch`]). What expired before is deleted the same way.
//!
//! **Only what expired.** A tombstone a sweep or an adapter made is not
//! marked, and stays. Nor is an item that is hidden because its source is off.
//!
//! **Nothing a reader made is lost.** An expired item that something of the
//! reader's still names keeps both its rows ([`NAMED`] lists what), hidden
//! as any expired item is, and goes at the first pass after that is gone. So
//! does an expired parent a live item leaves with: without its rows no later
//! run would find that item ([`crate::expiry`]'s `ORPHANED`).
//!
//! **Not in the run.** A run holds what it touched until it commits, across
//! its network work (contract section 10.6(c)), and a link a reader draws to an
//! item waits for whoever deletes it. After the commit a batch holds its rows
//! for a fraction of a second.
//!
//! **It waits for nobody.** Each batch is a transaction of its own and takes
//! the rows nobody holds (`skip locked`). What a run holds, the pass after that
//! run takes. A batch that has to wait all the same, for a row the cascade
//! reaches, gives up after half a second, rolls back and ends the pass. A
//! quit in the middle loses at most the batch it cut, which the next start's
//! pass takes again.
//!
//! An item its source hands again after its rows went is written as any new
//! item is.
//!
//! **The same pass marks `sync.item`'s pages all visible again** (#3172). A run
//! stamps every row it saw, and that takes the mark off the row's page. Without
//! marks no index answers alone, and a browse reads the table whole. Autovacuum
//! comes by the count of dead rows, and a reader who meets such a page clears
//! them away and marks nothing, as does the next run: after a few searches
//! nothing is due, and the marks stay gone. So the pass asks the visibility map
//! itself ([`MARK_LIMIT`]) and vacuums where too much of it is missing.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use chrono::{DateTime, Utc};
use sqlx::{Connection as _, PgConnection};
use tokio_util::sync::CancellationToken;

use crate::analyze::Analyzer;
use crate::passes::Passes;
use crate::scheduler::RunConnections;

/// How many expired items one batch looks at. 1,000 cost about 0.2 s of
/// server time on a GitHub runner, 36 keys and triggers each.
pub const BATCH: i64 = 1_000;

/// The shortest pause between two batches. The pause is as long as the batch
/// took where that is longer, so a pass never keeps the server busy for more
/// than half of the time.
const LEAST_PAUSE: Duration = Duration::from_millis(200);

/// What a batch's transaction runs under.
///
/// * **How long it waits** for a row somebody else holds before it gives up.
///   Under PostgreSQL's own `deadlock_timeout` (1 s), so where a batch and a run
///   wait for each other, the batch is the one that ends.
/// * **By index and by nested loop alone.** Every statement here asks for at most
///   [`BATCH`] ids. The planner can't know that next to nothing names them, and
///   it plans from statistics that a pass before this one, or a sync that has
///   just committed, has made wrong. Left to choose, right after a big pass, it
///   took 209,751 blocks to find that 500 items are still needed.
const SETTINGS: &str = "set local lock_timeout = '500ms';
  set local enable_seqscan = off;
  set local enable_hashjoin = off;
  set local enable_mergejoin = off";

/// The SQLSTATE of a statement its `lock_timeout` ended ([`SETTINGS`]).
const LOCK_NOT_AVAILABLE: &str = "55P03";

/// The next `$2` expired entities after the id `$1`, read without a lock. Where
/// nothing is to go, the deleting asks no more than this and [`NAMED`], and locks
/// and writes nothing.
const NEXT: &str = "select e.id from knobas.entity e
  where e.expired and e.id > $1
  order by e.id
  limit $2";

/// Lock those of `$1` that are still expired, but the ones somebody holds: a
/// run that writes one, or a reader who is linking to it (a foreign key's `for
/// key share`).
const TAKE: &str = "select e.id from knobas.entity e
  where e.id = any($1) and e.expired
  order by e.id
    for update skip locked";

/// Those of `$1` that have a mirror row.
const MIRRORED: &str = "select i.entity_id from sync.item i where i.entity_id = any($1)";

/// Lock the mirror rows of `$1`, but those somebody holds. A run stamps an item
/// it was handed again without touching its entity, so holding the entity isn't
/// enough.
const TAKE_MIRRORED: &str = "select i.entity_id from sync.item i
  where i.entity_id = any($1)
    for update skip locked";

/// Those of `$1` that something still needs, each as often as it is named.
///
/// * **`knobas.link`**, either end, in any state but a proposal nobody
///   answered. A confirmed link made after the item expired; a withdrawn link
///   and a dismissed proposal, which are the reader's word that the pair is not
///   to be proposed again.
/// * **`knobas.context`**: a job anchored on it.
/// * **Tracked time**: a block, the timer, a worklog, an observation. Their
///   title is the entity's.
/// * **`knobas.write_queue`**: a write to it, sent or not, and one whose answer
///   is to be linked to it.
/// * **A link set** that has it as a member or in a rule, and the steps of a
///   *Start work*.
/// * **What the cascade would take without a word**: a checkout's path set by
///   hand and a monitor somebody hid.
/// * **A live item that leaves with it**, by the parent a run stored.
///
/// Its source's state is no part of it. What expired goes whether the source is
/// on, off or removed; an item that is only hidden because its source is off
/// never expired.
///
/// What else is keyed by an item's id (a favourite, *Hide here*, an inbox
/// decision, a read run, *Viewed* files) has no title to lose: it stays where
/// it is, and holds again if the item comes back.
///
/// **Each table is asked once for the whole batch**, by its index, and not once
/// an item: what is kept only grows, and a pass at rest looks at all of it after
/// every run. Only for what is a parent at all is a live item looked for, up to
/// the first.
///
/// The time a person states and a link set's member have no foreign key and are
/// kept from naming a deleted item by their writers, which hold it first
/// ([`knobas_core::hold`]). The rest with none may name one that is gone: a
/// write and a *Start work*, whose source still has the item; an observation
/// and the block knobas offers from it, which nobody stated; a rule, which may
/// name what nobody mirrors; and the link a sent write owes (`link_to`), which
/// is refused if its item is gone already and dropped if it goes later.
///
/// A table that comes to name an item has to be judged here:
/// `every_column_that_names_an_item_is_judged` fails until it is.
const NAMED: &str = "select l.from_id from knobas.link l
  where l.from_id = any($1) and (l.confirmed_at is not null or l.deleted_at is not null)
 union all
 select l.to_id from knobas.link l
  where l.to_id = any($1) and (l.confirmed_at is not null or l.deleted_at is not null)
 union all
 select c.anchor_id from knobas.context c where c.anchor_id = any($1)
 union all
 select b.entity_id from knobas.block b where b.entity_id = any($1)
 union all
 select t.entity_id from knobas.timer t where t.entity_id = any($1)
 union all
 select w.entity_id from knobas.worklog w where w.entity_id = any($1)
 union all
 select h.entity_id from knobas.heartbeat h where h.entity_id = any($1)
 union all
 select q.entity_id from knobas.write_queue q where q.entity_id = any($1)
 union all
 select q.link_to from knobas.write_queue q where q.link_to = any($1)
 union all
 select m.entity_id from knobas.link_set_member m where m.entity_id = any($1)
 union all
 select r.value from knobas.link_set_rule r where r.value = any($1)
 union all
 select s.ticket_id from knobas.start_work_step s where s.ticket_id = any($1)
 union all
 select o.entity_id from knobas.checkout_override o where o.entity_id = any($1)
 union all
 select h.entity_id from knobas.monitor_hidden h where h.entity_id = any($1)
 union all
 select parent.id
   from (select distinct w.parent_id as id from sync.item_leaves_with w
          where w.parent_id = any($1)) parent
  cross join lateral (select from sync.item_leaves_with w
                        join knobas.entity child on child.id = w.entity_id
                                                and child.deleted_at is null
                       where w.parent_id = parent.id
                       limit 1) one";

/// What goes before the entities `$1`: the proposals nobody answered, which
/// are knobas's own and whose key would refuse the delete, and what the engine
/// keeps of an item in tables with no foreign key. The rest cascades.
const BESIDE: [&str; 3] = [
    "delete from knobas.link l
      where (l.from_id = any($1) or l.to_id = any($1))
        and l.confirmed_at is null and l.deleted_at is null",
    "delete from sync.item_leaves_with where entity_id = any($1)",
    "delete from sync.item_readable where entity_id = any($1)",
];

/// Delete the entities `$1` and all that cascades from them. One whose
/// proposal the reader confirmed since [`NAMED`] was asked stays.
const DELETE: &str = "delete from knobas.entity e
  where e.id = any($1) and e.expired
    and not exists (select 1 from knobas.link l where l.from_id = e.id)
    and not exists (select 1 from knobas.link l where l.to_id = e.id)";

/// How many deleted items make a vacuum worth its reading, beside their share
/// ([`VACUUM_SHARE`]).
const VACUUM_AT_LEAST: u64 = 1_000;

/// The share of the mirror's items that has to be deleted since the last vacuum
/// for the next one: a fiftieth. Below that PostgreSQL's own leaves the indexes
/// for later anyway.
const VACUUM_SHARE: f64 = 0.02;

/// What a search matches and draws from: the rows of a deleted item stay there
/// to be read and thrown away until a vacuum, and autovacuum comes only once a
/// fifth of a table is dead (50 rows and 20 %).
///
/// It frees their pages for later rows and doesn't shrink an index's file. The
/// planner prices reading an index whole by the file, so after a big pass a
/// browse may still be planned as if they were there (#3150).
const VACUUM: &str = "vacuum (analyze) sync.item_search, sync.item_initial, sync.item,
  sync.item_field, knobas.entity";

/// How much of `sync.item` may stand unmarked before a pass vacuums it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MarkLimit {
    /// So many pages,
    pub at_least: i64,
    /// and so large a share of the file, whose pages the vacuum reads.
    pub share: f64,
}

/// The app's own limit: 1,000 pages and a fiftieth of the file.
pub const MARK_LIMIT: MarkLimit = MarkLimit {
    at_least: 1_000,
    share: 0.02,
};

/// How many passes behind one run may vacuum and leave marks missing: the first, one
/// for each of three transactions that held them back, and the one more.
///
/// After them the pass **forgets what it waited for, and that is meant**: the marks
/// may stay missing until a run ends and the count starts again. Where the one that
/// holds them back is not among those the pass can see ([`OLDEST_OPEN`]), it would
/// otherwise vacuum at every tick, for as long as that one is open.
const FRUITLESS_AT_MOST: u32 = 5;

/// How often a pass that a run asked for and that broke off is made again, by the
/// scheduler's tick: its connection was gone in the middle, say, or a batch met an
/// error. Then it is left until a run ends. Without an end, a batch that fails on the
/// same row every time would walk every expired item at each tick.
const AGAIN_AT_MOST: u32 = 2;

/// Whether `$1` pages and a share of `$2` of `sync.item` have no mark in its
/// visibility map, which is what a scan asks, or are missing from the count the
/// planner prices by (`relallvisible`, as of the last vacuum or analyze).
///
/// Every run's stamps add up here, with nothing to count and nothing for a quit
/// to lose. The share is of the file and not of the items: empty pages keep their
/// mark, so in a file that shrank a run that stamps every item unmarks few.
const MARKS_MISSING: &str = "select off >= $1 and off >= $2 * pages
  from (select greatest(f.pages - m.all_visible, abs(c.relallvisible - m.all_visible)) as off,
               f.pages
          from pg_class c,
               lateral (select pg_relation_size(c.oid)
                                 / current_setting('block_size')::bigint as pages) f,
               lateral pg_visibility_map_summary(c.oid::regclass) m
         where c.oid = 'sync.item'::regclass) t";

/// Whether the file has `$1` pages at all, and whether the map can be asked. So a
/// small mirror is left alone, without the extension.
const ASKABLE: &str = "select pg_relation_size('sync.item')
         / current_setting('block_size')::bigint >= $1,
       exists(select from pg_extension where extname = 'pg_visibility')";

/// The SQLSTATE of a role that may not ask the map, on a server somebody else
/// runs.
const INSUFFICIENT_PRIVILEGE: &str = "42501";

/// What marks them. `sync.item` alone: a stamp touches no other table a search
/// matches in. With an analyze, which autovacuum owes after a stamp anyway, so
/// the launcher's kept plans are made anew once and not twice.
const MARK: &str = "vacuum (analyze) sync.item";

/// The open transaction of somebody else's that a vacuum has to spare the oldest
/// versions of rows for: a run, a backup, an analyze of autovacuum's. That goes by
/// transaction ids and not by when it began: a run takes its id at its first
/// write, which may be long after.
///
/// Only one older than the transaction id `$1`, the next one at the first vacuum
/// that marked too little. It may have begun after that: a backup that starts while
/// a run is open sees the run as open and takes its age over. One whose snapshot is
/// newer holds nothing of these stamps.
///
/// Of those as old as each other, the one whose own id it is: every query that
/// starts while a run is open is as old as the run, and is over long before it.
///
/// **A writer in another database of the server is not listed.** It holds nothing
/// back by itself. But a snapshot is as old as the oldest id running anywhere on the
/// server, so a query here that is open when the vacuum begins carries that writer's
/// id, and the vacuum spares what it may see. The pass then remembers the query, or
/// nobody where it began just after this was asked, and the marks may wait for the
/// next run's end. Waiting for the writer would be worse: mostly no query is open and
/// the marks come beside it. [`FRUITLESS_AT_MOST`] bounds what it costs. On the app's
/// own server no client session outside `knobas` writes, only autovacuum's analyzes of
/// `template1`, for some milliseconds. On one that somebody else runs any may.
///
/// Nothing else holds one back on the app's own server. A prepared transaction
/// has no backend to list, but `max_prepared_transactions` is 0 unless somebody
/// sets it, and knobas makes no replication slot. On a server somebody else runs, a
/// slot would cost two vacuums behind every run until it is gone, and a prepared
/// transaction up to [`FRUITLESS_AT_MOST`], for queries here carry its id. The pages a
/// vacuum leaves unmarked by itself, with dead rows it keeps for the next one,
/// are under a fiftieth of the file, so under [`MARK_LIMIT`].
const OLDEST_OPEN: &str = "select a.pid, a.xact_start from pg_stat_activity a
  where a.datname = current_database() and a.pid <> pg_backend_pid()
    and a.xact_start is not null
    and greatest(age(a.backend_xid), age(a.backend_xmin)) > age($1::bigint::text::xid8::xid)
  order by greatest(age(a.backend_xid), age(a.backend_xmin)) desc,
           age(a.backend_xid) desc nulls last
  limit 1";

/// The next transaction id. A snapshot's own upper end is the last finished one's
/// and one more, which an open transaction may have; the age counts from the next.
const NEXT_ID: &str = "select x.seen::text::bigint + age(x.seen::xid)
  from (select pg_snapshot_xmax(pg_current_snapshot()) as seen) x";

/// Whether the transaction [`OLDEST_OPEN`] answered is still open.
const STILL_OPEN: &str = "select exists(select from pg_stat_activity a
  where a.pid = $1 and a.xact_start = $2)";

/// A transaction by its backend and when it began.
type Open = (i32, DateTime<Utc>);

/// What a pass that left marks missing waits for before the next vacuum.
#[derive(Debug, Clone, Copy)]
enum Waiting {
    /// Somebody's transaction, beside which the last vacuum could mark too little.
    For {
        by: Open,
        /// The next transaction id at the first such vacuum ([`OLDEST_OPEN`]).
        before: i64,
    },
    /// Nothing but the next look. Marks were missing and nobody was open, so what
    /// kept them away may be over by then. Once: a file that can't be marked is
    /// left alone after it, until a run ends, whose pass starts over.
    OneMore,
}

/// What became of the vacuum for what was deleted ([`VACUUM`]), in one pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DeletesVacuum {
    /// None was due, or the one that is waited for is still open.
    NotDue,
    /// It is the pass's vacuum, for it is of `sync.item` too.
    Made,
    /// It may not have come to `sync.item`.
    Failed,
}

/// What the step for the marks found ([`Inner::mark`]).
enum Marks {
    /// They are there, or no pass of knobas's can bring them.
    Settled,
    /// No vacuum was made, for the holder is still open or the quit came.
    Untouched,
    /// This pass's vacuum left some missing. With whom it was made beside, if
    /// anybody is known.
    Missing(Option<Waiting>),
}

/// What one batch did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Batch {
    /// The last expired item it looked at, which the next batch starts after.
    /// `None` when there was none left to look at.
    pub last: Option<String>,
    /// How many items it deleted.
    pub deleted: u64,
}

/// Delete those of the next `at_most` expired items after the id `after` that
/// nothing needs any more, in a transaction of its own.
///
/// # Errors
///
/// The database's, with everything rolled back: also for a row somebody else
/// held for longer than half a second.
pub async fn delete_batch(
    conn: &mut PgConnection,
    after: &str,
    at_most: i64,
) -> Result<Batch, sqlx::Error> {
    let mut tx = conn.begin().await?;
    sqlx::raw_sql(SETTINGS).execute(&mut *tx).await?;
    let ids: Vec<String> = sqlx::query_scalar(NEXT)
        .bind(after)
        .bind(at_most)
        .fetch_all(&mut *tx)
        .await?;
    let Some(last) = ids.last().cloned() else {
        tx.commit().await?;
        return Ok(Batch::default());
    };
    let mut gone = unnamed(&mut tx, ids).await?;
    if !gone.is_empty() {
        // Asked again once they are held: a statement after the one that locked
        // them sees whatever committed until then, and nothing can name one of
        // them after it.
        gone = sqlx::query_scalar(TAKE)
            .bind(&gone)
            .fetch_all(&mut *tx)
            .await?;
        let mirrored: HashSet<String> = named_by(&mut tx, MIRRORED, &gone).await?;
        let free: HashSet<String> = named_by(&mut tx, TAKE_MIRRORED, &gone).await?;
        gone.retain(|id| !mirrored.contains(id) || free.contains(id));
        gone = unnamed(&mut tx, gone).await?;
    }
    let mut deleted = 0;
    if !gone.is_empty() {
        for beside in BESIDE {
            sqlx::query(beside).bind(&gone).execute(&mut *tx).await?;
        }
        deleted = sqlx::query(DELETE)
            .bind(&gone)
            .execute(&mut *tx)
            .await?
            .rows_affected();
    }
    tx.commit().await?;
    Ok(Batch {
        last: Some(last),
        deleted,
    })
}

/// Those of `ids` that nothing needs any more ([`NAMED`]).
async fn unnamed(
    conn: &mut PgConnection,
    mut ids: Vec<String>,
) -> Result<Vec<String>, sqlx::Error> {
    let named = named_by(conn, NAMED, &ids).await?;
    ids.retain(|id| !named.contains(id));
    Ok(ids)
}

/// The ids `sql` answers for `ids`, each once.
async fn named_by(
    conn: &mut PgConnection,
    sql: &'static str,
    ids: &[String],
) -> Result<HashSet<String>, sqlx::Error> {
    let found: Vec<String> = sqlx::query_scalar(sql).bind(ids).fetch_all(conn).await?;
    Ok(found.into_iter().collect())
}

/// Walk every expired item once, batch after batch, and delete what nothing
/// needs any more. Answers how many went, and the error that stopped it, if one
/// did: the batches before it are deleted all the same. Ends early without one
/// where `quit` is cancelled and where a batch met a row somebody held on to.
pub async fn pass(
    conn: &mut PgConnection,
    quit: &CancellationToken,
    at_most: i64,
    least_pause: Duration,
) -> (u64, Result<(), sqlx::Error>) {
    let mut after = String::new();
    let mut deleted = 0;
    loop {
        let started = std::time::Instant::now();
        let batch = tokio::select! {
            biased;
            () = quit.cancelled() => return (deleted, Ok(())),
            batch = delete_batch(conn, &after, at_most) => batch,
        };
        let batch = match batch {
            Ok(batch) => batch,
            Err(sqlx::Error::Database(error))
                if error.code().as_deref() == Some(LOCK_NOT_AVAILABLE) =>
            {
                tracing::debug!(%error, "an expired item is in use: the next pass takes it");
                return (deleted, Ok(()));
            }
            Err(error) => return (deleted, Err(error)),
        };
        deleted += batch.deleted;
        let Some(last) = batch.last else {
            return (deleted, Ok(()));
        };
        after = last;
        tokio::select! {
            biased;
            () = quit.cancelled() => return (deleted, Ok(())),
            () = tokio::time::sleep(started.elapsed().max(least_pause)) => {}
        }
    }
}

/// The pass that deletes expired items and then marks `sync.item`'s pages all
/// visible where a run took too many marks away, shared by every caller in the
/// process and one at a time, as the analyze pass is. Cheap to clone.
///
/// **Not joined at shutdown**, as that one isn't: the quit's token ends it where
/// it stands, and a batch it had begun rolls back with its connection.
#[derive(Clone)]
pub struct ExpiredRows {
    inner: Arc<Inner>,
    passes: Arc<Passes>,
}

struct Inner {
    connections: Arc<dyn RunConnections>,
    analyzer: Analyzer,
    quit: CancellationToken,
    /// How many deleted items no vacuum has freed yet ([`VACUUM`]). A start
    /// counts from none: what a quit forgets is left to autovacuum, or to the
    /// next items that expire.
    unvacuumed: AtomicU64,
    /// How much of `sync.item` may stand unmarked.
    limit: MarkLimit,
    /// Whether the next pass was asked for by more than the tick: it deletes what
    /// expired, and looks at the marks whether or not anything is waited for.
    in_full: AtomicBool,
    /// What the next vacuum for marks waits for. As long as something is here the
    /// scheduler's tick asks for passes: whoever holds the marks back need not be a
    /// run, whose end asks.
    waiting: Mutex<Option<Waiting>>,
    /// How many passes vacuumed and left marks missing since a run last asked for one
    /// ([`FRUITLESS_AT_MOST`]).
    fruitless: AtomicU32,
    /// How often the last pass a run asked for may still be made again, for it broke off
    /// ([`AGAIN_AT_MOST`]). 0 where it went through, and while a pass is under way: the
    /// tick would ask for one more meanwhile, which would follow at once and not at a
    /// later look.
    again: AtomicU32,
}

impl ExpiredRows {
    /// Passes on connections of their own from `connections`, until `quit`.
    /// One that deleted something asks `analyzer` for a pass.
    #[must_use]
    pub fn new(
        connections: Arc<dyn RunConnections>,
        analyzer: Analyzer,
        quit: CancellationToken,
    ) -> Self {
        Self::with_mark_limit(connections, analyzer, quit, MARK_LIMIT)
    }

    /// [`new`](Self::new), vacuuming `sync.item` past `limit` rather than past the
    /// app's own.
    #[must_use]
    pub fn with_mark_limit(
        connections: Arc<dyn RunConnections>,
        analyzer: Analyzer,
        quit: CancellationToken,
        limit: MarkLimit,
    ) -> Self {
        Self {
            inner: Arc::new(Inner {
                connections,
                analyzer,
                quit,
                unvacuumed: AtomicU64::new(0),
                limit,
                in_full: AtomicBool::new(false),
                waiting: Mutex::new(None),
                fruitless: AtomicU32::new(0),
                again: AtomicU32::new(0),
            }),
            passes: Passes::new(),
        }
    }

    /// Ask for a pass, and do not wait for it. A request during one is one
    /// more pass after it.
    pub fn request(&self) {
        self.inner.in_full.store(true, Ordering::Release);
        self.pass_soon();
    }

    /// Ask for what is waited for ([`held_back`](Self::held_back)) alone, as the
    /// scheduler's tick does: a pass that walks no expired items, and that does
    /// nothing where nothing is waited for any more once it starts. Where the pass a
    /// run asked for broke off, it is that one made again.
    pub fn request_held_back(&self) {
        self.pass_soon();
    }

    fn pass_soon(&self) {
        let inner = Arc::clone(&self.inner);
        self.passes.request(move || {
            let inner = Arc::clone(&inner);
            async move {
                if let Err(error) = inner.pass().await {
                    tracing::warn!(%error, "no connection to delete expired items on");
                }
            }
        });
    }

    /// Wait until no pass is running and none is owed.
    pub async fn idle(&self) {
        self.passes.idle().await;
    }

    /// Whether a later pass may bring what this one could not, so that one is to be
    /// asked for: somebody's transaction holds the marks back, one more try is owed,
    /// or the pass a run asked for got no connection or broke off.
    #[must_use]
    pub fn held_back(&self) -> bool {
        self.inner.waiting().is_some()
            || self.inner.in_full.load(Ordering::Acquire)
            || self.inner.again.load(Ordering::Acquire) > 0
    }

    /// How many passes have finished.
    #[must_use]
    pub fn passes(&self) -> u64 {
        self.passes.finished()
    }
}

impl Inner {
    /// One pass: what it deleted counts, however it ended.
    async fn pass(&self) -> Result<(), sqlx::Error> {
        if self.quit.is_cancelled() {
            return Ok(());
        }
        // A tick during the pass before may have asked for what that one settled.
        // Starting over then would owe one more try again, and so for ever.
        let asked = self.in_full.swap(false, Ordering::AcqRel);
        let again = !asked && self.again.load(Ordering::Acquire) > 0;
        if !asked && !again && self.waiting().is_none() {
            return Ok(());
        }
        let mut conn = match self.connections.open().await {
            Ok(conn) => conn,
            Err(error) => {
                // Still owed to whoever asked, and the tick asks for it.
                self.in_full.fetch_or(asked, Ordering::AcqRel);
                return Err(error);
            }
        };
        // How often this one may be made again, if it breaks off.
        let mut left = self.again.swap(0, Ordering::AcqRel).saturating_sub(1);
        if asked {
            self.fruitless.store(0, Ordering::Relaxed);
            left = AGAIN_AT_MOST;
        }
        // Made again, the count of fruitless vacuums goes on: a connection that dies in
        // every one would otherwise get round its end.
        let (deleted, ended) = if asked || again {
            // The run has just made stamps of its own, and the try that is owed belongs
            // to the ones before, or to a pass that could not ask who holds these back.
            if matches!(self.waiting(), Some(Waiting::OneMore)) {
                self.wait_for(None);
            }
            pass(&mut conn, &self.quit, BATCH, LEAST_PAUSE).await
        } else {
            (0, Ok(()))
        };
        let mut broke_off = false;
        if let Err(error) = ended {
            tracing::warn!(deleted, %error, "deleting expired items stopped early");
            broke_off = true;
        }
        self.unvacuumed.fetch_add(deleted, Ordering::Relaxed);
        if let Err(error) = self.vacuum(&mut conn).await {
            tracing::warn!(%error, "marking the mirror's pages all visible failed");
            broke_off = true;
        }
        if broke_off && (asked || again) {
            self.again.store(left, Ordering::Release);
            if left == 0 {
                tracing::warn!(
                    "the pass behind a sync broke off each time: not made again in full until the next sync ends"
                );
            }
        }
        if deleted > 0 {
            tracing::info!(deleted, "deleted expired items");
            self.analyzer.request();
        }
        if let Err(error) = conn.close().await {
            tracing::debug!(%error, "closing the connection that deleted expired items failed");
        }
        Ok(())
    }

    /// The pass's vacuum, for what it deleted or for the marks.
    ///
    /// **None while the transaction that is waited for is open.** It could free
    /// nothing and mark nothing, what it left would be due again, and the tick asks
    /// for a pass every few seconds meanwhile. What was deleted stays counted.
    ///
    /// # Errors
    ///
    /// The database's, where it could not be asked what is to be vacuumed, or after a
    /// vacuum who holds the marks back.
    async fn vacuum(&self, conn: &mut PgConnection) -> Result<(), sqlx::Error> {
        let held = self.still_held_back(conn).await?;
        let deletes = if held {
            DeletesVacuum::NotDue
        } else {
            self.vacuum_where_due(conn).await.unwrap_or_else(|error| {
                tracing::warn!(%error, "looking whether the expired items want a vacuum failed");
                DeletesVacuum::NotDue
            })
        };
        // It may have cut that vacuum, whose connection would only wait for it.
        if self.quit.is_cancelled() {
            return Ok(());
        }
        self.mark_where_due(conn, held, deletes).await?;
        // Somebody else brought the marks, so nobody is waited for and no tick asks:
        // what the deletes left is not to wait for the next run.
        if held && self.waiting().is_none() {
            self.vacuum_where_due(conn).await?;
        }
        Ok(())
    }

    /// Whether the transaction that is waited for is still open.
    async fn still_held_back(&self, conn: &mut PgConnection) -> Result<bool, sqlx::Error> {
        let Some(Waiting::For {
            by: (pid, began), ..
        }) = self.waiting()
        else {
            return Ok(false);
        };
        sqlx::query_scalar(STILL_OPEN)
            .bind(pid)
            .bind(began)
            .fetch_one(conn)
            .await
    }

    /// Vacuum what a search reads, once enough was deleted that it shows. Beside
    /// readers and writers alike: a vacuum locks out neither. An error is only of what
    /// is asked before it.
    ///
    /// What another open transaction may still see, it can't free, and a run is
    /// one across its network work. That stays counted, so the next pass
    /// vacuums again, whether or not it deletes anything.
    async fn vacuum_where_due(
        &self,
        conn: &mut PgConnection,
    ) -> Result<DeletesVacuum, sqlx::Error> {
        let dead = self.unvacuumed.load(Ordering::Relaxed);
        if dead < VACUUM_AT_LEAST {
            return Ok(DeletesVacuum::NotDue);
        }
        let due: bool = sqlx::query_scalar(
            "select $1 >= $2 * greatest(c.reltuples, 0)
               from pg_class c where c.oid = 'sync.item'::regclass",
        )
        .bind(dead as f64)
        .bind(VACUUM_SHARE)
        .fetch_one(&mut *conn)
        .await?;
        if !due {
            return Ok(DeletesVacuum::NotDue);
        }
        // This connection's own deletes are reported first. An analyze takes
        // those that aren't off the dead rows it counts, so what is read below
        // would be none, and come back once they are.
        sqlx::query("select pg_stat_force_next_flush()")
            .execute(&mut *conn)
            .await?;
        tokio::select! {
            biased;
            () = self.quit.cancelled() => return Ok(DeletesVacuum::Failed),
            vacuumed = sqlx::query(VACUUM).execute(&mut *conn) => {
                if let Err(error) = vacuumed {
                    tracing::warn!(%error, "vacuuming what the expired items left failed");
                    return Ok(DeletesVacuum::Failed);
                }
            }
        }
        let left: Result<i64, sqlx::Error> = sqlx::query_scalar(
            "select n_dead_tup from pg_stat_user_tables where relid = 'sync.item_search'::regclass",
        )
        .fetch_one(conn)
        .await;
        match left {
            Ok(left) => {
                let left = u64::try_from(left).unwrap_or(0).min(dead);
                self.unvacuumed.store(left, Ordering::Relaxed);
            }
            // All of them stay counted.
            Err(error) => tracing::warn!(%error, "asking what a vacuum left failed"),
        }
        Ok(DeletesVacuum::Made)
    }

    /// Vacuum `sync.item` where too few of its pages are marked all visible
    /// ([`MARKS_MISSING`]).
    ///
    /// Beside a transaction older than the stamps a vacuum marks nothing, and a
    /// run is one across its network work. It is still made once, for its analyze:
    /// the planner then stops counting on marks that are gone. After that the
    /// transaction is remembered and waited out, and after it there is one more.
    ///
    /// `held` is whether the transaction that is waited for is still open
    /// ([`still_held_back`](Self::still_held_back)).
    /// `deletes` is what became of the vacuum for what was deleted. One that was made is
    /// this pass's vacuum. Behind one that failed `sync.item` still gets its own: a
    /// lasting fault at the search copies would otherwise keep it unmarked for good.
    ///
    /// **Here alone what is waited for is settled, and a pass that left marks missing
    /// counted** ([`FRUITLESS_AT_MOST`]), once for all it vacuumed and whichever way
    /// [`mark`](Self::mark) ended. One that made or tried a vacuum and can't ask for the
    /// marks afterwards counts as one that left some: its connection may die in every
    /// vacuum, and the tick asks as long as something is waited for.
    ///
    /// # Errors
    ///
    /// The database's. Where this pass made no vacuum, what is waited for and the count
    /// stay as they were.
    async fn mark_where_due(
        &self,
        conn: &mut PgConnection,
        held: bool,
        deletes: DeletesVacuum,
    ) -> Result<(), sqlx::Error> {
        let vacuumed = deletes == DeletesVacuum::Made;
        let (beside, ended) = match self.mark(conn, held, vacuumed).await {
            Ok(Marks::Untouched) => return Ok(()),
            Ok(Marks::Settled) => {
                self.wait_for(None);
                return Ok(());
            }
            Ok(Marks::Missing(beside)) => (beside, Ok(())),
            Err(error) if deletes != DeletesVacuum::NotDue => (None, Err(error)),
            Err(error) => return Err(error),
        };
        let fruitless = self.fruitless.fetch_add(1, Ordering::Relaxed) + 1;
        if fruitless == FRUITLESS_AT_MOST {
            tracing::info!(
                passes = fruitless,
                "the mirror's pages are still not marked all visible: left until the next sync ends"
            );
        }
        self.wait_for(match self.waiting() {
            Some(Waiting::OneMore) => None,
            _ if fruitless >= FRUITLESS_AT_MOST => None,
            _ => Some(beside.unwrap_or(Waiting::OneMore)),
        });
        ended
    }

    fn wait_for(&self, next: Option<Waiting>) {
        *self.waiting.lock().unwrap_or_else(PoisonError::into_inner) = next;
    }

    /// [`mark_where_due`](Self::mark_where_due)'s work.
    ///
    /// So a run's stamps cost one pass that vacuums, one for each transaction that held
    /// them back, and one more, and no more than [`FRUITLESS_AT_MOST`] that leave marks
    /// missing.
    ///
    /// # Errors
    ///
    /// The database's, for what is asked before this step's own vacuum. After it none is
    /// handed on: marks that can't be asked for count as missing.
    async fn mark(
        &self,
        conn: &mut PgConnection,
        held: bool,
        vacuumed: bool,
    ) -> Result<Marks, sqlx::Error> {
        let (large, askable): (bool, bool) = sqlx::query_as(ASKABLE)
            .bind(self.limit.at_least)
            .fetch_one(&mut *conn)
            .await?;
        if !large {
            return Ok(Marks::Settled);
        }
        if !askable
            && let Err(error) = sqlx::query("create extension if not exists pg_visibility")
                .execute(&mut *conn)
                .await
        {
            tracing::debug!(%error, "no pg_visibility: the mirror's marks are left to autovacuum");
            return Ok(Marks::Settled);
        }
        match self.marks_missing(conn).await {
            Ok(true) => {}
            Ok(false) => return Ok(Marks::Settled),
            Err(sqlx::Error::Database(error))
                if error.code().as_deref() == Some(INSUFFICIENT_PRIVILEGE) =>
            {
                tracing::debug!(%error, "the mirror's marks are left to autovacuum");
                return Ok(Marks::Settled);
            }
            Err(error) => return Err(error),
        }
        if held {
            return Ok(Marks::Untouched);
        }
        let before: i64 = match self.waiting() {
            Some(Waiting::For { before, .. }) => before,
            Some(Waiting::OneMore) | None => {
                sqlx::query_scalar(NEXT_ID).fetch_one(&mut *conn).await?
            }
        };
        // Before the vacuum: one that ends during it has held it back as well.
        let oldest: Option<Open> = sqlx::query_as(OLDEST_OPEN)
            .bind(before)
            .fetch_optional(&mut *conn)
            .await?;
        let beside = oldest.map(|by| Waiting::For { by, before });
        if vacuumed {
            return Ok(Marks::Missing(beside));
        }
        tokio::select! {
            biased;
            () = self.quit.cancelled() => return Ok(Marks::Untouched),
            vacuumed = sqlx::query(MARK).execute(&mut *conn) => {
                // It counts as the try it was, or the tick would repeat it for good.
                if let Err(error) = vacuumed {
                    tracing::warn!(%error, "marking the mirror's pages all visible failed");
                    return Ok(Marks::Missing(beside));
                }
            }
        };
        let missing = match self.marks_missing(conn).await {
            Ok(missing) => missing,
            Err(error) => {
                tracing::warn!(%error, "asking for the marks after a vacuum failed");
                true
            }
        };
        Ok(if missing {
            Marks::Missing(beside)
        } else {
            Marks::Settled
        })
    }

    fn waiting(&self) -> Option<Waiting> {
        *self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// [`MARKS_MISSING`], past this pass's limit.
    async fn marks_missing(&self, conn: &mut PgConnection) -> Result<bool, sqlx::Error> {
        sqlx::query_scalar(MARKS_MISSING)
            .bind(self.limit.at_least)
            .bind(self.limit.share)
            .fetch_one(conn)
            .await
    }
}
