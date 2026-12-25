//! The WASM host (ADR-0028, issue #1198): an external adapter, run under
//! wasmtime, is one more [`Source`].
//!
//! An external adapter is one WASM component built against the WIT world in
//! `wit/`, `knobas:adapter@1.22.0`. [`WasmAdapter::load`] compiles
//! it, refuses one built against a version this knobas cannot host, and
//! reads its descriptor. A 1.0.0 to 1.21.0 component is hosted too: what
//! the later minors added is an import it does not use (`download-sink` in
//! 1.1.0, `sink.walked` in 1.3.0) and exports (`downloads` in 1.1.0, `query`
//! in 1.2.0, `refresh` in 1.4.0, `docs` in 1.5.0, `tickets` in 1.6.0) the
//! host looks up as optional. [`WasmAdapter::build`] turns a
//! configured instance into a `Box<dyn Source>`, which forwards each trait
//! call across the interface. The sync engine, the write queue, IPC and the
//! shell see that and nothing else.
//!
//! **What the component is given.** Its own `instance` record, which holds
//! no credential; the `sink` for a sync's items; the `download-sink` for a
//! download's bytes (#1205); `log`; WASI 0.2 with
//! nothing in it: no directory, no environment, no argument, and the
//! context's defaults refuse every socket and name lookup; and `wasi:http`
//! 0.2's outgoing handler, held to the hosts its manifest declares, with the
//! credential attached by the host to requests for the source's own address
//! ([`net`], #1203). Every call has a deadline and a memory cap
//! ([`limits`], #1204): one that passes either is stopped, and fails naming
//! the limit.
//!
//! **The docs projection** (1.5.0, #2442, ADR-0040) is the one call made
//! with no way out: [`WasmAdapter::project`] runs under the same memory cap,
//! a deadline held to [`limits::PROJECTION_DEADLINE`], and a policy that
//! allows no host, so every request the
//! component sends is refused, whatever its manifest declares. A page's
//! search text is built here from it at sync ([`WasmSource`]).
//!
//! **One store per call.** Every call instantiates the component afresh,
//! constructs its `adapter` from the instance, calls one function and drops
//! the store. Nothing the component keeps outlives the call, so an adapter
//! carries state between calls only in its cursor, and a component that
//! trapped leaves nothing behind for the next call.

use std::path::Path;
use std::sync::Arc;

use knobas_source::instance::SourceInstance;
use knobas_source::{Source, SourceDescriptor, SourceError};
use wasmtime::component::{
    Component, ComponentExportIndex, Linker, ResourceTable, types::ComponentItem,
};
use wasmtime::{Engine, Store};
use wasmtime_wasi::{WasiCtx, WasiCtxView, WasiView};

pub mod allow;
#[cfg(feature = "test-util")]
mod compiled_once;
mod convert;
mod declared_paths;
pub mod docs_contract;
mod family;
mod interned;
mod kept;
pub mod limits;
pub mod manifest;
mod net;
pub mod permission;
mod rate;
mod redact;
mod source;

#[cfg(feature = "test-util")]
pub use compiled_once::{forget_compiled, times_compiled};
pub use kept::{Compiled, KeptForms};
pub use source::WasmSource;

#[cfg(feature = "test-util")]
pub use net::{fake_dns, fake_dns_hangs, fake_dns_slow, fake_proxy, fake_send_budget};

mod bindings {
    wasmtime::component::bindgen!({
        // `hosted`, not `adapter`: the optional reads stay out of the static
        // bindings, so a component without them links (#1208).
        world: "hosted",
        path: "wit",
        imports: { default: async },
        exports: { default: async },
    });
}

use bindings::knobas::adapter::types as wit;

/// The interface package an external adapter is built against.
pub const PACKAGE: &str = "knobas:adapter";

/// The version of [`PACKAGE`] this knobas hosts: `wit/adapter.wit`'s. A
/// component built against the same major version and a minor version no
/// newer than this one is hosted; every other is refused at load.
pub const INTERFACE_VERSION: Version = Version {
    major: 1,
    minor: 22,
    patch: 0,
};

/// The version from which the host reads the descriptor's `web_sign_in`
/// and `web_links` (ADR-0050, ux30).
const WEB_SIGN_IN_FROM: Version = Version {
    major: 1,
    minor: 7,
    patch: 0,
};

/// The version from which spec #2638's families and their keys exist
/// (ADR-0065): a component built [`Version::before`] it has each family's
/// descriptor keys dropped, and its manifest may not ask for a permission
/// or a kept-memory bound. The one place 1.8.0 is spelled for that gate.
pub(crate) const FAMILIES_FROM: Version = Version {
    major: 1,
    minor: 8,
    patch: 0,
};

/// The interface the component exports, without its version.
const SOURCE_EXPORT: &str = "knobas:adapter/source";

/// The optional interface a 1.1.0 component exports `download` in.
const DOWNLOADS_EXPORT: &str = "knobas:adapter/downloads";

/// The optional interface a 1.2.0 component exports `translate-query` in
/// (#1208).
const QUERY_EXPORT: &str = "knobas:adapter/query";

/// The optional interface a 1.4.0 component exports `refresh` in (#2101).
const REFRESH_EXPORT: &str = "knobas:adapter/refresh";

/// The optional interface a 1.5.0 component exports the docs projection
/// in (#2442).
const DOCS_EXPORT: &str = "knobas:adapter/docs";

/// The optional interface a 1.6.0 component exports a ticket's fields in
/// (ADR-0054).
const TICKETS_EXPORT: &str = "knobas:adapter/tickets";

/// The write a component that exports [`TICKETS_EXPORT`] declares, and only
/// such a component.
const EDIT_TICKET: &str = "edit_ticket";

/// The function `name` of the optional interface `interface` (without its
/// version), or `None` when the component does not export the interface:
/// how the host finds an optional read (#1205, #1208). The lookup names the
/// host's version, and wasmtime's semver-compatible lookup finds the
/// interface a component built against any 1.x exports. An interface without
/// the function is refused.
pub(crate) fn optional_export(
    component: &Component,
    interface: &str,
    name: &str,
) -> Result<Option<ComponentExportIndex>, LoadError> {
    let Some(instance) =
        component.get_export_index(None, format!("{interface}@{INTERFACE_VERSION}"))
    else {
        return Ok(None);
    };
    component
        .get_export_index(Some(&instance), name)
        .map(Some)
        .ok_or_else(|| LoadError::Link(format!("{interface} exports no {name}")))
}

/// The `tickets` export and the `edit_ticket` write are two signals for one
/// fact (ADR-0054): a component that declares the write exports the
/// interface its fields are read through, or it is refused, naming both.
/// The reverse is not a fault: the SDK's `export!` exports the interface for
/// every component built against 1.6.0, a wiki's included, so an export
/// without the write answers `Ok(false)` and the host never calls it (the
/// component offers no edits), as it drops an unanswered `refresh`.
/// `Ok(true)`: the interface is kept.
fn check_tickets(template: &SourceDescriptor, exports: bool) -> Result<bool, String> {
    let declares = template.write_ops.iter().any(|op| op == EDIT_TICKET);
    match (declares, exports) {
        (true, false) => Err(format!(
            "it declares the {EDIT_TICKET:?} write and exports no {TICKETS_EXPORT}, which a \
             ticket's fields are read through"
        )),
        (declares, exports) => Ok(declares && exports),
    }
}

/// A semver `major.minor.patch`, as a component's export names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

