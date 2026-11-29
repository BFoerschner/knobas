//! Every call into an external adapter has a deadline and a memory cap
//! (ADR-0028, issue #1204).
//!
//! **The deadline counts the time the component itself runs** (#2656,
//! ADR-0065 *The deadline and the other limits*): the call's wall time less
//! every stretch in which it waits on knobas. A wait on the sink does not
//! count ([`waiting`]), nor does a wait on a request in flight (its wait on
//! the instance's quota included, and each wait for the next piece of its
//! body); its own code, instantiating it, writing a request's body (which a
//! component may do after it hands the request over), and a wait on a
//! timer it set do. Its own code counts even while one of its requests is
//! in flight: a request leaves time out only while the call is not polled,
//! since the component runs inside the poll (#2694, [`OwnTime::beside`]).
//! So a timer it waits on while a request is in flight is left out with
//! the request, until that request's own bound ends it. A built-in's
//! sync has no total deadline, and a component's large sync is no longer
//! stopped for the time it spent on requests and on the mirror: XWiki needs
//! four requests a page, so a thousand pages take 800 s at five a second.
//! What still bounds a wait is the wait's own bound: each request's timeout
//! and the pacing budget ([`crate::net`]).
//!
//! The engine runs with epoch interruption, and a ticker thread moves the
//! epoch every [`TICK`]; at each tick running WASM yields to the executor,
//! so a component that spins forever is still a future that can be
//! dropped. [`bounded`] drops it once its own time reaches the deadline:
//! the store goes with it, and nothing the component did outlives the call.
//!
//! **The memory cap** bounds the linear memories and tables of one call's
//! store, all of them together. A growth past it traps the call at once, naming the cap,
//! rather than answering `-1` for the component to turn into an abort with
//! no reason in it. It is also what bounds an outgoing request body, which
//! the host buffers ([`crate::net`]).
//!
//! Both default to [`DEFAULT_DEADLINE`] and [`DEFAULT_MEMORY_MIB`]. A
//! manifest may ask for more, up to [`MAX_DEADLINE`] and [`MAX_MEMORY_MIB`];
//! install refuses one that asks above either ([`Limits::from_manifest`]).
//!
//! **The kept memory's bound** (#2665, ADR-0065 *The kept memory*) is not a
//! call's: it bounds what the host keeps for one source between calls, every
//! name and value together. [`DEFAULT_KEPT_KIB`], and a manifest may ask for
//! up to [`MAX_KEPT_KIB`]. A write past it is refused to the component.
//!
//! **The log** (#1641). Neither bounds what a component writes to the
//! reader's log through `log`, which lands in the app's log file: a line is
//! cut to [`LOG_LINE_BYTES`], and one call writes [`LOG_BURST`] lines and
//! then one each [`LOG_REFILL`] ([`LogBudget`]). The lines over that are
//! dropped and counted, and the count is logged once the component writes
//! again, or when the call ends. At [`MAX_DEADLINE`] that is under 15 MiB a
//! call.

use std::borrow::Cow;
use std::future::Future;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use knobas_source::SourceError;
use wasmtime::{Config, Engine, ResourceLimiter};

/// What a call gets when the manifest asks for nothing: ten minutes of the
/// component's own running time ([module](self) docs). The time it waits
/// on requests and on the sink is not counted, so this bounds a component
/// that loops, not a large sync.
pub const DEFAULT_DEADLINE: Duration = Duration::from_secs(600);

/// The most a manifest may ask for: an hour.
pub const MAX_DEADLINE: Duration = Duration::from_secs(3_600);

/// The most a docs projection may take, whatever deadline the adapter asks
/// for (#2442, spec #2432 story 48: drawing a page never hangs). A page open
/// and a search wait on it, one call per page, and a projection reads one
/// payload it is handed with no network, which takes milliseconds; the
/// adapter's own deadline is sized for a first sync.
pub const PROJECTION_DEADLINE: Duration = Duration::from_secs(5);

/// What a call's store may hold when the manifest asks for nothing.
pub const DEFAULT_MEMORY_MIB: u32 = 256;

