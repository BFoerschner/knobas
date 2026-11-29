//! Refusals, a family of `knobas:adapter@1.8.0` (spec #2638): why a write op is refused: the refused-writes read and its standing, and the reason for an undeclared write.
//!
//! The host's half of `wit/refusals.wit`. A function of this family puts here:
//! the index of its optional export in [`Exports`], found by
//! [`Exports::lookup`] at load; the forwarding its `Source` method makes,
//! which `WasmSource`'s method calls in one line; the `Host` impl of an
//! import on `HostState`; and in [`trim`], the descriptor keys a component
//! built against 1.7.0 or earlier could not have declared.

use knobas_source::grants::{RefusedWrite, WriteAsk};
use knobas_source::view::WithStanding;
use knobas_source::{SourceDescriptor, SourceError};
use wasmtime::component::{Component, ComponentExportIndex};

use crate::source::WasmSource;
use crate::{LoadError, Version, convert, wit};

/// The interface the family's exports are in.
const REFUSALS_EXPORT: &str = "knobas:adapter/refusals";

/// The family's optional exports, as the component exports them.
#[derive(Debug, Default)]
pub(crate) struct Exports {
    /// `refusals.refused-writes` (1.8.0, #2652).
    refused_writes: Option<ComponentExportIndex>,
    /// `refusals.undeclared-reason` (1.8.0, #2663).
    undeclared_reason: Option<ComponentExportIndex>,
}

impl Exports {
    /// Find the family's exports in `component` (`crate::optional_export`).
    pub(crate) fn lookup(component: &Component) -> Result<Self, LoadError> {
        Ok(Self {
            refused_writes: crate::optional_export(component, REFUSALS_EXPORT, "refused-writes")?,
            undeclared_reason: crate::optional_export(
                component,
                REFUSALS_EXPORT,
                "undeclared-reason",
            )?,
        })
    }
}

/// `refusals.refused-writes` where the component exports it (#2652), on a
/// fresh instance within the adapter's deadline and memory cap and with its
/// HTTP allowance, so it may send requests of any method while it finds
/// out; and the trait's default, nothing refused and no standing, where it
/// does not: a component built against 1.7.0 or earlier. An answer that
/// does not decode fails the read, naming the adapter.
pub(crate) async fn refused_writes(
    source: &WasmSource,
    asks: &[WriteAsk],
) -> Result<WithStanding<Vec<RefusedWrite>>, SourceError> {
    let Some(index) = source.adapter().inner.families.refusals.refused_writes else {
        return Ok(WithStanding::unsaid(Vec::new()));
    };
    type Answer = (Result<String, wit::SourceError>,);
    let asks = convert::to_json(&asks);
    let answer = source
        .optional_read::<(wit::Instance, String), Answer>(index, |instance| (instance, asks))
        .await?;
    source
        .decode_named(
            Some(answer.map_err(convert::error_from(source.needles()))?),
            "refused writes",
        )
        .map(|answer| answer.unwrap_or_else(|| WithStanding::unsaid(Vec::new())))
}

/// `refusals.undeclared-reason` where the component exports it (#2663), on
/// a fresh instance within the adapter's deadline and memory cap; `None`
/// where it does not (a component built against 1.7.0 or earlier). The
/// trait's method is synchronous, so the call runs on a thread of its own
/// ([`crate::block_on`]), as the descriptor's does. It words a refusal and
/// decides nothing: a call that fails is logged and answers `None`, the
/// generic wording.
/// `op` is the op as JSON: this module only words a refusal, and never
/// holds an op it could send.
pub(crate) fn undeclared_reason(source: &WasmSource, op: String) -> Option<String> {
    let index = source.adapter().inner.families.refusals.undeclared_reason?;
    type Answer = (Option<String>,);
    crate::block_on(
        source.optional_read::<(wit::Instance, String), Answer>(index, |instance| (instance, op)),
    )
    .inspect_err(|error| {
        tracing::debug!(
            source = %source.id(),
            %error,
            "the external adapter's undeclared-reason failed; the generic wording stands"
        );
    })
    .ok()
    .flatten()
}

/// Drop from `descriptor` what a component built against `version` could
/// not have declared, as `source::descriptor` drops `web_sign_in`: the
/// reasons for writes not declared (#2663).
pub(crate) fn trim(version: Version, descriptor: &mut SourceDescriptor) {
    if version.major == 1 && version.minor < 8 {
        descriptor.undeclared_reasons = Default::default();
    }
}