impl Version {
    fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split('.').map(|p| p.parse::<u64>().ok());
        let version = Self {
            major: parts.next()??,
            minor: parts.next()??,
            patch: parts.next()??,
        };
        parts.next().is_none().then_some(version)
    }

    /// Whether a component built against `self` can run on this host.
    #[must_use]
    pub fn is_hosted(self) -> bool {
        self.major == INTERFACE_VERSION.major && self.minor <= INTERFACE_VERSION.minor
    }

    /// Whether this version is older than `than`, by major then minor; the
    /// patch does not count. A minor only adds, so a component built
    /// before the version that added a key could not have declared it.
    #[must_use]
    pub fn before(self, than: Self) -> bool {
        (self.major, self.minor) < (than.major, than.minor)
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// Why a component could not be loaded.
#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    #[error("cannot read {path}: {error}")]
    Read { path: String, error: std::io::Error },
    #[error("not a WASM component: {0}")]
    NotAComponent(String),
    #[error("the component exports no {SOURCE_EXPORT}, so it is not a knobas adapter")]
    NoSource,
    #[error(
        "the component is built against {PACKAGE}@{found}, and this knobas hosts \
         {PACKAGE}@{major}.x up to {INTERFACE_VERSION}",
        major = INTERFACE_VERSION.major
    )]
    Unsupported { found: Version },
    #[error("the component cannot be linked: {0}")]
    Link(String),
    #[error("the component's descriptor is refused: {0}")]
    Descriptor(String),
}

/// One loaded external adapter: a compiled component, ready to build
/// sources from. Cheap to clone.
#[derive(Clone)]
pub struct WasmAdapter {
    inner: Arc<Inner>,
    /// The hosts its manifest declares; none for a component loaded
    /// without one, which then reaches nothing.
    hosts: Arc<[allow::HostPattern]>,
    /// The deadline and memory cap of every call into it.
    limits: limits::Limits,
    /// Each of its sources' kept memory (#2665), shared by every copy of
    /// this adapter and dropped with the last.
    slots: Arc<family::memory::Slots>,
    /// The permissions it holds (ADR-0065): what the reader confirmed of
    /// what its manifest asks for. None for a component loaded without one.
    permissions: Arc<[permission::Permission]>,
}

/// One idle WASM store and component instance kept warm for pure drawing calls
/// (`docs_call`: `page_draw`, `rail_draw`, `project`, etc.).
pub(crate) struct WarmPure {
    pub(crate) store: Store<HostState>,
    pub(crate) instance: wasmtime::component::Instance,
    pub(crate) memory_mib: u32,
    pub(crate) permissions: Arc<[permission::Permission]>,
    pub(crate) uses: u32,
}

struct Inner {
    engine: Engine,
    pre: bindings::HostedPre<HostState>,
    /// `downloads.download`, when the component exports it (1.1.0).
    download: Option<ComponentExportIndex>,
    version: Version,
    template: SourceDescriptor,
    /// `query.translate-query`, when the component exports it (1.2.0, #1208).
    translate_query: Option<ComponentExportIndex>,
    /// `refresh.refresh`, when the component exports it (1.4.0, #2101).
    refresh: Option<ComponentExportIndex>,
    /// `docs.project`, when the component exports it (1.5.0, #2442).
    project: Option<ComponentExportIndex>,
    /// How many docs projection calls [`WasmAdapter::project`] made.
    projected: std::sync::atomic::AtomicU64,
    /// `docs.edit-section` and `docs.body-from-text`, which a component
    /// that exports `docs` exports with `project` (1.5.0, #2443).
    edit_section: Option<ComponentExportIndex>,
    body_from_text: Option<ComponentExportIndex>,
    /// `tickets.ticket-fields` and `tickets.field-options`, when the
    /// component exports them (1.6.0, ADR-0054).
    pub(crate) ticket_fields: Option<ComponentExportIndex>,
    pub(crate) field_options: Option<ComponentExportIndex>,
    /// The optional exports of 1.8.0's families ([`family`], spec #2638).
    families: family::Families,
    /// Whether this load compiled the component or read back its kept form
    /// ([`KeptForms`], #3059).
    compiled: Compiled,
    /// The SHA-256 of the artifact the component was compiled from, which
    /// [`WasmAdapter::keep`] keeps its form under.
    digest: String,
    /// Which of the rate's two keys the component's own `config_schema`
    /// declares ([`rate`], #2655): the rest are the host's, and its sources
    /// never hand them to it.
    rate_keys: rate::Declared,
    /// Small pool of warm instances for pure drawing calls (`docs_call`).
    pub(crate) pure_pool: std::sync::Mutex<Vec<WarmPure>>,
}

impl std::fmt::Debug for WasmAdapter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WasmAdapter")
            .field("kind", &self.inner.template.adapter_kind)
            .field("version", &self.inner.version)
            .field("hosts", &self.hosts)
            .field("limits", &self.limits)
            .field("permissions", &self.permissions)
            .finish_non_exhaustive()
    }
}

/// The instance id the template probe constructs the adapter with, before
/// the adapter has said what kind it is.
const PROBE_ID: &str = "wasm-probe";

impl WasmAdapter {
    /// Compile the component at `path` and check it (see [`Self::from_bytes`]).
    ///
    /// # Errors
    ///
    /// [`LoadError::Read`] when the file cannot be read; otherwise as
    /// [`Self::from_bytes`].
    pub fn load(path: &Path) -> Result<Self, LoadError> {
        let bytes = std::fs::read(path).map_err(|error| LoadError::Read {
            path: path.display().to_string(),
            error,
        })?;
        Self::from_bytes(&bytes)
    }

