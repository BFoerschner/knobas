//! The per-run log the diagnostics view reads (`knobas.sync_run`).
//!
//! Deliberately not the activity stream: §2a is the user-facing record of what
//! happened to their *work*, carries no durations, and `run_once` writes no
//! line at all for a run that changed nothing. Diagnostics needs exactly the
//! runs §2a drops -- the failures and the no-ops -- and the scheduler needs the
//! last outcome to compute backoff (interfaces §1, §8 P7).

use crate::{SyncError, SyncReport};

knobas_core::closed_vocabulary! {
    /// Why a run happened: the `trigger` of a `knobas.sync_run` row, which
    /// the diagnostics list labels a run with.
    ///
    /// - `schedule`: the scheduler's interval elapsed.
    /// - `manual`: the user's *Sync now*.
    /// - `first_run`: the first sync after a source was added (the wake
    ///   after *Add a source*). The first-run wizard that drew a progress bar
    ///   over it went in ux31; a source's page watches it with `watch_sync`.
    /// - `backfill`: a deliberate cursor-less run that widens the payload of
    ///   items an incremental would never re-fetch (#32), and is **forbidden
    ///   to reconcile**: ratified non-sweeping by Björn 2026-08-28, because
    ///   the way a cursor-less run goes wrong produces no error -- a
    ///   credential that quietly loses sight of a project answers with a
    ///   smaller corpus and a 200, and a sweeping backfill would read that as
    ///   "those items are gone". So unlike every other cursor-less run it
    ///   *cannot* have swept anything; its `swept` is only what expired
    ///   (ADR-0068, #2770). Its own spelling because logged as `manual` it
    ///   would be indistinguishable from *Sync now*, and when a suspicious
    ///   `swept` count needs explaining, this spelling is what rules the
    ///   sweep out.
    ///
    /// Stored in `knobas.sync_run.trigger`, whose `sync_run_trigger_chk`
    /// allows exactly these spellings -- as last defined, which is 0004 for
    /// this vocabulary and 0002 for `SyncOutcome`.
    ///
    /// The triggers are documented here and not on each variant because the
    /// generated TypeScript (`app/src/lib/ipc/generated/sources.ts`) carries a
    /// type's and a field's doc but not a variant's (#1325).
    #[derive(ts_rs::TS)]
    #[ts(export_to = "sources.ts")]
    pub enum SyncTrigger {
        Schedule => "schedule",
        Manual => "manual",
        FirstRun => "first_run",
        Backfill => "backfill",
    }
}

knobas_core::closed_vocabulary! {
    /// How a run ended.
    ///
    /// Stored in `knobas.sync_run.outcome`, whose `sync_run_outcome_chk`
    /// allows exactly these spellings. The scheduler's backoff branches on it,
    /// so a variant the constraint does not know about is not a display bug:
    /// the `UPDATE` that closes the run is refused, `settle` logs and swallows
    /// that (it must not mask the run's own failure), and the row never closes.
    #[derive(ts_rs::TS)]
    #[ts(export_to = "sources.ts")]
    pub enum SyncOutcome {
        Ok => "ok",
        Unauthorized => "unauthorized",
        Unreachable => "unreachable",
        Error => "error",
    }
}

impl SyncOutcome {
    /// Whether this outcome advances the backoff ladder.
    ///
    /// `Unauthorized` does not: P7 gives it **no automatic retry**, because
    /// only a human can fix a rejected credential, and a source that retries
    /// one on a timer is a source that gets an account locked out. `Ok` does
    /// not either, obviously -- it clears the ladder instead.
    #[must_use]
    pub fn backs_off(self) -> bool {
        matches!(self, SyncOutcome::Unreachable | SyncOutcome::Error)
    }

    /// Classify a failed run.
    ///
    /// The same three-way split [`backs_off`](Self::backs_off) reads:
    /// `Unreachable` and `Error` are retried with an increasing delay,
    /// `Unauthorized` never is -- it needs a human (interfaces §8 P7). Defined
    /// here, once, so the log and the backoff cannot disagree about what a
    /// failure was.
    #[must_use]
    pub fn of(error: &SyncError) -> Self {
        match error {
            SyncError::Source(knobas_source::SourceError::Unauthorized { .. }) => {
                SyncOutcome::Unauthorized
            }
            // A run held for tombstoning most of a kind (#2702) is most
            // likely a credential the product now answers as a guest, and
            // only a person can tell that from a real removal: no retry on a
            // timer, and the row asks for the credential or the accept.
            SyncError::Held(_) => SyncOutcome::Unauthorized,
            SyncError::Source(
                knobas_source::SourceError::Unreachable(_)
                | knobas_source::SourceError::Unconfirmed { .. },
            ) => SyncOutcome::Unreachable,
            _ => SyncOutcome::Error,
        }
    }
}

