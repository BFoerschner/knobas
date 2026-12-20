//! The write queue's flush loop -- **the one place knobas calls
//! `Source::write`** (issue #42).
//!
//! `knobas_core::write_queue` owns the rows; this owns what happens to them.
//! The split is forced: `knobas-source` depends on `knobas-core`, so the store
//! cannot see the SPI, and the flush loop has to live in a crate that sees
//! both. This is that crate.
//!
//! ## The choke point
//!
//! Application code never calls `Source::write`. It calls [`submit`], which
//! queues the write and then tries it; everything after that is this module's
//! business. A queue that can be bypassed is not a queue, so the rule is
//! enforced rather than documented: `tests/it/write_choke_point.rs` reads the
//! tree and fails if a second call site appears.
//!
//! ## What the loop guarantees
//!
//! * **Ordering is per entity, not global.** One entity's writes go in the
//!   order they were queued; a stalled write blocks its own successors and
//!   nothing else. Different entities and different sources never wait on one
//!   another. `knobas_core::write_queue::due` is where that lives -- it hands
//!   out the oldest pending write of each entity and no more.
//! * **Nothing is sent over a target that moved.** Immediately before each
//!   write, the target is re-read and re-projected; if it differs from the
//!   snapshot taken when the write was queued, the write is *held* instead.
//! * **A held write is terminal until the user acts.** No timeout, no
//!   auto-apply, no auto-discard. Nothing in this module could express one --
//!   [`due`](knobas_core::write_queue::due) does not return held rows, so a
//!   held write is invisible to the loop by construction rather than by a rule
//!   the loop has to remember.
//! * **A refusal is not a blip.** ADR-0004's structured status on
//!   `SourceError` is what separates a fault that will pass from one that will
//!   not; only the first is retried.
//! * **Every state change writes one activity line**, through
//!   `knobas_core::activity::record` -- the single activity writer.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use knobas_core::activity;
use knobas_core::delivery::Projection;
use knobas_core::entity::EntityRef;
use knobas_core::payload::KindPaths;
use knobas_core::write_queue::{self as store, QueuedWrite, WaitReason, WriteState};
use knobas_http::LocalQuota;
use knobas_source::{Source, SourceDescriptor, SourceError, WriteOp, WriteReceipt};

use crate::config;
use crate::scheduler::{RunFailure, SchedulerDeps};

/// Who the activity stream credits a queued write to.
///
/// `"user"`, not `"sync:<id>"`: a write is something a person did, and the
/// scheduler reads its own status-bar line back by `actor = 'sync:<id>'`
/// (`emit_latest_activity`), so borrowing that actor would have a flushed
/// comment impersonate the source's last sync.
const ACTOR: &str = "user";

