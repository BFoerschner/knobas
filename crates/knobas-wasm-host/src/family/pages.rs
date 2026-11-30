//! Pages, a family of `knobas:adapter@1.9.0` (spec #2719): a custom role's page, which the adapter composes from blocks and knobas draws.
//!
//! The host's half of `wit/pages.wit` (ADR-0066). The page's declaration
//! is a constant in the descriptor, a custom role's claim's `page` (#2725),
//! so nothing crosses the WIT for it: this module drops it from a component
//! built before [`PAGES_FROM`], which could not have declared it. The page's
//! reads and draws join [`Exports`] as they cross.

use knobas_source::SourceDescriptor;
use wasmtime::component::Component;

use crate::{LoadError, Version};

/// The version from which a custom role's page is read (#2725): a
/// component built [`Version::before`] it has every claim's page dropped.
/// The one place 1.9.0 is spelled for that gate.
pub(crate) const PAGES_FROM: Version = Version {
    major: 1,
    minor: 9,
    patch: 0,
};

/// The family's optional exports, as the component exports them: none yet.
#[derive(Debug, Default)]
pub(crate) struct Exports {}

impl Exports {
    /// Find the family's exports in `component` (`crate::optional_export`).
    pub(crate) fn lookup(component: &Component) -> Result<Self, LoadError> {
        let _ = component;
        Ok(Self {})
    }
}

/// Drop from `descriptor` what a component built against `version` could
/// not have declared: each claim's page, before 1.9.0.
pub(crate) fn trim(version: Version, descriptor: &mut SourceDescriptor) {
    if version.before(PAGES_FROM) {
        for claim in &mut descriptor.roles {
            claim.page = None;
        }
    }
}