/// The coarse state one source's syncing is in -- the `sync:state` payload
/// (interfaces §2.3).
///
/// **Coarse by rule.** Roadmap §4: events are not for throughput. At most a
/// handful of these per run -- a transition each -- and per-item progress goes
/// on a [`Channel`](crate::progress::ProgressSink) and nowhere else.
///
/// Lives here rather than in [`scheduler`](crate::scheduler) because the log is
/// what it is read out of: `status_for` builds one from `knobas.sync_run` plus
/// `knobas.source_config`, and the scheduler re-exports it.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "sources.ts")]
pub struct SourceSyncStatus {
    pub source_id: String,
    /// Whether a run is in flight right now.
    pub running: bool,
    /// The run this status is about: the one in flight, or -- once
    /// [`running`](Self::running) is false -- the last one to finish, which is
    /// the run [`last_outcome`](Self::last_outcome) describes. `None` only for
    /// a source that has never run.
    ///
    /// That is the **listing's** answer, which is all `status_for` can give:
    /// it is about the source. On a `sync:state` **event** it is stronger --
    /// the run that event is about, whatever else the source has open (#304).
    pub run_id: Option<i64>,
    /// When the run this status is about started -- set **while
    /// [`running`](Self::running)**, and `None` once that run is over. The
    /// TypeScript mirror says the same thing in its own units ("RFC 3339,
    /// while `running`"), and `scheduler::state_of_run` relies on it: a
    /// terminal emit carries the run's time in
    /// [`last_finished_at`](Self::last_finished_at) rather than here (#304).
    pub started_at: Option<chrono::DateTime<chrono::Utc>>,
    /// When the last run that finished, finished.
    pub last_finished_at: Option<chrono::DateTime<chrono::Utc>>,
    pub last_outcome: Option<SyncOutcome>,
    /// When the scheduler will run this source next: last finish + interval,
    /// clamped up by [`backoff_until`](Self::backoff_until). **Derived, never
    /// stored** (ruling P7). `None` while a run is in flight, and for a source
    /// that is disabled or needs a human -- a countdown to a run that will
    /// never start is a lie the sources view would render.
    pub next_run_at: Option<chrono::DateTime<chrono::Utc>>,
    /// `knobas.source_config.backoff_until` -- how long a failing source is
    /// held off for. Never set by a 401 (P7).
    pub backoff_until: Option<chrono::DateTime<chrono::Utc>>,
    /// Whether the run [`last_outcome`](Self::last_outcome) describes wrote
    /// anything to the mirror: its `upserted`, `deleted` or `swept` count is
    /// above zero (#759). `None` while no run of the source has finished.
    ///
    /// What a listener that re-reads the mirror after a run keys on, so a run
    /// that changed nothing costs it nothing. **An over-approximation, in the
    /// safe direction**: `upserted` counts an item re-written unchanged, so
    /// `true` may be a run that moved nothing, but `false` never hides a run
    /// that did.
    pub last_changed: Option<bool>,
}

impl SourceSyncStatus {
    /// A run has just been recorded and is about to execute.
    #[must_use]
    pub fn started(source_id: &str, run_id: i64) -> Self {
        Self {
            source_id: source_id.to_owned(),
            running: true,
            run_id: Some(run_id),
            started_at: Some(chrono::Utc::now()),
            last_finished_at: None,
            last_outcome: None,
            next_run_at: None,
            backoff_until: None,
            last_changed: None,
        }
    }

    /// A run has ended, one way or the other.
    #[must_use]
    pub fn finished(source_id: &str, run_id: i64, outcome: SyncOutcome) -> Self {
        Self {
            source_id: source_id.to_owned(),
            running: false,
            run_id: Some(run_id),
            started_at: None,
            last_finished_at: Some(chrono::Utc::now()),
            last_outcome: Some(outcome),
            next_run_at: None,
            backoff_until: None,
            last_changed: None,
        }
    }
}

/// What a finished run wrote, in the log's own units.
#[derive(Debug, Clone, Default)]
pub struct RunCounts {
    pub upserted: i64,
    pub deleted: i64,
    /// Rows the full-sync sweep tombstoned, plus the items the run expired
    /// (below) -- `SyncReport::swept`. The sweep adds zero for an
    /// incremental run; rows of a kind that did not declare
    /// `full_sync_exhaustive`, or that emitted nothing this run, never enter
    /// it.
    ///
    /// **Not per adapter.** ADR-0003 moved the gate onto the kind, so there is
    /// no answer of the form "this source is not exhaustive" any more: one
    /// Gitea run sweeps its repos and branches while sparing its commits and
    /// prs, and *can* contribute a non-zero count here. Only can -- this
    /// counts rows actually tombstoned, so it is 0 unless a repository or
    /// branch really did vanish, and 0 by construction for the incremental
    /// runs that are almost all of them (`run_once`, *Limitations*, case 3).
    /// A zero here is the normal reading, not evidence the gate is broken.
    ///
    /// Since #2770 it also counts the items the run expired (ADR-0068),
    /// which any run may do, a backfill included.
    pub swept: i64,
    pub cursor_after: Option<String>,
}