/// Why a flush could not even begin.
///
/// Deliberately **not** a new `SyncError` variant: `From<SyncError> for
/// IpcError` lives in `crates/knobas-app/src/error.rs`, which §10.8 freezes,
/// and a new arm there would make this a frozen-surface change for no gain.
/// Every variant here decomposes into a type that already has a mapping.
#[derive(Debug, thiserror::Error)]
pub enum FlushError {
    #[error("source {0:?} is not configured")]
    NotConfigured(String),
    /// The queue's own store failed.
    #[error(transparent)]
    Store(#[from] knobas_core::CoreError),
    #[error("database: {0}")]
    Db(#[from] sqlx::Error),
}

/// Whether a fault will pass on its own, and under which name it waits.
///
/// This is ADR-0004's distinction put to work, and it is the difference
/// between an interruption and a data loss:
///
/// * `Unauthorized` -- the credential was refused, or there is none. It passes
///   when a human re-enters one, so the write waits rather than dying.
/// * `Unreachable` -- the server did not answer. It passes on its own.
/// * `Protocol` **with a server-fault status** (408 timeout, 429 rate limit,
///   5xx) -- the source is having a moment, not refusing the operation.
///   `knobas-http` has already retried these for a write that may be sent
///   twice, so reaching here means the moment is lasting; waiting is still
///   right. A write sent once (`Request::no_retry`, #1122) was asked once,
///   and a `503` or `429` says the source turned it away, so it too waits.
/// * `Unconfirmed` -- a write sent once reached the source and was never
///   answered (#1125). [`attempt`] holds it before it asks here, unless its
///   delivery says a resend is harmless; for those, and for an adapter
///   [`build`] that
///   failed with it, it is `Unreachable`.
/// * `Protocol` **with no status, when knobas' own rate limit held the
///   request** before it was sent (`held_on`, #1729) -- nothing reached
///   the source, so nothing was refused. It passes on its own, like an
///   unreachable source. The error alone cannot say so: a status-less
///   `Protocol` is also a fault an adapter raised itself, so the mark comes
///   from [`knobas_http::watch_local_quota`] around the call, never from the
///   message.
/// * anything else -- the source refused *this write*. A 400, a 404, a 422, or
///   a fault knobas raised itself. Retrying it forever would be pretending a
///   permanent answer is a temporary one, which is what story 19 forbids.
///
/// `Moved` waits on neither: [`attempt`] holds the write before it asks here
/// (#822), and it is listed only so this match stays exhaustive.
fn retryable(error: &SourceError, held_on: Option<&LocalQuota>) -> Option<WaitReason> {
    match error {
        SourceError::Unauthorized { .. } => Some(WaitReason::Unauthorized),
        SourceError::Unreachable(_) | SourceError::Unconfirmed { .. } => {
            Some(WaitReason::Unreachable)
        }
        SourceError::Protocol {
            status: Some(status),
            ..
        } if *status == 408 || *status == 429 || *status >= 500 => Some(WaitReason::Unreachable),
        SourceError::Protocol { status: None, .. } if held_on.is_some() => {
            Some(WaitReason::Unreachable)
        }
        SourceError::Protocol { .. } | SourceError::Sink(_) | SourceError::Moved { .. } => None,
    }
}

/// Queue an outbound write, then try to deliver it at once.
///
/// **The one way to ask knobas to write to a source.** Even a write that will
/// obviously succeed is queued first: one path means the queue is always the
/// record of what was asked for, and a write that lands is simply one that
/// settles milliseconds later. A "send it directly if the source is up" fast
/// path would be a second write path, which ADR-0006 is explicit there is not.
///
/// The try reaches this write's entity, in queue order, and nothing else the
/// source owes ([`flush_entity_of`], #1797).
///
/// The returned row is the write **as queued**, before the attempt -- read it
/// back with `knobas_core::write_queue::get` for the outcome. That is the
/// honest shape: the caller asked to queue a write and that is what happened,
/// and a UI that reported "sent" from this return value would be reporting a
/// hope.
///
/// # Errors
///
/// [`FlushError::Store`] or [`FlushError::Db`] if the queue's own writes fail.
/// A source that cannot take the write is **not** an error here -- that is the
/// entire point.
pub async fn submit(
    deps: &SchedulerDeps,
    source_id: &str,
    op: WriteOp,
) -> Result<QueuedWrite, FlushError> {
    let queued = queue(deps, source_id, op).await?;
    // Try it now. A failure here is the queue working, not the call failing.
    flush_entity(deps, &queued).await?;
    Ok(queued)
}

/// Queue an outbound write **without trying to deliver it**, and hand back the
/// row.
///
/// [`submit`] is this plus a flush, and is what almost everything wants. This
/// half exists on its own for one caller and one reason: **nothing may be sent
/// to a source before knobas' own record of it exists.**
///
/// The worklog is that caller (issue #280). It keeps a local copy of what it
/// sent, and the copy is also what marks the blocks it covers as spent -- so a
/// crash in the gap between the send and the copy would leave a worklog on the
/// ticket with no trace of it here and the same afternoon offered for logging
/// again. `submit` has that gap by construction; this half plus
/// [`flush_entity_of`] does not.
///
/// The pair is therefore: `queue`, write the local record against this row's
/// id, then [`flush_entity_of`]. A crash between them leaves a pending write and
/// a copy that says so -- which is the ordinary state of every worklog logged
/// while Jira is down, and the next flush finishes it.
///
/// **The id Jira answers with is a separate problem and is solved separately**
/// (`knobas_core::write_queue::sent`): the settle records it on the queue row
/// as well as on the copy, so a flush the scheduler happens to run first
/// cannot lose it.
///
/// **Not a second write path.** Nothing here reaches a source: the flush loop
/// is still the only thing that calls `Source::write`, and a row queued and
/// never flushed by its caller is picked up by the next flush of that source
/// like any other pending write.
///
/// # Errors
///
/// As [`submit`].
pub async fn queue(
    deps: &SchedulerDeps,
    source_id: &str,
    op: WriteOp,
) -> Result<QueuedWrite, FlushError> {
    let checked = check(deps, source_id, &op, &[]).await?;
    let mut queued = queue_checked(deps, vec![checked]).await?;
    Ok(queued.remove(0))
}

/// A write that [`check`] passed, with the snapshot it is queued with: not a
/// row yet. [`queue_checked`] makes it one.
#[derive(Debug, Clone)]
pub struct Checked {
    source_id: String,
    entity: EntityRef,
    op: &'static str,
    payload: serde_json::Value,
    snapshot: serde_json::Value,
    /// Whether its target was an entity as it was checked. One that isn't is no
    /// fault where the write is made in a place ([`about_an_item`]).
    known: bool,
}

/// Whether `op` says something of its target, as a comment or an edit does,
/// rather than making something in a place: a project a ticket is made in, or a
/// page's address, need not be entities. A write of the first sort about an item
/// that is gone (#3138) would be kept under a name nobody can read.
fn about_an_item(op: &WriteOp) -> bool {
    op.address().is_none()
        && op.delivery().projection != knobas_core::delivery::Projection::Liveness
}

/// [`queue`]'s first half (#2797): whether `op` can be queued at all, and the
/// snapshot of its target it is queued with, **without writing a row**. Split
/// from the insert so a bulk checks every write before it queues any.
///
/// `earlier` are the writes the same command queues ahead of this one,
/// checked and not yet rows. A write queued after them alone would count
/// them among its own target's moves and edits on their way (ADR-0054), so
/// its `after` adds theirs here: a bulk's second write to one target is not
/// held by the landing of its first.
///
/// # Errors
///
/// [`FlushError::NotConfigured`] for an op whose target is not an entity id,
/// [`FlushError::Store`] with [`CoreError::Gone`](knobas_core::CoreError::Gone)
/// for one about an item that is not there, [`FlushError::Store`] or
/// [`FlushError::Db`] if a read fails.
pub async fn check(
    deps: &SchedulerDeps,
    source_id: &str,
    op: &WriteOp,
    earlier: &[Checked],
) -> Result<Checked, FlushError> {
    let entity = EntityRef::parse(op.target()).map_err(|e| {
        // An op whose target is not an entity id cannot be ordered or held
        // against anything. It is knobas' own bug, not a source fault.
        FlushError::NotConfigured(e.to_string())
    })?;
    let payload = serde_json::to_value(op).map_err(|e| FlushError::NotConfigured(e.to_string()))?;
    let ahead: Vec<&serde_json::Value> = earlier
        .iter()
        .filter(|write| write.entity == entity)
        .map(|write| &write.payload)
        .collect();
    let known: bool =
        sqlx::query_scalar("select exists (select 1 from knobas.entity where id = $1)")
            .bind(entity.to_string())
            .fetch_one(&deps.pool)
            .await?;
    if !known && about_an_item(op) {
        return Err(knobas_core::CoreError::Gone(entity.to_string()).into());
    }
    let snapshot = snapshot(deps, op, &entity, &payload, None, &ahead).await?;
    Ok(Checked {
        source_id: source_id.to_owned(),
        entity,
        op: op.identifier(),
        payload,
        snapshot,
        known,
    })
}

/// [`queue`]'s second half (#2797): the writes [`check`] passed, queued in
/// the order given **in one transaction**, so all are queued or none is,
/// then each announced as *queued* on its own, as [`queue`] announces one.
/// Each is its own row against its own target: its order, its hold, its
/// withdrawal and its send are as for any write.
///
/// # Errors
///
/// [`FlushError::Store`] or [`FlushError::Db`] if the queue's own writes
/// fail, with [`CoreError::Gone`](knobas_core::CoreError::Gone) for a target
/// that expired and was deleted since it was checked (#3138); nothing is then
/// queued.
pub async fn queue_checked(
    deps: &SchedulerDeps,
    writes: Vec<Checked>,
) -> Result<Vec<QueuedWrite>, FlushError> {
    let mut tx = deps.pool.begin().await?;
    let mut queued = Vec::with_capacity(writes.len());
    for write in writes {
        if write.known {
            knobas_core::hold::hold_one(&mut tx, &write.entity.to_string()).await?;
        }
        queued.push(
            store::queue(
                &mut *tx,
                &write.source_id,
                &write.entity,
                write.op,
                write.payload,
                write.snapshot,
            )
            .await?,
        );
    }
    tx.commit().await?;
    for write in &queued {
        announce(deps, "queued", write).await;
    }
    Ok(queued)
}

/// Flush every source that owes something: the scheduler's flush task, on
/// every tick.
///
/// One source's failure never stops another's: each is flushed on its own and
/// its errors are logged rather than raised, which is what story 21 asks for
/// -- one broken credential must not stop everything. Sequential rather than
/// concurrent, deliberately: the queue is small, and each source's writes take
/// its own lock anyway (see [`gate`]). The scheduler runs it on a task of its
/// own, so however long it takes, nobody's sync waits.
///
/// A source whose health needs a human -- the credential was refused, or
/// there is none -- is skipped whole, the test `Scheduler::trigger_all` makes
/// before a sync (#1628). That is a cheap first filter, not the rule: a Kuma
/// write can be refused while its sync is healthy (the account is a second
/// credential), so what keeps a refused write from going again is
/// [`owed`], read per row.
///
/// It stops between writes once the quit has begun (#1629, spec #1618 ruling
/// A7), as every flush does ([`Quit`](crate::scheduler::Quit), #1924).
/// Between writes and not inside one. A write already on the wire is let
/// finish, so its `sent` lands; `Scheduler::shutdown`'s grace is what bounds
/// it, and a write its abort cuts is held as one the source may have
/// ([`hold_cut`], #1932). No later write is started.
pub async fn flush_all(deps: &SchedulerDeps) {
    flush_every(deps, Pass::Owed).await;
}

/// *Flush now* from the queue panel (#1628): one source, or every source when
/// `source_id` is `None`, sending each head write **once, whatever it is
/// waiting on** -- a refused credential, the ladder after an unreachable
/// server. It is a person saying "try it", so nothing is skipped for the
/// source's health either.
///
/// Once per press: only the first pass ignores the waits. A write that fails
/// again is recorded as waiting and is not sent again by the passes that
/// follow, nor by the tick.
///
/// # Errors
///
/// As [`flush_source`], for one source. Every source's errors are logged, as
/// [`flush_all`]'s are.
pub async fn flush_now(deps: &SchedulerDeps, source_id: Option<&str>) -> Result<(), FlushError> {
    match source_id {
        Some(id) => flush(deps, id, Pass::Now, Reach::Source).await,
        None => {
            flush_every(deps, Pass::Now).await;
            Ok(())
        }
    }
}

/// Which head writes a pass sends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pass {
    /// Those [`owed`] says are due: the tick, a submit, a release.
    Owed,
    /// Every one, once: *Flush now*.
    Now,
}

/// Which of a source's head writes a flush looks at.
#[derive(Clone, Copy, Debug)]
enum Reach<'w> {
    /// Every entity's: the flush task, *Flush now*, [`flush_source`].
    Source,
    /// One entity's, the entity of the write a submit, an amend or *Send
    /// mine anyway* is for ([`flush_entity_of`], #1797).
    ///
    /// The source takes one write at a time, and the flush task holds it for
    /// one write, not a pass (#1629). A flush that reached the whole source
    /// would take turns with the task through every write it owes, which on
    /// an unreachable source is one send budget each, before reaching the
    /// write a person just made; this one waits for the send on the wire and
    /// then makes its own. The task sends the rest on its next tick. The
    /// entity's writes go in queue order, as `due` hands them out: those
    /// queued before this one first, and those after it once it lands, as
    /// a released head lets its successors follow.
    Entity(&'w str),
}

async fn flush_every(deps: &SchedulerDeps, pass: Pass) {
    let sources = match config::list(&deps.pool).await {
        Ok(sources) => sources,
        Err(error) => {
            tracing::warn!(%error, "the write queue could not list sources");
            return;
        }
    };
    for source in sources {
        if deps.quit.has_begun() {
            return;
        }
        if pass == Pass::Owed && source.health.state.needs_human() {
            continue;
        }
        if let Err(error) = flush(deps, &source.id, pass, Reach::Source).await {
            tracing::warn!(source = %source.id, %error, "write queue flush failed");
        }
    }
}

/// Whether a pending head write is due at `now`, or is waiting something out
/// (#1628, spec #1618 ruling A2).
///
/// * Never tried, or released since -- due.
/// * `unauthorized` -- **never** due on a clock. A refused credential stays
///   refused; only a person acting on the source ([`release_credential_waits`])
///   or *Flush now* sends it
///   again. This is `docs/development.md`'s rule for syncs, "a 401 never
///   retries", for the same reason: the lockout.
/// * `unreachable` -- due once the sync side's backoff ladder
///   ([`config::backoff_after`]) has passed since `attempted_at`, with the
///   row's `attempts` as the rung. That includes a write whose answer was
///   lost and whose resend is harmless (Kuma's pause and resume, #1627),
///   each attempt of which may spend a minute.
fn owed(write: &QueuedWrite, now: chrono::DateTime<chrono::Utc>) -> bool {
    match write.wait_reason {
        None => true,
        Some(WaitReason::Unauthorized) => false,
        Some(WaitReason::Unreachable) => write.attempted_at.is_none_or(|at| {
            let rung = config::backoff_after(i64::from(write.attempts));
            chrono::Duration::from_std(rung).is_ok_and(|rung| now - at >= rung)
        }),
    }
}

/// The head writes of `source_id` this pass sends.
async fn heads(
    deps: &SchedulerDeps,
    source_id: &str,
    pass: Pass,
    reach: Reach<'_>,
) -> Result<Vec<QueuedWrite>, FlushError> {
    let mut due = store::due(&deps.pool, source_id).await?;
    if let Reach::Entity(entity) = reach {
        due.retain(|write| write.entity_id == entity);
    }
    if pass == Pass::Owed {
        let now = chrono::Utc::now();
        due.retain(|write| owed(write, now));
    }
    Ok(due)
}

/// A person acted on what `source_id`'s writes wait for -- a new secret or,
/// for Kuma, the account beside it; a new address or configuration -- so its
/// writes waiting on its credential are owed again, and the next flush sends
/// them: those waiting `unauthorized` (#1628), and those waiting on a
/// keychain that would not open (#1944,
/// [`waits_on_credential`](store::waits_on_credential)).
///
/// Also what tells a flush already under way that a wait it is about to
/// record is stale: the 401 it holds was the answer to the credential just
/// replaced, and the keychain fault it holds came before the save, so the
/// write is left released rather than put back to wait -- which would have
/// it wait for a change that has already happened. The two serialise on the
/// source's count of releases (see [`gate`]); a flush never waits for this,
/// nor this for a flush.
///
/// # Errors
///
/// [`FlushError::Store`] if the release fails.
pub async fn release_credential_waits(
    pool: &sqlx::PgPool,
    source_id: &str,
) -> Result<Vec<QueuedWrite>, FlushError> {
    let gate = gate(source_id);
    let mut releases = gate.releases.lock().await;
    *releases += 1;
    Ok(store::release_credential_waits(pool, source_id).await?)
}

/// One write of a source at a time, process-wide.
///
/// Two flushers that both read [`due`](store::due) see the *same* head write
/// and both call `Source::write`. The `where state = 'pending'` guard on
/// [`sent`](store::sent) stops the second from settling the row -- it does not
/// stop the second from posting the comment. A queue whose job is not to lose
/// an edit must not post it twice either, and the two flushers that actually
/// overlap are ordinary: [`submit`] flushes immediately, and the scheduler's
/// flush task runs on every tick.
///
/// **Held per write, not per pass** (#1629): a submit waits for the write on
/// the wire, not for every write the tick's pass still owes, which on an
/// unreachable source is one send budget each. So whoever takes the lock
/// re-reads the row first ([`turn`]): a write another flusher attempted, or
/// that settled, since this one read it is not sent again.
///
/// In-process rather than a database lock, deliberately. `pg_advisory_xact_lock`
/// would mean holding a transaction open across the adapter's HTTP call, which
/// is the shape §10.6(c) had the sync engine move *away* from; a session-level
/// `pg_advisory_lock` would be released only by an explicit unlock, so any
/// early return would hand a pooled connection back with the lock still held
/// and poison it for whoever got it next. A process-wide map has neither
/// failure mode, and there is one scheduler per profile in one process --
/// which `config::due` being whole-database already assumes.
///
/// Per source, not global: two sources must still flush independently
/// (story 21).
///
/// The gate also counts the source's releases (#1628), which
/// [`release_credential_waits`] bumps and [`waited`] reads before it records a
/// wait on the credential. A lock of its own rather than the flush lock: a credential saved
/// while a flush is out must not wait for that flush's HTTP calls.
///
/// Process-wide per source id, and the id alone: not per database or per
/// pool. Production has one database and unique source ids, so that is
/// right there. In tests every test in a binary shares the map, so tests
/// that flush or release the same id share one release count, and one
/// test's credential save makes another's 401 look stale (#1752, #1769).
/// Give each test its own source id.
fn gate(source_id: &str) -> Arc<Gate> {
    static GATES: OnceLock<Mutex<HashMap<String, Arc<Gate>>>> = OnceLock::new();
    let gates = GATES.get_or_init(|| Mutex::new(HashMap::new()));
    let mut gates = gates
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    Arc::clone(gates.entry(source_id.to_owned()).or_default())
}

/// One source's share of the flush loop's process-wide state; see [`gate`].
#[derive(Default)]
struct Gate {
    /// Held across one turn at a write ([`turn`]): the re-read, then the
    /// attempt and its settle, or the wait a failed build records. Taken
    /// through [`Gate::queue`] only, so [`Gate::waiting`] counts its queue.
    flush: tokio::sync::Mutex<()>,
    /// How many flushers are in [`Gate::flush`]'s queue: read by
    /// [`waiting_on_source`], and by nothing that decides anything.
    waiting: AtomicUsize,
    /// How many times [`release_credential_waits`] has run for the source in this
    /// process.
    releases: tokio::sync::Mutex<u64>,
}

impl Gate {
    /// Take [`Gate::flush`], counted in [`Gate::waiting`] from the poll that
    /// put this flusher in the lock's queue until it holds the lock, or until
    /// the wait is dropped (the quit came first).
    ///
    /// A `Pending` poll of tokio's lock means the flusher is queued: tokio
    /// queues a waiter in the same poll it finds the lock taken. The one other
    /// `Pending` is tokio's cooperative budget running out, which would count a
    /// flusher that is not queued yet; `unconstrained` takes that one out, for
    /// the polls of this lock and nothing else in the turn (#1926).
    async fn queue(&self) -> tokio::sync::MutexGuard<'_, ()> {
        /// One flusher in the queue, counted for as long as this lives.
        struct Queued<'a>(&'a AtomicUsize);
        impl Drop for Queued<'_> {
            fn drop(&mut self) {
                self.0.fetch_sub(1, Ordering::SeqCst);
            }
        }

        let mut lock = std::pin::pin!(tokio::task::coop::unconstrained(self.flush.lock()));
        let mut queued = None;
        std::future::poll_fn(|cx| {
            let poll = lock.as_mut().poll(cx);
            if poll.is_pending() && queued.is_none() {
                self.waiting.fetch_add(1, Ordering::SeqCst);
                queued = Some(Queued(&self.waiting));
            }
            poll
        })
        .await
    }
}

