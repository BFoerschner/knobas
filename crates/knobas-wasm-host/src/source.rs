//! [`WasmSource`]: the `Source` trait, forwarded across the WIT boundary.

use knobas_source::docs::{
    DocBlock, DocContent, EditRefused, EmbedContent, Inline, PAGE_KIND, SectionEdit, SectionRefusal,
};
use knobas_source::view::{Standing, WithStanding};
use knobas_source::{
    Capability, ConnectionInfo, Cursor, RefreshAnswer, Sink, Source, SourceDescriptor, SourceError,
    SyncItem, UnderAnswer, WriteOp, WriteReceipt, pipeline, run, view,
};
use std::sync::Arc;
use tokio::sync::{mpsc, oneshot};
use wasmtime::Store;
use wasmtime::component::{
    ComponentExportIndex, ComponentNamedList, Lift, Lower, ResourceAny, TypedFunc,
};

use crate::bindings::knobas::adapter::{download_sink, log, sink};
use crate::family::byte_reads::ByteSlot;
use crate::family::follow_up::Origin;
use crate::{HostState, WasmAdapter, bindings, convert, limits, net, new_store, wit};

/// How many walk readings the sync's channel holds beside its one item.
const READINGS_IN_FLIGHT: usize = 16;

/// What the component hands the engine's sink during a sync, in order.
enum Emit {
    /// One item, with the channel the sink's answer goes back on.
    Item(SyncItem, oneshot::Sender<Result<(), SourceError>>),
    /// A walk reading (1.3.0, #1380), which has no answer.
    Walked {
        done: u64,
        of: Option<u64>,
        unit: String,
    },
    /// An entry's one-time-code key (1.8.0, #2669), which has no answer.
    OtpKey(String, knobas_source::passwords::OtpKey),
    /// A kind the run walked whole (1.8.0, #2653), which has no answer.
    WalkedWhole(String),
    /// What the source left out, and why (1.8.0, #2653), which has no
    /// answer.
    LeftOut(String),
    /// Why the component can't go on from its cursor (1.22.0, #3145), which
    /// has no answer.
    PositionRefused(String),
}

/// The sink a call's store holds: a channel to the engine's sink while a
/// sync runs, and none for every other call.
pub(crate) struct SinkSlot {
    items: Option<mpsc::Sender<Emit>>,
    /// The first item the sink refused, or the first item that did not
    /// decode. Once set the sync has failed, whatever the component answers:
    /// a component that swallowed it would otherwise hand back a cursor past
    /// items the engine never stored.
    failure: Option<SourceError>,
}

impl SinkSlot {
    pub(crate) fn none() -> Self {
        Self {
            items: None,
            failure: None,
        }
    }

    fn fail(&mut self, error: SourceError) -> wit::SourceError {
        let answer = convert::to_wit_error(&error);
        self.failure.get_or_insert(error);
        answer
    }
}

/// One piece of a download on its way from the component to the engine's
/// download sink, with the channel the sink's answer goes back on.
enum Piece {
    Start(String),
    Bytes(Vec<u8>),
}

type Chunk = (Piece, oneshot::Sender<Result<(), SourceError>>);

/// The download sink a call's store holds: a channel to the engine's sink
/// while a download runs, and none for every other call.
pub(crate) struct DownloadSlot {
    chunks: Option<mpsc::Sender<Chunk>>,
    started: bool,
    /// The first piece the sink refused, or the first out of order. Once
    /// set the download has failed, whatever the component answers.
    failure: Option<SourceError>,
}

impl DownloadSlot {
    pub(crate) fn none() -> Self {
        Self {
            chunks: None,
            started: false,
            failure: None,
        }
    }

    /// The slot of a download whose pieces go to `chunks`.
    fn to(chunks: mpsc::Sender<Chunk>) -> Self {
        Self {
            chunks: Some(chunks),
            ..Self::none()
        }
    }

    fn fail(&mut self, error: SourceError) -> wit::SourceError {
        let answer = convert::to_wit_error(&error);
        self.failure.get_or_insert(error);
        answer
    }

    /// Hand `piece` to the engine's sink and wait for its answer.
    async fn send(&mut self, piece: Piece) -> Result<(), wit::SourceError> {
        if let Some(failure) = &self.failure {
            return Err(convert::to_wit_error(failure));
        }
        let Some(chunks) = self.chunks.clone() else {
            return Err(convert::to_wit_error(&SourceError::protocol(
                "download-sink was called outside a download",
            )));
        };
        let out_of_order = match (&piece, self.started) {
            (Piece::Start(_), true) => Some("download-sink.start was called twice"),
            (Piece::Bytes(_), false) => Some("download-sink.write was called before start"),
            _ => None,
        };
        if let Some(why) = out_of_order {
            return Err(self.fail(SourceError::protocol(why)));
        }
        self.started = true;
        let (answer, answered) = oneshot::channel();
        let gone = || SourceError::protocol("the download's sink is gone");
        if chunks.send((piece, answer)).await.is_err() {
            return Err(self.fail(gone()));
        }
        match answered.await {
            Ok(Ok(())) => Ok(()),
            Ok(Err(error)) => Err(self.fail(error)),
            Err(_) => Err(self.fail(gone())),
        }
    }
}

/// A wait on the engine's download sink is a wait on knobas, which the
/// call's deadline does not count (#2656).
impl download_sink::Host for HostState {
    async fn start(&mut self, file_name: String) -> Result<(), wit::SourceError> {
        let _waiting = limits::waiting();
        self.download.send(Piece::Start(file_name)).await
    }

    async fn write(&mut self, bytes: Vec<u8>) -> Result<(), wit::SourceError> {
        let _waiting = limits::waiting();
        self.download.send(Piece::Bytes(bytes)).await
    }
}

impl wit::Host for HostState {}

/// A wait on the engine's sink is a wait on knobas, which the call's
/// deadline does not count (#2656).
impl sink::Host for HostState {
    async fn item(&mut self, item: wit::SyncItem) -> Result<(), wit::SourceError> {
        let _waiting = limits::waiting();
        if let Some(failure) = &self.sink.failure {
            return Err(convert::to_wit_error(failure));
        }
        let Some(items) = self.sink.items.clone() else {
            return Err(convert::to_wit_error(&SourceError::protocol(
                "sink.item was called outside a sync",
            )));
        };
        let item = match convert::sync_item(item) {
            Ok(item) => item,
            Err(error) => return Err(self.sink.fail(error)),
        };
        let (answer, answered) = oneshot::channel();
        let gone = || SourceError::Sink("the sync's sink is gone".into());
        if items.send(Emit::Item(item, answer)).await.is_err() {
            return Err(self.sink.fail(gone()));
        }
        match answered.await {
            Ok(Ok(())) => Ok(()),
            Ok(Err(error)) => Err(self.sink.fail(error)),
            Err(_) => Err(self.sink.fail(gone())),
        }
    }

    /// Handed on in order with the items. Ignored outside a sync and once
    /// the sync has failed: a reading cannot fail a sync, and one after a
    /// refusal describes a run that is over.
    async fn walked(&mut self, done: u64, of: Option<u64>, unit: String) {
        if self.sink.failure.is_some() {
            return;
        }
        if let Some(items) = &self.sink.items {
            let _waiting = limits::waiting();
            let _ = items.send(Emit::Walked { done, of, unit }).await;
        }
    }

    /// Handed on in order with the items, its text cleared once decoded
    /// (ADR-0056). Ignored outside a sync and once the sync has failed, as a
    /// reading is; the sync's pump drops one the source may not hand.
    async fn otp_key(&mut self, entity: String, key: String) {
        let key = crate::family::passwords::otp_key(&self.source_id, key);
        if self.sink.failure.is_some() {
            return;
        }
        if let (Some(items), Some(key)) = (&self.sink.items, key) {
            let _waiting = limits::waiting();
            let _ = items.send(Emit::OtpKey(entity, key)).await;
        }
    }

    /// Handed on in order with the items, as a reading is. The engine alone
    /// decides what it licenses (`Sink::walked_whole`): nothing for a kind
    /// not declared exhaustive, that the run handed nothing of, or of a run
    /// that fails.
    async fn walked_whole(&mut self, kind: String) {
        self.note(Emit::WalkedWhole(kind)).await;
    }

    /// Handed on in order with the items, as a reading is. The line reaches
    /// the source's row, so the sync's pump takes the source's secret out
    /// of it first, as it does from an error's text (#2664).
    async fn left_out(&mut self, why: String) {
        self.note(Emit::LeftOut(why)).await;
    }

    /// Handed on in order with the items, as a reading is. The engine alone
    /// decides what follows from it (`Sink::position_refused`, #3145). The
    /// line may reach the source's row, so the pump redacts it as it does a
    /// `left_out` line.
    async fn position_refused(&mut self, why: String) {
        self.note(Emit::PositionRefused(why)).await;
    }
}

impl HostState {
    /// Hand `note` on to the sync's pump: ignored outside a sync and once
    /// the sync has failed, since a note cannot fail a sync, and one after
    /// a refusal describes a run that is over.
    async fn note(&mut self, note: Emit) {
        if self.sink.failure.is_some() {
            return;
        }
        if let Some(items) = &self.sink.items {
            let _waiting = limits::waiting();
            let _ = items.send(note).await;
        }
    }
}

