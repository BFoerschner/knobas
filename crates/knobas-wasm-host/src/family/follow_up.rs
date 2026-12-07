//! Follow-up calls, a family of `knobas:adapter@1.8.0` (spec #2638): work that outlives a call: the follow-up export, called with each note the component left during a call.
//!
//! The host's half of `wit/follow-up.wit` (ADR-0065 *Follow-up calls*,
//! #2666). A call of a source holds [`Notes`] in its store: the notes the
//! component leaves through `follow-up-notes.leave`, held to the caps. When
//! the store goes, the call's notes are each handed to the follow-up
//! runtime ([`runtime`]), which calls the component's `follow-up` export in a
//! fresh store of the same source, under the adapter's deadline and memory
//! cap, its requests in the background lane (`knobas_http::behind`). Nobody
//! waits on it. A follow-up that fails is logged for the source.
//!
//! The source's [`Kept`] memory holds its pending follow-ups ([`Behind`]): a
//! rebuild of the source with another config, credential or permission
//! retires that memory and aborts them, and so does the adapter going.

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use knobas_source::SourceDescriptor;
use tokio::task::AbortHandle;
use wasmtime::component::{Component, ComponentExportIndex};

use crate::bindings::knobas::adapter::follow_up_notes;
use crate::family::memory::Kept;
use crate::{HostState, LoadError, Version, WasmAdapter, convert, limits, net, new_store, wit};

/// The interface the component exports `follow-up` in.
const FOLLOW_UP_EXPORT: &str = "knobas:adapter/follow-up";

/// How deep follow-ups go: a source's call is depth 0, and a note left at
/// depth `d` is a follow-up at `d + 1`, made only up to this.
pub const MAX_DEPTH: u32 = 3;

/// How many follow-ups one call of a source may lead to, its follow-ups'
/// notes included.
pub const MAX_COUNT: u32 = 16;

/// The longest note the host takes, in bytes.
pub const MAX_NOTE_BYTES: usize = 64 << 10;

/// The family's optional exports, as the component exports them.
#[derive(Debug, Default)]
pub(crate) struct Exports {
    /// `follow-up.follow-up`.
    follow_up: Option<ComponentExportIndex>,
}

impl Exports {
    /// Find the family's exports in `component` (`crate::optional_export`).
    pub(crate) fn lookup(component: &Component) -> Result<Self, LoadError> {
        Ok(Self {
            follow_up: crate::optional_export(component, FOLLOW_UP_EXPORT, "follow-up")?,
        })
    }

    /// Whether the component exports `follow-up`.
    pub(crate) fn exported(&self) -> bool {
        self.follow_up.is_some()
    }
}

/// Drop from `descriptor` what a component built against `version` could
/// not have declared, as `source::descriptor` drops `web_sign_in`.
pub(crate) fn trim(version: Version, descriptor: &mut SourceDescriptor) {
    let _ = (version, descriptor);
}

/// The process's runtime for follow-ups: they outlive the call that left
/// them, and that call may have run on a runtime of its own that ends with
/// it (`crate::block_on`).
fn runtime() -> &'static tokio::runtime::Runtime {
    static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("knobas-follow-up")
            .enable_all()
            .build()
            .expect("the follow-up runtime builds")
    })
}

/// The source a call runs for, which its follow-ups run for too.
pub(crate) struct Origin {
    /// The adapter, without its sources' stores, so a follow-up waiting to
    /// run does not keep them alive past the adapter's last copy.
    adapter: WasmAdapter,
    instance: wit::Instance,
    policy: Arc<net::Policy>,
    pub(crate) kept: Arc<Kept>,
}

impl Origin {
    pub(crate) fn new(
        adapter: &WasmAdapter,
        instance: wit::Instance,
        policy: Arc<net::Policy>,
        kept: Arc<Kept>,
    ) -> Self {
        Self {
            adapter: adapter.detached(),
            instance,
            policy,
            kept,
        }
    }
}

/// What one call's store holds of this family: the notes left so far, and
/// how many the caps dropped, by reason.
#[derive(Default)]
pub(crate) struct Notes {
    /// The source the call runs for; none for a call that runs for no source.
    origin: Option<Arc<Origin>>,
    /// This call's depth: 0 for a source's call.
    depth: u32,
    /// The follow-ups the call's whole tree may still make.
    budget: Arc<AtomicU32>,
    left: Vec<String>,
    dropped: BTreeMap<String, u32>,
    /// The call reads or writes a protected value (#2668): it leaves no follow-up, whose
    /// log lines would not be dropped and whose note could carry the value.
    secret: bool,
}

