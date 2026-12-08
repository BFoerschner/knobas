//! **A written item is read until it rests** (ADR-0031's read-back, carried
//! on, as amended 2026-12-07): a run, by the run rule, and an item of any
//! other kind that declares the states its items rest in, by its state
//! (#2804).
//!
//! It began as the TeamCity run fix (2026-11-25,
//! `docs/decisions/2026-11-25-a-started-run-moves-on-at-once.md`, Fable's
//! ruling 1). Björn: "Team city isn't syncing a started run immediately after
//! it's started." A landed *Run* is read back by id (ADR-0031): the mirror
//! holds the build as TeamCity queued it. Then nothing read it again until the
//! source's next scheduled run, 300 s on the live sources: TeamCity's agent
//! started the build within seconds and every page said *queued* for minutes,
//! then *running* for minutes after it had finished.
//!
//! So the read-back goes on. Where the item a landed write was read back by
//! has not come to rest, it is refreshed by id again
//! ([`super::refresh::refresh`], `Lock::Try`) on a falling cadence until it
//! has. Two rules say whether it has, the run rule first:
//!
//! - **The run rule** ([`by_the_run_rule`]): an item of a kind whose `frame`
//!   is `run` rests once its payload names a `finished` instant. It decides
//!   for every run, so a run kind that also declares resting states is
//!   followed once, as a run, and as before.
//! - **The resting states** ([`by_resting_states`], spec #2784): an item of
//!   any other kind that declares the states its items rest in (expiry's
//!   `rest`, ADR-0068) rests once its state is one of them. Its state alone
//!   decides: no `finished` instant is asked, as expiry asks. An item whose
//!   state the kind's map does not name has not come to rest, so a state path
//!   that misses on real records is read on to the 2 h end. A recovered
//!   process is followed from `running` to its end, its page shown or not.
//!
//! - every 2 s for the first 30 s after the read-back, every 5 s up to 5 min,
//!   every 15 s after that;
//! - as a person's read for the first 30 s, then in the background lane
//!   (`knobas_http::behind`, ADR-0042);
//! - a run of the source holding its lock skips the tick (`RunInFlight`),
//!   and the next tick reads on (TeamCity's run reads every build in flight
//!   with its own poll). The lock also turns a read away
//!   while another follow's read of the source holds it, for that one read:
//!   so a read turned away tries again [`BUSY`] on, up to [`BUSY_RETRIES`]
//!   times, before it skips the tick (#2594: a chain's runs keep one clock
//!   and are read at once together);
//! - a tick whose item arrived as the mirror holds it tells nothing
//!   (`RefreshOutcome::Unchanged`), so an item that has not moved (a build
//!   waiting for an agent) costs the window nothing.
//!
//! It ends when the item rests or is gone, after 2 h, after 5 failed reads in
//! a row, when the source is turned off or removed, or at the quit. It is not
//! taken up again after a restart: the source's runs catch the item up, and
//! the Builds pages read the runs they draw in flight when shown. At most
//! [`PER_SOURCE`] items of one source are followed; a newer one stops the
//! oldest.
//!
//! **A started run brings its chain** (#2594, ADR-0064's *build chain*). A
//! run waits on others before it starts (its kind's `waits_on`: TeamCity's
//! snapshot dependencies), and those are queued by the same press. On every
//! read of a followed run, each run it waits on that the mirror does not hold
//! as finished is followed too, the same way: read by id at once (it may not
//! be mirrored yet), then on the cadence, to the same ends, and each brings
//! its own. They keep the clock of the run that brought them, so a chain's
//! 30 s as a person and its 2 h end where the started run's do. A chain
//! counts against [`PER_SOURCE`] run by run, but **only a write's own item
//! makes room**: a run of a chain joins only where a slot is free and stops
//! nobody, and one left out joins on a later read of the run that waits on
//! it, once a slot frees. So the started run is never stopped by its own
//! chain, and a source has at most [`PER_SOURCE`] reads in flight however
//! long the chain.
//! A run of a chain read as gone (deleted, or outside a scoped source, so
//! never mirrored) is not brought again.
//!
//! Not polling for somebody else's change: the press started a process, and
//! reading it until it rests is that write's read-back.
//!
//! The local check says the same rule from the descriptor alone, before any
//! sync ([`knobas_wasm_host::manifest::followed_kinds`], #2805): a change to which
//! kinds are followed, or to what ends a follow, changes it too.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use knobas_sync::refresh::{Lock, RefreshError, RefreshOutcome};
use knobas_sync::scheduler::Scheduler;