/// Each line cut and the call's lines paced ([`limits::LogBudget`]): the
/// deadline bounds how long a component runs, not how much it writes to
/// the reader's log file (#1641).
impl log::Host for HostState {
    async fn log(&mut self, level: log::Level, message: String) {
        if self.quiet {
            let mut message = message;
            zeroize::Zeroize::zeroize(&mut message);
            self.quieted += 1;
            return;
        }
        if !self.log.admit(std::time::Instant::now()) {
            return;
        }
        self.report_dropped_log_lines();
        // Never the secret, which a component handed it (#2664) could log.
        let message = self.hooks.policy().needles().redact_text(&message);
        let message = limits::log_line(&message);
        let source = self.source_id.as_str();
        match level {
            log::Level::Trace => tracing::trace!(source, "{message}"),
            log::Level::Debug => tracing::debug!(source, "{message}"),
            log::Level::Info => tracing::info!(source, "{message}"),
            log::Level::Warn => tracing::warn!(source, "{message}"),
            log::Level::Error => tracing::error!(source, "{message}"),
        }
    }
}

/// A trap, or a failure to instantiate: the component failed the call, or
/// passed its memory cap.
pub(crate) fn failed(adapter: &WasmAdapter, error: &wasmtime::Error) -> SourceError {
    if let Some(limit) = limits::exceeded(error) {
        return limit.into_error(adapter.kind());
    }
    SourceError::protocol(format!(
        "the external adapter {:?} failed: {error:#}",
        adapter.kind()
    ))
}

/// A fresh store, the component instantiated in it, and its `adapter`
/// constructed from `instance`. `origin` is the source the call runs for
/// (#2665, #2666), none for a call that runs for no source.
async fn open(
    adapter: &WasmAdapter,
    instance: &wit::Instance,
    sink: SinkSlot,
    policy: Arc<net::Policy>,
    origin: Option<&Arc<Origin>>,
) -> Result<(Store<HostState>, bindings::Hosted, ResourceAny), SourceError> {
    let mut store = new_store(adapter, &instance.id, sink, policy);
    if let Some(origin) = origin {
        store.data_mut().runs_for(origin);
    }
    let bindings = adapter
        .inner
        .pre
        .instantiate_async(&mut store)
        .await
        .map_err(|e| failed(adapter, &e))?;
    let resource = bindings
        .knobas_adapter_source()
        .adapter()
        .call_constructor(&mut store, instance)
        .await
        .map_err(|e| failed(adapter, &e))?;
    Ok((store, bindings, resource))
}

/// One call that needs no sink: open a store, call `$method` with `$args`,
/// and hand back what it answered as a `Result<_, SourceError>`, all of it
/// within the adapter's deadline.
macro_rules! call {
    ($self:expr, $method:ident $(, $arg:expr)*) => {
        limits::bounded(&$self.adapter, async {
            let (mut store, bindings, resource) = open(
                &$self.adapter,
                &$self.instance,
                SinkSlot::none(),
                Arc::clone(&$self.policy),
                Some(&$self.origin),
            )
            .await?;
            bindings
                .knobas_adapter_source()
                .adapter()
                .$method(&mut store, resource $(, $arg)*)
                .await
                .map_err(|e| failed(&$self.adapter, &e))?
                .map_err(convert::error_from($self.policy.needles()))
        })
        .await
    };
}

/// A typed function's one-element result tuple, taken apart.
pub(crate) trait OneResult {
    type Ok;
    fn one(self) -> Self::Ok;
}

impl<T> OneResult for (T,) {
    type Ok = T;
    fn one(self) -> T {
        self.0
    }
}

/// `downloads.download`'s parameters and results, as the host calls it.
type DownloadParams<'a> = (&'a wit::Instance, &'a str, &'a str);
type DownloadResults = (Result<bool, wit::SourceError>,);

/// The optional function `name` at `index` (looked up at load by
/// `optional_export`) of a fresh instance of the component in `store`, typed
/// as the host calls it: `downloads.download` (1.1.0) and `refresh.refresh`
/// (1.4.0).
async fn optional_func<P, R>(
    adapter: &WasmAdapter,
    store: &mut Store<HostState>,
    index: Option<&ComponentExportIndex>,
    name: &str,
) -> Result<TypedFunc<P, R>, SourceError>
where
    P: ComponentNamedList + Lower,
    R: ComponentNamedList + Lift,
{
    let index =
        index.ok_or_else(|| SourceError::protocol(format!("the component exports no {name}")))?;
    let instance = adapter
        .inner
        .pre
        .instance_pre()
        .instantiate_async(&mut *store)
        .await
        .map_err(|e| failed(adapter, &e))?;
    instance
        .get_typed_func(&mut *store, index)
        .map_err(|e| failed(adapter, &e))
}

/// `downloads.download` of a fresh instance of the component in `store`.
async fn download_func<'a>(
    adapter: &WasmAdapter,
    store: &mut Store<HostState>,
) -> Result<TypedFunc<DownloadParams<'a>, DownloadResults>, SourceError> {
    optional_func(adapter, store, adapter.inner.download.as_ref(), "download").await
}

/// `refresh.refresh-answer` (1.4.0, #2101), as the host lifts it: the
/// `refresh` interface is not in the statically bound world `hosted`, so its
/// one type is written out here, case for case. Also what
/// `payload-refresh.refresh-with-payload` answers (1.10.0, #2778).
#[derive(wasmtime::component::ComponentType, wasmtime::component::Lift, Debug)]
#[component(variant)]
pub(crate) enum WitRefreshAnswer {
    #[component(name = "item")]
    Item(wit::SyncItem),
    #[component(name = "gone")]
    Gone,
    #[component(name = "not-offered")]
    NotOffered,
}

/// `refresh.refresh`'s parameters and results, as the host calls it.
type RefreshParams<'a> = (&'a wit::Instance, &'a str);
type RefreshResults = (Result<WitRefreshAnswer, wit::SourceError>,);

/// `refresh.refresh` of a fresh instance of the component in `store`.
async fn refresh_func<'a>(
    adapter: &WasmAdapter,
    store: &mut Store<HostState>,
) -> Result<TypedFunc<RefreshParams<'a>, RefreshResults>, SourceError> {
    optional_func(adapter, store, adapter.inner.refresh.as_ref(), "refresh").await
}

/// `docs.project`'s parameters and results, as the host calls it (1.5.0,
/// #2442).
type ProjectParams<'a> = (&'a str, &'a str);
type ProjectResults = (Option<String>,);

/// `docs.project` of a fresh instance of the component in `store`.
async fn project_func<'a>(
    adapter: &WasmAdapter,
    store: &mut Store<HostState>,
) -> Result<TypedFunc<ProjectParams<'a>, ProjectResults>, SourceError> {
    optional_func(adapter, store, adapter.inner.project.as_ref(), "project").await
}

/// At load: the `project` a component exports has the type 1.5.0 gives it.
pub(crate) async fn check_project(adapter: &WasmAdapter) -> Result<(), String> {
    let mut store = probe_store(adapter);
    limits::bounded(adapter, async {
        project_func(adapter, &mut store).await.map(drop)
    })
    .await
    .map_err(|e| format!("its docs projection does not have the type knobas hosts: {e}"))
}

/// The docs projection of one record (1.5.0, #2442, ADR-0040), or `None`
/// for a kind the component draws no page for and for every failure, which
/// is logged.
///
/// The store's policy allows no host, so a request the component sends is
/// refused before a socket opens: a projection reads the payload it is
/// handed and nothing else. The adapter's memory cap holds it as it holds
/// every call, and its deadline does up to [`limits::PROJECTION_DEADLINE`],
/// so a page open never waits on a projection for longer.
pub(crate) async fn project(
    adapter: &WasmAdapter,
    kind: &str,
    payload: &serde_json::Value,
) -> Option<DocContent> {
    let payload = convert::to_json(payload);
    let text: Option<String> = docs_call(
        adapter,
        adapter.inner.project.as_ref(),
        "project",
        (kind, payload.as_str()),
        &format!("the docs projection of a {kind}"),
        "it draws as the source's failure",
    )
    .await?;
    let text = text?;
    match serde_json::from_str::<DocContent>(&text) {
        Ok(mut content) => {
            settle(&mut content);
            Some(content)
        }
        Err(error) => {
            tracing::warn!(
                adapter = adapter.kind(),
                "the docs projection of a {kind} answered what is not docs content, so it draws \
                 as the source's failure: {error}"
            );
            None
        }
    }
}

/// The store a docs call runs in (#2442, #2443): its policy allows no host,
/// so a request the component sends is refused before a socket opens.
pub(crate) fn docs_store(adapter: &WasmAdapter) -> Store<HostState> {
    new_store(
        adapter,
        adapter.kind(),
        SinkSlot::none(),
        Arc::new(net::Policy::none(adapter.kind())),
    )
}

/// A docs call's deadline: the adapter's, held to at most
/// [`limits::PROJECTION_DEADLINE`].
pub(crate) fn docs_deadline(adapter: &WasmAdapter) -> std::time::Duration {
    adapter.limits().deadline.min(limits::PROJECTION_DEADLINE)
}

/// Maximum idle warm WASM instances kept per compiled adapter for pure
/// drawing calls (`docs_call`: `page_draw`, `rail_draw`, `project`, etc.).
const PURE_POOL_MAX_IDLE: usize = 4;
/// Maximum calls a single warm instance serves before being replaced.
const PURE_POOL_MAX_USES: u32 = 64;
/// Maximum linear memory + table bytes a warm instance may retain in the pool.
const PURE_POOL_MAX_BYTES: usize = 64 * 1024 * 1024;