    /// Compile a component and check it: it must export
    /// `knobas:adapter/source` at a version this knobas hosts, link against
    /// what the host provides, and answer a descriptor that decodes.
    ///
    /// Blocks while the component runs its descriptor, on a thread of its
    /// own, so it may be called from inside an async runtime.
    ///
    /// Under `test-util` a process compiles the same bytes once and shares what
    /// came of it (#2954); every check runs on each call all the same.
    ///
    /// # Errors
    ///
    /// The [`LoadError`] naming which of those failed.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, LoadError> {
        let engine = limits::engine().clone();
        let digest = manifest::sha256(bytes);
        let compile = || Component::from_binary(&engine, bytes);
        #[cfg(not(feature = "test-util"))]
        let component = compile();
        #[cfg(feature = "test-util")]
        let component = compiled_once::component(&digest, compile);
        let component = component.map_err(|e| LoadError::NotAComponent(format!("{e:#}")))?;
        Self::from_component(engine, component, Compiled::Anew, digest)
    }

    /// As [`Self::from_bytes`], with the compiled component read back from
    /// the form `kept` holds for these bytes when one holds, and kept there
    /// when it is compiled (#3059): a start loads an installed adapter
    /// without compiling it again.
    ///
    /// # Errors
    ///
    /// As [`Self::from_bytes`].
    pub fn from_bytes_kept(bytes: &[u8], kept: &KeptForms) -> Result<Self, LoadError> {
        let engine = limits::engine().clone();
        let digest = manifest::sha256(bytes);
        let (component, compiled) = kept
            .component(&engine, bytes, &digest)
            .map_err(|e| LoadError::NotAComponent(format!("{e:#}")))?;
        Self::from_component(engine, component, compiled, digest)
    }

    /// Keep this adapter's compiled component in `kept`, under the digest of
    /// the bytes it was compiled from, so the next start reads it back
    /// instead of compiling (#3059): what an install or update does with the
    /// component its static check compiled. Best-effort, and blocking.
    pub fn keep(&self, kept: &KeptForms) {
        kept.keep(
            self.inner.pre.instance_pre().component(),
            &self.inner.digest,
        );
    }

    fn from_component(
        engine: Engine,
        component: Component,
        compiled: Compiled,
        digest: String,
    ) -> Result<Self, LoadError> {
        let version = interface_version(&engine, &component)?;
        if !version.is_hosted() {
            return Err(LoadError::Unsupported { found: version });
        }
        let mut linker = Linker::<HostState>::new(&engine);
        wasmtime_wasi::p2::add_to_linker_async(&mut linker)
            .map_err(|e| LoadError::Link(format!("{e:#}")))?;
        wasmtime_wasi_http::p2::add_only_http_to_linker_async(&mut linker)
            .map_err(|e| LoadError::Link(format!("{e:#}")))?;
        bindings::Hosted::add_to_linker::<_, wasmtime::component::HasSelf<_>>(
            &mut linker,
            |state| state,
        )
        .map_err(|e| LoadError::Link(format!("{e:#}")))?;
        let pre = linker
            .instantiate_pre(&component)
            .and_then(bindings::HostedPre::new)
            .map_err(|e| LoadError::Link(format!("{e:#}")))?;
        let download = optional_export(&component, DOWNLOADS_EXPORT, "download")?;
        let translate_query = optional_export(&component, QUERY_EXPORT, "translate-query")?;
        let refresh = optional_export(&component, REFRESH_EXPORT, "refresh")?;
        let project = optional_export(&component, DOCS_EXPORT, "project")?;
        let edit_section = optional_export(&component, DOCS_EXPORT, "edit-section")?;
        let body_from_text = optional_export(&component, DOCS_EXPORT, "body-from-text")?;
        let ticket_fields = optional_export(&component, TICKETS_EXPORT, "ticket-fields")?;
        let field_options = optional_export(&component, TICKETS_EXPORT, "field-options")?;
        let families = family::Families::lookup(&component)?;
        let mut adapter = Self {
            inner: Arc::new(Inner {
                engine,
                pre,
                download,
                version,
                template: placeholder_descriptor(),
                translate_query,
                refresh,
                project,
                projected: std::sync::atomic::AtomicU64::new(0),
                edit_section,
                body_from_text,
                ticket_fields,
                field_options,
                families,
                compiled,
                digest,
                rate_keys: rate::Declared::default(),
                pure_pool: std::sync::Mutex::new(Vec::new()),
            }),
            hosts: Arc::from([]),
            limits: limits::Limits::default(),
            slots: Arc::default(),
            permissions: Arc::from([]),
        };
        // Twice: the template's id is the adapter kind (`descriptor_template`'s
        // rule for a compiled-in adapter), which only the first answer names.
        let probe = adapter
            .describe(PROBE_ID, PROBE_ID)
            .map_err(|e| LoadError::Descriptor(e.to_string()))?;
        let mut template = adapter
            .describe(&probe.adapter_kind, &probe.adapter_kind)
            .map_err(|e| LoadError::Descriptor(e.to_string()))?;
        // The rate's keys the component does not declare are offered as the
        // host's, so a source's page draws them as a built-in's (#2655).
        let rate_keys = rate::Declared::of(&template.config_schema);
        rate::offer(&mut template.config_schema);
        if let Some(pages) = &template.web_sign_in
            && let Err(error) = knobas_source::web_sign_in::check(pages)
        {
            return Err(LoadError::Descriptor(format!("web_sign_in: {error}")));
        }
        // The mirror listings, the tree shape, the tree sections and the held
        // shape (#2675, #2676, #2677, #2679) are `manifest::Rule`s: install
        // refuses them, and an installed adapter that breaks one loads and
        // Settings names it (#2658).
        if let Some(links) = &template.web_links
            && let Err(error) =
                knobas_source::web_links::check(links, &manifest::kind_ids(&template))
        {
            return Err(LoadError::Descriptor(format!("web_links: {error}")));
        }
        let inner = Arc::get_mut(&mut adapter.inner).expect("nothing else holds the adapter yet");
        inner.template = template;
        inner.rate_keys = rate_keys;
        let keeps = check_tickets(
            &adapter.inner.template,
            adapter.inner.ticket_fields.is_some(),
        )
        .map_err(LoadError::Link)?;
        if !keeps {
            let inner =
                Arc::get_mut(&mut adapter.inner).expect("nothing else holds the adapter yet");
            inner.ticket_fields = None;
            inner.field_options = None;
        }
        if adapter.inner.download.is_some()
            || adapter.inner.refresh.is_some()
            || adapter.inner.project.is_some()
        {
            let check = adapter.clone();
            block_on(async move {
                if check.inner.download.is_some() {
                    source::check_download(&check).await?;
                }
                if check.inner.refresh.is_some() {
                    source::check_refresh(&check).await?;
                }
                if check.inner.project.is_some() {
                    source::check_project(&check).await?;
                    source::check_doc_writes(&check).await?;
                }
                Ok::<(), String>(())
            })
            .map_err(LoadError::Link)?;
        }
        Ok(adapter)
    }

    /// This adapter with the hosts its manifest declares: what each of its
    /// sources may reach, resolved per source at [`Self::build`].
    #[must_use]
    pub fn with_hosts(mut self, hosts: Vec<allow::HostPattern>) -> Self {
        self.hosts = Arc::from(hosts);
        self
    }

    /// This adapter with the limits its manifest asks for
    /// ([`limits::Limits::from_manifest`]).
    #[must_use]
    pub fn with_limits(mut self, limits: limits::Limits) -> Self {
        self.limits = limits;
        self
    }

    /// A copy without its sources' stores, for a follow-up waiting to run
    /// (#2666): what it holds must not keep the stores past the adapter's
    /// last copy, whose going aborts it.
    pub(crate) fn detached(&self) -> Self {
        Self {
            slots: Arc::default(),
            ..self.clone()
        }
    }

    /// Whether `self` and `other` share the same compiled component and pure
    /// instance pool.
    #[cfg(feature = "test-util")]
    #[must_use]
    pub fn shares_compiled_with(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.inner, &other.inner)
    }

    /// Number of idle warm instances currently held in this adapter's pure-draw
    /// instance pool.
    #[cfg(feature = "test-util")]
    #[must_use]
    pub fn pure_pool_len(&self) -> usize {
        self.inner
            .pure_pool
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .len()
    }

    /// Until every follow-up of the source `id` has finished (#2666): what
    /// a test waits on before it looks at what they did.
    #[cfg(feature = "test-util")]
    pub async fn follow_ups_settled(&self, id: &str) {
        if let Some(kept) = self.slots.get(id) {
            kept.behind.settled().await;
        }
    }

    /// Whether the component exports `follow-up` (1.8.0, #2666).
    #[must_use]
    pub fn follows_up(&self) -> bool {
        self.inner.families.follow_up.exported()
    }

    /// This adapter with stores of its own for its sources' kept memory,
    /// as a fresh load has: what [`load_fixture`] hands each caller, whose
    /// compiled component is loaded once for the process.
    #[cfg(feature = "test-util")]
    #[must_use]
    fn with_fresh_memory(mut self) -> Self {
        self.slots = Arc::default();
        self
    }

    /// This adapter holding `permissions` (ADR-0065): what the reader
    /// confirmed of what its manifest asks for, as the install stored it
    /// ([`permission::held_at_install`], [`permission::held_after_update`]).
    /// Every call's store answers them to the `permissions` import.
    #[must_use]
    pub fn with_permissions(mut self, permissions: Vec<permission::Permission>) -> Self {
        self.permissions = Arc::from(permissions);
        self
    }

    /// Persist this adapter's per-source kept memory under `dir` so it survives
    /// process restarts as long as each source's fingerprint is unchanged.
    #[must_use]
    pub fn with_kept_dir(mut self, dir: impl Into<std::path::PathBuf>) -> Self {
        self.slots = Arc::new(family::memory::Slots::in_dir(dir.into()));
        self
    }

    /// The permissions it holds.
    #[must_use]
    pub fn permissions(&self) -> &[permission::Permission] {
        &self.permissions
    }

    /// Whether it holds `permission`: what a function that needs one asks
    /// before it hands the component anything.
    #[must_use]
    pub fn holds(&self, permission: permission::Permission) -> bool {
        self.permissions.contains(&permission)
    }

    /// The deadline and memory cap of every call into it.
    #[must_use]
    pub fn limits(&self) -> limits::Limits {
        self.limits
    }

    /// The hosts its manifest declares.
    #[must_use]
    pub fn hosts(&self) -> &[allow::HostPattern] {
        &self.hosts
    }

    /// The adapter kind the component says it is.
    #[must_use]
    pub fn kind(&self) -> &str {
        &self.inner.template.adapter_kind
    }

    /// Whether the component exports `download` (1.1.0); a source of one
    /// that does not keeps no runs to download.
    #[must_use]
    pub fn downloads(&self) -> bool {
        self.inner.download.is_some()
    }

    /// Whether the component exports `refresh` (1.4.0, #2101). A source of
    /// one that does not answers *not offered* for every id, and its
    /// descriptor declares no `Capability::Refresh` whatever the component
    /// says.
    #[must_use]
    pub fn refreshes(&self) -> bool {
        self.inner.refresh.is_some()
    }

    /// Whether the component exports the views handed the payload the
    /// mirror holds (`payload-views`, 1.11.0, #2808). A source of one that
    /// does not is asked `view`, `views.view-with-standing` and
    /// `page-views.page-view` in their place, and never sees the payload.
    #[must_use]
    pub fn views_with_payload(&self) -> bool {
        self.inner.families.payloads.views()
    }

    /// Whether the component exports the page view handed the shown item's
    /// children (`payload-items.page-view-with-items`, 1.16.0, #2937). A
    /// source of one that does not is asked `page-view-with-payload` in its
    /// place, and never sees the children.
    #[must_use]
    pub fn views_with_items(&self) -> bool {
        self.inner.families.payloads.items()
    }

    /// Whether the component exports the backfill handed the position it
    /// discards (`backfill.sync-anew`, 1.12.0, #2821). A source of one that
    /// does not is asked `source.sync` with no cursor in its place, and
    /// never sees the position.
    #[must_use]
    pub fn syncs_anew(&self) -> bool {
        self.inner.families.payloads.sync_anew().is_some()
    }

    /// Whether the component draws its page's rail handed the mirror's
    /// counts (`rail-counts.rail-draw-with-counts`, 1.12.0, #2826). A
    /// source of one that does not is asked `page-draws.rail-draw` with the
    /// records alone.
    #[must_use]
    pub fn draws_rail_with_counts(&self) -> bool {
        self.inner.families.pages.draws_rail_with_counts()
    }

    /// Whether the component draws a page's list handed the mirror's
    /// counts (`page-counts.page-draw-with-counts`, 1.20.0, #3060). A
    /// source of one that does not is asked `page-draws.page-draw` with the
    /// records alone.
    #[must_use]
    pub fn draws_lists_with_counts(&self) -> bool {
        self.inner.families.pages.draws_lists_with_counts()
    }

    /// Whether the component reads loose files (`loose-files.loose-bytes`,
    /// 1.13.0, #2842). A source of one that does not reads none, and its
    /// views name none.
    #[must_use]
    pub fn reads_loose_files(&self) -> bool {
        self.inner.families.byte_reads.reads_loose_files()
    }

    /// Whether the host reads the descriptor's `web_sign_in` (1.7.0,
    /// ADR-0050): where the source's own website shows its sign-in form, so
    /// a saved web sign-in is filled there by itself. A component built
    /// against an older minor has it dropped, and its site offers *Fill
    /// sign-in* alone.
    #[must_use]
    pub fn declares_web_sign_in(&self) -> bool {
        reads_web_sign_in(&self.inner.version)
    }

    /// Whether the host reads the descriptor's `web_links` (1.7.0, ux30):
    /// where the source's own website shows an item of a kind, and its front
    /// page. A component built against an older minor has them dropped, and
    /// its site opens at its base URL.
    #[must_use]
    pub fn declares_web_links(&self) -> bool {
        reads_web_sign_in(&self.inner.version)
    }

    /// Whether the component exports a ticket's fields (1.6.0, ADR-0054).
    /// One that does not reads its tickets' fields as text in knobas.
    #[must_use]
    pub fn edits_tickets(&self) -> bool {
        self.inner.ticket_fields.is_some()
    }

    /// Whether the component exports the docs projection (1.5.0, #2442).
    /// One that does not draws no page, and install refuses its wiki claim
    /// ([`manifest::check`]).
    #[must_use]
    pub fn projects(&self) -> bool {
        self.inner.project.is_some()
    }

    /// The docs projection (1.5.0, #2442, ADR-0040): the record of entity
    /// kind `kind` whose mirrored payload is `payload`, drawn as a docs page
    /// by the component, as a built-in adapter's `DocProjection` draws it.
    ///
    /// `None` for a component that exports no projection, a kind it draws
    /// no page for, and a call that fails: a trap, the deadline, the memory
    /// cap, or an answer that does not decode. The failure is logged and
    /// the page draws as the source's failure. The call is granted no HTTP
    /// capability. What knobas fills at read time is cleared from the
    /// answer, and a URL embed of a scheme the shell does not frame is a
    /// placeholder ([`source::project`]).
    ///
    /// Blocks while the component runs on the shared WASM runtime, as
    /// [`Self::build`] does, so it may be called from inside a runtime.
    #[must_use]
    pub fn project(
        &self,
        kind: &str,
        payload: &serde_json::Value,
    ) -> Option<knobas_source::docs::DocContent> {
        if !self.projects() {
            return None;
        }
        self.inner
            .projected
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let adapter = self.clone();
        let kind = kind.to_owned();
        let payload = convert::to_json(payload);
        block_on(async move { source::project(&adapter, &kind, &payload).await })
    }

    /// How many docs projection calls [`Self::project`] has made since the
    /// adapter loaded, every clone of it counted together: what a test of
    /// a read that must draw no page counts (#2654).
    #[must_use]
    pub fn projections(&self) -> u64 {
        self.inner
            .projected
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    /// The docs section edit (1.5.0, #2443), a built-in adapter's
    /// `DocWrites::edit_section` made by the component: section `number` of
    /// the record whose mirrored payload is `payload`, its body replaced
    /// with `text` in the source's markup, or why the section is refused.
    /// The answer is queued as an `UpdatePage`, which [`Source::write`]
    /// performs.
    ///
    /// `None` for a component that exports no docs, and for a call that
    /// fails, as [`Self::project`] does: a trap, the deadline, the memory
    /// cap. The failure is logged. Called as the projection is, with no
    /// HTTP capability and a deadline of at most
    /// [`limits::PROJECTION_DEADLINE`], blocking on the shared WASM runtime.
    #[must_use]
    pub fn edit_section(
        &self,
        kind: &str,
        payload: &serde_json::Value,
        number: u32,
        text: &str,
    ) -> Option<Result<knobas_source::docs::SectionEdit, knobas_source::docs::EditRefused>> {
        self.projects()
            .then(|| {
                let adapter = self.clone();
                let kind = kind.to_owned();
                let payload = convert::to_json(payload);
                let text = text.to_owned();
                block_on(async move {
                    source::edit_section(&adapter, &kind, &payload, number, &text).await
                })
            })
            .flatten()
    }

    /// A new page's body from the editor's plain text in the source's
    /// markup (1.5.0, #2443), a built-in adapter's
    /// `DocWrites::body_from_text` made by the component, queued as a
    /// `CreatePage`. `None` as [`Self::edit_section`] is.
    #[must_use]
    pub fn body_from_text(&self, text: &str) -> Option<String> {
        self.projects()
            .then(|| {
                let adapter = self.clone();
                let text = text.to_owned();
                block_on(async move { source::body_from_text(&adapter, &text).await })
            })
            .flatten()
    }

    /// The interface version the component is built against.
    #[must_use]
    pub fn version(&self) -> Version {
        self.inner.version
    }

    /// Whether this adapter's load compiled its component or read back the
    /// form an earlier load kept ([`Self::from_bytes_kept`]).
    #[must_use]
    pub fn compiled(&self) -> Compiled {
        self.inner.compiled
    }

    /// The descriptor template: the component's descriptor for an instance
    /// whose id is its adapter kind, as a compiled-in adapter's
    /// `descriptor_template` is.
    #[must_use]
    pub fn template(&self) -> SourceDescriptor {
        self.inner.template.clone()
    }

    /// The template as this adapter's sources are built (#2670): without
    /// the passwords role where the adapter does not hold its permission, as
    /// [`Self::build`] takes it out of each source's descriptor. What a
    /// reader's pages take an adapter's roles and offers from; install's
    /// checks read [`Self::template`], which keeps what the component claims.
    #[must_use]
    pub fn held_template(&self) -> SourceDescriptor {
        let mut descriptor = self.template();
        family::passwords::withhold(self, &mut descriptor);
        descriptor
    }

    /// A source of this adapter, from a configured instance: the registry's
    /// `build`. The component's descriptor is read once, here.
    ///
    /// Its policy is set here too: the manifest's hosts resolved over the
    /// instance's address and declared config, and its credential.
    ///
    /// # Errors
    ///
    /// [`SourceError::Protocol`] for an instance of another kind, an id that
    /// is not a usable instance id, a credential the host cannot attach
    /// ([`net::Policy::for_source`]), or a component whose descriptor does
    /// not decode or does not name the instance it was given.
    pub fn build(&self, instance: SourceInstance) -> Result<Box<dyn Source>, SourceError> {
        if instance.kind != self.kind() {
            return Err(SourceError::protocol(format!(
                "the external adapter {:?} cannot build an instance of kind {:?}",
                self.kind(),
                instance.kind
            )));
        }
        knobas_source::instance::validate_instance_id(&instance.id)
            .map_err(|error| SourceError::protocol(error.to_string()))?;
        let signs_itself = self.holds(permission::Permission::Credential);
        let template_spelling = self.inner.template.credential_spelling.as_ref();
        let policy = Arc::new(net::Policy::for_source(
            &instance,
            &self.hosts,
            &self.inner.template,
            template_spelling,
            signs_itself,
        )?);
        let kept = self.slots.kept(
            &instance.id,
            // The permissions it holds count: a switched one rebuilds the
            // sources (#2660), and they start with an empty store.
            family::memory::fingerprint(
                &instance,
                &self
                    .permissions
                    .iter()
                    .map(|permission| permission.id())
                    .collect::<Vec<_>>(),
            ),
            self.limits.kept_bytes(),
        );
        let mut wit_instance = convert::instance(&instance);
        wit_instance.config =
            rate::for_component(&instance.config, self.inner.rate_keys).to_string();
        let adapter = self.clone();
        let instance_for_desc = wit_instance.clone();
        let policy_for_desc = Arc::clone(&policy);
        let mut descriptor = block_on(async move {
            source::descriptor(&adapter, instance_for_desc, policy_for_desc).await
        })?;
        family::passwords::withhold(self, &mut descriptor);
        if descriptor.id != instance.id || descriptor.adapter_kind != instance.kind {
            return Err(SourceError::protocol(format!(
                "the external adapter {:?} described itself as {:?} of kind {:?} when built as \
                 {:?}",
                self.kind(),
                descriptor.id,
                descriptor.adapter_kind,
                instance.id
            )));
        }
        // The instance's own spelling, where it says another than the
        // template's (#2662): the descriptor call above saw the template's.
        let policy = if descriptor.credential_spelling.as_ref() == template_spelling {
            policy
        } else {
            Arc::new(net::Policy::for_source(
                &instance,
                &self.hosts,
                &self.inner.template,
                descriptor.credential_spelling.as_ref(),
                signs_itself,
            )?)
        };
        rate::offer(&mut descriptor.config_schema);
        let origin = Arc::new(family::follow_up::Origin::new(
            self,
            wit_instance.clone(),
            Arc::clone(&policy),
            kept,
        ));
        Ok(Box::new(WasmSource::new(
            self.clone(),
            wit_instance,
            descriptor,
            policy,
            origin,
        )))
    }

    fn describe(&self, id: &str, kind: &str) -> Result<SourceDescriptor, SourceError> {
        let adapter = self.clone();
        let instance = wit::Instance {
            id: id.to_owned(),
            kind: kind.to_owned(),
            display_name: id.to_owned(),
            base_url: String::new(),
            config: "{}".to_owned(),
        };
        let policy = Arc::new(net::Policy::none(id));
        block_on(async move { source::descriptor(&adapter, instance, policy).await })
    }
}