impl RunCounts {
    /// The counts a successful [`SyncReport`] carries.
    #[must_use]
    pub fn of(report: &SyncReport) -> Self {
        Self {
            upserted: i64::try_from(report.upserted).unwrap_or(i64::MAX),
            deleted: i64::try_from(report.deleted).unwrap_or(i64::MAX),
            swept: i64::try_from(report.swept).unwrap_or(i64::MAX),
            cursor_after: Some(report.cursor.clone()),
        }
    }
}

impl RunCounts {
    /// How much this run changed. Zero means the source had nothing new, which
    /// is what keeps a five-minute schedule from writing 288 activity lines a
    /// day per source.
    #[must_use]
    pub fn touched(&self) -> i64 {
        self.upserted
            .saturating_add(self.deleted)
            .saturating_add(self.swept)
    }
}

/// The whole verdict on one finished run: how it ended, what it wrote, and why
/// it did not.
///
/// One value rather than three parallel arguments to [`finish`], because the
/// scheduler passes the same verdict to the log, to the credential health and
/// to the backoff, and three call sites reading three loose arguments is how
/// they come to disagree about what happened.
#[derive(Debug, Clone)]
pub struct RunResult {
    pub outcome: SyncOutcome,
    pub counts: RunCounts,
    /// The failure's message, or `None` for a run that succeeded.
    pub error: Option<String>,
    /// What a run that succeeded said it left out, and why
    /// (`Sink::left_out`, #2374). Not logged: it is the source's `ok` health
    /// detail.
    pub left_out: Option<String>,
    /// Whether the run dropped a hold the reader accepted in its own commit
    /// (`SyncReport::spent_hold`): the scheduler tells the health, which the
    /// state alone may not move.
    pub spent_hold: bool,
}

/// The message a run the quit interrupted is logged with, and the one thing
/// that tells its row from a failure (#1629).
///
/// A message rather than an outcome of its own: `outcome` is a checked column
/// and an IPC type, and what a cancellation has to change is the ladder, not
/// how the diagnostics view names the run. It stays an `error` there.
pub const CANCELLED_MESSAGE: &str = "cancelled: knobas is shutting down";

/// What a run that stood aside for a landed write's read-back is logged with,
/// ahead of the write's id (ADR-0031 as amended 2026-11-24, the pr-state
/// fix): knobas stopped it so the write's item is read back at once, and the
/// run after the write starts again from the same position. Like
/// [`CANCELLED_MESSAGE`], it says nothing about the source.
pub const STOOD_ASIDE_PREFIX: &str = "stood aside: a landed write's read-back went first, write ";

/// What a run knobas' own rate limit stopped is logged with, ahead of the
/// failure's own message, and the one thing that tells its row from a
/// failure the source caused (#1980).
///
/// Written only by the scheduler, and only when
/// [`knobas_http::watch_local_quota`] says a send inside the sync stopped on
/// the quota: never read off the failure's message, which an adapter writes.
/// A prefix rather than an outcome of its own, for the reason
/// [`CANCELLED_MESSAGE`] is a message: what it changes is the ladder, not
/// how the diagnostics view names the run.
pub const LOCAL_QUOTA_PREFIX: &str = "stopped on knobas' own rate limit, not the source: ";

impl RunResult {
    /// The verdict for a run the user's quit interrupted.
    ///
    /// Logged as an error rather than silently dropped: the diagnostics view
    /// is where "why is there a gap in my sync history" gets answered.
    #[must_use]
    pub fn cancelled() -> RunResult {
        RunResult {
            outcome: SyncOutcome::Error,
            counts: RunCounts::default(),
            error: Some(CANCELLED_MESSAGE.to_owned()),
            left_out: None,
            spent_hold: false,
        }
    }

    /// The verdict for a run that stood aside for write `write_id`'s
    /// read-back ([`STOOD_ASIDE_PREFIX`]).
    #[must_use]
    pub fn stood_aside(write_id: i64) -> RunResult {
        RunResult {
            outcome: SyncOutcome::Error,
            counts: RunCounts::default(),
            error: Some(format!("{STOOD_ASIDE_PREFIX}{write_id}")),
            left_out: None,
            spent_hold: false,
        }
    }

    /// Whether this is [`cancelled`](Self::cancelled)'s verdict, or
    /// [`stood_aside`](Self::stood_aside)'s: a run knobas or the reader
    /// stopped, which says nothing about the source (spec #1618, ruling A8).
    #[must_use]
    pub fn was_cancelled(&self) -> bool {
        self.outcome == SyncOutcome::Error
            && self.error.as_deref().is_some_and(|error| {
                error == CANCELLED_MESSAGE || error.starts_with(STOOD_ASIDE_PREFIX)
            })
    }