/// How many flushers are queued for `source_id`'s lock behind whoever holds
/// it -- the write on the wire -- and have not yet come out of that wait. A
/// flusher the lock was just handed to is counted until its next poll.
///
/// A read for tests (#1926), as [`Background::running`] is: the lock is fair,
/// so a flusher counted here is served before any flusher that asks after it,
/// the flush task's next write included. Nothing outside this module could
/// see that otherwise, and a test that needs a submit queued before the write
/// on the wire lands gave it a dwell, which a loaded machine outran.
///
/// [`Background::running`]: crate::background::Background::running
#[must_use]
pub fn waiting_on_source(source_id: &str) -> usize {
    gate(source_id).waiting.load(Ordering::SeqCst)
}

/// The credential a flush built its adapter with, named by the source's
/// count of releases when the flush read it.
struct CredentialSeen<'a> {
    gate: &'a Gate,
    releases: u64,
}

/// Flush what one source is owed: every head write [`owed`] says is due.
/// The flush task's reach; a submit's is [`flush_entity_of`]'s, one entity.
///
/// Loops while it makes progress: `due` hands out one write per entity, so a
/// second pass is what lets an entity's *next* write follow the one that just
/// landed. It stops the moment a pass delivers nothing, which is what keeps a
/// stuck queue from spinning; and a write that failed in one pass is not owed
/// in the next, because its wait was just recorded. A head another flusher
/// landed, or the reader withdrew, while this one waited for the lock gives
/// its turn to the entity's next write ([`turn`]), so that write is this
/// flusher's to send.
///
/// # Errors
///
/// [`FlushError::Db`] or [`FlushError::Store`] if the queue's own reads or
/// writes fail. A source that cannot be built -- no configuration, no
/// credential -- is **not** an error: its writes wait, with the reason
/// recorded, which is the whole point of the queue.
pub async fn flush_source(deps: &SchedulerDeps, source_id: &str) -> Result<(), FlushError> {
    flush(deps, source_id, Pass::Owed, Reach::Source).await
}