impl Notes {
    /// A source's own call: depth 0, with the whole count to spend.
    pub(crate) fn call(origin: &Arc<Origin>) -> Self {
        Self {
            origin: Some(Arc::clone(origin)),
            depth: 0,
            budget: Arc::new(AtomicU32::new(MAX_COUNT)),
            ..Self::default()
        }
    }

    /// The call reads or writes a protected value: every note it leaves is
    /// dropped (ADR-0056, #2669).
    pub(crate) fn secret(&mut self) {
        self.secret = true;
    }

    /// A note left during this call: kept for after it, or dropped naming why.
    fn leave(&mut self, note: String) -> bool {
        let refusal = match &self.origin {
            _ if self.secret => {
                Some("a call that reads or writes a protected value leaves no follow-up".to_owned())
            }
            None => Some("the call runs for no source".to_owned()),
            Some(origin) if !origin.adapter.follows_up() => {
                Some("the component exports no follow-up".to_owned())
            }
            Some(_) if note.len() > MAX_NOTE_BYTES => Some(format!(
                "the note is longer than {} KiB",
                MAX_NOTE_BYTES >> 10
            )),
            Some(_) if self.depth >= MAX_DEPTH => {
                Some(format!("follow-ups go at most {MAX_DEPTH} deep"))
            }
            Some(_) => self
                .budget
                .try_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_sub(1))
                .is_err()
                .then(|| format!("one call leads to at most {MAX_COUNT} follow-ups")),
        };
        match refusal {
            None => {
                self.left.push(note);
                true
            }
            Some(why) => {
                *self.dropped.entry(why).or_default() += 1;
                false
            }
        }
    }

    /// Once the call is over: say what was dropped, and hand each note
    /// left to the follow-up runtime.
    pub(crate) fn dispatch(&mut self, source_id: &str) {
        for (why, count) in std::mem::take(&mut self.dropped) {
            tracing::warn!(
                source = source_id,
                "the external adapter left {count} note(s) the host dropped: {why}"
            );
        }
        let Some(origin) = &self.origin else {
            return;
        };
        for note in self.left.drain(..) {
            origin.kept.behind.spawn(run(
                Arc::clone(origin),
                note,
                self.depth + 1,
                Arc::clone(&self.budget),
            ));
        }
    }
}

/// A source's follow-ups that have not finished, which a rebuild aborts.
#[derive(Debug)]
pub(crate) struct Behind {
    running: Mutex<HashMap<u64, AbortHandle>>,
    next: AtomicU64,
    /// How many are running, for whoever waits on them to settle.
    count: tokio::sync::watch::Sender<usize>,
    /// Set by [`Behind::abort_all`]: nothing more is started.
    stopped: std::sync::atomic::AtomicBool,
}

impl Default for Behind {
    fn default() -> Self {
        Self {
            running: Mutex::default(),
            next: AtomicU64::new(0),
            count: tokio::sync::watch::Sender::new(0),
            stopped: std::sync::atomic::AtomicBool::new(false),
        }
    }
}

impl Behind {
    fn running(&self) -> std::sync::MutexGuard<'_, HashMap<u64, AbortHandle>> {
        self.running
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Run `work` on the follow-up runtime, unless the source was rebuilt.
    fn spawn(self: &Arc<Self>, work: impl Future<Output = ()> + Send + 'static) {
        let mut running = self.running();
        if self.stopped.load(Ordering::Acquire) {
            return;
        }
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let behind = Arc::downgrade(self);
        let handle = runtime().spawn(async move {
            work.await;
            if let Some(behind) = behind.upgrade() {
                let mut running = behind.running();
                running.remove(&id);
                behind.count.send_replace(running.len());
            }
        });
        running.insert(id, handle.abort_handle());
        self.count.send_replace(running.len());
    }

    /// Abort every follow-up running, and start none after.
    pub(crate) fn abort_all(&self) {
        let mut running = self.running();
        self.stopped.store(true, Ordering::Release);
        for (_, handle) in running.drain() {
            handle.abort();
        }
        self.count.send_replace(0);
    }