    /// Whether knobas' own rate limit stopped this run
    /// ([`LOCAL_QUOTA_PREFIX`]): a wait knobas imposed, which says nothing
    /// about the source (#1980).
    #[must_use]
    pub fn stopped_on_local_quota(&self) -> bool {
        self.outcome == SyncOutcome::Error
            && self
                .error
                .as_deref()
                .is_some_and(|error| error.starts_with(LOCAL_QUOTA_PREFIX))
    }
}

/// Open a run and return its id.
///
/// Written before the adapter is touched, so a run that hangs or crashes is
/// still visible -- `finished_at is null` is what "running" means, and
/// `sync_run_running_idx` is the index for it.
///
/// # Errors
///
/// [`sqlx::Error`] if the insert fails.
pub async fn start(
    pool: &sqlx::PgPool,
    source_id: &str,
    trigger: SyncTrigger,
) -> Result<i64, sqlx::Error> {
    let (id,): (i64,) = sqlx::query_as(
        "insert into knobas.sync_run (source_id, trigger) values ($1, $2) returning id",
    )
    .bind(source_id)
    .bind(trigger.as_str())
    .fetch_one(pool)
    .await?;
    Ok(id)
}

/// Relabel an open run as a [`SyncTrigger::Backfill`], for a run the scheduler
/// turned into one after it started (#889: the run that records a discovered
/// field id re-reads its source from the top). The trigger and the mode must
/// never disagree, so the log says what the run did.
///
/// # Errors
///
/// [`sqlx::Error`] if the update fails.
pub async fn relabel_as_backfill(pool: &sqlx::PgPool, run_id: i64) -> Result<(), sqlx::Error> {
    sqlx::query("update knobas.sync_run set trigger = $2 where id = $1 and finished_at is null")
        .bind(run_id)
        .bind(SyncTrigger::Backfill.as_str())
        .execute(pool)
        .await?;
    Ok(())
}

/// Close a run.
///
/// # Errors
///
/// [`sqlx::Error`] if the update fails. Callers on a *failure* path must not
/// let this mask the failure they are reporting -- log it and return the
/// original error.
pub async fn finish(
    pool: &sqlx::PgPool,
    run_id: i64,
    result: &RunResult,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "update knobas.sync_run
            set finished_at = now(), outcome = $2, upserted = $3, deleted = $4,
                swept = $5, error = $6, cursor_after = $7
          where id = $1",
    )
    .bind(run_id)
    .bind(result.outcome.as_str())
    .bind(result.counts.upserted)
    .bind(result.counts.deleted)
    .bind(result.counts.swept)
    .bind(result.error.as_deref())
    .bind(result.counts.cursor_after.as_deref())
    .execute(pool)
    .await?;
    Ok(())
}

/// How many runs per source the log keeps, at least.
///
/// Older ones are pruned after a finished run, unless they finished inside
/// [`KEEP_WINDOW_SECS`]: the log is a diagnostic, not an archive, and a
/// five-minute schedule would otherwise reach 288 rows per source per day for
/// ever.
pub const KEEP_RUNS: i64 = 200;

/// A run that finished this recently is kept whatever the count says: a source
/// polled every 20 s makes 4,320 runs a day, and yesterday's are the ones
/// diagnosis wants. Whichever of this and [`KEEP_RUNS`] keeps more wins.
pub const KEEP_WINDOW_SECS: i64 = 24 * 60 * 60;

/// One row of the sync log, as the diagnostics view reads it.
#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
#[ts(export_to = "sources.ts")]
pub struct SyncRunRow {
    pub id: i64,
    pub source_id: String,
    pub trigger: SyncTrigger,
    pub started_at: chrono::DateTime<chrono::Utc>,
    /// `None` while the run is in flight -- which is what "running" means.
    pub finished_at: Option<chrono::DateTime<chrono::Utc>>,
    pub outcome: Option<SyncOutcome>,
    pub upserted: i64,
    pub deleted: i64,
    /// Rows the full-sync sweep tombstoned, and the items the run expired
    /// (ADR-0068, #2770): [`RunCounts::swept`].
    pub swept: i64,
    pub error: Option<String>,
    pub cursor_after: Option<String>,
}

impl SyncRunRow {
    /// Whether this run wrote anything to the mirror: upserted, deleted or
    /// swept a row -- what [`SourceSyncStatus::last_changed`] says about it
    /// (#759). `scheduler`'s `STATUS` statement spells the same sum in SQL.
    #[must_use]
    pub fn changed(&self) -> bool {
        self.upserted + self.deleted + self.swept > 0
    }
}

/// Parse a stored `trigger`.
///
/// Anything unrecognised reads as [`SyncTrigger::Schedule`]: a row written by
/// a newer knobas must not break the diagnostics list. Read through the codec
/// `closed_vocabulary!` generates off `ALL`, so a variant is readable the
/// moment it is writable.
fn trigger_from_db(raw: &str) -> SyncTrigger {
    raw.parse().unwrap_or(SyncTrigger::Schedule)
}

