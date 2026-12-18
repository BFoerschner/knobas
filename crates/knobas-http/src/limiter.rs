//! The rate limit, one per instance (#1630).
//!
//! Every [`HttpClient`](crate::HttpClient) is built for a single call's worth
//! of work -- a sync run, a live read, one flush of the write queue -- and
//! several run at once, so a limiter inside the client would give each its own
//! fresh burst and one knobas several times the quota the reader configured.
//! The limiter therefore lives here, process-wide, keyed by the instance's
//! **origin** (scheme, host, port): every client built for that origin, in any
//! task, waits on the same one. Two sources on one server share it too, since
//! the server's lockout counts per server, not per source.
//!
//! Where two configurations name different quotas for one origin, **the
//! stricter wins**, field by field: the lower rate and the lower burst.
//!
//! **A quota loosens once nobody asks for the stricter one** (#1728). Each
//! [`InstanceLimiter`] -- and so each `HttpClient` -- holds a registration,
//! and its origin's quota is the stricter of the registrations still alive.
//! A client lives as long as the run, read or flush that built it, so a
//! source edited to a looser quota, a quota tried in a draft's *Test
//! connection*, or a deleted source stops holding the origin down once the
//! last client built from it is gone. The quota is worked out again when the
//! next limiter for the origin is built: one already held keeps waiting on
//! what governed when the last one was.
//!
//! A changed quota is a new limiter, which every holder waits on
//! from its next request. Two sources at different quotas on one server,
//! syncing one after the other, would be handed a fresh burst on every
//! alternation if either kind of change started full. Both count the
//! **quiet**: the time since any of the origin's limiters last let a request
//! through (#1764). A **loosening** starts with what the looser rate refills
//! in the quiet, at most its burst, and nothing of what the limiter it
//! replaces had left (#1728, #1771). A **tightening** starts with the credit
//! the limiter it replaces had left (#1740): as many seconds of the stricter
//! rate as the old limiter's unspent requests were seconds of its own, or, if
//! more, what the stricter rate refills in the quiet, at most the stricter
//! burst. Either change after a quiet at least as long as the new burst's
//! refill therefore has the whole new burst, as in #1630; a loosening right
//! after a request starts drained, and a tightening has what was left.
//!
//! [`InstanceLimiter`] is public so a sender outside [`HttpClient`] -- the
//! wasm host's network policy (#1631) -- can wait on the same quota.
//!
//! **The clock is tokio's** (#1925): every limiter reads
//! [`tokio::time::Instant`] and waits with [`tokio::time::sleep`], as the
//! send budget and every timeout around it do. Outside a test that is
//! `std::time::Instant`, which the quiet a quota change is credited with
//! read already. On macOS it stops while the machine sleeps, where
//! governor's quanta clock read the raw counter, which runs on: a quota no
//! longer refills across a suspend, so the limiter wakes as it slept, and a
//! drained one hands out its next request at most one refill interval later
//! than before, never sooner. A test that pauses tokio's clock moves the
//! quota with the budget, so it can assert what a quota lets through exactly,
//! where governor's own clock and timer would have kept wall time under it.
//!
//! **A person's request goes ahead of the sync's** (the priority lane,
//! 2026-11-13). The quota is shared by the background sync and by the read a
//! person is waiting for, and a sync keeps it full, so before the lane a
//! person's read queued behind sync requests: a first open of a file on a
//! forge without a clone took five to seven seconds against a Gitea that
//! answers each request in fifty milliseconds. Every request now waits in a
//! [`Lane`], read from the task it is sent on ([`on_lane`]). A request in
//! [`Lane::Background`] -- a sync run, the write queue's tick -- yields while
//! any [`Lane::Interactive`] request for the same origin is waiting on the
//! quota or, sent through [`HttpClient`](crate::HttpClient) or the wasm
//! host, for its answer ([`Sending`]), and goes again once none is;
//! everything not marked is interactive. The answer counts because the
//! quota is not all a busy server spends: measured on the scale estate, a
//! Gitea that answers a pull request in 50 ms took 2.2 s with a backfill's
//! eight repositories in flight, so a sync that only gave up its turn at the
//! quota still loaded the server under the person's read. And the sync
//! **leaves half the burst** ([`Paced`]): a background request goes only
//! while half the burst could still go at once after it, so a page's first
//! requests go at once even while a sync keeps the quota full, rather than
//! one a refill apart. The lane only decides **who takes which request the
//! quota lets through**: every request of either lane passes the same
//! limiter, so the origin sees no more requests a second, and no bigger
//! burst, than before.
//!
//! **A read behind a drawn answer waits as the sync does** ([`behind`], the
//! ux16 overs pass, 2026-11-17; ADR-0042): a page draws what knobas held and
//! the app reads the source again behind it; nobody waits on that read, so
//! its requests go in [`Lane::Background`]. Before, they were interactive,
//! and on Björn's PC a branch's standing read behind Compare put eight
//! requests on Gitea beside the compare's two, which then took 600 ms at 6x
//! where it takes 40 to 90 alone. [`is_behind`] tells such a read from the
//! sync's, for what treats the lane as the sync's.
//!
//! **The sync is not starved** ([`BACKGROUND_FLOOR`]): once an origin's
//! background requests have stood aside for a second without one let
//! through, they stop yielding and keep no reserve, and a person's requests
//! let them have the next request the quota lets through (2026-11-15: before,
//! one past the floor only raced every waiting person's request for each
//! refill, and with a hundred of them waiting lost nearly every time). A
//! person's requests that trickle below the quota leave the sync the rest of
//! it; ones that fill it for longer than a second still leave the sync about
//! one request a second.
//!
//! **Standing aside is not the sync's own wait** (the ux12 Windows pass,
//! 2026-11-15): the time a background request waits while a person's
//! requests hold the origin is not counted against the time it may wait
//! ([`InstanceLimiter::until_ready_sending`], and
//! [`SEND_BUDGET`](crate::SEND_BUDGET) beside it), for at most
//! [`STAND_ASIDE_CEILING`] more.
//!
//! **The sync keeps few requests on the server, and waits out a page's
//! rounds** (the ux13 Windows pass, 2026-11-15). Standing aside holds back
//! the sync's next requests, not the ones it already sent: with eight
//! repositories walked at once, a person's read reached a Gitea busy with
//! up to eight of the sync's, and a Gitea that answers a branch's view in
//! 300 ms alone took one to three seconds for four at once. A page's read
//! that needs two or three rounds, each sent on the answer of the one before,
//! also let the sync's waiting requests through in the moment between them, so
//! each round met a server freshly loaded. So an origin's background requests
//! have at most [`BACKGROUND_IN_FLIGHT`] in flight at once while a person
//! reads it (a request's place held from before its wait on the quota until
//! its answer is in, [`Sending`]), and they stand aside for
//! [`INTERACTIVE_LINGER`] past a person's last answer (of a request held over
//! its answer: one that only waited on the quota has no next round to wait
//! for). Neither changes what the quota lets through: the cap only lowers how
//! many of the sync's are on the server when a person's arrives, and the
//! linger is inside the [`BACKGROUND_FLOOR`] like any standing aside. Waiting
//! for a place in flight is not the sync's own wait either: it is the server's
//! time on the sync's earlier requests, which each request's own timeout
//! bounds.
//!
//! **While nobody reads the server the sync keeps more on it** (#2926). Two
//! at a time only slowed a sync nobody was beside: one whose requests take
//! 200 ms each got ten a second however high its quota. So an origin has two
//! caps, and which applies is the [`Lane::Interactive`] requests' doing:
//!
//! * [`BACKGROUND_IN_FLIGHT`] (two) while one waits or is out, and for
//!   [`QUIET_PERIOD`] after the last ended;
//! * [`BACKGROUND_IN_FLIGHT_QUIET`] (eight) otherwise.
//!
//! A person who comes while more than two are out finds those and no others:
//! nothing recalls a request already sent, but the sync's next leaves only
//! once fewer than two are out, past [`BACKGROUND_FLOOR`] too, and one that
//! had its place and still waited on the quota gives the place back. Nor does
//! a person's request wait for the sync's turn at the floor while the sync has
//! none it may send. So the first read waits at worst for eight answers, on a
//! server that gives them one at a time, where it waited for two; a server
//! that answers nine at once holds it for none. Neither cap changes the quota:
//! a quiet server gets no more a second, and no bigger burst, than the reader
//! allowed. A page's own reads in this lane, [`behind`] what it drew or
//! [`ahead`] of a press, share two places among them at either cap: a page
//! drawn from what knobas held sends nothing interactive, and the next press
//! would meet all of them. At either, at most two of the sync's wait on the
//! quota, so a low one has no more of them racing for it than before.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::num::NonZeroU32;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex, PoisonError, Weak};
use std::time::Duration;

use knobas_source::SourceError;
use tokio::time::Instant;

/// One instance origin's share of the process-wide rate limit.
///
/// Cloning is cheap and every clone waits on the same quota, as does every
/// other `InstanceLimiter` built for the same origin. A clone is the same
/// holder: the quota it asked for counts until the last clone is dropped.
#[derive(Clone)]
pub struct InstanceLimiter {
    slot: Arc<Slot>,
    /// What keeps this holder's quota counted ([`Slot::register`]).
    _registration: Arc<Registration>,
}

impl std::fmt::Debug for InstanceLimiter {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let rate = self.slot.current().rate;
        formatter
            .debug_struct("InstanceLimiter")
            .field("origin", &self.slot.origin)
            .field("per_second", &rate.per_second)
            .field("burst", &rate.burst)
            .finish()
    }
}

impl InstanceLimiter {
    /// The limiter for `url`'s origin, asking for `per_second` sustained and
    /// `burst` at once. A zero in either reads as one: a misconfigured `0/s`
    /// means "one", not "never".
    ///
    /// The origin's quota becomes the stricter of this one and every other
    /// still held (the lower of each field): asking for less tightens it for
    /// every holder, and asking for more is paced by what a live holder
    /// asked for. Once no holder of a stricter quota is left, the next
    /// limiter built for the origin loosens it.
    ///
    /// # Errors
    ///
    /// [`SourceError::Protocol`] if `url` is not an http(s) URL.
    pub fn for_url(url: &str, per_second: u32, burst: u32) -> Result<Self, SourceError> {
        Ok(Self::for_origin(
            &http_url(url)?,
            Rate::new(per_second, burst),
        ))
    }

    /// [`for_url`](Self::for_url) for a URL already parsed and checked.
    pub(crate) fn for_origin(url: &url::Url, rate: Rate) -> Self {
        /// Every origin a client was built for in this process. An entry is
        /// never removed: its limiter has to outlive the client that last
        /// used it, or the next client built a moment later starts on a
        /// fresh burst -- the bug this map exists to close.
        static INSTANCES: LazyLock<Mutex<HashMap<url::Origin, Arc<Slot>>>> =
            LazyLock::new(Mutex::default);

        let mut instances = INSTANCES.lock().unwrap_or_else(PoisonError::into_inner);
        let slot = match instances.entry(url.origin()) {
            Entry::Occupied(known) => Arc::clone(known.get()),
            Entry::Vacant(new) => Arc::clone(new.insert(Arc::new(Slot::new(
                url.origin().ascii_serialization(),
                rate,
            )))),
        };
        // The slot has a lock of its own: the map's is not needed past here.
        drop(instances);
        let registration = slot.register(rate);
        Self {
            slot,
            _registration: registration,
        }
    }

    /// Wait until the quota lets one request through, for at most `within`.
    ///
    /// # Errors
    ///
    /// [`LocalQuota`] if `within` ran out first. Nothing was sent: the wait
    /// is knobas' own, and the instance has not been asked anything.
    ///
    /// The wait is in the [`Lane`] of the task it runs on ([`current_lane`]):
    /// a background one yields to interactive ones for the same origin. An
    /// interactive request counts as waiting until this returns; one that
    /// goes on counting until its answer is in is
    /// [`until_ready_sending`](Self::until_ready_sending)'s.
    pub async fn until_ready_within(&self, within: Duration) -> Result<(), LocalQuota> {
        self.until_ready_sending(within).await.map(Sending::let_go)
    }

    /// [`until_ready_within`](Self::until_ready_within), handing back the
    /// [`Sending`] that keeps an interactive request counted until it is
    /// dropped: held over the request until its answer is in, it keeps the
    /// origin's background requests standing aside for the whole of what a
    /// person waits for, not only its wait on the quota (the priority lane,
    /// 2026-11-13). A background request's holds its place in flight, one of
    /// the origin's [`BACKGROUND_IN_FLIGHT`] or, while nobody reads it,
    /// [`BACKGROUND_IN_FLIGHT_QUIET`], until it is dropped.
    ///
    /// # Errors
    ///
    /// As [`until_ready_within`](Self::until_ready_within).
    pub async fn until_ready_sending(&self, within: Duration) -> Result<Sending, LocalQuota> {
        self.until_ready_counted(within)
            .await
            .map(|(sending, _)| sending)
    }