/// Flush the entity write `id` is for: its head writes, as [`flush_source`]
/// would, in queue order and as far as they go, and nothing else its source
/// owes (#1797).
///
/// What a submit, an amend and *Send mine anyway* run, and what a caller
/// that [`queue`]d a write sends it with. It waits for the source's write
/// on the wire, if the flush task has one out, and not for the writes the
/// task owes after it; those go on the task's next tick. Nothing happens if
/// no write carries `id`.
///
/// # Errors
///
/// As [`flush_source`].
pub async fn flush_entity_of(deps: &SchedulerDeps, id: i64) -> Result<(), FlushError> {
    match store::get(&deps.pool, id).await? {
        Some(write) => flush_entity(deps, &write).await,
        None => Ok(()),
    }
}

/// [`flush_entity_of`] with the row in hand.
async fn flush_entity(deps: &SchedulerDeps, write: &QueuedWrite) -> Result<(), FlushError> {
    let reach = Reach::Entity(&write.entity_id);
    flush(deps, &write.source_id, Pass::Owed, reach).await
}

/// Every flush ends here, and every one stops between writes once the quit
/// has begun ([`turn`] selects against [`SchedulerDeps::quit`], #1924): no
/// caller hands it a stop, so none can hand it one that never fires.
async fn flush(
    deps: &SchedulerDeps,
    source_id: &str,
    pass: Pass,
    reach: Reach<'_>,
) -> Result<(), FlushError> {
    let gate = gate(source_id);

    let mut due = heads(deps, source_id, pass, reach).await?;
    if due.is_empty() {
        // Nothing owed: do not build an adapter or touch the keychain. A
        // source whose every write waits on a refused credential stops here.
        return Ok(());
    }

    // Read before the build, which reads the keychain: a change after this
    // may not be in the adapter.
    let seen = CredentialSeen {
        gate: &gate,
        releases: *gate.releases.lock().await,
    };
    let source = match build(deps, source_id).await {
        Ok(source) => source,
        Err(reason) => {
            // The adapter could not be built at all. Every write this source
            // owes waits for the same reason, rather than one of them failing
            // and the rest silently not being tried.
            for write in due {
                match turn(deps, &gate, &write, pass).await? {
                    Turn::Go(_sending, write) => {
                        waited(deps, &seen, &write, reason.0, &reason.1).await?;
                    }
                    Turn::Gone => {}
                    Turn::Stopped => return Ok(()),
                }
            }
            return Ok(());
        }
    };

    loop {
        let mut progressed = false;
        for write in due {
            match turn(deps, &gate, &write, pass).await? {
                Turn::Go(_sending, write) => {
                    if attempt(deps, &seen, source.as_ref(), &write).await? {
                        progressed = true;
                    }
                }
                Turn::Gone => {}
                Turn::Stopped => return Ok(()),
            }
        }
        if !progressed {
            return Ok(());
        }
        // Only the first pass of a *Flush now* sends what is waiting: the
        // writes it just failed are not owed now, so this is not a second
        // send of anything.
        due = heads(deps, source_id, Pass::Owed, reach).await?;
        if due.is_empty() {
            return Ok(());
        }
    }
}

/// What a flusher finds when its turn at one write comes ([`turn`]).
enum Turn<'g> {
    /// The row to send, as it stands now: the write this flusher read, still
    /// untouched and owed, or, if that one closed, its entity's next head.
    /// Send it, holding the source's lock until it has settled.
    /// Boxed: a queue row is far larger than the other two arms.
    Go(tokio::sync::MutexGuard<'g, ()>, Box<QueuedWrite>),
    /// Nothing to send this turn: the write is held or refused, another
    /// flusher attempted it since it was read, or it is waiting something out
    /// ([`owed`]); or it settled or was withdrawn and its entity has no
    /// pending head after it that this pass sends.
    Gone,
    /// The quit came first: start nothing more.
    Stopped,
}

/// Take the source's lock for one write -- or the quit, whichever comes
/// first -- and re-read the write under it (#1629).
///
/// The row as it stands now is what is sent, not the copy the pass read: an
/// amend that landed in between is the version the reader means. It is
/// [`Turn::Gone`] if it is held or refused, if its `attempted_at` or
/// `attempts` moved (every attempt bumps both, under this lock), or, on a
/// pass of the tick's kind, if it is no longer [`owed`].
///
/// A write another flusher landed, or the reader withdrew, while this one
/// waited hands its turn to its entity's next write, re-read as `heads`
/// reads it (#1807). Without that, a submit whose entity's earlier write the
/// flush task was sending would make no progress and return untried, and its
/// own write would wait for the rest of the task's pass on the source. A
/// write another flusher attempted and failed is still no progress: it is
/// still the entity's head, and the attempt this flusher meant was just made.
async fn turn<'g>(
    deps: &SchedulerDeps,
    gate: &'g Gate,
    read: &QueuedWrite,
    pass: Pass,
) -> Result<Turn<'g>, FlushError> {
    let sending = tokio::select! {
        biased;
        () = deps.quit.token().cancelled() => return Ok(Turn::Stopped),
        sending = gate.queue() => sending,
    };
    let Some(now) = store::get(&deps.pool, read.id).await? else {
        return Ok(Turn::Gone);
    };
    if !now.state.is_open() {
        // Another flusher landed it, or the reader withdrew it, while this
        // one waited: the entity's next write is its head now, and this turn
        // is that write's (#1807). Read under the lock, so as it stands; one
        // entity's, so never another's; the head, so in queue order.
        let next = heads(deps, &read.source_id, pass, Reach::Entity(&read.entity_id)).await?;
        return Ok(match next.into_iter().next() {
            Some(next) => Turn::Go(sending, Box::new(next)),
            None => Turn::Gone,
        });
    }
    let untouched = now.state == WriteState::Pending
        && now.attempted_at == read.attempted_at
        && now.attempts == read.attempts;
    if !untouched || (pass == Pass::Owed && !owed(&now, chrono::Utc::now())) {
        return Ok(Turn::Gone);
    }
    Ok(Turn::Go(sending, Box::new(now)))
}

/// *I know, and I still mean it* (story 13): release a held write and try it.
///
/// The version the user was shown becomes the one the write is measured
/// against, so this flush sends it rather than holding it on the same change
/// again. A change arriving *after* they looked holds it again -- what they
/// consented to overwrite is what they saw.
///
/// `None` if the write was not held.
///
/// # Errors
///
/// As [`flush_source`].
pub async fn apply_anyway(
    deps: &SchedulerDeps,
    id: i64,
) -> Result<Option<QueuedWrite>, FlushError> {
    let Some(released) = store::apply_anyway(&deps.pool, id).await? else {
        return Ok(None);
    };
    announce(deps, "released", &released).await;
    flush_entity(deps, &released).await?;
    Ok(Some(released))
}

/// *Edit and send* (story 15): replace a held or refused write's payload with
/// one the user has just written, and try it.
///
/// The snapshot is retaken here rather than reusing what the user was shown:
/// they have edited in response to the change, so the target as it stands now
/// is what they are answering.
///
/// `None` if the write has already settled.
///
/// # Errors
///
/// As [`flush_source`].
pub async fn amend(
    deps: &SchedulerDeps,
    id: i64,
    op: WriteOp,
) -> Result<Option<QueuedWrite>, FlushError> {
    let entity =
        EntityRef::parse(op.target()).map_err(|e| FlushError::NotConfigured(e.to_string()))?;
    let payload =
        serde_json::to_value(&op).map_err(|e| FlushError::NotConfigured(e.to_string()))?;
    let snapshot = snapshot(deps, &op, &entity, &payload, Some(id), &[]).await?;

    let Some(amended) = store::amend(&deps.pool, id, payload, snapshot).await? else {
        return Ok(None);
    };
    announce(deps, "amended", &amended).await;
    flush_entity(deps, &amended).await?;
    Ok(Some(amended))
}

/// Withdraw a write -- cancelling a pending one (story 7) or conceding a held
/// one (story 14).
///
/// A `log_work` write takes its local worklog copy with it and gives the
/// blocks it covered back, so the time returns to *unlogged* rather than
/// reading as held for good (#328). That happens in the one statement
/// `store::discard` is, where its own docs argue it; nothing here has to
/// remember to do it, which is the point.
///
/// `None` if there was nothing open left to withdraw.
///
/// # Errors
///
/// [`FlushError::Store`] if the statement fails.
pub async fn discard(deps: &SchedulerDeps, id: i64) -> Result<Option<QueuedWrite>, FlushError> {
    let Some(discarded) = store::discard(&deps.pool, id).await? else {
        return Ok(None);
    };
    announce(deps, "discarded", &discarded).await;
    Ok(Some(discarded))
}

