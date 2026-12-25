//! The sync engine: one run of a [`Source`] into Postgres.
//!
//! **Only this crate writes the mirror, and only under the source's lock.**
//! A run is one writer; a [`refresh`] of one item (ADR-0031) is the other.
//! Both take `pg_advisory_xact_lock` on the source id and write through the
//! same item and entity upserts, so a refresh waits for a run in flight and a
//! run that began before it cannot commit an older payload over it.
//!
//! [`run_once`] is the whole write side of a sync. It hands the adapter a
//! [`Sink`] that batches its items into `knobas.entity` and `sync.item`, all in
//! **one transaction** -- a run either lands completely or not at all, so a
//! failure halfway through cannot leave the store holding half a source's
//! world with a fresh cursor written over the gap.
//!
//! Two tables per item, because they answer different questions:
//!
//! * `knobas.entity` is the durable identity. Links, notes and activity point
//!   at it, so a remote deletion only sets `deleted_at` -- the row itself stays
//!   and everything referencing it survives. Only an item that **expired** and
//!   that nothing of the reader's names is deleted, both rows ([`expired_rows`]).
//! * `sync.item` is the synced mirror: title, body, author, raw payload, and
//!   the `fts` column search reads (written by a trigger, `0117`). It is refreshed wholesale on
//!   every run, including for a tombstoned entity, so the UI can still render
//!   the last-known title of something that vanished upstream. "Deleted"
//!   therefore lives on the entity alone, and the way to respect it is to read
//!   the mirror through the **`sync.live_item`** view (migration 0002), which
//!   has the `knobas.entity` join and the `deleted_at is null` filter built in.
//!   Anything reading `sync.item` directly has to filter for itself, and a
//!   smart list that forgets offers rows that no longer exist.
//!
//! The engine takes a `PgPool` rather than opening one: it is called from the
//! app, from a scheduler and from tests, none of which want a second database.
//!
//! # What the engine refuses
//!
//! An adapter is a plugin, and a plugin regresses. The SPI's contract battery
//! catches that in the adapter's own test suite; the engine catches it at the
//! moment it would corrupt the store, because entity ids are global and
//! `sync.item.entity_id` is a primary key -- one adapter emitting another's ids
//! would silently overwrite its rows. So [`run_once`] rejects an unusable
//! source id before it opens a transaction, and the sink rejects an item whose
//! id does not round-trip, is outside the source's namespace, or carries a kind
//! the descriptor never declared.
//!
//! # The tombstone hold
//!
//! And a run that would tombstone most of a kind is not committed (#2702).
//! A credential that stops working is answered by some products as an
//! anonymous guest, with a `200` and a smaller listing; a whole walk on that
//! answer sweeps what the guest cannot see, and an adapter that diffs a
//! listing tombstones the rest. The engine's other guards do not see it,
//! because a guest usually sees *something*. So before it commits, a run with
//! at least [`HOLD_AT_LEAST`] tombstones counts what it would retire, for the
//! kind each item was live in before the run: the sweep's rows and the
//! adapter's own tombstones alike, whatever kind a tombstone is handed under
//! (#3195; a run with fewer cannot be held, and counts nothing, #3112). A run
//! that would retire at least that many of a kind and more than half of its
//! live items is rolled back as [`SyncError::Held`]. The reader accepts it once
//! (`Scheduler::accept_tombstones`), which starts the one run that may carry it
//! out, from the position the held run read: of every kind the reader was
//! shown, up to the number shown (#3137). A refresh under a
//! parent (ADR-0047) is judged the same way, since its walk may hand any
//! number of tombstones; an accept is not for it, so it is held whatever is
//! accepted. A **backfill** does nothing while a hold stands: the
//! position it would store is one from which the removal is not found again.
//!
//! An adapter may refuse that position by then, because the server no longer
//! has it ([`Sink::position_refused`]). The same run then reads the source
//! from the top instead (`CursorSource::Anew`, #3145) and sweeps. That walk is
//! held for any item it would tombstone that an accept does not cover: the
//! threshold above is not applied to it. It asks for no item a refresh brought
//! in either, which the next run does (#3205). Where it removes fewer of a kind
//! than were held back, the source's row gives both numbers.
//!
//! A source removed with its items kept and added again under the same id has no
//! position, and its mirror still holds live items. Its adapter has nothing to
//! check its listing against, and what a lagging index leaves out would be swept.
//! So a scheduled run with no position stored is held for any item too where it
//! finds a live one of its source (#3232), until it commits or an accept covers
//! what it removes. A first sync into an empty mirror isn't.
//!
//! The position that source stores then may say nothing of the items it did not
//! hand, after a run that met nothing or a backfill. So a later scheduled run
//! whose sweep would take an item last written before the source's row was made is
//! held for every item of that kind (#3249). What a run has written since is under
//! the threshold again. What a refresh has is spared for a day and asked for by its
//! id first, as an item it brought in.

pub mod alerts;
pub mod analyze;
pub mod attach;
pub mod background;
mod brought_in;
pub mod code_files;
pub mod config;
pub mod expired_rows;
pub mod expiry;
pub mod health;
pub mod held_read;
pub mod held_sections;
pub mod item_read;
pub mod kind_count;
mod not_stored;
mod passes;
pub mod pipeline_logs;
pub mod progress;
pub mod refresh;
pub mod role_check;
pub mod run_log;
pub mod samples;
pub mod saved_views;
pub mod scheduler;
pub mod source_changed;
pub mod stats;
pub mod stored_trees;
pub mod write_queue;

pub use health::{AuthState, CredentialHealth, HeldKind, TombstoneHold};
pub use progress::{ProgressSink, SyncPhase, SyncProgress};
pub use run_log::{RunCounts, RunResult, SourceSyncStatus, SyncOutcome, SyncTrigger};

use std::collections::{BTreeMap, HashMap, HashSet};

use knobas_core::activity;
use knobas_core::entity::EntityRef;
use knobas_source::{Cursor, Sink, Source, SourceError, SyncItem};
use sqlx::{Connection, PgConnection, PgPool, Postgres, Transaction};

/// How many items one pair of round trips writes.
///
/// The sink buffers up to this many items and then writes them as two
/// array-valued statements, so a 5,000-item source costs 20 round trips rather
/// than 10,000. Public because it is the boundary a source's behaviour changes
/// at -- a test that means to exercise a mid-run flush has to cross it.
pub const BATCH: usize = 500;

/// The fewest of a kind's live items a run must tombstone before the
/// tombstone hold looks at it (#2702). A run is held when it would retire at
/// least this many of a kind **and** more than half of the kind's items live
/// before it.
///
/// Ruled on #2702. More than half: a guest's answer retires most of what the
/// login sees (the XWiki adapter v0.2.0 retired all 17 pages of its test
/// wiki), while the removals a person makes at the source, a cleanup or a
/// narrowed scope, rarely take half a kind in one run, and when they do, the
/// accept costs one press. At least ten: below that a kind is small enough
/// that removing most of it is ordinary (two of three branches merged), and
/// a wrong removal of so few heals on the next whole walk. Ten keeps the
/// 17-page case held.
///
/// Not asked of a run that read from the top because the adapter refused its
/// position: that one is held for a single item ([`HoldAt::AnyItem`], #3145).
/// Nor of one that found no position stored, over live items (#3232), nor of a kind
/// of which the sweep would take an item the source never handed (#3249).
pub const HOLD_AT_LEAST: u64 = 10;

/// What one run wrote.
///
/// Counts are per *entity*, deduplicated across the whole run: an adapter that
/// emits the same entity twice contributes one. `deleted` is a subset of
/// `upserted` -- every item is written to both tables and `deleted` says how
/// many of them ended the run tombstoned -- so after a full sync,
/// `upserted == count(sync.item where source_id = <id>)`, but for the old copies
/// of items the mirror could not take (#3231).
#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
#[ts(export_to = "sources.ts")]
pub struct SyncReport {
    pub source_id: String,
    /// Distinct entities written this run.
    pub upserted: u64,
    /// How many of them ended the run tombstoned.
    pub deleted: u64,
    /// Rows a **full** sync tombstoned because this run did not see them
    /// (hard-delete reconciliation). Counts only rows of a kind that declared
    /// `full_sync_exhaustive` *and* emitted something this run, so the sweep
    /// adds 0 to it for an incremental run (unless its adapter walked a kind whole, #2186), for
    /// a kind that did not declare the flag, and for a
    /// kind that declared it and emitted nothing -- see [`SWEEP`].
    ///
    /// A run over a source with both kinds of kind reports one number for the
    /// exhaustive half; the budgeted half is never in it. What that leaves
    /// unreachable is on [`run_once`], under *Limitations*.
    ///
    /// Also counts the items this run **expired** (#2751, ADR-0068), on
    /// arrival and after the run, whatever the run's kind (#2770): like the
    /// sweep's, a tombstone the adapter never handed, and a change to the
    /// mirror that `last_changed` and the activity line must see. So are the
    /// items a refresh brought in that the source no longer has (#3183).
    pub swept: u64,
    /// Where the source says the next run should resume. Opaque to the
    /// frontend: it is handed back, unread, to resume an incremental sync.
    pub cursor: Cursor,
    /// What this run could not store (#3231), then what the adapter said it left
    /// out, and why ([`Sink::left_out`], #2374): the scheduler writes it as the
    /// detail of the source's `ok` credential health. A run that is held has no
    /// report, and its hold keeps the line ([`TombstoneHold::left_out`], #3249).
    /// Not on the wire: the health is.
    #[serde(skip)]
    #[ts(skip)]
    pub left_out: Option<String>,
    /// The one-time-code keys the adapter handed to the sink
    /// (`Sink::otp_key`, ADR-0056), for the scheduler to keep in the OS
    /// keychain once the run has committed. **Never serialized**: the report
    /// is the run's activity line.
    #[serde(skip)]
    #[ts(skip)]
    pub otp_keys: RunOtpKeys,
    /// Whether the run dropped a hold in its own commit (#2702): it was
    /// accepted, or the run no longer tombstones most of a kind. The
    /// scheduler tells the source's health, which no longer carries it. Not
    /// on the wire.
    #[serde(skip)]
    #[ts(skip)]
    pub dropped_hold: bool,
}

/// The code keys one run collected, and whether it walked the entry kind
/// whole: such a run's keys replace the source's stored ones, any other's are
/// merged in and remove nothing (ADR-0056). A failed run reports none, so the
/// keys of the last good run keep working.
#[derive(Debug, Clone, Default)]
pub struct RunOtpKeys {
    /// Entity id to key, in the order the adapter handed them over.
    pub keys: Vec<(String, knobas_source::passwords::OtpKey)>,
    /// The run saw every entry: what was not handed over is gone.
    pub whole: bool,
    /// The source fills the Passwords role, so its keys are to be stored even
    /// when there are none (a whole run with none clears them).
    pub applies: bool,
}

