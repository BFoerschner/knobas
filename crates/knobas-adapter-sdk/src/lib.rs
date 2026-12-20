//! The Rust SDK of the adapter standard (spec #1192, ADR-0028): what an
//! external adapter written in Rust depends on.
//!
//! Writing an adapter is implementing [`Adapter`] and naming the type in
//! [`export!`]:
//!
//! ```no_run
//! use knobas_adapter_sdk::{Adapter, ConnectionInfo, Instance, Sink, SourceDescriptor};
//! use knobas_adapter_sdk::{Cursor, SourceError, WriteOp, WriteReceipt, spi::view::SourceView};
//!
//! struct Surveys { instance: Instance }
//!
//! impl Adapter for Surveys {
//!     fn new(instance: Instance) -> Self { Self { instance } }
//!     fn descriptor(&self) -> SourceDescriptor { todo!() }
//!     fn test_connection(&self) -> Result<ConnectionInfo, SourceError> { todo!() }
//!     fn sync(&self, cursor: Option<Cursor>, sink: &mut Sink) -> Result<Cursor, SourceError> { todo!() }
//!     fn write(&self, op: WriteOp) -> Result<WriteReceipt, SourceError> { todo!() }
//!     fn reachable_transitions(&self, entity: &str) -> Result<Vec<String>, SourceError> { todo!() }
//!     fn view(&self, entity: &str, section: Option<&str>) -> Result<Option<SourceView>, SourceError> { todo!() }
//! }
//!
//! knobas_adapter_sdk::export!(Surveys);
//! ```
//!
//! built as a `cdylib` with `cargo build --target wasm32-wasip2`.
//!
//! * **The interface** is `knobas:adapter`, the WIT world in
//!   `crates/knobas-wasm-host/wit/adapter.wit`, at [`INTERFACE_VERSION`],
//!   which is this crate's version too. A knobas whose host has the same
//!   major version and the same minor version or a newer one hosts what this
//!   SDK builds.
//! * **The SPI types** are `knobas-source`'s own, re-exported whole as
//!   [`spi`] and the common ones at the root. Every one crosses the
//!   interface in exactly the serde form the host decodes it with; the
//!   conversions are this crate's, and an adapter writes none.
//! * **What the component may reach** is the host's to grant (ADR-0028): no
//!   disk, no environment, no keychain, and `wasi:http` 0.2's outgoing
//!   handler held to the hosts the adapter's manifest declares. The host
//!   attaches the credential, so an [`Instance`] carries none.
//! * **Depending on it** is by git, at a knobas release:
//!   `knobas-adapter-sdk = { git = "<the knobas repository>", tag = "<release>" }`.
//!   The bindings read the WIT from `../knobas-wasm-host/wit`, which
//!   resolves because cargo checks out the whole repository for a git
//!   dependency; `cargo package` would leave it out, so the crate is not
//!   published as it stands. The export macro names this crate
//!   `knobas_adapter_sdk`, so the dependency keeps that name (no
//!   `package =` rename).
//! * **The optional reads** default as `Source`'s do, so an adapter writes
//!   only the ones it answers. Among them [`Adapter::refresh`] (1.4.0,
//!   ADR-0031), the read of one item by id after a write lands: an adapter
//!   that answers it declares [`spi::Capability::Refresh`], and one built
//!   against an earlier 1.x answers *not offered*, so its source runs after
//!   every landed write instead.
//! * **The docs projection** (1.5.0, ADR-0040) is [`Adapter::project`]: a
//!   mirrored record drawn as a docs page, in `knobas-source`'s docs
//!   vocabulary ([`spi::docs::DocContent`]). It takes no instance, as a
//!   built-in adapter's `DocProjection` takes none, and the host calls it
//!   with no HTTP capability. An adapter that claims the `wiki` role
//!   answers it for its `page` kind; the host builds each page's search
//!   text from it. **The docs writes** beside it are
//!   [`Adapter::edit_section`] and [`Adapter::body_from_text`] (#2443): the
//!   markup a section edit or a new page queues, which [`Adapter::write`]
//!   then performs as `update_page` or `create_page`.
//! * **The shared HTML reader** (ADR-0040, #2444) is [`html`], the one
//!   knobas reads Confluence with: [`html::to_blocks`] reads markup into the
//!   docs blocks and never fails, and hands every element it does not know
//!   (a wiki's own macros and links) to the adapter's [`Hook`], which
//!   answers [`Hooked::Blocks`] or [`Hooked::Inlines`] (made with
//!   [`Reading`], which reads the element's children back through the
//!   reader), [`Hooked::Unwrap`] (read its children in its place) or
//!   [`Hooked::Decline`] (a placeholder named after it). An adapter maps
//!   only what is its own:
//!
//!   ```
//!   use knobas_adapter_sdk::{Hook, Hooked, Reading, html};
//!   use knobas_adapter_sdk::spi::docs::{DocBlock, Inline};
//!
//!   struct Wiki;
//!   impl Hook for Wiki {
//!       fn element(&self, element: &html::Node, reading: &Reading<'_>) -> Hooked {
//!           match element.name() {
//!               Some("wiki:user") => Hooked::Inlines(vec![reading.text("@someone")]),
//!               Some("wiki:box") => Hooked::Blocks(reading.blocks(element.children())),
//!               _ => Hooked::Decline,
//!           }
//!       }
//!   }
//!
//!   let blocks = html::to_blocks("<p>Ask <wiki:user/></p><wiki:poll/>", &Wiki);
//!   assert_eq!(blocks[1], DocBlock::Placeholder { name: "wiki:poll".into() });
//!   ```
//!
//! * **HTML as Markdown** (#2687) is [`markdown::from_html`], beside the
//!   shared HTML reader: a ticket system that stores its prose as HTML
//!   converts it and declares [`spi::Markup::Markdown`], since knobas's
//!   markups stay `text`, `markdown` and `jira_wiki`. Its docs list what it
//!   drops. Turning the reader's Markdown back into HTML on a write is the
//!   adapter's.
//! * **The docs contract** holds the projection and the writes together
//!   (`knobas_wasm_host::docs_contract`, held on a component that claims the
//!   wiki role or exports `docs`): every `page`
//!   the sync emits is drawn, no other kind is, sections are numbered from
//!   1, a section the projection refuses the edit refuses for the same
//!   reason, an editable one is edited against the version drawn, a section
//!   that is not there is [`EditRefused::Missing`](knobas_source::docs::EditRefused::Missing),
//!   and a new page's body is not empty. Each check is named when it fails.

// The bindings name this crate by its own name, so that the paths they
// write resolve in the adapter crate the export macro expands in, and here.
extern crate self as knobas_adapter_sdk;

mod convert;
#[cfg(since_1_8)]
mod family;
mod glue;
pub mod http;
pub mod markdown;

#[cfg(since_1_13)]
pub use family::byte_reads::LooseAnswer;
#[cfg(since_1_8)]
pub use family::byte_reads::{ByteAnswer, ByteSink};
#[cfg(since_1_8)]
pub use family::code_reads::HeldTrees;

pub use knobas_source as spi;
pub use knobas_source::docs::html;
pub use knobas_source::docs::html::{Hook, Hooked, Reading};
/// Where the source's own website shows an item of a kind, and its front
/// page: the descriptor's `web_links`, read by the host from 1.7.0 on (ux30).
/// The host builds each address from the typed base URL and these.
pub use knobas_source::web_links::WebLinks;
/// Where the source's own website shows its sign-in form: the descriptor's
/// `web_sign_in`, read by the host from 1.7.0 on (ADR-0050). The host types a
/// saved web sign-in into that form in its own web view; the adapter never
/// sees one.
pub use knobas_source::web_sign_in::WebSignInPages;
pub use knobas_source::{
    ConnectionInfo, Cursor, RefreshAnswer, SourceDescriptor, SourceError, SyncItem, WriteOp,
    WriteReceipt,
};

use knobas_source::{pipeline, run, view};

/// The `knobas:adapter` version this SDK builds against: its WIT package's,
/// and this crate's own version.
#[cfg(not(frozen_world))]
pub const INTERFACE_VERSION: &str = env!("CARGO_PKG_VERSION");
/// The `knobas:adapter` version this SDK builds against: the frozen world
/// its `v1_M` feature picks (`build.rs`).
#[cfg(frozen_world)]
pub const INTERFACE_VERSION: &str = env!("KNOBAS_ADAPTER_WORLD");

/// The generated bindings, for [`export!`] alone. Nothing in them is an
/// adapter's to name: the SDK's own types stand for every one.
#[doc(hidden)]
pub mod bindings {
    #[cfg(not(frozen_world))]
    wit_bindgen::generate!({
        world: "adapter",
        path: "../knobas-wasm-host/wit",
        pub_export_macro: true,
        export_macro_name: "export_world",
        default_bindings_module: "knobas_adapter_sdk::bindings",
        runtime_path: "knobas_adapter_sdk::__private::wit_bindgen::rt",
    });