/// The paths the target's source declares for the target's kind, for the
/// ops whose hold reads them: its state (`KindPaths::state`, #666,
/// [`Projection::reads_declared_state`]) -- an `edit_pull_request` that closes
/// or reopens holds on the declared state rather than the whole record
/// (#706), and a comment, an approval or a review holds on nothing else
/// (#752) -- and its status (`KindPaths::status_name`,
/// [`Projection::reads_declared_status`]), which a move holds on (ADR-0054).
/// `None` for every other op, for a target that is gone, and for a source
/// whose adapter is not compiled in or declares nothing.
///
/// The **template** descriptor, keyed by the entity's namespace (the source
/// instance id), as `knobas-app`'s `declared_paths` reads it: where a source
/// keeps its state is a property of the adapter kind, so this needs no
/// secret and no built adapter, and the queue and the flush read it alike.
async fn declared_paths(
    deps: &SchedulerDeps,
    entity: &EntityRef,
    shape: Projection,
    target: Option<&store::Target>,
) -> Result<Option<KindPaths>, FlushError> {
    let Some(target) =
        target.filter(|_| shape.reads_declared_state() || shape.reads_declared_status())
    else {
        return Ok(None);
    };
    Ok(template(deps, entity)
        .await?
        .and_then(|d| d.payload_paths.into_iter().find(|p| p.kind == target.kind)))
}

/// The template descriptor of `entity`'s source, by its adapter's kind.
/// `None` for a source knobas has no configuration of, and for one whose
/// adapter is not compiled in or installed. An external component's is as
/// the host read it, what its interface version can't declare dropped.
async fn template(
    deps: &SchedulerDeps,
    entity: &EntityRef,
) -> Result<Option<SourceDescriptor>, FlushError> {
    let Some(source) = config::get(&deps.pool, &entity.namespace).await? else {
        return Ok(None);
    };
    Ok(deps
        .registry
        .descriptors()
        .into_iter()
        .find(|d| d.adapter_kind == source.adapter_kind))
}

/// The op's target as the mirror holds it now, projected by the shape
/// [`WriteOp::projection`] answers for a source that declares `descriptor`:
/// the op's delivery's, or liveness for a form's *Save* whose adapter
/// compares the values as read (#2966). The snapshot a queued write is taken
/// with and the value a held one is compared against. With it, the declared
/// paths the projection read, which the comparison reads again
/// ([`store::same_target`]).
async fn project_now(
    deps: &SchedulerDeps,
    op: &WriteOp,
    entity: &EntityRef,
    payload: &serde_json::Value,
    descriptor: Option<&SourceDescriptor>,
) -> Result<(serde_json::Value, Option<KindPaths>), FlushError> {
    let shape = op.projection(descriptor);
    let target = store::target_of(&deps.pool, entity).await?;
    let paths = declared_paths(deps, entity, shape, target.as_ref()).await?;
    let projected = store::project(
        op.identifier(),
        shape,
        payload,
        target.as_ref(),
        paths.as_ref(),
    );
    Ok((projected, paths))
}

/// The snapshot a write is queued (or amended) with: the target projected
/// now, and for a move, `after`, the statuses the same ticket's open moves
/// are going to set (ADR-0054), for a ticket's edit the values its open
/// edits are going to set, by field, so the person's own earlier move landing
/// before this one is sent does not hold it. Read before the row is written,
/// so a new move never lists itself; an amended one (`amended`, its id) lists
/// only the moves queued before it. `ahead` are the payloads of the writes to
/// the same target that the same command queues before this one (#2797),
/// which count as on their way as the queue's own rows do.
async fn snapshot(
    deps: &SchedulerDeps,
    op: &WriteOp,
    entity: &EntityRef,
    payload: &serde_json::Value,
    amended: Option<i64>,
    ahead: &[&serde_json::Value],
) -> Result<serde_json::Value, FlushError> {
    if let Some(address) = op.address() {
        return Ok(address_snapshot(deps, op, entity, &address).await);
    }
    // No source is built to queue a write, so its template says what it
    // compares; only a save with its values as read asks.
    let template = match op.values_as_read() {
        Some(_) => template(deps, entity).await?,
        None => None,
    };
    let (mut snapshot, _) = project_now(deps, op, entity, payload, template.as_ref()).await?;
    if op.delivery().projection.reads_declared_status() {
        let mut after = store::statuses_on_their_way(&deps.pool, entity, amended).await?;
        after.extend(ahead.iter().copied().filter_map(store::status_of));
        if let (false, Some(fields)) = (after.is_empty(), snapshot.as_object_mut()) {
            fields.insert("after".to_owned(), serde_json::json!(after));
        }
    }
    // An edit of a ticket's fields: the values its earlier open edits are
    // going to set, by field (ADR-0054), where it compares any field at all.
    if matches!(op, WriteOp::EditTicket { .. }) && snapshot.get("fields").is_some() {
        let mut after = store::fields_on_their_way(&deps.pool, entity, amended).await?;
        for queued in ahead {
            store::after_of(queued, &mut after);
        }
        if let (false, Some(fields)) = (after.is_empty(), snapshot.as_object_mut()) {
            fields.insert("after".to_owned(), serde_json::Value::Object(after));
        }
    }
    Ok(snapshot)
}

/// The snapshot of a write pressed on a page's address (#2749): nothing the
/// mirror holds, since an address is no item, so nothing a flush compares
/// ([`attempt`] holds such a write for no changed target). What it carries
/// is how the queue's list names the target: the page, by the name its
/// descriptor gives it, and the address, by the title of the page head
/// knobas last read there (`None` where it holds no read of it).
async fn address_snapshot(
    deps: &SchedulerDeps,
    op: &WriteOp,
    entity: &EntityRef,
    address: &knobas_source::page::PageAddress,
) -> serde_json::Value {
    let kind = config::get(&deps.pool, &entity.namespace)
        .await
        .ok()
        .flatten()
        .map(|source| source.adapter_kind);
    let page = deps
        .registry
        .descriptors()
        .into_iter()
        .filter(|d| Some(&d.adapter_kind) == kind.as_ref())
        .flat_map(|d| d.roles)
        .find(|claim| claim.role == address.page)
        .and_then(|claim| claim.page)
        .map(|page| page.name);
    let title = crate::held_read::page_title(&deps.pool, &entity.namespace, address).await;
    serde_json::json!({
        "op": op.identifier(),
        "live": false,
        "address": { "page": address.page, "path": address.path },
        "page": page,
        "title": title,
    })
}

/// Attempt one write. `Ok(true)` if it was delivered, so the caller knows the
/// entity's queue moved and its next write may be tried.
///
/// The order inside is load-bearing: **hold detection comes first**, so a
/// write over a moved target never reaches the network at all.
///
/// It is the one decider of how a write is delivered, and it reads every
/// answer off [`WriteOp::delivery`] (ADR-0006, amended 2026-10-19): the
/// target it projects, whether a send that got no answer may go again, and,
/// through [`unclaimed`], whether a withdrawal in flight is disclosed. The
/// projection a hold compares is the delivery's too, but for a form's *Save*
/// whose adapter compares the values as read ([`WriteOp::projection`],
/// #2966).
///
/// # Resending a send that got no answer (#1125)
///
/// [`Delivery::resend_harmless`](knobas_core::delivery::Delivery::resend_harmless) is `true`
/// where a second arrival changes nothing or is refused by the source,
/// which is the #1122 audit's "retried" column plus Kuma's pause and resume
/// (setting a state that is already set). Such a write answered
/// [`SourceError::Unconfirmed`] waits as `Unreachable` and goes on the ladder
/// ([`owed`]). `false` where the source would make a second one: a second comment,
/// ticket, page, worklog, monitor, approval, review or build. Those are held,
/// and the reader checks the source, then sends again or discards.
///
/// A transition is `false`: Jira usually refuses the repeat, but not on a
/// workflow that loops back to its own status.
///
/// **No look-before-write is tried.** The queue holds no read that finds a
/// created thing by a marker the payload carries: Jira answers a create with
/// no id the queue keeps, a comment carries no knobas marker, and a title is
/// not an address (see [`unclaimed`]). Holding is the honest answer
/// until one exists.
async fn attempt(
    deps: &SchedulerDeps,
    seen: &CredentialSeen<'_>,
    source: &dyn Source,
    write: &QueuedWrite,
) -> Result<bool, FlushError> {
    // Decoded before hold detection, which reads the op's delivery: a row
    // nothing decodes is refused at once rather than held first.
    let op: WriteOp = match serde_json::from_value(write.payload.clone()) {
        Ok(op) => op,
        Err(error) => {
            refused(deps, write, &format!("undecodable write: {error}")).await?;
            return Ok(false);
        }
    };
    // Battery clause 5, held here rather than left to each adapter (#1950):
    // an op the built source does not declare is refused by name and never
    // handed over. A submit checks the kind's ops and, with the keychain
    // locked, only what the kind's roles allow (#1944), so a row can carry an
    // op this instance does not offer, and an installed guest is not held to
    // the battery at runtime. Refused at once, as an undecodable row is, and
    // before hold detection: no change to the target makes it declared, and
    // a held row's *Send again* would only be refused here. Worded by the
    // adapter where it knows why (a Kuma with no account names the account).
    if let Err(undeclared) = source.descriptor().declares(&op) {
        let refusal = source
            .undeclared_reason(&op)
            .map_or(undeclared, SourceError::protocol);
        refused(deps, write, &refusal.to_string()).await?;
        return Ok(false);
    }
    let delivery = op.delivery();
    let entity = match EntityRef::parse(op.target()) {
        Ok(entity) => entity,
        Err(error) => {
            // Unqueueable rather than undeliverable: nothing will make this
            // id parse, so it is a refusal rather than a wait.
            refused(deps, write, &error.to_string()).await?;
            return Ok(false);
        }
    };

    // Hold detection: the target as it stands *now*, against the snapshot
    // taken when the write was queued. Not for a write to a page's address
    // (#2749, ADR-0066): the mirror holds no record of an address, so there
    // is nothing to compare, and it is never held for a changed target.
    if op.address().is_none() {
        // What the source about to be sent to declares, not the registry's
        // template: an adapter updated since this flush built its source may
        // compare values the older one stores over (#2966). Where the two
        // disagree the projections differ, and the write is held.
        let built = source.descriptor();
        let (current, paths) =
            project_now(deps, &op, &entity, &write.payload, Some(&built)).await?;
        if !store::same_target(&write.target_snapshot, &current, paths.as_ref()) {
            if let Some(held) = store::hold(&deps.pool, write.id, current).await? {
                announce(deps, "held", &held).await;
            }
            return Ok(false);
        }
    }

    // ---------------------------------------------------------------------
    // The one call to `Source::write` in knobas. Everything above decides
    // whether it may happen; `tests/it/write_choke_point.rs` is what keeps this
    // the only place it does.
    //
    // Delivery is at-least-once, on purpose (ADR-0012): if knobas dies
    // between this call returning and `sent` landing below, the row stays
    // pending and the next flush re-sends a write that already arrived. No
    // key rides on the call and no dedupe guards it -- the ADR records why,
    // and what would reopen the question.
    //
    // A send that never got an answer is a different window (#1125): the
    // source may have acted, and a write a second arrival would duplicate is
    // held for the reader rather than re-sent. See the `Unconfirmed` arm.
    //
    // Watched for knobas' own rate limit (#1729): a request it held past the
    // send budget fails like a refusal and was never sent. See `retryable`.
    // ---------------------------------------------------------------------
    let on_the_wire = OnTheWire {
        quit: &deps.quit,
        write: (!delivery.resend_harmless).then_some(write),
    };
    let (written, held_on) = knobas_http::watch_local_quota(source.write(op)).await;
    let recorded = settle(deps, seen, write, &delivery, written, held_on).await;
    if recorded.is_ok() {
        on_the_wire.recorded();
    }
    recorded
}