/// The most a manifest may ask for.
pub const MAX_MEMORY_MIB: u32 = 1_024;

/// What one source's kept memory may hold when the manifest asks for
/// nothing, in KiB: a session, an account and a few small answers.
pub const DEFAULT_KEPT_KIB: u32 = 1_024;

/// The most a manifest may ask for, in KiB: room for a pull request's diffs
/// fetched behind a page, per source, in the reader's memory.
pub const MAX_KEPT_KIB: u32 = 64 * 1_024;

/// How often the epoch moves, which is how often running WASM yields.
pub const TICK: Duration = Duration::from_millis(50);

/// The most of one log message the host writes.
pub const LOG_LINE_BYTES: usize = 4 << 10;

/// The log lines one call writes before [`LOG_REFILL`] paces it.
pub const LOG_BURST: u64 = 100;

/// How often a call that spent [`LOG_BURST`] may write one more line.
pub const LOG_REFILL: Duration = Duration::from_secs(1);

const MIB: u64 = 1024 * 1024;

/// One adapter's limits, applied to every call into it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// The running time one call may take: its wall time less its waits on
    /// knobas ([module](self) docs).
    pub deadline: Duration,
    /// What one call's store may hold in its linear memories, in MiB.
    pub memory_mib: u32,
    /// What one source's kept memory may hold between calls, in KiB.
    pub kept_kib: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            deadline: DEFAULT_DEADLINE,
            memory_mib: DEFAULT_MEMORY_MIB,
            kept_kib: DEFAULT_KEPT_KIB,
        }
    }
}

impl Limits {
    /// The limits a manifest asks for, each absent one at its default.
    ///
    /// # Errors
    ///
    /// The reason, when either is zero or above the host's maximum.
    pub fn from_manifest(asked: &crate::manifest::Limits) -> Result<Self, String> {
        let mut limits = Self::default();
        if let Some(secs) = asked.deadline_secs {
            let max = MAX_DEADLINE.as_secs();
            if secs == 0 || u64::from(secs) > max {
                return Err(format!(
                    "limits.deadline_secs {secs} is outside what this knobas allows (1 to {max})"
                ));
            }
            limits.deadline = Duration::from_secs(secs.into());
        }
        if let Some(mib) = asked.memory_mib {
            if mib == 0 || mib > MAX_MEMORY_MIB {
                return Err(format!(
                    "limits.memory_mib {mib} is outside what this knobas allows (1 to \
                     {MAX_MEMORY_MIB})"
                ));
            }
            limits.memory_mib = mib;
        }
        if let Some(kib) = asked.kept_kib {
            if kib == 0 || kib > MAX_KEPT_KIB {
                return Err(format!(
                    "limits.kept_kib {kib} is outside what this knobas allows (1 to \
                     {MAX_KEPT_KIB})"
                ));
            }
            limits.kept_kib = kib;
        }
        Ok(limits)
    }

    /// The memory cap in bytes.
    #[must_use]
    pub fn memory_bytes(self) -> u64 {
        u64::from(self.memory_mib) * MIB
    }

    /// The kept memory's bound in bytes.
    #[must_use]
    pub fn kept_bytes(self) -> u64 {
        u64::from(self.kept_kib) * 1024
    }
}

/// Which limit a call passed. Its text is what the source's health line
/// reads after "was stopped at".
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Exceeded {
    #[error("its deadline of {} s", .0.as_secs())]
    Deadline(Duration),
    #[error("its memory cap of {0} MiB")]
    Memory(u32),
}

impl Exceeded {
    /// The call's failure: the run ends failed with this (ADR-0005).
    pub fn into_error(self, kind: &str) -> SourceError {
        SourceError::protocol(format!(
            "the external adapter {kind:?} was stopped at {self}"
        ))
    }
}

/// `message` cut to [`LOG_LINE_BYTES`] at a character boundary, saying how
/// much was cut.
#[must_use]
pub fn log_line(message: &str) -> Cow<'_, str> {
    if message.len() <= LOG_LINE_BYTES {
        return Cow::Borrowed(message);
    }
    let mut end = LOG_LINE_BYTES;
    while !message.is_char_boundary(end) {
        end -= 1;
    }
    Cow::Owned(format!(
        "{}… ({} bytes cut)",
        &message[..end],
        message.len() - end
    ))
}