    /// [`until_ready_sending`](Self::until_ready_sending), handing back
    /// beside the [`Sending`] how long of the wait a background request
    /// stood aside for interactive ones: time `within` did not count.
    ///
    /// **Standing aside is not the sync's own wait** (the ux12 Windows
    /// pass, 2026-11-15). `within` counts only the time no interactive
    /// request held the origin ([`Sending`]), for at most
    /// [`STAND_ASIDE_CEILING`] more: a Gitea run stopped on knobas' own
    /// quota after 45 s while a person's reads filled it, a wait that said
    /// nothing about the forge. A forge that is gone fails a person's
    /// requests too, so it does not hold the sync, and the ceiling ends a
    /// wait behind a person whose requests never stop. An interactive
    /// request's whole wait counts, and it stood aside for nothing.
    ///
    /// # Errors
    ///
    /// As [`until_ready_within`](Self::until_ready_within).
    pub(crate) async fn until_ready_counted(
        &self,
        within: Duration,
    ) -> Result<(Sending, Duration), LocalQuota> {
        if current_lane() == Lane::Interactive {
            let sending = Sending::enter(&self.slot);
            return match tokio::time::timeout(within, self.slot.until_ready()).await {
                Ok(()) => {
                    self.slot.granted();
                    Ok((sending, Duration::ZERO))
                }
                Err(_) => Err(self.ran_out(within)),
            };
        }
        let began = Instant::now();
        // The time spent waiting for a place among the origin's background
        // requests ([`Flight`]): the server's on the sync's own earlier
        // requests, not this one's, so `within` does not count it. Summed,
        // since a person's arrival can take the place back before the request
        // left; the ceiling bounds each wait and not the sum, or a request
        // that gave way late in a long queue would end a run for it.
        let mut room = Duration::ZERO;
        // The time stood aside while holding an earlier place.
        let mut stood = Duration::ZERO;
        loop {
            let waiting = Instant::now();
            let Ok(flight) =
                tokio::time::timeout(STAND_ASIDE_CEILING, Flight::enter(&self.slot)).await
            else {
                return Err(self.ran_out(began.elapsed()));
            };
            room += waiting.elapsed();
            let held_before = self.slot.held_for();
            let stood_now = || stood + self.slot.held_for().saturating_sub(held_before);
            let aside = || room + stood_now().min(STAND_ASIDE_CEILING);
            let mut wait = std::pin::pin!(self.slot.background_ready(flight));
            let sent = loop {
                let left = (within + aside()).saturating_sub(began.elapsed());
                if left.is_zero() {
                    return Err(self.ran_out(began.elapsed()));
                }
                // Woken when what is left at this count runs out, to count
                // again: a person's requests meanwhile moved it on.
                if let Ok(sent) = tokio::time::timeout(left, &mut wait).await {
                    break sent;
                }
            };
            if let Some(flight) = sent {
                self.slot.granted();
                return Ok((Sending(Some(Place::Background(flight))), aside()));
            }
            stood = stood_now();
        }
    }

    /// The [`LocalQuota`] for a wait of `waited` that ran out: also what
    /// [`HttpClient`](crate::HttpClient) reports when a wait ended with no
    /// time left to send in.
    pub(crate) fn ran_out(&self, waited: Duration) -> LocalQuota {
        LocalQuota {
            origin: self.slot.origin.clone(),
            rate: self.slot.current().rate,
            waited,
        }
    }
}

/// A wait on the local quota that ran out of time before the quota let the
/// request through ([`InstanceLimiter::until_ready_within`]).
///
/// Its `Display` names the quota, for a [`SourceError::Protocol`]: the
/// instance was never asked, so the failure is knobas' configuration, never
/// the instance being unreachable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalQuota {
    origin: String,
    rate: Rate,
    waited: Duration,
}

impl std::fmt::Display for LocalQuota {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Rate { per_second, burst } = self.rate;
        let requests = if per_second.get() == 1 {
            "request"
        } else {
            "requests"
        };
        write!(
            formatter,
            "knobas' local rate limit for {} ({per_second} {requests} a second, burst {burst}) \
             had no room for this request within {:.1}s, so it was not sent",
            self.origin,
            self.waited.as_secs_f64()
        )
    }
}

impl std::error::Error for LocalQuota {}

tokio::task_local! {
    /// The quota a call under [`watch_local_quota`] stopped on, if one did.
    /// Shared, so a [`QuotaMark`] taken on the call's task can set it from
    /// another (#2657).
    static STOPPED: Arc<Mutex<Option<LocalQuota>>>;
}

/// Run `call`, and hand back beside its output the [`LocalQuota`] an
/// [`HttpClient`](crate::HttpClient) send inside it stopped on before its
/// first attempt, if one did (#1729).
///
/// Such a send fails [`SourceError::Protocol`] with no status, which is also
/// what a refusal an adapter raises on its own account looks like. The write
/// queue has to tell the two apart -- the first sent nothing, so nothing was
/// refused -- and `SourceError` is frozen, so the mark travels here rather
/// than in the error. It is the quota itself, never a reading of the
/// message, so an adapter that wraps the message keeps it.
///
/// The mark is the call's, not the error's: it says a send inside `call`
/// stopped on the quota, and the last one to do so wins. A send that reached
/// the source and then ran out of budget on the limiter before a retry is
/// not marked: it ends with what the source answered. A send on a task
/// spawned from `call`, or a send outside any watch, is not seen, unless it
/// marks a [`QuotaMark`] taken on `call`'s task, as the wasm host's sends do
/// (#2657). A watch inside a watch keeps its mark to itself.
pub async fn watch_local_quota<F: Future>(call: F) -> (F::Output, Option<LocalQuota>) {
    let stopped = Arc::new(Mutex::new(None));
    let output = STOPPED.scope(Arc::clone(&stopped), call).await;
    let quota = stopped
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take();
    (output, quota)
}

/// Mark the [`watch_local_quota`] this send runs under, if any, as stopped
/// on `quota`.
pub(crate) fn stopped_on(quota: &LocalQuota) {
    // Outside a watch nobody is asking, which is not an error.
    if let Some(mark) = QuotaMark::current() {
        mark.stopped_on(quota);
    }
}

/// The [`watch_local_quota`] a call runs under, for a send on a task of
/// its own to mark (#2657).
///
/// The wasm host sends a component's requests on tasks `wasi:http` spawns,
/// which do not inherit the watch. It takes the mark on the call's task,
/// where the request is handed over, and marks it when the request's wait
/// on the quota runs out before the request leaves, as
/// [`HttpClient::send`](crate::HttpClient::send) marks the watch for a
/// first attempt that never left.
#[derive(Clone)]
pub struct QuotaMark(Arc<Mutex<Option<LocalQuota>>>);

impl std::fmt::Debug for QuotaMark {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("QuotaMark").finish_non_exhaustive()
    }
}

impl QuotaMark {
    /// The watch the task this runs on is under, or `None` outside one.
    #[must_use]
    pub fn current() -> Option<Self> {
        STOPPED.try_with(|stopped| Self(Arc::clone(stopped))).ok()
    }

    /// Mark the watch as stopped on `quota`: what it hands back, unless a
    /// later stop marks it again.
    pub fn stopped_on(&self, quota: &LocalQuota) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(quota.clone());
    }
}

/// Who a request is for, which decides who takes the next request the
/// quota lets through: a person's requests go first ([module](self) docs).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Lane {
    /// A request somebody is waiting for: a page's live read, a hover's
    /// prefetch, a *Test connection*, a write they pressed and watch a toast
    /// for. What every request not marked otherwise is. Not a read behind an
    /// answer a page already drew ([`behind`], the ux16 overs pass,
    /// 2026-11-17): nobody waits on that one.
    #[default]
    Interactive,
    /// A request nobody is waiting on: a sync run, the write queue's tick, a
    /// read asked ahead (`ahead:`), a read behind a drawn answer ([`behind`]).
    /// It yields while an interactive request for its origin waits, for at
    /// most [`BACKGROUND_FLOOR`].
    Background,
}

/// The longest an origin's background requests yield to interactive ones
/// without one let through: past it, the next takes the next request the
/// quota lets through like any other, so the sync goes on, about a request a
/// second, even while a person's fill the quota. At a quota of one a second,
/// that is every other request: a person's leaves the sync one turn at a time
/// (#2926), or it would never go.
pub const BACKGROUND_FLOOR: Duration = Duration::from_secs(1);

/// The longest a background request's wait on the quota goes past its own
/// allowance while it stands aside for a person's requests
/// ([`InstanceLimiter::until_ready_sending`]). Five minutes: a page's reads
/// fill the quota for seconds, and the whole first sync of the scale
/// estate's Gitea, every branch's tree stored, took about as long.
pub const STAND_ASIDE_CEILING: Duration = Duration::from_secs(300);

/// The most [`Lane::Background`] requests one origin has in flight at once
/// while a person reads it (the ux13 Windows pass, 2026-11-15): from before a
/// request's wait on the quota until its answer is in ([`Sending`]). Two: a
/// person's reads, once those a quiet left out are answered, reach a server busy with at
/// most two of the sync's, where they met up to eight (a Gitea run's
/// repositories at once). Two in flight keep a sync at a quota of ten a second
/// against a server that answers in 200 ms; a slower one gets the sync's
/// requests one after another, and a person's beside them. While nobody reads
/// the origin the most is [`BACKGROUND_IN_FLIGHT_QUIET`].
pub const BACKGROUND_IN_FLIGHT: usize = 2;

/// The most [`Lane::Background`] requests one origin has in flight at once
/// while nobody reads it (#2926): no [`Lane::Interactive`] request of its is
/// waiting or out, and none ended within [`QUIET_PERIOD`].
///
/// Measured through [`HttpClient`](crate::HttpClient) over sockets, against
/// fake servers that answer slowly, with 24 of a sync's requests always
/// queued. Eight fills a quota of 35 a second against a server that takes 200
/// ms an answer: 35 of the sync's requests a second, where four places gave it
/// 20 and two 10. Twelve gave no more, and each place adds its answer to what
/// a person's first read waits on a server that answers one at a time (at 100
/// ms an answer, its own included: 0.3 s at worst on two places, 0.9 s on
/// eight, 1.3 s on twelve).
pub const BACKGROUND_IN_FLIGHT_QUIET: usize = 8;

/// The most of an origin's background requests with a place that wait on the
/// quota at once, at either cap ([`Flight::enter`]): as many as did before
/// there was a higher one.
const BACKGROUND_WAITING: usize = 2;

/// The most of an origin's background requests with a place that are a page's
/// reads [`behind`] or [`ahead`], at either cap (#2926): as many as before
/// there was a higher one. A page drawn from what knobas held sends nothing
/// interactive, so the server counts as quiet with a person at the page, and
/// their next press would meet all eight of its reads.
const PAGE_READS_IN_FLIGHT: usize = 2;

/// How long after a person's last request on an origin ended its background
/// requests are still held to [`BACKGROUND_IN_FLIGHT`] (#2926). A page's next
/// read follows at the person's pace, so this is far longer than
/// [`INTERACTIVE_LINGER`], which waits for the next round of one read. At five
/// seconds a person who reads every one to four finds two of the sync's
/// requests each time; at three, one who reads every three or four already
/// found eight. Longer holds the sync back after every read for a person who
/// has stopped.
pub const QUIET_PERIOD: Duration = Duration::from_secs(5);

/// How long past the answer to a person's last request on an origin its
/// background requests go on standing aside (the ux13 Windows pass,
/// 2026-11-15): a page's next round is sent on the answer of the one before
/// (a file's entry, then its bytes; a pull request's record, then its
/// compare), and the sync's waiting requests went in the moment between
/// them. 150 ms: the backend sends a round within milliseconds of the answer
/// before it, a page its next read within a frame or two at 4x. Only after a
/// request held over its answer ([`InstanceLimiter::until_ready_sending`]),
/// and inside [`BACKGROUND_FLOOR`] like any standing aside.
pub const INTERACTIVE_LINGER: Duration = Duration::from_millis(150);

tokio::task_local! {
    /// The lane of the requests sent on this task, where [`on_lane`] set one.
    static LANE: Lane;
}

/// Run `call` with every request sent inside it -- through an
/// [`HttpClient`](crate::HttpClient) or an [`InstanceLimiter`] -- waiting in
/// `lane`. A lane inside a lane holds for its own call.
///
/// Like any task-local, it holds on the task `call` is polled on: a task
/// spawned from `call` starts outside it, in [`Lane::Interactive`]. A sender
/// that drives its requests elsewhere takes [`current_lane`] with it.
pub async fn on_lane<F: Future>(lane: Lane, call: F) -> F::Output {
    LANE.scope(lane, call).await
}

/// The lane a request sent here and now waits in: the innermost
/// [`on_lane`]'s, or [`Lane::Interactive`] outside any.
#[must_use]
pub fn current_lane() -> Lane {
    LANE.try_with(|lane| *lane).unwrap_or_default()
}

tokio::task_local! {
    /// Set by [`behind`] and [`ahead`]: the requests sent on this task are in
    /// the background lane for a page, and no sync's.
    static PAGE_READ: PageRead;
}

/// Why a page's read is in the background lane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PageRead {
    /// It reads again what the page already drew ([`behind`]).
    Behind,
    /// It reads what a person may open next ([`ahead`]).
    Ahead,
}

/// Run `call` as a read behind an answer a page already drew (ADR-0042; the
/// ux16 overs pass, 2026-11-17): in [`Lane::Background`], so its requests
/// stand aside while a person's to the same server wait or are out, and
/// marked so ([`is_behind`]), so a sender that tells the sync apart by its
/// lane still knows this is no sync. Nobody waits on such a read: the page
/// drew what knobas held and is told if the source moved.
pub async fn behind<F: Future>(call: F) -> F::Output {
    PAGE_READ
        .scope(PageRead::Behind, LANE.scope(Lane::Background, call))
        .await
}

/// Run `call` as a read asked ahead of a person: a guess at what they may
/// open next, which nobody waits for. In [`Lane::Background`], and counted
/// with the reads [`behind`] a drawn answer among the few a page may have out
/// there ([`PAGE_READS_IN_FLIGHT`], #2926), but no such read ([`is_behind`]).
pub async fn ahead<F: Future>(call: F) -> F::Output {
    PAGE_READ
        .scope(PageRead::Ahead, LANE.scope(Lane::Background, call))
        .await
}