/// Borrow a warm pure-draw instance matching `adapter`'s memory cap and
/// permissions, or instantiate a fresh one.
async fn take_warm_pure(adapter: &WasmAdapter) -> Result<crate::WarmPure, SourceError> {
    let pooled = {
        let mut pool = adapter
            .inner
            .pure_pool
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        pool.iter()
            .position(|entry| {
                entry.memory_mib == adapter.limits.memory_mib
                    && *entry.permissions == *adapter.permissions
            })
            .map(|idx| pool.swap_remove(idx))
    };
    if let Some(mut warm) = pooled {
        warm.store.data_mut().log = limits::LogBudget::new(std::time::Instant::now());
        warm.store.set_epoch_deadline(1);
        return Ok(warm);
    }
    let mut store = docs_store(adapter);
    let instance = adapter
        .inner
        .pre
        .instance_pre()
        .instantiate_async(&mut store)
        .await
        .map_err(|e| failed(adapter, &e))?;
    Ok(crate::WarmPure {
        store,
        instance,
        memory_mib: adapter.limits.memory_mib,
        permissions: Arc::clone(&adapter.permissions),
        uses: 0,
    })
}

/// Return a healthy warm pure-draw instance to `adapter`'s pool when within
/// use, memory, and pool-size bounds.
fn return_warm_pure(adapter: &WasmAdapter, mut warm: crate::WarmPure) {
    warm.uses += 1;
    if warm.uses >= PURE_POOL_MAX_USES
        || warm.store.data().memory.bytes_used() > PURE_POOL_MAX_BYTES
    {
        return;
    }
    let mut pool = adapter
        .inner
        .pure_pool
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if pool.len() < PURE_POOL_MAX_IDLE {
        pool.push(warm);
    }
}

/// One docs call (1.5.0): export `name` on a warm (or fresh) pure-draw
/// instance in a store that allows no host, called with `params` under the
/// docs deadline and the adapter's memory cap. `None` for every failure,
/// logged as `what` failed, so `so`. The tree's (#2676) and the mirror's
/// (#2677) drawing calls are made the same way.
pub(crate) async fn docs_call<P, T: 'static>(
    adapter: &WasmAdapter,
    index: Option<&ComponentExportIndex>,
    name: &str,
    params: P,
    what: &str,
    so: &str,
) -> Option<T>
where
    P: ComponentNamedList + Lower + Send + Sync,
    (T,): ComponentNamedList + Lift + Send + Sync,
{
    let answer = limits::bounded_by(adapter, docs_deadline(adapter), async {
        let index = index
            .ok_or_else(|| SourceError::protocol(format!("the component exports no {name}")))?;
        let mut warm = take_warm_pure(adapter).await?;
        let func = warm
            .instance
            .get_typed_func::<P, (T,)>(&mut warm.store, index)
            .map_err(|e| failed(adapter, &e))?;
        let (answer,) = func
            .call_async(&mut warm.store, params)
            .await
            .map_err(|e| failed(adapter, &e))?;
        func.post_return_async(&mut warm.store)
            .await
            .map_err(|e| failed(adapter, &e))?;
        warm.store.data_mut().report_dropped_log_lines();
        return_warm_pure(adapter, warm);
        Ok(answer)
    })
    .await;
    docs_answer(adapter, what, so, answer)
}

/// A docs call's answer, or `None` for a failure, logged as `what` failed
/// and `so` follows.
fn docs_answer<T>(
    adapter: &WasmAdapter,
    what: &str,
    so: &str,
    answer: Result<T, SourceError>,
) -> Option<T> {
    answer
        .inspect_err(|error| {
            tracing::warn!(adapter = adapter.kind(), "{what} failed, so {so}: {error}");
        })
        .ok()
}

/// `docs.edit-section`'s and `docs.body-from-text`'s types, as the host
/// calls them (1.5.0, #2443).
#[derive(wasmtime::component::ComponentType, wasmtime::component::Lift, Debug, Clone, Copy)]
#[component(enum)]
#[repr(u8)]
#[expect(dead_code, reason = "made by the lift from the component, never here")]
enum WitSectionRefusal {
    #[component(name = "table")]
    Table,
    #[component(name = "code")]
    Code,
    #[component(name = "macro")]
    Macro,
    #[component(name = "formatting")]
    Formatting,
}

#[derive(wasmtime::component::ComponentType, wasmtime::component::Lift, Debug)]
#[component(variant)]
enum WitEditRefused {
    #[component(name = "section")]
    Section(WitSectionRefusal),
    #[component(name = "missing")]
    Missing,
}

#[derive(wasmtime::component::ComponentType, wasmtime::component::Lift, Debug)]
#[component(record)]
struct WitSectionEdit {
    #[component(name = "body")]
    body: String,
    #[component(name = "base-version")]
    base_version: i64,
}

type EditParams<'a> = (&'a str, &'a str, u32, &'a str);
type EditResults = (Result<WitSectionEdit, WitEditRefused>,);
type BodyParams<'a> = (&'a str,);
type BodyResults = (String,);

async fn edit_section_func<'a>(
    adapter: &WasmAdapter,
    store: &mut Store<HostState>,
) -> Result<TypedFunc<EditParams<'a>, EditResults>, SourceError> {
    optional_func(
        adapter,
        store,
        adapter.inner.edit_section.as_ref(),
        "edit-section",
    )
    .await
}

async fn body_from_text_func<'a>(
    adapter: &WasmAdapter,
    store: &mut Store<HostState>,
) -> Result<TypedFunc<BodyParams<'a>, BodyResults>, SourceError> {
    optional_func(
        adapter,
        store,
        adapter.inner.body_from_text.as_ref(),
        "body-from-text",
    )
    .await
}

/// At load: the docs writes a component exports have the types 1.5.0 gives
/// them.
pub(crate) async fn check_doc_writes(adapter: &WasmAdapter) -> Result<(), String> {
    let mut store = probe_store(adapter);
    limits::bounded(adapter, async {
        edit_section_func(adapter, &mut store).await?;
        body_from_text_func(adapter, &mut store).await.map(drop)
    })
    .await
    .map_err(|e| format!("its docs writes do not have the types knobas hosts: {e}"))
}

/// The docs section edit of one record (1.5.0, #2443), or `None` for every
/// failure, which is logged. Called as [`project`] is: no host, the
/// projection's deadline, the adapter's memory cap.
pub(crate) async fn edit_section(
    adapter: &WasmAdapter,
    kind: &str,
    payload: &serde_json::Value,
    number: u32,
    text: &str,
) -> Option<Result<SectionEdit, EditRefused>> {
    let payload = convert::to_json(payload);
    let answer: Result<WitSectionEdit, WitEditRefused> = docs_call(
        adapter,
        adapter.inner.edit_section.as_ref(),
        "edit-section",
        (kind, payload.as_str(), number, text),
        &format!("the section edit of a {kind}"),
        "it is not made",
    )
    .await?;
    Some(
        answer
            .map(|edit| SectionEdit {
                body: edit.body,
                base_version: edit.base_version,
            })
            .map_err(|refused| match refused {
                WitEditRefused::Missing => EditRefused::Missing,
                WitEditRefused::Section(refusal) => EditRefused::Section(match refusal {
                    WitSectionRefusal::Table => SectionRefusal::Table,
                    WitSectionRefusal::Code => SectionRefusal::Code,
                    WitSectionRefusal::Macro => SectionRefusal::Macro,
                    WitSectionRefusal::Formatting => SectionRefusal::Formatting,
                }),
            }),
    )
}

/// A new page's body from the editor's text (1.5.0, #2443), or `None` for
/// a failure, which is logged. Called as [`project`] is.
pub(crate) async fn body_from_text(adapter: &WasmAdapter, text: &str) -> Option<String> {
    docs_call(
        adapter,
        adapter.inner.body_from_text.as_ref(),
        "body-from-text",
        (text,),
        "the body of a new page",
        "it is not made",
    )
    .await
}

/// What a component's docs content may not say, cleared: what knobas fills
/// when the page is read (an include's target, blocks and why it is
/// unfilled; a page link's and a ticket's mirrored entity, a ticket's title
/// and status; whether a mention is the reader), so a component cannot
/// point a link at an entity of its choosing or mark the reader mentioned;
/// and a URL embed of anything but an absolute `http(s)` URL, which is a
/// placeholder named as the embed is, as a built-in adapter draws one
/// ([`EmbedContent::url`]).
fn settle(content: &mut DocContent) {
    settle_blocks(&mut content.blocks);
    if let Some(excerpt) = &mut content.excerpt {
        settle_blocks(excerpt);
    }
    for comment in &mut content.comments {
        settle_blocks(&mut comment.blocks);
    }
}

/// [`settle`] over a block list, every nesting included. The match names
/// every block, so a new one is a decision here.
fn settle_blocks(blocks: &mut [DocBlock]) {
    for block in blocks {
        match block {
            DocBlock::Heading { text, .. } | DocBlock::Paragraph { text } => settle_inlines(text),
            DocBlock::List { items, .. } => {
                for item in items {
                    settle_blocks(&mut item.blocks);
                }
            }
            DocBlock::Table { rows } => {
                for cell in rows.iter_mut().flatten() {
                    settle_blocks(&mut cell.blocks);
                }
            }
            DocBlock::Panel { blocks, .. } | DocBlock::Collapsible { blocks, .. } => {
                settle_blocks(blocks);
            }
            DocBlock::Include {
                entity_id,
                blocks,
                unfilled,
                ..
            } => {
                *entity_id = None;
                blocks.clear();
                *unfilled = None;
            }
            DocBlock::Embed {
                name,
                content: EmbedContent::Url { url },
            } => match EmbedContent::url(url) {
                Some(framed) => {
                    *block = DocBlock::Embed {
                        name: std::mem::take(name),
                        content: framed,
                    };
                }
                None => *block = knobas_source::docs::html::placeholder(name),
            },
            DocBlock::Embed {
                content: EmbedContent::Html { .. },
                ..
            }
            | DocBlock::Code { .. }
            | DocBlock::Placeholder { .. } => {}
        }
    }
}