/// One call's log lines: [`LOG_BURST`] of them, and one more each
/// [`LOG_REFILL`] after.
#[derive(Debug)]
pub struct LogBudget {
    /// Lines that may be written now.
    credit: u64,
    /// When the credit was last topped up.
    since: Instant,
    /// Lines refused since [`LogBudget::take_dropped`] last asked.
    dropped: u64,
}

impl LogBudget {
    /// A full budget at `now`.
    #[must_use]
    pub fn new(now: Instant) -> Self {
        Self {
            credit: LOG_BURST,
            since: now,
            dropped: 0,
        }
    }

    /// Whether a line may be written at `now`. One that may not is
    /// counted.
    pub fn admit(&mut self, now: Instant) -> bool {
        let earned = now.saturating_duration_since(self.since).as_nanos() / LOG_REFILL.as_nanos();
        let earned = u64::try_from(earned).unwrap_or(u64::MAX);
        if earned > 0 {
            self.credit = self.credit.saturating_add(earned).min(LOG_BURST);
            self.since = if self.credit == LOG_BURST {
                now
            } else {
                self.since + LOG_REFILL * u32::try_from(earned).unwrap_or(u32::MAX)
            };
        }
        if self.credit == 0 {
            self.dropped += 1;
            return false;
        }
        self.credit -= 1;
        true
    }

    /// The lines refused since the last ask.
    pub fn take_dropped(&mut self) -> u64 {
        std::mem::take(&mut self.dropped)
    }
}

/// The store's limiter: the memory cap over all of its linear memories and
/// tables.
pub struct MemoryCap {
    mib: u32,
    cap: usize,
    /// Bytes the store's memories hold now, summed.
    memories: usize,
    /// Bytes the store's tables hold now, summed, at [`TABLE_ELEMENT_BYTES`]
    /// an element: a table is host memory too, and a growth the cap did not
    /// see could ask the host for more than it has.
    tables: usize,
}

/// What one table element is counted as: the widest a wasmtime table
/// element is, so the count is never under what the host holds.
const TABLE_ELEMENT_BYTES: usize = 16;

impl MemoryCap {
    /// The cap `limits` set, over a store that holds nothing yet.
    #[must_use]
    pub fn new(limits: Limits) -> Self {
        Self {
            mib: limits.memory_mib,
            cap: usize::try_from(limits.memory_bytes()).unwrap_or(usize::MAX),
            memories: 0,
            tables: 0,
        }
    }
}

impl ResourceLimiter for MemoryCap {
    fn memory_growing(
        &mut self,
        current: usize,
        desired: usize,
        _maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        let memories = (self.memories - current.min(self.memories)).saturating_add(desired);
        if memories.saturating_add(self.tables) > self.cap {
            return Err(Exceeded::Memory(self.mib).into());
        }
        self.memories = memories;
        Ok(true)
    }

    fn table_growing(
        &mut self,
        current: usize,
        desired: usize,
        _maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        let current = current.saturating_mul(TABLE_ELEMENT_BYTES);
        let desired = desired.saturating_mul(TABLE_ELEMENT_BYTES);
        let tables = (self.tables - current.min(self.tables)).saturating_add(desired);
        if tables.saturating_add(self.memories) > self.cap {
            return Err(Exceeded::Memory(self.mib).into());
        }
        self.tables = tables;
        Ok(true)
    }
}

/// The process's one engine, with epoch interruption, and the ticker that
/// moves its epoch. Every adapter compiles and runs on it.
pub(crate) fn engine() -> &'static Engine {
    static ENGINE: OnceLock<Engine> = OnceLock::new();
    ENGINE.get_or_init(|| {
        let mut config = Config::new();
        config.epoch_interruption(true);
        // wasmtime's macOS mach-port trap handler aborts the process when its
        // `mach_msg` returns anything but success (#1257). Signal handlers, as
        // on Linux, have no such thread to die.
        config.macos_use_mach_ports(false);
        let engine = Engine::new(&config).expect("the host's engine configuration is valid");
        let ticking = engine.clone();
        std::thread::Builder::new()
            .name("knobas-wasm-epoch".into())
            .spawn(move || {
                loop {
                    std::thread::sleep(TICK);
                    ticking.increment_epoch();
                }
            })
            .expect("the epoch ticker starts");
        engine
    })
}

