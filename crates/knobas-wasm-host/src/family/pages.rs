//! Pages, a family of `knobas:adapter@1.9.0` (spec #2719): a custom role's page, which the adapter composes from blocks and knobas draws.
//!
//! The host's half of `wit/pages.wit` (ADR-0066). The page's declaration
//! is a constant in the descriptor, a custom role's claim's `page` (#2725),
//! so nothing crosses the WIT for it: this module drops it from a component
//! built before [`PAGES_FROM`], which could not have declared it. The page's
//! reads and draws join [`Exports`] as they cross: the view of an address
//! (#2726) first, then the rail of a source's page (#2735).

use knobas_source::page::{PageAddress, PageRail};
use knobas_source::view::SourceView;
use knobas_source::{SourceDescriptor, SourceError};
use wasmtime::component::{Component, ComponentExportIndex};

use crate::source::WasmSource;
use crate::{LoadError, Version, convert, wit};

/// The interface the view of an address is exported in.
const PAGE_VIEWS_EXPORT: &str = "knobas:adapter/page-views";

/// The version from which a custom role's page is read (#2725): a
/// component built [`Version::before`] it has every claim's page dropped.
/// The one place 1.9.0 is spelled for that gate.
pub(crate) const PAGES_FROM: Version = Version {
    major: 1,
    minor: 9,
    patch: 0,
};

/// The family's optional exports, as the component exports them.
#[derive(Debug, Default)]
pub(crate) struct Exports {
    /// `page-views.page-view` (1.9.0, #2726).
    page_view: Option<ComponentExportIndex>,
    /// `page-views.page-rail` (1.9.0, #2735).
    page_rail: Option<ComponentExportIndex>,
}

impl Exports {
    /// Find the family's exports in `component` (`crate::optional_export`).
    pub(crate) fn lookup(component: &Component) -> Result<Self, LoadError> {
        Ok(Self {
            page_view: crate::optional_export(component, PAGE_VIEWS_EXPORT, "page-view")?,
            page_rail: crate::optional_export(component, PAGE_VIEWS_EXPORT, "page-rail")?,
        })
    }
}

/// `page-views.page-view` where the component exports it (#2726), on a
/// fresh instance within the adapter's deadline and memory cap and with its
/// HTTP allowance; and the trait's default, no page, where it does not: a
/// component built against 1.8.0 or earlier. An answer that does not decode
/// fails the read, naming the adapter.
pub(crate) async fn page_view(
    source: &WasmSource,
    address: &PageAddress,
) -> Result<Option<SourceView>, SourceError> {
    let Some(index) = source.adapter().inner.families.pages.page_view else {
        return Ok(None);
    };
    type Answer = (Result<Option<String>, wit::SourceError>,);
    let address = convert::to_json(address);
    let answer = source
        .optional_read::<(wit::Instance, String), Answer>(index, |instance| (instance, address))
        .await?;
    source.decode_named(
        answer.map_err(convert::error_from(source.needles()))?,
        "page view",
    )
}

/// `page-views.page-rail` where the component exports it (#2735), as
/// [`page_view`] reads; and the trait's default, no rail, where it does not.
/// The component is handed its own source and the page, and nothing of the
/// other sources that fill the role.
pub(crate) async fn page_rail(
    source: &WasmSource,
    page: &str,
) -> Result<Option<PageRail>, SourceError> {
    let Some(index) = source.adapter().inner.families.pages.page_rail else {
        return Ok(None);
    };
    type Answer = (Result<Option<String>, wit::SourceError>,);
    let page = page.to_owned();
    let answer = source
        .optional_read::<(wit::Instance, String), Answer>(index, |instance| (instance, page))
        .await?;
    source.decode_named(
        answer.map_err(convert::error_from(source.needles()))?,
        "page rail",
    )
}

/// Drop from `descriptor` what a component built against `version` could
/// not have declared: each claim's page, each kind's expiry (#2751) and
/// the tones it counts on the nav (#2741), before 1.9.0.
pub(crate) fn trim(version: Version, descriptor: &mut SourceDescriptor) {
    if version.before(PAGES_FROM) {
        for claim in &mut descriptor.roles {
            claim.page = None;
        }
        for paths in &mut descriptor.payload_paths {
            paths.expiry = None;
            paths.nav_counts.clear();
        }
    }
}
