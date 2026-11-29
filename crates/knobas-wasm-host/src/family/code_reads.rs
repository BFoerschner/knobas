//! Code reads, a family of `knobas:adapter@1.8.0` (spec #2638): a code host's and a CI server's reads and drawing calls: the stored tree, the blob, the view at a tip, the refresh under a parent, the mirror views, the tree ask and the tip branch.
//!
//! The host's half of `wit/code-reads.wit`. A function of this family puts here:
//! the index of its optional export in [`Exports`], found by
//! [`Exports::lookup`] at load; the forwarding its `Source` method makes,
//! which `WasmSource`'s method calls in one line; the `Host` impl of an
//! import on `HostState`; and in [`trim`], the descriptor keys a component
//! built against 1.7.0 or earlier could not have declared.

use knobas_source::SourceDescriptor;
use wasmtime::component::Component;

use crate::{LoadError, Version};

/// The family's optional exports, as the component exports them.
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
/// not have declared, as `source::descriptor` drops `web_sign_in`.
pub(crate) fn trim(version: Version, descriptor: &mut SourceDescriptor) {
    let _ = (version, descriptor);
}