fn settle_inlines(inlines: &mut [Inline]) {
    for inline in inlines {
        match inline {
            Inline::PageLink { entity_id, .. } => *entity_id = None,
            Inline::Issue {
                entity_id,
                title,
                status,
                ..
            } => {
                *entity_id = None;
                *title = None;
                *status = None;
            }
            Inline::Mention { me, .. } => *me = false,
            Inline::Text { .. } | Inline::Link { .. } | Inline::Break => {}
        }
    }
}

/// A store for a check at load, before any source of the adapter exists.
fn probe_store(adapter: &WasmAdapter) -> Store<HostState> {
    new_store(
        adapter,
        crate::PROBE_ID,
        SinkSlot::none(),
        Arc::new(net::Policy::none(crate::PROBE_ID)),
    )
}

/// At load: the `refresh` a component exports has the type 1.4.0 gives it.
pub(crate) async fn check_refresh(adapter: &WasmAdapter) -> Result<(), String> {
    let mut store = probe_store(adapter);
    limits::bounded(adapter, async {
        refresh_func(adapter, &mut store).await.map(drop)
    })
    .await
    .map_err(|e| format!("its refresh does not have the type knobas hosts: {e}"))
}

/// At load: the `download` a component exports has the type 1.1.0 gives it.
pub(crate) async fn check_download(adapter: &WasmAdapter) -> Result<(), String> {
    let mut store = probe_store(adapter);
    limits::bounded(adapter, async {
        download_func(adapter, &mut store).await.map(drop)
    })
    .await
    .map_err(|e| format!("its download does not have the type knobas hosts: {e}"))
}

/// The component's descriptor for `instance`, decoded. A component that
/// exports no `refresh` (any built against 1.3.0 or earlier) declares no
/// [`Capability::Refresh`] whatever its JSON says: the app reads the
/// declaration to choose between *Refresh* and *Sync now*, and between a
/// refresh and the run alone after a landed write, and the host would answer
/// *not offered* to every refresh of it (#2101). One built against 1.6.0 or
/// earlier declares no `web_sign_in` and no `web_links` (ux30).
pub(crate) async fn descriptor(
    adapter: &WasmAdapter,
    instance: wit::Instance,
    policy: Arc<net::Policy>,
) -> Result<SourceDescriptor, SourceError> {
    limits::bounded(adapter, async {
        let (mut store, bindings, resource) =
            open(adapter, &instance, SinkSlot::none(), policy, None).await?;
        let text = bindings
            .knobas_adapter_source()
            .adapter()
            .call_descriptor(&mut store, resource)
            .await
            .map_err(|e| failed(adapter, &e))?;
        let mut descriptor: SourceDescriptor = convert::json(&text, "descriptor")?;
        if !adapter.refreshes() {
            descriptor
                .capabilities
                .retain(|c| *c != Capability::Refresh);
        }
        // A sign-in page is read from 1.7.0 on: an older component keeps
        // *Fill sign-in* alone, whatever its JSON says (ADR-0050).
        if !adapter.declares_web_sign_in() {
            descriptor.web_sign_in = None;
        }
        // So are its web links (ux30): an older component's site opens at
        // its base URL.
        if !adapter.declares_web_links() {
            descriptor.web_links = None;
        }
        // And each 1.8.0 family's keys, declared path and descriptor
        // constant from a component built before it.
        crate::family::trim(adapter.version(), &mut descriptor);
        // And the direct actions of a component that exports no
        // `direct-action` (1.15.0, #2874).
        crate::family::pages::trim_direct(&adapter.inner.families.pages, &mut descriptor);
        Ok(descriptor)
    })
    .await
}

/// The interface version a queued form *Save*'s values as read
/// ([`knobas_source::READ_FIELD`]) reach a component from (#2935): an
/// older one reads a source action's every field as the form's, so
/// [`WasmSource::write`] drops the key for it.
const READ_FIELD_FROM: crate::Version = crate::Version {
    major: 1,
    minor: 17,
    patch: 0,
};

/// A configured source of an external adapter.
pub struct WasmSource {
    adapter: WasmAdapter,
    instance: wit::Instance,
    descriptor: SourceDescriptor,
    /// What its calls may reach, and the credential the host attaches.
    policy: Arc<net::Policy>,
    /// What its calls run for (#2665, #2666): its kept memory, the same
    /// store as every other source built for its id with the same config,
    /// credential and permissions, and where its follow-ups run.
    origin: Arc<Origin>,
    /// Its descriptor's `tree_shape`, as the tree pass reads one (#2675).
    tree_shape: Option<knobas_source::tree::TreeShape>,
    /// Its descriptor's `held_shape`, as the held-sections pass reads one
    /// (#2679).
    held_shape: Option<knobas_source::held::HeldShape>,
}

impl WasmSource {
    pub(crate) fn new(
        adapter: WasmAdapter,
        instance: wit::Instance,
        descriptor: SourceDescriptor,
        policy: Arc<net::Policy>,
        origin: Arc<Origin>,
    ) -> Self {
        let tree_shape = descriptor
            .tree_shape
            .as_ref()
            .map(crate::interned::tree_shape);
        let held_shape = descriptor
            .held_shape
            .as_ref()
            .map(crate::interned::held_shape);
        Self {
            adapter,
            instance,
            descriptor,
            policy,
            origin,
            tree_shape,
            held_shape,
        }
    }

    /// A fresh store for one of its calls, with `sink`, its kept memory and
    /// its follow-ups.
    fn store(&self, sink: SinkSlot) -> Store<HostState> {
        let mut store = new_store(
            &self.adapter,
            &self.instance.id,
            sink,
            Arc::clone(&self.policy),
        );
        store.data_mut().runs_for(&self.origin);
        store
    }

    /// The adapter this source is an instance of.
    pub(crate) fn adapter(&self) -> &WasmAdapter {
        &self.adapter
    }

    /// The instance its calls are made for.
    pub(crate) fn instance(&self) -> &wit::Instance {
        &self.instance
    }

    /// Every spelling of the source's secret the host takes out of what the
    /// component hands it (#2664).
    pub(crate) fn needles(&self) -> &crate::redact::Needles {
        self.policy.needles()
    }

    /// Where its requests may go, and what the host attaches to them.
    pub(crate) fn policy(&self) -> &net::Policy {
        &self.policy
    }

    /// Its descriptor, as built.
    pub(crate) fn descriptor_ref(&self) -> &SourceDescriptor {
        &self.descriptor
    }

    /// The entity a code key was handed for, where the sink may have it
    /// (#2669): an entity of this source, which fills the passwords role
    /// under its permission. Any other key is dropped, saying only that.
    fn keyed(&self, entity: &str) -> Option<knobas_source::EntityRef> {
        let parsed = knobas_source::EntityRef::parse(entity)
            .ok()
            .filter(|e| e.namespace == self.instance.id);
        let fills = crate::family::passwords::fills_role(&self.adapter, &self.descriptor);
        if parsed.is_none() || !fills {
            tracing::warn!(
                source = self.instance.id.as_str(),
                "the external adapter handed a one-time-code key this source may not keep; it \
                 was dropped"
            );
            return None;
        }
        parsed
    }

    /// `item` as it crosses into the engine, the one way for an item of a
    /// run, a refresh and a walk under a parent (#2681): `None` for one the
    /// sink is not handed (a password entry or folder from an adapter
    /// without the permission, [`crate::family::passwords::passes`]), else
    /// [`Self::indexed`].
    pub(crate) async fn crossed(&self, item: SyncItem) -> Option<SyncItem> {
        if !crate::family::passwords::passes(&self.adapter, &item) {
            return None;
        }
        Some(self.indexed(item).await)
    }

    /// `item` as the mirror stores it (1.5.0, #2442, ADR-0040): a live
    /// `page` of a component that exports the docs projection gets the
    /// search text the host builds from its projection with the shared
    /// function, and the `body-text` the component sent is dropped. Its
    /// space is its declared `project_key`. A page the projection does not
    /// draw is found by its title alone. Every other item, and every item
    /// of a component built against 1.4.0 or earlier, is kept as sent.
    async fn indexed(&self, mut item: SyncItem) -> SyncItem {
        if item.kind != PAGE_KIND || item.deleted || !self.adapter.projects() {
            return item;
        }
        let space = self
            .descriptor
            .payload_paths
            .iter()
            .find(|paths| paths.kind == PAGE_KIND)
            .and_then(|paths| {
                knobas_spi_types::payload::resolve_string(&item.payload, &paths.project_key)
            })
            .unwrap_or_default();
        item.body_text = match project(&self.adapter, &item.kind, &item.payload).await {
            Some(content) => knobas_source::docs::search_text(&item.title, &space, &content),
            None => item.title.trim().to_owned(),
        };
        item
    }

    /// A refresh's answer as the trait says it: an item crosses as
    /// `sink.item`'s does ([`Self::crossed`]), and one that does not decode
    /// fails the read. One the sink would drop (a password entry from an
    /// adapter without the permission) is *not offered*: the run that
    /// follows drops it too. `refresh.refresh`'s and
    /// `payload-refresh.refresh-with-payload`'s (#2778).
    pub(crate) async fn refresh_answer(
        &self,
        answer: WitRefreshAnswer,
    ) -> Result<RefreshAnswer, SourceError> {
        Ok(match answer {
            WitRefreshAnswer::Item(item) => match self.crossed(convert::sync_item(item)?).await {
                Some(item) => RefreshAnswer::Item(item),
                None => RefreshAnswer::NotOffered,
            },
            WitRefreshAnswer::Gone => RefreshAnswer::Gone,
            WitRefreshAnswer::NotOffered => RefreshAnswer::NotOffered,
        })
    }