    #[cfg(world = "1.21")]
    wit_bindgen::generate!({
        world: "adapter",
        path: "wit-1.21.0",
        pub_export_macro: true,
        export_macro_name: "export_world",
        default_bindings_module: "knobas_adapter_sdk::bindings",
        runtime_path: "knobas_adapter_sdk::__private::wit_bindgen::rt",
    });

    #[cfg(world = "1.20")]
    wit_bindgen::generate!({
        world: "adapter",
        path: "wit-1.20.0",
        pub_export_macro: true,
        export_macro_name: "export_world",
        default_bindings_module: "knobas_adapter_sdk::bindings",
        runtime_path: "knobas_adapter_sdk::__private::wit_bindgen::rt",
    });

    #[cfg(world = "1.19")]
    wit_bindgen::generate!({
        world: "adapter",
        path: "wit-1.19.0",
        pub_export_macro: true,
        export_macro_name: "export_world",
        default_bindings_module: "knobas_adapter_sdk::bindings",
        runtime_path: "knobas_adapter_sdk::__private::wit_bindgen::rt",
    });

    #[cfg(world = "1.18")]
    wit_bindgen::generate!({
        world: "adapter",
        path: "wit-1.18.0",
        pub_export_macro: true,
        export_macro_name: "export_world",
        default_bindings_module: "knobas_adapter_sdk::bindings",
        runtime_path: "knobas_adapter_sdk::__private::wit_bindgen::rt",
    });

    #[cfg(world = "1.17")]
    wit_bindgen::generate!({
        world: "adapter",
        path: "wit-1.17.0",
        pub_export_macro: true,
        export_macro_name: "export_world",
        default_bindings_module: "knobas_adapter_sdk::bindings",
        runtime_path: "knobas_adapter_sdk::__private::wit_bindgen::rt",
    });

    #[cfg(world = "1.16")]
    wit_bindgen::generate!({
        world: "adapter",
        path: "wit-1.16.0",
        pub_export_macro: true,
        export_macro_name: "export_world",
        default_bindings_module: "knobas_adapter_sdk::bindings",
        runtime_path: "knobas_adapter_sdk::__private::wit_bindgen::rt",
    });

    #[cfg(world = "1.15")]
    wit_bindgen::generate!({
        world: "adapter",
        path: "wit-1.15.0",
        pub_export_macro: true,
        export_macro_name: "export_world",
        default_bindings_module: "knobas_adapter_sdk::bindings",
        runtime_path: "knobas_adapter_sdk::__private::wit_bindgen::rt",
    });

    #[cfg(world = "1.14")]
    wit_bindgen::generate!({
        world: "adapter",
        path: "wit-1.14.0",
        pub_export_macro: true,
        export_macro_name: "export_world",
        default_bindings_module: "knobas_adapter_sdk::bindings",
        runtime_path: "knobas_adapter_sdk::__private::wit_bindgen::rt",
    });

    #[cfg(world = "1.13")]
    wit_bindgen::generate!({
        world: "adapter",
        path: "wit-1.13.0",
        pub_export_macro: true,
        export_macro_name: "export_world",
        default_bindings_module: "knobas_adapter_sdk::bindings",
        runtime_path: "knobas_adapter_sdk::__private::wit_bindgen::rt",
    });

    #[cfg(world = "1.12")]
    wit_bindgen::generate!({
        world: "adapter",
        path: "wit-1.12.0",
        pub_export_macro: true,
        export_macro_name: "export_world",
        default_bindings_module: "knobas_adapter_sdk::bindings",
        runtime_path: "knobas_adapter_sdk::__private::wit_bindgen::rt",
    });

    #[cfg(world = "1.11")]
    wit_bindgen::generate!({
        world: "adapter",
        path: "wit-1.11.0",
        pub_export_macro: true,
        export_macro_name: "export_world",
        default_bindings_module: "knobas_adapter_sdk::bindings",
        runtime_path: "knobas_adapter_sdk::__private::wit_bindgen::rt",
    });

    #[cfg(world = "1.10")]
    wit_bindgen::generate!({
        world: "adapter",
        path: "wit-1.10.0",
        pub_export_macro: true,
        export_macro_name: "export_world",
        default_bindings_module: "knobas_adapter_sdk::bindings",
        runtime_path: "knobas_adapter_sdk::__private::wit_bindgen::rt",
    });

    #[cfg(world = "1.9")]
    wit_bindgen::generate!({
        world: "adapter",
        path: "wit-1.9.0",
        pub_export_macro: true,
        export_macro_name: "export_world",
        default_bindings_module: "knobas_adapter_sdk::bindings",
        runtime_path: "knobas_adapter_sdk::__private::wit_bindgen::rt",
    });

    #[cfg(world = "1.8")]
    wit_bindgen::generate!({
        world: "adapter",
        path: "wit-1.8.0",
        pub_export_macro: true,
        export_macro_name: "export_world",
        default_bindings_module: "knobas_adapter_sdk::bindings",
        runtime_path: "knobas_adapter_sdk::__private::wit_bindgen::rt",
    });

    #[cfg(world = "1.7")]
    wit_bindgen::generate!({
        world: "adapter",
        path: "wit-1.7.0",
        pub_export_macro: true,
        export_macro_name: "export_world",
        default_bindings_module: "knobas_adapter_sdk::bindings",
        runtime_path: "knobas_adapter_sdk::__private::wit_bindgen::rt",
    });

    #[cfg(world = "1.6")]
    wit_bindgen::generate!({
        world: "adapter",
        path: "wit-1.6.0",
        pub_export_macro: true,
        export_macro_name: "export_world",
        default_bindings_module: "knobas_adapter_sdk::bindings",
        runtime_path: "knobas_adapter_sdk::__private::wit_bindgen::rt",
    });

    #[cfg(world = "1.5")]
    wit_bindgen::generate!({
        world: "adapter",
        path: "wit-1.5.0",
        pub_export_macro: true,
        export_macro_name: "export_world",
        default_bindings_module: "knobas_adapter_sdk::bindings",
        runtime_path: "knobas_adapter_sdk::__private::wit_bindgen::rt",
    });

    #[cfg(world = "1.3")]
    wit_bindgen::generate!({
        world: "adapter",
        path: "wit-1.3.0",
        pub_export_macro: true,
        export_macro_name: "export_world",
        default_bindings_module: "knobas_adapter_sdk::bindings",
        runtime_path: "knobas_adapter_sdk::__private::wit_bindgen::rt",
    });

    #[cfg(world = "1.0")]
    wit_bindgen::generate!({
        world: "adapter",
        path: "wit-1.0.0",
        pub_export_macro: true,
        export_macro_name: "export_world",
        default_bindings_module: "knobas_adapter_sdk::bindings",
        runtime_path: "knobas_adapter_sdk::__private::wit_bindgen::rt",
    });
}

#[doc(hidden)]
pub mod __private {
    pub use wit_bindgen;

    pub use crate::glue::Component;
}

/// Export `$adapter`, a type that implements [`Adapter`], as the
/// component's `knobas:adapter` world. Once per component, in the crate
/// built as the `cdylib`.
#[macro_export]
macro_rules! export {
    ($adapter:ident) => {
        $crate::bindings::export_world!($adapter with_types_in $crate::bindings);
    };
}

/// One configured source instance, as the host hands it over:
/// `knobas_source::instance::SourceInstance` without its credentials, which
/// the component never sees (ADR-0028).
#[derive(Debug, Clone, PartialEq)]
pub struct Instance {
    /// The source's id: the namespace of every entity it emits.
    pub id: String,
    /// The adapter kind, the descriptor's `adapter_kind`.
    pub kind: String,
    pub display_name: String,
    pub base_url: String,
    /// `source_config.config`, the object the descriptor's `config_schema`
    /// describes. The host always sends JSON; text that is not reads as
    /// `null`.
    pub config: serde_json::Value,
}

/// Lines into knobas' own log, tagged with the source's id.
pub mod log {
    pub use crate::bindings::knobas::adapter::log::{Level, log};
}

/// What the host keeps for this source between calls (1.8.0, #2665,
/// ADR-0065 *The kept memory*): named values every later call of the source
/// reads, and every call running at once shares. Each call still runs in a
/// fresh instance. The store is in memory only, bounded by the manifest's
/// `limits.kept_kib`, and gone when the source's config, credential or
/// permissions change, when the adapter is updated, and when knobas quits:
/// keep only what can be fetched again. Needs no permission.
#[cfg(since_1_8)]
pub mod memory {
    pub use crate::family::memory::{get, get_text, remove, set, set_text};
}

/// Work that outlives a call (1.8.0, ADR-0065 *Follow-up calls*): a note
/// left during a call, which the host hands [`Adapter::follow_up`] after the
/// call has answered.
#[cfg(since_1_8)]
pub mod follow_up {
    pub use crate::family::follow_up::leave;
}

/// The permissions the reader granted this adapter (1.8.0, ADR-0065): what
/// its manifest's `permissions` asks for and the reader confirmed. Built
/// against 1.7.0 or earlier, an adapter can ask for none.
#[cfg(since_1_8)]
pub mod permissions {
    pub use crate::family::credentials::{CREDENTIAL, PASSWORDS, held, holds};
}

