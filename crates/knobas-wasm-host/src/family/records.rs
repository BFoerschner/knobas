//! Records, a family of `knobas:adapter@1.10.0` (#2778): the host's half of
//! `wit/records.wit`, the reads handed the record the mirror holds for an
//! item.
//!
//! `record-refresh.refresh-with-record` is a read of the source, made as
//! `refresh.refresh` is: on a fresh instance within the adapter's deadline
//! and memory cap, with its HTTP allowance and its kept memory. The item it
//! answers crosses as `sink.item`'s does (`WasmSource::crossed`). A
//! component that does not export it, any built against 1.9.0 or earlier,
//! is asked `refresh.refresh` instead and never sees the record.

use knobas_source::{RefreshAnswer, SourceError};
use wasmtime::component::{Component, ComponentExportIndex};

use crate::source::{WasmSource, WitRefreshAnswer};
use crate::{LoadError, convert, wit};

/// The interface the refresh handed a record is in.
const RECORD_REFRESH_EXPORT: &str = "knobas:adapter/record-refresh";

/// The family's optional exports, as the component exports them.
#[derive(Debug, Default)]
pub(crate) struct Exports {
    /// `record-refresh.refresh-with-record` (1.10.0, #2778).
    refresh_with_record: Option<ComponentExportIndex>,
}

impl Exports {
    /// Find the family's exports in `component` (`crate::optional_export`).
    pub(crate) fn lookup(component: &Component) -> Result<Self, LoadError> {
        Ok(Self {
            refresh_with_record: crate::optional_export(
                component,
                RECORD_REFRESH_EXPORT,
                "refresh-with-record",
            )?,
        })
    }
}

/// `record-refresh.refresh-with-record` of `entity`, handed `record`, where
/// the component exports it, and `None` where it does not: the caller then
/// asks `refresh.refresh`. Only for an adapter that refreshes at all.
pub(crate) async fn refresh_with_record(
    source: &WasmSource,
    entity: &str,
    record: &serde_json::Value,
) -> Option<Result<RefreshAnswer, SourceError>> {
    let index = source
        .adapter()
        .inner
        .families
        .records
        .refresh_with_record?;
    Some(call(source, index, entity, record).await)
}

async fn call(
    source: &WasmSource,
    index: ComponentExportIndex,
    entity: &str,
    record: &serde_json::Value,
) -> Result<RefreshAnswer, SourceError> {
    type Answer = (Result<WitRefreshAnswer, wit::SourceError>,);
    let record = convert::to_json(record);
    let (answer, ()) = source
        .optional_call_in::<(wit::Instance, &str, &str), Answer, ()>(
            index,
            |instance| (instance, entity, record.as_str()),
            |_| (),
            |_| (),
        )
        .await?;
    source
        .refresh_answer(answer.map_err(convert::error_from(source.needles()))?)
        .await
}