    /// One call of an optional export at `index` on a fresh instance of the
    /// component, within the adapter's deadline and memory cap and with its
    /// HTTP allowance: the reads of `tickets` (1.6.0) and of the 1.8.0
    /// families (the refused writes, the byte reads, the views with their
    /// standing and at a tip), typed `P` to `R`, `params` building the
    /// arguments from the instance record.
    pub(crate) async fn optional_read<P, R>(
        &self,
        index: ComponentExportIndex,
        params: impl FnOnce(wit::Instance) -> P,
    ) -> Result<R::Ok, SourceError>
    where
        P: ComponentNamedList + Lower + Send + Sync + 'static,
        R: ComponentNamedList + Lift + Send + Sync + OneResult + 'static,
        R::Ok: Send,
    {
        self.optional_call::<P, R>(index, params, ByteSlot::none())
            .await
            .map(|(answer, _)| answer)
    }

    /// [`Self::optional_read`] for a call that reads or writes a protected
    /// value (#2668, #2669, ADR-0065 *The two permissions*): every log line
    /// the component writes during the call is dropped, and none of its
    /// requests is sent again. `P` may borrow, so the caller keeps the
    /// arguments it zeroes after the call.
    pub(crate) async fn secret_read<P, R>(
        &self,
        index: ComponentExportIndex,
        params: impl FnOnce(wit::Instance) -> P,
    ) -> Result<R::Ok, SourceError>
    where
        P: ComponentNamedList + Lower + Send + Sync,
        R: ComponentNamedList + Lift + Send + Sync + OneResult + 'static,
        R::Ok: Send,
    {
        self.optional_call_in::<P, R, ()>(index, params, HostState::protected, |_| ())
            .await
            .map(|(answer, _)| answer)
    }

    /// [`Self::optional_read`] with `bytes` as the call's byte sink, handed
    /// back with what the component wrote into it: a byte read
    /// (`family::byte_reads::read_bytes`, #2672).
    pub(crate) async fn optional_call<P, R>(
        &self,
        index: ComponentExportIndex,
        params: impl FnOnce(wit::Instance) -> P,
        bytes: ByteSlot,
    ) -> Result<(R::Ok, ByteSlot), SourceError>
    where
        P: ComponentNamedList + Lower + Send + Sync + 'static,
        R: ComponentNamedList + Lift + Send + Sync + OneResult + 'static,
        R::Ok: Send,
    {
        self.optional_call_in::<P, R, _>(
            index,
            params,
            |state| state.bytes = bytes,
            |state| std::mem::replace(&mut state.bytes, ByteSlot::none()),
        )
        .await
    }

    /// [`Self::optional_call`] for a byte read of a protected value, an
    /// entry's attachment (#2673): the byte slot as there, the store as
    /// [`Self::secret_read`]'s ([`HostState::protected`]).
    pub(crate) async fn secret_bytes<P, R>(
        &self,
        index: ComponentExportIndex,
        params: impl FnOnce(wit::Instance) -> P,
        bytes: ByteSlot,
    ) -> Result<(R::Ok, ByteSlot), SourceError>
    where
        P: ComponentNamedList + Lower + Send + Sync + 'static,
        R: ComponentNamedList + Lift + Send + Sync + OneResult + 'static,
        R::Ok: Send,
    {
        self.optional_call_in::<P, R, _>(
            index,
            params,
            |state| {
                state.protected();
                state.bytes = bytes;
            },
            |state| std::mem::replace(&mut state.bytes, ByteSlot::none()),
        )
        .await
    }

    /// [`Self::optional_read`] in a store `prepare` sets up before the call,
    /// handed back with what `finish` takes from it after: a byte read's
    /// sink, a tree read's held trees and request count (#2675), a secret
    /// call's quiet log and single sends (#2668). `P` may borrow.
    pub(crate) async fn optional_call_in<P, R, T>(
        &self,
        index: ComponentExportIndex,
        params: impl FnOnce(wit::Instance) -> P,
        prepare: impl FnOnce(&mut HostState),
        finish: impl FnOnce(&mut HostState) -> T,
    ) -> Result<(R::Ok, T), SourceError>
    where
        P: ComponentNamedList + Lower + Send + Sync,
        R: ComponentNamedList + Lift + Send + Sync + OneResult + 'static,
        R::Ok: Send,
    {
        let params = params(self.instance.clone());
        limits::bounded(&self.adapter, async {
            let mut store = self.store(SinkSlot::none());
            prepare(store.data_mut());
            let instance = self
                .adapter
                .inner
                .pre
                .instance_pre()
                .instantiate_async(&mut store)
                .await
                .map_err(|e| failed(&self.adapter, &e))?;
            let func = instance
                .get_typed_func::<P, R>(&mut store, index)
                .map_err(|e| failed(&self.adapter, &e))?;
            let answer = func
                .call_async(&mut store, params)
                .await
                .map_err(|e| failed(&self.adapter, &e))?;
            let taken = finish(store.data_mut());
            Ok((answer.one(), taken))
        })
        .await
    }

    /// An answer of `tickets` or of a 1.8.0 family's read (the refused
    /// writes, the byte reads, the views, the tree read) decoded as the SPI
    /// type `what` names, a failure to decode naming the adapter (ADR-0054).
    pub(crate) fn decode_named<T: serde::de::DeserializeOwned>(
        &self,
        answer: Option<String>,
        what: &str,
    ) -> Result<Option<T>, SourceError> {
        Self::decode(answer, what).map_err(|error| {
            SourceError::protocol(format!("{} adapter: {error}", self.adapter.kind()))
        })
    }

    /// The JSON answer of a read, decoded as the SPI type `what` names.
    fn decode<T: serde::de::DeserializeOwned>(
        answer: Option<String>,
        what: &str,
    ) -> Result<Option<T>, SourceError> {
        answer.map(|text| convert::json(&text, what)).transpose()
    }

    /// A run's walk: `walk`'s guest call, with `sink` the engine's, each item
    /// handed on as the component pushes it.
    async fn walk(&self, walk: Walk, sink: &mut (dyn Sink + Send)) -> Result<Cursor, SourceError> {
        // The component waits on each item until the sink has answered it, so
        // a refused item stops the sync where it stood; one item is in flight
        // at a time. The channel holds walk readings beside it (#1380), so a
        // reading does not make the next item wait for the pump: every wait
        // hands the thread to whatever else runs on it, a neighbour's
        // component included, and with a channel of one a 1.3.0 sync took
        // twice the waits a 1.2.0 one did.
        let (items, mut received) = mpsc::channel::<Emit>(READINGS_IN_FLIGHT + 1);
        let run = async {
            let slot = SinkSlot {
                items: Some(items),
                failure: None,
            };
            let (answer, mut store) = match walk {
                Walk::From(cursor) => {
                    let (mut store, bindings, resource) = open(
                        &self.adapter,
                        &self.instance,
                        slot,
                        Arc::clone(&self.policy),
                        Some(&self.origin),
                    )
                    .await?;
                    let answer = bindings
                        .knobas_adapter_source()
                        .adapter()
                        .call_sync(&mut store, resource, cursor.as_ref())
                        .await
                        .map_err(|e| failed(&self.adapter, &e))?;
                    (answer, store)
                }
                Walk::Anew(index, discarded) => {
                    let mut store = self.store(slot);
                    let instance = self
                        .adapter
                        .inner
                        .pre
                        .instance_pre()
                        .instantiate_async(&mut store)
                        .await
                        .map_err(|e| failed(&self.adapter, &e))?;
                    type Answer = (Result<Cursor, wit::SourceError>,);
                    let func = instance
                        .get_typed_func::<(wit::Instance, &str), Answer>(&mut store, index)
                        .map_err(|e| failed(&self.adapter, &e))?;
                    let (answer,) = func
                        .call_async(&mut store, (self.instance.clone(), discarded.as_str()))
                        .await
                        .map_err(|e| failed(&self.adapter, &e))?;
                    (answer, store)
                }
            };
            let failure = store.data_mut().sink.failure.take();
            // Dropping the store closes the channel, which ends the pump.
            drop(store);
            match failure {
                Some(failure) => Err(failure),
                None => answer.map_err(convert::error_from(self.policy.needles())),
            }
        };
        let pump = async {
            while let Some(emit) = received.recv().await {
                match emit {
                    Emit::Item(item, answer) => {
                        let Some(item) = self.crossed(item).await else {
                            let _ = answer.send(Ok(()));
                            continue;
                        };
                        let _ = answer.send(sink.item(item).await);
                    }
                    Emit::Walked { done, of, unit } => sink.walked(done, of, &unit).await,
                    Emit::OtpKey(entity, key) => {
                        if let Some(entity) = self.keyed(&entity) {
                            sink.otp_key(&entity, key).await;
                        }
                    }
                    Emit::WalkedWhole(kind) => sink.walked_whole(&kind).await,
                    Emit::LeftOut(why) => {
                        sink.left_out(&self.needles().redact_text(&why)).await;
                    }
                    Emit::PositionRefused(why) => {
                        sink.position_refused(&self.needles().redact_text(&why))
                            .await;
                    }
                }
            }
        };
        // The deadline holds the whole sync, the pump with it: a pump that
        // outlived it would hand the engine items of a call that was
        // stopped. It counts the component's own time, not its waits on the
        // sink (#2656).
        limits::bounded(&self.adapter, async {
            let (result, ()) = tokio::join!(run, pump);
            result
        })
        .await
    }
}