/// How many items of one source are followed at once.
pub const PER_SOURCE: usize = 5;

/// How long an item is followed at most.
pub const AT_MOST: Duration = Duration::from_secs(2 * 60 * 60);

/// How long a followed item's reads go as a person's, before the background lane.
const AS_A_PERSON: Duration = Duration::from_secs(30);

/// How many failed reads in a row end a follow.
const FAILURES: u32 = 5;

/// How long the wait between two reads looks up to see the quit or a stop.
const NAP: Duration = Duration::from_millis(250);

/// How soon a read the source's lock turned away tries again: another
/// follow's read holds it for one read, a run for the whole run.
const BUSY: Duration = Duration::from_millis(500);

/// How many times in a row a turned-away read tries again [`BUSY`] on
/// before it waits the cadence.
const BUSY_RETRIES: u32 = 3;

/// The wait before a follow's next read, `cadence` being [`next_wait`]'s:
/// none for a run of a chain's first read (`first`), [`BUSY`] after the
/// lock turned `busy` reads in a row away, up to [`BUSY_RETRIES`], else the
/// cadence.
fn wait_before(cadence: Duration, first: bool, busy: u32) -> Duration {
    if first {
        Duration::ZERO
    } else if (1..=BUSY_RETRIES).contains(&busy) {
        BUSY.min(cadence)
    } else {
        cadence
    }
}

/// The wait before the next read, `elapsed` after the read-back: 2 s for the
/// first 30 s, 5 s up to 5 min, 15 s after that, `None` past [`AT_MOST`].
#[must_use]
pub fn next_wait(elapsed: Duration) -> Option<Duration> {
    if elapsed >= AT_MOST {
        None
    } else if elapsed < Duration::from_secs(30) {
        Some(Duration::from_secs(2))
    } else if elapsed < Duration::from_secs(5 * 60) {
        Some(Duration::from_secs(5))
    } else {
        Some(Duration::from_secs(15))
    }
}

/// The items being followed, by source, oldest first, each with its stop.
#[derive(Clone, Default)]
pub(crate) struct ItemFollows(Arc<Mutex<Follows>>);

#[derive(Default)]
struct Follows {
    items: HashMap<String, VecDeque<Followed>>,
    /// The runs of a chain whose read came back [`RefreshOutcome::Gone`]:
    /// deleted, or outside the source's scope (a TeamCity source scoped to
    /// a project, a dependency in another), never mirrored, so never held
    /// as finished. Not brought again, or every read of the run waiting on
    /// one would read it again. At most [`GONE_KEPT`].
    gone: HashSet<String>,
}

/// How many gone runs of chains are kept, past which they are forgotten.
const GONE_KEPT: usize = 256;

#[derive(Clone)]
struct Followed {
    entity: String,
    stop: Arc<AtomicBool>,
}

impl ItemFollows {
    /// The follows of the scheduler's `FollowLandings`, or `None` for a
    /// scheduler not started by [`super::start_scheduler`], which follows
    /// nothing.
    fn of(scheduler: &Scheduler) -> Option<ItemFollows> {
        scheduler
            .deps()
            .events
            .as_any()?
            .downcast_ref::<super::write_queue::FollowLandings>()
            .map(super::write_queue::FollowLandings::follows)
    }

    /// Note `entity` of `source` as followed, stopping the oldest past
    /// [`PER_SOURCE`]. `None` when it is followed already.
    fn begin(&self, source: &str, entity: &str) -> Option<Arc<AtomicBool>> {
        let mut all = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let items = all.items.entry(source.to_owned()).or_default();
        if items.iter().any(|item| item.entity == entity) {
            return None;
        }
        while items.len() >= PER_SOURCE {
            if let Some(oldest) = items.pop_front() {
                oldest.stop.store(true, Ordering::SeqCst);
            }
        }
        let stop = Arc::new(AtomicBool::new(false));
        items.push_back(Followed {
            entity: entity.to_owned(),
            stop: Arc::clone(&stop),
        });
        Some(stop)
    }