/// Why a run failed.
///
/// The database appears twice on purpose: [`Source`] surfaces a sink failure as
/// [`SourceError::Sink`] because that is the only channel the SPI gives an
/// adapter, so every failed *item write* arrives as [`SyncError::Source`],
/// while statements the engine issues around the adapter arrive as
/// [`SyncError::Db`].
#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    /// The descriptor's id cannot be used as an entity namespace. Raised
    /// before the transaction opens: nothing was read or written.
    #[error("source id {id:?} is unusable: {reason}")]
    BadSourceId { id: String, reason: &'static str },
    /// The source has no `knobas.source_config` row, so there is nowhere to
    /// resume from and nowhere to store the new position. Only
    /// [`run_from_stored_cursor`] raises it; [`run_once`] with an explicit
    /// cursor still syncs an unconfigured source (a test, an ad-hoc import).
    #[error("source {id:?} is not configured")]
    NotConfigured { id: String },
    /// The adapter failed, or propagated a sink failure back to us.
    #[error("source: {0}")]
    Source(#[from] SourceError),
    /// A statement the engine issued failed.
    #[error("database: {0}")]
    Db(#[from] sqlx::Error),
    /// The run would have tombstoned more than half of a kind's live items,
    /// at least [`HOLD_AT_LEAST`] of them, and the reader had not accepted
    /// it (#2702); or a walk from the top under a hold, or a scheduled run with
    /// no position over live items, would have tombstoned one that no accept
    /// covers (#3145, #3232); or a later run's sweep would have taken one the
    /// source never handed (#3249); or a backfill met such a hold, and read nothing
    /// (#3137). Rolled back like any failure: nothing is tombstoned and the cursor
    /// does not move. The hold is stored for the source's health line (`0108`).
    /// Boxed: it is by far the largest of these, and every result carries its size.
    #[error("{}", .0.sentence())]
    Held(Box<TombstoneHold>),
}

/// Reject a source id that cannot serve as an entity namespace.
///
/// Checked against the descriptor rather than trusted, because the namespace
/// guard in the sink is only as good as the id it compares against: a source
/// calling itself `jira:eu` would make `jira:eu:PAY-1` parse as namespace
/// `jira`, and one calling itself `note` would write into the local notes'
/// namespace. Both defeat the guard completely.
fn check_source_id(id: &str) -> Result<(), SyncError> {
    let bad = |reason| {
        Err(SyncError::BadSourceId {
            id: id.to_owned(),
            reason,
        })
    };
    if id.trim().is_empty() {
        return bad("blank");
    }
    if id.contains(':') {
        return bad("contains ':', which would split it into a different namespace");
    }
    // The list lives beside `EntityRef`, not here: the SPI's contract battery
    // rejects the same ids at certification time, and two copies of it are how
    // an adapter passes its own suite and then fails every real sync.
    if knobas_core::entity::is_reserved_namespace(id) {
        return bad("reserved for knobas-local entities");
    }
    Ok(())
}

/// Pull everything `source` changed since `cursor` into `pool`.
///
/// `cursor` is the one a previous run returned in its [`SyncReport`], or `None`
/// for a full sync. On success the new cursor is persisted into
/// `knobas.source_config.cursor` **if a row for this source exists** -- a run
/// against an unconfigured source (a test, an ad-hoc import) syncs fine and
/// stores no position, and never invents a configuration row for itself.
///
/// The activity line is written after the commit, from the same pool but
/// outside the transaction: it records what happened, so it must not be rolled
/// back with the run it is describing, and must not be written before that run
/// is durable. A run that changed nothing -- no entities, no new cursor --
/// writes no line: a five-minute scheduler would otherwise bury the log under
/// 288 "synced nothing" entries per source per day.
///
/// Because it is written after the commit, a failure to write it **does not
/// fail the run**: it is logged at `warn` and the report is returned. The sync
/// is durable at that point, and reporting it as failed would tell a scheduler
/// to run it again and the UI to show an error over data that landed.
///
/// # Concurrency
///
/// The run takes `pg_advisory_xact_lock` on the source id, so two runs of the
/// same source serialise instead of interleaving their upserts. Different
/// sources run concurrently, and cannot collide anyway: the sink refuses items
/// outside the source's own namespace.
///
/// A run **pins one pool connection for its whole duration**, which for a real
/// adapter means for as long as the remote system takes to answer. One that may
/// be held (ten tombstones or more, #3112) borrows a second for what was live
/// before it, one read after the other, so `pool` needs room for two. A scheduler
/// syncing many sources at once must cap its concurrency below the pool size
/// (or hold a pool of its own), or the sync will starve the UI's queries.
///
/// # Limitations
///
/// **Hard deletes are inexpressible in three cases**, and reading only the
/// first is how a reader comes away expecting the sweep to fire far more often
/// than it does. Each is deliberate, and [`SyncReport::swept`] states the same
/// three rules from the other side.
///
/// **(1) A non-exhaustive kind is never swept.** A full sync reconciles only
/// the kinds that declared `full_sync_exhaustive` (ADR-0003). For every other
/// kind -- Gitea's budgeted `commit` and `pr`, TeamCity's windowed `build` and
/// `build_config` -- "stopped being returned" and "deleted upstream" are the
/// same observation, so the row stays live and the mirror keeps what it last
/// saw. The ways to close it are a reconcile call on the `Sink` SPI (rejected
/// in ADR-0003 -- `Sink` staying write-only is the verified reason the
/// tombstone deferral was sound) or an adapter that stops budgeting the kind,
/// which is a decision about that adapter's read path. Until then the stale
/// row is the accepted cost, and it is the cheap side of the trade: sweeping a
/// budgeted kind would tombstone everything past the cap on every full sync.
///
/// **(2) An exhaustive kind that emitted nothing is never swept either** --
/// not even when the same run emitted plenty of another kind. That is the
/// emptiness guard in `run_locked`, and its consequence is that a kind whose
/// corpus goes to *zero* upstream keeps every row of it live indefinitely: a
/// Gitea source whose last repository is deleted, or whose `owners[]` is
/// narrowed to owners that hold no repositories, goes on holding that `repo`
/// row and the branch rows under it, however many full syncs run afterwards.
/// (`owners: []` is not that case -- an empty list means *every* repository
/// the token can see, per `GiteaConfig::owners`.)
///
/// This is the deliberate side of a trade the engine cannot win. An empty
/// listing and a credential that quietly lost its scope are the same 200 with
/// the same empty body, so the alternative is tombstoning a whole kind on a
/// token change. A stale row is the cheap error; a wiped corpus is not.
///
/// **(3) An incremental run reconciles nothing, of any kind.** The sweep is
/// gated on `cursor.is_none()`, or on the adapter saying it walked a kind whole
/// (below), and a run that resumed from a position has not seen the whole
/// source. This bounds (1) and (2) rather than adding to them,
/// but it is the one that decides how often any of this happens at all:
/// scheduled runs go through [`run_from_stored_cursor`], so in a running
/// installation a cursor-less run is a source's *first* sync and *Load demo
/// data*, and little else. The first sync of a source added again over the items
/// it left is held for any item it would retire (#3232), and a later one for such an
/// item (#3249); a run of this function is not, since its caller chose to read
/// without a position. A repository
/// deleted upstream is therefore retired the next time that source syncs in full
/// and emits a repository (case 2) -- which, absent a cleared cursor, may be
/// never.
///
/// **Since #2186 a run handed a position may reconcile a kind it walked
/// whole.** An adapter whose scope changed reads the new scope in full though
/// it was handed a cursor (#2181), and says so per kind through
/// [`Sink::walked_whole`]; that kind is then swept as after a cursor-less run,
/// (1), (2) and the backfill exemption still applying. That is how a project
/// taken out of a Jira source's scope, a space out of a Confluence source's,
/// or an owner out of a Gitea source's is retired from the mirror. A run that walked nothing whole
/// stays under (3).
///
/// **Since #3183 an item a refresh brought in, which no run has handed yet, is
/// kept apart from all three.** No position names it, and the listing a walk
/// reads may lag behind it. The sweep spares it for a day. Each run asks the
/// source for at most eight of them by id, until a read fails, and tombstones
/// those it says are gone (the `brought_in` module). A backfill asks for none,
/// and neither does a run held for any item: a walk from the top after a refused
/// position (#3205), and a scheduled run with no position over live items (#3232).
///
/// # Errors
///
/// * [`SyncError::BadSourceId`] if the descriptor's id cannot be a namespace.
///   Raised first: nothing is read or written.
/// * [`SyncError::Source`] if the adapter failed, or if it propagated one of
///   our own sink failures (a rejected item, or a failed write). The
///   transaction is rolled back: nothing is written and the cursor is left
///   where it was.
/// * [`SyncError::Db`] if the advisory lock, the cursor update or the commit
///   failed.
///
/// A failed activity line is deliberately *not* in that list -- see above.
pub async fn run_once(
    pool: &PgPool,
    source: &dyn Source,
    cursor: Option<Cursor>,
) -> Result<SyncReport, SyncError> {
    run_inner(
        pool,
        Host::Pool(pool),
        source,
        CursorSource::Explicit(cursor),
    )
    .await
}

/// Run `source` from the position `knobas.source_config` recorded for it, on a
/// connection that belongs to this run alone.
///
/// This is what the scheduler calls, and two things separate it from
/// [`run_once`].
///
/// **The cursor is read inside the lock.** Two triggers arriving together -- a
/// scheduler tick and a *Sync now* -- serialise, and the second resumes from
/// the position the first stored instead of repeating its fetch. (M0 read it
/// before the lock; the carry-over records the cost: on a 40,000-issue Jira, a
/// wasted full re-fetch.)
///
/// **The lock and the transaction live on `conn`, not on a pool.** That is
/// interfaces §10.6(c): a run holds its transaction open for as long as the
/// remote system takes to answer, so a run on a *pooled* connection is a run
/// competing with every query the UI makes for the connection the network has
/// parked. Worse than slow -- an adapter loop with no reachable exit pins that
/// connection and that source's lock until the process dies.
///
/// The signature does **not** enforce this on its own, and an earlier version
/// of this paragraph claimed it did: `sqlx::pool::PoolConnection` derefs to
/// `PgConnection`, so a determined caller can still hand one over. What makes
/// the property hold is where the scheduler gets its connections --
/// [`RunConnections::open`](crate::scheduler::RunConnections::open), whose one
/// implementation is `knobas_db::Connector::connect`, which belongs to no pool.
/// The signature is what makes that the obvious thing to pass;
/// `tests/it/dedicated.rs` is what checks it, by measuring the pool from outside
/// while a run is parked.
///
/// `pool` is used for two things. One is the activity line, written **after**
/// the commit, when nothing is held. It is a single insert on a connection
/// borrowed for microseconds, and it goes through `knobas_core::activity` so
/// that this crate does not carry a second copy of the activity schema. The
/// other is a count before the commit, only for a run with at least
/// [`HOLD_AT_LEAST`] tombstones (#3112), or one where it is held for any item
/// (#3145, #3232) or its sweep took one the source never handed (#3249): what was
/// live before it and as what (#3195), which its own transaction can no longer see.
/// The adapter is done by then, so the connection waits on no network. A run that
/// gets none fails. (Where a hold is kept, after the rollback, that goes through
/// `pool` as well.)
///
/// # Errors
///
/// As [`run_once`], plus [`SyncError::NotConfigured`] when the source has no
/// configuration row: it has nowhere to store a position, so every later run
/// would sync everything again, for ever, with nothing to show that anything
/// was wrong.
pub async fn run_from_stored_cursor(
    conn: &mut PgConnection,
    pool: &PgPool,
    source: &dyn Source,
) -> Result<SyncReport, SyncError> {
    run_inner(pool, Host::Dedicated(conn), source, CursorSource::Stored).await
}

/// **Backfill** `source`: walk it from the top, whatever is stored, and do
/// not sweep. The position stored is handed to the adapter all the same,
/// through [`Source::sync_anew`], so it can bring to rest what that position
/// followed and the walk no longer lists (#2821).
///
/// A backfill is a deliberate full sync whose purpose is re-fetching *unchanged*
/// items after the fetched payload widened (CONTEXT.md). It exists because
/// nothing else can do that job: an incremental run re-fetches what changed
/// **upstream**, and widening a `fields=` list changes nothing upstream, so an
/// item nobody has touched keeps the narrower record for ever. Issue #32 is the
/// worked example -- Jira's `BASE_FIELDS` gained `parent`, `issuelinks`,
/// `resolution` and three more, and every already-mirrored issue needed
/// re-reading before epic membership could be built on top of `payload`.
///
/// # Why it does not sweep
///
/// This is the one way a backfill's *writes* differ from [`run_once`] with
/// `None`, and it is deliberate. (The other difference is what the adapter is
/// asked: [`Source::sync_anew`], handed the stored position, where one is
/// stored. Its default is `sync(None)`.) The sweep tombstones every row of
/// an exhaustive kind that a cursor-less run did not return (ADR-0003) --
/// right for a source's *first* sync, wrong here for two reasons that
/// compound:
///
/// * **It is not what was asked for.** An operator asking for a wider payload
///   is not asking the engine to judge which items still exist. A backfill that
///   reconciles as a side effect makes "re-read the source" an operation nobody
///   can run without also accepting deletions they never inspected.
/// * **The failure mode has no error to catch.** A credential that quietly
///   loses sight of a project, or a `projects` list naming one that was
///   archived, answers with a *smaller corpus and a 200*. There is no status
///   code, no `SourceError`, nothing for a classification to branch on -- and
///   the sweep's own emptiness guard does not help, because the other projects
///   still emitted plenty. Before this entry point existed, a cursor-less run
///   in a live installation was a source's first sync and *Load demo data*,
///   which bounded the exposure; making backfills routine removes that bound.
///   A stale row is the cheap error and a tombstoned corpus is not, which is
///   the same trade *(2)* under [`run_once`]'s *Limitations* already makes.
///
/// Reconciliation therefore stays where it was: a source's first sync,
/// [`run_once`] with an explicit `None`, and a run from a stored position whose
/// adapter walked a kind whole all the same ([`Sink::walked_whole`]), as after a
/// changed scope. A backfill takes that last one from nobody: where the run from
/// the position it discards would have walked a kind whole, its own walk swept
/// nothing, and the adapter returns a position that still owes the whole walk
/// ([`Source::sync_anew`], #3142). As the first run of a source added again over
/// the items it left (#3232) it has no position to discard, so what the source
/// lost in between stays in the mirror, until a later run's sweep asks for it
/// (#3249).
///
/// That is also why a run started this way is logged under
/// [`SyncTrigger::Backfill`] rather than `Manual` (`scheduler::Scheduler::backfill`):
/// the sweep is the one behaviour a backfill *removes*, so "which run produced
/// this tombstone count" has to be answerable from the log, and it is not if a
/// backfill and *Sync now* write the same word.
///
/// [`SyncTrigger::Backfill`]: crate::run_log::SyncTrigger::Backfill
///
/// The position the run comes back with **is** stored, exactly as any other
/// run's is, so the next scheduled run is incremental again, but for a kind
/// whose whole walk that position still owes (above). Clearing the stored cursor
/// instead -- the obvious spelling of "run without one" -- would
/// leave the next scheduled run a full sweeping sync, which is precisely what
/// the paragraph above refuses.
///
/// # Errors
///
/// As [`run_from_stored_cursor`], including [`SyncError::NotConfigured`]: a
/// backfill needs somewhere to store the position it comes back with, and the
/// refusal happens before the source is read.
pub async fn run_backfill(
    conn: &mut PgConnection,
    pool: &PgPool,
    source: &dyn Source,
) -> Result<SyncReport, SyncError> {
    run_inner(pool, Host::Dedicated(conn), source, CursorSource::Backfill).await
}

/// Where a run's transaction -- and therefore its advisory lock -- lives.
///
/// The distinction exists because of interfaces §10.6(c). It is not a
/// performance knob: which of these a run uses decides whether a slow remote
/// system can starve the rest of the application.
enum Host<'h> {
    /// The caller's pool. [`run_once`] only, and only because its callers do
    /// no network work worth speaking of: *Load demo data* reads a fixture
    /// compiled into the binary, and an ad-hoc import in a test is over in
    /// milliseconds. A scheduled run must never come through here.
    Pool(&'h PgPool),
    /// A connection this run owns for its whole duration, drawn from no pool
    /// (`knobas_db::Connector::connect`). What every scheduled run gets.
    Dedicated(&'h mut PgConnection),
}

/// Where a run gets the position it resumes from.
///
/// Both entry points delegate to one `run_inner`, so [`run_once`] keeps its M0
/// **signature and cursor semantics** exactly -- `demo_load` passes an explicit
/// `None` and still gets a full sync from that `None` -- while the scheduler's
/// entry point gets the read under the lock.
///
/// It is *not* byte-for-byte the M0 run, and the difference has a caller:
/// `run_inner` now sweeps after a full sync, over the kinds that declared
/// `full_sync_exhaustive`, and every one of the mock's kinds declares it -- so
/// *Load demo data* tombstones `mock:` entities that the fixture stopped
/// emitting. That is the intended behaviour
/// -- a demo corpus should not accumulate items the fixture no longer has --
/// but it is new in M1, and a reader comparing this against M0 needs to know
/// the sweep is the thing that changed.
enum CursorSource {
    /// The caller decided: [`run_once`]'s argument, unchanged from M0.
    Explicit(Option<Cursor>),
    /// Read from `knobas.source_config` **inside the run's own lock**.
    Stored,
    /// [`run_backfill`]: the stored row is read (for the same
    /// [`SyncError::NotConfigured`] refusal `Stored` makes) and then
    /// deliberately not resumed from, and the sweep is off. A stored
    /// position is handed to [`Source::sync_anew`] as the discarded one
    /// (#2821); the run is still a walk from the top.
    ///
    /// This is what splits two things that were one: *the adapter was handed
    /// no position* and *this run may reconcile*. `Explicit(None)` and
    /// `Stored`-with-nothing-stored are both, a backfill is only the first.
    Backfill,
    /// The second walk of a run whose adapter said that it cannot go on from
    /// the position it was handed, while a tombstone hold stands (#3145): from
    /// the top, that position handed to [`Source::sync_anew`] as the discarded
    /// one. A backfill's walk, but no backfill: it sweeps, and it settles the
    /// hold, or the reader could neither carry the removal out nor be rid of
    /// it. `why` is the adapter's line, for the source's row.
    Anew {
        discarded: Cursor,
        why: String,
        instance_id: Option<String>,
    },
}

impl CursorSource {
    /// Whether a run started this way is allowed to tombstone what it did not
    /// return -- assuming it also turns out to be cursor-less, or its adapter
    /// walked the kind whole (#2186), which is checked separately in
    /// `run_locked`.
    ///
    /// Both conditions, never one: dropping the walked-whole half sweeps on
    /// an incremental run, and dropping this half sweeps on a backfill. The
    /// reasons they exist are different and neither implies the other, which
    /// is why they are two expressions and not one flag.
    fn may_sweep(&self) -> bool {
        !matches!(self, CursorSource::Backfill)
    }

    /// Whether the position stored for the source is read for the
    /// [`SyncError::NotConfigured`] refusal and then thrown away, rather than
    /// resumed from.
    ///
    /// A method beside [`Self::may_sweep`] rather than a `matches!` inlined in
    /// `run_locked`, because these and [`Self::settles_a_hold`] are the whole
    /// of what a backfill *is* and a reader should find them together. They
    /// are still three, not one flag: each has its own reason and none implies
    /// another. [`Self::Anew`] reads no row: the position it was refused is the
    /// one its first walk read.
    fn discards_the_stored_position(&self) -> bool {
        matches!(self, CursorSource::Backfill | CursorSource::Anew { .. })
    }

    /// Whether a run started this way may settle a tombstone hold (#2702): it
    /// walks from the position the held run read, so what that run would have
    /// removed is found again, and judged. A backfill does not, so it reads
    /// nothing while a hold stands, and drops none (#3137). [`Self::Anew`]
    /// can't walk from there, and sweeps in its place.
    fn settles_a_hold(&self) -> bool {
        !matches!(self, CursorSource::Backfill)
    }

    /// From how much on this run's removal is held back. The engine starts
    /// [`Self::Anew`] itself, it sweeps every exhaustive kind, and it does so
    /// while a removal is held back already, so nothing goes there that the
    /// reader did not accept. By the walk and not by the hold that stands when
    /// it is judged: that one may be gone by then (#3145). `run_locked` also holds
    /// a [`Self::Stored`] run at any item, where no position is stored and the
    /// mirror holds a live item (#3232), and a kind of one whose sweep takes an item
    /// the source never handed (#3249).
    fn holds_at(&self) -> HoldAt {
        match self {
            CursorSource::Anew { .. } => HoldAt::AnyItem,
            _ => HoldAt::MostOfAKind,
        }
    }
}

async fn run_inner(
    pool: &PgPool,
    host: Host<'_>,
    source: &dyn Source,
    from: CursorSource,
) -> Result<SyncReport, SyncError> {
    // The run's only read of the descriptor (#1701): two reads of an adapter
    // whose `descriptor()` is not pure could disagree within one run. A
    // built-in adapter builds its descriptor afresh on every call; an
    // external one answers a copy of what its build read
    // (`knobas_wasm_host`'s `WasmSource::descriptor`).
    let descriptor = source.descriptor();
    check_source_id(&descriptor.id)?;
    let wanted = kind_count::wanted(&descriptor.roles, &descriptor.payload_paths);
    let readables = item_read::readables(&descriptor.payload_paths);
    let (source_id, mut declared) = Declared::of(descriptor.clone());

    // The kinds' counts a reader asks for (#2830), counted where they are
    // not yet, in a transaction of their own committed before the run's: the
    // run holds the counts from its first batch to its commit, after its
    // network work, and a read never waits that out, so it must find them
    // stored. Nothing to count, this is one read. A failure here leaves the
    // read to count, as before; it fails no run. Rolled back by hand, as
    // below.
    let mut host = host;
    let mut ahead = match &mut host {
        Host::Pool(pool) => pool.begin().await?,
        Host::Dedicated(conn) => conn.begin().await?,
    };
    // Beside them, what can be read of each item (#3020): the run's batches
    // move the rows this fills.
    let counted = async {
        kind_count::count_ahead(&mut ahead, &source_id, &wanted).await?;
        item_read::fill_ahead(&mut ahead, &source_id, &readables).await
    };
    match counted.await {
        Ok(()) => ahead.commit().await?,
        Err(error) => {
            tracing::warn!(source_id, %error, "counting the kinds ahead of the run failed");
            // Not raised either: a connection that cannot roll back fails the
            // run's own `begin` below, with that error.
            if let Err(rollback) = ahead.rollback().await {
                tracing::warn!(source_id, %rollback, "rolling the count ahead back failed");
            }
        }
    }

    // Every exit from the locked section goes through here, and the rollback
    // is **explicit**.
    //
    // Dropping a `Transaction` does not send a `ROLLBACK`; it queues one for
    // the next time the connection is used. On a pooled connection the pool
    // flushes it as the connection goes back, which is why M0 could drop and
    // forget. On a run's own connection (§10.6(c)) there is no pool to do it,
    // so a failed run would leave `pg_advisory_xact_lock` **held** until that
    // connection happened to be used again -- and the next run of the same
    // source would block on it for ever. Found by a test that failed one run
    // and then ran another on the same connection.
    //
    // Twice at most: a walk whose position the adapter refused while a hold
    // stands is rolled back whole, and the second one reads from the top, which
    // can't be refused (`CursorSource::Anew`, #3145).
    let mut from = from;
    let (locked, mut tx) = loop {
        let mut tx = match &mut host {
            Host::Pool(pool) => pool.begin().await?,
            Host::Dedicated(conn) => conn.begin().await?,
        };
        let mut row_instance = None;
        let refused = match run_locked(
            &mut tx,
            pool,
            source,
            &source_id,
            declared,
            from,
            &mut row_instance,
        )
        .await
        {
            Ok(Walked::Done(locked)) => break (*locked, tx),
            Ok(Walked::Refused {
                position,
                why,
                instance_id,
            }) => Ok((position, why, instance_id)),
            Err(error) => Err(error),
        };
        if let Err(rollback) = tx.rollback().await {
            // The lock goes with the connection either way -- closing it
            // aborts the transaction server-side -- so this is a
            // diagnostic, not a second failure to report over the first.
            tracing::warn!(source_id, %rollback, "rolling the failed run back failed");
        }
        let (discarded, why, instance_id) = match refused {
            Ok(refused) => refused,
            Err(error) => {
                if let SyncError::Held(hold) = &error {
                    keep_hold(pool, &source_id, row_instance.as_deref(), hold, HeldBy::Run).await;
                }
                return Err(error);
            }
        };
        tracing::info!(
            source_id,
            why,
            "the adapter can't go on from its position while a removal is held back; \
             reading the source from the top"
        );
        declared = Declared::of(descriptor.clone()).1;
        from = CursorSource::Anew {
            discarded,
            why,
            instance_id,
        };
    };
    // The run's statistics are flushed as it commits, not up to a second or
    // so later when the backend next goes idle: the analyze pass the
    // scheduler asks for next reads `n_live_tup` to decide what grew (#778,
    // `analyze`), and a count still pending in this backend would read as
    // nothing having changed.
    sqlx::query("select pg_stat_force_next_flush()")
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;

    let Locked {
        cursor,
        upserted,
        deleted,
        swept,
        previous,
        left_out,
        not_stored,
        otp_keys,
        dropped_hold,
    } = locked;
    let report = SyncReport {
        source_id,
        upserted,
        deleted,
        swept,
        cursor,
        left_out,
        otp_keys,
        dropped_hold,
    };

    let changed_nothing = report.upserted == 0
        && report.deleted == 0
        && report.swept == 0
        && not_stored.count() == 0
        && previous.as_deref() == Some(&report.cursor);
    // The report *is* the detail; hand-copying its fields here is how the two
    // drift apart. But for the position: no line is ever deleted and nothing
    // reads it, and it can be hundreds of kilobytes (#3197).
    let mut detail = serde_json::to_value(&report).expect("a SyncReport serializes");
    if let Some(fields) = detail.as_object_mut() {
        fields.remove("cursor");
        // The source's row says it until the next run; this line stays (#3231).
        if let Some(not_stored) = not_stored.detail() {
            fields.insert("not_stored".to_owned(), not_stored);
        }
    }
    if !changed_nothing
        && let Err(error) = activity::record(
            pool,
            &format!("sync:{}", report.source_id),
            "synced",
            // A run is about a source, not about any one of the entities it
            // touched, so the line carries no entity id.
            None,
            detail,
        )
        .await
    {
        // Warned about, never raised. Everything this run wrote is already
        // durable, so a failure here is one missing log line -- and reporting
        // it as a failed sync would make the caller believe none of it landed:
        // a scheduler would repeat a run that already happened, and the UI
        // would show an error over data sitting in the database.
        tracing::warn!(
            source_id = %report.source_id,
            %error,
            "the sync committed, but its activity line did not"
        );
    }
    Ok(report)
}

/// What a run takes from its adapter's descriptor, read once in [`run_inner`]
/// and handed to [`run_locked`] (#1701).
struct Declared {
    /// Every kind the sink accepts.
    kinds: HashSet<String>,
    /// The subset of [`kinds`](Self::kinds) the sweep may act on.
    exhaustive: HashSet<String>,
    /// `None` is "this source emits no monitors"; `Some(paths)` carries the
    /// declaration a sample's state and reading are read through (#277,
    /// #1224, ADR-0007).
    monitor_paths: Option<knobas_core::payload::KindPaths>,
    /// Whether this source declares saved views (#1207), which gates their
    /// projection: kinds declaring the saved-view frame the ticket-system
    /// minimum names, never an adapter's kind id.
    saved_views: Option<saved_views::SavedViewKinds>,
    /// The roles the source claims, as the run judges them. Built from the
    /// descriptor the run syncs under, so an external adapter's claims are
    /// held as a built-in's are.
    role_check: knobas_source::role::data::DataCheck,
    /// What the job contexts' status is read through (#1501).
    payload_paths: Vec<knobas_core::payload::KindPaths>,
    /// The kinds whose titles stay in the mirror
    /// (`KindInfo::title_stays_in_mirror`, ADR-0056): `knobas.entity` gets
    /// an empty title for their items.
    private_titles: HashSet<String>,
    /// Whether the source claims the Passwords role, whose code keys the run
    /// hands to the keychain.
    passwords: bool,
    /// Each kind's plural, for the tombstone hold's health line.
    plurals: HashMap<String, String>,
    /// The data check of the kinds whose items expire (#2751).
    expiry_check: knobas_source::expiry::ExpiryCheck,
}

impl Declared {
    /// The source id, and everything else the run reads off `descriptor`.
    fn of(descriptor: knobas_source::SourceDescriptor) -> (String, Declared) {
        let monitor_paths = samples::monitor_paths(&descriptor);
        let saved_views = saved_views::declared(&descriptor);
        let role_check = knobas_source::role::data::DataCheck::new(&descriptor);
        let expiry_check = knobas_source::expiry::ExpiryCheck::new(&descriptor);
        // Two sets out of one list: everything the sink will accept, and the
        // subset the sweep may act on.
        let exhaustive: HashSet<String> = descriptor
            .entity_kinds
            .iter()
            .filter(|kind| kind.full_sync_exhaustive)
            .map(|kind| kind.id.clone())
            .collect();
        let private_titles: HashSet<String> = descriptor
            .entity_kinds
            .iter()
            .filter(|kind| kind.title_stays_in_mirror)
            .map(|kind| kind.id.clone())
            .collect();
        let passwords = descriptor
            .roles
            .iter()
            .any(|claim| claim.role == knobas_source::role::PASSWORDS);
        let plurals: HashMap<String, String> = descriptor
            .entity_kinds
            .iter()
            .map(|kind| (kind.id.clone(), kind.plural.clone()))
            .collect();
        let kinds: HashSet<String> = descriptor
            .entity_kinds
            .into_iter()
            .map(|kind| kind.id)
            .collect();
        (
            descriptor.id,
            Declared {
                kinds,
                exhaustive,
                monitor_paths,
                saved_views,
                role_check,
                payload_paths: descriptor.payload_paths,
                private_titles,
                passwords,
                plurals,
                expiry_check,
            },
        )
    }
}

/// How one walk of the locked section ended, where it did not fail.
enum Walked {
    Done(Box<Locked>),
    /// The adapter can't go on from `position`, and a hold stands (#3145).
    /// Nothing of the walk may be committed.
    Refused {
        position: Cursor,
        why: String,
        instance_id: Option<String>,
    },
}

/// What the locked section produced, before the commit.
struct Locked {
    cursor: Cursor,
    upserted: u64,
    deleted: u64,
    swept: u64,
    /// The position the run started from, for the "changed nothing" test.
    previous: Option<Cursor>,
    left_out: Option<String>,
    not_stored: not_stored::NotStored,
    otp_keys: RunOtpKeys,
    dropped_hold: bool,
}

/// Everything that happens under the source's advisory lock.
///
/// Factored out of [`run_inner`] so that **one** place decides between commit
/// and rollback: a `?` in here returns to a caller that always closes the
/// transaction, rather than dropping it and leaving the lock queued behind an
/// unsent `ROLLBACK`.
///
/// `pool` is for what was live before the run, and as what, where the run may
/// be held ([`would_hold`]), one read after the other.
async fn run_locked(
    tx: &mut Transaction<'_, Postgres>,
    pool: &PgPool,
    source: &dyn Source,
    source_id: &str,
    declared: Declared,
    from: CursorSource,
    row_instance: &mut Option<String>,
) -> Result<Walked, SyncError> {
    let Declared {
        kinds,
        exhaustive,
        monitor_paths,
        saved_views,
        role_check,
        payload_paths,
        private_titles,
        passwords,
        plurals,
        expiry_check,
    } = declared;
    // Held until this transaction ends, however it ends. Two runs of one source
    // would otherwise take the same rows in whatever order their batches
    // happened to fall in, and a run holds its locks across every batch.
    sqlx::query("select pg_advisory_xact_lock(hashtext($1::text))")
        .bind(source_id)
        .execute(&mut **tx)
        .await?;

    // Inside the lock, deliberately: see `run_from_stored_cursor`.
    // Read before `from` is consumed below, and kept apart on purpose: what a
    // run resumes from and whether it may reconcile are two questions, and a
    // backfill answers them differently (see `CursorSource::may_sweep`).
    let may_sweep = from.may_sweep();
    let discards_the_stored_position = from.discards_the_stored_position();
    let settles_a_hold = from.settles_a_hold();
    let mut hold_at = from.holds_at();
    // Set below where the run finds no position stored, over live items (#3232).
    let mut no_position = false;
    // Whether an item the source never handed is told (#3249): by a run from the
    // stored position, set below, and by the walk that follows it where the
    // adapter refuses that position, for the reason is still true there.
    let mut tells_never_handed = matches!(from, CursorSource::Anew { .. });
    let refused_before = match &from {
        CursorSource::Anew { why, .. } => Some(why.clone()),
        _ => None,
    };
    // `cursor` is what the adapter is handed; `previous` is where the source
    // stood before this run. The same value for every run but a backfill and a
    // walk after a refused position, which is the point of separating them:
    // each *has* a position and deliberately does not resume from it, and reporting `previous` as `None`
    // there would tell the activity log that a source with a stored position
    // had none.
    let (cursor, previous, instance_id) = match from {
        CursorSource::Explicit(cursor) => {
            let instance_id: Option<String> = sqlx::query_scalar(
                "select instance_id::text from knobas.source_config where id = $1",
            )
            .bind(source_id)
            .fetch_optional(&mut **tx)
            .await?;
            (cursor.clone(), cursor, instance_id)
        }
        CursorSource::Anew {
            discarded,
            instance_id,
            ..
        } => (None, Some(discarded), instance_id),
        CursorSource::Stored | CursorSource::Backfill => {
            let row: Option<(Option<Cursor>, String)> = sqlx::query_as(
                "select cursor, instance_id::text from knobas.source_config where id = $1",
            )
            .bind(source_id)
            .fetch_optional(&mut **tx)
            .await?;
            // Nothing was read from the source and nothing written; the caller
            // rolls back, which is what releases the lock.
            let Some((stored, instance_id)) = row else {
                return Err(SyncError::NotConfigured {
                    id: source_id.to_owned(),
                });
            };
            // A backfill reads the row for that refusal -- so a source with
            // nowhere to store a position costs no network traffic -- and then
            // throws the position away. That is the whole of what makes it
            // cursor-less.
            if discards_the_stored_position {
                (None, stored, Some(instance_id))
            } else {
                // No position, over live items (#3232): the source was removed
                // with its items kept and added again, or a refresh brought one
                // in before its first run. The adapter can't check its listing
                // against a position, so none of them goes unless the reader
                // accepts it. Told by what is there and not by the row's age,
                // so the accept's run and one after a failed run count too.
                tells_never_handed = stored.is_some();
                if stored.is_none() && holds_a_live_item(tx, source_id).await? {
                    no_position = true;
                    hold_at = HoldAt::AnyItem;
                }
                (stored.clone(), stored, Some(instance_id))
            }
        }
    };
    *row_instance = instance_id.clone();
    // Whether this run asks the source again for the items a refresh brought in
    // and it did not hand (#3183), and tombstones those the source no longer has.
    // That comes after the hold has judged the run. So not a backfill, which
    // removes nothing, and not a run that is held for any item (#3205, #3232):
    // nothing goes there that the hold did not judge. Either leaves the question
    // to the next run and forgets no item by its age.
    let asks_again = may_sweep && hold_at != HoldAt::AnyItem;
    let full_sync = cursor.is_none();

    // The hold that stands, with the accept this run was started with if it
    // was (#3137).
    let standing = standing_hold(tx, source_id).await?;
    // **A backfill reads nothing while one stands.** It sweeps nothing, so it
    // can't carry the removal out, and the position it would store is one from
    // which the removal may never be found again. The press is refused before
    // it gets here (`Scheduler::trigger`); this is for what does.
    if !settles_a_hold && let Some(hold) = standing {
        return Err(SyncError::Held(Box::new(hold)));
    }

    // What is kept of the source's roles, and whether this run judges them:
    // its first sync does, and a later one while a role is unjudged or missed
    // (`role_check`).
    let kept_roles = role_check::load(tx, source_id).await?;
    let role_check = (!role_check.is_empty() && role_check::wanted(&role_check, &kept_roles))
        .then_some(role_check);
    // Expiry (#2751): the kinds whose expiry is on, and whether this run
    // judges their declared paths.
    let enforce = expiry::Enforce::load(tx, source_id, &payload_paths).await?;
    let expiry_check = expiry::wanted(tx, source_id, expiry_check).await?;

    let (
        cursor,
        upserted,
        deleted,
        expired_on_arrival,
        mut expired_candidates,
        emitted,
        whole,
        role_check,
        left_out,
        not_stored,
        otp_keys,
        expiry_check,
        // Back from the sink with the parents it refused (#3082).
        mut enforce,
        rewritten,
    ) = {
        let mut sink = PgSink::new(tx, source_id.to_owned(), kinds, role_check)
            .with_private_titles(private_titles)
            .with_expiry(enforce, expiry_check);
        // A backfill that found a stored position hands it to the adapter
        // it does not resume from (#2821): the walk is still from the top,
        // and the adapter brings to rest what that position followed and
        // the walk no longer lists. With nothing stored, the walk alone.
        let walked = match (discards_the_stored_position, &previous) {
            (true, Some(discarded)) => source.sync_anew(discarded.clone(), &mut sink).await,
            _ => {
                let handed = standing.as_ref().and(cursor.clone());
                let walked = source.sync(cursor, &mut sink).await;
                // The adapter can't go on from the position, and no backfill
                // is let past the hold: the caller reads from the top (#3145).
                // With no hold the run fails, and *Backfill* is the way on. A
                // sink's own failure is no word about the position.
                if let Err(error) = &walked
                    && !matches!(error, SourceError::Sink(_))
                    && let Some(position) = handed
                    && let Some(why) = sink.position_refused.take()
                {
                    return Ok(Walked::Refused {
                        position,
                        why,
                        instance_id,
                    });
                }
                walked
            }
        };
        let cursor = walked?;
        // The adapter is done, so whatever is still buffered belongs to this
        // run: flush it before the cursor claims to cover it.
        sink.flush().await?;
        (
            cursor,
            sink.upserted,
            sink.deleted,
            sink.expired,
            sink.expired_reclassified,
            sink.emitted,
            sink.whole,
            sink.roles,
            sink.left_out,
            sink.not_stored,
            sink.otp_keys,
            sink.expiry_check,
            sink.expiry,
            sink.rewritten,
        )
    };
    // The keys replace the stored ones only when the run saw every entry: a
    // run from no position, or one whose adapter walked the kind whole.
    let otp_keys = RunOtpKeys {
        // A run that handed no entry proves nothing about them, whatever it
        // says it walked (#2702): the sweep's emptiness guard, for the keys.
        whole: passwords
            && (full_sync || whole.contains(knobas_source::passwords::ENTRY_KIND))
            && emitted.contains(knobas_source::passwords::ENTRY_KIND)
            && may_sweep,
        applies: passwords,
        keys: otp_keys,
    };

    // The role data check's verdicts, in the run's transaction: a failed run
    // judges nothing. A miss stops nothing; the items above are written.
    if let Some(check) = role_check {
        role_check::record(tx, source_id, &kept_roles, &check.finish()).await?;
    }

    // Reconcile what a full sync did not see. Inside the same transaction as
    // the writes, so a failure rolls the tombstones back with them.
    //
    // Four conditions, and dropping any one of them alone is a bug:
    //  * `full_sync` -- an incremental run has not seen the whole source.
    //    Read **per kind** since #2186: an adapter handed a position that
    //    walked a kind whole anyway (its scope changed, #2181) says so through
    //    `Sink::walked_whole`, and that kind counts as fully synced;
    //  * `may_sweep` -- a **backfill** is a cursor-less run that must not
    //    reconcile. It has seen the whole source, so `full_sync` cannot stand
    //    in for this: the reason is that reconciling is not what was asked for,
    //    and that the way a backfill goes wrong (a credential that quietly
    //    narrowed answers with a smaller corpus and a 200) produces no error
    //    for anything to catch. See `run_backfill`;
    //  * `exhaustive` -- a *bounded* full sync (TeamCity: newest N builds per
    //    configuration) does not return everything, so absence is not deletion.
    //    Read **per kind** (ADR-0003): one adapter routinely walks some kinds
    //    in full and budgets others, and a source-wide answer is wrong for it
    //    in both directions;
    //  * the kind emitted something -- a full sync that emitted nothing *of a
    //    kind* is indistinguishable from an adapter that silently failed, and
    //    sweeping there would tombstone that whole kind. Per kind for the same
    //    reason the gate is: a repository listing that came back empty while
    //    the branch walk succeeded would otherwise pass a source-wide test.
    //
    // The two sets are intersected rather than checked in sequence, so a kind
    // only reaches the sweep on both counts at once; walked whole (the first
    // condition) then narrows what the intersection left. Intersection is the only
    // operator that is safe in both directions: `exhaustive` alone drops the
    // emptiness guard, `emitted` alone drops the gate and sweeps budgeted
    // kinds, and a union is both bugs at once.
    let seen_all_of = |kind: &String| full_sync || whole.contains(kind);
    let sweep_kinds: Vec<String> = emitted
        .intersection(&exhaustive)
        .filter(|kind| seen_all_of(kind))
        .cloned()
        .collect();
    // `!sweep_kinds.is_empty()` is a **saved round trip, not a safety check**,
    // and no test covers it -- `i.kind = any('{}')` matches nothing, so
    // dropping it changes only whether an empty statement is issued. Every
    // correctness property here rests on the intersection above; a reader
    // looking for what stops the sweep firing should look there and not at
    // this condition.
    let swept = if may_sweep && !sweep_kinds.is_empty() {
        sqlx::query(SWEEP)
            .bind(source_id)
            .bind(&sweep_kinds)
            .execute(&mut **tx)
            .await?
            .rows_affected()
    } else {
        0
    };
    if swept > 0 {
        source_changed::stamp(tx, source_id).await?;
    }
    // The kinds' counts (#2828): every item the adapter handed moved its own
    // rows as its batch was written, and an item that expired moves its
    // rows as it expires. The sweep tombstones items nobody handed, so a
    // run that swept counts the source's counted kinds again; it walked the
    // source whole, so the count is the size of what it read anyway.
    if swept > 0 {
        kind_count::recount_in(tx, source_id).await?;
        item_read::swept(tx, source_id).await?;
    }

    // Expiry (#2751, ADR-0068): the data check's verdicts first, so a path
    // that missed on this very run turns its kind's expiry off before anything
    // expires. Run before the tombstone hold so an item that was live under a
    // different kind and expires after being reclassified in this run is
    // counted as a removal under its prior live kind (#3198); normal expiry of
    // items that kept their kind (or were brand new) still bypasses the hold.
    if let Some(check) = expiry_check {
        let verdicts = check.finish();
        expiry::record(tx, source_id, &verdicts).await?;
        enforce.judged(&verdicts);
    }
    let mut expired_after = enforce.expire_past(tx, source_id).await?;
    if expired_on_arrival + expired_after > 0 {
        for (id, kind) in expired_written_now(tx, source_id).await? {
            expired_candidates.entry(id).or_insert(kind);
        }
    }

    // The tombstone hold (#2702): after the sweep and the adapter's own
    // tombstones are in, before anything is built on them. A run with fewer
    // than the floor of both together asks nothing (#3112), but for an item the
    // source never handed (#3249) or a whole walk under a standing hold (#3194):
    // no other kind can reach it, whatever is live. `deleted` counts every entity the
    // adapter handed as deleted, new or not, and `swept` every row the sweep
    // took, so together they are never below what the run tombstoned.
    //
    // What was live before the run is read on the pool, which sees the mirror
    // as committed. The run holds the source's lock to its commit, and
    // whatever else moves an item of the source takes that lock first, so
    // that is the mirror as the run found it. Only the purge of a removed
    // source takes none, and it leaves nothing to guard. The kind of each item
    // that goes is read there too (#3195).
    //
    // An accepted run is judged like any other, since the source may have lost
    // more by now than the reader was shown (#3137).
    //
    // A kind of which the sweep took an item the source never handed is held from
    // one item on (#3249). Only the sweep's: an adapter's own tombstone is its word
    // on one item, and the sweep infers from a walk that the position can't vouch
    // for. `swept > 0` is a saved round trip, no safety check.
    let never_handed = if tells_never_handed && swept > 0 {
        never_handed_kinds(tx, source_id).await?
    } else {
        HashSet::new()
    };
    // Under a standing hold, a kind walked whole is judged from one item on
    // (#3194), like a walk from the top (#3145): the hold is already reason to
    // doubt a sweep, so nothing it would retire goes unasked or drops the hold
    // unless every held removal is accepted.
    let mut from_one_on = never_handed.clone();
    if standing.is_some() && may_sweep {
        for kind in &sweep_kinds {
            if whole.contains(kind) {
                from_one_on.insert(kind.clone());
            }
        }
    }
    let candidate_removals =
        swept + deleted + u64::try_from(expired_candidates.len()).unwrap_or(u64::MAX);
    if (candidate_removals >= hold_at.floor()
        || (candidate_removals > 0 && !from_one_on.is_empty()))
        && let Some(hold) = would_hold(
            tx,
            source_id,
            Before::Committed(pool),
            &plurals,
            hold_at,
            &from_one_on,
            &expired_candidates,
        )
        .await?
        && !standing
            .as_ref()
            .is_some_and(|accepted| accepted.covers(&hold))
    {
        return Err(SyncError::Held(Box::new(TombstoneHold {
            no_position,
            never_handed: !never_handed.is_empty(),
            left_out,
            ..hold
        })));
    }
    // What the mirror could not take goes first: nobody else says it (#3231). After
    // the hold, which keeps the adapter's line alone (#3249): its copy stays, so it
    // is never among what a hold counts, and a held run stored nothing at all.
    let left_out = not_stored.before(left_out);
    // The run read from the top because its position was refused (#3145): its
    // row says so, and where fewer went than were held back. Normal expiry is
    // excluded, as the hold never named it. Nothing else goes in this walk
    // (#3205), so the numbers are what it removed.
    let left_out = match refused_before {
        None => left_out,
        Some(why) => {
            let fewer = match &standing {
                Some(hold) => hold.fewer_went(
                    &retired_now(tx, source_id, Before::Committed(pool), &expired_candidates)
                        .await?,
                ),
                None => None,
            };
            Some(read_anew(&why, fewer, left_out))
        }
    };

    // What a refresh brought in and this run did not hand (#3183): the source
    // is asked for it by its id, and one it no longer has leaves here. After
    // the hold, which counts what a walk lost, and these are read one by one.
    // A run that doesn't ask leaves the question to the next one.
    let asked = if asks_again {
        Some(brought_in::ask_again(tx, source, source_id).await?)
    } else {
        None
    };
    let no_longer_there = asked.as_ref().map_or(0, |asked| asked.removed);
    if no_longer_there > 0 {
        expired_after += enforce.expire_following(tx, source_id).await?;
    }
    if !enforce.is_empty() {
        expiry::forget_gone_parents(tx, source_id).await?;
    }
    // What expired is a change to the mirror the adapter never handed as a
    // tombstone, as the sweep's is: counted with it, so `last_changed`, the
    // activity line and its "removed" see a run that only expired items
    // (#2770).
    let swept = swept + no_longer_there + expired_on_arrival + expired_after;

    // A run's per-item work, over the mirror this run left: also a
    // refresh's, for its one item (ADR-0031).
    per_item_work(
        tx,
        source_id,
        &PerItem {
            monitor_paths,
            saved_views,
            payload_paths,
        },
        None,
    )
    .await?;

    // The marks of items that hold something else now, or are gone (#3020).
    // Last, after everything that reads the source or the whole mirror: a
    // press waits from here to the commit, and no longer. A run that changed
    // nothing drops none.
    if full_sync || rewritten > 0 || swept > 0 {
        let compare = if full_sync {
            item_read::Compare::Walked
        } else {
            item_read::Compare::Noted
        };
        item_read::settle(tx, source_id, compare).await?;
    }

    // A committed run settles the hold, in its own transaction (#2702): it
    // carried the accepted removal out, or it judged the source, from the same
    // position or from the top, and found nothing to hold back. With the commit and
    // not after it, so that no second run goes through on one accept, and a
    // hold a walk keeps once this run is over is not dropped with it (#3137).
    // A backfill judged nothing and leaves it alone: one that stands by now
    // was kept after the look above.
    //
    // Guarded by `instance_id` (#3236): if the source was removed and added
    // again under the same id while this run was in flight, zero rows match
    // and the new row's position and hold are left untouched.
    let dropped_hold: Option<bool> = match instance_id.as_deref() {
        Some(instance_id) => {
            sqlx::query_scalar(
                "with was as (
                     select tombstone_hold is not null as held
                       from knobas.source_config
                      where id = $2 and instance_id = $4::uuid
                        for update
                 )
                 update knobas.source_config c
                    set cursor = $1,
                        tombstone_hold = case when $3 then null else c.tombstone_hold end
                   from was
                  where c.id = $2 and c.instance_id = $4::uuid
              returning was.held and $3",
            )
            .bind(&cursor)
            .bind(source_id)
            .bind(settles_a_hold)
            .bind(instance_id)
            .fetch_optional(&mut **tx)
            .await?
        }
        None => None,
    };
    brought_in::settle(tx, source_id, asked.as_ref()).await?;

    Ok(Walked::Done(Box::new(Locked {
        cursor,
        upserted,
        deleted,
        swept,
        previous,
        left_out,
        not_stored,
        otp_keys,
        dropped_hold: dropped_hold.unwrap_or(false),
    })))
}

/// What the source's row says of a run that read from the top because the
/// adapter refused its position (#3145): `why` is the adapter's line, `fewer`
/// the kinds of which fewer went than were held back
/// ([`TombstoneHold::fewer_went`]), `left_out` what the walk could not store (#3231)
/// and what the adapter said it left out.
fn read_anew(why: &str, fewer: Option<String>, left_out: Option<String>) -> String {
    let why = why.trim().trim_end_matches('.');
    let mut line =
        "read from the top, the adapter could not go on from the stored position".to_owned();
    if !why.is_empty() {
        line = format!("{line}: {why}");
    }
    if let Some(fewer) = fewer {
        line = format!("{line}. This sync removed fewer than were held back: {fewer}");
    }
    match left_out {
        Some(left_out) => format!("{line}; {left_out}"),
        None => line,
    }
}

/// The hold that stands on the source (#2702), accepted or not. A source with
/// no configuration row ([`run_once`] on an unconfigured source) has none.
pub(crate) async fn standing_hold(
    tx: &mut Transaction<'_, Postgres>,
    source_id: &str,
) -> Result<Option<health::TombstoneHold>, SyncError> {
    let stored: Option<Option<serde_json::Value>> =
        sqlx::query_scalar("select tombstone_hold from knobas.source_config where id = $1")
            .bind(source_id)
            .fetch_optional(&mut **tx)
            .await?;
    Ok(config::hold_from_db(stored.flatten()))
}

/// Whether the mirror holds a live item of the source, also where the source is
/// switched off.
async fn holds_a_live_item(
    tx: &mut Transaction<'_, Postgres>,
    source_id: &str,
) -> Result<bool, SyncError> {
    Ok(sqlx::query_scalar(
        "select exists (
             select 1
               from sync.item i
               join knobas.entity e on e.id = i.entity_id
              where i.source_id = $1 and e.deleted_at is null)",
    )
    .bind(source_id)
    .fetch_one(&mut **tx)
    .await?)
}

/// The kinds of which the sweep took an item that the source has not handed since
/// its row was made (#3249): every run and every refresh stamps what it writes, so
/// it was last written before the source was removed and added again.
///
/// Both times are the machine's clock. One that was ahead when the old source last
/// synced, and was corrected before the source was added again, makes its items look
/// handed, and they can leave unasked. Set back after the source was added, it makes
/// handed ones look never handed, which costs a question.
///
/// The sweep's alone, after it ran: it leaves `sync.item` as it was, the kind too,
/// where an item handed as deleted carries this run's stamp.
async fn never_handed_kinds(
    tx: &mut Transaction<'_, Postgres>,
    source_id: &str,
) -> Result<HashSet<String>, SyncError> {
    let kinds: Vec<String> = sqlx::query_scalar(
        "select distinct i.kind
           from sync.item i
           join knobas.entity e on e.id = i.entity_id
           join knobas.source_config c on c.id = i.source_id
          where i.source_id = $1 and e.deleted_at = now() and not e.expired
            and i.synced_at < c.created_at",
    )
    .bind(source_id)
    .fetch_all(&mut **tx)
    .await?;
    Ok(kinds.into_iter().collect())
}

/// How many items of each of `kinds` are live, as `db` sees the mirror: the
/// share the tombstone hold measures against (#2702), so `db` must see it as
/// it was before the run or walk wrote. A kind with none is absent, so a first
/// sync into an empty mirror and an empty kind have nothing to retire.
pub(crate) async fn live_per_kind<'c>(
    db: impl sqlx::PgExecutor<'c>,
    source_id: &str,
    kinds: &[String],
) -> Result<HashMap<String, u64>, SyncError> {
    let rows: Vec<(String, i64)> = sqlx::query_as(
        "select i.kind, count(*)
           from sync.item i
           join knobas.entity e on e.id = i.entity_id
          where i.source_id = $1 and i.kind = any($2) and e.deleted_at is null
          group by i.kind",
    )
    .bind(source_id)
    .bind(kinds)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(kind, n)| (kind, u64::try_from(n).unwrap_or(0)))
        .collect())
}