/// Which guest call a run's walk is ([`WasmSource::walk`]).
enum Walk {
    /// `source.sync` from the cursor, `None` for a full sync.
    From(Option<Cursor>),
    /// `backfill.sync-anew`, handed the position a backfill discards
    /// (1.12.0, #2821).
    Anew(ComponentExportIndex, Cursor),
}

#[async_trait::async_trait]
impl Source for WasmSource {
    fn descriptor(&self) -> SourceDescriptor {
        self.descriptor.clone()
    }

    async fn test_connection(&self) -> Result<ConnectionInfo, SourceError> {
        convert::connection_info(call!(self, call_test_connection)?)
    }

    async fn sync(
        &self,
        cursor: Option<Cursor>,
        sink: &mut (dyn Sink + Send),
    ) -> Result<Cursor, SourceError> {
        self.walk(Walk::From(cursor), sink).await
    }

    /// `backfill.sync-anew` where the component exports it (1.12.0, #2821),
    /// handed the position the backfill discards, a walk as `sync`'s is:
    /// the same sink, deadline and fault classification. Otherwise `sync`
    /// with no cursor, as the trait's default asks: a component built
    /// against 1.11.0 or earlier never sees the position.
    async fn sync_anew(
        &self,
        discarded: Cursor,
        sink: &mut (dyn Sink + Send),
    ) -> Result<Cursor, SourceError> {
        match self.adapter.inner.families.payloads.sync_anew() {
            Some(index) => self.walk(Walk::Anew(index, discarded), sink).await,
            None => self.sync(None, sink).await,
        }
    }

    /// Battery clause 5, held by the host (#1950): an installed guest is not
    /// run against the battery, so the host refuses an op its descriptor does
    /// not declare, by name, and the call never crosses into the guest.
    ///
    /// A queued form *Save*'s values as read ([`knobas_source::READ_FIELD`],
    /// 1.17.0, #2935) are dropped for a component built against an earlier
    /// minor, which reads a source action's every field as the form's. Their
    /// labels ([`knobas_source::LABELS_FIELD`], #2967) are dropped for every
    /// component: they are for the write queue's panel, and no adapter has a
    /// use for them.
    async fn write(&self, mut op: WriteOp) -> Result<WriteReceipt, SourceError> {
        self.descriptor.declares(&op)?;
        if let WriteOp::SourceAction { fields, .. } = &mut op {
            fields.remove(knobas_source::LABELS_FIELD);
            if self.adapter.version().before(READ_FIELD_FROM) {
                fields.remove(knobas_source::READ_FIELD);
            }
        }
        let op = convert::to_json(&op);
        call!(self, call_write, &op).map(convert::receipt)
    }

    /// `refresh.refresh` where the component exports it (1.4.0, #2101), and
    /// the trait's default, *not offered*, where it does not: a component
    /// built against 1.3.0 or earlier is never called, so its source falls
    /// back to a run. Within the adapter's deadline, as every call is
    /// (#1204). An item crosses as `sink.item`'s does ([`Self::crossed`]),
    /// and one that does not decode fails the read. One the sink would drop
    /// (a password entry from an adapter without the permission) is *not
    /// offered*: the run that follows drops it too.
    async fn refresh(&self, entity: &str) -> Result<RefreshAnswer, SourceError> {
        if !self.adapter.refreshes() {
            return Ok(RefreshAnswer::NotOffered);
        }
        let answer = limits::bounded(&self.adapter, async {
            let mut store = self.store(SinkSlot::none());
            let func = refresh_func(&self.adapter, &mut store).await?;
            let (answer,) = func
                .call_async(&mut store, (&self.instance, entity))
                .await
                .map_err(|e| failed(&self.adapter, &e))?;
            answer.map_err(convert::error_from(self.policy.needles()))
        })
        .await?;
        self.refresh_answer(answer).await
    }

    /// `payload-refresh.refresh-with-payload` where the component exports it
    /// (1.10.0, #2778), handed the payload the mirror holds; otherwise
    /// [`Self::refresh`], as the trait's default asks: a component built
    /// against 1.9.0 or earlier never sees the payload. Within the adapter's
    /// deadline, its answer crossing as `refresh`'s does.
    async fn refresh_with_payload(
        &self,
        entity: &str,
        payload: &serde_json::Value,
    ) -> Result<RefreshAnswer, SourceError> {
        if !self.adapter.refreshes() {
            return Ok(RefreshAnswer::NotOffered);
        }
        match crate::family::payloads::refresh_with_payload(self, entity, payload).await {
            Some(answer) => answer,
            None => self.refresh(entity).await,
        }
    }

    /// `walks.refresh-under` where the component exports it (1.8.0, #2681,
    /// ADR-0047), and *not offered* where it does not.
    async fn refresh_under(
        &self,
        entity: &str,
        cursor: Option<&str>,
    ) -> Result<UnderAnswer, SourceError> {
        crate::family::code_reads::walks::refresh_under(self, entity, cursor).await
    }

    async fn reachable_transitions(&self, entity: &str) -> Result<Vec<String>, SourceError> {
        call!(self, call_reachable_transitions, entity)
    }

    async fn view(
        &self,
        entity: &str,
        section: Option<&str>,
    ) -> Result<Option<view::SourceView>, SourceError> {
        Self::decode(call!(self, call_view, entity, section)?, "view")
            .map(|view| crate::family::pages::trimmed(self, view))
    }

    /// The live default, on purpose: a component is asked nothing before a
    /// read (ADR-0065 *How a pure answer crosses*). Its standing comes with
    /// its answer ([`Self::view_with_standing`]), and the app keeps it
    /// beside the answer.
    fn view_standing(&self, entity: &str, section: Option<&str>) -> Standing {
        let _ = (entity, section);
        Standing::Live
    }

    /// `views.view-with-standing` where the component exports it (1.8.0,
    /// #2674), its standing as it says it; `source.view`'s answer and no
    /// standing where it does not.
    async fn view_with_standing(
        &self,
        entity: &str,
        section: Option<&str>,
    ) -> Result<WithStanding<Option<view::SourceView>>, SourceError> {
        crate::family::code_reads::view_with_standing(self, entity, section).await
    }

    /// `payload-views.view-with-payload` where the component exports it
    /// (1.11.0, #2808); `source.view` where it does not.
    async fn view_with_payload(
        &self,
        entity: &str,
        section: Option<&str>,
        payload: &serde_json::Value,
    ) -> Result<Option<view::SourceView>, SourceError> {
        match crate::family::payloads::view_with_payload(self, entity, section, payload).await {
            Some(answer) => answer,
            None => self.view(entity, section).await,
        }
    }

    /// `payload-views.view-with-standing-and-payload` where the component
    /// exports it (1.11.0, #2808); [`Self::view_with_standing`] where it
    /// does not.
    async fn view_with_standing_and_payload(
        &self,
        entity: &str,
        section: Option<&str>,
        payload: &serde_json::Value,
    ) -> Result<WithStanding<Option<view::SourceView>>, SourceError> {
        match crate::family::payloads::view_with_standing_and_payload(
            self, entity, section, payload,
        )
        .await
        {
            Some(answer) => answer,
            None => self.view_with_standing(entity, section).await,
        }
    }

    /// `mirrors.mirror-view` where the component exports it (1.8.0, #2677),
    /// a pure call; nothing drawn where it does not.
    fn mirror_view(
        &self,
        entity: &str,
        section: Option<&str>,
        payload: &serde_json::Value,
    ) -> Option<view::SourceView> {
        crate::family::code_reads::mirror::mirror_view(self, entity, section, payload)
    }