/// Whether the requests sent here are a read behind ([`behind`]): in the
/// background lane, but no sync's.
#[must_use]
pub fn is_behind() -> bool {
    PAGE_READ.try_with(|read| *read) == Ok(PageRead::Behind)
}

/// Whose requests the ones sent on a task are: their [`Lane`], and whether
/// they are a page's read [`behind`] or [`ahead`]. Both are task-locals, so a
/// sender that drives its requests on a task of its own takes this with it
/// (#2926): with the lane alone, a page's read would count as a sync's there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LaneMark {
    lane: Lane,
    page: Option<PageRead>,
}

impl LaneMark {
    /// The mark of the requests sent here and now.
    #[must_use]
    pub fn current() -> Self {
        Self {
            lane: current_lane(),
            page: PAGE_READ.try_with(|read| *read).ok(),
        }
    }

    /// Run `call` with every request sent inside it marked so.
    pub async fn on<F: Future>(self, call: F) -> F::Output {
        let call = LANE.scope(self.lane, call);
        match self.page {
            Some(page) => PAGE_READ.scope(page, call).await,
            None => call.await,
        }
    }
}

/// A quota: sustained requests a second and how many may go at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Rate {
    per_second: NonZeroU32,
    burst: NonZeroU32,
}

impl Rate {
    pub(crate) fn new(per_second: u32, burst: u32) -> Self {
        Self {
            per_second: nonzero(per_second),
            burst: nonzero(burst),
        }
    }

    /// The stricter of two quotas, field by field: the lower rate and the
    /// lower burst. A quota the server tolerates from one configuration says
    /// nothing about the other's, so neither field is taken from the looser.
    fn stricter(self, other: Self) -> Self {
        Self {
            per_second: self.per_second.min(other.per_second),
            burst: self.burst.min(other.burst),
        }
    }

    /// How many of the burst a background request leaves for a person's
    /// ([`Paced`]): half, rounded down, so a burst of one keeps none.
    fn reserve(self) -> u32 {
        self.burst.get() / 2
    }

    /// How many requests this rate refills in `idle`, rounded down and not
    /// capped at the burst.
    fn refilled_in(self, idle: Duration) -> u128 {
        idle.as_nanos() * u128::from(self.per_second.get()) / 1_000_000_000
    }
}

/// A holder's stake in its origin's quota: the slot counts the quota it was
/// registered with for as long as this is alive. It carries nothing; only its
/// lifetime is read, through the [`Weak`] the slot keeps.
struct Registration;

/// One origin's share: its name, for the message, the limiter every holder
/// waits on, the quotas they asked for, and when it last let a request
/// through.
struct Slot {
    origin: String,
    held: Mutex<Held>,
    /// When the slot was built: what [`last_grant`](Self::last_grant)
    /// counts from.
    born: Instant,
    /// Nanoseconds from `born` to the last request any of the origin's
    /// limiters let through, or to `born` if none has (#1764). Written by
    /// every grant without the lock, so it only ever moves forward
    /// ([`granted`](Self::granted)).
    last_grant: AtomicU64,
    /// Nanoseconds from `born` to the last [`Lane::Background`] request let
    /// through, or `0`: what [`BACKGROUND_FLOOR`] counts from.
    last_background: AtomicU64,
    /// How many [`Lane::Interactive`] requests are waiting on this origin's
    /// quota or for its answer right now ([`Sending`]): while any is, a
    /// background one yields.
    interactive: AtomicUsize,
    /// Told when the last interactive request is answered or gives up: what
    /// a yielding background request wakes on.
    yielded: tokio::sync::Notify,
    /// Nanoseconds from `born` to when the last interactive request was
    /// answered or gave up with none left, plus one; `0` if none has:
    /// [`INTERACTIVE_LINGER`] counts from it.
    interactive_ended: AtomicU64,
    /// Told when a background request gives its place in flight back, or
    /// leaves for the server and so waits on the quota no more.
    flight_room: tokio::sync::Notify,
    /// What the two lanes have on the origin ([`Busy`]).
    busy: Mutex<Busy>,
    /// Nanoseconds from `born` to when the background requests waiting now
    /// began to: set when the first of them arrives at none waiting. What
    /// [`floor`](Self::floor) counts from beside the last one let through.
    queued_since: AtomicU64,
}

/// What an origin's two lanes have on it, behind one lock: a person's request
/// arrives and a background one leaves one after the other, so once a person's
/// has arrived no background request leaves on the higher cap (#2926).
#[derive(Default)]
struct Busy {
    /// How long interactive requests held the origin, summed over the spells
    /// past ([`Slot::held_for`]).
    total: Duration,
    /// When the spell going on began, if one is: some interactive request is
    /// waiting on the quota or for its answer.
    since: Option<Instant>,
    /// When the last spell ended: what [`QUIET_PERIOD`] counts from. Of any
    /// request, where [`Slot::interactive_ended`] is only of one held over its
    /// answer, which a next round can follow.
    ended: Option<Instant>,
    /// How many background requests hold a place ([`Flight`]): out on the
    /// server, or waiting on the quota to go.
    places: usize,
    /// How many of those are out.
    out: usize,
    /// How many of those are a page's reads ([`PAGE_READS_IN_FLIGHT`]).
    page_reads: usize,
}

impl Busy {
    /// When the cap rises to [`BACKGROUND_IN_FLIGHT_QUIET`] with nobody
    /// coming meanwhile, if that is after `now`: `None` once it has, and
    /// while a person's request holds the origin, with no end to count from.
    fn quiet_at(&self, now: Instant) -> Option<Instant> {
        let quiet_at = self.ended? + QUIET_PERIOD;
        (self.since.is_none() && now < quiet_at).then_some(quiet_at)
    }

    /// The most background requests that may hold a place at `now`.
    fn cap(&self, now: Instant) -> usize {
        if self.since.is_some() || self.quiet_at(now).is_some() {
            BACKGROUND_IN_FLIGHT
        } else {
            BACKGROUND_IN_FLIGHT_QUIET
        }
    }

    /// How many background requests with a place wait on the quota.
    fn waiting(&self) -> usize {
        self.places - self.out
    }
}

/// A request's place among its origin's
/// ([`InstanceLimiter::until_ready_sending`]), given back when dropped,
/// however the request ends: answered, out of time, or cancelled. While an
/// interactive request's is held, the origin's background requests stand
/// aside; a background request's is one of the origin's
/// places in flight.
#[must_use = "dropping it ends the request's place at once"]
pub struct Sending(Option<Place>);

/// What a [`Sending`] holds.
enum Place {
    /// One of the origin's interactive requests: counted until dropped, and
    /// whether [`INTERACTIVE_LINGER`] follows it (it was held over its
    /// answer, not only its wait on the quota).
    Interactive(Arc<Slot>, bool),
    /// One of the origin's background requests in flight.
    Background(Flight),
}

impl Sending {
    fn enter(slot: &Arc<Slot>) -> Self {
        let mut busy = slot.busy();
        if slot.interactive.fetch_add(1, Ordering::SeqCst) == 0 {
            busy.since = Some(Instant::now());
        }
        drop(busy);
        Self(Some(Place::Interactive(Arc::clone(slot), true)))
    }

    /// Give the place back at once, as a request that only waited on the
    /// quota does: no next round of it follows its answer, so no
    /// [`INTERACTIVE_LINGER`] either.
    fn let_go(mut self) {
        if let Some(Place::Interactive(_, linger)) = &mut self.0 {
            *linger = false;
        }
    }
}

impl std::fmt::Debug for Sending {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (lane, origin) = match &self.0 {
            Some(Place::Interactive(slot, _)) => (Some(Lane::Interactive), Some(&slot.origin)),
            Some(Place::Background(flight)) => (Some(Lane::Background), Some(&flight.slot.origin)),
            None => (None, None),
        };
        formatter
            .debug_tuple("Sending")
            .field(&lane)
            .field(&origin)
            .finish()
    }
}

impl Drop for Sending {
    fn drop(&mut self) {
        // A background place gives itself back ([`Flight`]'s drop).
        if let Some(Place::Interactive(slot, linger)) = self.0.take() {
            let mut busy = slot.busy();
            if slot.interactive.fetch_sub(1, Ordering::SeqCst) == 1 {
                if let Some(since) = busy.since.take() {
                    busy.total += since.elapsed();
                }
                busy.ended = Some(Instant::now());
                if linger {
                    let now = u64::try_from(slot.born.elapsed().as_nanos()).unwrap_or(u64::MAX - 1);
                    slot.interactive_ended.store(now + 1, Ordering::SeqCst);
                }
                drop(busy);
                slot.yielded.notify_waiters();
            }
        }
    }
}

/// A background request's place among its origin's, at most
/// [`BACKGROUND_IN_FLIGHT`] of them or, while nobody reads the origin,
/// [`BACKGROUND_IN_FLIGHT_QUIET`]. Given back when dropped, however the
/// request ends.
struct Flight {
    slot: Arc<Slot>,
    stage: Stage,
    /// Whether the request is a page's read [`behind`] or [`ahead`].
    page_read: bool,
}

/// How far a [`Flight`] is, and so what its drop gives back.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// It waits on the quota.
    Waiting,
    /// The quota let it through: it is out on the server.
    Out,
    /// Its place is given back already.
    GivenBack,
}

/// What became of a [`Flight`]'s try at leaving ([`Flight::leave`]).
enum Leave {
    /// The quota let it through.
    Out(Flight),
    /// A person came to the origin, and more places are held than it has
    /// now: this one is given back, unsent.
    GaveWay,
    /// The quota has room at this instant at the soonest.
    NotBefore(Flight, Instant),
}

impl Flight {
    /// Wait for a place among `slot`'s background requests, and take it.
    ///
    /// Of the requests with a place, at most [`BACKGROUND_WAITING`] wait on
    /// the quota at either cap: who takes the quota's next request is a race
    /// among those that wait, and the time lost in it counts against a
    /// request's own allowance, so more of them on a low quota could run one
    /// out. The wait here does not count.
    async fn enter(slot: &Arc<Slot>) -> Self {
        let page_read = LaneMark::current().page.is_some();
        loop {
            // Both registered before the places are read, so one given back,
            // or a person gone, between the read and the wait still wakes it.
            let mut room = std::pin::pin!(slot.flight_room.notified());
            room.as_mut().enable();
            let mut gone = std::pin::pin!(slot.yielded.notified());
            gone.as_mut().enable();
            let quiet_at = {
                let mut busy = slot.busy();
                // One reading of the clock for both: refused by the lower
                // cap, a request always has the instant it rises to wake at.
                let now = Instant::now();
                if busy.places < busy.cap(now)
                    && busy.waiting() < BACKGROUND_WAITING
                    && (!page_read || busy.page_reads < PAGE_READS_IN_FLIGHT)
                {
                    if busy.waiting() == 0 {
                        slot.queued_since
                            .store(slot.since_born(), Ordering::Relaxed);
                    }
                    busy.places += 1;
                    busy.page_reads += usize::from(page_read);
                    return Self {
                        slot: Arc::clone(slot),
                        stage: Stage::Waiting,
                        page_read,
                    };
                }
                busy.quiet_at(now)
            };
            // A person gone starts the quiet period, whose end raises the
            // cap with no one to tell of it: both are looked at again.
            tokio::select! {
                () = room => {}
                () = gone => {}
                () = tokio::time::sleep_until(quiet_at.unwrap_or_else(Instant::now)),
                    if quiet_at.is_some() => {}
            }
        }
    }

    /// Leave for the server if the quota lets a request through now with
    /// `reserve` kept, or give the place back if more are held than the
    /// origin has: a person came while this one waited.
    fn leave(mut self, paced: &Paced, reserve: u32) -> Leave {
        let mut busy = self.slot.busy();
        if busy.places > busy.cap(Instant::now()) {
            // Under the lock the count was read in, so that of two waiting
            // with one place too many, one gives way and not both.
            busy.places -= 1;
            busy.page_reads -= usize::from(self.page_read);
            drop(busy);
            self.stage = Stage::GivenBack;
            return Leave::GaveWay;
        }
        match paced.take(1, reserve) {
            Ok(()) => {
                busy.out += 1;
                self.slot.background_granted();
                drop(busy);
                self.stage = Stage::Out;
                self.slot.flight_room.notify_waiters();
                Leave::Out(self)
            }
            Err(at) => {
                drop(busy);
                Leave::NotBefore(self, at)
            }
        }
    }
}

impl Drop for Flight {
    fn drop(&mut self) {
        if self.stage == Stage::GivenBack {
            return;
        }
        let mut busy = self.slot.busy();
        busy.places -= 1;
        busy.page_reads -= usize::from(self.page_read);
        if self.stage == Stage::Out {
            busy.out -= 1;
        }
        drop(busy);
        // Every waiter tries again; the ones that lose the race wait again.
        self.slot.flight_room.notify_waiters();
    }
}

/// What a [`Slot`] guards: the limiter as it stands, and who asked for what.
struct Held {
    paced: Arc<Paced>,
    /// One per registration, alive or not: the dead ones go at the next
    /// [`Slot::register`].
    holders: Vec<(Rate, Weak<Registration>)>,
}

impl Slot {
    /// A slot with no holder yet: the first [`register`](Self::register)
    /// finds `rate` governing and changes nothing.
    fn new(origin: String, rate: Rate) -> Self {
        Self {
            origin,
            held: Mutex::new(Held {
                paced: Arc::new(Paced::new(rate)),
                holders: Vec::new(),
            }),
            born: Instant::now(),
            last_grant: AtomicU64::new(0),
            last_background: AtomicU64::new(0),
            interactive: AtomicUsize::new(0),
            yielded: tokio::sync::Notify::new(),
            interactive_ended: AtomicU64::new(0),
            flight_room: tokio::sync::Notify::new(),
            busy: Mutex::new(Busy::default()),
            queued_since: AtomicU64::new(0),
        }
    }