/// From how much on a kind's removal is held back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HoldAt {
    /// At least [`HOLD_AT_LEAST`] items and more than half of the kind's live
    /// ones: a run from a position, and a refresh's walk.
    MostOfAKind,
    /// One item: a run's walk from the top under a hold (#3145), a scheduled run
    /// with no position stored, over live items (#3232), and a kind of which the
    /// sweep would take an item the source never handed (#3249).
    AnyItem,
}

impl HoldAt {
    /// The fewest tombstones that can be held.
    fn floor(self) -> u64 {
        match self {
            HoldAt::MostOfAKind => HOLD_AT_LEAST,
            HoldAt::AnyItem => 1,
        }
    }

    /// Whether `tombstones` of a kind with `live` items before them are held.
    /// A kind with nothing live (an empty mirror, an empty kind) never is.
    fn holds(self, tombstones: u64, live: u64) -> bool {
        live > 0
            && tombstones >= self.floor()
            && (self == HoldAt::AnyItem || tombstones.saturating_mul(2) > live)
    }
}

/// The kind each of `ids` is live in, as `db` sees the mirror. An id that is
/// not live there, or that it does not hold, is absent.
async fn live_kinds<'c>(
    db: impl sqlx::PgExecutor<'c>,
    ids: &[String],
) -> Result<HashMap<String, String>, SyncError> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        "select i.entity_id, i.kind
           from sync.item i
           join knobas.entity e on e.id = i.entity_id
          where i.entity_id = any($1) and e.deleted_at is null",
    )
    .bind(ids)
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().collect())
}