    /// Until no follow-up is running: what `WasmAdapter::follow_ups_settled`
    /// waits on.
    #[cfg(feature = "test-util")]
    pub(crate) async fn settled(&self) {
        let mut count = self.count.subscribe();
        let _ = count.wait_for(|n| *n == 0).await;
    }
}

/// One follow-up: `follow-up.follow-up` of a fresh instance with `note`,
/// at `depth`, sharing `budget` with the call that led to it.
async fn run(origin: Arc<Origin>, note: String, depth: u32, budget: Arc<AtomicU32>) {
    let adapter = &origin.adapter;
    let Some(index) = adapter.inner.families.follow_up.follow_up else {
        return;
    };
    let id = origin.instance.id.clone();
    let answer = knobas_http::behind(limits::bounded(adapter, async {
        let mut store = new_store(
            adapter,
            &origin.instance.id,
            crate::source::SinkSlot::none(),
            Arc::clone(&origin.policy),
        );
        store.data_mut().kept = Some(Arc::clone(&origin.kept));
        store.data_mut().notes = Notes {
            origin: Some(Arc::clone(&origin)),
            depth,
            budget,
            ..Notes::default()
        };
        let instance = adapter
            .inner
            .pre
            .instance_pre()
            .instantiate_async(&mut store)
            .await
            .map_err(|e| crate::source::failed(adapter, &e))?;
        type Answer = (Result<(), wit::SourceError>,);
        let func = instance
            .get_typed_func::<(wit::Instance, String), Answer>(&mut store, index)
            .map_err(|e| crate::source::failed(adapter, &e))?;
        let (answer,) = func
            .call_async(&mut store, (origin.instance.clone(), note))
            .await
            .map_err(|e| crate::source::failed(adapter, &e))?;
        answer.map_err(convert::error_from(origin.policy.needles()))
    }))
    .await;
    if let Err(error) = answer {
        tracing::warn!(
            source = id.as_str(),
            "the external adapter's follow-up failed: {error}"
        );
    }
}

impl follow_up_notes::Host for HostState {
    async fn leave(&mut self, note: String) -> bool {
        self.notes.leave(note)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use crate::family::memory::Slots;

    /// A hang guard: generous, and named for the step it guards.
    const PATIENCE: Duration = Duration::from_secs(20);

    /// A follow-up already running when the source is rebuilt is aborted, not
    /// left to finish (#2666): one held on a request then would find its
    /// store retired, fail its `set`, and log that it failed. Building the
    /// source again with another fingerprint (another credential or config)
    /// retires the old store, whose follow-ups stop at once, and the retired
    /// store starts none after.
    #[tokio::test]
    async fn a_running_follow_up_is_aborted_when_the_source_is_rebuilt() {
        let slots = Slots::default();
        let old = slots.kept("behind-aborted", [1; 32], 1024);
        // Held for good: only an abort ends this follow-up.
        let (_held, answer) = tokio::sync::oneshot::channel::<()>();
        let (tell, mut ended) = tokio::sync::mpsc::unbounded_channel::<()>();
        old.behind.spawn(async move {
            let _ = answer.await;
            let _ = tell.send(());
        });
        assert_eq!(*old.behind.count.borrow(), 1, "the follow-up runs");

        let _rebuilt = slots.kept("behind-aborted", [2; 32], 1024);
        assert!(old.retired(), "the rebuild retired the old store");
        assert_eq!(*old.behind.count.borrow(), 0, "and aborted what it ran");
        let heard = tokio::time::timeout(PATIENCE, ended.recv())
            .await
            .expect("the follow-up outlived the rebuild: it was not aborted");
        assert!(heard.is_none(), "it was aborted, not finished");

        let (tell, mut ran) = tokio::sync::mpsc::unbounded_channel::<()>();
        old.behind.spawn(async move {
            let _ = tell.send(());
        });
        assert_eq!(
            *old.behind.count.borrow(),
            0,
            "a retired store starts no follow-up"
        );
        assert!(
            tokio::time::timeout(PATIENCE, ran.recv())
                .await
                .expect("the refused follow-up's sender is dropped at once")
                .is_none(),
            "a follow-up started on a retired store ran"
        );
    }
}