    /// What the two lanes have on the origin, locked.
    fn busy(&self) -> std::sync::MutexGuard<'_, Busy> {
        self.busy.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Nanoseconds from `born` to now.
    fn since_born(&self) -> u64 {
        u64::try_from(self.born.elapsed().as_nanos()).unwrap_or(u64::MAX)
    }

    /// Wait until the quota lets one interactive request through, counted by
    /// the caller's [`Sending`] from before this wait.
    ///
    /// Both lanes wait on the limiter as it stood when the wait began, as
    /// every wait did before the lane (#1728): a quota changed meanwhile
    /// governs from the next request.
    ///
    /// **Past the floor the sync goes next** ([`overdue`]): an interactive
    /// request that finds the origin's background requests have stood aside
    /// for [`BACKGROUND_FLOOR`] lets them have the next request the quota
    /// lets through. Before the ux12 Windows pass the floor only stopped the
    /// sync yielding, and a request past it raced every waiting interactive
    /// one for each refill: a hundred of a person's requests queued beside
    /// ten of a sync's let none of the ten through in five seconds.
    ///
    /// One turn at a time: where the sync is still overdue after a turn left
    /// to it, it did not take it, and this tries for the next (#2926). A
    /// walk's request can wait on the quota with nothing polling it, as a
    /// Gitea run's do while the run writes a batch, and a person's request
    /// left it every turn until the write was done.
    ///
    /// [`overdue`]: Self::overdue
    async fn until_ready(&self) {
        let paced = self.current();
        let mut gave_turn = false;
        loop {
            if self.overdue() && !gave_turn {
                // The next request the quota lets through is the sync's;
                // the one after is the first this could take.
                tokio::time::sleep_until(paced.free_at() + paced.interval).await;
                gave_turn = true;
                continue;
            }
            gave_turn = false;
            match paced.take(1, 0) {
                Ok(()) => return,
                Err(at) => tokio::time::sleep_until(at).await,
            }
        }
    }

    /// Wait until the quota lets the background request holding `flight`
    /// through, and hand its place back to be held until its answer is in;
    /// `None` once a person came and the place was one too many
    /// ([`Flight::leave`]): it was given back, and the request needs another.
    ///
    /// It checks for waiting interactive requests before each try at the
    /// limiter, and stands aside while there are any
    /// ([`yield_to_interactive`](Self::yield_to_interactive)), so a request
    /// the quota lets through while an interactive one waits for it goes to
    /// that one.
    async fn background_ready(&self, mut flight: Flight) -> Option<Flight> {
        let paced = self.current();
        loop {
            self.yield_to_interactive().await;
            // The reserve is kept until the floor: past it, the sync takes
            // what any request would.
            let floor = self.floor();
            let now = Instant::now();
            let reserve = if now >= floor {
                0
            } else {
                paced.rate.reserve()
            };
            let at = match flight.leave(&paced, reserve) {
                Leave::Out(flight) => return Some(flight),
                Leave::GaveWay => return None,
                Leave::NotBefore(back, at) => {
                    flight = back;
                    at
                }
            };
            // Woken at the floor at the latest, where the reserve is no
            // longer kept from it; past the floor, when the quota has room.
            // Never at a floor already behind it: that sleep ends at once,
            // and the wait spun a core until the quota refilled (and, on a
            // paused clock, for ever).
            tokio::time::sleep_until(if now < floor { at.min(floor) } else { at }).await;
        }
    }

    /// When the origin's waiting background requests stop yielding: a
    /// [`BACKGROUND_FLOOR`] after the later of the last one let through and
    /// when the ones waiting now began to (the origin's, not one request's,
    /// so both lanes read the same instant). A sync request that only queued
    /// behind its own run's is not starved, and a sync that just started
    /// after a quiet still yields its first request.
    fn floor(&self) -> Instant {
        let queued = self.born + Duration::from_nanos(self.queued_since.load(Ordering::Relaxed));
        self.last_background().max(queued) + BACKGROUND_FLOOR
    }

    /// Whether the next request the quota lets through is the sync's: a
    /// background request waits on it, the origin's are past their
    /// [`floor`](Self::floor), and fewer than [`BACKGROUND_IN_FLIGHT`] are
    /// out. With more out, as a person finds them who comes to a server
    /// nobody was reading (#2926), none of the sync's may leave, and a
    /// person's request does not wait for one that cannot.
    fn overdue(&self) -> bool {
        let busy = self.busy();
        busy.waiting() > 0 && busy.out < BACKGROUND_IN_FLIGHT && Instant::now() >= self.floor()
    }

    /// Return once no interactive request waits on this origin and the last
    /// one's answer is [`INTERACTIVE_LINGER`] behind, or once the origin's
    /// background requests are past their [`floor`](Self::floor), whichever
    /// is first.
    async fn yield_to_interactive(&self) {
        loop {
            let notified = self.yielded.notified();
            let mut notified = std::pin::pin!(notified);
            // Registered before the count is read, so a last interactive
            // request that goes between the read and the wait still wakes it.
            notified.as_mut().enable();
            let lingers = self.lingers_until();
            let now = Instant::now();
            if self.interactive.load(Ordering::SeqCst) == 0 && lingers.is_none_or(|end| now >= end)
            {
                return;
            }
            let until = self.floor();
            if now >= until {
                return;
            }
            if self.interactive.load(Ordering::SeqCst) == 0
                && let Some(end) = lingers
            {
                // A person's next round may be on its way: woken at the
                // linger's end to look again, or by a request of theirs
                // that came and went meanwhile.
                tokio::select! {
                    () = notified => {}
                    () = tokio::time::sleep_until(end.min(until)) => {}
                }
                continue;
            }
            // Woken at `until`, the floor is read again: another background
            // request let through meanwhile moved it.
            tokio::select! {
                () = notified => {}
                () = tokio::time::sleep_until(until) => {}
            }
        }
    }

    /// When [`INTERACTIVE_LINGER`] past the last interactive request's
    /// answer ends, if one has been answered.
    fn lingers_until(&self) -> Option<Instant> {
        match self.interactive_ended.load(Ordering::SeqCst) {
            0 => None,
            ended => Some(self.born + Duration::from_nanos(ended - 1) + INTERACTIVE_LINGER),
        }
    }

    /// How long, summed, any interactive request has held this origin
    /// ([`Sending`]), to now: a background request's wait takes the growth
    /// of this over it as time it stood aside, which its own allowance does
    /// not count ([`InstanceLimiter::until_ready_counted`]).
    fn held_for(&self) -> Duration {
        let busy = self.busy();
        busy.total + busy.since.map_or(Duration::ZERO, |since| since.elapsed())
    }
    /// Note that a background request was let through just now.
    fn background_granted(&self) {
        self.last_background
            .fetch_max(self.since_born(), Ordering::Relaxed);
    }

    /// When the origin last let a background request through, or when the
    /// slot was built if it has not.
    fn last_background(&self) -> Instant {
        self.born + Duration::from_nanos(self.last_background.load(Ordering::Relaxed))
    }

    /// Count `asked` until the returned registration is dropped, and set the
    /// quota to the stricter of every live holder's.
    ///
    /// A changed quota is a new limiter ([`Paced`] keeps the quota it was
    /// built with), and every holder waits on it from its
    /// next request. One looser in either field starts with what its rate
    /// refilled since the origin's last request ([`Paced::loosened`]), so a
    /// loosening hands out what the quiet earned and nothing the limiter it
    /// replaces had left; a stricter one takes over what the old one had
    /// left, or what the stricter rate refilled since then
    /// ([`Paced::tightened`]).
    fn register(&self, asked: Rate) -> Arc<Registration> {
        let registration = Arc::new(Registration);
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        held.holders.retain(|(_, holder)| holder.strong_count() > 0);
        held.holders.push((asked, Arc::downgrade(&registration)));
        let rate = held
            .holders
            .iter()
            .map(|(rate, _)| *rate)
            .fold(asked, Rate::stricter);
        if rate != held.paced.rate {
            let loosens = rate.stricter(held.paced.rate) != rate;
            held.paced = Arc::new(if loosens {
                Paced::loosened(rate, self.idle())
            } else {
                Paced::tightened(&held.paced, rate, self.idle())
            });
        }
        registration
    }

    /// Note that one of the origin's limiters let a request through just now.
    ///
    /// Lock-free, since every grant runs it: the latest of two racing grants
    /// wins whichever stores first.
    fn granted(&self) {
        self.last_grant
            .fetch_max(self.since_born(), Ordering::Relaxed);
    }

    /// How long the origin has gone without a grant on any of its limiters,
    /// or since the slot was built if it has had none.
    fn idle(&self) -> Duration {
        let last = Duration::from_nanos(self.last_grant.load(Ordering::Relaxed));
        self.born.elapsed().saturating_sub(last)
    }

    /// The limiter as it stands. Cloned out of the lock, so a wait never holds
    /// it.
    fn current(&self) -> Arc<Paced> {
        Arc::clone(
            &self
                .held
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .paced,
        )
    }
}

/// One quota's limiter: the generic cell rate algorithm (GCRA) on tokio's
/// clock, the arithmetic governor did before it (2026-11-13), with a
/// tolerance a caller may take smaller.
///
/// It keeps one instant, the **theoretical arrival time**: when the next
/// request would be on time if every request so far had gone exactly one
/// [interval](Self::interval) apart. A request goes when that is at most
/// `burst - 1` intervals ahead of now, and moves it one interval on: so a
/// full limiter lets `burst` through at once and then one an interval. A
/// caller that keeps a **reserve** of `r` asks for it to be at most
/// `burst - 1 - r` intervals ahead: it goes only while `r` more could still
/// go at once after it, which no other caller is held to. The background
/// lane keeps half the burst that way ([`Rate::reserve`]), so a person's
/// first requests go at once even while a sync keeps the quota full; the
/// server sees no more at once, nor more a second, than the burst and rate
/// allow whoever sends them.
struct Paced {
    rate: Rate,
    /// One request's share of a second: a second over the rate, rounded
    /// down to the nanosecond as governor's did.
    interval: Duration,
    /// The theoretical arrival time; `None` for a limiter nothing has gone
    /// through, which has its whole burst.
    tat: Mutex<Option<Instant>>,
}

impl Paced {
    /// A limiter at `rate` with its whole burst to hand out.
    fn new(rate: Rate) -> Self {
        Self {
            rate,
            interval: Duration::from_secs(1) / rate.per_second.get(),
            tat: Mutex::new(None),
        }
    }

    /// Let `n` requests through at once if they fit with `reserve` more
    /// still able to go after them, or say when they would.
    ///
    /// # Errors
    ///
    /// The instant they would fit, if no one else went before; `None`-like
    /// far future where `n` can never fit (more than the burst).
    fn take(&self, n: u32, reserve: u32) -> Result<(), Instant> {
        let now = Instant::now();
        let mut tat = self.tat.lock().unwrap_or_else(PoisonError::into_inner);
        let burst = self.rate.burst.get();
        let tolerance = self.interval * burst.saturating_sub(1).saturating_sub(reserve);
        let from = tat.unwrap_or(now).max(now);
        // The last of the `n` is on time when its own arrival time is within
        // the tolerance of now.
        let last = from + self.interval * n.saturating_sub(1);
        let ahead = last.saturating_duration_since(now);
        if n <= burst && ahead <= tolerance {
            *tat = Some(from + self.interval * n);
            Ok(())
        } else {
            Err(now + ahead.saturating_sub(tolerance))
        }
    }

    /// When one request could next go, with no reserve kept: now, if it
    /// could go at once. Takes nothing.
    fn free_at(&self) -> Instant {
        let now = Instant::now();
        let tat = *self.tat.lock().unwrap_or_else(PoisonError::into_inner);
        let tolerance = self.interval * self.rate.burst.get().saturating_sub(1);
        let ahead = tat.unwrap_or(now).saturating_duration_since(now);
        now + ahead.saturating_sub(tolerance)
    }

    /// How many requests could go at once right now.
    fn left(&self) -> u32 {
        let now = Instant::now();
        let tat = *self.tat.lock().unwrap_or_else(PoisonError::into_inner);
        let ahead = tat.unwrap_or(now).saturating_duration_since(now);
        let tolerance = self.interval * self.rate.burst.get();
        let room = tolerance.saturating_sub(ahead);
        u32::try_from(room.as_nanos() / self.interval.as_nanos().max(1)).unwrap_or(u32::MAX)
    }

    /// A limiter at `rate`, looser than the one it replaces in at least one
    /// field, for an origin that has let nothing through for `idle`: it
    /// starts with what `rate` refills in `idle`, at most its burst (#1771).
    ///
    /// Not with what the old limiter had left (#1728): a full stricter
    /// limiter, counted in seconds of the looser rate, would hand out a fresh
    /// burst on every alternation of two quotas. The quiet itself is safe to
    /// credit: nothing was sent for that long, so the looser quota would have
    /// refilled that much had it governed throughout. Right after a request
    /// the quiet is milliseconds and the limiter starts drained.
    fn loosened(rate: Rate, idle: Duration) -> Self {
        Self::with_left(rate, rate.refilled_in(idle))
    }

    /// A limiter at `rate` with `left` requests to send at once, at most its
    /// whole burst.
    fn with_left(rate: Rate, left: u128) -> Self {
        let left = u32::try_from(left).unwrap_or(u32::MAX);
        let paced = Self::new(rate);
        // A fresh limiter has its whole burst, and this is at most that, so
        // it always fits.
        paced.spend(rate.burst.get().saturating_sub(left));
        paced
    }

