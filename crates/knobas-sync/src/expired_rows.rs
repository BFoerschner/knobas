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

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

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

/// The next `$2` expired entities after the id `$1`, read without a lock. A pass
/// with nothing to do asks no more than this and [`NAMED`], and locks and writes
/// nothing.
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

/// The pass that deletes expired items, shared by every caller in the process
/// and one at a time, as the analyze pass is. Cheap to clone.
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
        Self {
            inner: Arc::new(Inner {
                connections,
                analyzer,
                quit,
                unvacuumed: AtomicU64::new(0),
            }),
            passes: Passes::new(),
        }
    }

    /// Ask for a pass, and do not wait for it. A request during one is one
    /// more pass after it.
    pub fn request(&self) {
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
        let mut conn = self.connections.open().await?;
        let (deleted, ended) = pass(&mut conn, &self.quit, BATCH, LEAST_PAUSE).await;
        if let Err(error) = ended {
            tracing::warn!(deleted, %error, "deleting expired items stopped early");
        }
        self.unvacuumed.fetch_add(deleted, Ordering::Relaxed);
        if let Err(error) = self.vacuum_where_due(&mut conn).await {
            tracing::warn!(%error, "vacuuming what the expired items left failed");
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

    /// Vacuum what a search reads, once enough was deleted that it shows. Beside
    /// readers and writers alike: a vacuum locks out neither.
    ///
    /// What another open transaction may still see, it can't free, and a run is
    /// one across its network work. That stays counted, so the next pass
    /// vacuums again, whether or not it deletes anything.
    async fn vacuum_where_due(&self, conn: &mut PgConnection) -> Result<(), sqlx::Error> {
        let dead = self.unvacuumed.load(Ordering::Relaxed);
        if dead < VACUUM_AT_LEAST {
            return Ok(());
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
            return Ok(());
        }
        // This connection's own deletes are reported first. An analyze takes
        // those that aren't off the dead rows it counts, so what is read below
        // would be none, and come back once they are.
        sqlx::query("select pg_stat_force_next_flush()")
            .execute(&mut *conn)
            .await?;
        tokio::select! {
            biased;
            () = self.quit.cancelled() => return Ok(()),
            vacuumed = sqlx::query(VACUUM).execute(&mut *conn) => vacuumed?,
        };
        let left: i64 = sqlx::query_scalar(
            "select n_dead_tup from pg_stat_user_tables where relid = 'sync.item_search'::regclass",
        )
        .fetch_one(conn)
        .await?;
        let left = u64::try_from(left).unwrap_or(0).min(dead);
        self.unvacuumed.store(left, Ordering::Relaxed);
        Ok(())
    }
}