/// Which version of `knobas:adapter/source` the component exports.
fn interface_version(engine: &Engine, component: &Component) -> Result<Version, LoadError> {
    let ty = component.component_type();
    let mut found = None;
    for (name, item) in ty.exports(engine) {
        let Some(rest) = name.strip_prefix(SOURCE_EXPORT) else {
            continue;
        };
        if !matches!(item.ty, ComponentItem::ComponentInstance(_)) {
            continue;
        }
        let version = rest
            .strip_prefix('@')
            .and_then(Version::parse)
            .ok_or_else(|| LoadError::NotAComponent(format!("export {name:?} names no version")))?;
        found = Some(version);
    }
    found.ok_or(LoadError::NoSource)
}

/// A descriptor that holds nothing, for the moment between compiling a
/// component and reading its own.
fn placeholder_descriptor() -> SourceDescriptor {
    serde_json::from_value(serde_json::json!({
        "id": PROBE_ID,
        "adapter_kind": PROBE_ID,
        "name": PROBE_ID,
        "capabilities": [],
        "adapter_version": "",
        "auth_methods": [],
        "write_ops": [],
        "entity_kinds": [],
        "config_schema": {},
    }))
    .expect("a descriptor with every required field decodes")
}

/// Shared multi-threaded Tokio runtime for synchronous WASM host calls
/// (`page_draw`, `rail_draw`, `project`, `build`, `descriptor`), avoiding
/// per-call OS thread and Tokio reactor creation.
static WASM_RT: std::sync::LazyLock<tokio::runtime::Runtime> = std::sync::LazyLock::new(|| {
    let workers = std::thread::available_parallelism()
        .map_or(4, std::num::NonZeroUsize::get)
        .clamp(4, 8);
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(workers)
        .thread_name("knobas-wasm-rt")
        .enable_all()
        .build()
        .expect("the shared WASM runtime builds")
});

