//! Code reads, a family of `knobas:adapter@1.8.0` (spec #2638): a code host's and a CI server's reads and drawing calls: the stored tree, the blob, the view at a tip, the refresh under a parent, the mirror views, the tree ask and the tip branch.
//!
//! The host's half of `wit/code-reads.wit`. A function of this family puts here:
//! the index of its optional export in [`Exports`], found by
//! [`Exports::lookup`] at load; the forwarding its `Source` method makes,
//! which `WasmSource`'s method calls in one line; the `Host` impl of an
//! import on `HostState`; and in [`trim`], the descriptor keys a component
//! built against 1.7.0 or earlier could not have declared. A function that
//! outgrows a few lines here gets a submodule, as [`mirror`] does: its
//! exports a field of [`Exports`], its trim called from [`trim`].

use knobas_source::view::{SourceView, WithStanding};
use knobas_source::{Source, SourceDescriptor, SourceError};
use wasmtime::component::{Component, ComponentExportIndex};

use crate::source::WasmSource;
use crate::{LoadError, Version, convert, wit};

/// The interface the view with its standing is in.
const VIEWS_EXPORT: &str = "knobas:adapter/views";

/// The family's optional exports, as the component exports them.
#[derive(Debug, Default)]
pub(crate) struct Exports {
    /// `mirrors`' drawing calls (1.8.0, #2677).
    pub(crate) mirrors: mirror::Exports,
    /// `views.view-with-standing` (1.8.0, #2674).
    view_with_standing: Option<ComponentExportIndex>,
}

impl Exports {
    /// Find the family's exports in `component` (`crate::optional_export`).
    pub(crate) fn lookup(component: &Component) -> Result<Self, LoadError> {
        Ok(Self {
            mirrors: mirror::Exports::lookup(component)?,
            view_with_standing: crate::optional_export(
                component,
                VIEWS_EXPORT,
                "view-with-standing",
            )?,
        })
    }
}

/// `views.view-with-standing` where the component exports it (#2674), on a
/// fresh instance within the adapter's deadline and memory cap and with its
/// HTTP allowance, as `source.view` is read; and `source.view`'s answer with
/// no standing where it does not: a component built against 1.7.0 or
/// earlier. An answer that does not decode fails the read, naming the
/// adapter.
pub(crate) async fn view_with_standing(
    source: &WasmSource,
    entity: &str,
    section: Option<&str>,
) -> Result<WithStanding<Option<SourceView>>, SourceError> {
    let Some(index) = source
        .adapter()
        .inner
        .families
        .code_reads
        .view_with_standing
    else {
        return Ok(WithStanding::unsaid(source.view(entity, section).await?));
    };
    type Answer = (Result<String, wit::SourceError>,);
    let (entity, section) = (entity.to_owned(), section.map(str::to_owned));
    let answer = source
        .optional_read::<(wit::Instance, String, Option<String>), Answer>(index, |instance| {
            (instance, entity, section)
        })
        .await?;
    source
        .decode_named(
            Some(answer.map_err(convert::error_from(source.needles()))?),
            "view",
        )
        .map(|answer| answer.unwrap_or_else(|| WithStanding::unsaid(None)))
}

/// Drop from `descriptor` what a component built against `version` could
/// not have declared, as `source::descriptor` drops `web_sign_in`.
pub(crate) fn trim(version: Version, descriptor: &mut SourceDescriptor) {
    mirror::trim(version, descriptor);
}

pub(crate) mod mirror;