    /// Send `n` requests' worth through the limiter at once if it has them,
    /// and say whether it did. Nothing waits; zero always fits.
    fn spend(&self, n: u32) -> bool {
        n == 0 || self.take(n, 0).is_ok()
    }

    /// A limiter at `rate`, no looser in either field than `old`'s, taking
    /// over from `old` with the credit it had left (#1740), for an origin
    /// that has let nothing through for `idle`.
    ///
    /// The requests `old` could still send at once are counted in seconds of
    /// its own refill, and the new limiter starts with at least as many
    /// seconds of `rate`'s, rounded down, at most its burst. `old` is left
    /// spent: what it had now belongs to the new limiter.
    ///
    /// A full `old` only says nobody sent for its own burst's worth of
    /// refill, which can be fewer seconds than `rate`'s burst takes, so the
    /// new limiter starts with what `rate` refills in `idle` instead where
    /// that is more (#1764): nothing was sent for that long, so the stricter
    /// quota would have refilled that much had it governed throughout. Either
    /// way it gets what the stricter quota would have had, which is a fresh
    /// burst only after a quiet as long as that burst's refill.
    fn tightened(old: &Self, rate: Rate, idle: Duration) -> Self {
        let left = u128::from(old.take_left()) * u128::from(rate.per_second.get())
            / u128::from(old.rate.per_second.get());
        let refilled = rate.refilled_in(idle);
        // `with_left` caps it at the new burst.
        Self::with_left(rate, left.max(refilled))
    }

    /// Take every request this limiter could send at once, and count them.
    fn take_left(&self) -> u32 {
        let left = self.left();
        // What `left` counted fits unless another caller took some between
        // the two, and then it is counted again.
        if self.spend(left) {
            left
        } else {
            self.take_left()
        }
    }
}

/// `url` parsed, if it is an http(s) URL: what [`InstanceLimiter::for_url`]
/// and [`HttpClient::new`](crate::HttpClient::new) both accept.
///
/// No message repeats a username or password the URL carries (#1640): one
/// that carries any is refused before the scheme is looked at, and one that
/// does not parse is named with its userinfo masked.
pub(crate) fn http_url(url: &str) -> Result<url::Url, SourceError> {
    let parsed = url::Url::parse(url).map_err(|error| {
        SourceError::protocol(format!(
            "base url {:?}: {error}",
            knobas_source::instance::redact_userinfo(url)
        ))
    })?;
    refuse_userinfo_in(&parsed)?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(SourceError::protocol(format!(
            "base url {url:?} is not http(s)"
        )));
    }
    Ok(parsed)
}

/// [`crate::refuse_userinfo`] on a URL already parsed.
pub(crate) fn refuse_userinfo_in(url: &url::Url) -> Result<(), SourceError> {
    if url.username().is_empty() && url.password().is_none() {
        return Ok(());
    }
    Err(SourceError::protocol(
        "the base url carries a username or password; knobas sends the credential the source is \
         configured with, so the address must not carry one",
    ))
}

/// Quotas cannot be zero; a misconfigured `0/s` means "one", not "never".
fn nonzero(value: u32) -> NonZeroU32 {
    NonZeroU32::new(value).unwrap_or(NonZeroU32::MIN)
}

#[cfg(test)]
mod tests {
    //! The quiet a quota change is credited with is a duration, so the tests
    //! that time one run on tokio's paused clock, which the limiter reads
    //! (#1925): a sleep there is exactly as long as it says, and what a quiet
    //! refilled is a literal, not a bound read from the wall clock (#1802).

    use std::sync::Arc;
    use std::time::Duration;

    use super::{InstanceLimiter, Lane, Paced, PoisonError, Rate};

    /// A read behind a drawn answer waits in the background lane and says it
    /// is one (the ux16 overs pass, 2026-11-17); the sync's, in the same
    /// lane, does not, and neither does a person's.
    #[tokio::test]
    async fn a_read_behind_is_in_the_background_lane_and_says_so() {
        assert_eq!(
            (super::current_lane(), super::is_behind()),
            (Lane::Interactive, false)
        );
        let behind = super::behind(async { (super::current_lane(), super::is_behind()) }).await;
        assert_eq!(behind, (Lane::Background, true));
        let sync = super::on_lane(Lane::Background, async {
            (super::current_lane(), super::is_behind())
        })
        .await;
        assert_eq!(sync, (Lane::Background, false));
    }

    /// One entry per origin, however its quota moves, and a dropped holder
    /// does not stay on the books: building a limiter prunes the dead.
    #[test]
    fn one_origin_keeps_one_slot_and_only_its_live_holders() {
        let url = url::Url::parse("http://slot.invalid:1728/a").expect("url");
        let strict = InstanceLimiter::for_origin(&url, Rate::new(1, 1));
        let same_origin = url::Url::parse("http://slot.invalid:1728/b").expect("url");
        for _ in 0..50 {
            drop(InstanceLimiter::for_origin(&same_origin, Rate::new(20, 20)));
        }
        let loose = InstanceLimiter::for_origin(&url, Rate::new(20, 20));

        assert!(Arc::ptr_eq(&strict.slot, &loose.slot));
        let held = loose
            .slot
            .held
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        assert_eq!(held.holders.len(), 2, "the strict holder and the loose one");
        assert_eq!(held.paced.rate, Rate::new(1, 1), "the strict holder lives");
    }

    /// Field by field: a configuration with the higher rate but the lower
    /// burst contributes its burst, and the other its rate.
    #[test]
    fn the_stricter_quota_takes_the_lower_of_each_field() {
        assert_eq!(Rate::new(5, 10).stricter(Rate::new(10, 5)), Rate::new(5, 5));
        assert_eq!(Rate::new(10, 5).stricter(Rate::new(5, 10)), Rate::new(5, 5));
        assert_eq!(
            Rate::new(5, 10).stricter(Rate::new(5, 10)),
            Rate::new(5, 10)
        );
    }

    /// What a limiter has left is counted exactly, and counting takes it.
    #[test]
    fn what_a_limiter_has_left_is_counted_and_taken() {
        let paced = Paced::new(Rate::new(1, 13));
        assert!(paced.spend(6));

        assert_eq!(paced.take_left(), 7);
        assert_eq!(paced.take_left(), 0, "the first count took all seven");
    }

    /// What a tightening starts with, for a limiter at `loose` that has had
    /// `spent` requests sent through it, tightened to `strict` (#1740).
    fn left_after_tightening(origin: &str, loose: Rate, spent: u32, strict: Rate) -> u32 {
        let url = url::Url::parse(origin).expect("url");
        let first = InstanceLimiter::for_origin(&url, loose);
        assert!(first.slot.current().spend(spent));
        let second = InstanceLimiter::for_origin(&url, strict);
        assert_eq!(second.slot.current().rate, strict, "the quota tightened");
        second.slot.current().take_left()
    }

    /// Two quotas whose bursts both last ten seconds of refill: a tightening
    /// of a limiter nobody spent from has the stricter quota's whole burst,
    /// as in #1630, and one half spent has half of it.
    #[test]
    fn a_tightening_takes_over_the_seconds_its_predecessor_had_left() {
        let unspent = left_after_tightening(
            "http://unspent.invalid:1740",
            Rate::new(2, 20),
            0,
            Rate::new(1, 10),
        );
        let half = left_after_tightening(
            "http://half.invalid:1740",
            Rate::new(2, 20),
            10,
            Rate::new(1, 10),
        );

        assert_eq!(
            unspent, 10,
            "an unspent limiter's tightening keeps its burst"
        );
        assert_eq!(
            half, 5,
            "ten of twenty left at 2/s is five seconds, five at 1/s"
        );
    }

    /// The credit is counted in seconds of refill, not as a share of the
    /// burst: twenty requests at ten a second are two seconds, which at one a
    /// second is two requests, not half of a burst of ten. A loose limiter
    /// built a moment before, which refills in two seconds, says nothing
    /// about the ten seconds the strict one takes (#1764).
    #[test]
    fn a_tightening_credits_seconds_of_refill() {
        let left = left_after_tightening(
            "http://seconds.invalid:1740",
            Rate::new(10, 20),
            0,
            Rate::new(1, 10),
        );

        assert_eq!(left, 2);
    }

    /// A limiter nobody sent on for half a second has refilled at least half
    /// a second of any stricter quota (#1764). The loose quota refills its
    /// burst of four in 40 ms, so its four unspent requests are 0.04 s, none
    /// at all at ten a second; ten a second for 0.5 s is five, so the
    /// stricter quota starts with its whole burst of four.
    #[tokio::test(start_paused = true)]
    async fn a_tightening_after_a_quiet_starts_with_what_the_quiet_refilled() {
        let url = url::Url::parse("http://quiet.invalid:1764").expect("url");
        let _loose = InstanceLimiter::for_origin(&url, Rate::new(100, 4));
        tokio::time::sleep(Duration::from_millis(500)).await;
        let strict = InstanceLimiter::for_origin(&url, Rate::new(10, 4));

        assert_eq!(strict.slot.current().rate, Rate::new(10, 4), "it tightened");
        assert_eq!(strict.slot.current().take_left(), 4);
    }

    /// The quiet is counted at the stricter rate, not the looser one (#1764):
    /// a tenth of a second is ten requests at a hundred a second, but none at
    /// one a second, and the loose limiter's four are none at one a second
    /// either. Short of a second's quiet, the stricter quota starts with
    /// nothing.
    #[tokio::test(start_paused = true)]
    async fn a_quiet_is_counted_at_the_stricter_rate() {
        let url = url::Url::parse("http://slow.invalid:1764").expect("url");
        let _loose = InstanceLimiter::for_origin(&url, Rate::new(100, 4));
        tokio::time::sleep(Duration::from_millis(100)).await;
        let strict = InstanceLimiter::for_origin(&url, Rate::new(1, 4));

        assert_eq!(strict.slot.current().take_left(), 0);
    }

    /// The quiet is counted from the last request let through, not from when
    /// the limiter was built (#1764): the same half second as above, ended by
    /// a request, leaves the stricter quota what the loose one had left in
    /// seconds -- none -- and what ten a second refills from that request to
    /// the count, which on a clock that has not moved is none either.
    /// Counted from the build it would have all four.
    #[tokio::test(start_paused = true)]
    async fn a_request_ends_the_quiet() {
        let url = url::Url::parse("http://ended.invalid:1764").expect("url");
        let loose = InstanceLimiter::for_origin(&url, Rate::new(100, 4));
        tokio::time::sleep(Duration::from_millis(500)).await;
        loose
            .until_ready_within(Duration::from_secs(1))
            .await
            .expect("a full limiter lets one through");
        let strict = InstanceLimiter::for_origin(&url, Rate::new(10, 4));

        assert_eq!(strict.slot.current().take_left(), 0);
    }

    /// A loosening does not end the quiet (#1764): a new limiter was built,
    /// but nothing was sent, so the stricter quota coming back half a second
    /// later has refilled its whole burst all the same.
    #[tokio::test(start_paused = true)]
    async fn a_loosening_does_not_end_the_quiet() {
        let url = url::Url::parse("http://loosened.invalid:1764").expect("url");
        drop(InstanceLimiter::for_origin(&url, Rate::new(10, 4)));
        tokio::time::sleep(Duration::from_millis(500)).await;
        let loose = InstanceLimiter::for_origin(&url, Rate::new(100, 4));
        assert_eq!(loose.slot.current().rate, Rate::new(100, 4), "it loosened");
        let strict = InstanceLimiter::for_origin(&url, Rate::new(10, 4));

        assert_eq!(strict.slot.current().take_left(), 4);
    }

    /// A loosening after a quiet starts with what the looser quota refilled
    /// in it (#1771): its burst of four takes 0.4 s at ten a second, and
    /// nothing was sent for half a second, so it starts with all four.
    #[tokio::test(start_paused = true)]
    async fn a_loosening_after_a_quiet_starts_with_what_the_quiet_refilled() {
        let url = url::Url::parse("http://quiet.invalid:1771").expect("url");
        drop(InstanceLimiter::for_origin(&url, Rate::new(1, 1)));
        tokio::time::sleep(Duration::from_millis(500)).await;
        let loose = InstanceLimiter::for_origin(&url, Rate::new(10, 4));

        assert_eq!(loose.slot.current().rate, Rate::new(10, 4), "it loosened");
        assert_eq!(loose.slot.current().take_left(), 4);
    }

    /// A loosening after a short quiet is credited in proportion to it, not
    /// with its whole burst (#1771): 150 ms at ten a second is one request of
    /// fifty. Counted in the wrong unit either way, the credit would be none
    /// or all fifty.
    #[tokio::test(start_paused = true)]
    async fn a_short_quiet_credits_a_loosening_in_proportion() {
        let url = url::Url::parse("http://short.invalid:1771").expect("url");
        drop(InstanceLimiter::for_origin(&url, Rate::new(1, 1)));
        tokio::time::sleep(Duration::from_millis(150)).await;
        let loose = InstanceLimiter::for_origin(&url, Rate::new(10, 50));

        assert_eq!(loose.slot.current().rate, Rate::new(10, 50), "it loosened");
        assert_eq!(
            loose.slot.current().take_left(),
            1,
            "of fifty, after 150 ms at ten a second"
        );
    }