/// Run `future` to completion on the shared WASM runtime, so a synchronous SPI
/// call (`page_draw`, `rail_draw`, `project`, `build`, `descriptor`) can reach
/// the component from anywhere — plain OS threads, `spawn_blocking`, or inside
/// a Tokio runtime that would refuse a nested `block_on` — without spawning an
/// OS thread or building a Tokio runtime per call.
pub(crate) fn block_on<F>(future: F) -> F::Output
where
    F: std::future::Future + Send + 'static,
    F::Output: Send + 'static,
{
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let handle = WASM_RT.spawn(async move {
        let output = future.await;
        let _ = tx.send(output);
    });
    match rx.recv() {
        Ok(output) => output,
        Err(_) => {
            // The task ended without sending (almost certainly a panic).
            // Await the JoinHandle on WASM_RT so we never call `Handle::block_on`
            // on the caller's thread, which may itself be a Tokio worker.
            let (err_tx, err_rx) = std::sync::mpsc::sync_channel(1);
            WASM_RT.spawn(async move {
                let _ = err_tx.send(handle.await);
            });
            match err_rx.recv() {
                Ok(Err(err)) if err.is_panic() => std::panic::resume_unwind(err.into_panic()),
                Ok(Err(err)) => panic!("WASM runtime task did not complete: {err}"),
                Ok(Ok(())) => panic!("WASM runtime task completed without sending a result"),
                Err(_) => panic!("shared WASM runtime shut down before task completed"),
            }
        }
    }
}

/// What one call's store holds.
pub(crate) struct HostState {
    wasi: WasiCtx,
    http: wasmtime_wasi_http::WasiHttpCtx,
    hooks: net::Hooks,
    table: ResourceTable,
    memory: limits::MemoryCap,
    sink: source::SinkSlot,
    download: source::DownloadSlot,
    /// Where a byte read's bytes go (#2672); none for every other call.
    bytes: family::byte_reads::ByteSlot,
    /// What a tree read's `held-trees` asks (#2675); none for every other
    /// call.
    trees: family::code_reads::HeldSlot,
    /// The instance id, for the component's log lines.
    source_id: String,
    /// What the component may still write to the log.
    log: limits::LogBudget,
    /// The kept memory of the source the call runs for (#2665); none for a
    /// call that runs for no source.
    kept: Option<Arc<family::memory::Kept>>,
    /// The notes the call leaves for follow-ups (#2666).
    notes: family::follow_up::Notes,
    /// The permissions its adapter holds, for the `permissions` import.
    permissions: Arc<[permission::Permission]>,
    /// The call reads or writes a protected value (#2668, ADR-0065 *The two
    /// permissions*): every log line the component writes is dropped, and
    /// only their number is written.
    quiet: bool,
    /// The lines dropped while `quiet`.
    quieted: u64,
}

impl Drop for HostState {
    /// The call is over, however it ended: its notes go to the follow-up
    /// runtime (#2666).
    fn drop(&mut self) {
        self.report_dropped_log_lines();
        self.notes.dispatch(&self.source_id);
        if self.quieted > 0 {
            tracing::info!(
                source = self.source_id.as_str(),
                "the external adapter wrote {} log lines while it read or wrote a protected value; \
                 they were dropped",
                self.quieted,
            );
        }
    }
}