/// [`attempt`]'s second half: record what the source answered.
async fn settle(
    deps: &SchedulerDeps,
    seen: &CredentialSeen<'_>,
    write: &QueuedWrite,
    delivery: &knobas_core::delivery::Delivery,
    written: Result<WriteReceipt, SourceError>,
    held_on: Option<LocalQuota>,
) -> Result<bool, FlushError> {
    match written {
        Ok(receipt) => {
            // The receipt, and the settle, in one statement: `sent` is where
            // a worklog's local copy learns the id Jira gave it (#280), and
            // this is the only moment that id exists. An adapter with nothing
            // to say answers `WriteReceipt::none()` and the settle is exactly
            // what it always was.
            if let Some(sent) =
                store::sent(&deps.pool, write.id, receipt.remote_id.as_deref()).await?
            {
                announce(deps, "sent", &sent).await;
                deps.events.write_landed(&sent);
                return Ok(true);
            }
            // The row settled under us -- the user withdrew it while it was
            // in flight. The write landed anyway, and this is the only moment
            // knobas can know that, so it says so rather than returning
            // quietly (issue #336).
            unclaimed(deps, write, delivery.can_leave_unclaimed, &receipt).await;
            Ok(false)
        }
        // The source says the target moved under the write (#822): a held
        // write, exactly as if the mirror had seen it, with what the source
        // holds now as the other half of "both versions side by side". The
        // reader's half is the payload. `store::apply_anyway` re-sends it
        // against `base`.
        Err(SourceError::Moved { base, current }) => {
            let theirs = store::moved(&write.op, write.target_snapshot.clone(), &base, &current);
            if let Some(held) = store::hold(&deps.pool, write.id, theirs).await? {
                announce(deps, "held", &held).await;
            }
            Ok(false)
        }
        // The write reached the source and no answer says whether it acted
        // (#1125). Sending it again on the next tick could make a second
        // ticket or comment, minutes after the first: the double-apply #1122
        // took out of the transport. So it is held, with the source to check
        // named, and *Send again* (`apply_anyway`) is the reader's.
        Err(error @ SourceError::Unconfirmed { .. }) if !delivery.resend_harmless => {
            unanswered(deps, write, &error.to_string()).await?;
            Ok(false)
        }
        Err(error) => {
            match retryable(&error, held_on.as_ref()) {
                Some(reason) => waited(deps, seen, write, reason, &error.to_string()).await?,
                None => refused(deps, write, &error.to_string()).await?,
            }
            Ok(false)
        }
    }
}

/// Hold `write` as one its source may have acted on: it was sent and no
/// answer came back (#1125), so the reader checks the source, then *Send
/// again* or *Discard*. `detail` says what became of the answer.
async fn unanswered(
    deps: &SchedulerDeps,
    write: &QueuedWrite,
    detail: &str,
) -> Result<(), FlushError> {
    let source = config::get(&deps.pool, &write.source_id)
        .await?
        .map_or_else(|| write.source_id.clone(), |cfg| cfg.display_name);
    let theirs = store::unconfirmed(&write.op, write.target_snapshot.clone(), &source, detail);
    if let Some(held) = store::hold(&deps.pool, write.id, theirs).await? {
        announce(deps, "held", &held).await;
    }
    Ok(())
}

/// A write from its send until its outcome is recorded (#1932).
///
/// Dropped unrecorded once the quit has begun -- the abort at the grace's
/// end, or a statement that failed under the quit -- it keeps the write on
/// [`Quit`](crate::scheduler::Quit)'s list of sends it cut, which
/// [`hold_cut`] holds before the pool closes. Dropped unrecorded before the
/// quit, by a statement that failed, it keeps nothing: the row is pending and
/// the next flush sends it again, ADR-0012's window.
///
/// `write` is `None` for a write a second arrival changes nothing for
/// (`resend_harmless`): pending is the right reading for it.
///
/// It is armed from before the call, so it cannot tell a request that left
/// from one still waiting on knobas' own rate limit (#1729) or on its
/// connection, nor a refusal whose record failed from a send with no answer.
/// Each of those is held too: a check of the source finds nothing, and *Send
/// again* sends it. Holding errs on the side ADR-0012 cannot.
struct OnTheWire<'w> {
    quit: &'w crate::scheduler::Quit,
    write: Option<&'w QueuedWrite>,
}

impl OnTheWire<'_> {
    /// The outcome is on the row: nothing was cut.
    fn recorded(mut self) {
        self.write = None;
    }
}

impl Drop for OnTheWire<'_> {
    fn drop(&mut self) {
        if let Some(write) = self.write.take()
            && self.quit.has_begun()
        {
            self.quit.keep_cut(write.clone());
        }
    }
}

/// What a write the quit cut is held with, for the reader.
const CUT_DETAIL: &str = "knobas quit while the write was at the source, before it answered";

/// Hold every write the quit cut on the wire (#1932), as one its source may
/// have, so the next start does not send it again blind: what a send that got
/// no answer is (#1125). `Scheduler::shutdown` calls it once the runs and the
/// background set are gone, before the pool closes. A failure is logged: the
/// row is then pending, and the next start sends it again.
pub(crate) async fn hold_cut(deps: &SchedulerDeps) {
    for write in deps.quit.take_cut() {
        if let Err(error) = unanswered(deps, &write, CUT_DETAIL).await {
            tracing::warn!(
                write_id = write.id,
                %error,
                "a write the quit cut could not be held; the next start sends it again"
            );
        }
    }
}

/// Build the adapter for a source, or say why every write it owes must wait.
///
/// A missing configuration or a missing credential is *not* a lost write: the
/// user re-enters the credential and the queue drains. Both therefore come
/// back as a [`WaitReason`] rather than as an error.
async fn build(
    deps: &SchedulerDeps,
    source_id: &str,
) -> Result<Box<dyn Source>, (WaitReason, String)> {
    let cfg = match config::get(&deps.pool, source_id).await {
        Ok(Some(cfg)) => cfg,
        Ok(None) => {
            return Err((
                WaitReason::Unauthorized,
                format!("no source with id {source_id:?}"),
            ));
        }
        Err(error) => return Err((WaitReason::Unreachable, error.to_string())),
    };
    crate::scheduler::build_source(deps, &cfg)
        .await
        .map_err(|failure| {
            // A database fault and a keychain that would not open pass on
            // their own, so they wait `unreachable` and climb the ladder.
            // The keychain is the sync's reading of the same fault (#1741):
            // a locked macOS keychain, a *Deny* on its prompt and a store
            // fault all arrive as `SecretError::Backend`, which the sync logs
            // as an error and backs off from. The detail starts `keychain:`,
            // which is how the panel tells it from a server that did not
            // answer. Everything else here -- no credential, a configuration
            // the adapter refuses -- is something a person has to act on,
            // which is what `Unauthorized` means to the shell.
            let reason = match &failure {
                RunFailure::Db(_) | RunFailure::Secret(_) => WaitReason::Unreachable,
                RunFailure::Source(error) => {
                    retryable(error, None).unwrap_or(WaitReason::Unauthorized)
                }
                _ => WaitReason::Unauthorized,
            };
            (reason, failure.message())
        })
}