    /// The descriptor's `mirror_listings` (1.8.0, #2677), by section.
    fn mirror_listing_kind(&self, entity: &str, section: Option<&str>) -> Option<&'static str> {
        crate::family::code_reads::mirror::listing_kind(self, entity, section)
    }

    /// `mirrors.mirror-listing` where the component exports it (1.8.0,
    /// #2677), a pure call; nothing drawn where it does not.
    fn mirror_listing(
        &self,
        entity: &str,
        section: Option<&str>,
        payload: &serde_json::Value,
        under: &[serde_json::Value],
    ) -> Option<view::SourceView> {
        crate::family::code_reads::mirror::mirror_listing(self, entity, section, payload, under)
    }

    async fn pipeline_settings(
        &self,
        entity: &str,
    ) -> Result<Option<pipeline::PipelineSettings>, SourceError> {
        Self::decode(
            call!(self, call_pipeline_settings, entity)?,
            "pipeline settings",
        )
    }

    async fn older_runs(
        &self,
        entity: &str,
        before: &str,
        count: u32,
    ) -> Result<Option<Vec<SyncItem>>, SourceError> {
        call!(self, call_older_runs, entity, before, count)?
            .map(|runs| runs.into_iter().map(convert::sync_item).collect())
            .transpose()
    }

    async fn run_chain(
        &self,
        run: &str,
    ) -> Result<Option<Vec<pipeline::RunChainStep>>, SourceError> {
        call!(self, call_run_chain, run)?
            .map(|steps| steps.into_iter().map(convert::run_chain_step).collect())
            .transpose()
    }

    async fn run_log(
        &self,
        entity: &str,
        from: Option<u64>,
        count: u32,
    ) -> Result<Option<run::RunLog>, SourceError> {
        Self::decode(call!(self, call_run_log, entity, from, count)?, "run log")
    }

    async fn run_tests(&self, entity: &str) -> Result<Option<run::RunTests>, SourceError> {
        Self::decode(call!(self, call_run_tests, entity)?, "run tests")
    }

    async fn test_history(
        &self,
        entity: &str,
        test: &str,
    ) -> Result<Option<Vec<run::TestOutcome>>, SourceError> {
        Self::decode(
            call!(self, call_test_history, entity, test)?,
            "test history",
        )
    }

    async fn run_artifacts(
        &self,
        entity: &str,
        path: &str,
    ) -> Result<Option<Vec<run::ArtifactEntry>>, SourceError> {
        Self::decode(
            call!(self, call_run_artifacts, entity, path)?,
            "run artifacts",
        )
    }

    /// `query.translate-query` where the component exports it (#1208), and
    /// the trait's default, `None`, where it does not: a component built
    /// against 1.0.0 or 1.1.0 translates no query. Within the adapter's
    /// deadline, as every call is (#1204).
    async fn translate_query(
        &self,
        view: &serde_json::Value,
    ) -> Result<Option<knobas_source::query::Translation>, SourceError> {
        let Some(index) = self.adapter.inner.translate_query else {
            return Ok(None);
        };
        let answer = limits::bounded(&self.adapter, async {
            let mut store = self.store(SinkSlot::none());
            let instance = self
                .adapter
                .inner
                .pre
                .instance_pre()
                .instantiate_async(&mut store)
                .await
                .map_err(|e| failed(&self.adapter, &e))?;
            type Answer = (Result<Option<String>, wit::SourceError>,);
            let func = instance
                .get_typed_func::<(wit::Instance, String), Answer>(&mut store, index)
                .map_err(|e| failed(&self.adapter, &e))?;
            let (answer,) = func
                .call_async(&mut store, (self.instance.clone(), convert::to_json(view)))
                .await
                .map_err(|e| failed(&self.adapter, &e))?;
            answer.map_err(convert::error_from(self.policy.needles()))
        })
        .await?;
        Self::decode(answer, "query translation")
    }

    /// `passwords.read-secret` (1.8.0, #2668): one protected value, read
    /// live and never twice, for a source that fills the passwords role
    /// under its permission; *not offered* without a call for any other.
    async fn read_secret(
        &self,
        ask: &knobas_source::passwords::SecretAsk,
    ) -> Result<knobas_source::passwords::SecretAnswer, SourceError> {
        crate::family::passwords::read_secret(self, ask).await
    }

    /// `passwords.passwords-write` (1.8.0, #2669): one direct write, sent
    /// once and never queued, for a source that fills the passwords role
    /// under its permission and declares the write; refused by name, with
    /// nothing sent, for any other.
    async fn passwords_write(
        &self,
        write: knobas_source::passwords::Write,
    ) -> Result<knobas_source::passwords::Written, SourceError> {
        crate::family::passwords::passwords_write(self, write).await
    }

    /// `direct-actions.direct-action` (1.15.0, #2874): one source action
    /// sent directly, once and never queued, under a password write's
    /// treatment, for an action the descriptor declares direct; refused by
    /// name, with nothing sent, for any other.
    async fn direct_action(
        &self,
        action: knobas_source::direct::DirectAction,
    ) -> Result<knobas_source::direct::DirectAnswer, SourceError> {
        crate::family::pages::direct_action(self, action).await
    }

    /// `refusals.refused-writes`' answer without its standing (#2652).
    async fn refused_writes(
        &self,
        asks: &[knobas_source::grants::WriteAsk],
    ) -> Result<Vec<knobas_source::grants::RefusedWrite>, SourceError> {
        Ok(crate::family::refusals::refused_writes(self, asks)
            .await?
            .answer)
    }

    /// The live default, on purpose: a component is asked nothing before a
    /// read (ADR-0065 *How a pure answer crosses*). Its standing comes with
    /// its answer ([`Self::refused_writes_with_standing`]), and the app keeps
    /// it beside the answer.
    fn refusal_standing(&self, ask: &knobas_source::grants::WriteAsk) -> Standing {
        let _ = ask;
        Standing::Live
    }

    /// `refusals.refused-writes` where the component exports it (1.8.0,
    /// #2652), its standing as it says it; nothing refused and no standing
    /// where it does not.
    async fn refused_writes_with_standing(
        &self,
        asks: &[knobas_source::grants::WriteAsk],
    ) -> Result<WithStanding<Vec<knobas_source::grants::RefusedWrite>>, SourceError> {
        crate::family::refusals::refused_writes(self, asks).await
    }

    /// What the descriptor's `undeclared_reasons` says for `op` (#2663): a
    /// descriptor constant, so no guest call carries it (ADR-0065 *How a
    /// pure answer crosses*) and the queue's refusal reads the reason the
    /// surfaces draw. `None` for a component built against 1.7.0 or
    /// earlier, whose descriptor has the key dropped.
    fn undeclared_reason(&self, op: &knobas_source::WriteOp) -> Option<String> {
        crate::family::refusals::undeclared_reason(&self.descriptor, op.identifier())
    }

    /// `bytes.file-bytes`' answer without its standing (#2672).
    async fn file_bytes(
        &self,
        entity: &str,
        path: &str,
        commit: Option<&str>,
        cap: u64,
    ) -> Result<Option<view::FileBytes>, SourceError> {
        Ok(
            crate::family::byte_reads::file_bytes(self, entity, path, commit, cap)
                .await?
                .answer,
        )
    }

    /// The live default, on purpose: a component is asked nothing before a
    /// read (ADR-0065). Its standing comes with its answer
    /// ([`Self::file_bytes_with_standing`]).
    fn bytes_standing(&self, entity: &str, path: &str, commit: Option<&str>) -> Standing {
        let _ = (entity, path, commit);
        Standing::Live
    }

    /// The descriptor's `held_shape` (1.8.0, #2679): which section of which
    /// kind the sync holds between sessions, read through `view` as a
    /// built-in's is, its requests counted against the pass's cap.
    fn held_shape(&self) -> Option<knobas_source::held::HeldShape> {
        self.held_shape.clone()
    }

    /// The descriptor's `tree_shape` (1.8.0, #2675), interned once when the
    /// source was built; `None` for a component that declares none.
    fn tree_shape(&self) -> Option<knobas_source::tree::TreeShape> {
        self.tree_shape.clone()
    }

    /// `tree-views.tree-ask` (1.8.0, #2676), a drawing call with no host.
    fn tree_ask(
        &self,
        entity: &str,
        section: Option<&str>,
        payload: &serde_json::Value,
    ) -> Option<knobas_source::tree::TreeAsk> {
        crate::family::code_reads::tree_ask(self, entity, section, payload)
    }

    /// The branch the tree ask names for a section that names no commit
    /// (#2678): no export of its own.
    fn tip_branch(
        &self,
        entity: &str,
        section: Option<&str>,
        payload: &serde_json::Value,
    ) -> Option<String> {
        crate::family::code_reads::tip_branch(self, entity, section, payload)
    }

    /// `views.view-at-tip` (1.8.0, #2678); `None` where it is not exported.
    async fn view_at_tip(
        &self,
        entity: &str,
        section: Option<&str>,
        payload: &serde_json::Value,
        tip: &str,
    ) -> Result<Option<knobas_source::view::SourceView>, SourceError> {
        crate::family::code_reads::view_at_tip(self, entity, section, payload, tip).await
    }

    /// `tree-views.tree-view` (1.8.0, #2676), a drawing call with no host.
    fn tree_view(
        &self,
        entity: &str,
        section: Option<&str>,
        payload: &serde_json::Value,
        tree: &knobas_source::tree::StoredTree,
    ) -> Option<knobas_source::view::SourceView> {
        crate::family::code_reads::tree_view(self, entity, section, payload, tree)
    }

    /// `trees.read-tree` (1.8.0, #2675), under the tree pass's request cap.
    async fn read_tree(
        &self,
        repository: &str,
        commit: &str,
        held: &dyn knobas_source::tree::HeldTrees,
        cap: u64,
    ) -> Result<Option<knobas_source::tree::TreeRead>, SourceError> {
        crate::family::code_reads::read_tree(self, repository, commit, held, cap).await
    }

    /// `trees.read-blob` (1.8.0, #2680): the bytes the component wrote into
    /// the host's sink, held to `cap` by the host.
    async fn read_blob(
        &self,
        repository: &str,
        commit: &str,
        path: &str,
        cap: u64,
    ) -> Result<Option<Vec<u8>>, SourceError> {
        crate::family::code_reads::archive::read_blob(self, repository, commit, path, cap).await
    }

    /// `trees.read-archive` (1.8.0, #2680): the archive the component
    /// streamed into the host's sink, unpacked by the host.
    async fn read_archive(
        &self,
        repository: &str,
        commit: &str,
        wanted: &(dyn for<'p> Fn(&'p str) -> bool + Sync),
        each: &mut (dyn FnMut(String, Vec<u8>) + Send),
    ) -> Result<Option<u32>, SourceError> {
        crate::family::code_reads::archive::read_archive(self, repository, commit, wanted, each)
            .await
    }

    /// `bytes.file-bytes` where the component exports it (1.8.0, #2672):
    /// the bytes it wrote into the host's sink, held to `cap` by the host,
    /// and its standing as it says it; no bytes and no standing where it does
    /// not.
    async fn file_bytes_with_standing(
        &self,
        entity: &str,
        path: &str,
        commit: Option<&str>,
        cap: u64,
    ) -> Result<WithStanding<Option<view::FileBytes>>, SourceError> {
        crate::family::byte_reads::file_bytes(self, entity, path, commit, cap).await
    }

    /// `tickets.ticket-fields` where the component exports it (1.6.0,
    /// ADR-0054), and the trait's default, `None`, where it does not: a
    /// component built against 1.5.0 or earlier offers no edits. Within the
    /// adapter's deadline and memory cap, with its HTTP allowance (it reads
    /// the source). An answer that does not decode as `TicketFields` fails
    /// the read, naming the adapter.
    async fn ticket_fields(
        &self,
        entity: &str,
    ) -> Result<Option<knobas_source::ticket::TicketFields>, SourceError> {
        let Some(index) = self.adapter.inner.ticket_fields else {
            return Ok(None);
        };
        type Answer = (Result<Option<String>, wit::SourceError>,);
        let answer = self
            .optional_read::<(wit::Instance, String), Answer>(index, |instance| {
                (instance, entity.to_owned())
            })
            .await?;
        self.decode_named(
            answer.map_err(convert::error_from(self.policy.needles()))?,
            "ticket fields",
        )
    }

    /// `tickets.field-options`, as [`Self::ticket_fields`] calls its twin.
    async fn field_options(
        &self,
        entity: &str,
        field: &str,
        typed: &str,
    ) -> Result<Option<knobas_source::ticket::FieldOptions>, SourceError> {
        let Some(index) = self.adapter.inner.field_options else {
            return Ok(None);
        };
        type Answer = (Result<Option<String>, wit::SourceError>,);
        let answer = self
            .optional_read::<(wit::Instance, String, String, String), Answer>(index, |instance| {
                (
                    instance,
                    entity.to_owned(),
                    field.to_owned(),
                    typed.to_owned(),
                )
            })
            .await?;
        self.decode_named(
            answer.map_err(convert::error_from(self.policy.needles()))?,
            "field options",
        )
    }

    async fn artifact_preview(
        &self,
        entity: &str,
        path: &str,
    ) -> Result<Option<run::ArtifactPreview>, SourceError> {
        Self::decode(
            call!(self, call_artifact_preview, entity, path)?,
            "artifact preview",
        )
    }

    /// `downloads.download`, streaming: the component hands each chunk to
    /// `download-sink.write`, and each waits until `sink` has written it, so
    /// neither side holds the download whole. A 1.0.0 component, which
    /// exports no `download`, keeps no runs to download.
    async fn download(
        &self,
        entity: &str,
        target: &run::DownloadTarget,
        sink: &mut dyn run::DownloadSink,
    ) -> Result<bool, SourceError> {
        self.download_to(entity, &convert::to_json(target), sink, false)
            .await
    }

    /// The download target's attachment (1.8.0, #2673), where the component
    /// is built against 1.8.0 or later: `family::byte_reads`.
    async fn download_attachment(
        &self,
        entity: &str,
        url: &str,
        name: &str,
        sink: &mut dyn run::DownloadSink,
    ) -> Result<bool, SourceError> {
        crate::family::byte_reads::download_attachment(self, entity, url, name, sink).await
    }

    /// `bytes.artifact-bytes` (1.8.0, #2673): `family::byte_reads`.
    async fn artifact_bytes(
        &self,
        entity: &str,
        path: &str,
        cap: u64,
    ) -> Result<Option<view::FileBytes>, SourceError> {
        crate::family::byte_reads::artifact_bytes(self, entity, path, cap).await
    }

    /// `bytes.attachment-bytes` (1.8.0, #2673): `family::byte_reads`.
    async fn attachment_bytes(
        &self,
        entity: &str,
        url: &str,
        cap: u64,
    ) -> Result<Option<view::FileBytes>, SourceError> {
        crate::family::byte_reads::attachment_bytes(self, entity, url, cap).await
    }

    /// `loose-files.loose-bytes` (1.13.0, #2842): `family::byte_reads`.
    async fn loose_bytes(
        &self,
        at: &view::LooseAt,
        key: &str,
        payload: Option<&serde_json::Value>,
        cap: u64,
    ) -> Result<Option<view::LooseBytes>, SourceError> {
        crate::family::byte_reads::loose_bytes(self, at, key, payload, cap).await
    }

    /// `page-views.page-view` (1.9.0, #2726): `family::pages`.
    async fn page_view(
        &self,
        address: &knobas_source::page::PageAddress,
    ) -> Result<Option<view::SourceView>, SourceError> {
        crate::family::pages::page_view(self, address).await
    }

    /// `payload-views.page-view-with-payload` where the component exports
    /// it (1.11.0, #2808); [`Self::page_view`] where it does not.
    async fn page_view_with_payload(
        &self,
        address: &knobas_source::page::PageAddress,
        payload: &serde_json::Value,
    ) -> Result<Option<view::SourceView>, SourceError> {
        match crate::family::payloads::page_view_with_payload(self, address, payload).await {
            Some(answer) => answer,
            None => self.page_view(address).await,
        }
    }

    /// `payload-items.page-view-with-items` where the component exports it
    /// (1.16.0, #2937); [`Self::page_view_with_payload`] where it does not.
    async fn page_view_with_items(
        &self,
        address: &knobas_source::page::PageAddress,
        payload: &serde_json::Value,
        children: &[knobas_source::page::PageRecord],
    ) -> Result<Option<view::SourceView>, SourceError> {
        match crate::family::payloads::page_view_with_items(self, address, payload, children).await
        {
            Some(answer) => answer,
            None => self.page_view_with_payload(address, payload).await,
        }
    }

    /// `page-views.page-rail` (1.9.0, #2735): `family::pages`.
    async fn page_rail(
        &self,
        page: &str,
    ) -> Result<Option<knobas_source::page::PageRail>, SourceError> {
        crate::family::pages::page_rail(self, page).await
    }

    /// `page-views.page-older` (1.9.0, #2747): `family::pages`.
    async fn page_older(
        &self,
        address: &knobas_source::page::PageAddress,
        table: &str,
        before: &str,
        count: u32,
    ) -> Result<Option<Vec<SyncItem>>, SourceError> {
        crate::family::pages::page_older(self, address, table, before, count).await
    }

    /// `page-views.page-rows` (1.9.0, #2766): `family::pages`.
    async fn page_rows(
        &self,
        address: &knobas_source::page::PageAddress,
        table: &str,
        keys: &[String],
    ) -> Result<Option<Vec<knobas_source::table::TableRow>>, SourceError> {
        crate::family::pages::page_rows(self, address, table, keys).await
    }

    /// `page-branches.page-branch` (1.17.0, #2982): `family::pages`.
    async fn page_branch(
        &self,
        address: &knobas_source::page::PageAddress,
        key: &str,
    ) -> Result<Option<Vec<knobas_source::call_tree::CallRow>>, SourceError> {
        crate::family::pages::page_branch(self, address, key).await
    }

    /// `page-draws.page-draw` (1.9.0, #2738): `family::pages`.
    fn page_draw(
        &self,
        address: &knobas_source::page::PageAddress,
        records: &[knobas_source::page::PageRecord],
    ) -> Option<view::SourceView> {
        crate::family::pages::page_draw(self, address, records)
    }

    /// `page-draws.rail-draw` (1.9.0, #2739): `family::pages`.
    fn rail_draw(
        &self,
        page: &str,
        records: &[knobas_source::page::PageRecord],
    ) -> Option<knobas_source::page::PageRail> {
        crate::family::pages::rail_draw(self, page, records)
    }

    /// `rail-counts.rail-draw-with-counts` (1.12.0, #2826), else
    /// `page-draws.rail-draw` from the records alone: `family::pages`.
    fn rail_draw_with_counts(
        &self,
        page: &str,
        records: &[knobas_source::page::PageRecord],
        counts: &[knobas_source::page::RecordCount],
    ) -> Option<knobas_source::page::PageRail> {
        crate::family::pages::rail_draw_with_counts(self, page, records, counts)
    }

    /// `page-counts.page-draw-with-counts` (1.20.0, #3060), else
    /// `page-draws.page-draw` from the records alone: `family::pages`.
    fn page_draw_with_counts(
        &self,
        address: &knobas_source::page::PageAddress,
        records: &[knobas_source::page::PageRecord],
        counts: &[knobas_source::page::RecordCount],
    ) -> Option<view::SourceView> {
        crate::family::pages::page_draw_with_counts(self, address, records, counts)
    }
}