impl HostState {
    fn new(
        source_id: String,
        sink: source::SinkSlot,
        policy: Arc<net::Policy>,
        limits: limits::Limits,
        permissions: Arc<[permission::Permission]>,
    ) -> Self {
        Self {
            // Nothing in it: no preopened directory, no environment, no
            // argument, stdio to nowhere, and the defaults refuse every
            // socket address and every name lookup.
            wasi: WasiCtx::builder().build(),
            http: wasmtime_wasi_http::WasiHttpCtx::new(),
            hooks: net::Hooks::new(policy, limits),
            table: ResourceTable::new(),
            memory: limits::MemoryCap::new(limits),
            sink,
            download: source::DownloadSlot::none(),
            bytes: family::byte_reads::ByteSlot::none(),
            trees: family::code_reads::HeldSlot::none(),
            source_id,
            log: limits::LogBudget::new(std::time::Instant::now()),
            kept: None,
            notes: family::follow_up::Notes::default(),
            permissions,
            quiet: false,
            quieted: 0,
        }
    }

    /// Make this a call that reads or writes a protected value (#2668,
    /// ADR-0065 *The two permissions*): every log line it writes is
    /// dropped, none of its requests is sent twice, and it leaves no
    /// follow-up. Every secret call, a secret read, a password write, an
    /// entry's attachment read or save (#2673), is set up here.
    pub(crate) fn protected(&mut self) {
        self.quiet = true;
        self.hooks.send_once();
        self.notes.secret();
    }

    /// Run the call for the source `origin`: its kept memory, and notes
    /// that lead to its follow-ups.
    pub(crate) fn runs_for(&mut self, origin: &Arc<family::follow_up::Origin>) {
        self.kept = Some(Arc::clone(&origin.kept));
        self.notes = family::follow_up::Notes::call(origin);
    }

    /// Say how many of the component's log lines were dropped since this
    /// was last said.
    pub(crate) fn report_dropped_log_lines(&mut self) {
        let dropped = self.log.take_dropped();
        if dropped > 0 {
            tracing::warn!(
                source = self.source_id.as_str(),
                "the external adapter wrote {dropped} more log lines than the host writes \
                 ({} a call, then one each {:?}); they were dropped",
                limits::LOG_BURST,
                limits::LOG_REFILL,
            );
        }
    }
}

impl WasiView for HostState {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView {
            ctx: &mut self.wasi,
            table: &mut self.table,
        }
    }
}

impl wasmtime_wasi_http::WasiHttpView for HostState {
    fn http(&mut self) -> wasmtime_wasi_http::WasiHttpCtxView<'_> {
        wasmtime_wasi_http::WasiHttpCtxView {
            ctx: &mut self.http,
            table: &mut self.table,
            hooks: &mut self.hooks,
        }
    }
}

fn new_store(
    adapter: &WasmAdapter,
    source_id: &str,
    sink: source::SinkSlot,
    policy: Arc<net::Policy>,
) -> Store<HostState> {
    let mut store = Store::new(
        &adapter.inner.engine,
        HostState::new(
            source_id.to_owned(),
            sink,
            policy,
            adapter.limits,
            Arc::clone(&adapter.permissions),
        ),
    );
    store.limiter(|state| &mut state.memory);
    // Yield at every tick, so the deadline (`limits::bounded`) can drop a
    // call whose WASM never returns to the executor on its own.
    store.set_epoch_deadline(1);
    store.epoch_deadline_callback(|_| Ok(wasmtime::UpdateDeadline::Yield(1)));
    store
}

/// Whether a component built against `version` has its descriptor's
/// `web_sign_in` and `web_links` read: 1.7.0 and every later minor, and any
/// later major.
fn reads_web_sign_in(version: &Version) -> bool {
    !version.before(WEB_SIGN_IN_FROM)
}

/// Where `just wasm-fixture` writes the fixture component, or
/// `KNOBAS_WASM_FIXTURE` when that names another file. For tests: the
/// fixture is a test adapter and nothing ships it, hence `test-util`.
///
/// **Built here when it is missing or stale** (the final suite, 2026-11-22):
/// a plain `cargo test -p knobas-app` in a fresh clone failed 61 tests until
/// `just wasm-fixture` had run, and so did every copy `cargo mutants` makes,
/// since a copy has no `target`. [`build_fixture`] does what the recipe does.
/// A stale one matters as much as a missing one (#2442): a test on a stale
/// fixture can pass without seeing what the fixture now does, as a mutant once
/// survived that way.
#[cfg(feature = "test-util")]
#[must_use]
pub fn fixture_component() -> std::path::PathBuf {
    std::env::var_os("KNOBAS_WASM_FIXTURE").map_or_else(
        || {
            let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../target/wasm32-wasip2/release/knobas_wasm_fixture.wasm");
            if fixture_stale(&path).is_some() {
                build_fixture(&path);
            }
            path
        },
        std::path::PathBuf::from,
    )
}

/// Why the component at `path` needs building: it is missing, or a source it
/// was built from (read from the dep-info file cargo writes beside it, the WIT
/// included) is newer. `None` when it is fresh.
#[cfg(feature = "test-util")]
fn fixture_stale(path: &Path) -> Option<String> {
    let modified = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    let Some(built) = modified(path) else {
        return Some("it is not there".to_owned());
    };
    let Ok(dep_info) = std::fs::read_to_string(path.with_extension("d")) else {
        return Some("its dep-info is not there".to_owned());
    };
    let (_, sources) = dep_info.lines().next().and_then(|l| l.split_once(": "))?;
    sources
        .split_whitespace()
        .map(Path::new)
        .find(|source| modified(source).is_some_and(|changed| changed > built))
        .map(|source| format!("{} is newer", source.display()))
}

/// The variants `just wasm-fixture` builds, in its order, each kept beside
/// the current one under its feature's name; the current one last.
#[cfg(feature = "test-util")]
const FIXTURE_VARIANTS: [Option<&str>; 20] = [
    Some("v1_0"),
    Some("v1_3"),
    Some("v1_5"),
    Some("v1_6"),
    Some("v1_7"),
    Some("v1_8"),
    Some("v1_9"),
    Some("v1_10"),
    Some("v1_11"),
    Some("v1_12"),
    Some("v1_13"),
    Some("v1_14"),
    Some("v1_15"),
    Some("v1_16"),
    Some("v1_17"),
    Some("v1_18"),
    Some("v1_19"),
    Some("v1_20"),
    Some("v1_21"),
    None,
];

/// Build the fixture component and its older-world variants into `path`'s
/// folder, as `just wasm-fixture` does, once across every test thread and
/// binary: a file lock beside it, and a second look once it is held.
///
/// In a target folder of its own (`target/wasm-fixture`), then copied: the
/// `cargo test` that runs this holds its own target folder's lock, and a
/// build there would wait on it for ever.
///
/// # Panics
/// When cargo cannot build it: the tests that load it cannot go on.
#[cfg(feature = "test-util")]
fn build_fixture(path: &Path) {
    static BUILT: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _thread = BUILT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let folder = path.parent().expect("the fixture's folder");
    std::fs::create_dir_all(folder).expect("the fixture's folder can be made");
    let lock = std::fs::File::create(folder.join("knobas_wasm_fixture.lock"))
        .expect("the fixture's lock file");
    lock.lock().expect("the fixture's lock");
    let Some(why) = fixture_stale(path) else {
        return;
    };
    eprintln!("knobas-wasm-host: building the fixture component ({why})");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let own = root.join("target/wasm-fixture");
    let built = own.join("wasm32-wasip2/release/knobas_wasm_fixture");
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    for feature in FIXTURE_VARIANTS {
        let mut command = std::process::Command::new(&cargo);
        command
            .current_dir(&root)
            .env("CARGO_TARGET_DIR", &own)
            .args([
                "build",
                "-p",
                "knobas-wasm-fixture",
                "--target",
                "wasm32-wasip2",
            ])
            .args(["--release", "--quiet"]);
        if let Some(feature) = feature {
            command.args(["--features", feature]);
        }
        let status = command.status().expect("cargo runs");
        assert!(
            status.success(),
            "cargo could not build the fixture component ({feature:?})"
        );
        let name = feature.map_or_else(
            || "knobas_wasm_fixture".to_owned(),
            |feature| format!("knobas_wasm_fixture_{feature}"),
        );
        std::fs::copy(
            built.with_extension("wasm"),
            folder.join(format!("{name}.wasm")),
        )
        .expect("copy the built fixture");
        if feature.is_none() {
            std::fs::copy(built.with_extension("d"), path.with_extension("d"))
                .expect("copy the fixture's dep-info");
        }
    }
}