/// One activity line per state change (story 20), through the single activity
/// writer.
///
/// A failure is logged, never raised: the queue's own record is the row, and
/// losing the narration must not turn a delivered write into a failed one --
/// the same treatment `run_inner` gives a run's activity line.
async fn announce(deps: &SchedulerDeps, verb: &str, write: &QueuedWrite) {
    announce_with(deps, verb, write, None).await;
}

/// [`announce`], plus the id the source gave what it made.
///
/// One named key rather than a bag the caller fills: the six fields below are
/// what every line this module writes answers, so a reader does not have to
/// know which verb they are looking at to find the write, and a merge wide
/// enough to add a seventh is wide enough to overwrite one of the six.
///
/// `None` writes no key at all rather than a `null` -- the distinction
/// [`unclaimed`] rests on, since a source that named nothing and a source
/// that named nothing *knowable* are the same silence.
async fn announce_with(
    deps: &SchedulerDeps,
    verb: &str,
    write: &QueuedWrite,
    remote_id: Option<&str>,
) {
    // The log line for every state change a write makes (sent, refused, held,
    // ...): the one place all of them pass, and before the parse below so an
    // id nothing can parse is still on disk. #747.
    tracing::info!(
        write_id = write.id,
        source_id = %write.source_id,
        op = %write.op,
        verb,
        detail = write.detail.as_deref().unwrap_or(""),
        "write queue"
    );
    let entity = match EntityRef::parse(&write.entity_id) {
        Ok(entity) => entity,
        Err(_) => return,
    };
    let mut detail = serde_json::json!({
        "write_id": write.id,
        "source_id": write.source_id,
        "op": write.op,
        "state": write.state.as_str(),
        "reason": write.wait_reason.map(|r| r.as_str()),
        "detail": write.detail,
    });
    if let (Some(remote_id), Some(object)) = (remote_id, detail.as_object_mut()) {
        object.insert("remote_id".to_owned(), remote_id.into());
    }
    match activity::record(&deps.pool, ACTOR, verb, Some(&entity), detail).await {
        Ok(row) => deps.events.activity_new(row),
        Err(error) => tracing::warn!(%error, verb, "the write queue's activity line failed"),
    }
}

/// The write could not be delivered, but the fault will pass.
///
/// A wait on the credential is not recorded when the source was released
/// since the adapter was built: a refusal answered the credential that was
/// replaced (#1628), and a keychain fault came before the save (#1944). The
/// write [`release_credential_waits`] released stays released for the next
/// flush to try with the new credential. The count is held across the
/// statement, so a release lands wholly before it or wholly after.
async fn waited(
    deps: &SchedulerDeps,
    seen: &CredentialSeen<'_>,
    write: &QueuedWrite,
    reason: WaitReason,
    detail: &str,
) -> Result<(), FlushError> {
    let releases = seen.gate.releases.lock().await;
    if store::waits_on_credential(reason, Some(detail)) && *releases != seen.releases {
        return Ok(());
    }
    let waiting = store::wait(&deps.pool, write.id, reason, Some(detail)).await?;
    drop(releases);
    if let Some(waiting) = waiting {
        // The row always records the attempt (`attempted_at`, `attempts`,
        // `detail`); the activity stream gets a line only when the *reason* is
        // news. Story 20 promises a line per change, and a source that stays
        // down is tried again on every rung of the ladder, so announcing each
        // attempt would bury the day's record under a line an hour, for ever,
        // while a source is gone.
        // `write` is the row before this attempt, so a first failure (no
        // reason yet) and a change of fault both still announce.
        if write.wait_reason != Some(reason) {
            announce(deps, "waiting", &waiting).await;
        }
    }
    Ok(())
}