/// What the reader set for this source's credential (1.8.0, #2663), and
/// with the `credential` permission the credential itself, for a sign-in
/// the adapter builds (#2664, ADR-0065 *Credentials without the
/// permission*). Without the permission the host attaches the credential
/// to requests for the source's own address, spelled as the descriptor's
/// `credential_spelling` says, and the adapter never sees it.
#[cfg(since_1_8)]
pub mod credential {
    pub use crate::family::credentials::{Facts, Handed, facts, reveal};
}

/// Where [`Adapter::sync`] hands its items: `knobas_source::Sink`, owned by
/// the host.
pub struct Sink {
    /// Private, so only the SDK makes one.
    _host: (),
}

impl Sink {
    /// Accept one item, or fail the sync. An error is the sink's: return it
    /// from `sync` with `?`, as it came (`Source::sync` says why).
    pub fn item(&mut self, item: SyncItem) -> Result<(), SourceError> {
        bindings::knobas::adapter::sink::item(&convert::item(item)).map_err(convert::error_from_wit)
    }

    /// How far the run's outer walk has got: `Sink::walked`. `done` units
    /// of `of` (`None` when the adapter cannot know the total), `unit` a
    /// plural noun the UI prints as is. Before each unit and once after the
    /// last. A reading: it cannot fail the sync. Built against 1.0.0, which
    /// has no `walked`, it reports nothing.
    pub fn walked(&mut self, done: u64, of: Option<u64>, unit: &str) {
        #[cfg(since_1_3)]
        bindings::knobas::adapter::sink::walked(done, of, unit);
        #[cfg(not(since_1_3))]
        let _ = (done, of, unit);
    }
}

/// Where [`Adapter::download`] streams a download's bytes:
/// `knobas_source::run::DownloadSink`, owned by the host, which hands each
/// chunk to the file being written.
#[cfg(since_1_3)]
pub struct DownloadSink {
    /// Private, so only the SDK makes one.
    _host: (),
}

#[cfg(since_1_3)]
impl DownloadSink {
    /// Once, before the first byte: the file name the source suggests.
    pub fn start(&mut self, file_name: &str) -> Result<(), SourceError> {
        bindings::knobas::adapter::download_sink::start(file_name).map_err(convert::error_from_wit)
    }

    /// The next bytes, in order. An error is the sink's: return it from
    /// `download` as it came.
    pub fn write(&mut self, bytes: &[u8]) -> Result<(), SourceError> {
        bindings::knobas::adapter::download_sink::write(bytes).map_err(convert::error_from_wit)
    }
}