/// The fixture built against the frozen 1.5.0 world, the minor before a
/// ticket's fields, which `just wasm-fixture` keeps beside
/// [`fixture_component`] (ADR-0054).
#[cfg(feature = "test-util")]
#[must_use]
pub fn fixture_component_v1_5() -> std::path::PathBuf {
    let current = fixture_component();
    current.with_file_name("knobas_wasm_fixture_v1_5.wasm")
}

/// The fixture built against the frozen 1.6.0 world, the minor before the
/// descriptor's `web_sign_in` is read, which `just wasm-fixture` keeps beside
/// [`fixture_component`] (ADR-0050, ux30).
#[cfg(feature = "test-util")]
#[must_use]
pub fn fixture_component_v1_6() -> std::path::PathBuf {
    let current = fixture_component();
    current.with_file_name("knobas_wasm_fixture_v1_6.wasm")
}

/// The fixture built against the frozen 1.7.0 world, the minor before the
/// families of spec #2638, which `just wasm-fixture` keeps beside
/// [`fixture_component`] (#2648).
#[cfg(feature = "test-util")]
#[must_use]
pub fn fixture_component_v1_7() -> std::path::PathBuf {
    let current = fixture_component();
    current.with_file_name("knobas_wasm_fixture_v1_7.wasm")
}

/// The fixture built against the frozen 1.8.0 world, the minor before the
/// pages family of spec #2719, which `just wasm-fixture` keeps beside
/// [`fixture_component`] (#2721).
#[cfg(feature = "test-util")]
#[must_use]
pub fn fixture_component_v1_8() -> std::path::PathBuf {
    let current = fixture_component();
    current.with_file_name("knobas_wasm_fixture_v1_8.wasm")
}

/// The fixture built against the frozen 1.9.0 world, the minor before the
/// payloads family of #2778, which `just wasm-fixture` keeps beside
/// [`fixture_component`].
#[cfg(feature = "test-util")]
#[must_use]
pub fn fixture_component_v1_9() -> std::path::PathBuf {
    let current = fixture_component();
    current.with_file_name("knobas_wasm_fixture_v1_9.wasm")
}

/// The fixture built against the frozen 1.10.0 world, the minor before the
/// blocks and action fields of spec #2784, which `just wasm-fixture` keeps
/// beside [`fixture_component`] (#2787).
#[cfg(feature = "test-util")]
#[must_use]
pub fn fixture_component_v1_10() -> std::path::PathBuf {
    let current = fixture_component();
    current.with_file_name("knobas_wasm_fixture_v1_10.wasm")
}

/// The fixture built against the frozen 1.11.0 world, released in
/// v3.4.0-rc3, which `just wasm-fixture` keeps beside
/// [`fixture_component`] (#2825).
#[cfg(feature = "test-util")]
#[must_use]
pub fn fixture_component_v1_11() -> std::path::PathBuf {
    let current = fixture_component();
    current.with_file_name("knobas_wasm_fixture_v1_11.wasm")
}

/// The fixture built against the frozen 1.12.0 world, released in
/// v3.4.0-rc4, which `just wasm-fixture` keeps beside
/// [`fixture_component`] (#2839).
#[cfg(feature = "test-util")]
#[must_use]
pub fn fixture_component_v1_12() -> std::path::PathBuf {
    let current = fixture_component();
    current.with_file_name("knobas_wasm_fixture_v1_12.wasm")
}

/// The fixture built against the frozen 1.13.0 world, released in
/// v3.4.0-rc5, which `just wasm-fixture` keeps beside
/// [`fixture_component`] (#2858).
#[cfg(feature = "test-util")]
#[must_use]
pub fn fixture_component_v1_13() -> std::path::PathBuf {
    let current = fixture_component();
    current.with_file_name("knobas_wasm_fixture_v1_13.wasm")
}

/// The fixture built against the frozen 1.14.0 world, released in
/// v3.4.0-rc6, which `just wasm-fixture` keeps beside
/// [`fixture_component`] (#2871).
#[cfg(feature = "test-util")]
#[must_use]
pub fn fixture_component_v1_14() -> std::path::PathBuf {
    let current = fixture_component();
    current.with_file_name("knobas_wasm_fixture_v1_14.wasm")
}

/// The fixture built against the frozen 1.15.0 world, released in
/// v3.4.0-rc7, which `just wasm-fixture` keeps beside
/// [`fixture_component`] (#2937).
#[cfg(feature = "test-util")]
#[must_use]
pub fn fixture_component_v1_15() -> std::path::PathBuf {
    let current = fixture_component();
    current.with_file_name("knobas_wasm_fixture_v1_15.wasm")
}

/// The fixture built against the frozen 1.16.0 world, released in
/// v3.4.0-rc8, which `just wasm-fixture` keeps beside
/// [`fixture_component`] (#2935).
#[cfg(feature = "test-util")]
#[must_use]
pub fn fixture_component_v1_16() -> std::path::PathBuf {
    let current = fixture_component();
    current.with_file_name("knobas_wasm_fixture_v1_16.wasm")
}

/// The fixture built against the frozen 1.17.0 world, released in
/// v3.4.0-rc10 and rc11, which `just wasm-fixture` keeps beside
/// [`fixture_component`] (#3019).
#[cfg(feature = "test-util")]
#[must_use]
pub fn fixture_component_v1_17() -> std::path::PathBuf {
    let current = fixture_component();
    current.with_file_name("knobas_wasm_fixture_v1_17.wasm")
}

/// The fixture built against the frozen 1.18.0 world, released in
/// v3.4.0-rc12 through rc15, which `just wasm-fixture` keeps beside
/// [`fixture_component`] (#3039).
#[cfg(feature = "test-util")]
#[must_use]
pub fn fixture_component_v1_18() -> std::path::PathBuf {
    let current = fixture_component();
    current.with_file_name("knobas_wasm_fixture_v1_18.wasm")
}

/// The fixture built against the frozen 1.19.0 world, released in
/// v3.4.0-rc16 and rc17, which `just wasm-fixture` keeps beside
/// [`fixture_component`] (#3050).
#[cfg(feature = "test-util")]
#[must_use]
pub fn fixture_component_v1_19() -> std::path::PathBuf {
    let current = fixture_component();
    current.with_file_name("knobas_wasm_fixture_v1_19.wasm")
}

/// The fixture built against the frozen 1.20.0 world, released in
/// v3.4.0-rc18, which `just wasm-fixture` keeps beside
/// [`fixture_component`] (#2855).
#[cfg(feature = "test-util")]
#[must_use]
pub fn fixture_component_v1_20() -> std::path::PathBuf {
    let current = fixture_component();
    current.with_file_name("knobas_wasm_fixture_v1_20.wasm")
}

/// The fixture built against the frozen 1.21.0 world, released in
/// v3.4.0-rc19, which `just wasm-fixture` keeps beside
/// [`fixture_component`] (#3145).
#[cfg(feature = "test-util")]
#[must_use]
pub fn fixture_component_v1_21() -> std::path::PathBuf {
    let current = fixture_component();
    current.with_file_name("knobas_wasm_fixture_v1_21.wasm")
}

/// The fixture built against the frozen 1.0.0 world, which `just
/// wasm-fixture` keeps beside [`fixture_component`] (#1205).
#[cfg(feature = "test-util")]
#[must_use]
pub fn fixture_component_v1_0() -> std::path::PathBuf {
    let current = fixture_component();
    current.with_file_name("knobas_wasm_fixture_v1_0.wasm")
}

