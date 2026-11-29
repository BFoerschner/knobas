//! A page drawn from the mirror first (#2677, spec #2638, ADR-0042): the
//! host's half of `code-reads.wit`'s `mirrors` and of the descriptor's
//! `mirror_listings`.
//!
//! `mirror-view` and `mirror-listing` are pure drawing calls (ADR-0065 *How
//! a pure answer crosses*): made as the docs projection is
//! ([`crate::source::docs_call`]), on a fresh instance in a store whose
//! policy allows no host, under at most [`crate::limits::PROJECTION_DEADLINE`]
//! and the adapter's memory cap, with no kept memory and no follow-up. The
//! trait's methods are synchronous, so the call blocks on a thread of its
//! own, as [`crate::WasmAdapter::project`] does. A call that fails is logged
//! and draws nothing: the page waits for the source, as before.
//!
//! `mirror_listing_kind` is the descriptor's constant, by section: an
//! entity id does not say its kind (`knobas_source::mirror`).

use std::collections::HashSet;
use std::sync::{Mutex, OnceLock, PoisonError};

use knobas_source::SourceDescriptor;
use knobas_source::view::SourceView;
use wasmtime::component::{Component, ComponentExportIndex};

use crate::source::{WasmSource, docs_call};
use crate::{LoadError, Version};

/// The interface both drawing calls are in.
const MIRRORS_EXPORT: &str = "knobas:adapter/mirrors";

/// `mirrors`' exports, as the component exports them.
#[derive(Debug, Default)]
pub(crate) struct Exports {
    /// `mirrors.mirror-view` (1.8.0, #2677).
    mirror_view: Option<ComponentExportIndex>,
    /// `mirrors.mirror-listing` (1.8.0, #2677).
    mirror_listing: Option<ComponentExportIndex>,
}

impl Exports {
    /// Find them in `component` (`crate::optional_export`).
    pub(crate) fn lookup(component: &Component) -> Result<Self, LoadError> {
        Ok(Self {
            mirror_view: crate::optional_export(component, MIRRORS_EXPORT, "mirror-view")?,
            mirror_listing: crate::optional_export(component, MIRRORS_EXPORT, "mirror-listing")?,
        })
    }
}

fn exports(source: &WasmSource) -> &Exports {
    &source.adapter().inner.families.code_reads.mirrors
}

/// `mirrors.mirror-view` of `entity` at `section` from `payload`, its
/// record; `None` where the component exports none, draws nothing, or the
/// call fails.
pub(crate) fn mirror_view(
    source: &WasmSource,
    entity: &str,
    section: Option<&str>,
    payload: &serde_json::Value,
) -> Option<SourceView> {
    let index = exports(source).mirror_view?;
    let params = (
        source.instance().clone(),
        entity.to_owned(),
        section.map(str::to_owned),
        crate::convert::to_json(payload),
    );
    draw(source, index, "mirror-view", params, entity, section)
}

/// `mirrors.mirror-listing` of `entity` at `section` from `payload` and the
/// records `under` it; `None` as [`mirror_view`].
pub(crate) fn mirror_listing(
    source: &WasmSource,
    entity: &str,
    section: Option<&str>,
    payload: &serde_json::Value,
    under: &[serde_json::Value],
) -> Option<SourceView> {
    let index = exports(source).mirror_listing?;
    let params = (
        source.instance().clone(),
        entity.to_owned(),
        section.map(str::to_owned),
        crate::convert::to_json(payload),
        under
            .iter()
            .map(crate::convert::to_json)
            .collect::<Vec<_>>(),
    );
    draw(source, index, "mirror-listing", params, entity, section)
}

/// One drawing call, its answer decoded as a view.
fn draw<P>(
    source: &WasmSource,
    index: ComponentExportIndex,
    name: &str,
    params: P,
    entity: &str,
    section: Option<&str>,
) -> Option<SourceView>
where
    P: wasmtime::component::ComponentNamedList + wasmtime::component::Lower + Send + Sync,
{
    let adapter = source.adapter();
    let what = format!("drawing {entity} at {section:?} from the mirror ({name})");
    let so = "the page waits for the source";
    let text: String = crate::block_on(docs_call::<P, Option<String>>(
        adapter,
        Some(&index),
        name,
        params,
        &what,
        so,
    ))
    .flatten()?;
    serde_json::from_str(&text)
        .inspect_err(|error| {
            tracing::warn!(
                adapter = adapter.kind(),
                "{what} answered what is not a view, so {so}: {error}"
            );
        })
        .ok()
}

/// The kind the descriptor's `mirror_listings` names for `section`, where
/// the component exports `mirror-listing` to draw it: an entity id does not
/// say its kind, so `entity` is not read (`knobas_source::mirror`).
pub(crate) fn listing_kind(
    source: &WasmSource,
    entity: &str,
    section: Option<&str>,
) -> Option<&'static str> {
    let _ = entity;
    exports(source).mirror_listing?;
    knobas_source::mirror::listing_kind(&source.descriptor_ref().mirror_listings, section)
        .map(interned)
}

/// `text`, `'static`, kept once for the life of the process: the trait
/// answers a `&'static str`, as a built-in's constants are, and what is kept
/// is bounded by the kinds the installed adapters declare.
fn interned(text: &str) -> &'static str {
    static KEPT: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();
    let mut kept = KEPT
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    if let Some(kept) = kept.get(text) {
        return kept;
    }
    let leaked: &'static str = Box::leak(text.to_owned().into_boxed_str());
    kept.insert(leaked);
    leaked
}

/// Drop `mirror_listings` from a component built against 1.7.0 or earlier,
/// which could not have declared them.
pub(crate) fn trim(version: Version, descriptor: &mut SourceDescriptor) {
    if version.major == 1 && version.minor < 8 {
        descriptor.mirror_listings = Vec::new();
    }
}