/// Where [`would_hold`] finds what was live before anything was written.
#[derive(Clone, Copy)]
pub(crate) enum Before<'a> {
    /// In the mirror as committed, read on a connection that is not the
    /// run's: a run, which holds the source's lock meanwhile.
    Committed(&'a PgPool),
    /// Read already: a refresh's walk, on its own transaction before it wrote.
    Read(&'a LiveBefore),
}

/// What a walk hands as deleted, as the mirror held it before the walk wrote.
pub(crate) struct LiveBefore {
    /// The kind each of those items was live in.
    kind_of: HashMap<String, String>,
    /// How many items of each of those kinds were live.
    per_kind: HashMap<String, u64>,
}

impl LiveBefore {
    /// Of the items `handed` as deleted, before any of them is written.
    pub(crate) async fn read(
        conn: &mut PgConnection,
        source_id: &str,
        handed: &[String],
    ) -> Result<LiveBefore, SyncError> {
        let kind_of = live_kinds(&mut *conn, handed).await?;
        let mut kinds: Vec<String> = kind_of.values().cloned().collect();
        kinds.sort();
        kinds.dedup();
        let per_kind = live_per_kind(conn, source_id, &kinds).await?;
        Ok(LiveBefore { kind_of, per_kind })
    }
}

/// The ids of the items this transaction has tombstoned so far, plus any
/// expired candidates in `expired_candidates` that are still expired in this
/// transaction: the rows stamped with its `now()` ([`would_hold`], #3198).
async fn tombstoned_now(
    tx: &mut Transaction<'_, Postgres>,
    source_id: &str,
    expired_candidates: &[String],
) -> Result<Vec<(String, bool)>, SyncError> {
    if expired_candidates.is_empty() {
        let ids: Vec<String> = sqlx::query_scalar(
            "select e.id
               from sync.item i
               join knobas.entity e on e.id = i.entity_id
              where i.source_id = $1 and e.deleted_at = now() and not e.expired",
        )
        .bind(source_id)
        .fetch_all(&mut **tx)
        .await?;
        return Ok(ids.into_iter().map(|id| (id, false)).collect());
    }
    Ok(sqlx::query_as(
        "select e.id, e.expired
           from sync.item i
           join knobas.entity e on e.id = i.entity_id
          where i.source_id = $1
            and e.deleted_at = now()
            and (not e.expired or e.id = any($2))",
    )
    .bind(source_id)
    .bind(expired_candidates)
    .fetch_all(&mut **tx)
    .await?)
}

/// Items written by this run (`i.synced_at = now()`) that also expired in this
/// transaction, with their written kind: candidates for #3198 (live item
/// reclassified into an expiring kind and expired in the same run).
async fn expired_written_now(
    tx: &mut Transaction<'_, Postgres>,
    source_id: &str,
) -> Result<Vec<(String, String)>, SyncError> {
    Ok(sqlx::query_as(
        "select e.id, i.kind
           from sync.item i
           join knobas.entity e on e.id = i.entity_id
          where i.source_id = $1
            and i.synced_at = now()
            and e.deleted_at = now()
            and e.expired",
    )
    .bind(source_id)
    .fetch_all(&mut **tx)
    .await?)
}

/// How many items of each kind this transaction has taken out of the live ones
/// so far, each for the kind it was live in `before` ([`would_hold`], #3195).
/// Also counts items in `expired_candidates` whose incoming/written kind
/// differs from the kind they were live in `before` (#3198).
async fn retired_now(
    tx: &mut Transaction<'_, Postgres>,
    source_id: &str,
    before: Before<'_>,
    expired_candidates: &HashMap<String, String>,
) -> Result<HashMap<String, u64>, SyncError> {
    let candidate_ids: Vec<String> = expired_candidates.keys().cloned().collect();
    let rows = tombstoned_now(tx, source_id, &candidate_ids).await?;
    let mut retired = HashMap::new();
    // A saved round trip and no safety check: no id has no kind either.
    if rows.is_empty() {
        return Ok(retired);
    }
    let ids: Vec<String> = rows.iter().map(|(id, _)| id.clone()).collect();
    let committed;
    let kind_of = match before {
        Before::Read(live) => &live.kind_of,
        Before::Committed(pool) => {
            committed = live_kinds(pool, &ids).await?;
            &committed
        }
    };
    for (id, expired) in &rows {
        let Some(old_kind) = kind_of.get(id) else {
            continue;
        };
        if *expired
            && expired_candidates
                .get(id)
                .is_none_or(|new_kind| new_kind == old_kind)
        {
            continue;
        }
        *retired.entry(old_kind.clone()).or_insert(0) += 1;
    }
    Ok(retired)
}

/// The hold this run earns, if any (#2702): every kind where it would
/// tombstone as much as `at` says. All of them, because the reader accepts
/// what they are shown (#3137).
///
/// "Would tombstone" is every row of the source whose tombstone is stamped
/// with this transaction's `now()`: `SWEEP` stamps `now()`, and
/// `ENTITY_UPSERT` stamps it on a row that was live and keeps the first
/// stamp of one that was not, so a tombstone handed again for a row already
/// dead does not count. Each counts for the kind it was live in before the
/// run or the walk wrote, read from the mirror as it was then, because the
/// upserts write the kind a tombstone is handed under (#3195). A live item
/// reclassified into a different, expiring kind and expired in the same run
/// counts under its prior live kind too (#3198). A tombstone for
/// an item that was not live then counts for nothing: it removes nothing.
///
/// The kinds of `from_one_on` are judged at [`HoldAt::AnyItem`], whatever `at` says.
///
/// Asked only where the floor of `at` was handed or swept (#3112), or a kind is in
/// `from_one_on`. A run reads the kinds of what it tombstoned, and counts the live
/// items of the kinds that reached the floor and of no other, and a count that
/// cannot be read fails the run: nothing goes through unjudged.
pub(crate) async fn would_hold(
    tx: &mut Transaction<'_, Postgres>,
    source_id: &str,
    before: Before<'_>,
    plurals: &HashMap<String, String>,
    at: HoldAt,
    from_one_on: &HashSet<String>,
    expired_candidates: &HashMap<String, String>,
) -> Result<Option<TombstoneHold>, SyncError> {
    let at = |kind: &String| {
        if from_one_on.contains(kind) {
            HoldAt::AnyItem
        } else {
            at
        }
    };
    let reached: Vec<(String, u64)> = retired_now(tx, source_id, before, expired_candidates)
        .await?
        .into_iter()
        .filter(|(kind, tombstones)| *tombstones >= at(kind).floor())
        .collect();
    if reached.is_empty() {
        return Ok(None);
    }
    let committed;
    let live_before = match before {
        Before::Read(live) => &live.per_kind,
        Before::Committed(pool) => {
            let kinds: Vec<String> = reached.iter().map(|(kind, _)| kind.clone()).collect();
            committed = live_per_kind(pool, source_id, &kinds).await?;
            &committed
        }
    };
    let held = reached.into_iter().filter_map(|(kind, tombstones)| {
        let live = live_before.get(&kind).copied().unwrap_or(0);
        at(&kind).holds(tombstones, live).then(|| HeldKind {
            plural: plurals.get(&kind).cloned().unwrap_or_else(|| kind.clone()),
            kind,
            tombstones,
            live,
        })
    });
    Ok(TombstoneHold::of(held.collect()))
}

/// What was held back, for [`keep_hold`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HeldBy {
    Run,
    /// A refresh under a parent (ADR-0047).
    Walk,
}

