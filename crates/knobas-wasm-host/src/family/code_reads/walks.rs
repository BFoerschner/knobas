//! What sits under a parent, walked (#2681, spec #2638, ADR-0047): the
//! host's half of `code-reads.wit`'s `walks`.
//!
//! `walks.refresh-under` is a read of the source, made as `refresh.refresh`
//! is: on a fresh instance within the adapter's deadline and memory cap,
//! with its HTTP allowance and its kept memory. Each item crosses as
//! `sink.item`'s does (`WasmSource::crossed`: a password entry from an
//! adapter without the permission is dropped), and one that does not
//! decode fails the read. A
//! component that does not export it walks nothing: every parent is *not
//! offered*, and its source falls back to a run after a landed write, as
//! before.

use knobas_source::{SourceError, UnderAnswer};
use wasmtime::component::{Component, ComponentExportIndex};

use crate::source::WasmSource;
use crate::{LoadError, convert, wit};

/// The interface the walk is in.
const WALKS_EXPORT: &str = "knobas:adapter/walks";

/// `walks`' exports, as the component exports them.
#[derive(Debug, Default)]
pub(crate) struct Exports {
    /// `walks.refresh-under` (1.8.0, #2681).
    refresh_under: Option<ComponentExportIndex>,
}

impl Exports {
    /// Find them in `component` (`crate::optional_export`).
    pub(crate) fn lookup(component: &Component) -> Result<Self, LoadError> {
        Ok(Self {
            refresh_under: crate::optional_export(component, WALKS_EXPORT, "refresh-under")?,
        })
    }
}

/// `walks.walked`, as the host lifts it: the family's exports are not in
/// the statically bound world `hosted`, so its types are written out here,
/// field for field.
#[derive(wasmtime::component::ComponentType, wasmtime::component::Lift, Debug)]
#[component(record)]
struct WitWalked {
    #[component(name = "items")]
    items: Vec<wit::SyncItem>,
    #[component(name = "cursor")]
    cursor: Option<String>,
}

/// `walks.under-answer`, case for case.
#[derive(wasmtime::component::ComponentType, wasmtime::component::Lift, Debug)]
#[component(variant)]
enum WitUnderAnswer {
    #[component(name = "walked")]
    Walked(WitWalked),
    #[component(name = "not-offered")]
    NotOffered,
}

/// `walks.refresh-under` of `entity` from `cursor` where the component
/// exports it, and *not offered* where it does not: a component built
/// against 1.7.0 or earlier.
pub(crate) async fn refresh_under(
    source: &WasmSource,
    entity: &str,
    cursor: Option<&str>,
) -> Result<UnderAnswer, SourceError> {
    let Some(index) = source
        .adapter()
        .inner
        .families
        .code_reads
        .walks
        .refresh_under
    else {
        return Ok(UnderAnswer::NotOffered);
    };
    type Answer = (Result<WitUnderAnswer, wit::SourceError>,);
    let (answer, ()) = source
        .optional_call_in::<(wit::Instance, &str, Option<&str>), Answer, ()>(
            index,
            |instance| (instance, entity, cursor),
            |_| (),
            |_| (),
        )
        .await?;
    match answer.map_err(convert::error_from(source.needles()))? {
        WitUnderAnswer::NotOffered => Ok(UnderAnswer::NotOffered),
        WitUnderAnswer::Walked(WitWalked { items, cursor }) => {
            let mut walked = Vec::with_capacity(items.len());
            for item in items {
                walked.extend(source.crossed(convert::sync_item(item)?).await);
            }
            Ok(UnderAnswer::Walked {
                items: walked,
                cursor,
            })
        }
    }
}