/// The write landed after the user withdrew it, and what it made is still at
/// the source with nothing in knobas claiming it (issue #336).
///
/// # Why here and nowhere else
///
/// This is the only moment the fact exists. **At discard time knobas cannot
/// know it**: `knobas_core::write_queue::discard` says so in its own doc
/// comment -- the flush loop's per-source lock does not hold a discard back,
/// and every writer of `attempts` bumps it *after* the call, so a write in
/// flight is indistinguishable from one that was never tried. A dialog at that
/// end could only have offered a coin flip. Here the receipt is in hand and
/// [`store::sent`] has just come back empty, which together mean one thing and
/// not two: the source took the write, and the row it belonged to is no longer
/// open.
///
/// # What it may claim
///
/// The state is **read off the row** rather than inferred from the empty
/// settle. Withdrawal is the only transition a person can land in that window
/// today -- the loop is the only writer of `held` and `refused` and it holds
/// the source lock across the call -- but "the settle matched nothing" and
/// "the user withdrew it" are different statements, and only the second is
/// what this line says.
///
/// # Which ops
///
/// Those whose delivery says
/// [`can_leave_unclaimed`](knobas_core::delivery::Delivery::can_leave_unclaimed), which the
/// caller passes in as `can_leave`: `create_ticket`, `create_page`,
/// `create_monitor` and `source_action`. The op is checked before the row is
/// re-read, so an ordinary write that landed under a withdrawal costs nothing
/// and says nothing: it arrived, which is what was asked for.
///
/// The question each op has to answer is not "did the write land after the
/// user withdrew it" -- that is true of any op, and the branch in [`attempt`]
/// knows it without asking. It is narrower: *did the source make something new
/// that knobas cannot name?* A `comment` and an `update_page` change a thing
/// the mirror already holds, a `transition` and an `approve` change a field, a
/// build is not an artefact -- for all of those the write simply arrived,
/// which is what the user asked for. A ticket and a page make something that exists only
/// at the source until the next sync, with nothing linking it to what asked
/// for it, and ADR-0012 singles out the first as the op a duplicate files
/// twice.
///
/// **`create_branch` and `create_pull_request` are deliberately not here, and
/// the reason is the withdrawn row rather than the 409** (issue #353, which
/// made the decision #336 left open; #333's table had only the *re-send*
/// answer, which is a different question).
///
/// Both open something against a ref the caller named -- `create_branch`'s
/// `name`, `create_pull_request`'s `head` -- and the withdrawal keeps it:
/// `knobas_core::write_queue::discard` keeps the row *with its payload*, "so
/// what was withdrawn is still answerable". That ref is an address and not
/// merely a label. A branch's name **is** its identity at the source, and
/// Gitea holds at most one open pull request per `head`/`base` pair (`an open
/// pull request already exists for this pair` is among the refusals
/// `knobas_source_gitea::write::create_pull_request` documents). So the next
/// sync mirrors an artefact the withdrawn row can still be matched to -- and
/// knobas already owns both reads and already depends on them:
/// `knobas_app::start_work::queue`'s `BRANCH_BY_NAME` and
/// `PULL_REQUEST_BY_HEAD_AND_BASE` are how the start-work flow looks before it
/// writes, and how its link step finds a pull request at all. Retrying a
/// `create_pull_request` step whose write was withdrawn in flight reads
/// *every* pull request the mirror holds from that head into that base (the
/// pair, since #1952), settles the step "already open" against the one it read
/// as open, and the link step then draws the edge back to the ticket that
/// asked for it. The Gitea guarantee above is what makes the head and base an
/// address at all, and what it promises is
/// **at most one open** pull request per `head`/`base` pair rather than one
/// per head. That is why `queue::pick_open` reads a record's state instead of
/// taking a head's word for it (#359), and why the withdrawn row's address and that
/// rule cannot disagree: neither claims more than the forge promises. The
/// artefact is reclaimable while it is open, which is the state a withdrawal
/// in flight leaves it in, so a line saying nothing claims it would be false.
///
/// **The reclaiming is start-work's; the address is the op's.** A
/// `create_pull_request` submitted straight through `submit_write` has no flow
/// to retry it, so nothing walks that path on its own. What is true of the op
/// either way is the part this answer turns on -- the row still names where to
/// look, and the read that looks is already written -- and start-work is the
/// caller that has one, which is the caller this op exists for (#44).
///
/// **The address is not a perfect key, and it does not have to be.**
/// `PULL_REQUEST_BY_HEAD_AND_BASE` reads `sync.live_item`, which holds closed
/// and merged pull requests as deliberately as open ones, so a repository that
/// re-used a head branch matches more than one. That ambiguity belongs to the
/// look-before-write and the withdrawal adds nothing to it -- and since #359
/// the look-before-write resolves it rather than taking whichever sorted
/// first: it settles a step "already open" only against a record it read as
/// open, and where it cannot tell, nothing is settled and the create goes to
/// the source to refuse. Neither reading changes what this answer needs from the
/// row, which is narrower still: name one repository's pull requests from one
/// named branch, which is a set a person can look at.
/// `base` narrows it further, and the read matches it (#1952); a `title` does
/// not narrow to one artefact at all, since any number of them can carry the same one -- which is exactly
/// why `create_ticket`, whose row carries a title and no address, needs the
/// line. The tree already draws that same line, in the read direction:
/// `knobas_app::sources::write_queue::ticket_filed`, the read-back for a
/// created ticket whose source named no key, says what its title match cannot
/// do -- it matches free prose (#1754 reads the key the receipt names first).
///
/// **The property is the address, not "the server named nothing".** Gitea
/// answers `WriteReceipt::none()` for both ops on the *success* path too, so a
/// pull request's server-assigned number is nothing the withdrawal took away
/// -- knobas never has it, and reads it back out of the mirror either way.
/// `create_ticket` can leave one because after the withdrawal nothing
/// recovers *which* ticket: "the next sync cannot tell a ticket it made from
/// one a colleague made" (below), and a title is not an address
/// the way a head branch is.
///
/// **`create_monitor` can leave one, and the receipt is not what decides
/// it** (issue #453). Uptime Kuma answers `add` with the `monitorID` it
/// minted, so the disclosure line can point at the monitor -- exactly
/// `create_page`'s shape, which can also leave one and also answers an id.
/// What decides is the artefact, not the silence: a monitor made and then
/// withdrawn from is a check running against somebody's estate that no
/// knobas row claims, and the *name* it was made under is a label rather than
/// an address -- Uptime Kuma holds any number of monitors called the same
/// thing, which is why `testenv/kuma-monitor.sh` deletes by name before it
/// adds. That is the `title` reading above, not the head branch's.
///
/// **A source action can leave one because knobas cannot say** (#1194): what
/// it does is the adapter's alone, so whether it made something no row
/// names is unknown, and a disclosure that turns out needless costs a line
/// where a missing one costs an artefact nobody knows about.
///
/// `remote_id` rides along **only when the source named what it made**. That
/// is `WriteReceipt`'s own rule: Confluence's `create_page` answers the page's
/// id and Jira's and Gitea's `create_ticket` the ticket's key (#1754), so the
/// line can point at it; a source whose receipt is empty leaves the line
/// saying a ticket was made and withdrawn and nothing about which. Inventing
/// an id here would be knobas naming an artefact it never saw.
///
/// **The line does not copy the payload**, for the reason `discard` gives for
/// keeping the row: the withdrawn write is still there, with what was asked
/// for in it, and `write_id` is what points at it. A create's payload is the
/// whole body of a page, and the activity log is not where a second copy of it
/// belongs.
///
/// **This is a disclosure, not a repair.** Nothing reconciles the artefact:
/// the withdrawn row links nothing, and the id the line carries (a page's,
/// a ticket's key) names something that is not in the mirror until the next
/// sync, which does not adopt it either. What the user gets is the record that it
/// happened, on the container it happened under, which is where a person
/// looking for it would look.
///
/// **Infallible, like the line it writes.** Both the re-read and the record
/// are logged and dropped on failure rather than raised, which is
/// [`announce`]'s own rule taken one step back: the write has already been
/// delivered by the time this runs, and a database that will not answer must
/// not turn a delivered write into a failed flush. Nothing downstream branches
/// on it -- [`attempt`] returns `Ok(false)` either way, because the queue did
/// not move.
async fn unclaimed(
    deps: &SchedulerDeps,
    write: &QueuedWrite,
    can_leave: bool,
    receipt: &WriteReceipt,
) {
    if !can_leave {
        return;
    }
    let settled = match store::get(&deps.pool, write.id).await {
        Ok(Some(settled)) => settled,
        Ok(None) => return,
        Err(error) => {
            tracing::warn!(%error, write = write.id, "the withdrawn write could not be re-read");
            return;
        }
    };
    if settled.state != WriteState::Discarded {
        return;
    }
    announce_with(deps, "unclaimed", &settled, receipt.remote_id.as_deref()).await;
}

/// The source refused the write. It stops being offered.
async fn refused(
    deps: &SchedulerDeps,
    write: &QueuedWrite,
    detail: &str,
) -> Result<(), FlushError> {
    if let Some(refused) = store::refuse(&deps.pool, write.id, detail).await? {
        announce(deps, "refused", &refused).await;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn waiting(reason: Option<WaitReason>, attempts: i32, at: &str) -> QueuedWrite {
        let at: chrono::DateTime<chrono::Utc> = at.parse().unwrap();
        QueuedWrite {
            id: 1,
            source_id: "jira".to_owned(),
            entity_id: "jira:PAY-1".to_owned(),
            op: "comment".to_owned(),
            payload: serde_json::Value::Null,
            target_snapshot: serde_json::Value::Null,
            state: WriteState::Pending,
            wait_reason: reason,
            detail: None,
            queued_at: at,
            attempted_at: (attempts > 0).then_some(at),
            attempts,
            held_snapshot: None,
            settled_at: None,
            source_enabled: true,
        }
    }

    fn at(time: &str) -> chrono::DateTime<chrono::Utc> {
        time.parse().unwrap()
    }

    /// #1628: an unreachable write is due on P7's ladder -- one minute after
    /// its first failure, two after its second, an hour from the fifth on --
    /// and a refused one is never due on a clock.
    #[test]
    fn an_unreachable_wait_is_owed_on_the_ladder_and_a_refused_one_never() {
        let failed = "2026-10-22T10:00:00Z";
        for (attempts, not_yet, due) in [
            (1, "2026-10-22T10:00:59Z", "2026-10-22T10:01:00Z"),
            (2, "2026-10-22T10:01:59Z", "2026-10-22T10:02:00Z"),
            (5, "2026-10-22T10:59:59Z", "2026-10-22T11:00:00Z"),
            (40, "2026-10-22T10:59:59Z", "2026-10-22T11:00:00Z"),
        ] {
            let write = waiting(Some(WaitReason::Unreachable), attempts, failed);
            assert!(!owed(&write, at(not_yet)), "{attempts} failures, {not_yet}");
            assert!(owed(&write, at(due)), "{attempts} failures, {due}");
        }

        let refused = waiting(Some(WaitReason::Unauthorized), 1, failed);
        assert!(!owed(&refused, at("2027-10-22T10:00:00Z")));

        assert!(owed(&waiting(None, 0, failed), at(failed)), "never tried");
        assert!(
            owed(&waiting(None, 3, failed), at(failed)),
            "released by a new credential"
        );
    }

    /// ADR-0004's distinction is the one this feature rests on, so it is
    /// pinned rather than left to the reader of a `match`: a credential and a
    /// silent server wait, and a refusal does not.
    #[test]
    fn a_refusal_and_a_blip_are_told_apart_by_status() {
        for (error, expected) in [
            (
                SourceError::Unauthorized { status: Some(401) },
                Some(WaitReason::Unauthorized),
            ),
            (
                SourceError::Unauthorized { status: Some(403) },
                Some(WaitReason::Unauthorized),
            ),
            (SourceError::unauthorized(), Some(WaitReason::Unauthorized)),
            (
                SourceError::Unreachable("timed out".to_owned()),
                Some(WaitReason::Unreachable),
            ),
            (
                SourceError::Protocol {
                    status: Some(429),
                    message: "slow down".to_owned(),
                },
                Some(WaitReason::Unreachable),
            ),
            (
                SourceError::Protocol {
                    status: Some(503),
                    message: "maintenance".to_owned(),
                },
                Some(WaitReason::Unreachable),
            ),
            (
                SourceError::Protocol {
                    status: Some(400),
                    message: "no comments on this issue type".to_owned(),
                },
                None,
            ),
            (
                SourceError::Protocol {
                    status: Some(404),
                    message: "gone".to_owned(),
                },
                None,
            ),
            // A write a proxy redirected, which `knobas_http` refuses rather
            // than follow (#1640): an address the reader has to fix.
            (
                SourceError::Protocol {
                    status: Some(301),
                    message: "HTTP 301 Moved Permanently: the write was redirected to /x/"
                        .to_owned(),
                },
                None,
            ),
            (
                SourceError::protocol("this adapter does not accept comment"),
                None,
            ),
        ] {
            assert_eq!(retryable(&error, None), expected, "{error:?}");
        }
    }
}