/// Keep a held run's hold on the source for its health line (#2702), after
/// the run rolled back. Warned about, never raised: the run's own failure
/// is what the caller reports, and a hold that was not kept only loses the
/// accept button, never a tombstone.
///
/// Kept **unaccepted** (#3137): an accept was for the hold before this one, and
/// the run that got here was not let through by it. A **walk** under a parent
/// leaves an accepted hold as it is: that one's run is on its way, and finds
/// from the same position what the walk found.
pub(crate) async fn keep_hold<'c>(
    db: impl sqlx::PgExecutor<'c>,
    source_id: &str,
    instance_id: Option<&str>,
    hold: &TombstoneHold,
    by: HeldBy,
) {
    let Some(instance_id) = instance_id else {
        return;
    };
    let hold = TombstoneHold {
        accepted: false,
        ..hold.clone()
    };
    let value = serde_json::to_value(hold).expect("a TombstoneHold serializes");
    if let Err(error) = sqlx::query(
        "update knobas.source_config set tombstone_hold = $2
          where id = $1
            and instance_id = $4::uuid
            and ($3 or not coalesce((tombstone_hold->>'accepted')::boolean, false))",
    )
    .bind(source_id)
    .bind(value)
    .bind(by == HeldBy::Run)
    .bind(instance_id)
    .execute(db)
    .await
    {
        tracing::warn!(source_id, %error, "the held run's hold could not be kept");
    }
}