    /// Note `entity` of `source` as followed for the chain of a followed run,
    /// only where a slot is free: it stops no follow. `None` when it is
    /// followed already or [`PER_SOURCE`] are.
    fn join(&self, source: &str, entity: &str) -> Option<Arc<AtomicBool>> {
        let mut all = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if all.gone.contains(entity) {
            return None;
        }
        let items = all.items.entry(source.to_owned()).or_default();
        if items.len() >= PER_SOURCE || items.iter().any(|item| item.entity == entity) {
            return None;
        }
        let stop = Arc::new(AtomicBool::new(false));
        items.push_back(Followed {
            entity: entity.to_owned(),
            stop: Arc::clone(&stop),
        });
        Some(stop)
    }

    /// The follow `stop` belongs to has ended.
    fn end(&self, source: &str, stop: &Arc<AtomicBool>) {
        let mut all = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(items) = all.items.get_mut(source) {
            items.retain(|item| !Arc::ptr_eq(&item.stop, stop));
            if items.is_empty() {
                all.items.remove(source);
            }
        }
    }

    /// The run `entity` of a chain read as gone: not brought again.
    fn gone(&self, entity: &str) {
        let mut all = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if all.gone.len() >= GONE_KEPT {
            all.gone.clear();
        }
        all.gone.insert(entity.to_owned());
    }

    /// The items of `source` being followed now, oldest first.
    #[must_use]
    pub(crate) fn of_source(&self, source: &str) -> Vec<String> {
        let all = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        all.items
            .get(source)
            .map(|items| items.iter().map(|item| item.entity.clone()).collect())
            .unwrap_or_default()
    }
}

/// The items of `source` being followed now, oldest first: empty for a
/// scheduler that follows nothing. For a test.
#[must_use]
pub fn followed(scheduler: &Scheduler, source: &str) -> Vec<String> {
    ItemFollows::of(scheduler).map_or_else(Vec::new, |follows| follows.of_source(source))
}

/// Whether `entity` is live in the mirror and has not come to rest: what
/// keeps a follow going ([`by_the_run_rule`], [`by_resting_states`]).
pub(crate) async fn unrested(scheduler: &Scheduler, entity: &str) -> bool {
    matches!(mirrored(scheduler, entity).await, Mirrored::Unrested { .. })
}

/// What the mirror holds of `entity`, as a follow reads it.
enum Mirrored {
    /// No live row, or one the follow cannot read.
    Nothing,
    /// Live and not at rest, and the keys of the runs it waits on.
    Unrested { waits_on: Vec<String> },
    /// Anything else: an item at rest, or one no rule follows.
    Settled,
}

async fn mirrored(scheduler: &Scheduler, entity: &str) -> Mirrored {
    let deps = scheduler.deps();
    let Ok(parsed) = knobas_core::entity::EntityRef::parse(entity) else {
        return Mirrored::Nothing;
    };
    let row: Option<(String, serde_json::Value)> =
        sqlx::query_as("select kind, payload from sync.live_item where entity_id = $1")
            .bind(entity)
            .fetch_optional(&deps.pool)
            .await
            .ok()
            .flatten();
    let Some((kind, payload)) = row else {
        return Mirrored::Nothing;
    };
    let Ok(declarations) = super::paths::declared_paths(&deps.pool, deps.registry.as_ref()).await
    else {
        return Mirrored::Nothing;
    };
    declarations
        .get(&parsed.namespace, &kind)
        .and_then(|paths| {
            by_the_run_rule(paths, &payload, &parsed.namespace)
                .or_else(|| by_resting_states(paths, &payload))
        })
        .unwrap_or(Mirrored::Settled)
}

