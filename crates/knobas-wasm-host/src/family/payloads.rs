//! Payloads, a family of `knobas:adapter@1.10.0` (#2778): the host's half
//! of `wit/payloads.wit`, the reads handed the payload the mirror holds for
//! an item.
//!
//! `payload-refresh.refresh-with-payload` is a read of the source, made as
//! `refresh.refresh` is: on a fresh instance within the adapter's deadline
//! and memory cap, with its HTTP allowance and its kept memory. The item it
//! answers crosses as `sink.item`'s does (`WasmSource::crossed`). A
//! component that does not export it, any built against 1.9.0 or earlier,
//! is asked `refresh.refresh` instead and never sees the payload.

use knobas_source::{RefreshAnswer, SourceError};
use wasmtime::component::{Component, ComponentExportIndex};

use crate::source::{WasmSource, WitRefreshAnswer};
use crate::{LoadError, convert, wit};

/// The interface the refresh handed a payload is in.
const PAYLOAD_REFRESH_EXPORT: &str = "knobas:adapter/payload-refresh";

/// The family's optional exports, as the component exports them.
#[derive(Debug, Default)]
pub(crate) struct Exports {
    /// `payload-refresh.refresh-with-payload` (1.10.0, #2778).
    refresh_with_payload: Option<ComponentExportIndex>,
}

impl Exports {
    /// Find the family's exports in `component` (`crate::optional_export`).
    pub(crate) fn lookup(component: &Component) -> Result<Self, LoadError> {
        Ok(Self {
            refresh_with_payload: crate::optional_export(
                component,
                PAYLOAD_REFRESH_EXPORT,
                "refresh-with-payload",
            )?,
        })
    }
}

/// `payload-refresh.refresh-with-payload` of `entity`, handed `payload`,
/// where the component exports it, and `None` where it does not: the caller
/// then asks `refresh.refresh`.
pub(crate) async fn refresh_with_payload(
    source: &WasmSource,
    entity: &str,
    payload: &serde_json::Value,
) -> Option<Result<RefreshAnswer, SourceError>> {
    let index = source
        .adapter()
        .inner
        .families
        .payloads
        .refresh_with_payload?;
    type Answer = (Result<WitRefreshAnswer, wit::SourceError>,);
    let payload = convert::to_json(payload);
    let read = async {
        let (answer, ()) = source
            .optional_call_in::<(wit::Instance, &str, &str), Answer, ()>(
                index,
                |instance| (instance, entity, payload.as_str()),
                |_| (),
                |_| (),
            )
            .await?;
        source
            .refresh_answer(answer.map_err(convert::error_from(source.needles()))?)
            .await
    };
    Some(read.await)
}
