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
//!
//! `payload-views` (1.11.0, #2808) are the views handed it, each read as
//! its counterpart is (`source.view`, `views.view-with-standing`,
//! `page-views.page-view`) and its answer decoded as that one's. A
//! component that does not export them, any built against 1.10.0 or
//! earlier, is asked the counterparts instead.
//!
//! `payload-items.page-view-with-items` (1.16.0, #2937) is the page view
//! handed the shown item's children beside its payload, read and decoded
//! as `page-view-with-payload` is. A component that does not export it, any
//! built against 1.15.0 or earlier, is asked `page-view-with-payload`.
//!
//! `backfill.sync-anew` (1.12.0, #2821) is a run's walk, made as
//! `source.sync` is (`WasmSource::sync_anew`), with the engine's sink: only
//! its lookup is here. A component that does not export it, any built
//! against 1.11.0 or earlier, is asked `source.sync` with no cursor.

use knobas_source::page::{PageAddress, PageRecord};
use knobas_source::view::{SourceView, WithStanding};
use knobas_source::{RefreshAnswer, SourceError};
use wasmtime::component::{Component, ComponentExportIndex};

use crate::source::{WasmSource, WitRefreshAnswer};
use crate::{LoadError, convert, wit};

/// The interface the refresh handed a payload is in.
const PAYLOAD_REFRESH_EXPORT: &str = "knobas:adapter/payload-refresh";

/// The interface the views handed a payload are in (1.11.0, #2808).
const PAYLOAD_VIEWS_EXPORT: &str = "knobas:adapter/payload-views";

/// The interface the page view handed the shown item's children is in
/// (1.16.0, #2937).
const PAYLOAD_ITEMS_EXPORT: &str = "knobas:adapter/payload-items";

/// The interface the backfill handed its discarded position is in (1.12.0,
/// #2821).
const BACKFILL_EXPORT: &str = "knobas:adapter/backfill";

/// The family's optional exports, as the component exports them.
#[derive(Debug, Default)]
pub(crate) struct Exports {
    /// `payload-refresh.refresh-with-payload` (1.10.0, #2778).
    refresh_with_payload: Option<ComponentExportIndex>,
    /// `payload-views.view-with-payload` (1.11.0, #2808).
    view_with_payload: Option<ComponentExportIndex>,
    /// `payload-views.view-with-standing-and-payload` (1.11.0, #2808).
    view_with_standing_and_payload: Option<ComponentExportIndex>,
    /// `payload-views.page-view-with-payload` (1.11.0, #2808).
    page_view_with_payload: Option<ComponentExportIndex>,
    /// `backfill.sync-anew` (1.12.0, #2821).
    sync_anew: Option<ComponentExportIndex>,
    /// `payload-items.page-view-with-items` (1.16.0, #2937).
    page_view_with_items: Option<ComponentExportIndex>,
}

impl Exports {
    /// Whether the component exports every call of `payload-views`.
    pub(crate) fn views(&self) -> bool {
        self.view_with_payload.is_some()
            && self.view_with_standing_and_payload.is_some()
            && self.page_view_with_payload.is_some()
    }

    /// Whether the component exports `payload-items.page-view-with-items`.
    pub(crate) fn items(&self) -> bool {
        self.page_view_with_items.is_some()
    }

    /// `backfill.sync-anew`, where the component exports it.
    pub(crate) fn sync_anew(&self) -> Option<ComponentExportIndex> {
        self.sync_anew
    }