/// What [`per_item_work`] reads off the descriptor: the part of [`Declared`]
/// a run shares with a refresh.
struct PerItem {
    monitor_paths: Option<knobas_core::payload::KindPaths>,
    saved_views: Option<saved_views::SavedViewKinds>,
    payload_paths: Vec<knobas_core::payload::KindPaths>,
}

/// The work a run does over the mirror once its items are written and its
/// sweep is in, inside its transaction: a monitor's samples, alerts and
/// attachments, the saved-view projection, the job contexts' follow.
///
/// A **refresh** does the same for its one item (ADR-0031), and `sampled` is
/// that item: only a monitor that was read gets a sample. Everything else
/// here reads the whole source's mirror and is idempotent over it, so the one
/// item's change is all a refresh's pass can move. `None` is a run, which
/// samples its whole roster.
async fn per_item_work(
    tx: &mut Transaction<'_, Postgres>,
    source_id: &str,
    per_item: &PerItem,
    sampled: Option<&str>,
) -> Result<(), SyncError> {
    // One sample per live monitor, for every run of a source that emits the
    // `monitor` kind (spec #427, issue #443). Three things about where this
    // sits, all of them load-bearing:
    //
    //  * **After the sweep**, so a monitor this run tombstoned -- by the
    //    adapter, or by the reconcile above -- is already out of
    //    `sync.live_item` and gets no sample. That is the whole of "a monitor
    //    absent from this run gets no sample";
    //  * **inside the transaction**, so a run that fails leaves behind no
    //    samples claiming to have seen a state it never committed;
    //  * **off the mirror and not off the emitted items**, because an adapter
    //    whose cursor is a digest emits *nothing* on an unchanged source
    //    (contract §4.2 E) and the roster is still exactly as up as it was.
    //    `samples` records the argument in full.
    if let Some(declared) = &per_item.monitor_paths {
        samples::append(tx, source_id, declared, sampled).await?;
        // And the alerts, immediately after and in the same transaction
        // (spec #427, issue #444): the reconcile reads the newest sample of
        // every live monitor, which is the row the line above just wrote. One
        // statement apart from the other so that each is a rule a reader can
        // check by reading -- `samples` owns what a reading is, `alerts` owns
        // what trouble is -- and adjacent so that no run can ever leave a
        // sample behind without having decided about it.
        alerts::reconcile(tx, source_id).await?;
        // And the attachments (spec #427's *Import*, issue #453): every
        // monitor name an asset carries that this run's roster now answers to
        // becomes a `monitored-by` link. Third and last of the three because
        // it is the only one that reads `sync.live_item` for *identity*
        // rather than for state -- the sweep has run, the tombstones are in,
        // and what is live here is this poll's answer. `attach` records why a
        // resolution is the sync's business at all.
        //
        // **Being inside this gate is a safety check and not only a saved
        // round trip**, which is where it differs from `sweep_kinds`' clause
        // above. A source that declares no `monitor` kind cannot *emit* an
        // item of one -- the sink refuses an undeclared kind -- but `attach`
        // reads the mirror rather than this run's items, and the mirror can
        // hold monitor rows under an id whose current descriptor has no such
        // kind: `sync.item.source_id` has no foreign key to
        // `knobas.source_config` (`0002`, restated in `0012`),
        // `delete_source`'s `purge_items` is the reader's choice, `0012` keeps
        // unconfigured rows visible in `sync.live_item`, and `add_source`
        // plans for "something exists under this id again" (#127). Outside the
        // `if`, a poll of the adapter that reused the id would draw
        // `monitored-by` links to a deleted source's monitors.
        // `tests/it/attach.rs`' two controls witness the two guards separately
        // and say which is which.
        attach::resolve(tx, source_id).await?;
    }

    // The saved views (#877, #1207): after the sweep, inside the transaction,
    // off the mirror -- `saved_views` says why each. Gated on the declaration for the
    // reason `attach` is above: the mirror can hold rows under an id whose
    // current descriptor no longer has the kind.
    if let Some(declared) = &per_item.saved_views {
        saved_views::project(tx, source_id, declared).await?;
    }

    // The job contexts follow their tickets' status (#1501): archived while
    // the status is in the source's done-like set, revived when it leaves.
    // After the sweep and off the mirror, like the projections above, and in
    // the transaction, so a failed run moves no context. Not gated on the
    // declaration: a source that declares no done-like set revives what an
    // older declaration archived.
    knobas_core::context::follow_status(
        &mut **tx,
        source_id,
        &knobas_core::payload::Declarations::empty()
            .with(source_id, per_item.payload_paths.clone()),
    )
    .await?;
    Ok(())
}

/// Hard-delete reconciliation for a full sync (interfaces §1, point 4), run
/// only over the kinds that declared `full_sync_exhaustive` **and** emitted
/// something this run -- see `run_locked`.
///
/// `$2` is that kind list, and it is why this is `i.kind = any($2)` rather
/// than a bare source filter: a source's budgeted kinds share the table with
/// its exhaustive ones, and a sweep that took the whole source would tombstone
/// every commit past `commits_per_repo` on every full sync (ADR-0003).
///
/// No `last_seen_at` column is needed, and adding one would be a second truth:
/// `ITEM_UPSERT` writes `synced_at = now()` on a row that changed and
/// `ITEM_STAMP` on every other row the run saw, and `now()` is the
/// **transaction** timestamp -- one value for every row this run saw. So
/// inside this very transaction, `synced_at < now()` is precisely "this run did not touch it".
/// (The M0 carry-over already records that property, as an accepted consequence
/// of long runs stamping every item with the run's start.)
///
/// Driven from `sync.item` rather than from `knobas.entity`: the mirror is
/// indexed by `(source_id, …)`, so this touches one source's rows instead of
/// scanning every entity knobas holds.
///
/// An item a refresh brought in within the last day, which no run has handed
/// yet, is spared ([`brought_in`], #3183): the walk may have read a listing that
/// lags behind it.
///
/// `deleted_at is null` keeps the **first** deletion's timestamp, exactly as
/// `ENTITY_UPSERT` does -- a tombstone restamped by every later run would
/// report a month-old deletion as fresh for ever -- and is also what makes
/// `swept` count *new* tombstones rather than every already-dead row. The
/// mirror row is left alone on purpose: the UI still renders the last-known
/// title of something that vanished upstream.
const SWEEP: &str = r#"
update knobas.entity e
   set deleted_at = now()
  from sync.item i
 where i.entity_id = e.id
   and i.source_id = $1
   and i.kind = any($2)
   and i.synced_at < now()
   and e.deleted_at is null
   and not exists (
         select 1 from sync.item_brought_in b
          where b.entity_id = i.entity_id and b.at > now() - interval '24 hours')
"#;

/// The [`Sink`] the engine hands to an adapter: buffers items and writes them
/// into the caller's transaction in batches.
///
/// Borrows the transaction rather than owning it so that [`run_once`] keeps the
/// commit -- a sink that could commit would let an adapter make a partial sync
/// durable by dropping it.
struct PgSink<'t, 'c> {
    tx: &'t mut Transaction<'c, Postgres>,
    /// The descriptor id, which is also the namespace every item must be in.
    source_id: String,
    /// The kinds the descriptor declared; nothing else may be emitted.
    kinds: HashSet<String>,
    buf: Vec<SyncItem>,
    /// Every entity id written this run, against whether its most recent write
    /// tombstoned it. Run-scoped rather than per-batch because the counts end
    /// up in a durable activity line, and an entity re-emitted in a later batch
    /// is still one row -- counting it twice would report 501 rows written for
    /// a source that has 500. One entry per distinct entity, so a very large
    /// source pays for this in memory; batching alone cannot dedupe a run.
    seen: HashMap<String, bool>,
    /// Every kind this run actually wrote a row of. The sweep's emptiness
    /// guard reads it: a kind absent from here emitted nothing, so this run
    /// proves nothing about what that kind still holds. A set rather than a
    /// count because that is the whole question -- "did anything of this kind
    /// arrive" -- and it is bounded by the descriptor's kind list, unlike
    /// `seen`.
    emitted: HashSet<String>,
    /// Every kind the adapter said it walked whole although it was handed a
    /// position (`Sink::walked_whole`, #2186). The sweep reads it as it
    /// reads `cursor.is_none()`, per kind.
    whole: HashSet<String>,
    /// The role data check (#1199), fed every item this run accepts, or
    /// `None` when the run does not judge roles.
    roles: Option<knobas_source::role::data::DataCheck>,
    upserted: u64,
    deleted: u64,
    /// How many rows the two upserts actually rewrote, `knobas.entity`'s and
    /// `sync.item`'s together: 0 when every row arrived as it is stored and
    /// was only stamped (#2189). A refresh of one item reads it to tell an
    /// unchanged item from a changed one (the TeamCity run fix, 2026-11-25).
    rewritten: u64,
    /// Live mirror copies expired on arrival (#2751): what this run changed
    /// though nothing was written for it, counted into the run's `swept`
    /// (#2770).
    expired: u64,
    /// Live items that arrived under a different kind and expired on arrival
    /// (`entity_id -> incoming_kind`, #3198): counted by the tombstone hold
    /// under their prior live kind.
    expired_reclassified: HashMap<String, String>,
    /// The last line the adapter said it left out (`Sink::left_out`, #2374).
    left_out: Option<String>,
    /// The items the mirror could not take (#3231).
    not_stored: not_stored::NotStored,
    /// The last line the adapter said of a position it cannot go on from
    /// (`Sink::position_refused`, #3145).
    position_refused: Option<String>,
    /// The kinds whose items get an empty title in `knobas.entity`
    /// (`KindInfo::title_stays_in_mirror`, ADR-0056).
    private_titles: HashSet<String>,
    /// The code keys handed over this run (`Sink::otp_key`), for the
    /// scheduler to keep in the keychain once the run commits.
    otp_keys: Vec<(String, knobas_source::passwords::OtpKey)>,
    /// Expiry on arrival (#2751): an item past its keep time is not written.
    /// It remembers the parents it refused for the run's own expiry (#3082).
    expiry: expiry::Enforce,
    /// The data check of the expiring kinds, fed every item this run
    /// accepts, or `None` when the run does not judge them.
    expiry_check: Option<knobas_source::expiry::ExpiryCheck>,
}