    /// A loosening right after the stricter limiter was built hands out
    /// nothing, though that limiter was full (#1728): its ten requests are
    /// ten seconds at one a second, a thousand at a hundred a second, and
    /// crediting them would be the fresh burst on every alternation. What a
    /// hundred a second refills from the slot's build to the count is all it
    /// may have, and on a clock that has not moved that is nothing.
    #[tokio::test(start_paused = true)]
    async fn a_loosening_right_away_takes_nothing_from_a_full_limiter() {
        let url = url::Url::parse("http://full.invalid:1771").expect("url");
        drop(InstanceLimiter::for_origin(&url, Rate::new(1, 10)));
        let loose = InstanceLimiter::for_origin(&url, Rate::new(100, 20));

        assert_eq!(loose.slot.current().rate, Rate::new(100, 20), "it loosened");
        assert_eq!(loose.slot.current().take_left(), 0, "of twenty");
    }

    /// The quiet a loosening is credited with ends at the last request let
    /// through (#1771): half a second, then a request, then the loosening,
    /// leaves what twenty a second refills from that request to the count:
    /// nothing, on a clock that has not moved. Counted from the slot's build
    /// it would have all eight.
    #[tokio::test(start_paused = true)]
    async fn a_request_ends_the_quiet_before_a_loosening() {
        let url = url::Url::parse("http://ended.invalid:1771").expect("url");
        let strict = InstanceLimiter::for_origin(&url, Rate::new(10, 4));
        tokio::time::sleep(Duration::from_millis(500)).await;
        strict
            .until_ready_within(Duration::from_secs(1))
            .await
            .expect("a full limiter lets one through");
        drop(strict);
        let loose = InstanceLimiter::for_origin(&url, Rate::new(20, 8));

        assert_eq!(loose.slot.current().rate, Rate::new(20, 8), "it loosened");
        assert_eq!(loose.slot.current().take_left(), 0, "of eight");
    }

    /// A zero reads as one, as it always has: `0/s` means "one", not "never".
    #[test]
    fn a_zero_quota_reads_as_one() {
        assert_eq!(Rate::new(0, 0), Rate::new(1, 1));
    }

    mod lane {
        //! The priority lane (2026-11-13), on tokio's paused clock: a sleep
        //! is exactly as long as it says, so when each request is let
        //! through is a literal.

        use std::sync::{Arc, Mutex};
        use std::time::Duration;

        use tokio::time::Instant;

        use super::super::{
            BACKGROUND_FLOOR, BACKGROUND_IN_FLIGHT_QUIET, INTERACTIVE_LINGER, InstanceLimiter,
            Lane, QUIET_PERIOD, current_lane, on_lane,
        };
        use super::Rate;

        /// Who was let through, and when, counted from the test's start.
        type Grants = Arc<Mutex<Vec<(Lane, Duration)>>>;

        /// One request in `lane` on `limiter`, sent `after` from `start`,
        /// recorded in `grants` once let through.
        fn send(
            limiter: &InstanceLimiter,
            lane: Lane,
            start: Instant,
            after: Duration,
            grants: &Grants,
        ) -> tokio::task::JoinHandle<()> {
            let (limiter, grants) = (limiter.clone(), Arc::clone(grants));
            tokio::spawn(on_lane(lane, async move {
                tokio::time::sleep_until(start + after).await;
                limiter
                    .until_ready_within(Duration::from_secs(3_600))
                    .await
                    .expect("let through");
                grants.lock().unwrap().push((lane, start.elapsed()));
            }))
        }

        async fn all(handles: Vec<tokio::task::JoinHandle<()>>) {
            for handle in handles {
                handle.await.expect("the request's task");
            }
        }

        fn ms(n: u64) -> Duration {
            Duration::from_millis(n)
        }

        /// Whether `grants`, sorted, are requests a server held to `rate`
        /// a second with a burst of `burst` could have been sent: replayed
        /// through the quota's own arithmetic, none early. The first one
        /// early, where one is.
        fn early(grants: &[Duration], rate: u32, burst: u32) -> Option<Duration> {
            let interval = Duration::from_secs(1) / rate;
            let mut tat = Duration::ZERO;
            grants.iter().copied().find(|&at| {
                let from = tat.max(at);
                let early = from - at > interval * (burst - 1);
                tat = from + interval;
                early
            })
        }

        /// A sync's twenty requests queued at the start, and a person's
        /// eight arriving a few at a time while they wait, at ten a second
        /// with a burst of five: run once with the person's requests in the
        /// interactive lane and once in the background one, beside the sync
        /// as they waited before the lane. Both runs are within the quota,
        /// replayed through its arithmetic: the origin sees no more a second
        /// and no bigger burst whoever sends. With the lane, the person's
        /// first two of each few go the moment they arrive, out of the half
        /// of the burst the sync leaves, and the third at the next refill;
        /// the sync ends when it would have with the burst its own but for
        /// the two it left, 200 ms at ten a second.
        #[tokio::test(start_paused = true)]
        async fn the_lane_changes_who_goes_and_never_how_many() {
            async fn run(origin: &str, person: Lane) -> Vec<(Lane, Duration)> {
                let url = url::Url::parse(origin).expect("url");
                let limiter = InstanceLimiter::for_origin(&url, Rate::new(10, 5));
                let grants = Grants::default();
                let start = Instant::now();
                let mut handles = Vec::new();
                for _ in 0..20 {
                    handles.push(send(&limiter, Lane::Background, start, ms(0), &grants));
                }
                // Never at an instant the quota lets one through: who of two
                // arriving together goes first is the runtime's, not the lane's.
                for at in [350, 350, 360, 905, 910, 1_501, 1_501, 1_502] {
                    handles.push(send(&limiter, person, start, ms(at), &grants));
                }
                all(handles).await;
                let mut grants = grants.lock().unwrap().clone();
                grants.sort_by_key(|g| g.1);
                grants
            }

            let laned = run("http://laned.invalid:2479", Lane::Interactive).await;
            let unlaned = run("http://unlaned.invalid:2479", Lane::Background).await;

            let when = |grants: &[(Lane, Duration)]| grants.iter().map(|g| g.1).collect::<Vec<_>>();
            assert_eq!((laned.len(), unlaned.len()), (28, 28));
            assert_eq!(early(&when(&laned), 10, 5), None, "{laned:?}");
            assert_eq!(early(&when(&unlaned), 10, 5), None, "{unlaned:?}");
            assert_eq!(laned.last().map(|g| g.1), Some(ms(2_500)));
            let person: Vec<Duration> = laned
                .iter()
                .filter(|g| g.0 == Lane::Interactive)
                .map(|g| g.1)
                .collect();
            assert_eq!(
                person,
                [350, 350, 400, 905, 910, 1_501, 1_501, 1_600].map(ms)
            );
        }

        /// The checker above is no rubber stamp: a sixth request at once, or
        /// one sooner than a refill after the burst, is early.
        #[test]
        fn a_burst_past_the_quota_is_early() {
            assert_eq!(early(&[ms(0); 5], 10, 5), None);
            assert_eq!(early(&[ms(0); 6], 10, 5), Some(ms(0)));
            let mut steady = vec![ms(0); 5];
            steady.extend([ms(100), ms(150)]);
            assert_eq!(early(&steady, 10, 5), Some(ms(150)));
        }

        /// A sync keeping the quota full leaves half the burst: a person's
        /// page of two requests goes at once, where it waited a refill for
        /// each before the reserve (the priority lane, 2026-11-13).
        #[tokio::test(start_paused = true)]
        async fn a_persons_first_requests_go_at_once_beside_a_full_sync() {
            let url = url::Url::parse("http://reserve.invalid:2479").expect("url");
            let limiter = InstanceLimiter::for_origin(&url, Rate::new(10, 4));
            let grants = Grants::default();
            let start = Instant::now();
            let sync = {
                let (limiter, grants) = (limiter.clone(), Arc::clone(&grants));
                tokio::spawn(on_lane(Lane::Background, async move {
                    while start.elapsed() < ms(2_000) {
                        limiter
                            .until_ready_within(Duration::from_secs(60))
                            .await
                            .expect("let through");
                        grants
                            .lock()
                            .unwrap()
                            .push((Lane::Background, start.elapsed()));
                    }
                }))
            };
            let person: Vec<_> = [1_050, 1_050]
                .into_iter()
                .map(|at| send(&limiter, Lane::Interactive, start, ms(at), &grants))
                .collect();
            all(person).await;
            sync.await.expect("the sync");

            let mut grants = grants.lock().unwrap().clone();
            grants.sort_by_key(|g| g.1);
            let person: Vec<Duration> = grants
                .iter()
                .filter(|g| g.0 == Lane::Interactive)
                .map(|g| g.1)
                .collect();
            assert_eq!(person, [ms(1_050), ms(1_050)]);
            assert_eq!(
                early(&grants.iter().map(|g| g.1).collect::<Vec<_>>(), 10, 4),
                None
            );
        }

        /// The quota spent and four sync requests queued behind it: a
        /// person's request that arrives next is let through next, at the
        /// next refill, ahead of all four.
        #[tokio::test(start_paused = true)]
        async fn a_persons_request_takes_the_next_request_ahead_of_a_queued_sync() {
            let url = url::Url::parse("http://next.invalid:2479").expect("url");
            let limiter = InstanceLimiter::for_origin(&url, Rate::new(10, 1));
            let grants = Grants::default();
            let start = Instant::now();
            let mut handles = Vec::new();
            for _ in 0..5 {
                handles.push(send(&limiter, Lane::Background, start, ms(0), &grants));
            }
            handles.push(send(&limiter, Lane::Interactive, start, ms(10), &grants));
            all(handles).await;

            let grants = grants.lock().unwrap().clone();
            assert_eq!(grants[0], (Lane::Background, ms(0)), "the burst");
            assert_eq!(grants[1], (Lane::Interactive, ms(100)), "the next one");
            assert!(grants[2..].iter().all(|g| g.0 == Lane::Background));
            assert_eq!(grants[5].1, ms(500), "and the sync goes on after it");
        }

        /// A person's requests trickling at two a second, under a quota of
        /// ten, leave the sync the other eight: over three seconds a sync
        /// that always has a request waiting is let through 25 times
        /// besides the person's six, and each of those waits at most one
        /// refill.
        #[tokio::test(start_paused = true)]
        async fn the_sync_goes_on_while_a_persons_requests_trickle() {
            let url = url::Url::parse("http://trickle.invalid:2479").expect("url");
            let limiter = InstanceLimiter::for_origin(&url, Rate::new(10, 1));
            let grants = Grants::default();
            let start = Instant::now();
            let sync = {
                let (limiter, grants) = (limiter.clone(), Arc::clone(&grants));
                tokio::spawn(on_lane(Lane::Background, async move {
                    while start.elapsed() < ms(3_000) {
                        limiter
                            .until_ready_within(Duration::from_secs(60))
                            .await
                            .expect("let through");
                        grants
                            .lock()
                            .unwrap()
                            .push((Lane::Background, start.elapsed()));
                    }
                }))
            };
            let person: Vec<_> = [250, 750, 1_250, 1_750, 2_250, 2_750]
                .into_iter()
                .map(|at| send(&limiter, Lane::Interactive, start, ms(at), &grants))
                .collect();
            all(person).await;
            sync.await.expect("the sync");

            let grants = grants.lock().unwrap().clone();
            let synced = grants.iter().filter(|g| g.0 == Lane::Background).count();
            assert_eq!(synced, 25, "{grants:?}");
            let person: Vec<Duration> = grants
                .iter()
                .filter(|g| g.0 == Lane::Interactive)
                .map(|g| g.1)
                .collect();
            assert_eq!(person, [300, 800, 1_300, 1_800, 2_300, 2_800].map(ms));
        }

        /// Fifty of a person's requests, five seconds of the quota, do not
        /// hold a sync request for five seconds: it stands aside for
        /// [`BACKGROUND_FLOOR`] and then takes the next request the quota
        /// lets through.
        #[tokio::test(start_paused = true)]
        async fn the_sync_is_not_starved_by_a_person_who_fills_the_quota() {
            let url = url::Url::parse("http://starved.invalid:2479").expect("url");
            let limiter = InstanceLimiter::for_origin(&url, Rate::new(10, 1));
            let grants = Grants::default();
            let start = Instant::now();
            let mut handles = Vec::new();
            for _ in 0..50 {
                handles.push(send(&limiter, Lane::Interactive, start, ms(0), &grants));
            }
            handles.push(send(&limiter, Lane::Background, start, ms(0), &grants));
            all(handles).await;

            let grants = grants.lock().unwrap().clone();
            let synced = grants
                .iter()
                .find(|g| g.0 == Lane::Background)
                .expect("the sync's request")
                .1;
            assert!(
                synced >= BACKGROUND_FLOOR && synced <= BACKGROUND_FLOOR + ms(100),
                "{synced:?}: {grants:?}"
            );
        }

        /// A person's request whose answer is not in holds the sync off as
        /// one waiting on the quota does ([`super::super::Sending`]): the
        /// quota has room, but a sync request sent while the person's is in
        /// flight goes [`INTERACTIVE_LINGER`] after its answer is in. One
        /// whose answer takes five seconds holds it [`BACKGROUND_FLOOR`] and
        /// no longer.
        #[tokio::test(start_paused = true)]
        async fn the_sync_stands_aside_until_a_persons_answer_is_in() {
            async fn held_for(origin: &str, flight: Duration) -> Duration {
                let url = url::Url::parse(origin).expect("url");
                let limiter = InstanceLimiter::for_origin(&url, Rate::new(10, 5));
                let start = Instant::now();
                let sending = on_lane(
                    Lane::Interactive,
                    limiter.until_ready_sending(Duration::from_secs(60)),
                )
                .await
                .expect("the burst has room");
                let sync = {
                    let limiter = limiter.clone();
                    tokio::spawn(on_lane(Lane::Background, async move {
                        tokio::time::sleep(ms(10)).await;
                        limiter
                            .until_ready_within(Duration::from_secs(60))
                            .await
                            .expect("let through");
                        start.elapsed()
                    }))
                };
                tokio::time::sleep(flight).await;
                drop(sending);
                sync.await.expect("the sync")
            }

            assert_eq!(
                held_for("http://flight.invalid:2479", ms(300)).await,
                ms(300) + INTERACTIVE_LINGER
            );
            assert_eq!(
                held_for("http://long.invalid:2479", ms(5_000)).await,
                ms(10) + BACKGROUND_FLOOR,
                "stood aside from 10 ms, a second without one let through"
            );
        }