/// The fixture's bytes with every occurrence of `from` replaced by `to`,
/// which is as long, so every offset in the component stays where it was:
/// a component that differs from the fixture in one name or one string
/// (#2442). An export's name is spelt in several sections, and renaming it
/// everywhere keeps the component whole. Panics when `from` does not occur.
#[cfg(feature = "test-util")]
#[must_use]
pub fn patched_fixture(from: &str, to: &str) -> Vec<u8> {
    assert_eq!(from.len(), to.len(), "a patch keeps the length");
    let mut bytes =
        std::fs::read(fixture_component()).expect("`just wasm-fixture` builds the fixture");
    let mut found = 0;
    let mut at = 0;
    while let Some(offset) = bytes[at..]
        .windows(from.len())
        .position(|w| w == from.as_bytes())
    {
        let start = at + offset;
        bytes[start..start + to.len()].copy_from_slice(to.as_bytes());
        found += 1;
        at = start + to.len();
    }
    assert!(found > 0, "{from:?} must occur in the component");
    bytes
}

/// The fixture built against the frozen 1.3.0 world, the minor before
/// `refresh`, which `just wasm-fixture` keeps beside [`fixture_component`]
/// (#2101).
#[cfg(feature = "test-util")]
#[must_use]
pub fn fixture_component_v1_3() -> std::path::PathBuf {
    let current = fixture_component();
    current.with_file_name("knobas_wasm_fixture_v1_3.wasm")
}

/// The fixture component, loaded; panics naming the recipe that builds it.
///
/// Compiled once per test binary and cloned after: a compile is most of
/// what a test of the fixture costs. A clone shares nothing a call can
/// change: each call has a store of its own, and each caller gets kept
/// memory of its own (#2665), as a fresh load would.
#[cfg(feature = "test-util")]
#[must_use]
pub fn load_fixture() -> WasmAdapter {
    load_fixture_at(&fixture_component())
}

/// The fixture component built at `path` (one of the `fixture_component*`
/// builds, an older world's included), compiled once per test binary and
/// cloned after, as [`load_fixture`] is: each older world used to be
/// compiled again by every test that loaded it. Each path has a cell of its
/// own, so two worlds compile side by side.
#[cfg(feature = "test-util")]
#[must_use]
pub fn load_fixture_at(path: &Path) -> WasmAdapter {
    type Cell = Arc<std::sync::OnceLock<WasmAdapter>>;
    static LOADED: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<std::path::PathBuf, Cell>>,
    > = std::sync::OnceLock::new();
    let cell = Arc::clone(
        LOADED
            .get_or_init(Default::default)
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .entry(path.to_owned())
            .or_default(),
    );
    cell.get_or_init(|| {
        WasmAdapter::load(path).unwrap_or_else(|e| {
            panic!(
                "the fixture component at {} does not load ({e}); `just wasm-fixture` \
                 builds it",
                path.display()
            )
        })
    })
    .clone()
    .with_fresh_memory()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A version is before another by its major, then its minor; the patch
    /// does not count, and a later major is before no 1.x.
    #[test]
    fn a_version_is_before_another_by_major_then_minor() {
        let v = |major, minor, patch| Version {
            major,
            minor,
            patch,
        };
        assert!(v(1, 7, 9).before(FAMILIES_FROM));
        assert!(v(1, 0, 0).before(FAMILIES_FROM));
        assert!(!v(1, 8, 0).before(FAMILIES_FROM));
        assert!(!v(1, 8, 3).before(v(1, 8, 5)));
        assert!(!v(1, 9, 0).before(FAMILIES_FROM));
        assert!(!v(2, 0, 0).before(FAMILIES_FROM));
        assert!(v(1, 9, 0).before(v(2, 0, 0)));
    }

    /// The web sign-in pages are read from 1.7.0 on, and from any later
    /// major whatever its minor.
    #[test]
    fn web_sign_in_is_read_from_1_7_and_every_later_major() {
        let at = |major, minor| {
            reads_web_sign_in(&Version {
                major,
                minor,
                patch: 0,
            })
        };
        assert!(!at(1, 6) && !at(1, 0));
        assert!(at(1, 7) && at(1, 8));
        assert!(at(2, 0) && at(3, 1));
    }

    /// A component exporting `interface` with one function `function`, or
    /// with none when `interface` is `None`; `knobas:adapter/source@1.0.0`
    /// beside it either way.
    fn component(interface: Option<&str>, function: &str) -> Component {
        let optional = interface.map_or(String::new(), |name| {
            format!(
                r#"(core module $m (func (export "f")))
                   (core instance $i (instantiate $m))
                   (func $f (canon lift (core func $i "f")))
                   (instance $q (export "{function}" (func $f)))
                   (export "{name}" (instance $q))"#
            )
        });
        let text = format!(
            r#"(component
                 (instance $source)
                 (export "knobas:adapter/source@1.0.0" (instance $source))
                 {optional})"#
        );
        Component::new(&Engine::default(), wat::parse_str(text).unwrap()).unwrap()
    }

    fn translates(interface: Option<&str>) -> bool {
        optional_export(
            &component(interface, "translate-query"),
            QUERY_EXPORT,
            "translate-query",
        )
        .unwrap()
        .is_some()
    }

    #[test]
    fn the_optional_read_is_found_on_any_1_x_that_exports_it_and_on_nothing_else() {
        assert!(translates(Some("knobas:adapter/query@1.2.0")));
        assert!(
            translates(Some("knobas:adapter/query@1.4.2")),
            "a newer 1.x"
        );
        assert!(!translates(None), "a 1.0.0 component has no query");
        assert!(
            !translates(Some("knobas:adapter/query@2.0.0")),
            "another major"
        );
        assert!(
            !translates(Some("knobas:adapter/queries@1.2.0")),
            "another interface"
        );
    }

    #[test]
    fn an_optional_interface_without_its_function_is_refused() {
        let built = component(Some("knobas:adapter/query@1.2.0"), "translate");
        let error = optional_export(&built, QUERY_EXPORT, "translate-query").unwrap_err();
        assert_eq!(
            error.to_string(),
            LoadError::Link("knobas:adapter/query exports no translate-query".into()).to_string()
        );
    }

    #[test]
    fn block_on_works_from_plain_os_thread_tokio_worker_and_spawn_blocking() {
        // Plain OS thread (current test thread and a fresh thread).
        assert_eq!(
            block_on(async {
                tokio::task::yield_now().await;
                42usize
            }),
            42
        );
        let from_thread = std::thread::spawn(|| {
            block_on(async {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                "os-thread"
            })
        })
        .join()
        .unwrap();
        assert_eq!(from_thread, "os-thread");

        // Inside a Tokio multi-thread runtime: both directly on an async worker
        // and from `spawn_blocking`.
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let worker = tokio::spawn(async {
                block_on(async {
                    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                    "tokio-worker"
                })
            })
            .await
            .unwrap();
            assert_eq!(worker, "tokio-worker");

            let blocking = tokio::task::spawn_blocking(|| {
                block_on(async {
                    tokio::task::yield_now().await;
                    "spawn-blocking"
                })
            })
            .await
            .unwrap();
            assert_eq!(blocking, "spawn-blocking");
        });
    }

    #[test]
    fn block_on_propagates_panics_from_plain_thread_and_tokio_worker() {
        let panic_message = |res: std::thread::Result<()>| -> Option<String> {
            let err = res.expect_err("block_on must propagate panic");
            err.downcast_ref::<&str>()
                .map(|s| (*s).to_owned())
                .or_else(|| err.downcast_ref::<String>().cloned())
        };

        let os = std::panic::catch_unwind(|| {
            block_on(async {
                tokio::task::yield_now().await;
                panic!("boom-os");
            });
        });
        assert_eq!(panic_message(os).as_deref(), Some("boom-os"));

        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let worker = rt.block_on(async {
            tokio::spawn(async {
                std::panic::catch_unwind(|| {
                    block_on(async {
                        tokio::task::yield_now().await;
                        panic!("boom-worker");
                    });
                })
            })
            .await
            .unwrap()
        });
        assert_eq!(panic_message(worker).as_deref(), Some("boom-worker"));
    }
}