/// Parse a stored `outcome`. As [`trigger_from_db`], defaulting to
/// [`SyncOutcome::Error`] -- an outcome this version cannot name is not a
/// success, and must not clear a backoff ladder.
pub(crate) fn outcome_from_db(raw: &str) -> SyncOutcome {
    raw.parse().unwrap_or(SyncOutcome::Error)
}

#[derive(sqlx::FromRow)]
struct RawRun {
    id: i64,
    source_id: String,
    trigger: String,
    started_at: chrono::DateTime<chrono::Utc>,
    finished_at: Option<chrono::DateTime<chrono::Utc>>,
    outcome: Option<String>,
    upserted: i64,
    deleted: i64,
    swept: i64,
    error: Option<String>,
    cursor_after: Option<String>,
}

impl From<RawRun> for SyncRunRow {
    fn from(r: RawRun) -> Self {
        SyncRunRow {
            id: r.id,
            source_id: r.source_id,
            trigger: trigger_from_db(&r.trigger),
            started_at: r.started_at,
            finished_at: r.finished_at,
            outcome: r.outcome.as_deref().map(outcome_from_db),
            upserted: r.upserted,
            deleted: r.deleted,
            swept: r.swept,
            error: r.error,
            cursor_after: r.cursor_after,
        }
    }
}

/// Every column the readers below select, named. Never `select *` -- the
/// project rule, and here it also keeps the column list in one place instead of
/// in three statements that drift.
const RUN_COLUMNS: &str = "id, source_id, trigger, started_at, finished_at, outcome,
                           upserted, deleted, swept, error, cursor_after";

/// The `limit` newest runs, newest first -- every source, or one.
///
/// One statement for both cases: `$1 is null` makes the filter optional without
/// building SQL. Ordered by `(started_at desc, id desc)`, which is
/// `sync_run_source_idx`'s order for the filtered read; `id` breaks ties so two
/// runs started in the same microsecond still have a stable order.
///
/// # Errors
/// [`sqlx::Error`] if the query fails.
pub async fn list(
    pool: &sqlx::PgPool,
    source_id: Option<&str>,
    limit: i64,
) -> Result<Vec<SyncRunRow>, sqlx::Error> {
    let sql = format!(
        "select {RUN_COLUMNS} from knobas.sync_run
          where ($1::text is null or source_id = $1)
          order by started_at desc, id desc
          limit $2"
    );
    let rows: Vec<RawRun> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(source_id)
        .bind(limit)
        .fetch_all(pool)
        .await?;
    Ok(rows.into_iter().map(Into::into).collect())
}

/// One run by id, or `None` if the log no longer carries it.
///
/// The read behind ADR-0005's synthesised ending: a caller that attaches to a
/// run which has already finished is told how it ended, and this row is where
/// "how it ended" is recorded. By id and not "the newest for this source",
/// because the caller was handed an id and it is *that* run it is owed an
/// answer about -- and because [`prune`] can have taken the row away, which is
/// what the `None` is for.
///
/// # Errors
/// [`sqlx::Error`] if the query fails.
pub async fn get(pool: &sqlx::PgPool, run_id: i64) -> Result<Option<SyncRunRow>, sqlx::Error> {
    let sql = format!("select {RUN_COLUMNS} from knobas.sync_run where id = $1");
    let row: Option<RawRun> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(run_id)
        .fetch_optional(pool)
        .await?;
    Ok(row.map(Into::into))
}

/// The newest **finished** run for a source -- what
/// [`SourceSyncStatus::last_outcome`] reads.
///
/// `finished_at is not null` is load-bearing here, unlike in the schedule's
/// lateral: this is a `limit 1` over an ordering, not a `max()`, so an open run
/// really would shadow the finished one underneath it and the status strip
/// would go blank for the duration of every sync.
///
/// # Errors
/// [`sqlx::Error`] if the query fails.
pub async fn last_finished(
    pool: &sqlx::PgPool,
    source_id: &str,
) -> Result<Option<SyncRunRow>, sqlx::Error> {
    let sql = format!(
        "select {RUN_COLUMNS} from knobas.sync_run
          where source_id = $1 and finished_at is not null
          order by started_at desc, id desc limit 1"
    );
    let row: Option<RawRun> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(source_id)
        .fetch_optional(pool)
        .await?;
    Ok(row.map(Into::into))
}

/// [`last_finished`] for each of `source_ids`, in one statement: the rows of
/// the sources that have a finished run, in no order.
///
/// The sources list asked [`last_finished`] once per source, a round trip
/// each on every read of the list (the query audit of 2026-11-12). The
/// statement is that read's, run per id inside one, so each row is the row
/// the single read answers: `tests/it/run_log.rs` holds the two together.
///
/// # Errors
/// [`sqlx::Error`] if the query fails.
pub async fn last_finished_of(
    pool: &sqlx::PgPool,
    source_ids: &[String],
) -> Result<Vec<SyncRunRow>, sqlx::Error> {
    let sql = format!(
        "select r.* from unnest($1::text[]) as s(id)
          cross join lateral (
            select {RUN_COLUMNS} from knobas.sync_run
             where source_id = s.id and finished_at is not null
             order by started_at desc, id desc limit 1) r"
    );
    let rows: Vec<RawRun> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(source_ids)
        .fetch_all(pool)
        .await?;
    Ok(rows.into_iter().map(Into::into).collect())
}