/// An external adapter: `knobas_source::Source`, method for method in the
/// trait's order, as a component implements it. The host refuses an
/// undeclared write before it crosses; from 1.8.0 it words the refusal with
/// the reason the descriptor's `undeclared_reasons` gives for the op.
///
/// What each method answers, and what the contract battery holds it to, is
/// the `Source` method of the same name; only the shape differs. A
/// component makes blocking calls, so every method is synchronous. The host
/// makes one instance for each call, with [`new`](Adapter::new): what an
/// adapter keeps between calls is its cursor and, from 1.8.0, what it puts
/// in the source's kept memory (`memory`). The optional reads default as
/// `Source`'s do.
pub trait Adapter: Sized + 'static {
    /// The instance one call runs against.
    fn new(instance: Instance) -> Self;

    fn descriptor(&self) -> SourceDescriptor;

    fn test_connection(&self) -> Result<ConnectionInfo, SourceError>;

    /// Hand every item changed since `cursor` to `sink` (`None` is a full
    /// sync), then return the new cursor.
    fn sync(&self, cursor: Option<Cursor>, sink: &mut Sink) -> Result<Cursor, SourceError>;

    /// A backfill's walk from the top, handed `discarded`, the cursor knobas
    /// had stored and does not resume from (1.12.0, #2821):
    /// `knobas_source::Source::sync_anew`. knobas asks it in place of
    /// `sync(None, sink)` when a backfill finds a cursor stored.
    ///
    /// Hand what the walk from the top lists, as `sync(None, sink)` does.
    /// If your cursor follows items (an integration server's holds every
    /// process that has not ended), also hand each item it followed that
    /// the walk no longer lists, as it stands now, from what `discarded`
    /// keeps of it where the source dropped it: a backfill sweeps nothing,
    /// so knobas would keep such an item as your last run left it, for good.
    /// Then return the new cursor. A `discarded` you cannot read is no
    /// reason to fail: a backfill is also how a reader gets past a cursor
    /// your `sync` refuses, so walk without it. Battery clause 40 holds
    /// that the walk is from the top.
    ///
    /// If a run from `discarded` would have walked a kind whole, because your
    /// cursor records the scope it was taken under and the reader changed it,
    /// return a cursor that a run would walk that kind whole from too: the
    /// backfill swept nothing, and what left the scope would stay (#3142).
    ///
    /// From 1.22.0 knobas asks it of one run that is no backfill too: where a
    /// removal is held back and your `sync` said
    /// [`position_refused`](Sink::position_refused) (#3145). That run
    /// **sweeps**: an item of a `full_sync_exhaustive` kind that this did not
    /// hand is taken for gone, also one the cursor you return still names, and
    /// goes once the reader accepts it.
    ///
    /// The default asks `sync(None, sink)`. Built against 1.11.0 or
    /// earlier, it does not exist: knobas asks `sync` with no cursor.
    #[cfg(since_1_12)]
    fn sync_anew(&self, discarded: Cursor, sink: &mut Sink) -> Result<Cursor, SourceError> {
        let _ = discarded;
        self.sync(None, sink)
    }

    fn write(&self, op: WriteOp) -> Result<WriteReceipt, SourceError>;

    fn reachable_transitions(&self, entity: &str) -> Result<Vec<String>, SourceError>;

    fn view(
        &self,
        entity: &str,
        section: Option<&str>,
    ) -> Result<Option<view::SourceView>, SourceError>;

    fn pipeline_settings(
        &self,
        entity: &str,
    ) -> Result<Option<pipeline::PipelineSettings>, SourceError> {
        let _ = entity;
        Ok(None)
    }

    fn older_runs(
        &self,
        entity: &str,
        before: &str,
        count: u32,
    ) -> Result<Option<Vec<SyncItem>>, SourceError> {
        let _ = (entity, before, count);
        Ok(None)
    }

    fn run_chain(&self, run: &str) -> Result<Option<Vec<pipeline::RunChainStep>>, SourceError> {
        let _ = run;
        Ok(None)
    }

    fn run_log(
        &self,
        entity: &str,
        from: Option<u64>,
        count: u32,
    ) -> Result<Option<run::RunLog>, SourceError> {
        let _ = (entity, from, count);
        Ok(None)
    }

    fn run_tests(&self, entity: &str) -> Result<Option<run::RunTests>, SourceError> {
        let _ = entity;
        Ok(None)
    }

    fn test_history(
        &self,
        entity: &str,
        test: &str,
    ) -> Result<Option<Vec<run::TestOutcome>>, SourceError> {
        let _ = (entity, test);
        Ok(None)
    }

    fn run_artifacts(
        &self,
        entity: &str,
        path: &str,
    ) -> Result<Option<Vec<run::ArtifactEntry>>, SourceError> {
        let _ = (entity, path);
        Ok(None)
    }

    fn artifact_preview(
        &self,
        entity: &str,
        path: &str,
    ) -> Result<Option<run::ArtifactPreview>, SourceError> {
        let _ = (entity, path);
        Ok(None)
    }

    /// The docs projection (1.5.0, ADR-0040): the record of entity kind
    /// `kind` whose payload, as this adapter emitted it, is `payload`, drawn
    /// as a docs page, or `None`, the default, for a kind it draws no page
    /// for. A plain function of the payload: the host calls it when a page
    /// is opened and when it indexes a `page` at sync, with no instance and
    /// no HTTP capability (every request is refused), and stops it after
    /// at most 5 s. A projection that panics or is stopped is no content,
    /// and the page draws as the source's failure.
    /// Built against 1.4.0 or earlier, which has no `docs`, it is never
    /// called.
    #[cfg(since_1_5)]
    fn project(kind: &str, payload: &serde_json::Value) -> Option<knobas_source::docs::DocContent> {
        let _ = (kind, payload);
        None
    }

    /// The docs section edit (1.5.0, #2443), a built-in adapter's
    /// `DocWrites::edit_section`: section `number` (1 for the first
    /// top-level heading, as [`Self::project`]'s `sections` number them) of
    /// the record whose payload is `payload`, its body replaced with `text`
    /// in this adapter's markup and the rest kept byte for byte, with the
    /// version the payload holds. The host queues the answer as a
    /// `WriteOp::UpdatePage`, which [`Self::write`] performs. Called as
    /// [`Self::project`] is: no instance, no HTTP, at most 5 s. The default
    /// edits nothing: [`EditRefused::Missing`](knobas_source::docs::EditRefused::Missing).
    #[cfg(since_1_5)]
    fn edit_section(
        kind: &str,
        payload: &serde_json::Value,
        number: u32,
        text: &str,
    ) -> Result<knobas_source::docs::SectionEdit, knobas_source::docs::EditRefused> {
        let _ = (kind, payload, number, text);
        Err(knobas_source::docs::EditRefused::Missing)
    }

    /// A new page's body in this adapter's markup from the editor's plain
    /// text (1.5.0, #2443), a built-in adapter's `DocWrites::body_from_text`:
    /// `## ` starts a section, `- ` a list item, a blank line a paragraph.
    /// Queued as a `WriteOp::CreatePage`. Called as [`Self::project`] is.
    /// The default is [`html_from_text`], plain HTML with the text escaped:
    /// a wiki whose markup is HTML keeps it, any other overrides it.
    #[cfg(since_1_5)]
    fn body_from_text(text: &str) -> String {
        html_from_text(text)
    }

    /// What a person may change on `entity` besides its status (1.6.0,
    /// ADR-0054), as the source says now: `knobas_source::Source::ticket_fields`.
    /// `None`, the default, is an adapter that offers no edits, or an entity
    /// that is not a ticket. An adapter that declares `edit_ticket` answers
    /// `Some` for every ticket it emits (battery clause 15), and its `write`
    /// refuses by name, at write time, a field it cannot set. Built against
    /// 1.5.0 or earlier, which has no `tickets`, it is never called, and its
    /// tickets' fields are read only in knobas. `export!` exports `tickets`
    /// for every adapter; the host calls it only for one that declares
    /// `edit_ticket`.
    #[cfg(since_1_6)]
    fn ticket_fields(
        &self,
        entity: &str,
    ) -> Result<Option<knobas_source::ticket::TicketFields>, SourceError> {
        let _ = entity;
        Ok(None)
    }

    /// The choices of `field` on `entity` that match `typed` (1.6.0,
    /// ADR-0054): `knobas_source::Source::field_options`. `None`, the
    /// default, is a field with no list.
    #[cfg(since_1_6)]
    fn field_options(
        &self,
        entity: &str,
        field: &str,
        typed: &str,
    ) -> Result<Option<knobas_source::ticket::FieldOptions>, SourceError> {
        let _ = (entity, field, typed);
        Ok(None)
    }

    /// Read one item by id (ADR-0031): `entity` is an entity ref in string
    /// form, in this instance's namespace. [`RefreshAnswer::Item`] is the
    /// item as `sync` hands it to the sink for that id, [`RefreshAnswer::Gone`]
    /// an id the source no longer has, and [`RefreshAnswer::NotOffered`], the
    /// default, a kind this adapter does not read by id. An adapter that
    /// answers anything else for any kind declares
    /// [`spi::Capability::Refresh`]; the contract battery's clause 13 holds
    /// both, and holds each answer to what the sync emitted. Built against
    /// 1.3.0 or earlier, which has no `refresh`, it is never called.
    #[cfg(since_1_5)]
    fn refresh(&self, entity: &str) -> Result<RefreshAnswer, SourceError> {
        let _ = entity;
        Ok(RefreshAnswer::NotOffered)
    }

    /// [`refresh`](Adapter::refresh) of an item knobas holds live, handed
    /// `payload`, the item's payload as your last sync or refresh handed it
    /// over (1.10.0, #2778): `knobas_source::Source::refresh_with_payload`.
    /// knobas asks this in place of `refresh` whenever it holds such a
    /// payload.
    ///
    /// For a source that drops an item knobas is to keep, as an
    /// integration server's housekeeping removes an ended process: answer
    /// [`RefreshAnswer::Item`] rebuilt from `payload`, its state changed to
    /// say so, rather than [`RefreshAnswer::Gone`], which takes it out of
    /// every view. Rebuild the title, body text and web address from it as
    /// your sync does. An item the source still has is answered as `refresh`
    /// answers it; battery clause 13 holds that.
    ///
    /// The default asks `refresh`. Built against 1.9.0 or earlier, it is
    /// never called: knobas asks `refresh`.
    #[cfg(since_1_5)]
    fn refresh_with_payload(
        &self,
        entity: &str,
        payload: &serde_json::Value,
    ) -> Result<RefreshAnswer, SourceError> {
        let _ = payload;
        self.refresh(entity)
    }

    /// `view` is the saved view's payload as this adapter emitted it.
    #[cfg(since_1_3)]
    fn translate_query(
        &self,
        view: &serde_json::Value,
    ) -> Result<Option<knobas_source::query::Translation>, SourceError> {
        let _ = view;
        Ok(None)
    }

    #[cfg(since_1_3)]
    fn download(
        &self,
        entity: &str,
        target: &run::DownloadTarget,
        sink: &mut DownloadSink,
    ) -> Result<bool, SourceError> {
        let _ = (entity, target, sink);
        Ok(false)
    }

    // The families of 1.8.0 (spec #2638). A family's methods go under its
    // line, each with a default and gated on the current world (none of
    // `v1_0` to `v1_7`); its glue is in `family/<name>.rs`.
    //
    // -- refusals

    /// The writes among `asks` this instance's login cannot make, each with
    /// its reason, and what the answer stands at (1.8.0, #2652):
    /// `knobas_source::Source::refused_writes` and, said with the answer,
    /// `refusal_standing` (ADR-0065 *How a pure answer crosses*). An ask it
    /// does not answer is no verdict, and the write is drawn as before.
    ///
    /// It may send requests of any method, but never a write that could
    /// change anything: a read of what the login may do, or a write the
    /// source refuses before it changes anything (Gitea's empty-bodied
    /// creates). Say [`Standing::Moving`](spi::view::Standing::Moving) and
    /// knobas answers the next ask from memory and asks again behind it;
    /// `Fixed` keeps it for the session; `Live`, or no standing, asks every
    /// time. Where the answer is kept, a failed read is an error, never an
    /// answer that refuses nothing.
    ///
    /// The default refuses nothing and says no standing, which is what a
    /// component built against 1.7.0 or earlier answers too.
    #[cfg(since_1_8)]
    fn refused_writes(
        &self,
        asks: &[knobas_source::grants::WriteAsk],
    ) -> Result<
        knobas_source::view::WithStanding<Vec<knobas_source::grants::RefusedWrite>>,
        SourceError,
    > {
        let _ = asks;
        Ok(knobas_source::view::WithStanding::unsaid(Vec::new()))
    }

    // -- sink notes
    // -- byte reads

    /// The bytes of the file at `path` in `entity`'s tree, written into
    /// `sink`, and what the answer stands at (1.8.0, #2672):
    /// `knobas_source::Source::file_bytes` and, said with the answer,
    /// `bytes_standing` (ADR-0065 *How a pure answer crosses*). `commit` is a
    /// file block's, handed back; `None` reads at the entity's own reference.
    ///
    /// Write the bytes as you read them, never more than
    /// [`sink.cap()`](ByteSink::cap): past it the sink refuses the write and
    /// knobas answers the read as too large, so return its error with `?`.
    /// A file the source says is longer than the cap is
    /// [`ByteAnswer::TooLarge`], with nothing written. A path that is no file
    /// is [`SourceError::Protocol`]. Say
    /// [`Standing::Fixed`](spi::view::Standing::Fixed) only for a read at a
    /// full commit sha, and knobas keeps the bytes for the session; at a
    /// branch, say `Moving` or nothing, and every look reads them again.
    ///
    /// The default reads no bytes (`None`) and says no standing, which is
    /// what a component built against 1.7.0 or earlier answers too: knobas
    /// then shows no image or PDF from its repositories.
    #[cfg(since_1_8)]
    fn file_bytes(
        &self,
        entity: &str,
        path: &str,
        commit: Option<&str>,
        sink: &mut ByteSink,
    ) -> Result<knobas_source::view::WithStanding<Option<ByteAnswer>>, SourceError> {
        let _ = (entity, path, commit, sink);
        Ok(knobas_source::view::WithStanding::unsaid(None))
    }

    /// The bytes of one artifact file of run `entity`, at `path` as
    /// [`run_artifacts`](Adapter::run_artifacts) lists it, written into
    /// `sink` (1.8.0, #2673): `knobas_source::Source::artifact_bytes`, the
    /// file viewer's image or PDF. Write and stop as for
    /// [`file_bytes`](Adapter::file_bytes); a path that is no artifact file
    /// is [`SourceError::Protocol`]. knobas reads a run's artifacts live and
    /// keeps none, so the answer says no standing. Claim the CI role's
    /// optional read `artifact_bytes` when it answers.
    ///
    /// The default reads none (`None`), which is what a component built
    /// against 1.7.0 or earlier answers too: the viewer then says *No
    /// preview* for the source's images and PDFs.
    #[cfg(since_1_8)]
    fn artifact_bytes(
        &self,
        entity: &str,
        path: &str,
        sink: &mut ByteSink,
    ) -> Result<Option<ByteAnswer>, SourceError> {
        let _ = (entity, path, sink);
        Ok(None)
    }

    /// The bytes of one attachment of `entity`, written into `sink` (1.8.0,
    /// #2673): `knobas_source::Source::attachment_bytes`, a ticket's
    /// screenshot or a password entry's file. `url` is the attachment's
    /// address as this adapter emitted it into the mirror: a ticket kind's
    /// declared attachment `content`, a password entry's attachment id. An
    /// `http(s)` address on a host the manifest does not declare, or one of
    /// another scheme, never reaches the adapter: knobas refuses it first.
    /// An address with no scheme is an id the adapter resolves itself.
    /// Write and stop as for [`file_bytes`](Adapter::file_bytes). knobas
    /// keeps an attachment once read, as its address names one file.
    ///
    /// For a source that fills the passwords role every attachment read is
    /// a secret call, as [`read_secret`](Adapter::read_secret) is: its log
    /// lines are dropped and none of its requests is sent twice.
    ///
    /// The default reads none (`None`), which is what a component built
    /// against 1.7.0 or earlier answers too: the ticket page and the Secrets
    /// page then preview none of the source's attachments.
    #[cfg(since_1_8)]
    fn attachment_bytes(
        &self,
        entity: &str,
        url: &str,
        sink: &mut ByteSink,
    ) -> Result<Option<ByteAnswer>, SourceError> {
        let _ = (entity, url, sink);
        Ok(None)
    }

    /// The bytes of the loose file keyed `key` that your view of `at`
    /// named, written into `sink` (1.13.0, spec #2838, #2842, ADR-0069):
    /// `knobas_source::Source::loose_bytes`. A loose file is a file in no
    /// repository, such as an integration server's message: your view names
    /// it in a `file_list` block by a key you own, with a path, a content
    /// type and a size, and never a byte of it. knobas asks this only when a
    /// person presses to open it, never on the watch's pace.
    ///
    /// `at` is the address on your page ([`LooseAt::Page`](spi::view::LooseAt::Page))
    /// or the item's detail ([`LooseAt::Item`](spi::view::LooseAt::Item))
    /// whose view named it. `payload` is the payload knobas holds of the
    /// item the loose file names, where it names one, so you can answer once
    /// your server no longer has the file.
    ///
    /// Write the bytes as you read them, never more than
    /// [`sink.cap()`](ByteSink::cap) (50 MiB, the pipeline's input cap):
    /// past it the sink refuses the write and knobas answers the read as too
    /// large, so return its error with `?`. A file you know is longer than
    /// the cap, or than your server's own limit, is
    /// [`LooseAnswer::TooLarge`], with nothing written: never answer part of
    /// a file.
    ///
    /// Once your server no longer has the file: where `payload` holds it
    /// (an item you keep messages as, which the loose file names by its
    /// `item`), write its bytes from there and answer [`LooseAnswer::Kept`]
    /// with when it was kept; else answer [`LooseAnswer::Gone`].
    ///
    /// You may refuse a key no view of `at` named as
    /// [`SourceError::Protocol`], where you can tell. Once your server
    /// dropped the item you cannot say what your view once named, so answer
    /// `Kept` or `Gone` then. The contract battery asks no such key.
    ///
    /// The default reads none (`None`): name no loose file without it.
    /// Built against 1.12.0 or earlier, it does not exist, and knobas reads
    /// no loose file.
    #[cfg(since_1_13)]
    fn loose_bytes(
        &self,
        at: &spi::view::LooseAt,
        key: &str,
        payload: Option<&serde_json::Value>,
        sink: &mut ByteSink,
    ) -> Result<Option<LooseAnswer>, SourceError> {
        let _ = (at, key, payload, sink);
        Ok(None)
    }

    /// Stream one attachment of `entity` into `sink` (1.8.0, #2673):
    /// `knobas_source::Source::download_attachment`, *Save*, the download
    /// target's attachment. `url` and its refusal as for
    /// [`attachment_bytes`](Adapter::attachment_bytes); `name` is the name the
    /// mirror lists it under, which you pass to the sink's `start`. `false`
    /// is "this adapter reads no attachments". A secret call for a source
    /// that fills the passwords role, as the read is.
    ///
    /// The default reads none (`false`). A component built against 1.7.0 or
    /// earlier is never asked, and keeps its run downloads.
    #[cfg(since_1_8)]
    fn download_attachment(
        &self,
        entity: &str,
        url: &str,
        name: &str,
        sink: &mut DownloadSink,
    ) -> Result<bool, SourceError> {
        let _ = (entity, url, name, sink);
        Ok(false)
    }

    // -- code reads

    /// The view of `entity` at `section` as far as `payload`, the record
    /// the mirror holds for it as the sync wrote it, can draw it, reading
    /// nothing (1.8.0, #2677): `knobas_source::Source::mirror_view`. What a
    /// page shows the first time it is opened, said to be from the last
    /// sync, before the source's read lands over it. Draw only what the
    /// record holds; a section it cannot fill says so in a muted line and
    /// offers no action.
    ///
    /// A pure call: knobas grants it no HTTP and the docs projection's
    /// deadline, keeps no memory for it and drops the notes it leaves. The
    /// default draws nothing (`None`), which is what a component built
    /// against 1.7.0 or earlier answers too: the page waits for the source.
    #[cfg(since_1_8)]
    fn mirror_view(
        &self,
        entity: &str,
        section: Option<&str>,
        payload: &serde_json::Value,
    ) -> Option<view::SourceView> {
        let _ = (entity, section, payload);
        None
    }

    /// The view of `entity` at `section` drawn from `payload`, its record,
    /// and `under`, the records the mirror holds under it of the kind the
    /// descriptor's `mirror_listings` names for the section, in no order
    /// (1.8.0, #2677): `knobas_source::Source::mirror_listing`, such as a
    /// repository's branches. Draw the rows the source's read draws, so
    /// where nothing moved since the sync its answer lands on the same view.
    /// knobas tells a listing by its section alone, so answer `None` for an
    /// entity whose kind lists no such section.
    ///
    /// A pure call, as [`mirror_view`](Adapter::mirror_view) is. Declare the
    /// section in `mirror_listings`, or knobas asks nothing. The default
    /// draws nothing, which is what a component built against 1.7.0 or
    /// earlier answers too.
    #[cfg(since_1_8)]
    fn mirror_listing(
        &self,
        entity: &str,
        section: Option<&str>,
        payload: &serde_json::Value,
        under: &[serde_json::Value],
    ) -> Option<view::SourceView> {
        let _ = (entity, section, payload, under);
        None
    }

    /// [`view`](Adapter::view)'s answer, and what it stands at (1.8.0,
    /// #2674): `knobas_source::Source::view` and, said with the answer,
    /// `view_standing` (ADR-0065 *How a pure answer crosses*). Say
    /// [`Standing::Fixed`](spi::view::Standing::Fixed) only for a view that
    /// cannot change (a file at a full commit sha, nothing on it that a
    /// credential narrows or that moves), and knobas keeps it for the
    /// session; `Moving` is answered from memory and read again behind;
    /// `Live`, or no standing, is read every time.
    ///
    /// The default is [`view`](Adapter::view)'s answer with no standing,
    /// which is what a component built against 1.7.0 or earlier answers
    /// too: every view is read every time.
    #[cfg(since_1_8)]
    fn view_with_standing(
        &self,
        entity: &str,
        section: Option<&str>,
    ) -> Result<knobas_source::view::WithStanding<Option<view::SourceView>>, SourceError> {
        Ok(knobas_source::view::WithStanding::unsaid(
            self.view(entity, section)?,
        ))
    }

    /// The view of an item knobas holds live, handed `payload`, the item's
    /// payload as your last sync or refresh handed it over (1.11.0, #2808):
    /// `knobas_source::Source::view_with_payload` and
    /// `view_with_standing_and_payload`, both answered from this one, so
    /// you draw a dropped item once. knobas asks it in place of `view`
    /// whenever it holds such a payload.
    ///
    /// For a source that drops an item knobas is to keep, as an
    /// integration server's housekeeping removes an ended process: draw the
    /// view from `payload`, saying the source no longer has it. An item the
    /// source still has is answered as
    /// [`view_with_standing`](Adapter::view_with_standing) answers it;
    /// battery clause 34 holds that.
    ///
    /// The default asks `view_with_standing`. Built against 1.10.0 or
    /// earlier, it is never called: knobas asks `view`.
    #[cfg(since_1_8)]
    fn view_with_payload(
        &self,
        entity: &str,
        section: Option<&str>,
        payload: &serde_json::Value,
    ) -> Result<knobas_source::view::WithStanding<Option<view::SourceView>>, SourceError> {
        let _ = payload;
        self.view_with_standing(entity, section)
    }

    /// The levels of the tree at `commit` of `repository` that knobas does
    /// not hold (1.8.0, #2675): `knobas_source::Source::read_tree`.
    /// `repository` is an entity id of the descriptor's
    /// `tree_shape.repository` kind. Answer the root's sha and every level
    /// under it whose sha [`held`](knobas_source::tree::HeldTrees::held)
    /// does not know, each in git's order: with the held ones, the whole
    /// tree. A tree of more than `cap` entries in all (each directory
    /// counted) is [`TreeRead::TooLarge`](knobas_source::tree::TreeRead::TooLarge),
    /// read no further. Called by the sync's tree pass after a run, on the
    /// background lane, with the request cap and the time budget a
    /// built-in's read has: knobas counts the requests sent, so leave
    /// `requests` at 0, and refuses those past the cap.
    ///
    /// Declare the descriptor's `tree_shape` with it, or the pass asks
    /// nothing. The default reads no tree (`None`), which is what a
    /// component built against 1.7.0 or earlier answers too: knobas then
    /// stores no tree of its repositories, and each tree page waits on the
    /// source's view.
    #[cfg(since_1_8)]
    fn read_tree(
        &self,
        repository: &str,
        commit: &str,
        held: &HeldTrees,
        cap: u64,
    ) -> Result<Option<knobas_source::tree::TreeRead>, SourceError> {
        let _ = (repository, commit, held, cap);
        Ok(None)
    }

    /// The bytes of the file at `path` of `repository`'s tree at `commit`, a
    /// full sha, written into `sink` (1.8.0, #2680):
    /// `knobas_source::Source::read_blob`. knobas stores a default branch's
    /// README with it, and reads a repository's files for *Everything* with
    /// it where [`read_archive`](Adapter::read_archive) answers none.
    ///
    /// Write the bytes as you read them, never more than
    /// [`sink.cap()`](ByteSink::cap): past it the sink refuses the write, so
    /// return its error with `?`. A file the source says is longer is
    /// [`ByteAnswer::TooLarge`], with nothing written; knobas stores nothing
    /// for it. A path that is no file is [`SourceError::Protocol`].
    ///
    /// The default reads none (`None`), which is what a component built
    /// against 1.7.0 or earlier answers too: knobas stores no README of its
    /// repositories, and reads none of their files for *Everything*.
    #[cfg(since_1_8)]
    fn read_blob(
        &self,
        repository: &str,
        commit: &str,
        path: &str,
        sink: &mut ByteSink,
    ) -> Result<Option<ByteAnswer>, SourceError> {
        let _ = (repository, commit, path, sink);
        Ok(None)
    }

    /// `repository`'s tree at `commit` as one archive, streamed into `sink`
    /// as you read it (1.8.0, #2680): `knobas_source::Source::read_archive`.
    /// Send the archive the source makes of a commit: a tar, gzipped or not,
    /// each entry under one top folder, as a forge's `.tar.gz` names them.
    /// The component gets no disk and never holds the archive: knobas keeps
    /// it, unpacks it and picks the files its files pass wants. One request
    /// is the point; knobas counts the requests sent.
    ///
    /// Answer [`ByteAnswer::Read`] once it is all written. An archive past
    /// [`sink.cap()`](ByteSink::cap) (1 GiB) is refused by the sink: return
    /// its error with `?`, and knobas reads the files one at a time through
    /// [`read_blob`](Adapter::read_blob). So it does for `None`, the
    /// default: this source has no archive. A component built against 1.7.0
    /// or earlier answers that too.
    #[cfg(since_1_8)]
    fn read_archive(
        &self,
        repository: &str,
        commit: &str,
        sink: &mut ByteSink,
    ) -> Result<Option<ByteAnswer>, SourceError> {
        let _ = (repository, commit, sink);
        Ok(None)
    }

    /// What `section` of `entity`'s view draws from a stored tree, where it
    /// draws one (1.8.0, #2676): `knobas_source::Source::tree_ask`. The
    /// branch's entity id, the commit the section names (none for one read
    /// at the branch's head), and the place: a folder, every file (*Go to
    /// file*), or a file. `payload` is the entity's mirror record. Pure: it
    /// runs with no network (every request is refused) and five seconds at
    /// most, as the docs projection does. The branch it names is also the
    /// one knobas reads the tip of for a section that names no commit.
    ///
    /// The default draws nothing from the store (`None`), which is what a
    /// component built against 1.7.0 or earlier answers too: each tree page
    /// then waits on [`view`](Adapter::view).
    #[cfg(since_1_8)]
    fn tree_ask(
        &self,
        entity: &str,
        section: Option<&str>,
        payload: &serde_json::Value,
    ) -> Option<knobas_source::tree::TreeAsk> {
        let _ = (entity, section, payload);
        None
    }

    /// `section` of `entity`'s view drawn from `tree`, the stored levels
    /// [`tree_ask`](Adapter::tree_ask) named (1.8.0, #2676):
    /// `knobas_source::Source::tree_view`, drawn as [`view`](Adapter::view)
    /// draws the same section at the same commit, so the source's answer
    /// read behind lands on the same view. `None` where the levels do not
    /// hold the place. Pure, under the same limits as `tree_ask`.
    ///
    /// The default draws nothing (`None`).
    #[cfg(since_1_8)]
    fn tree_view(
        &self,
        entity: &str,
        section: Option<&str>,
        payload: &serde_json::Value,
        tree: &knobas_source::tree::StoredTree,
    ) -> Option<view::SourceView> {
        let _ = (entity, section, payload, tree);
        None
    }

    /// `section` of `entity`'s view read at `tip` (1.8.0, #2678):
    /// `knobas_source::Source::view_at_tip`. `tip` is the commit the mirror
    /// holds at the head of the branch [`tree_ask`](Adapter::tree_ask) names
    /// for a section that names no commit (knobas' `tip_branch` is that
    /// branch, so there is nothing more to implement for it): answer what
    /// [`view`](Adapter::view) draws while the branch stands at `tip`,
    /// without the reads that learn the tip. knobas draws it as of the sync
    /// that read the tip and reads [`view`](Adapter::view) behind it.
    ///
    /// The default is `None`, a section this source does not read so, which
    /// is what a component built against 1.7.0 or earlier answers too: a
    /// page then waits on [`view`](Adapter::view).
    #[cfg(since_1_8)]
    fn view_at_tip(
        &self,
        entity: &str,
        section: Option<&str>,
        payload: &serde_json::Value,
        tip: &str,
    ) -> Result<Option<view::SourceView>, SourceError> {
        let _ = (entity, section, payload, tip);
        Ok(None)
    }

    /// `entity` and what stands under it, walked from `cursor` (1.8.0,
    /// #2681, ADR-0047): `knobas_source::Source::refresh_under`. After a
    /// write lands, knobas reads the item the write touched back; where
    /// [`refresh`](Adapter::refresh) answers `NotOffered` for it, knobas asks
    /// this, under the source's run lock, so the page shows what the write
    /// moved before the next run. Answer `Walked` with the items a run would
    /// have emitted for this one parent from `cursor` (the asked item's
    /// tombstone among them when the source no longer has it) and the whole
    /// position with this parent's part moved, or `None` to leave it. From
    /// the position a run just left on a source nothing changed since, emit
    /// nothing and leave the position (contract battery clause 13). A kind
    /// walked here counts as refreshed: declare `Capability::Refresh` and
    /// the kind's `refreshes`.
    ///
    /// The default is `NotOffered`, every parent unwalked, which is what a
    /// component built against 1.7.0 or earlier answers too: its source
    /// falls back to a run after a landed write.
    #[cfg(since_1_8)]
    fn refresh_under(
        &self,
        entity: &str,
        cursor: Option<&str>,
    ) -> Result<knobas_source::UnderAnswer, SourceError> {
        let _ = (entity, cursor);
        Ok(knobas_source::UnderAnswer::NotOffered)
    }

    // -- passwords

    /// One protected value of a password entry, read live (1.8.0, #2668,
    /// ADR-0056): `knobas_source::Source::read_secret`. The host calls it
    /// only for a source whose descriptor claims the `passwords` role, from an
    /// adapter the reader granted the `passwords` permission.
    ///
    /// Send at most one request for the value and never send it again: on a
    /// password manager each read is a line in its audit log, and the host
    /// sends none of this call's requests a second time either. Log nothing
    /// of it: the host drops every line the call writes. Answer
    /// [`SecretAnswer::NotOffered`](spi::passwords::SecretAnswer::NotOffered)
    /// for an entity that is no entry.
    ///
    /// The default answers *not offered*, which is what a component built
    /// against 1.7.0 or earlier answers too.
    #[cfg(since_1_8)]
    fn read_secret(
        &self,
        ask: &knobas_source::passwords::SecretAsk,
    ) -> Result<knobas_source::passwords::SecretAnswer, SourceError> {
        let _ = ask;
        Ok(knobas_source::passwords::SecretAnswer::NotOffered)
    }

    /// A direct write to the password manager (1.8.0, #2669, ADR-0056):
    /// `knobas_source::Source::passwords_write`, sent once when the reader
    /// presses *Save*, never queued. The host calls it only for a write the
    /// descriptor's `passwords.writes` lists. Send the write once and never
    /// again; a write that went out and got no answer is
    /// [`SourceError::Unconfirmed`]. Answer the entry as a sync would emit it,
    /// and a code key the write set, which the host keeps in the keychain.
    ///
    /// The default refuses every write by name, which is what a component
    /// built against 1.7.0 or earlier answers too.
    #[cfg(since_1_8)]
    fn passwords_write(
        &self,
        write: knobas_source::passwords::Write,
    ) -> Result<knobas_source::passwords::Written, SourceError> {
        Err(knobas_source::passwords::undeclared(
            &self.descriptor().id,
            write.kind(),
        ))
    }

    // -- credentials
    // -- memory
    // -- follow-up calls
    /// Do the work `note` names, after the call that left it
    /// (`follow_up::leave`) has answered: in a fresh instance, under the
    /// usual limits, with nobody waiting. Put what it finds in the kept
    /// memory (`memory`), where the next call reads it. An error is logged
    /// for the source and fails no read. The default does nothing.
    #[cfg(since_1_8)]
    fn follow_up(&self, note: &str) -> Result<(), SourceError> {
        let _ = note;
        Ok(())
    }

    // The families of 1.9.0 (spec #2719), gated on the current world (none
    // of `v1_0` to `v1_8`).
    //
    // -- pages

    /// The view of one address on the page your custom role's claim declares
    /// (1.9.0, #2726): `knobas_source::Source::page_view`. `address.path` is
    /// yours, `address.state` the view state knobas keeps in the address.
    /// Answer it from the source, as a view of blocks with a
    /// [`Block::PageHead`](spi::view::Block::PageHead) first. A path you do
    /// not know is your own view of it, saying so, never `None`; a failed
    /// read is an error.
    ///
    /// The default is `None`, no page, which is what a component built
    /// against 1.8.0 or earlier answers too.
    #[cfg(since_1_9)]
    fn page_view(
        &self,
        address: &knobas_source::page::PageAddress,
    ) -> Result<Option<view::SourceView>, SourceError> {
        let _ = address;
        Ok(None)
    }

    /// The view of `address` where it shows an item knobas holds live,
    /// handed `payload`, that item's payload as your last sync or refresh
    /// handed it over (1.11.0, #2808):
    /// `knobas_source::Source::page_view_with_payload`. An address shows an
    /// item where its path is the one the item's kind opens at
    /// (`KindPaths::opens_at`), its key in place of `{key}`. knobas asks it
    /// in place of `page_view` whenever it holds that item live.
    ///
    /// For a source that drops an item knobas is to keep: draw the address
    /// from `payload`, saying the source no longer has it. An item the
    /// source still has is answered as `page_view` answers it; battery
    /// clause 34 holds that.
    ///
    /// The default asks `page_view`. Built against 1.10.0 or earlier, it is
    /// never called: knobas asks `page_view`.
    #[cfg(since_1_9)]
    fn page_view_with_payload(
        &self,
        address: &knobas_source::page::PageAddress,
        payload: &serde_json::Value,
    ) -> Result<Option<view::SourceView>, SourceError> {
        let _ = payload;
        self.page_view(address)
    }

    /// The view of `address` where it shows an item knobas holds live,
    /// handed its `payload` and `children` (1.16.0, #2937):
    /// `knobas_source::Source::page_view_with_items`. `children` are the
    /// live items knobas holds under the shown item, of the kinds its kind's
    /// `opens_at` names in `with`, each a `PageRecord`, newest first, at
    /// most `knobas_source::page::SHOWN_CHILDREN`. knobas asks it in place
    /// of `page_view_with_payload` for an address whose kind names any such
    /// kind, `children` empty where it holds none.
    ///
    /// Draw from `children` what the mirror holds and your server can no
    /// longer change (a process's kept trace once it ended), and the page
    /// opens with no read of the server.
    ///
    /// The default asks `page_view_with_payload`. Built against 1.15.0 or
    /// earlier, it is never called.
    #[cfg(since_1_9)]
    fn page_view_with_items(
        &self,
        address: &knobas_source::page::PageAddress,
        payload: &serde_json::Value,
        children: &[knobas_source::page::PageRecord],
    ) -> Result<Option<view::SourceView>, SourceError> {
        let _ = children;
        self.page_view_with_payload(address, payload)
    }

    /// The rail of this source's page `page`, the custom role your claim
    /// declares it on (1.9.0, #2735): `knobas_source::Source::page_rail`.
    /// Answer your own source's rows, each with the address it opens; knobas
    /// stacks every source's rail into one tree under a row per source, so
    /// you never need to know your sibling sources. A failed read is an
    /// error.
    ///
    /// The default is `None`, no rail, which is what a component built
    /// against 1.8.0 or earlier answers too.
    #[cfg(since_1_9)]
    fn page_rail(&self, page: &str) -> Result<Option<knobas_source::page::PageRail>, SourceError> {
        let _ = page;
        Ok(None)
    }

    /// The items of the list of `address`'s table `table` older than
    /// `before`, the key of that table's last row, or empty for a table with
    /// no row: then the items past what its answer lists (1.9.0, #2747):
    /// `knobas_source::Source::page_older`. `table` is the table's `id`,
    /// empty for your view's table that names none (#2773), so a view with
    /// two tables knows which is read. Read them from the source, newest
    /// first, at most `count`, narrowed by the view state as that table is,
    /// each the item your sync would have emitted: knobas draws them with
    /// your [`page_draw`](Adapter::page_draw), takes the rows of the drawn
    /// table of that `id`, joins them under the table's rows and stores
    /// nothing. Give the table an `older` so knobas asks. Fewer than `count`
    /// is the start of the history; a failed read is an error.
    ///
    /// The default is `None`, no older rows, which is what a component built
    /// against 1.8.0 or earlier answers too.
    #[cfg(since_1_9)]
    fn page_older(
        &self,
        address: &knobas_source::page::PageAddress,
        table: &str,
        before: &str,
        count: u32,
    ) -> Result<Option<Vec<SyncItem>>, SourceError> {
        let _ = (address, table, before, count);
        Ok(None)
    }

    /// The rows of `address`'s table `table` keyed `keys`, read from the
    /// source whatever the address's view state narrows (1.9.0, #2766):
    /// `knobas_source::Source::page_rows`. `table` is the table's `id`,
    /// empty for your view's table that names none (#2773): each table is
    /// asked for its own rows. knobas asks for the rows the table drew
    /// that your answer of the address left out, because they stopped
    /// matching the reader's filter, and draws each where it stood in its
    /// new state until the reader filters again. Answer each as that table
    /// draws it, with the same columns; leave out a key you no longer know,
    /// and knobas keeps that row muted as last answered. A failed read is
    /// an error.
    ///
    /// The default is `None`, no rows by key: every row an answer left out
    /// stays muted. A component built against 1.8.0 or earlier answers it
    /// too.
    #[cfg(since_1_9)]
    fn page_rows(
        &self,
        address: &knobas_source::page::PageAddress,
        table: &str,
        keys: &[String],
    ) -> Result<Option<Vec<knobas_source::table::TableRow>>, SourceError> {
        let _ = (address, table, keys);
        Ok(None)
    }

    /// The children of row `key` of `address`'s call tree (1.17.0, #2982):
    /// `knobas_source::Source::page_branch`. knobas asks when the reader
    /// opens a row your tree sent with `unsent`. Answer each child as the
    /// tree draws its rows: keyed apart from every other row of the tree,
    /// its own children sent or `unsent`, none `here`. A failed read is an
    /// error, which the row says in place of its children.
    ///
    /// The default is `None`, no branch read: the row says its children
    /// can't be read. A component built against 1.16.0 or earlier answers
    /// it too.
    #[cfg(since_1_17)]
    fn page_branch(
        &self,
        address: &knobas_source::page::PageAddress,
        key: &str,
    ) -> Result<Option<Vec<knobas_source::call_tree::CallRow>>, SourceError> {
        let _ = (address, key);
        Ok(None)
    }

    /// The view of `address` as far as the mirror's `records` can draw it,
    /// reading nothing (1.9.0, #2738): `knobas_source::Source::page_draw`.
    /// `records` are the live items of the kinds your page names in `draws`
    /// (`RoleClaim::with_page_draws`), newest first, as your sync emitted
    /// them. Draw them with the blocks your [`page_view`](Adapter::page_view)
    /// draws, so the source's answer lands on the same view where nothing
    /// moved since the sync; knobas says it is as of the last sync and
    /// offers none of its actions until the source has answered.
    ///
    /// A pure call, as [`mirror_view`](Adapter::mirror_view) is: no network,
    /// a short deadline. The default draws nothing, and the page waits for
    /// the source; so does a component built against 1.8.0 or earlier.
    #[cfg(since_1_9)]
    fn page_draw(
        &self,
        address: &knobas_source::page::PageAddress,
        records: &[knobas_source::page::PageRecord],
    ) -> Option<view::SourceView> {
        let _ = (address, records);
        None
    }

    /// The rail of this source's page `page` as far as the mirror's
    /// `records` can draw it, reading nothing (1.9.0, #2739):
    /// `knobas_source::Source::rail_draw`. `records` are those
    /// [`page_draw`](Adapter::page_draw) is handed. Draw the rows and counts
    /// your [`page_rail`](Adapter::page_rail) answers: knobas draws it after
    /// a restart for every source before any answers, and for a source the
    /// reader shut, whose counts are then its last sync's.
    ///
    /// A pure call, as [`page_draw`](Adapter::page_draw) is. The default
    /// draws nothing, and the source's row stands alone until it answers;
    /// so does a component built against 1.8.0 or earlier.
    #[cfg(since_1_9)]
    fn rail_draw(
        &self,
        page: &str,
        records: &[knobas_source::page::PageRecord],
    ) -> Option<knobas_source::page::PageRail> {
        let _ = (page, records);
        None
    }

    /// [`rail_draw`](Adapter::rail_draw) handed the mirror's `counts`
    /// beside its `records` (1.12.0, #2826):
    /// `knobas_source::Source::rail_draw_with_counts`. knobas asks it in
    /// place of `rail_draw`. Each count is how many live items of a kind
    /// your page `draws` name one parent (its entity id) and draw their
    /// state chip in one tone, the reader's tones included, over every such
    /// item the mirror holds: past 1,000 of a kind the records are its
    /// newest, the counts every one. Count your rail from them, and draw
    /// its rows as `rail_draw` does. Battery clause 42 holds that handed
    /// the counts of the records it is handed, it draws what `rail_draw`
    /// draws from them.
    ///
    /// A pure call. The default draws from the records alone, as
    /// `rail_draw`. Built against 1.11.0 or earlier, it is never called:
    /// knobas asks `rail_draw`.
    #[cfg(since_1_12)]
    fn rail_draw_with_counts(
        &self,
        page: &str,
        records: &[knobas_source::page::PageRecord],
        counts: &[knobas_source::page::RecordCount],
    ) -> Option<knobas_source::page::PageRail> {
        let _ = counts;
        self.rail_draw(page, records)
    }

    /// [`page_draw`](Adapter::page_draw) of a list address handed the
    /// mirror's `counts` beside its `records` (1.20.0, #3060):
    /// `knobas_source::Source::page_draw_with_counts`. knobas asks it in
    /// place of `page_draw` for an address that names no item of the page,
    /// and `page_draw` for one that does. The counts are those
    /// [`rail_draw_with_counts`](Adapter::rail_draw_with_counts) is handed:
    /// past 1,000 of a kind the records are its newest, the counts every
    /// one. Count your pills from them where they say what a pill counts (a
    /// parent and a tone), and from the records where the view state
    /// narrows further (a search, a range). Battery clause 55 holds that
    /// handed the counts of the records it is handed, your list draws what
    /// `page_draw` draws from them.
    ///
    /// A pure call. The default draws from the records alone, as
    /// `page_draw`. Built against 1.19.0 or earlier, it is never called:
    /// knobas asks `page_draw`.
    #[cfg(since_1_20)]
    fn page_draw_with_counts(
        &self,
        address: &knobas_source::page::PageAddress,
        records: &[knobas_source::page::PageRecord],
        counts: &[knobas_source::page::RecordCount],
    ) -> Option<view::SourceView> {
        let _ = counts;
        self.page_draw(address, records)
    }

    /// A source action sent **directly** (1.15.0, spec #2870, #2874):
    /// `knobas_source::Source::direct_action`, at once and never queued, a
    /// form's *Test* (a check) or a *Save* that changes a secret. `action`
    /// carries the action's id, its target (an item, or the page address the
    /// form was drawn on) and every field of the form, a secret's value a
    /// `SecretText`. The host calls it only for an action the descriptor's
    /// `direct_actions` declares. A check changes nothing. Send none of its
    /// requests twice; one that went out and got no answer is
    /// [`SourceError::Unconfirmed`]. Check inside the action that its target
    /// has not moved: knobas compares nothing for it. Answer *done*, with an
    /// optional line, or *refused*, with your reason. While it runs the host
    /// drops your log lines and redacts every secret value from your error
    /// and from your answer's line and reason.
    ///
    /// The default refuses every action by name, which is what knobas does
    /// for a component built against 1.14.0 or earlier, without a call.
    #[cfg(since_1_15)]
    fn direct_action(
        &self,
        action: knobas_source::direct::DirectAction,
    ) -> Result<knobas_source::direct::DirectAnswer, SourceError> {
        Err(knobas_source::direct::undeclared(
            &self.descriptor().id,
            &action.id,
        ))
    }
}