/// One call's own running time (#2656, #2694), on tokio's clock, as every
/// timer around a call is (#1925): its wall time less the stretches in
/// which it waits on knobas. Two kinds of wait leave time out:
///
/// - **held**: the component is inside a host call until the wait ends (a
///   wait on the sink, [`waiting`]), so none of its code runs meanwhile,
///   and the stretch is left out whatever else happens;
/// - **beside**: a request in flight, a read of its body that found
///   nothing yet ([`OwnTime::beside`]). The component may run its own code
///   while one is open, so such a stretch is left out only while the call
///   is not being polled, which is where the component's code runs: a
///   component that waits on the request returns pending, one that computes
///   beside it does not. A beside wait may also end on its own at an
///   expiry, for a wait only a later read would close.
///
/// Not told apart: a component that waits on a timer of its own while a
/// request is in flight is not polled either, so that stretch is left out
/// with the request (#2694, ruling 3). The request's own bounds end it
/// (the pacing budget, the per-request timeout), so only a component that
/// keeps sending requests keeps it up, and that one looks like a large
/// sync.
///
/// Under a paused clock the time inside a poll is none (the clock moves
/// only while the runtime is idle), so a paused-clock test witnesses what
/// is left out, and a component's running is witnessed on the real clock.
pub(crate) struct OwnTime {
    state: Mutex<OwnState>,
}

struct OwnState {
    started: tokio::time::Instant,
    /// Left out up to `mark`.
    waited: Duration,
    /// When the waits, or whether the call is polled, last changed.
    mark: tokio::time::Instant,
    /// Whether the call's future is being polled now.
    polled: bool,
    /// Held waits open now.
    held: usize,
    /// Beside waits open now, each with when it stops leaving time out.
    beside: Vec<Option<tokio::time::Instant>>,
}

impl OwnState {
    /// What is left out from `mark` to `now`. Nothing changed in between,
    /// so it is all of it, none of it, or the part before the last beside
    /// wait's expiry.
    fn left_out(&self, now: tokio::time::Instant) -> Duration {
        let until = if self.held > 0 {
            now
        } else if self.polled || self.beside.is_empty() {
            self.mark
        } else if self.beside.iter().any(Option::is_none) {
            now
        } else {
            self.beside
                .iter()
                .flatten()
                .max()
                .copied()
                .map_or(self.mark, |end| end.min(now))
        };
        until.saturating_duration_since(self.mark)
    }

    /// Settle what was left out up to now, before a change.
    fn settle(&mut self) {
        let now = tokio::time::Instant::now();
        self.waited += self.left_out(now);
        self.mark = now;
    }
}

impl OwnTime {
    fn new() -> Arc<Self> {
        let now = tokio::time::Instant::now();
        Arc::new(Self {
            state: Mutex::new(OwnState {
                started: now,
                waited: Duration::ZERO,
                mark: now,
                polled: false,
                held: 0,
                beside: Vec::new(),
            }),
        })
    }

    fn state(&self) -> std::sync::MutexGuard<'_, OwnState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The running time so far.
    fn spent(&self) -> Duration {
        let now = tokio::time::Instant::now();
        let state = self.state();
        let waited = state.waited + state.left_out(now);
        now.saturating_duration_since(state.started)
            .saturating_sub(waited)
    }

    /// Mark whether the call's future is being polled: its code runs there.
    fn mark_polled(&self, polled: bool) {
        let mut state = self.state();
        state.settle();
        state.polled = polled;
    }

    /// A wait the component is held in, until the answer is dropped.
    fn held(self: &Arc<Self>) -> Waiting {
        let mut state = self.state();
        state.settle();
        state.held += 1;
        Waiting {
            time: Arc::clone(self),
            kind: WaitKind::Held,
        }
    }