/// How many **finished** runs there have been since the last successful one --
/// the rung of P7's backoff ladder, derived rather than stored.
///
/// A counter column would be a second truth that a crashed process, a manual
/// sync or a pruned log immediately falsifies. A run still in flight is
/// excluded: a slow source is not a failing one, and counting it would double
/// the backoff of a source that is merely taking its time.
///
/// So is a run the quit cancelled ([`CANCELLED_MESSAGE`], #1629): the reader
/// stopped it, and a large first sync quit twice would otherwise climb the
/// ladder for nothing the source did.
///
/// So is a run that stood aside for a landed write ([`STOOD_ASIDE_PREFIX`]).
///
/// And so is a run knobas' own rate limit stopped ([`LOCAL_QUOTA_PREFIX`],
/// #1980): the source was not asked, so the next failure it does cause
/// waits the rung it would have without the stop.
///
/// # Errors
/// [`sqlx::Error`] if the query fails.
pub async fn failures_since_last_ok(
    pool: &sqlx::PgPool,
    source_id: &str,
) -> Result<i64, sqlx::Error> {
    let (n,): (i64,) = sqlx::query_as(
        "select count(*)
           from knobas.sync_run
          where source_id = $1
            and finished_at is not null
            and error is distinct from $2
            and not coalesce(starts_with(error, $3), false)
            and not coalesce(starts_with(error, $4), false)
            and id > coalesce((select max(id) from knobas.sync_run
                                where source_id = $1 and outcome = 'ok'), 0)",
    )
    .bind(source_id)
    .bind(CANCELLED_MESSAGE)
    .bind(LOCAL_QUOTA_PREFIX)
    .bind(STOOD_ASIDE_PREFIX)
    .fetch_one(pool)
    .await?;
    Ok(n)
}

/// Keep one source's newest `keep` runs **or** those finished within the last
/// `window_secs` seconds, whichever keeps more; return how many went.
///
/// A `not in` over a bounded subquery rather than an id-arithmetic trick: the
/// keep set is at most a few hundred ids, `sync_run_source_idx` serves the
/// ordering, and "keep these, delete the rest" is what the sentence says.
///
/// # Errors
/// [`sqlx::Error`] if the delete fails.
pub async fn prune(
    pool: &sqlx::PgPool,
    source_id: &str,
    keep: i64,
    window_secs: i64,
) -> Result<u64, sqlx::Error> {
    let done = sqlx::query(
        "delete from knobas.sync_run
          where source_id = $1
            and not (finished_at > now() - $3 * interval '1 second')
            and id not in (
                  select id from knobas.sync_run
                   where source_id = $1
                   order by started_at desc, id desc
                   limit $2)",
    )
    .bind(source_id)
    .bind(keep)
    .bind(window_secs)
    .execute(pool)
    .await?;
    Ok(done.rows_affected())
}