/// Holds [`Adapter::sync_anew`] to 1.12.0 and later (#2830). Built against
/// an older world, the trait has no such method, so this probe's own
/// `sync_anew` is the one `adapter.sync_anew()` names. With the trait's
/// method there, the bound's method takes the call, its arguments and answer
/// don't fit, and every frozen world's fixture build (`just wasm-fixture`)
/// fails to compile (E0061, E0308), rather than an override knobas never
/// calls compiling.
#[cfg(not(since_1_12))]
#[allow(dead_code)]
fn no_sync_anew_before_1_12<A: Adapter>(adapter: &A) -> bool {
    trait Probe {
        fn sync_anew(&self) -> bool {
            true
        }
    }
    impl<T: ?Sized> Probe for T {}
    adapter.sync_anew()
}

/// The editor's plain text as plain HTML, every character of it text: a
/// `## ` line an `h2`, consecutive `- ` lines one `ul`, other consecutive
/// lines one `p` (joined by a space), a blank line between blocks.
/// [`Adapter::body_from_text`]'s default, and a section edit's body for a
/// wiki whose markup is HTML.
#[must_use]
pub fn html_from_text(text: &str) -> String {
    fn escape(text: &str) -> String {
        text.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    }
    let mut out = String::new();
    let mut paragraph: Vec<&str> = Vec::new();
    let mut items: Vec<&str> = Vec::new();
    let flush = |out: &mut String, paragraph: &mut Vec<&str>, items: &mut Vec<&str>| {
        if !paragraph.is_empty() {
            out.push_str(&format!("<p>{}</p>", escape(&paragraph.join(" "))));
            paragraph.clear();
        }
        if !items.is_empty() {
            out.push_str("<ul>");
            for item in items.drain(..) {
                out.push_str(&format!("<li>{}</li>", escape(item)));
            }
            out.push_str("</ul>");
        }
    };
    for line in text.lines().map(str::trim) {
        if let Some(heading) = line.strip_prefix("## ") {
            flush(&mut out, &mut paragraph, &mut items);
            out.push_str(&format!("<h2>{}</h2>", escape(heading)));
        } else if let Some(item) = line.strip_prefix("- ") {
            if !paragraph.is_empty() {
                flush(&mut out, &mut paragraph, &mut items);
            }
            items.push(item);
        } else if line.is_empty() {
            flush(&mut out, &mut paragraph, &mut items);
        } else {
            if !items.is_empty() {
                flush(&mut out, &mut paragraph, &mut items);
            }
            paragraph.push(line);
        }
    }
    flush(&mut out, &mut paragraph, &mut items);
    out
}