    /// A wait beside the component's own code, until the answer is dropped
    /// or `until`, whichever comes first.
    pub(crate) fn beside(self: &Arc<Self>, until: Option<tokio::time::Instant>) -> Waiting {
        let mut state = self.state();
        state.settle();
        state.beside.push(until);
        Waiting {
            time: Arc::clone(self),
            kind: WaitKind::Beside(until),
        }
    }
}

/// One open wait on knobas: the call's deadline leaves out the time until
/// it is dropped, as [`OwnTime`] says.
pub(crate) struct Waiting {
    time: Arc<OwnTime>,
    kind: WaitKind,
}

/// The two kinds of wait [`OwnTime`] tells apart.
#[derive(Clone, Copy)]
enum WaitKind {
    /// The component is held in a host call until the wait ends.
    Held,
    /// Beside the component's code, until its expiry if it has one.
    Beside(Option<tokio::time::Instant>),
}

impl Drop for Waiting {
    fn drop(&mut self) {
        let mut state = self.time.state();
        state.settle();
        match self.kind {
            WaitKind::Held => state.held -= 1,
            WaitKind::Beside(until) => {
                if let Some(at) = state.beside.iter().position(|open| *open == until) {
                    state.beside.swap_remove(at);
                }
            }
        }
    }
}

tokio::task_local! {
    /// The running time of the call [`bounded`] holds.
    static CALL: Arc<OwnTime>;
}

/// The running time of the call this task runs under [`bounded`], for a
/// wait that ends on another task (a request's body); `None` outside one.
pub(crate) fn call_time() -> Option<Arc<OwnTime>> {
    CALL.try_with(Arc::clone).ok()
}

/// A wait on knobas that the component is held in, which the call this
/// task runs under [`bounded`] does not count, until the answer is dropped:
/// a wait on the sink, on the read's held trees. `None` outside such a
/// call.
pub(crate) fn waiting() -> Option<Waiting> {
    CALL.try_with(OwnTime::held).ok()
}

/// Marks its [`OwnTime`] not polled when a poll ends, however it ends.
struct PollEnds<'a>(&'a OwnTime);

impl Drop for PollEnds<'_> {
    fn drop(&mut self) {
        self.0.mark_polled(false);
    }
}

/// `call` into `adapter`, stopped once its own running time reaches the
/// adapter's deadline ([module](self) docs).
///
/// Its own time grows no faster than the wall clock, so a wait of what is
/// left of the deadline never oversleeps it: the call is woken that much
/// later, and stopped then if its waits on knobas left it none.
pub(crate) async fn bounded<T>(
    adapter: &crate::WasmAdapter,
    call: impl Future<Output = Result<T, SourceError>>,
) -> Result<T, SourceError> {
    let deadline = adapter.limits().deadline;
    run_within(deadline, call)
        .await
        .unwrap_or_else(|exceeded| Err(exceeded.into_error(adapter.kind())))
}

/// `call`, or [`Exceeded::Deadline`] once its own running time reaches
/// `deadline`.
async fn run_within<F: Future>(deadline: Duration, call: F) -> Result<F::Output, Exceeded> {
    let time = OwnTime::new();
    let mut scoped = std::pin::pin!(CALL.scope(Arc::clone(&time), call));
    // The component's code runs inside the call's poll (#2694).
    let mut call = std::future::poll_fn(|cx| {
        time.mark_polled(true);
        let _ends = PollEnds(&time);
        scoped.as_mut().poll(cx)
    });
    loop {
        let left = deadline.saturating_sub(time.spent());
        if left.is_zero() {
            return Err(Exceeded::Deadline(deadline));
        }
        if let Ok(answer) = tokio::time::timeout(left, &mut call).await {
            return Ok(answer);
        }
    }
}