impl<'t, 'c> PgSink<'t, 'c> {
    fn new(
        tx: &'t mut Transaction<'c, Postgres>,
        source_id: String,
        kinds: HashSet<String>,
        roles: Option<knobas_source::role::data::DataCheck>,
    ) -> Self {
        Self {
            tx,
            source_id,
            kinds,
            buf: Vec::new(),
            seen: HashMap::new(),
            emitted: HashSet::new(),
            whole: HashSet::new(),
            roles,
            upserted: 0,
            deleted: 0,
            rewritten: 0,
            expired: 0,
            expired_reclassified: HashMap::new(),
            left_out: None,
            not_stored: not_stored::NotStored::default(),
            position_refused: None,
            private_titles: HashSet::new(),
            otp_keys: Vec::new(),
            expiry: expiry::Enforce::default(),
            expiry_check: None,
        }
    }

    /// Enforce expiry on arrival, and judge the expiring kinds' paths.
    fn with_expiry(
        mut self,
        expiry: expiry::Enforce,
        check: Option<knobas_source::expiry::ExpiryCheck>,
    ) -> Self {
        self.expiry = expiry;
        self.expiry_check = check;
        self
    }

    /// Give the items of `kinds` an empty title in `knobas.entity`.
    fn with_private_titles(mut self, kinds: HashSet<String>) -> Self {
        self.private_titles = kinds;
        self
    }

    /// Whether this item is this source's to emit, and addressable at all.
    fn check(&self, item: &SyncItem) -> Result<(), SourceError> {
        let id = item.entity.to_string();
        // `EntityRef::new` does not validate, so an adapter can hand us a blank
        // or unparseable key; the store would then hold an id nothing can
        // address. Round-tripping through `parse` is the same check the SPI's
        // contract battery makes.
        let parsed = EntityRef::parse(&id).map_err(|e| SourceError::Sink(e.to_string()))?;
        if parsed != item.entity {
            return Err(SourceError::Sink(format!(
                "entity {id:?} does not round-trip: namespace {:?} is not addressable",
                item.entity.namespace
            )));
        }
        if parsed.namespace != self.source_id {
            return Err(SourceError::Sink(format!(
                "source {:?} emitted {id} outside its namespace",
                self.source_id
            )));
        }
        // The UI renders this source's items from the kinds it declared, so an
        // item of an undeclared kind is one nothing knows how to show.
        if !self.kinds.contains(&item.kind) {
            return Err(SourceError::Sink(format!(
                "source {:?} emitted {id} of undeclared kind {:?}",
                self.source_id, item.kind
            )));
        }
        // ...and a kind knobas *owns* is not a source's to emit whatever its
        // descriptor claims. The sibling of the namespace guard above, and the
        // reason it is a second check rather than a widening of that one: the
        // namespace guard compares an item against the source id it was given,
        // so a source legitimately called `jira` passes it while emitting
        // `jira:x` of kind `note`. That is not a sweep hazard -- migration
        // `0006` is what makes that impossible, and it works on the id -- but
        // it is a mirrored row claiming to be the thing knobas owns, in the
        // launcher's note group, in `type:note`, and unwritable through any
        // note command.
        if knobas_core::entity::is_owned_kind(&item.kind) {
            return Err(SourceError::Sink(format!(
                "source {:?} emitted {id} of kind {:?}, which knobas owns and no source mirrors",
                self.source_id, item.kind
            )));
        }
        // The Passwords role fixes its records (ADR-0056): a payload with a
        // key beside them is where a secret would leak, so the run fails and
        // writes nothing. The message names the entity and the key, never a
        // value.
        if let Err(why) = knobas_source::passwords::check_payload(&item.kind, &item.payload) {
            return Err(SourceError::Sink(format!(
                "source {:?} emitted {id} of kind {:?} with a payload that is not its record: {why}",
                self.source_id, item.kind
            )));
        }
        Ok(())
    }

    /// Write everything buffered.
    ///
    /// Failures surface as [`SourceError::Sink`] from both call sites -- the
    /// adapter's mid-run flush and [`run_once`]'s final one -- so the same
    /// database failure is reported the same way wherever it happens. So does a
    /// run of which more than [`not_stored::AT_MOST`] items can't be stored
    /// (#3231): that many is not about an item.
    async fn flush(&mut self) -> Result<(), SourceError> {
        self.write_batch()
            .await
            .map_err(|e| SourceError::Sink(e.to_string()))?;
        match self.not_stored.line() {
            Some(line) if self.not_stored.count() > not_stored::AT_MOST => {
                Err(SourceError::Sink(line))
            }
            _ => Ok(()),
        }
    }

    /// One batch, and beside it the kept counts and expiry on arrival.
    ///
    /// It is written in one attempt ([`Self::write_attempt`]) under a savepoint.
    /// Where the database refuses something in it as too large to index, the
    /// batch is halved until the item stands alone, and that one is left out
    /// (#3231): one of 500 costs some nine refused attempts, and a batch that was
    /// too large only together is written in two. Any other failure is the run's.
    /// A run of more than 64 batches has more savepoints than PostgreSQL shows to
    /// readers: ADR-0075 has what that costs them.
    async fn write_batch(&mut self) -> Result<(), sqlx::Error> {
        if self.buf.is_empty() {
            return Ok(());
        }
        // Keyed by entity id, so an adapter that pushes the same entity twice
        // in one batch gets last-write-wins instead of Postgres' "ON CONFLICT
        // DO UPDATE command cannot affect row a second time". Ordered, so a
        // batch's writes have a stable order.
        let mut batch: BTreeMap<String, SyncItem> = self
            .buf
            .drain(..)
            .map(|item| (item.entity.to_string(), item))
            .collect();
        // The kinds' counts (#2828) move by what the batch's items held
        // before it and hold after it: written, tombstoned, raised from a
        // tombstone or expired on arrival, each is one of these.
        let moved: Vec<String> = batch.keys().cloned().collect();
        let shares = kind_count::Shares::before(self.tx, &self.source_id, &moved).await?;
        // A tombstone that says nothing the mirror doesn't is not written
        // (#3138).
        self.emitted.extend(
            self.expiry
                .drop_tombstones_of_nothing(self.tx, &mut batch)
                .await?,
        );
        // Expiry on arrival (#2751): an item past its keep time is not
        // written, nor one that leaves with a parent this run refused
        // (#3082). Its kind still arrived, for the sweep's emptiness guard.
        let arrived = self.expiry.arrived(self.tx, &mut batch).await?;
        self.emitted.extend(arrived.kinds);
        self.expired += arrived.expired;
        self.expired_reclassified.extend(arrived.reclassified);
        if arrived.expired > 0 {
            source_changed::stamp(self.tx, &self.source_id).await?;
        }
        // One left out earlier in the run that is gone now, or expired.
        for id in &moved {
            if batch.get(id).is_none_or(|item| item.deleted) {
                self.not_stored.settled(id);
            }
        }
        if batch.is_empty() {
            shares.settle(self.tx, &self.source_id, &moved).await?;
            return Ok(());
        }

        // The first half on top, so the items are written in the ids' order.
        let mut waiting = vec![batch];
        while let Some(mut batch) = waiting.pop() {
            sqlx::query("savepoint batch")
                .execute(&mut **self.tx)
                .await?;
            let refused = match self.write_attempt(&batch).await {
                Ok(()) => None,
                Err(error) if not_stored::too_large(&error) => {
                    sqlx::query("rollback to savepoint batch")
                        .execute(&mut **self.tx)
                        .await?;
                    Some(error)
                }
                Err(error) => return Err(error),
            };
            sqlx::query("release savepoint batch")
                .execute(&mut **self.tx)
                .await?;
            let Some(error) = refused else { continue };
            if batch.len() > 1
                && let Some(middle) = batch.keys().nth(batch.len() / 2).cloned()
            {
                let rest = batch.split_off(&middle);
                waiting.push(rest);
                waiting.push(batch);
                continue;
            }
            for (id, item) in batch {
                self.leave_out(id, item, &error).await?;
            }
            // The run fails for it, so the rest need not be tried.
            if self.not_stored.count() > not_stored::AT_MOST {
                break;
            }
        }
        shares.settle(self.tx, &self.source_id, &moved).await
    }

    /// Write `batch`: two array-valued upserts and the stamp of what they left
    /// alone. The sink's own counts move once all of it is in the transaction, so
    /// an attempt that is refused leaves none behind.
    async fn write_attempt(
        &mut self,
        batch: &BTreeMap<String, SyncItem>,
    ) -> Result<(), sqlx::Error> {
        let n = batch.len();
        let mut ids: Vec<&str> = Vec::with_capacity(n);
        let mut kinds = Vec::with_capacity(n);
        let mut titles = Vec::with_capacity(n);
        let mut bodies = Vec::with_capacity(n);
        let mut authors = Vec::with_capacity(n);
        let mut updated = Vec::with_capacity(n);
        let mut deleted = Vec::with_capacity(n);
        let mut payloads = Vec::with_capacity(n);
        let mut web_urls = Vec::with_capacity(n);
        let mut entity_titles = Vec::with_capacity(n);
        for (id, item) in batch {
            ids.push(id);
            // A kind whose title stays in the mirror is named by its id alone
            // where a backup or a share export can carry it (ADR-0056).
            entity_titles.push(if self.private_titles.contains(&item.kind) {
                ""
            } else {
                item.title.as_str()
            });
            kinds.push(item.kind.as_str());
            titles.push(item.title.as_str());
            bodies.push(item.body_text.as_str());
            authors.push(item.author.as_deref());
            updated.push(item.updated_at);
            deleted.push(item.deleted);
            payloads.push(&item.payload);
            web_urls.push(item.web_url.as_deref());
        }

        // The entity first: `sync.item.entity_id` references it.
        let entities: Vec<String> = sqlx::query_scalar(ENTITY_UPSERT)
            .bind(&ids)
            .bind(&kinds)
            .bind(&entity_titles)
            .bind(&updated)
            .bind(&deleted)
            .fetch_all(&mut **self.tx)
            .await?;
        let items = sqlx::query(ITEM_UPSERT)
            .bind(&ids)
            .bind(&kinds)
            .bind(&titles)
            .bind(&bodies)
            .bind(&authors)
            .bind(&updated)
            .bind(&payloads)
            .bind(&web_urls)
            .bind(&self.source_id)
            .execute(&mut **self.tx)
            .await?;
        // An entity rewritten where its mirror row arrived as it is stored
        // (a tombstone, or one lifted) is a change to the item all the same
        // (migration `0113`).
        if !entities.is_empty() {
            sqlx::query(ITEM_CHANGED)
                .bind(&entities)
                .execute(&mut **self.tx)
                .await?;
        }
        let rewritten = u64::try_from(entities.len()).unwrap_or(u64::MAX) + items.rows_affected();
        if rewritten > 0 {
            source_changed::stamp(self.tx, &self.source_id).await?;
        }
        sqlx::query(ITEM_STAMP)
            .bind(&ids)
            .execute(&mut **self.tx)
            .await?;

        // Counted only once the rows are actually in the transaction.
        self.rewritten += rewritten;
        for (id, tombstoned) in ids.iter().zip(&deleted) {
            self.count(id, *tombstoned);
            self.not_stored.settled(id);
            if !*tombstoned {
                self.expired_reclassified.remove(*id);
            }
        }
        self.emitted.extend(kinds.into_iter().map(str::to_owned));
        Ok(())
    }

    /// Leave out the one item the database refused (#3231). The copy the mirror
    /// holds stays and is stamped as seen, so neither the sweep nor the tombstone
    /// hold takes it for gone, and its kind arrived. An item handed as deleted
    /// needs nothing of what it holds: its copy is tombstoned by its id.
    async fn leave_out(
        &mut self,
        id: String,
        item: SyncItem,
        why: &sqlx::Error,
    ) -> Result<(), sqlx::Error> {
        let held: bool =
            sqlx::query_scalar("select exists (select 1 from sync.item where entity_id = $1)")
                .bind(&id)
                .fetch_one(&mut **self.tx)
                .await?;
        if item.deleted && held {
            let gone = sqlx::query(
                "update knobas.entity set deleted_at = now() where id = $1 and deleted_at is null",
            )
            .bind(&id)
            .execute(&mut **self.tx)
            .await?
            .rows_affected();
            if gone > 0 {
                sqlx::query(ITEM_CHANGED)
                    .bind(std::slice::from_ref(&id))
                    .execute(&mut **self.tx)
                    .await?;
                source_changed::stamp(self.tx, &self.source_id).await?;
            }
            self.rewritten += gone;
            self.count(&id, true);
        }
        sqlx::query(ITEM_STAMP)
            .bind(std::slice::from_ref(&id))
            .execute(&mut **self.tx)
            .await?;
        self.emitted.insert(item.kind);
        if !item.deleted {
            tracing::warn!(
                source_id = self.source_id,
                id = not_stored::shown(&id),
                %why,
                "the database can't index an item, which is not stored"
            );
            self.not_stored.too_large(id);
        }
        Ok(())
    }

    /// Fold one written row into the run's counts, at most once per entity.
    fn count(&mut self, id: &str, tombstoned: bool) {
        if let Some(was) = self.seen.get_mut(id) {
            // Same entity again in a later batch: it is still one row, but the
            // later write decides whether that row is now a tombstone.
            if *was != tombstoned {
                *was = tombstoned;
                if tombstoned {
                    self.deleted += 1;
                } else {
                    self.deleted -= 1;
                }
            }
            return;
        }
        self.seen.insert(id.to_owned(), tombstoned);
        self.upserted += 1;
        if tombstoned {
            self.deleted += 1;
        }
    }
}