/// **The run rule**: an item of a kind whose `frame` is `run` has not come
/// to rest while its payload names no `finished` instant, and brings the
/// runs it waits on (`waits_on`, keys in `namespace`); once it names one,
/// it has. `None` for a kind that is no run, which the next rule reads.
fn by_the_run_rule(
    paths: &knobas_core::payload::KindPaths,
    payload: &serde_json::Value,
    namespace: &str,
) -> Option<Mirrored> {
    use knobas_core::payload::{Frame, resolve_list, resolve_string};
    if paths.frame != Some(Frame::Run) {
        return None;
    }
    if resolve_string(payload, &paths.finished).is_some() {
        return Some(Mirrored::Settled);
    }
    Some(Mirrored::Unrested {
        waits_on: resolve_list(payload, &paths.waits_on)
            .iter()
            .map(|key| knobas_core::entity::EntityRef::new(namespace, key))
            .map(|run| run.to_string())
            .collect(),
    })
}

/// **The resting states** (spec #2784, #2804): an item of a kind that
/// declares the states its items rest in has not come to rest while its
/// state is none of them, and brings no chain. `None` for a kind that
/// declares none, which no rule follows.
fn by_resting_states(
    paths: &knobas_core::payload::KindPaths,
    payload: &serde_json::Value,
) -> Option<Mirrored> {
    use knobas_core::expiry::{Rests, rests};
    match rests(paths, payload) {
        Rests::Undeclared => None,
        Rests::Rests => Some(Mirrored::Settled),
        Rests::DoesNotRest => Some(Mirrored::Unrested {
            waits_on: Vec::new(),
        }),
    }
}

/// After a landed write's read-back of `entity`: follow it, in the
/// scheduler's background set, when it has not come to rest. Answers whether a
/// follow began.
pub(crate) async fn follow_if_unrested(scheduler: &Scheduler, source: &str, entity: &str) -> bool {
    let Some(follows) = ItemFollows::of(scheduler) else {
        return false;
    };
    if !unrested(scheduler, entity).await {
        return false;
    }
    let Some(stop) = follows.begin(source, entity) else {
        return false;
    };
    let began = Instant::now();
    bring_chain(scheduler, source, entity, began).await;
    let spawned = scheduler.background().spawn(to_its_end(
        Followed {
            entity: entity.to_owned(),
            stop: Arc::clone(&stop),
        },
        scheduler.clone(),
        source.to_owned(),
        follows,
        began,
        false,
    ));
    if !spawned {
        // The quit has begun: the next start's scheduled run reads it.
        follows_end(scheduler, source, &stop);
    }
    spawned
}

fn follows_end(scheduler: &Scheduler, source: &str, stop: &Arc<AtomicBool>) {
    if let Some(follows) = ItemFollows::of(scheduler) {
        follows.end(source, stop);
    }
}

/// Follow each run `entity` waits on that the mirror does not hold as
/// settled and nobody follows yet, where a slot is free (the module's
/// *brings its chain*), on the clock `began` of the run that brought it.
async fn bring_chain(scheduler: &Scheduler, source: &str, entity: &str, began: Instant) {
    let Some(follows) = ItemFollows::of(scheduler) else {
        return;
    };
    let Mirrored::Unrested { waits_on } = mirrored(scheduler, entity).await else {
        return;
    };
    for run in waits_on {
        if matches!(mirrored(scheduler, &run).await, Mirrored::Settled) {
            continue;
        }
        let Some(stop) = follows.join(source, &run) else {
            continue;
        };
        let chained = to_its_end(
            Followed {
                entity: run,
                stop: Arc::clone(&stop),
            },
            scheduler.clone(),
            source.to_owned(),
            follows.clone(),
            began,
            true,
        );
        if !scheduler.background().spawn(chained) {
            follows_end(scheduler, source, &stop);
        }
    }
}