#[cfg(test)]
mod tests {
    use knobas_source::docs::{DocBlock, Inline};

    /// The default new page body is HTML the shared reader reads back as
    /// the editor wrote it: what looks like markup in the text is text.
    #[test]
    fn a_new_page_s_default_body_is_the_text_as_plain_html_with_nothing_unescaped() {
        let body = super::html_from_text(
            "## Tides & <b>times</b>\nSpring tides\nrun <script>fast</script>.\n\n- one\n- two",
        );
        assert_eq!(
            body,
            "<h2>Tides &amp; &lt;b&gt;times&lt;/b&gt;</h2>\
             <p>Spring tides run &lt;script&gt;fast&lt;/script&gt;.</p>\
             <ul><li>one</li><li>two</li></ul>"
        );
        let blocks = super::html::to_blocks(&body, &super::html::Plain);
        assert_eq!(
            blocks[1],
            DocBlock::Paragraph {
                text: vec![Inline::text("Spring tides run <script>fast</script>.")]
            }
        );
        assert!(
            matches!(&blocks[2], DocBlock::List { items, .. } if items.len() == 2),
            "{blocks:?}"
        );
    }

    /// The interface version the bindings are generated from: the
    /// `package` line of the WIT this crate binds.
    fn wit_version(wit: &str) -> &str {
        wit.lines()
            .find_map(|line| line.strip_prefix("package knobas:adapter@"))
            .and_then(|rest| rest.strip_suffix(';'))
            .expect("the WIT names its package")
    }

    /// The crate's version names the interface it targets (#2028): a WIT
    /// minor that does not bump this crate fails here.
    #[test]
    fn the_crate_version_is_the_interface_version_it_binds() {
        let wit = include_str!("../../knobas-wasm-host/wit/adapter.wit");
        assert_eq!(env!("CARGO_PKG_VERSION"), wit_version(wit));
        #[cfg(not(frozen_world))]
        assert_eq!(super::INTERFACE_VERSION, wit_version(wit));
        // The frozen world's folder declares the version its feature names.
        #[cfg(frozen_world)]
        assert_eq!(
            super::INTERFACE_VERSION,
            wit_version(include_str!(concat!(
                "../wit-",
                env!("KNOBAS_ADAPTER_WORLD"),
                "/adapter.wit"
            )))
        );
    }
}