/// Close every run left open by a process that is no longer running.
///
/// Called once at scheduler start, before the first tick. Nothing in a killed
/// process can close its own row, so an open row outlives it and makes
/// `sync_status` report a source as running for ever, and the diagnostics view
/// carry a run that never ended. Uses `sync_run_running_idx`.
///
/// **Whole-database, deliberately**: knobas runs one scheduler per profile, and
/// at the moment this is called no run of this process exists yet, so every
/// open row is by definition abandoned. That is also why it must run *before*
/// the first tick -- afterwards it would close live runs.
///
/// `coalesce(error, …)` rather than an overwrite: a run that recorded why it
/// was struggling before the process died keeps that, which is the more useful
/// half of the diagnosis.
///
/// # Errors
/// [`sqlx::Error`] if the update fails.
pub async fn reconcile_abandoned(pool: &sqlx::PgPool) -> Result<u64, sqlx::Error> {
    let done = sqlx::query(
        "update knobas.sync_run
            set finished_at = now(),
                outcome = $1,
                error = coalesce(error, 'interrupted: knobas exited while this run was in flight')
          where finished_at is null",
    )
    .bind(SyncOutcome::Error.as_str())
    .execute(pool)
    .await?;
    Ok(done.rows_affected())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The wire spelling is the stored spelling, for both enums: the columns
    /// are plain `text` with the vocabulary in a comment (migration 0002), so
    /// nothing but this keeps a serialized outcome and a written one the same
    /// string.
    #[test]
    fn the_wire_spellings_are_the_stored_spellings() {
        for trigger in SyncTrigger::ALL {
            assert_eq!(
                serde_json::to_value(trigger).unwrap(),
                serde_json::json!(trigger.as_str()),
                "{trigger:?}"
            );
        }
        for outcome in SyncOutcome::ALL {
            assert_eq!(
                serde_json::to_value(outcome).unwrap(),
                serde_json::json!(outcome.as_str()),
                "{outcome:?}"
            );
        }
    }

    /// **Every variant is a spelling the migrations' CHECK allows, and every
    /// spelling it allows is a variant.**
    ///
    /// Reads the *effective* constraint, not 0002's: a later migration may
    /// redefine one (0004 does, adding `backfill`), and 0002 can never be
    /// edited to match -- sqlx checksums applied migrations, so an edit fails
    /// startup on every existing database. The last migration that names a
    /// constraint is therefore the one in force, and pinning this test to 0002
    /// would have made it assert a schema no database has.
    ///
    /// Driven by `ALL`, which the `closed_vocabulary!` macro generates from
    /// the same list as the variants -- so a variant cannot be added without
    /// reaching this test. Adding `SyncOutcome::Cancelled` fails here rather
    /// than at the `UPDATE` that closes a run, which is the failure that
    /// matters: `runner` logs and swallows a failed `finish`, so the row would
    /// simply never close and the diagnostics view would show a run that is
    /// still going, for ever.
    ///
    /// Both directions, because "the constraint allows a spelling nothing can
    /// produce" is dead vocabulary that the next reader has to reason about.
    #[test]
    fn the_vocabularies_are_exactly_what_the_migration_allows() {
        // Ordered oldest-first, so the last hit for a constraint wins.
        let migrations = [
            include_str!("../../knobas-db/migrations/0002_m1_cockpit.sql"),
            include_str!("../../knobas-db/migrations/0003_link_origin.sql"),
            include_str!("../../knobas-db/migrations/0004_backfill_trigger.sql"),
        ];

        for (constraint, spellings) in [
            (
                "sync_run_trigger_chk",
                SyncTrigger::ALL
                    .iter()
                    .map(|t| t.as_str())
                    .collect::<Vec<_>>(),
            ),
            (
                "sync_run_outcome_chk",
                SyncOutcome::ALL
                    .iter()
                    .map(|o| o.as_str())
                    .collect::<Vec<_>>(),
            ),
        ] {
            // `check (...)` only. Not load-bearing today and deliberately
            // kept: 0004's `add` follows its `drop`, so `rfind` already picks
            // the right line and dropping this clause leaves the test green.
            // It earns its place on the day a migration *ends* on a `drop
            // constraint` -- that line names the constraint and lists no
            // spellings, so without it this would report "the constraint
            // allows none" instead of the real problem.
            let line = migrations
                .iter()
                .flat_map(|migration| migration.lines())
                .rfind(|line| line.contains(constraint) && line.contains("check ("))
                .unwrap_or_else(|| panic!("{constraint} is defined by no migration"));

            for spelling in &spellings {
                assert!(
                    line.contains(&format!("'{spelling}'")),
                    "{spelling:?} is a variant but {constraint} does not allow it: {line}"
                );
            }
            // And nothing the enum cannot produce.
            let allowed = line.matches('\'').count() / 2;
            assert_eq!(
                allowed,
                spellings.len(),
                "{constraint} lists {allowed} spellings but the enum has {}: {line}",
                spellings.len()
            );
        }
    }

    /// The classification the backoff reads. `Unauthorized` is the one
    /// that must never be retried, so it is the one that must never be
    /// swallowed into `Error`.
    #[test]
    fn a_failure_is_classified_by_what_the_adapter_said() {
        use knobas_source::SourceError;

        let cases = [
            (SourceError::unauthorized(), SyncOutcome::Unauthorized),
            (
                SourceError::Unreachable("dns".to_owned()),
                SyncOutcome::Unreachable,
            ),
            (
                SourceError::protocol("bad json".to_owned()),
                SyncOutcome::Error,
            ),
            (SourceError::Sink("rejected".to_owned()), SyncOutcome::Error),
        ];
        for (error, expected) in cases {
            let described = format!("{error:?}");
            assert_eq!(
                SyncOutcome::of(&SyncError::Source(error)),
                expected,
                "{described}"
            );
        }

        // Not the adapter's failure at all: a statement the engine issued.
        assert_eq!(
            SyncOutcome::of(&SyncError::BadSourceId {
                id: "jira:eu".to_owned(),
                reason: "contains ':'",
            }),
            SyncOutcome::Error
        );
    }

    /// The stored-value readers, both directions and both defaults.
    ///
    /// The defaults are the point. `outcome_from_db` falling back to
    /// [`SyncOutcome::Ok`] instead of [`SyncOutcome::Error`] would make a row
    /// this version cannot name read as a *success* -- which clears the
    /// backoff ladder, so a source failing with an outcome written by a newer
    /// knobas would be retried at full rate for ever. That mutant survived the
    /// first round of this PR because nothing asserted the fallback; it is the
    /// same shape `config::auth_state_from_db` already had a test for.
    #[test]
    fn a_stored_value_round_trips_and_an_unrecognised_one_degrades_safely() {
        for outcome in SyncOutcome::ALL {
            assert_eq!(outcome_from_db(outcome.as_str()), *outcome);
        }
        for trigger in SyncTrigger::ALL {
            assert_eq!(trigger_from_db(trigger.as_str()), *trigger);
        }

        // An outcome this version cannot name is **not** a success.
        for unknown in ["cancelled", "written_by_a_newer_knobas", ""] {
            assert_eq!(
                outcome_from_db(unknown),
                SyncOutcome::Error,
                "{unknown:?} must not read as a success: it would clear the \
                 backoff ladder"
            );
            assert!(
                outcome_from_db(unknown).backs_off()
                    || outcome_from_db(unknown) == SyncOutcome::Unauthorized,
                "an unnameable outcome must still be a failure"
            );
        }

        // A trigger this version cannot name is cosmetic -- it only labels a
        // row in the diagnostics list -- so it degrades to the commonest one
        // rather than refusing to list the run at all.
        for unknown in ["webhook", "written_by_a_newer_knobas", ""] {
            assert_eq!(trigger_from_db(unknown), SyncTrigger::Schedule);
        }
    }

    /// **Every count, to its own column.** The M0 `runner` tests asserted these
    /// exact values; deleting that path took the assertions with it, and
    /// swapping `deleted` for `swept` -- or handing back a cursor the run never
    /// returned -- then survived both crates' suites, because everything
    /// downstream only checked `upserted > 10` and `cursor_after.is_some()`.
    ///
    /// Values are all different on purpose: `1, 2, 3` would let two of the
    /// three swaps through.
    #[test]
    fn the_counts_a_report_carries_land_in_their_own_fields() {
        let counts = RunCounts::of(&SyncReport {
            source_id: "mock".to_owned(),
            upserted: 21,
            deleted: 4,
            swept: 7,
            cursor: r#"{"v":1,"n":9}"#.to_owned(),
            left_out: None,
            otp_keys: crate::RunOtpKeys::default(),
            spent_hold: false,
        });
        assert_eq!(counts.upserted, 21);
        assert_eq!(counts.deleted, 4);
        assert_eq!(counts.swept, 7);
        assert_eq!(
            counts.cursor_after.as_deref(),
            Some(r#"{"v":1,"n":9}"#),
            "the log records the position the run actually returned"
        );
        assert_eq!(counts.touched(), 32, "and `touched` is their sum");
    }

    /// A `u64` the log's `i64` columns cannot hold clamps rather than wrapping
    /// into a negative count.
    #[test]
    fn an_impossible_count_clamps_instead_of_going_negative() {
        let counts = RunCounts::of(&SyncReport {
            source_id: "mock".to_owned(),
            upserted: u64::MAX,
            deleted: 0,
            swept: 0,
            cursor: String::new(),
            left_out: None,
            otp_keys: crate::RunOtpKeys::default(),
            spent_hold: false,
        });
        assert_eq!(counts.upserted, i64::MAX);
        assert!(counts.touched() >= 0, "a count never reads as negative");
    }

    /// A run that opened and never closed is what `finished_at is null` means,
    /// and the diagnostics view renders it as *running*. Both halves in one
    /// test, because the interesting thing is the transition between them.
    #[tokio::test]
    async fn a_run_is_open_until_it_is_finished() {
        let pool = knobas_db::test_util::test_pool().await;
        knobas_db::migrate::run(&pool).await.unwrap();
        let source_id = format!("run-log-{}", uuid::Uuid::new_v4());

        let run_id = start(&pool, &source_id, SyncTrigger::FirstRun)
            .await
            .unwrap();
        let open: (String, Option<String>, Option<String>) = sqlx::query_as(
            "select trigger, outcome, error from knobas.sync_run
              where id = $1 and finished_at is null",
        )
        .bind(run_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(open, ("first_run".to_owned(), None, None));

        finish(
            &pool,
            run_id,
            &RunResult {
                outcome: SyncOutcome::Unauthorized,
                counts: RunCounts {
                    upserted: 3,
                    deleted: 1,
                    swept: 2,
                    cursor_after: Some("c-9".to_owned()),
                },
                error: Some("401".to_owned()),
                left_out: None,
                spent_hold: false,
            },
        )
        .await
        .unwrap();

        let closed: (String, i64, i64, i64, Option<String>, Option<String>) = sqlx::query_as(
            "select outcome, upserted, deleted, swept, error, cursor_after
               from knobas.sync_run where id = $1 and finished_at is not null",
        )
        .bind(run_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(
            closed,
            (
                "unauthorized".to_owned(),
                3,
                1,
                2,
                Some("401".to_owned()),
                Some("c-9".to_owned())
            )
        );
    }
}