        /// A sync request's wait holds no place: a person's request behind
        /// it is held by nothing but the quota.
        #[tokio::test(start_paused = true)]
        async fn a_sync_requests_answer_holds_nobody() {
            let url = url::Url::parse("http://nobody.invalid:2479").expect("url");
            let limiter = InstanceLimiter::for_origin(&url, Rate::new(10, 5));
            let sync = on_lane(
                Lane::Background,
                limiter.until_ready_sending(Duration::from_secs(60)),
            )
            .await
            .expect("the burst has room");
            let start = Instant::now();
            on_lane(
                Lane::Interactive,
                limiter.until_ready_within(Duration::from_secs(60)),
            )
            .await
            .expect("the burst has room");
            assert_eq!(start.elapsed(), Duration::ZERO);
            drop(sync);
        }

        /// The ux13 Windows pass (2026-11-15): a page's read in rounds, each
        /// sent 20 ms after the answer to the one before, as a file's entry
        /// and then its bytes are. The sync's request queued behind the
        /// first round waits out the second too, rather than going in the
        /// moment between them: red before the linger, when it went at
        /// 300 ms, onto the server the second round then reached.
        #[tokio::test(start_paused = true)]
        async fn a_persons_next_round_finds_the_sync_still_aside() {
            let url = url::Url::parse("http://rounds.invalid:2479").expect("url");
            let limiter = InstanceLimiter::for_origin(&url, Rate::new(10, 5));
            let start = Instant::now();
            let round = || {
                on_lane(
                    Lane::Interactive,
                    limiter.until_ready_sending(Duration::from_secs(60)),
                )
            };
            let first = round().await.expect("the burst has room");
            let sync = {
                let limiter = limiter.clone();
                tokio::spawn(on_lane(Lane::Background, async move {
                    tokio::time::sleep(ms(10)).await;
                    limiter
                        .until_ready_within(Duration::from_secs(60))
                        .await
                        .expect("let through");
                    start.elapsed()
                }))
            };
            tokio::time::sleep(ms(300)).await;
            drop(first);
            tokio::time::sleep(ms(20)).await;
            let second = round().await.expect("the burst has room");
            tokio::time::sleep(ms(300)).await;
            drop(second);
            assert_eq!(
                sync.await.expect("the sync"),
                ms(620) + INTERACTIVE_LINGER,
                "after the second round's answer, and the linger past it"
            );
        }

        /// The linger never holds the sync past [`BACKGROUND_FLOOR`]: a
        /// person whose answered requests come every 100 ms, each starting
        /// a new linger before the last ends, still lets the sync's waiting
        /// request through a floor after it began to wait.
        #[tokio::test(start_paused = true)]
        async fn the_linger_holds_the_sync_no_longer_than_the_floor() {
            let url = url::Url::parse("http://linger.invalid:2479").expect("url");
            let limiter = InstanceLimiter::for_origin(&url, Rate::new(100, 100));
            let start = Instant::now();
            let person = {
                let limiter = limiter.clone();
                tokio::spawn(on_lane(Lane::Interactive, async move {
                    for _ in 0..30 {
                        let sending = limiter
                            .until_ready_sending(Duration::from_secs(60))
                            .await
                            .expect("the quota has room");
                        tokio::time::sleep(ms(10)).await;
                        drop(sending);
                        tokio::time::sleep(ms(90)).await;
                    }
                }))
            };
            tokio::time::sleep(ms(5)).await;
            let synced = sync_within(&limiter, start, ms(20), Duration::from_secs(60));
            assert_eq!(
                synced.await.expect("the sync"),
                (ms(20) + BACKGROUND_FLOOR, true)
            );
            person.await.expect("the person");
        }

        /// When each of a sync's requests was on the server, counted from the
        /// test's start: let through, and answered.
        type Flights = Arc<Mutex<Vec<(Duration, Duration)>>>;

        /// `count` of a sync's requests at once, each with `within` to wait
        /// and on the server for `answer` of its number once let through.
        fn fly(
            limiter: &InstanceLimiter,
            start: Instant,
            count: usize,
            within: Duration,
            answer: fn(usize) -> Duration,
            flights: &Flights,
        ) -> Vec<tokio::task::JoinHandle<()>> {
            (0..count)
                .map(|n| {
                    let (limiter, flights) = (limiter.clone(), Arc::clone(flights));
                    tokio::spawn(on_lane(Lane::Background, async move {
                        let sending = limiter
                            .until_ready_sending(within)
                            .await
                            .expect("let through");
                        let went = start.elapsed();
                        tokio::time::sleep(answer(n)).await;
                        flights.lock().unwrap().push((went, start.elapsed()));
                        drop(sending);
                    }))
                })
                .collect()
        }

        /// A person's request sent `at` from `start` and answered `answer`
        /// after it was let through: when that was.
        async fn read(
            limiter: &InstanceLimiter,
            start: Instant,
            at: Duration,
            answer: Duration,
        ) -> Duration {
            tokio::time::sleep_until(start + at).await;
            let sending = limiter
                .until_ready_sending(Duration::from_secs(60))
                .await
                .expect("let through");
            let went = start.elapsed();
            tokio::time::sleep(answer).await;
            drop(sending);
            went
        }

        /// When each of `flights` was let through, in order.
        fn went(flights: &Flights) -> Vec<Duration> {
            let mut went: Vec<_> = flights.lock().unwrap().iter().map(|f| f.0).collect();
            went.sort();
            went
        }

        /// With nobody reading the server, a sync has eight requests on it
        /// at once and no ninth (#2926): twenty-four, each answered in a
        /// second on a quota with room for all, take three seconds, where
        /// two at a time took twelve.
        #[tokio::test(start_paused = true)]
        async fn a_sync_nobody_reads_beside_keeps_eight_requests_in_flight() {
            let url = url::Url::parse("http://quiet.invalid:2926").expect("url");
            let limiter = InstanceLimiter::for_origin(&url, Rate::new(100, 100));
            let start = Instant::now();
            let flights = Flights::default();
            all(fly(
                &limiter,
                start,
                24,
                ms(60_000),
                |_| ms(1_000),
                &flights,
            ))
            .await;
            let went = went(&flights);
            assert_eq!(went[..8], [ms(0); 8]);
            assert_eq!(went[8..16], [ms(1_000); 8]);
            assert_eq!(went[16..], [ms(2_000); 8]);
        }

        /// A person's read during such a sync (#2926) goes at once and finds
        /// the eight already out, answered one every 100 ms. None of the
        /// sync's leaves while two or more are out: the seventh answer, at
        /// 700 ms, makes room for one, which stands aside for the read its
        /// [`BACKGROUND_FLOOR`]. After the read the sync keeps two at a time
        /// until [`QUIET_PERIOD`] has passed, and then eight again.
        #[tokio::test(start_paused = true)]
        async fn a_persons_read_takes_a_syncs_places_back_to_two() {
            let url = url::Url::parse("http://back.invalid:2926").expect("url");
            let limiter = InstanceLimiter::for_origin(&url, Rate::new(100, 100));
            let start = Instant::now();
            let flights = Flights::default();
            let sync = fly(
                &limiter,
                start,
                30,
                ms(60_000),
                |n| {
                    if n < 8 {
                        ms(100 * (n as u64 + 1))
                    } else {
                        ms(1_000)
                    }
                },
                &flights,
            );
            let went_at = read(&limiter, start, ms(50), ms(2_950)).await;
            assert_eq!(went_at, ms(50), "the read waits for nothing of knobas'");
            all(sync).await;

            let went = went(&flights);
            assert_eq!(went[..8], [ms(0); 8]);
            assert_eq!(went[8], ms(700) + BACKGROUND_FLOOR);
            let read_ended = ms(3_000);
            let quiet = read_ended + QUIET_PERIOD;
            let flown = flights.lock().unwrap().clone();
            for (at, _) in &flown {
                let out = flown
                    .iter()
                    .filter(|(went, answered)| went <= at && at < answered)
                    .count();
                let cap = if *at < ms(50) || *at >= quiet { 8 } else { 2 };
                assert!(out <= cap, "{out} out at {at:?}: {went:?}");
            }
            assert_eq!(
                went.iter().filter(|at| **at == quiet).count(),
                6,
                "six more beside the two out, the moment the server is quiet: {went:?}"
            );
        }

        /// A sync's requests that had a place and waited on the quota when a
        /// person came give way too (#2926): at ten a second, six are out and
        /// two wait at 150 ms. The read is answered at 160 ms, and the two
        /// leave only once the server has been quiet for [`QUIET_PERIOD`],
        /// the six still out; held to their places alone they left at the
        /// end of the linger. The wait for a place again is no more their own
        /// than the first was: each has a second to wait.
        #[tokio::test(start_paused = true)]
        async fn a_sync_request_waiting_on_the_quota_gives_way_to_a_person() {
            let url = url::Url::parse("http://giveway.invalid:2926").expect("url");
            let limiter = InstanceLimiter::for_origin(&url, Rate::new(10, 10));
            let start = Instant::now();
            let flights = Flights::default();
            let sync = fly(&limiter, start, 8, ms(1_000), |_| ms(20_000), &flights);
            assert_eq!(read(&limiter, start, ms(150), ms(10)).await, ms(150));
            all(sync).await;
            let went = went(&flights);
            assert_eq!(went[..6], [0, 0, 0, 0, 0, 100].map(ms));
            assert_eq!(went[6..], [ms(160) + QUIET_PERIOD; 2]);
        }

        /// A sync's requests that come while a person reads, with two out
        /// already, find no place until the server has been quiet for
        /// [`QUIET_PERIOD`], and then go without anything else having to
        /// happen on it (#2926): the read's end sets the instant they wake.
        #[tokio::test(start_paused = true)]
        async fn a_sync_request_that_came_during_a_read_goes_once_the_server_is_quiet() {
            let url = url::Url::parse("http://during.invalid:2926").expect("url");
            let limiter = InstanceLimiter::for_origin(&url, Rate::new(100, 100));
            let start = Instant::now();
            let flights = Flights::default();
            let mut sync = fly(&limiter, start, 2, ms(60_000), |_| ms(20_000), &flights);
            let reading = {
                let limiter = limiter.clone();
                tokio::spawn(async move { read(&limiter, start, ms(10), ms(500)).await })
            };
            tokio::time::sleep(ms(20)).await;
            sync.extend(fly(&limiter, start, 6, ms(60_000), |_| ms(1_000), &flights));
            assert_eq!(reading.await.expect("the read"), ms(10));
            all(sync).await;
            let went = went(&flights);
            assert_eq!(went[..2], [ms(0); 2]);
            assert_eq!(went[2..], [ms(510) + QUIET_PERIOD; 6]);
        }

        /// A person's request never waits for a turn of the sync's that the
        /// sync cannot take (#2926). At one a second, three of the sync's are
        /// out at two seconds and two wait, past their [`BACKGROUND_FLOOR`]
        /// at three: with three out none may leave, so the read that came at
        /// 2.5 s has the next request the quota lets through, at three, and
        /// not the one after.
        #[tokio::test(start_paused = true)]
        async fn a_person_waits_for_no_turn_the_sync_cannot_take() {
            let url = url::Url::parse("http://turn.invalid:2926").expect("url");
            let limiter = InstanceLimiter::for_origin(&url, Rate::new(1, 1));
            let start = Instant::now();
            let flights = Flights::default();
            let sync = fly(&limiter, start, 5, ms(60_000), |_| ms(20_000), &flights);
            assert_eq!(read(&limiter, start, ms(2_500), ms(10)).await, ms(3_000));
            all(sync).await;
        }

        /// A turn left to a sync request that nothing polls is left once
        /// (#2926): the read goes a refill later, where it waited for as long
        /// as nothing polled the sync.
        #[tokio::test(start_paused = true)]
        async fn a_person_leaves_a_sync_that_takes_no_turn_one_and_no_more() {
            let url = url::Url::parse("http://unpolled.invalid:2926").expect("url");
            let limiter = InstanceLimiter::for_origin(&url, Rate::new(10, 1));
            let start = Instant::now();
            let sync = || {
                on_lane(
                    Lane::Background,
                    limiter.until_ready_sending(Duration::from_secs(60)),
                )
            };
            let first = sync().await.expect("the burst");
            // Polled once, so it waits on the quota, and then not again.
            let mut second = std::pin::pin!(sync());
            assert!(
                tokio::time::timeout(Duration::ZERO, &mut second)
                    .await
                    .is_err()
            );
            let went = read(&limiter, start, ms(3_000), ms(10)).await;
            assert_eq!(went, ms(3_100));
            drop(first);
            drop(second.await.expect("polled again, it goes"));
        }