/// `call` into `adapter`, stopped at `deadline` of wall time: a docs call,
/// which has no way out and so nothing to wait on (#2442).
pub(crate) async fn bounded_by<T>(
    adapter: &crate::WasmAdapter,
    deadline: Duration,
    call: impl Future<Output = Result<T, SourceError>>,
) -> Result<T, SourceError> {
    // A clock of its own, so a projection the sync's pump runs inside the
    // sync's call does not count its waits there.
    let call = CALL.scope(OwnTime::new(), call);
    match tokio::time::timeout(deadline, call).await {
        Ok(answer) => answer,
        Err(_) => Err(Exceeded::Deadline(deadline).into_error(adapter.kind())),
    }
}

/// The limit a trap names, if it was one.
pub(crate) fn exceeded(error: &wasmtime::Error) -> Option<Exceeded> {
    error.downcast_ref::<Exceeded>().copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_log_message_is_cut_at_a_character_boundary_saying_how_much() {
        let short = "ä".repeat(2048);
        assert_eq!(log_line(&short), short);
        // 1 + 8192 bytes; the 4096th falls inside a character, so 4095
        // stay and 4098 are cut.
        let long = format!("x{}", "ä".repeat(4096));
        let cut = log_line(&long);
        assert!(cut.starts_with(&format!("x{}", "ä".repeat(2047))), "{cut}");
        assert!(
            cut.ends_with("ä… (4098 bytes cut)"),
            "{}",
            &cut[cut.len() - 30..]
        );
    }

    #[test]
    fn a_call_logs_its_burst_then_one_line_a_second() {
        let start = std::time::Instant::now();
        let at = |ms: u64| start + std::time::Duration::from_millis(ms);
        let mut budget = LogBudget::new(start);
        let burst = (0..150).filter(|_| budget.admit(start)).count();
        assert_eq!((burst, budget.take_dropped()), (100, 50));
        assert!(!budget.admit(at(999)));
        assert!(budget.admit(at(1000)));
        assert!(!budget.admit(at(1500)));
        assert!(budget.admit(at(2000)));
        // A quiet ten seconds earns ten lines, never more than the burst.
        let later = (0..20).filter(|_| budget.admit(at(12_000))).count();
        assert_eq!((later, budget.take_dropped()), (10, 12));
        let quiet = (0..150).filter(|_| budget.admit(at(1_000_000))).count();
        assert_eq!(quiet, 100);
    }

    /// The kept memory's bound (#2665): the default when the manifest asks
    /// for none, what it asks for up to the host's maximum, and refused at
    /// zero or above it.
    #[test]
    fn the_kept_bound_is_the_manifest_s_within_the_host_s_maximum() {
        let asked = |kib| crate::manifest::Limits {
            kept_kib: kib,
            ..crate::manifest::Limits::default()
        };
        let none = Limits::from_manifest(&asked(None)).unwrap();
        assert_eq!((none.kept_kib, none.kept_bytes()), (1_024, 1 << 20));
        assert_eq!(
            Limits::from_manifest(&asked(Some(65_536)))
                .unwrap()
                .kept_kib,
            65_536
        );
        for refused in [0, 65_537] {
            let error = Limits::from_manifest(&asked(Some(refused))).unwrap_err();
            assert_eq!(
                error,
                format!(
                    "limits.kept_kib {refused} is outside what this knobas allows (1 to 65536)"
                )
            );
        }
    }

    /// Own time is the wall time less the stretches in which any wait was
    /// open: two overlapping waits count once, and the time between waits
    /// counts (#2656).
    #[tokio::test(start_paused = true)]
    async fn own_time_leaves_out_the_waits_counting_overlaps_once() {
        let ms = Duration::from_millis;
        let time = OwnTime::new();
        tokio::time::sleep(ms(100)).await;
        let first = time.beside(None);
        tokio::time::sleep(ms(300)).await;
        let second = time.held();
        tokio::time::sleep(ms(200)).await;
        assert_eq!(time.spent(), ms(100), "an open wait does not count");
        drop(first);
        tokio::time::sleep(ms(200)).await;
        drop(second);
        tokio::time::sleep(ms(50)).await;
        assert_eq!(time.spent(), ms(150));
    }

    /// A wait beside the component's code leaves time out only while the
    /// call is not polled, where its code runs; a wait it is held in leaves
    /// it out polled or not (#2694). Two requests in flight together, the
    /// component computing beside them for 300 ms and then waiting on them
    /// for 200 ms, count 300 ms.
    #[tokio::test(start_paused = true)]
    async fn a_wait_beside_the_component_leaves_out_only_the_unpolled_time() {
        let ms = Duration::from_millis;
        let time = OwnTime::new();
        let first = time.beside(None);
        let second = time.beside(None);
        time.mark_polled(true);
        tokio::time::sleep(ms(300)).await;
        assert_eq!(time.spent(), ms(300), "its code ran beside them");
        time.mark_polled(false);
        tokio::time::sleep(ms(200)).await;
        drop(first);
        tokio::time::sleep(ms(100)).await;
        assert_eq!(time.spent(), ms(300), "it waited on them");
        drop(second);
        time.mark_polled(true);
        let held = time.held();
        tokio::time::sleep(ms(400)).await;
        drop(held);
        time.mark_polled(false);
        assert_eq!(time.spent(), ms(300), "held in a host call while polled");
        tokio::time::sleep(ms(50)).await;
        assert_eq!(time.spent(), ms(350), "no wait open");
    }

    /// A beside wait with an expiry leaves time out only until it, however
    /// long it stays open: a body read that never polls again (#2694). The
    /// latest open expiry is the one that counts.
    #[tokio::test(start_paused = true)]
    async fn a_beside_wait_stops_leaving_time_out_at_its_expiry() {
        let ms = Duration::from_millis;
        let time = OwnTime::new();
        let now = tokio::time::Instant::now();
        let short = time.beside(Some(now + ms(100)));
        let long = time.beside(Some(now + ms(250)));
        tokio::time::sleep(ms(400)).await;
        assert_eq!(time.spent(), ms(150), "left out up to the later expiry");
        drop(long);
        tokio::time::sleep(ms(100)).await;
        assert_eq!(time.spent(), ms(250), "an expired wait leaves nothing out");
        drop(short);
        assert_eq!(time.spent(), ms(250));
    }

    /// A call that never waits is stopped at its deadline of wall time; one
    /// whose waits pass it is not (#2656).
    #[tokio::test(start_paused = true)]
    async fn the_deadline_counts_the_running_time_only() {
        let deadline = Duration::from_secs(1);
        let busy = async {
            let waited = waiting().expect("inside a bounded call");
            tokio::time::sleep(deadline * 5).await;
            drop(waited);
            tokio::time::sleep(deadline / 2).await;
        };
        assert!(run_within(deadline, busy).await.is_ok());
        let spinning = tokio::time::sleep(deadline * 2);
        let started = tokio::time::Instant::now();
        assert!(run_within(deadline, spinning).await.is_err());
        assert_eq!(started.elapsed(), deadline);
    }

    fn cap_of(mib: u32) -> MemoryCap {
        MemoryCap::new(Limits {
            memory_mib: mib,
            ..Limits::default()
        })
    }

    /// A table is host memory too: a growth past the cap traps naming it,
    /// rather than asking the host for whatever the component wants.
    #[test]
    fn a_table_growth_past_the_cap_is_refused_naming_it() {
        let mut cap = cap_of(1);
        assert!(cap.table_growing(0, 1_000, None).unwrap());
        let error = cap.table_growing(1_000, usize::MAX / 2, None).unwrap_err();
        assert_eq!(exceeded(&error), Some(Exceeded::Memory(1)));
    }

    /// Memories and tables share the one cap.
    #[test]
    fn memories_and_tables_count_against_one_cap() {
        let mut cap = cap_of(1);
        assert!(cap.memory_growing(0, 768 * 1024, None).unwrap());
        let error = cap.table_growing(0, 32 * 1024, None).unwrap_err();
        assert_eq!(exceeded(&error), Some(Exceeded::Memory(1)));
        assert!(cap.table_growing(0, 1_024, None).unwrap());
        let error = cap
            .memory_growing(768 * 1024, 1024 * 1024, None)
            .unwrap_err();
        assert_eq!(exceeded(&error), Some(Exceeded::Memory(1)));
    }
}