impl WasmSource {
    /// `downloads.download` of `target` (JSON), as [`Source::download`]
    /// says; `protected` makes it a secret call
    /// ([`HostState::protected`]): an entry's attachment (#2673).
    pub(crate) async fn download_to(
        &self,
        entity: &str,
        target: &str,
        sink: &mut dyn run::DownloadSink,
        protected: bool,
    ) -> Result<bool, SourceError> {
        if !self.adapter.downloads() {
            return Ok(false);
        }
        let (chunks, mut received) = mpsc::channel::<Chunk>(1);
        let run = async {
            let mut store = self.store(SinkSlot::none());
            if protected {
                store.data_mut().protected();
            }
            store.data_mut().download = DownloadSlot::to(chunks);
            let func = download_func(&self.adapter, &mut store).await?;
            let (answer,) = func
                .call_async(&mut store, (&self.instance, entity, target))
                .await
                .map_err(|e| failed(&self.adapter, &e))?;
            let failure = store.data_mut().download.failure.take();
            // Dropping the store closes the channel, which ends the pump.
            drop(store);
            match failure {
                Some(failure) => Err(failure),
                None => answer.map_err(convert::error_from(self.policy.needles())),
            }
        };
        let pump = async {
            while let Some((piece, answer)) = received.recv().await {
                let written = match piece {
                    Piece::Start(name) => sink.start(&name).await,
                    Piece::Bytes(bytes) => sink.write(&bytes).await,
                };
                let _ = answer.send(written);
            }
        };
        limits::bounded(&self.adapter, async {
            let (result, ()) = tokio::join!(run, pump);
            result
        })
        .await
    }
}