    /// Find the family's exports in `component` (`crate::optional_export`).
    pub(crate) fn lookup(component: &Component) -> Result<Self, LoadError> {
        Ok(Self {
            refresh_with_payload: crate::optional_export(
                component,
                PAYLOAD_REFRESH_EXPORT,
                "refresh-with-payload",
            )?,
            view_with_payload: crate::optional_export(
                component,
                PAYLOAD_VIEWS_EXPORT,
                "view-with-payload",
            )?,
            view_with_standing_and_payload: crate::optional_export(
                component,
                PAYLOAD_VIEWS_EXPORT,
                "view-with-standing-and-payload",
            )?,
            page_view_with_payload: crate::optional_export(
                component,
                PAYLOAD_VIEWS_EXPORT,
                "page-view-with-payload",
            )?,
            sync_anew: crate::optional_export(component, BACKFILL_EXPORT, "sync-anew")?,
            page_view_with_items: crate::optional_export(
                component,
                PAYLOAD_ITEMS_EXPORT,
                "page-view-with-items",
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

/// `payload-views.view-with-payload` of `entity` at `section`, handed
/// `payload`, where the component exports it (#2808), its answer decoded as
/// `source.view`'s; `None` where it does not: the caller then asks
/// `source.view`.
pub(crate) async fn view_with_payload(
    source: &WasmSource,
    entity: &str,
    section: Option<&str>,
    payload: &serde_json::Value,
) -> Option<Result<Option<SourceView>, SourceError>> {
    let index = source.adapter().inner.families.payloads.view_with_payload?;
    type Answer = (Result<Option<String>, wit::SourceError>,);
    let (entity, section) = (entity.to_owned(), section.map(str::to_owned));
    let payload = convert::to_json(payload);
    let read = async {
        let answer = source
            .optional_read::<(wit::Instance, String, Option<String>, String), Answer>(
                index,
                |instance| (instance, entity, section, payload),
            )
            .await?;
        source
            .decode_named(
                answer.map_err(convert::error_from(source.needles()))?,
                "view",
            )
            .map(|view| crate::family::pages::trimmed(source, view))
    };
    Some(read.await)
}

/// `payload-views.view-with-standing-and-payload` of `entity` at `section`,
/// handed `payload`, where the component exports it (#2808), its answer
/// decoded as `views.view-with-standing`'s; `None` where it does not: the
/// caller then asks `views.view-with-standing`.
pub(crate) async fn view_with_standing_and_payload(
    source: &WasmSource,
    entity: &str,
    section: Option<&str>,
    payload: &serde_json::Value,
) -> Option<Result<WithStanding<Option<SourceView>>, SourceError>> {
    let index = source
        .adapter()
        .inner
        .families
        .payloads
        .view_with_standing_and_payload?;
    type Answer = (Result<String, wit::SourceError>,);
    let (entity, section) = (entity.to_owned(), section.map(str::to_owned));
    let payload = convert::to_json(payload);
    let read = async {
        let answer = source
            .optional_read::<(wit::Instance, String, Option<String>, String), Answer>(
                index,
                |instance| (instance, entity, section, payload),
            )
            .await?;
        source
            .decode_named(
                Some(answer.map_err(convert::error_from(source.needles()))?),
                "view",
            )
            .map(|answer| {
                crate::family::code_reads::held(
                    source,
                    answer.unwrap_or_else(|| WithStanding::unsaid(None)),
                )
            })
    };
    Some(read.await)
}

/// `payload-views.page-view-with-payload` of `address`, handed `payload`,
/// where the component exports it (#2808), its answer decoded and held to
/// the rules `page-views.page-view`'s is; `None` where it does not: the
/// caller then asks `page-views.page-view`.
pub(crate) async fn page_view_with_payload(
    source: &WasmSource,
    address: &PageAddress,
    payload: &serde_json::Value,
) -> Option<Result<Option<SourceView>, SourceError>> {
    let index = source
        .adapter()
        .inner
        .families
        .payloads
        .page_view_with_payload?;
    type Answer = (Result<Option<String>, wit::SourceError>,);
    let (path, address) = (&address.path, convert::to_json(address));
    let payload = convert::to_json(payload);
    let read = async {
        let answer = source
            .optional_read::<(wit::Instance, String, String), Answer>(index, |instance| {
                (instance, address, payload)
            })
            .await?;
        let view: Option<SourceView> = source.decode_named(
            answer.map_err(convert::error_from(source.needles()))?,
            "page view",
        )?;
        crate::family::pages::tables_apart(source, path, view)
    };
    Some(read.await)
}

/// `payload-items.page-view-with-items` of `address`, handed `payload` and
/// the shown item's `children`, where the component exports it (#2937),
/// its answer decoded and held to the rules `page-views.page-view`'s is;
/// `None` where it does not: the caller then asks
/// `payload-views.page-view-with-payload`.
pub(crate) async fn page_view_with_items(
    source: &WasmSource,
    address: &PageAddress,
    payload: &serde_json::Value,
    children: &[PageRecord],
) -> Option<Result<Option<SourceView>, SourceError>> {
    let index = source
        .adapter()
        .inner
        .families
        .payloads
        .page_view_with_items?;
    type Answer = (Result<Option<String>, wit::SourceError>,);
    let (path, address) = (&address.path, convert::to_json(address));
    let payload = convert::to_json(payload);
    let children: Vec<String> = children.iter().map(convert::to_json).collect();
    let read = async {
        let answer = source
            .optional_read::<(wit::Instance, String, String, Vec<String>), Answer>(
                index,
                |instance| (instance, address, payload, children),
            )
            .await?;
        let view: Option<SourceView> = source.decode_named(
            answer.map_err(convert::error_from(source.needles()))?,
            "page view",
        )?;
        crate::family::pages::tables_apart(source, path, view)
    };
    Some(read.await)
}