/// `knobas.entity`: identity, kind, title, and the deletion tombstone.
///
/// The left join reads the row this upsert is about to replace, which is what
/// lets both timestamps keep their history:
///
/// * `updated_at` keeps the stored value when the source does not say when the
///   item changed (`SyncItem::updated_at` is `None`), instead of restamping it
///   to `now()` on every run and making an untouched item look freshly edited.
///   Only a genuinely new row falls back to `now()`.
/// * `deleted_at` keeps the *first* deletion's timestamp rather than being
///   restamped by every later run, and is cleared when the item comes back --
///   sources do resurrect things, and a stale tombstone would hide a live
///   entity.
///
/// A row whose every column would be written back as it is stored is left out
/// of the insert, so a re-sync of an unchanged item writes nothing here
/// (#2189).
///
/// Reading the old row and writing the new one is only atomic because
/// [`run_once`] holds the source's advisory lock: same-source runs cannot
/// interleave, and no other source may write this namespace.
const ENTITY_UPSERT: &str = r#"
with incoming as (
  select *
    from unnest($1::text[], $2::text[], $3::text[], $4::timestamptz[], $5::bool[])
         as t(id, kind, title, updated_at, deleted)
)
insert into knobas.entity (id, kind, title, updated_at, deleted_at, expired)
select i.id, i.kind, i.title,
       coalesce(i.updated_at, old.updated_at, now()),
       case when i.deleted then coalesce(old.deleted_at, now()) end,
       i.deleted and coalesce(old.expired, false)
  from incoming i
       left join knobas.entity old on old.id = i.id
 where old.id is null
    or (old.kind, old.title, old.updated_at, old.deleted_at, old.expired) is distinct from
       (i.kind, i.title, coalesce(i.updated_at, old.updated_at),
        case when i.deleted then coalesce(old.deleted_at, now()) end,
        i.deleted and coalesce(old.expired, false))
    on conflict (id) do update set
       kind       = excluded.kind,
       title      = excluded.title,
       updated_at = excluded.updated_at,
       deleted_at = excluded.deleted_at,
       expired    = excluded.expired
returning id
"#;

/// `sync.item`: when the row last changed (migration `0113`) for the items
/// whose entity [`ENTITY_UPSERT`] rewrote. A row [`ITEM_UPSERT`] wrote has
/// it already, by its trigger; the rest are a tombstone set or lifted on a
/// row whose own columns arrived as they are stored.
const ITEM_CHANGED: &str = r#"
update sync.item
   set changed_at = now()
 where entity_id = any($1::text[])
   and changed_at <> now()
"#;

/// `sync.item`: the mirror, refreshed wholesale. `synced_at` is when this run
/// saw the item; `item_updated_at` is when the source says it changed.
///
/// `item_updated_at` keeps the stored value when the source does not say, for
/// the same reason and by the same left join as `knobas.entity.updated_at`:
/// the two columns hold the same fact, and a mirror whose timestamp disagreed
/// with its entity's on identical input would be a trap for anything reading
/// either. It stays null only while the source has never dated the item --
/// unlike the entity's, which is `not null` and falls back to `now()` on a
/// genuinely new row.
///
/// `web_url` is refreshed wholesale like the title, **not** coalesced like
/// `item_updated_at`: an adapter that stops reporting a URL is reporting that
/// there is no page, and the two timestamps coalesce only because they hold the
/// same fact as `knobas.entity.updated_at`.
///
/// **A row whose stored columns already hold what arrived is left out** and
/// only stamped, by [`ITEM_STAMP`] (#2189): a rewrite of `sync.item` adds an
/// entry to every one of its indexes, the two GIN indexes one per term, and
/// costs a re-sync of an unchanged mirror what a first sync costs, while the
/// stamp of `synced_at` alone is a heap-only update (migration `0064` leaves
/// half of each page free for it).
const ITEM_UPSERT: &str = r#"
with incoming as (
  select *
    from unnest($1::text[], $2::text[], $3::text[], $4::text[], $5::text[],
                $6::timestamptz[], $7::jsonb[], $8::text[])
         as t(id, kind, title, body_text, author, item_updated_at, payload, web_url)
)
insert into sync.item
       (entity_id, source_id, kind, title, body_text, author, item_updated_at,
        synced_at, payload, web_url)
select i.id, $9, i.kind, i.title, i.body_text, i.author,
       coalesce(i.item_updated_at, old.item_updated_at), now(), i.payload, i.web_url
  from incoming i
       left join sync.item old on old.entity_id = i.id
 where (old.source_id, old.kind, old.title, old.body_text, old.author,
        old.item_updated_at, old.payload, old.web_url) is distinct from
       ($9, i.kind, i.title, i.body_text, i.author,
        coalesce(i.item_updated_at, old.item_updated_at), i.payload, i.web_url)
    on conflict (entity_id) do update set
       source_id       = excluded.source_id,
       kind            = excluded.kind,
       title           = excluded.title,
       body_text       = excluded.body_text,
       author          = excluded.author,
       item_updated_at = excluded.item_updated_at,
       synced_at       = excluded.synced_at,
       payload         = excluded.payload,
       web_url         = excluded.web_url
"#;

/// `sync.item`: this run saw every row of the batch, so each gets the run's
/// `synced_at` -- what the sweep (`SWEEP`) reads "this run saw it" from. A row
/// [`ITEM_UPSERT`] wrote has it already; the rest are the rows it left alone
/// because nothing in them changed, or because the item that arrived could not be
/// stored (#3231). Only `synced_at` is set, so no vector is written (`0117`'s
/// trigger fires on its own columns), and where the row's page has room for its
/// next version (migration `0064`) no index entry is added either (#2189).
const ITEM_STAMP: &str = r#"
update sync.item
   set synced_at = now()
 where entity_id = any($1::text[])
   and synced_at <> now()
"#;

#[async_trait::async_trait]
impl Sink for PgSink<'_, '_> {
    /// Buffer one item, writing a full batch through as it fills.
    ///
    /// # Errors
    ///
    /// [`SourceError::Sink`] -- the only channel the SPI gives a sink -- if the
    /// item is not this source's to emit, or if the write failed. Either way
    /// the adapter must propagate it and abandon the sync, which rolls the
    /// whole run back.
    ///
    /// Not for what the database can't hold of one item (#3231): a NUL and a date
    /// it doesn't know are taken out here, and an item that can't be stored is
    /// left out and named ([`not_stored`]).
    async fn item(&mut self, mut item: SyncItem) -> Result<(), SourceError> {
        self.check(&item)?;
        if not_stored::holds_nul(&item.entity.key) {
            let id = item.entity.to_string();
            tracing::warn!(
                source_id = self.source_id,
                id = not_stored::shown(&id),
                "an item's id holds a NUL, so the item is not stored"
            );
            self.not_stored.nul_in_id(id);
            self.emitted.insert(item.kind);
            return Ok(());
        }
        not_stored::repair(&mut item);
        if let Some(roles) = &mut self.roles {
            roles.observe(&item.kind, &item.payload);
        }
        if let Some(check) = &mut self.expiry_check {
            check.observe(&item.kind, &item.payload);
        }
        self.buf.push(item);
        if self.buf.len() >= BATCH {
            self.flush().await?;
        }
        Ok(())
    }

    /// Kept for the sweep (`run_locked`), which alone decides what it
    /// licenses: a kind the descriptor does not declare exhaustive, or that
    /// emitted nothing, is not swept whatever the adapter says.
    async fn walked_whole(&mut self, kind: &str) {
        self.whole.insert(kind.to_owned());
    }

    /// Kept for the source's credential health (#2374), and for the hold of a held
    /// run (#3249): the last line wins. Without a NUL, which no column can hold: a
    /// hold that can't be stored leaves nothing to accept.
    async fn left_out(&mut self, why: &str) {
        self.left_out = Some(why.replace('\0', ""));
    }

    /// Kept for `run_locked`, which alone decides what follows from it
    /// (#3145): nothing with no hold, or on a walk that succeeds.
    async fn position_refused(&mut self, why: &str) {
        self.position_refused = Some(why.replace('\0', ""));
    }

    /// Kept in memory for the run, never written here: the scheduler hands
    /// them to the keychain once the run has committed (ADR-0056).
    async fn otp_key(&mut self, entity: &EntityRef, key: knobas_source::passwords::OtpKey) {
        self.otp_keys.push((entity.to_string(), key));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Nothing can leave a kind that had nothing live, at either threshold.
    #[test]
    fn a_kind_with_nothing_live_is_never_held() {
        assert!(!HoldAt::AnyItem.holds(1, 0));
        assert!(!HoldAt::MostOfAKind.holds(12, 0));
    }

    #[test]
    fn a_source_id_must_be_usable_as_a_namespace() {
        check_source_id("jira").unwrap();
        check_source_id("uptime-kuma").unwrap();
        for bad in ["", "   ", "jira:eu", ":", "CTX"] {
            assert!(check_source_id(bad).is_err(), "{bad:?} should be refused");
        }
        // Iterated rather than spelled out again: the engine has to refuse
        // every namespace knobas keeps, including any added later.
        for reserved in knobas_core::entity::RESERVED_NAMESPACES {
            assert!(
                check_source_id(reserved).is_err(),
                "{reserved:?} should be refused"
            );
        }
    }

    fn unit_item(source_id: &str, n: usize) -> SyncItem {
        SyncItem {
            entity: EntityRef::new(source_id, &format!("U-{n}")),
            kind: "ticket".to_owned(),
            title: format!("unit {n}"),
            body_text: String::new(),
            author: None,
            updated_at: None,
            payload: serde_json::json!({}),
            web_url: None,
            deleted: false,
        }
    }

    async fn mirrored(tx: &mut Transaction<'_, Postgres>, source_id: &str) -> i64 {
        let (rows,): (i64,) = sqlx::query_as("select count(*) from sync.item where source_id = $1")
            .bind(source_id)
            .fetch_one(&mut **tx)
            .await
            .unwrap();
        rows
    }

    /// A full batch is written **while the adapter is still syncing**, not
    /// saved up until it returns.
    ///
    /// Everything else about batching rests on this: the run-scoped counters
    /// only differ from per-batch ones once a boundary has been crossed
    /// mid-run, and the rollback test is vacuous unless rows really were
    /// written before the failure. Driving the sink directly is the only way
    /// to observe the moment, because the transaction it writes into is
    /// invisible from any other connection and gone by the time `run_once`
    /// returns.
    #[tokio::test]
    async fn a_full_batch_is_written_while_the_adapter_is_still_running() {
        let pool = knobas_db::test_util::test_pool().await;
        knobas_db::migrate::run(&pool).await.unwrap();
        let source_id = format!("unit-{}", uuid::Uuid::new_v4());

        let mut tx = pool.begin().await.unwrap();
        let mid_run = {
            let kinds = HashSet::from(["ticket".to_owned()]);
            let mut sink = PgSink::new(&mut tx, source_id.clone(), kinds, None);
            for n in 0..BATCH {
                sink.item(unit_item(&source_id, n)).await.unwrap();
            }
            assert!(
                sink.buf.is_empty(),
                "a full batch must be flushed, not left buffered"
            );
            assert_eq!(sink.upserted, BATCH as u64);
            // Read back through the sink's own transaction: the adapter has not
            // returned and nothing has committed.
            mirrored(sink.tx, &source_id).await
        };
        assert_eq!(
            mid_run, BATCH as i64,
            "the batch must already be in the transaction"
        );

        // ...and it is still only in the transaction.
        tx.rollback().await.unwrap();
        let (after,): (i64,) =
            sqlx::query_as("select count(*) from sync.item where source_id = $1")
                .bind(&source_id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(after, 0);
    }

    fn a_password_entry(source_id: &str) -> SyncItem {
        use knobas_source::passwords;
        passwords::entry_item(
            passwords::EntryHead {
                source: source_id.to_owned(),
                key: "e1".to_owned(),
                title: "payout-service database user".to_owned(),
                updated_at: None,
            },
            &passwords::EntryRecord {
                username: Some("payout_svc".to_owned()),
                can_read: true,
                ..passwords::EntryRecord::default()
            },
        )
    }

    /// ADR-0056: an item of a kind whose title stays in the mirror has an
    /// empty title in `knobas.entity`, which every backup and share export
    /// carries, and its title in `sync.item`, which none does.
    #[tokio::test]
    async fn a_password_entrys_title_stays_in_the_mirror() {
        let pool = knobas_db::test_util::test_pool().await;
        knobas_db::migrate::run(&pool).await.unwrap();
        let source_id = format!("unit-{}", uuid::Uuid::new_v4().simple());
        let kind = knobas_source::passwords::ENTRY_KIND.to_owned();
        let mut tx = pool.begin().await.unwrap();
        {
            let kinds = HashSet::from([kind.clone()]);
            let mut sink = PgSink::new(&mut tx, source_id.clone(), kinds.clone(), None)
                .with_private_titles(kinds);
            sink.item(a_password_entry(&source_id)).await.unwrap();
            sink.flush().await.unwrap();
        }
        let id = format!("{source_id}:e1");
        let (entity_title,): (String,) =
            sqlx::query_as("select title from knobas.entity where id = $1")
                .bind(&id)
                .fetch_one(&mut *tx)
                .await
                .unwrap();
        let (mirror_title,): (String,) =
            sqlx::query_as("select title from sync.item where entity_id = $1")
                .bind(&id)
                .fetch_one(&mut *tx)
                .await
                .unwrap();
        tx.rollback().await.unwrap();
        assert_eq!(entity_title, "", "the title reached knobas.entity");
        assert_eq!(mirror_title, "payout-service database user");
    }

    /// ADR-0056: an entry whose payload carries anything beside its record
    /// is refused before it is buffered, naming the entity and the key, so
    /// the run fails and writes nothing.
    #[tokio::test]
    async fn an_entry_with_a_key_beside_its_record_is_refused() {
        let pool = knobas_db::test_util::test_pool().await;
        knobas_db::migrate::run(&pool).await.unwrap();
        let source_id = format!("unit-{}", uuid::Uuid::new_v4().simple());
        let kind = knobas_source::passwords::ENTRY_KIND.to_owned();
        let mut tx = pool.begin().await.unwrap();
        let mut leaked = a_password_entry(&source_id);
        leaked.payload["Password"] = serde_json::json!("hunter2");
        let refused = {
            let kinds = HashSet::from([kind]);
            let mut sink = PgSink::new(&mut tx, source_id.clone(), kinds, None);
            let refused = sink.item(leaked).await.unwrap_err();
            assert!(sink.buf.is_empty(), "the refused item was buffered");
            refused
        };
        tx.rollback().await.unwrap();
        let SourceError::Sink(message) = refused else {
            panic!("refused as {refused:?}, not as a sink error");
        };
        assert!(message.contains(&format!("{source_id}:e1")), "{message}");
        assert!(message.contains("Password"), "{message}");
        assert!(
            !message.contains("hunter2"),
            "the refusal quotes the value: {message}"
        );
    }
}