        /// What a person's reads wait on a server that answers one request at
        /// a time, 100 ms each (#2926): the first finds eight of the sync's
        /// before it, the one it is at half done, so its own answer comes
        /// after 850 ms, and at worst after nine whole ones. The next, three
        /// seconds on, finds at most two.
        #[tokio::test(start_paused = true)]
        async fn a_persons_first_read_waits_behind_eight_answers_and_the_next_behind_two() {
            let url = url::Url::parse("http://onehand.invalid:2926").expect("url");
            let limiter = InstanceLimiter::for_origin(&url, Rate::new(100, 100));
            let hand = Arc::new(tokio::sync::Semaphore::new(1));
            let ask = |lane: Lane| {
                let (limiter, hand) = (limiter.clone(), Arc::clone(&hand));
                on_lane(lane, async move {
                    let sending = limiter
                        .until_ready_sending(Duration::from_secs(60))
                        .await
                        .expect("let through");
                    let turn = hand.acquire().await.expect("never closed");
                    tokio::time::sleep(ms(100)).await;
                    drop((turn, sending));
                })
            };
            let sync: Vec<_> = (0..60)
                .map(|_| tokio::spawn(ask(Lane::Background)))
                .collect();
            tokio::time::sleep(ms(1_050)).await;
            let asked = Instant::now();
            ask(Lane::Interactive).await;
            assert_eq!(asked.elapsed(), ms(850));
            tokio::time::sleep(ms(3_000)).await;
            let asked = Instant::now();
            ask(Lane::Interactive).await;
            assert!(asked.elapsed() <= ms(300), "{:?}", asked.elapsed());
            all(sync).await;
        }

        /// A page's reads behind what it drew, and those asked ahead, have
        /// two places among them however quiet the server is (#2926), so the
        /// next press meets two of them and not eight. They leave a sync
        /// beside them the other six, and a sync whose twelve
        /// walks fill every place it is given does not keep them from theirs.
        #[tokio::test(start_paused = true)]
        async fn a_pages_reads_share_two_places_on_a_quiet_server() {
            use super::super::{LaneMark, ahead, behind};
            async fn all_out(origin: &str, walks: usize) -> (Vec<Duration>, Vec<Duration>) {
                let url = url::Url::parse(origin).expect("url");
                let limiter = InstanceLimiter::for_origin(&url, Rate::new(100, 100));
                let start = Instant::now();
                let page = Flights::default();
                let synced = Flights::default();
                let marks = [
                    behind(async { LaneMark::current() }).await,
                    ahead(async { LaneMark::current() }).await,
                ];
                let mut reads: Vec<_> = (0..6)
                    .map(|n| {
                        let (limiter, page) = (limiter.clone(), Arc::clone(&page));
                        tokio::spawn(marks[n % 2].on(async move {
                            let sending = limiter
                                .until_ready_sending(ms(60_000))
                                .await
                                .expect("let through");
                            let went = start.elapsed();
                            tokio::time::sleep(ms(1_000)).await;
                            page.lock().unwrap().push((went, start.elapsed()));
                            drop(sending);
                        }))
                    })
                    .collect();
                // As a run walks: each walk sends its next request on the
                // answer to the one before, six one after another.
                for _ in 0..walks {
                    let (limiter, synced) = (limiter.clone(), Arc::clone(&synced));
                    reads.push(tokio::spawn(async move {
                        for _ in 0..6 {
                            all(fly(&limiter, start, 1, ms(60_000), |_| ms(1_000), &synced)).await;
                        }
                    }));
                }
                all(reads).await;
                (went(&page), went(&synced))
            }

            let two_a_second = [0, 0, 1_000, 1_000, 2_000, 2_000].map(ms);
            let (page, _) = all_out("http://page.invalid:2926", 0).await;
            assert_eq!(page, two_a_second);

            let (page, synced) = all_out("http://beside.invalid:2926", 12).await;
            assert_eq!(synced[..6], [ms(0); 6], "the six places left");
            for second in 0..5 {
                let at =
                    |went: &[Duration]| went.iter().filter(|w| **w == ms(second * 1_000)).count();
                assert!(at(&page) <= 2, "{page:?}");
                assert_eq!(at(&page) + at(&synced), 8, "{page:?} {synced:?}");
            }
            assert!(page[5] < ms(5_000), "none starved: {page:?}");
        }

        /// The quota bounds the requests a second at both caps (#2926): a
        /// sync with more to send than ten a second lets through, and a
        /// person's reads in the middle of it. Nothing goes early by the
        /// quota's own arithmetic, with eight places or with two; and with
        /// eight the sync has the whole quota against a server that takes
        /// half a second an answer, where two places give it four a second.
        #[tokio::test(start_paused = true)]
        async fn the_quota_bounds_the_sync_at_both_caps() {
            let url = url::Url::parse("http://bound.invalid:2926").expect("url");
            let limiter = InstanceLimiter::for_origin(&url, Rate::new(10, 5));
            let start = Instant::now();
            let flights = Flights::default();
            let sync = fly(&limiter, start, 150, ms(60_000), |_| ms(500), &flights);
            let mut sent = Vec::new();
            for at in [5_010, 5_510, 6_010] {
                sent.push(read(&limiter, start, ms(at), ms(200)).await);
            }
            all(sync).await;

            let synced = went(&flights);
            let between = |from: u64, to: u64| {
                synced
                    .iter()
                    .filter(|at| (ms(from)..ms(to)).contains(at))
                    .count()
            };
            assert_eq!(between(1_000, 5_000), 40, "ten a second: {synced:?}");
            assert_eq!(between(7_000, 11_000), 16, "four a second: {synced:?}");
            assert_eq!(between(13_000, 17_000), 40, "ten again: {synced:?}");
            sent.extend(synced);
            sent.sort();
            assert_eq!(early(&sent, 10, 5), None, "{sent:?}");
        }

        /// The higher cap puts no more of a sync's requests in the race for
        /// the quota (#2926): at one a second, ten requests that may each
        /// wait three seconds on it all go, one a second, because at most two
        /// wait on it at once. With every place waiting, the fifth ran out.
        #[tokio::test(start_paused = true)]
        async fn a_low_quota_runs_out_no_request_of_a_quiet_sync() {
            let url = url::Url::parse("http://low.invalid:2926").expect("url");
            let limiter = InstanceLimiter::for_origin(&url, Rate::new(1, 1));
            let start = Instant::now();
            let flights = Flights::default();
            all(fly(&limiter, start, 10, ms(3_000), |_| ms(5_000), &flights)).await;
            assert_eq!(
                went(&flights),
                (0..10).map(|n| ms(n * 1_000)).collect::<Vec<_>>()
            );
        }

        /// A sync's run that is stopped leaves no place taken, whether its
        /// requests were out or waited on the quota (#2926): eight of the
        /// next run's go as if it had never been.
        #[tokio::test(start_paused = true)]
        async fn a_stopped_syncs_places_are_given_back() {
            let url = url::Url::parse("http://stopped.invalid:2926").expect("url");
            let limiter = InstanceLimiter::for_origin(&url, Rate::new(10, 10));
            let start = Instant::now();
            let stopped = fly(
                &limiter,
                start,
                12,
                ms(60_000),
                |_| ms(60_000),
                &Flights::default(),
            );
            tokio::time::sleep(ms(150)).await;
            for request in stopped {
                request.abort();
                let _ = request.await;
            }
            // The quota's whole burst again.
            tokio::time::sleep(ms(2_000)).await;
            let flights = Flights::default();
            all(fly(&limiter, start, 8, ms(60_000), |_| ms(5_000), &flights)).await;
            assert_eq!(
                went(&flights),
                [2_150, 2_150, 2_150, 2_150, 2_150, 2_250, 2_350, 2_450].map(ms),
                "half the burst, then one a refill, on eight places"
            );
        }

        /// A sync request waiting for a place in flight waits on the
        /// server's time on the sync's earlier requests, not its own: eight
        /// that take ten seconds each leave a ninth, allowed one second of
        /// waiting, to go once one of theirs is answered.
        #[tokio::test(start_paused = true)]
        async fn waiting_for_a_place_in_flight_does_not_count_against_the_wait() {
            let url = url::Url::parse("http://place.invalid:2479").expect("url");
            let limiter = InstanceLimiter::for_origin(&url, Rate::new(100, 100));
            let start = Instant::now();
            let held = on_lane(Lane::Background, async {
                let mut held = Vec::new();
                for _ in 0..BACKGROUND_IN_FLIGHT_QUIET {
                    held.push(
                        limiter
                            .until_ready_sending(Duration::from_secs(60))
                            .await
                            .expect("a place"),
                    );
                }
                held
            })
            .await;
            let ninth = sync_within(&limiter, start, ms(0), Duration::from_secs(1));
            tokio::time::sleep(ms(10_000)).await;
            drop(held);
            assert_eq!(ninth.await.expect("the sync"), (ms(10_000), true));
        }

        /// A person's request yields nothing on another origin: the sync of
        /// a second server goes on at its own quota.
        #[tokio::test(start_paused = true)]
        async fn a_person_on_one_origin_holds_no_sync_on_another() {
            let one = url::Url::parse("http://one.invalid:2479").expect("url");
            let other = url::Url::parse("http://other.invalid:2479").expect("url");
            let busy = InstanceLimiter::for_origin(&one, Rate::new(1, 1));
            let quiet = InstanceLimiter::for_origin(&other, Rate::new(10, 1));
            let grants = Grants::default();
            let start = Instant::now();
            // The first takes `one`'s burst; the second waits a second on it.
            let person = vec![
                send(&busy, Lane::Interactive, start, ms(0), &grants),
                send(&busy, Lane::Interactive, start, ms(0), &grants),
            ];
            let sync = vec![
                send(&quiet, Lane::Background, start, ms(10), &grants),
                send(&quiet, Lane::Background, start, ms(10), &grants),
            ];
            all(sync).await;
            assert_eq!(start.elapsed(), ms(110), "the other origin's own pace");
            all(person).await;
        }

        /// One sync request in the background lane with `within` to wait,
        /// sent `after` from `start`: when it ended and whether it was let
        /// through.
        fn sync_within(
            limiter: &InstanceLimiter,
            start: Instant,
            after: Duration,
            within: Duration,
        ) -> tokio::task::JoinHandle<(Duration, bool)> {
            let limiter = limiter.clone();
            tokio::spawn(on_lane(Lane::Background, async move {
                tokio::time::sleep_until(start + after).await;
                let went = limiter.until_ready_within(within).await.is_ok();
                (start.elapsed(), went)
            }))
        }

        /// A person filling the quota for ten seconds, and a sync with ten
        /// requests queued, each allowed five seconds of waiting. The
        /// person leaves the sync about one request a second
        /// ([`BACKGROUND_FLOOR`]), so its later requests stand aside for
        /// more than five seconds: none of that is the sync's own wait, so
        /// every one goes (the ux12 Windows pass: a Gitea run stopped on
        /// knobas' own quota after 45 s of a person's reads). Counted
        /// against the wait, the last five run out.
        #[tokio::test(start_paused = true)]
        async fn standing_aside_for_a_person_does_not_count_against_the_wait() {
            let url = url::Url::parse("http://aside.invalid:2479").expect("url");
            let limiter = InstanceLimiter::for_origin(&url, Rate::new(10, 1));
            let grants = Grants::default();
            let start = Instant::now();
            let person: Vec<_> = (0..100)
                .map(|_| send(&limiter, Lane::Interactive, start, ms(0), &grants))
                .collect();
            let sync: Vec<_> = (0..10)
                .map(|_| sync_within(&limiter, start, ms(1), Duration::from_secs(5)))
                .collect();
            let mut ended = Vec::new();
            for handle in sync {
                ended.push(handle.await.expect("the sync request's task"));
            }
            all(person).await;

            assert!(ended.iter().all(|(_, went)| *went), "{ended:?}");
            assert!(
                ended.iter().any(|(at, _)| *at > Duration::from_secs(6)),
                "some stood aside past the five seconds: {ended:?}"
            );
        }

        /// The sync does not wait for ever behind a person: a request's wait
        /// ends [`STAND_ASIDE_CEILING`](super::super::STAND_ASIDE_CEILING)
        /// past its own allowance however long a person's requests fill the
        /// quota. Fifteen minutes of a person at one a second, and five
        /// hundred sync requests: the floor lets about one a second of them
        /// through, so the late ones end on the quota, none later than the
        /// ceiling.
        #[tokio::test(start_paused = true)]
        async fn a_sync_request_stands_aside_for_at_most_the_ceiling() {
            use super::super::STAND_ASIDE_CEILING;
            let url = url::Url::parse("http://ceiling.invalid:2479").expect("url");
            let limiter = InstanceLimiter::for_origin(&url, Rate::new(1, 1));
            let grants = Grants::default();
            let start = Instant::now();
            let within = Duration::from_secs(5);
            let person: Vec<_> = (0..900)
                .map(|_| send(&limiter, Lane::Interactive, start, ms(0), &grants))
                .collect();
            let sync: Vec<_> = (0..500)
                .map(|_| sync_within(&limiter, start, ms(1), within))
                .collect();
            let mut ended = Vec::new();
            for handle in sync {
                ended.push(handle.await.expect("the sync request's task"));
            }
            all(person).await;

            let limit = ms(1) + within + STAND_ASIDE_CEILING;
            assert!(
                ended.iter().all(|(at, _)| *at <= limit),
                "{:?}",
                ended.iter().map(|e| e.0).max()
            );
            assert!(
                ended.iter().any(|(_, went)| !went),
                "the ceiling ended some"
            );
            assert!(ended.iter().any(|(_, went)| *went), "the floor let some go");
        }

        /// Outside any lane a request is a person's; a lane inside a lane
        /// holds for its own call.
        #[tokio::test]
        async fn a_request_is_a_persons_unless_marked() {
            assert_eq!(current_lane(), Lane::Interactive);
            on_lane(Lane::Background, async {
                assert_eq!(current_lane(), Lane::Background);
                on_lane(Lane::Interactive, async {
                    assert_eq!(current_lane(), Lane::Interactive);
                })
                .await;
                assert_eq!(current_lane(), Lane::Background);
            })
            .await;
        }
    }
}