/// [`follow`] `item`, then note its follow ended: the task a follow is
/// spawned as. Boxed by name, so a run of a chain can bring its own chain.
fn to_its_end(
    item: Followed,
    scheduler: Scheduler,
    source: String,
    follows: ItemFollows,
    began: Instant,
    at_once: bool,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> {
    Box::pin(async move {
        let gone = follow(
            &scheduler,
            &source,
            &item.entity,
            &item.stop,
            began,
            at_once,
        )
        .await;
        follows.end(&source, &item.stop);
        if gone && at_once {
            follows.gone(&item.entity);
        }
    })
}

/// Read `entity` again on [`next_wait`]'s cadence, timed from `began`, until
/// it rests, or the follow ends otherwise (the module's list);
/// the first read at once when `at_once`. Each read brings its chain.
/// `true` when it ended on a read that found `entity` gone.
async fn follow(
    scheduler: &Scheduler,
    source: &str,
    entity: &str,
    stop: &AtomicBool,
    began: Instant,
    at_once: bool,
) -> bool {
    let (mut failed, mut busy) = (0, 0);
    let mut first = at_once;
    while let Some(cadence) = next_wait(began.elapsed()) {
        let wait = wait_before(cadence, std::mem::take(&mut first), busy);
        if !nap(scheduler, wait, stop).await {
            return false;
        }
        let read = super::refresh::refresh(scheduler, entity, None, Lock::Try);
        let outcome = if began.elapsed() < AS_A_PERSON {
            read.await
        } else {
            knobas_http::behind(read).await
        };
        match outcome {
            Ok(RefreshOutcome::Refreshed | RefreshOutcome::Unchanged) => (failed, busy) = (0, 0),
            // A run of the source holds the lock, or another follow's read
            // does, for a moment: [`wait_before`].
            Ok(RefreshOutcome::RunInFlight) => {
                busy += 1;
                continue;
            }
            Ok(RefreshOutcome::Gone) => return true,
            Ok(RefreshOutcome::NotOffered)
            | Err(
                RefreshError::TurnedOff(_)
                | RefreshError::NotConfigured(_)
                | RefreshError::NotAnEntity(_),
            ) => return false,
            Err(error @ (RefreshError::Build(_) | RefreshError::Sync(_))) => {
                failed += 1;
                tracing::info!(%entity, failed, %error, "a followed item could not be read");
                if failed >= FAILURES {
                    return false;
                }
                continue;
            }
        }
        if !unrested(scheduler, entity).await {
            return false;
        }
        bring_chain(scheduler, source, entity, began).await;
    }
    tracing::info!(%entity, "a followed item has not come to rest after 2 h; the source's runs read it from here");
    false
}

/// Wait `wait`, looking up every [`NAP`]: `false` once the quit has begun or
/// the follow was stopped.
async fn nap(scheduler: &Scheduler, wait: Duration, stop: &AtomicBool) -> bool {
    let until = Instant::now() + wait;
    loop {
        if stop.load(Ordering::SeqCst) || scheduler.background().is_closed() {
            return false;
        }
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return true;
        }
        tokio::time::sleep(left.min(NAP)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cadence_falls_from_two_to_five_to_fifteen_seconds_and_ends_at_two_hours() {
        let s = Duration::from_secs;
        assert_eq!(next_wait(s(0)), Some(s(2)));
        assert_eq!(next_wait(s(29)), Some(s(2)));
        assert_eq!(next_wait(s(30)), Some(s(5)));
        assert_eq!(next_wait(s(299)), Some(s(5)));
        assert_eq!(next_wait(s(300)), Some(s(15)));
        assert_eq!(next_wait(s(7_199)), Some(s(15)));
        assert_eq!(next_wait(s(7_200)), None);
    }

    #[test]
    fn a_sixth_run_of_a_source_stops_the_oldest_and_a_run_is_followed_once() {
        let follows = ItemFollows::default();
        let stops: Vec<_> = (0..PER_SOURCE)
            .map(|n| {
                follows
                    .begin("tc", &format!("tc:build:{n}"))
                    .expect("a new run")
            })
            .collect();
        assert!(
            follows.begin("tc", "tc:build:3").is_none(),
            "followed already"
        );
        let sixth = follows.begin("tc", "tc:build:9").expect("a new run");
        assert!(stops[0].load(Ordering::SeqCst), "the oldest is stopped");
        assert!(stops[1..].iter().all(|stop| !stop.load(Ordering::SeqCst)));
        assert_eq!(follows.of_source("tc").len(), PER_SOURCE);
        assert!(
            follows.begin("other", "other:build:1").is_some(),
            "per source"
        );
        follows.end("tc", &sixth);
        assert!(!follows.of_source("tc").contains(&"tc:build:9".to_owned()));
    }
}
