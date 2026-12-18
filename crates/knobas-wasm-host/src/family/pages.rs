//! Pages, a family of `knobas:adapter@1.9.0` (spec #2719): a custom role's page, which the adapter composes from blocks and knobas draws.
//!
//! The host's half of `wit/pages.wit` (ADR-0066). The page's declaration
//! is a constant in the descriptor, a custom role's claim's `page` (#2725),
//! so nothing crosses the WIT for it: this module drops it from a component
//! built before [`PAGES_FROM`], which could not have declared it. The page's
//! reads and draws join [`Exports`] as they cross: the view of an address
//! (#2726) first, then the rail of a source's page (#2735), and the rows a
//! filter left out, read by their keys (#2766). The rail drawn handed the
//! mirror's counts beside its records (`rail-counts`, 1.12.0, #2826) is
//! asked in place of `rail-draw` where the component exports it, and a
//! list address's draw handed them (`page-counts`, 1.20.0, #3060) in place
//! of `page-draw`. A source
//! action sent directly (`direct-actions`, 1.15.0, #2874) is called as a
//! password write is ([`direct_action`]).

use knobas_source::direct::{DirectAction, DirectAnswer, DirectField, DirectLine};
use knobas_source::page::{PageAddress, PageRail, PageRecord, RecordCount};
use knobas_source::table::TableRow;
use knobas_source::view::SourceView;
use knobas_source::{SourceDescriptor, SourceError};
use wasmtime::component::{Component, ComponentExportIndex};
use zeroize::Zeroize as _;

use crate::redact::{Needles, Quoted};
use crate::source::WasmSource;
use crate::{LoadError, Version, convert, wit};

/// The interface the view of an address is exported in.
const PAGE_VIEWS_EXPORT: &str = "knobas:adapter/page-views";

/// The interface the page's draws from the mirror are exported in (#2738).
const PAGE_DRAWS_EXPORT: &str = "knobas:adapter/page-draws";

/// The interface the rail drawn handed the mirror's counts is exported in
/// (1.12.0, #2826).
const RAIL_COUNTS_EXPORT: &str = "knobas:adapter/rail-counts";

/// The interface a list drawn handed the mirror's counts is exported in
/// (1.20.0, #3060).
const PAGE_COUNTS_EXPORT: &str = "knobas:adapter/page-counts";

/// The interface a call tree's branch read is exported in (1.17.0, #2982).
const PAGE_BRANCHES_EXPORT: &str = "knobas:adapter/page-branches";

/// The interface a source action sent directly is exported in (1.15.0,
/// #2874).
const DIRECT_ACTIONS_EXPORT: &str = "knobas:adapter/direct-actions";

/// The version from which a kind's `opens_at` names the kinds handed beside
/// its items (`with`, #2937): a component built [`Version::before`] it has
/// them dropped, so its draws and reads are asked as before.
pub(crate) const WITH_FROM: Version = Version {
    major: 1,
    minor: 16,
    patch: 0,
};

/// The version from which a kind's `opens_at` names the items handed
/// beside its items by a key their payload builds (`beside`, #3066): a
/// component built [`Version::before`] it has them dropped.
pub(crate) const BESIDE_FROM: Version = Version {
    major: 1,
    minor: 20,
    patch: 0,
};

/// The version from which a page table holds chip and span cells (spec
/// #2939, #2941): a component built [`Version::before`] it has every such
/// cell dropped ([`trim_view`], [`trim_rows`]), so it draws as before.
pub(crate) const CELLS_FROM: Version = Version {
    major: 1,
    minor: 16,
    patch: 0,
};

/// The version from which a values by step block says its `view` and
/// `pick` (#2942), `keys` and `unset` (#2944); a column its `number`,
/// `kind`, `began` and `ended` (#2942), `loop` and `passes` (#2946),
/// `keeps` (#2947), `called` and `lines` (#2945); and a write its `side`
/// and `expression` (#2942), all of spec #2939. From it too a steps bar's
/// tick may leave out its `label` and hand its `number` (#2962). A
/// component built [`Version::before`] it has each dropped
/// ([`trim_steps`]), so it draws as before.
pub(crate) const STEPS_FROM: Version = Version {
    major: 1,
    minor: 16,
    patch: 0,
};

/// The version from which a values by step column, or a loop's pass, says
/// its entries as several `runs` (#2964), merged after v3.4.0-rc9 released
/// 1.16.0: a component built [`Version::before`] it has them dropped
/// ([`trim_runs`]), each column read as one run from `first` to `last`, as
/// an rc9 knobas reads the same bytes. Nothing is repaired: columns whose
/// runs interleaved then overlap, which clause 44 names.
pub(crate) const RUNS_FROM: Version = Version {
    major: 1,
    minor: 17,
    patch: 0,
};

/// The version from which a values by step block says its `earlier` and
/// `later`, the ways to the entries before its window and back to the newest
/// (#2959): a component built [`Version::before`] it has both dropped
/// ([`trim_window_links`]), so the block draws as before, its window said.
pub(crate) const WINDOW_LINKS_FROM: Version = Version {
    major: 1,
    minor: 17,
    patch: 0,
};

/// The version from which a page's blocks say the words of #2976: a step of
/// a steps bar its `loop`, a values by step block its `values`, a picture
/// drawn as a dialog its `heading`, and a table's instant column its
/// `grain`. A component built [`Version::before`] it has each dropped
/// ([`trim_words`]), so it draws as before.
pub(crate) const WORDS_FROM: Version = Version {
    major: 1,
    minor: 17,
    patch: 0,
};

/// The version from which a table may be narrowed as the reader types
/// (#2974): a column marked `searched`, a table's `total`, a search's `ask`,
/// and the `pairs` cell. A component built [`Version::before`] it has each
/// dropped ([`trim_narrowing`], [`trim_rows`]), a pairs cell an empty cell in
/// its place, so its list draws as before.
pub(crate) const NARROW_FROM: Version = Version {
    major: 1,
    minor: 17,
    patch: 0,
};

/// The version from which an item's first tab says its way in (#2972): a
/// panel, a lead and a links block; a page head its `keys`; a table row its
/// `state` and `tone`, its column its `since`, its cells a `length` and
/// `chips`; and a values by step block the view `lives`. A component built
/// [`Version::before`] it has each dropped ([`trim_way_in`], [`trim_rows`]),
/// and nothing is repaired: a panel stands as its block, a lead and a links
/// block as an empty stack, a length and chips as an empty cell, a `lives`
/// block offers the reader's views.
pub(crate) const WAY_IN_FROM: Version = Version {
    major: 1,
    minor: 17,
    patch: 0,
};

/// The version from which a held file carries a `tag` and a values by step
/// block carries `open` for a link from outside the block (#2973): a component
/// built [`Version::before`] it has both dropped ([`trim_value_dialog`]), so
/// its chips and blocks draw as before.
pub(crate) const VALUE_DIALOG_FROM: Version = Version {
    major: 1,
    minor: 17,
    patch: 0,
};

/// The version from which a picture block says its `dialog` and a mark its
/// `detail` (spec #2939, #2949): a component built [`Version::before`] it
/// has both dropped ([`trim_pictures`]), so its picture is drawn inline.
pub(crate) const DIALOG_FROM: Version = Version {
    major: 1,
    minor: 16,
    patch: 0,
};

/// The version from which a source action may be declared direct only, a
/// form's *Save* carry an ask and a form name an address after (spec
/// #2879, #2882): a component built [`Version::before`] it has all three
/// dropped ([`trim`], [`trim_forms`]), so its form saves as in 1.15.0.
pub(crate) const DIRECT_ONLY_FROM: Version = Version {
    major: 1,
    minor: 16,
    patch: 0,
};

/// The version from which a form holds a loose-file field and a direct
/// action carries bytes (spec #2879, #2883): a component built
/// [`Version::before`] it has every loose-file field dropped from its forms
/// ([`trim_forms`]), and is never handed a bytes value ([`direct_action`]).
pub(crate) const LOOSE_FIELDS_FROM: Version = Version {
    major: 1,
    minor: 16,
    patch: 0,
};

/// The version from which a form carries proposed values and a proposal
/// (#3019): a component built [`Version::before`] it has `proposal` and every
/// field's `proposed` dropped ([`trim_forms`]), so its form draws as before.
pub(crate) const FORM_PROPOSAL_FROM: Version = Version {
    major: 1,
    minor: 18,
    patch: 0,
};

/// The version from which a call tree row (#3039) and a table's `state` cell
/// (#3041) carry a `below` state: a component built [`Version::before`] it
/// has every `below` dropped ([`trim_call_rows`], [`trim_rows`]), in views,
/// branch reads and row reads alike, so its trees and tables draw as before.
pub(crate) const BELOW_FROM: Version = Version {
    major: 1,
    minor: 19,
    patch: 0,
};

/// The version from which a view names the `zone` its times are said in
/// (#3002), a table's column its `align`, and a call tree's row a `length`
/// among its quiet values (both #3014): a component built
/// [`Version::before`] it has each dropped ([`trim_times`],
/// [`trim_call_rows`]), in views and branch reads alike, so its times are
/// the reader's clock and its columns and rows draw as before.
pub(crate) const TIMES_FROM: Version = Version {
    major: 1,
    minor: 21,
    patch: 0,
};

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
    /// `page-views.page-older` (1.9.0, #2747).
    page_older: Option<ComponentExportIndex>,
    /// `page-views.page-rows` (1.9.0, #2766).
    page_rows: Option<ComponentExportIndex>,
    /// `page-draws.page-draw` (1.9.0, #2738).
    page_draw: Option<ComponentExportIndex>,
    /// `page-draws.rail-draw` (1.9.0, #2739).
    rail_draw: Option<ComponentExportIndex>,
    /// `rail-counts.rail-draw-with-counts` (1.12.0, #2826).
    rail_draw_with_counts: Option<ComponentExportIndex>,
    /// `page-counts.page-draw-with-counts` (1.20.0, #3060).
    page_draw_with_counts: Option<ComponentExportIndex>,
    /// `direct-actions.direct-action` (1.15.0, #2874).
    direct_action: Option<ComponentExportIndex>,
    /// `page-branches.page-branch` (1.17.0, #2982).
    page_branch: Option<ComponentExportIndex>,
}

impl Exports {
    /// Find the family's exports in `component` (`crate::optional_export`).
    pub(crate) fn lookup(component: &Component) -> Result<Self, LoadError> {
        Ok(Self {
            page_view: crate::optional_export(component, PAGE_VIEWS_EXPORT, "page-view")?,
            page_rail: crate::optional_export(component, PAGE_VIEWS_EXPORT, "page-rail")?,
            page_older: crate::optional_export(component, PAGE_VIEWS_EXPORT, "page-older")?,
            page_rows: crate::optional_export(component, PAGE_VIEWS_EXPORT, "page-rows")?,
            page_draw: crate::optional_export(component, PAGE_DRAWS_EXPORT, "page-draw")?,
            rail_draw: crate::optional_export(component, PAGE_DRAWS_EXPORT, "rail-draw")?,
            rail_draw_with_counts: crate::optional_export(
                component,
                RAIL_COUNTS_EXPORT,
                "rail-draw-with-counts",
            )?,
            page_draw_with_counts: crate::optional_export(
                component,
                PAGE_COUNTS_EXPORT,
                "page-draw-with-counts",
            )?,
            direct_action: crate::optional_export(
                component,
                DIRECT_ACTIONS_EXPORT,
                "direct-action",
            )?,
            page_branch: crate::optional_export(component, PAGE_BRANCHES_EXPORT, "page-branch")?,
        })
    }

    /// Whether the component draws its rail handed the mirror's counts
    /// (`rail-counts`, 1.12.0, #2826).
    pub(crate) fn draws_rail_with_counts(&self) -> bool {
        self.rail_draw_with_counts.is_some()
    }

    /// Whether the component draws a page's list handed the mirror's
    /// counts (`page-counts`, 1.20.0, #3060).
    pub(crate) fn draws_lists_with_counts(&self) -> bool {
        self.page_draw_with_counts.is_some()
    }
}

/// Drop the direct actions from the descriptor of a component that exports
/// no `direct-action` (any built against 1.14.0 or earlier, #2874): the host
/// would refuse every one, so it declares none, and a form's *Test* on it is
/// refused by clause 46's rule before anything is pressed.
pub(crate) fn trim_direct(source: &Exports, descriptor: &mut SourceDescriptor) {
    if source.direct_action.is_none() {
        descriptor.direct_actions.clear();
    }
}

/// `direct-actions.direct-action` (1.15.0, #2874, ADR-0065): one source
/// action sent directly, once and never queued, on a fresh instance as a
/// password write is (`passwords::secret_call`): every log line the component
/// writes during the call dropped, none of its requests sent twice, and
/// every secret value the action carries redacted from its error and from
/// the decoder's words, and every loose file's text too, wherever a run of
/// it stands (#2883, [`Quoted`]). A loose file past
/// [`knobas_source::view::BYTES_CAP`] is refused, nothing sent. Refused by name with nothing sent
/// ([`knobas_source::direct::undeclared`], battery clause 47) for an action
/// the descriptor does not declare direct and for a component that exports
/// no `direct-action`. It needs no permission: a source action needs none.
pub(crate) async fn direct_action(
    source: &WasmSource,
    action: DirectAction,
) -> Result<DirectAnswer, SourceError> {
    let descriptor = source.descriptor_ref();
    let Some(index) = source.adapter().inner.families.pages.direct_action else {
        return Err(knobas_source::direct::undeclared(
            &descriptor.id,
            &action.id,
        ));
    };
    descriptor.declares_direct(&action.id)?;
    if source.adapter().version().before(LOOSE_FIELDS_FROM)
        && let Some(field) = action
            .fields
            .iter()
            .find(|field| matches!(field, DirectField::Bytes { .. }))
    {
        return Err(SourceError::protocol(format!(
            "{} adapter is built against knobas:adapter@{}, which hands no loose file to a direct \
             action, so the field {:?} was not sent and nothing was",
            source.adapter().kind(),
            source.adapter().version(),
            field.id()
        )));
    }
    if let Some((id, size)) = action.fields.iter().find_map(|field| {
        field
            .bytes()
            .filter(|bytes| bytes.len() as u64 > knobas_source::view::BYTES_CAP)
            .map(|bytes| (field.id(), bytes.len()))
    }) {
        return Err(SourceError::protocol(format!(
            "the field {id:?} holds {size} bytes, more than the {} MiB a loose file is handed to a \
             direct action at, so nothing was sent",
            knobas_source::view::BYTES_CAP / (1024 * 1024)
        )));
    }
    let protected = Needles::new(action.secrets().map(|secret| secret.expose().to_owned()));
    let answer = crate::family::passwords::secret_call(
        source,
        index,
        convert::to_json(&action),
        protected.clone(),
        "its direct action answered no direct answer",
    )
    .await;
    // A loose file's text (#2883) is kept out of the error and the answer as
    // a secret is, wherever a run of it stands ([`Quoted`]).
    let quoted = Quoted::new(action.fields.iter().filter_map(DirectField::bytes));
    let answer = answer.map_err(|error| quoted.redact_error(error))?;
    Ok(redacted(answer, |words| {
        quoted.redact_text(&protected.redact_text(words))
    }))
}

/// `answer` with `protect` run over its words: a
/// *Done* line's text and a refusal's reason, which the app draws beside the
/// form, so an adapter that repeats a secret it was handed leaks none (spec
/// #2870, story 50), as [`crate::family::passwords::secret_call`] takes them
/// out of its error. The words as the component wrote them are cleared.
fn redacted(answer: DirectAnswer, protect: impl Fn(&str) -> String) -> DirectAnswer {
    let clean = |mut words: String| {
        let kept = protect(&words);
        words.zeroize();
        kept
    };
    match answer {
        DirectAnswer::Done { line } => DirectAnswer::Done {
            line: line.map(|line| DirectLine {
                text: clean(line.text),
                tone: line.tone,
            }),
        },
        DirectAnswer::Refused { reason } => DirectAnswer::Refused {
            reason: clean(reason),
        },
    }
}

/// `page-views.page-view` where the component exports it (#2726), on a
/// fresh instance within the adapter's deadline and memory cap and with its
/// HTTP allowance; and the trait's default, no page, where it does not: a
/// component built against 1.8.0 or earlier. An answer that does not decode
/// fails the read, naming the adapter, and so does a view whose tables do not
/// name themselves apart (#2773, `SourceView::check_tables`): a read of one
/// table's rows could not say which it is of.
pub(crate) async fn page_view(
    source: &WasmSource,
    address: &PageAddress,
) -> Result<Option<SourceView>, SourceError> {
    let Some(index) = source.adapter().inner.families.pages.page_view else {
        return Ok(None);
    };
    type Answer = (Result<Option<String>, wit::SourceError>,);
    let (path, address) = (&address.path, convert::to_json(address));
    let answer = source
        .optional_read::<(wit::Instance, String), Answer>(index, |instance| (instance, address))
        .await?;
    let view: Option<SourceView> = source.decode_named(
        answer.map_err(convert::error_from(source.needles()))?,
        "page view",
    )?;
    tables_apart(source, path, view)
}

/// `view` if its tables name themselves apart (#2773,
/// `SourceView::check_tables`), and a failed read naming the adapter and
/// `path` if they do not: what every page view the host decodes is held
/// to, [`page_view`]'s and the one handed the payload (#2808). Held to the
/// component's version first ([`trim_view`]).
pub(crate) fn tables_apart(
    source: &WasmSource,
    path: &str,
    view: Option<SourceView>,
) -> Result<Option<SourceView>, SourceError> {
    let view = trimmed(source, view);
    if let Some(Err(error)) = view.as_ref().map(SourceView::check_tables) {
        return Err(SourceError::protocol(format!(
            "{} adapter: page view of {:?}: {error}",
            source.adapter().kind(),
            path
        )));
    }
    Ok(view)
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
    let rail: Option<PageRail> = source.decode_named(
        answer.map_err(convert::error_from(source.needles()))?,
        "page rail",
    )?;
    Ok(trimmed_rail(source, rail))
}

/// `rail` held to the version its component is built against
/// ([`trim_rail`]).
fn trimmed_rail(source: &WasmSource, mut rail: Option<PageRail>) -> Option<PageRail> {
    if let Some(rail) = &mut rail {
        trim_rail(source.adapter().version(), rail);
    }
    rail
}

/// Drop from `rail` what a component built against `version` could not have
/// sent: before 1.21.0, what a count says can be read (#3020), so the count
/// stays the adapter's own.
fn trim_rail(version: Version, rail: &mut PageRail) {
    if version.before(crate::declared_paths::UNREAD_FROM) {
        for count in rail.every_count_mut() {
            count.unread = None;
        }
    }
}

/// `page-views.page-older` where the component exports it (#2747), as
/// [`page_view`] reads; and the trait's default, no older rows, where it
/// does not. Each item is checked as a synced one is. `table` names the
/// table the rows are of (#2773).
pub(crate) async fn page_older(
    source: &WasmSource,
    address: &PageAddress,
    table: &str,
    before: &str,
    count: u32,
) -> Result<Option<Vec<knobas_source::SyncItem>>, SourceError> {
    let Some(index) = source.adapter().inner.families.pages.page_older else {
        return Ok(None);
    };
    type Answer = (Result<Option<Vec<wit::SyncItem>>, wit::SourceError>,);
    let (address, table, before) = (
        convert::to_json(address),
        table.to_owned(),
        before.to_owned(),
    );
    let answer = source
        .optional_read::<(wit::Instance, String, String, String, u32), Answer>(index, |instance| {
            (instance, address, table, before, count)
        })
        .await?;
    answer
        .map_err(convert::error_from(source.needles()))?
        .map(|items| items.into_iter().map(convert::sync_item).collect())
        .transpose()
}

/// `page-views.page-rows` where the component exports it (#2766), as
/// [`page_view`] reads; and the trait's default, no rows by key, where it
/// does not. An answer that does not decode fails the read, naming the
/// adapter. `table` names the table the rows are of (#2773).
pub(crate) async fn page_rows(
    source: &WasmSource,
    address: &PageAddress,
    table: &str,
    keys: &[String],
) -> Result<Option<Vec<TableRow>>, SourceError> {
    let Some(index) = source.adapter().inner.families.pages.page_rows else {
        return Ok(None);
    };
    type Answer = (Result<Option<String>, wit::SourceError>,);
    let (address, table, keys) = (convert::to_json(address), table.to_owned(), keys.to_vec());
    let answer = source
        .optional_read::<(wit::Instance, String, String, Vec<String>), Answer>(index, |instance| {
            (instance, address, table, keys)
        })
        .await?;
    let mut rows: Option<Vec<TableRow>> = source.decode_named(
        answer.map_err(convert::error_from(source.needles()))?,
        "page rows",
    )?;
    if let Some(rows) = &mut rows {
        trim_rows(source.adapter().version(), rows);
    }
    Ok(rows)
}

/// `page-branches.page-branch` where the component exports it (#2982), as
/// [`page_rows`] reads; and the trait's default, no branch read, where it
/// does not. An answer that does not decode fails the read, naming the
/// adapter.
pub(crate) async fn page_branch(
    source: &WasmSource,
    address: &PageAddress,
    key: &str,
) -> Result<Option<Vec<knobas_source::call_tree::CallRow>>, SourceError> {
    let Some(index) = source.adapter().inner.families.pages.page_branch else {
        return Ok(None);
    };
    type Answer = (Result<Option<String>, wit::SourceError>,);
    let (address, key) = (convert::to_json(address), key.to_owned());
    let answer = source
        .optional_read::<(wit::Instance, String, String), Answer>(index, |instance| {
            (instance, address, key)
        })
        .await?;
    let mut rows: Option<Vec<knobas_source::call_tree::CallRow>> = source.decode_named(
        answer.map_err(convert::error_from(source.needles()))?,
        "a call tree's branch",
    )?;
    if let Some(rows) = &mut rows {
        trim_call_rows(source.adapter().version(), rows);
    }
    Ok(rows)
}

/// `view`, `source`'s answer, held to its version ([`trim_view`]): what
/// every view the host decodes passes, an item's and a mirror's as a
/// page's, so a component built before 1.16.0 draws no chip, no span, no
/// *Step by step* and no parameter wherever a table or a values by step
/// block stands (#2941, #2942).
pub(crate) fn trimmed(source: &WasmSource, mut view: Option<SourceView>) -> Option<SourceView> {
    if let Some(view) = &mut view {
        trim_view(source.adapter().version(), view);
    }
    view
}

/// Drop from `view` what a component built against `version` could not
/// have drawn: before 1.16.0, every chip and span cell of its tables, each
/// an empty cell in its place ([`CELLS_FROM`], #2941), every field
/// [`STEPS_FROM`] names of its values by step blocks ([`trim_steps`]),
/// a picture's dialog ([`trim_pictures`]), and a form's ask and address
/// after ([`trim_forms`]); before 1.17.0, a values by step block's window
/// links ([`trim_window_links`]) and the words of #2976 ([`trim_words`]);
/// before 1.21.0, its `zone`, its columns' `align` and its tree rows' quiet
/// lengths ([`trim_times`]).
pub(crate) fn trim_view(version: Version, view: &mut SourceView) {
    use knobas_source::view::Block;
    trim_pictures(version, view);
    trim_steps(version, view);
    trim_runs(version, view);
    trim_window_links(version, view);
    trim_words(version, view);
    trim_value_dialog(version, view);
    trim_forms(version, view);
    trim_narrowing(version, view);
    trim_way_in(version, view);
    trim_times(version, view);
    if version.before(BELOW_FROM) {
        view.each_block_mut(|block| {
            if let Block::Table { rows, .. } = block {
                trim_rows(version, rows);
            }
        });
    }
}

/// [`trim_view`] for a view's times and the column at the right: before
/// [`TIMES_FROM`] the view's `zone` (#3002), each table column's `align`
/// (#3014) and what [`trim_call_rows`] drops of a call tree.
fn trim_times(version: Version, view: &mut SourceView) {
    use knobas_source::view::Block;
    if !version.before(TIMES_FROM) {
        return;
    }
    view.zone = None;
    view.each_block_mut(|block| match block {
        Block::CallTree { rows } => trim_call_rows(version, rows),
        Block::Table { columns, .. } => {
            columns.iter_mut().for_each(|column| column.align = None);
        }
        _ => {}
    });
}

/// Drop from `rows` what a component built against `version` could not have
/// sent on a call tree row: before [`BELOW_FROM`] (#3039), every
/// row's `below` state, and before [`TIMES_FROM`] (#3014) every `length`
/// among its quiet values, recursively, in views and branch reads alike.
pub(crate) fn trim_call_rows(version: Version, rows: &mut [knobas_source::call_tree::CallRow]) {
    use knobas_source::view::ViewValue;
    if !version.before(TIMES_FROM) {
        return;
    }
    for row in rows {
        if version.before(BELOW_FROM) {
            row.below = None;
        }
        row.quiet
            .retain(|value| !matches!(value, ViewValue::Length { .. }));
        trim_call_rows(version, &mut row.rows);
    }
}

/// [`trim_view`] for an item's way in (#2972): before [`WAY_IN_FROM`] a
/// panel stands as its block, a lead and a links block as an empty stack, a
/// page head drops its `keys`, a table column its `since`, and a values by
/// step block that names `lives` names no view. A row's are [`trim_rows`]'.
fn trim_way_in(version: Version, view: &mut SourceView) {
    use knobas_source::view::{Block, VALUES_LIVES};
    if !version.before(WAY_IN_FROM) {
        return;
    }
    // The panels first, each in its block's place, until none stands: the
    // walk goes on into the block that took a panel's place, never back to
    // it, so a block a panel held is trimmed below like any other.
    while view
        .every_block()
        .iter()
        .any(|block| matches!(block, Block::Panel { .. }))
    {
        view.each_block_mut(|block| {
            if let Block::Panel { block: inner, .. } = block {
                *block = std::mem::replace(&mut **inner, Block::Stack { blocks: Vec::new() });
            }
        });
    }
    view.each_block_mut(|block| match block {
        Block::Lead { .. } | Block::Links { .. } => {
            *block = Block::Stack { blocks: Vec::new() };
        }
        Block::PageHead { keys, .. } => keys.clear(),
        Block::Table { columns, .. } => {
            columns.iter_mut().for_each(|column| column.since = None);
        }
        Block::ValuesByStep { view, .. } if view.as_deref() == Some(VALUES_LIVES) => *view = None,
        _ => {}
    });
}

/// [`trim_view`] for values by step blocks: before [`STEPS_FROM`], every
/// field it names, so the block draws as before. A loop's passes go with
/// it, and what they would say with them. A steps bar's tick keeps its
/// label and drops a `number` (#2962), which an older knobas never read.
fn trim_steps(version: Version, view: &mut SourceView) {
    use knobas_source::view::Block;
    if !version.before(STEPS_FROM) {
        return;
    }
    view.each_block_mut(|block| {
        if let Block::Steps { steps, .. } = block {
            for pass in steps.iter_mut().flat_map(|step| step.passes.iter_mut()) {
                pass.number = None;
            }
        }
        if let Block::ValuesByStep {
            view,
            pick,
            keys,
            unset,
            columns,
            writes,
            ..
        } = block
        {
            (*view, *pick) = (None, None);
            keys.clear();
            unset.clear();
            for column in columns {
                (column.number, column.kind) = (None, None);
                (column.began, column.ended) = (None, None);
                column.looped = None;
                column.passes.clear();
                column.keeps.clear();
                column.called.clear();
                column.lines.clear();
            }
            for write in writes {
                (write.side, write.expression) = (None, None);
            }
        }
    });
}

/// [`trim_view`] for a values by step column's `runs`: before [`RUNS_FROM`]
/// (#2964) each column's and each pass's are dropped, and nothing else.
fn trim_runs(version: Version, view: &mut SourceView) {
    use knobas_source::view::Block;
    if !version.before(RUNS_FROM) {
        return;
    }
    view.each_block_mut(|block| {
        if let Block::ValuesByStep { columns, .. } = block {
            for column in columns {
                column.runs.clear();
                for pass in &mut column.passes {
                    pass.runs.clear();
                }
            }
        }
    });
}

/// [`trim_view`] for a values by step block's `earlier` and `later`: before
/// [`WINDOW_LINKS_FROM`] (#2959) both are dropped and its `window` kept.
fn trim_window_links(version: Version, view: &mut SourceView) {
    use knobas_source::view::Block;
    if !version.before(WINDOW_LINKS_FROM) {
        return;
    }
    view.each_block_mut(|block| {
        if let Block::ValuesByStep { earlier, later, .. } = block {
            (*earlier, *later) = (None, None);
        }
    });
}

/// [`trim_view`] for the words of #2976: before [`WORDS_FROM`] a step's
/// `loop`, a values by step block's `values`, a picture's `heading` and a
/// table column's `grain` are dropped, so each draws as before.
fn trim_words(version: Version, view: &mut SourceView) {
    use knobas_source::view::Block;
    if !version.before(WORDS_FROM) {
        return;
    }
    view.each_block_mut(|block| match block {
        Block::Steps { steps, .. } => steps.iter_mut().for_each(|step| step.looped = None),
        Block::ValuesByStep { values, .. } => *values = None,
        Block::Picture { heading, .. } => *heading = None,
        Block::Table { columns, .. } => {
            columns.iter_mut().for_each(|column| column.grain = None);
        }
        _ => {}
    });
}

/// [`trim_view`] for a held file's `tag` and a values by step block's `open`
/// key (#2973): before [`VALUE_DIALOG_FROM`] both are dropped, so an older
/// component draws as before.
fn trim_value_dialog(version: Version, view: &mut SourceView) {
    use knobas_source::view::{Block, HeldValue};
    if !version.before(VALUE_DIALOG_FROM) {
        return;
    }
    let untag = |value: &mut HeldValue| {
        if let HeldValue::File { tag, .. } = value {
            *tag = None;
        }
    };
    view.each_block_mut(|block| match block {
        Block::ValuesByStep {
            open,
            writes,
            before,
            ..
        } => {
            *open = None;
            for write in writes {
                if let Some(value) = &mut write.before {
                    untag(value);
                }
                if let Some(value) = &mut write.after {
                    untag(value);
                }
            }
            if let Some(before) = before {
                for held in &mut before.values {
                    untag(&mut held.value);
                }
            }
        }
        Block::Timeline { entries, .. } => {
            for change in entries.iter_mut().flat_map(|entry| &mut entry.changes) {
                if let Some(value) = &mut change.before {
                    untag(value);
                }
                if let Some(value) = &mut change.after {
                    untag(value);
                }
            }
        }
        _ => {}
    });
}

/// [`trim_view`] for a list narrowed as the reader types (#2974): before
/// [`NARROW_FROM`] a column's `searched`, a table's `total` and a search's
/// `ask` are dropped; [`trim_rows`] empties its pairs cells.
fn trim_narrowing(version: Version, view: &mut SourceView) {
    use knobas_source::view::Block;
    if !version.before(NARROW_FROM) {
        return;
    }
    view.each_block_mut(|block| match block {
        Block::Table { columns, total, .. } => {
            *total = None;
            columns
                .iter_mut()
                .for_each(|column| column.searched = false);
        }
        Block::Filters {
            search: Some(search),
            ..
        } => search.ask = None,
        _ => {}
    });
}

/// [`trim_view`] for pictures: before 1.16.0 ([`DIALOG_FROM`], #2949) a
/// picture's `dialog` and each mark's `detail` are dropped, so the picture
/// is drawn inline as before.
fn trim_pictures(version: Version, view: &mut SourceView) {
    use knobas_source::view::Block;
    if !version.before(DIALOG_FROM) {
        return;
    }
    view.each_block_mut(|block| {
        if let Block::Picture { dialog, marks, .. } = block {
            *dialog = None;
            for mark in marks {
                mark.detail = None;
            }
        }
    });
}

/// [`trim_view`] for forms: before [`DIRECT_ONLY_FROM`] (#2882) a form's
/// address after and each of its actions' ask are dropped, so *Save* asks
/// nothing and the form stays once a direct write is done; before
/// [`LOOSE_FIELDS_FROM`] (#2883) each loose-file field; and before
/// [`FORM_PROPOSAL_FROM`] (#3019) a form's `proposal` and every field's
/// `proposed` value.
fn trim_forms(version: Version, view: &mut SourceView) {
    use knobas_source::view::{Block, FormKind};
    if !version.before(FORM_PROPOSAL_FROM)
        && !version.before(DIRECT_ONLY_FROM)
        && !version.before(LOOSE_FIELDS_FROM)
    {
        return;
    }
    view.each_block_mut(|block| {
        if let Block::Form {
            save,
            test,
            after,
            proposal,
            fields,
            ..
        } = block
        {
            if version.before(FORM_PROPOSAL_FROM) {
                *proposal = None;
                for field in fields.iter_mut() {
                    field.kind.clear_proposed();
                }
            }
            if version.before(LOOSE_FIELDS_FROM) {
                fields.retain(|field| !matches!(field.kind, FormKind::LooseFile { .. }));
            }
            if !version.before(DIRECT_ONLY_FROM) {
                return;
            }
            *after = None;
            save.ask = None;
            if let Some(test) = test {
                test.ask = None;
            }
        }
    });
}

/// [`trim_view`] for rows, those read by key and past the mirror too: each
/// chip and span cell an empty cell in its place before 1.16.0
/// ([`CELLS_FROM`]); before 1.17.0 each pairs cell ([`NARROW_FROM`], #2974)
/// and each length and chips cell, and a row's `state` and `tone`
/// ([`WAY_IN_FROM`], #2972), so a row lines up with its view's columns.
pub(crate) fn trim_rows(version: Version, rows: &mut [TableRow]) {
    use knobas_source::view::ViewValue;
    if !version.before(BELOW_FROM) {
        return;
    }
    let way_in = version.before(WAY_IN_FROM);
    let cells = version.before(CELLS_FROM);
    for row in rows.iter_mut() {
        if way_in {
            row.state.clear();
            row.tone = None;
        }
        for cell in &mut row.cells {
            if let Some(ViewValue::State { below, .. }) = cell {
                *below = None;
                continue;
            }
            if !way_in {
                continue;
            }
            let gone = match cell {
                Some(ViewValue::Chip(_) | ViewValue::Span { .. }) => cells,
                Some(
                    ViewValue::Pairs { .. } | ViewValue::Length { .. } | ViewValue::Chips { .. },
                ) => true,
                _ => false,
            };
            if gone {
                *cell = None;
            }
        }
    }
}

/// `page-draws.page-draw` of `address` from `records` (#2738), a pure
/// drawing call ([`super::code_reads::pure`]): `None` where the component
/// exports none, draws nothing, the call fails, or the view's tables do not
/// name themselves apart (#2773), and the page waits for the source.
pub(crate) fn page_draw(
    source: &WasmSource,
    address: &PageAddress,
    records: &[PageRecord],
) -> Option<SourceView> {
    let index = source.adapter().inner.families.pages.page_draw?;
    let params = (
        source.instance().clone(),
        convert::to_json(address),
        records.iter().map(convert::to_json).collect::<Vec<_>>(),
    );
    let view: SourceView = super::code_reads::pure(
        source,
        Some(index),
        "page-draw",
        params,
        &format!("drawing page address {:?} from the mirror", address.path),
        "the page waits for the source",
    )?;
    drawn(source, address, view)
}

/// `page-counts.page-draw-with-counts` of `address` from `records` and the
/// mirror's `counts` (1.20.0, #3060), a pure drawing call as [`page_draw`]
/// is; [`page_draw`] from the records alone where the component exports
/// none, as one built against 1.19.0 or earlier.
pub(crate) fn page_draw_with_counts(
    source: &WasmSource,
    address: &PageAddress,
    records: &[PageRecord],
    counts: &[RecordCount],
) -> Option<SourceView> {
    let Some(index) = source.adapter().inner.families.pages.page_draw_with_counts else {
        return page_draw(source, address, records);
    };
    let params = (
        source.instance().clone(),
        convert::to_json(address),
        records.iter().map(convert::to_json).collect::<Vec<_>>(),
        counts.iter().map(convert::to_json).collect::<Vec<_>>(),
    );
    let view: SourceView = super::code_reads::pure(
        source,
        Some(index),
        "page-draw-with-counts",
        params,
        &format!(
            "drawing page address {:?} from the mirror's counts",
            address.path
        ),
        "the page waits for the source",
    )?;
    drawn(source, address, view)
}

/// A view a draw from the mirror answered, trimmed to what the component's
/// version could draw: `None` where its tables do not check, and the page
/// waits for the source.
fn drawn(source: &WasmSource, address: &PageAddress, mut view: SourceView) -> Option<SourceView> {
    trim_view(source.adapter().version(), &mut view);
    if let Err(error) = view.check_tables() {
        tracing::warn!(
            adapter = source.adapter().kind(),
            "drawing page address {:?} from the mirror: {error}; the page waits for the source",
            address.path
        );
        return None;
    }
    Some(view)
}

/// `page-draws.rail-draw` of page `page` from `records` (#2739), a pure
/// drawing call as [`page_draw`] is: `None` where the component exports
/// none, draws nothing, or the call fails, and the source's row stands
/// alone until it answers.
pub(crate) fn rail_draw(
    source: &WasmSource,
    page: &str,
    records: &[PageRecord],
) -> Option<PageRail> {
    let index = source.adapter().inner.families.pages.rail_draw?;
    let params = (
        source.instance().clone(),
        page.to_owned(),
        records.iter().map(convert::to_json).collect::<Vec<_>>(),
    );
    let rail = super::code_reads::pure(
        source,
        Some(index),
        "rail-draw",
        params,
        &format!("drawing the rail of page {page:?} from the mirror"),
        "the source's row stands alone until it answers",
    );
    trimmed_rail(source, rail)
}

/// `rail-counts.rail-draw-with-counts` of page `page` from `records` and
/// the mirror's `counts` (1.12.0, #2826), a pure drawing call as
/// [`rail_draw`] is; [`rail_draw`] from the records alone where the
/// component exports none, as one built against 1.11.0 or earlier.
pub(crate) fn rail_draw_with_counts(
    source: &WasmSource,
    page: &str,
    records: &[PageRecord],
    counts: &[RecordCount],
) -> Option<PageRail> {
    let Some(index) = source.adapter().inner.families.pages.rail_draw_with_counts else {
        return rail_draw(source, page, records);
    };
    let params = (
        source.instance().clone(),
        page.to_owned(),
        records.iter().map(convert::to_json).collect::<Vec<_>>(),
        counts.iter().map(convert::to_json).collect::<Vec<_>>(),
    );
    let rail = super::code_reads::pure(
        source,
        Some(index),
        "rail-draw-with-counts",
        params,
        &format!("drawing the rail of page {page:?} from the mirror's counts"),
        "the source's row stands alone until it answers",
    );
    trimmed_rail(source, rail)
}

/// Drop from `descriptor` what a component built against `version` could
/// not have declared: each claim's page, each kind's expiry (#2751), where
/// its items open (#2740) and the tones it counts on the nav (#2741), before
/// 1.9.0; the kinds handed beside a kind's items (#2937) and a direct action
/// declared direct only (#2882), before 1.16.0; the items handed beside a
/// kind's items by a key (#3066), before 1.20.0.
pub(crate) fn trim(version: Version, descriptor: &mut SourceDescriptor) {
    if version.before(BESIDE_FROM) {
        for opens in descriptor
            .payload_paths
            .iter_mut()
            .filter_map(|paths| paths.opens_at.as_mut())
        {
            opens.beside.clear();
        }
    }
    if version.before(DIRECT_ONLY_FROM) {
        for decl in &mut descriptor.direct_actions {
            decl.only = false;
        }
    }
    if version.before(WITH_FROM) {
        for opens in descriptor
            .payload_paths
            .iter_mut()
            .filter_map(|paths| paths.opens_at.as_mut())
        {
            opens.with.clear();
        }
    }
    if version.before(PAGES_FROM) {
        for claim in &mut descriptor.roles {
            claim.page = None;
        }
        for paths in &mut descriptor.payload_paths {
            paths.expiry = None;
            paths.opens_at = None;
            paths.nav_counts.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use knobas_source::KindPaths;
    use knobas_source::page::OpensAt;

    use super::*;

    /// A descriptor whose `transfer` opens at `transfer/{key}` with its
    /// `trace` handed beside it.
    fn handing() -> SourceDescriptor {
        let mut descriptor = crate::placeholder_descriptor();
        descriptor.payload_paths = vec![KindPaths {
            kind: "transfer".into(),
            opens_at: Some(OpensAt {
                page: "wasm-fixture:survey-desk".into(),
                path: "transfer/{key}".into(),
                with: vec!["trace".into()],
                ..OpensAt::default()
            }),
            ..KindPaths::default()
        }];
        descriptor
    }

    fn with_of(descriptor: &SourceDescriptor) -> &[String] {
        &descriptor.payload_paths[0]
            .opens_at
            .as_ref()
            .expect("the kind still opens at its address")
            .with
    }

    /// A 1.15.0 component has `with` dropped and keeps where its items open
    /// (#2937); a 1.16.0 component keeps both.
    #[test]
    fn a_component_before_1_16_hands_no_kind_with_its_items() {
        let older = Version {
            major: 1,
            minor: 15,
            patch: 0,
        };
        let mut descriptor = handing();
        trim(older, &mut descriptor);
        assert!(with_of(&descriptor).is_empty());
        assert_eq!(
            descriptor.payload_paths[0]
                .opens_at
                .as_ref()
                .map(|o| o.path.as_str()),
            Some("transfer/{key}")
        );

        let mut descriptor = handing();
        trim(WITH_FROM, &mut descriptor);
        assert_eq!(with_of(&descriptor), ["trace"]);
    }

    /// A 1.19.0 component has `beside` dropped and keeps `with` (#3066); a
    /// 1.20.0 component keeps both.
    #[test]
    fn a_component_before_1_20_hands_nothing_beside_its_items_by_a_key() {
        use knobas_source::page::{Beside, KeyPart};
        let beside = || {
            let mut descriptor = handing();
            descriptor.payload_paths[0]
                .opens_at
                .as_mut()
                .unwrap()
                .beside = vec![Beside {
                kind: "channel".into(),
                key: vec![KeyPart::At(vec![knobas_source::PayloadPath::of(["on"])])],
            }];
            descriptor
        };
        let older = Version {
            major: 1,
            minor: 19,
            patch: 0,
        };
        let mut descriptor = beside();
        trim(older, &mut descriptor);
        let opens = descriptor.payload_paths[0].opens_at.as_ref().unwrap();
        assert!(opens.beside.is_empty());
        assert_eq!(opens.with, ["trace"]);

        let mut descriptor = beside();
        trim(BESIDE_FROM, &mut descriptor);
        let opens = descriptor.payload_paths[0].opens_at.as_ref().unwrap();
        assert_eq!(opens.beside.len(), 1);
    }

    /// A table of a column of each kind before 1.16.0, then a chip column
    /// and a span column, its row holding a cell of each, and a stray chip
    /// under the text column.
    fn table_of_chips() -> SourceView {
        let block = serde_json::json!({
            "type": "table", "empty": "None.", "no_match": null,
            "columns": [
                { "label": "Flow", "kind": "text" },
                { "label": "Called", "kind": "chip" },
                { "label": "Bay", "kind": "number" },
                { "label": "Ran", "kind": "span" },
            ],
            "rows": [{ "key": "1", "cells": [
                { "type": "chip", "context": "Inbound", "name": "Weigh" },
                { "type": "chip", "context": "Inbound", "name": "Weigh" },
                { "type": "number", "number": 4 },
                { "type": "span", "from": "2026-12-01T12:00:00Z", "to": null },
            ] }],
        });
        SourceView::new(vec![knobas_source::view::ViewSection {
            id: "page".into(),
            title: "Yard".into(),
            count: None,
            deferred: false,
            blocks: vec![knobas_source::view::Block::Stack {
                blocks: vec![serde_json::from_value(block).expect("a table")],
            }],
        }])
    }

    /// A 1.15.0 component's page draws neither a chip nor a span (spec
    /// #2939, #2941): each such cell is an empty one wherever it stands, in
    /// its view and in its rows read by key, and every column keeps its
    /// place, so a row read by key lines up with the view's. A 1.16.0
    /// component keeps them.
    #[test]
    fn a_component_before_1_16_draws_no_chip_and_no_span() {
        use knobas_source::view::{Block, ViewValue};

        let older = Version {
            major: 1,
            minor: 15,
            patch: 0,
        };
        let rows_of = |view: &SourceView| match view.every_block().pop().cloned() {
            Some(Block::Table { columns, rows, .. }) => (columns, rows),
            _ => panic!("a table: {view:?}"),
        };
        let mut view = table_of_chips();
        trim_view(older, &mut view);
        let (columns, mut rows) = rows_of(&view);
        assert_eq!(columns, rows_of(&table_of_chips()).0);
        let bare = [None, None, Some(ViewValue::Number { number: 4 }), None];
        assert_eq!(rows[0].cells, bare);

        let (_, mut read) = rows_of(&table_of_chips());
        trim_rows(older, &mut read);
        assert_eq!(read[0].cells, bare);

        let mut view = table_of_chips();
        trim_view(CELLS_FROM, &mut view);
        assert_eq!(view, table_of_chips());
        let (_, mut read) = rows_of(&table_of_chips());
        trim_rows(CELLS_FROM, &mut read);
        rows = rows_of(&table_of_chips()).1;
        assert_eq!(read, rows);
    }

    /// A values by step block of one step, saying every field 1.16.0 adds:
    /// its view and pick, the column's number, kind and instants, its loop
    /// and two passes (#2946), and a parameter with an expression beside a
    /// write of the item's own.
    fn steps_block() -> SourceView {
        let block = serde_json::json!({
            "type": "values_by_step", "view": "step_by_step", "pick": "step",
            "columns": [{
                "label": "Lift", "tone": "ok", "first": 0, "last": 1,
                "number": "1", "kind": "Crane move",
                "began": "2026-12-01T12:00:00Z", "ended": "2026-12-01T12:00:10Z",
                "loop": "once for each lift", "keeps": ["lifts", "lift"], "passes": [
                    { "label": "lift 1", "tone": "ok", "first": 0, "last": 0 },
                    { "label": "lift 2", "tone": "ok", "first": 1, "last": 1 },
                ],
            }],
            "writes": [
                { "entry": 0, "name": "unit", "at": "2026-12-01T12:00:00Z",
                  "after": { "type": "text", "text": "QWRU 1" },
                  "side": "in", "expression": "$container" },
                { "entry": 1, "name": "bay", "at": "2026-12-01T12:00:05Z",
                  "after": { "type": "text", "text": "B29" } },
            ],
        });
        SourceView::new(vec![knobas_source::view::ViewSection {
            id: "page".into(),
            title: "Variables".into(),
            count: None,
            deferred: false,
            blocks: vec![knobas_source::view::Block::Stack {
                blocks: vec![serde_json::from_value(block).expect("a values by step block")],
            }],
        }])
    }

    /// A 1.15.0 component's values by step block draws as before 1.16.0
    /// (spec #2939, #2942): no fixed view, no pick, no number, kind,
    /// instants, loop or passes on a column, and no side or expression on a write, each
    /// write kept. A 1.16.0 component keeps them all.
    #[test]
    fn a_component_before_1_16_draws_its_values_by_step_as_before() {
        let older = Version {
            major: 1,
            minor: 15,
            patch: 0,
        };
        let mut view = steps_block();
        trim_view(older, &mut view);
        let bare = serde_json::json!({
            "type": "values_by_step",
            "columns": [{ "label": "Lift", "tone": "ok", "first": 0, "last": 1 }],
            "writes": [
                { "entry": 0, "name": "unit", "at": "2026-12-01T12:00:00Z",
                  "after": { "type": "text", "text": "QWRU 1" } },
                { "entry": 1, "name": "bay", "at": "2026-12-01T12:00:05Z",
                  "after": { "type": "text", "text": "B29" } },
            ],
        });
        let blocks = view.every_block();
        assert_eq!(
            serde_json::to_value(blocks.last().expect("the block")).expect("json"),
            serde_json::to_value(
                serde_json::from_value::<knobas_source::view::Block>(bare).expect("bare")
            )
            .expect("json"),
        );

        let mut view = steps_block();
        trim_view(STEPS_FROM, &mut view);
        assert_eq!(view, steps_block());
    }

    /// What a step called and its lines (spec #2939, #2945): a 1.15.0
    /// component's columns carry neither; a 1.16.0 one keeps both.
    #[test]
    fn a_component_before_1_16_says_nothing_a_step_called_nor_its_lines() {
        let called = || {
            let block = serde_json::json!({
                "type": "values_by_step",
                "columns": [{ "label": "Lift", "tone": "err", "first": 0, "last": 0,
                              "called": [{ "context": "Lane rail", "name": "Restow" }],
                              "lines": [{ "tone": "err", "text": "Stopped" }] }],
                "writes": [],
            });
            SourceView::new(vec![knobas_source::view::ViewSection {
                id: "page".into(),
                title: "Variables".into(),
                count: None,
                deferred: false,
                blocks: vec![serde_json::from_value(block).expect("a values by step block")],
            }])
        };
        let mut view = called();
        trim_view(
            Version {
                major: 1,
                minor: 15,
                patch: 0,
            },
            &mut view,
        );
        let Some(knobas_source::view::Block::ValuesByStep { columns, .. }) =
            view.every_block().pop()
        else {
            panic!("the block");
        };
        assert_eq!(
            (columns[0].called.len(), columns[0].lines.len()),
            (0, 0),
            "dropped before 1.16.0"
        );
        let mut view = called();
        trim_view(STEPS_FROM, &mut view);
        assert_eq!(view, called());
    }

    /// *Step by step*'s panel names (spec #2939, #2944): a 1.15.0
    /// component's block names no keys and nothing unset; a 1.16.0 one keeps
    /// both.
    #[test]
    fn a_component_before_1_16_names_no_keys_and_nothing_unset() {
        let panel = || {
            let block = serde_json::json!({
                "type": "values_by_step",
                "columns": [{ "label": "Lift", "tone": "ok", "first": 0, "last": 0 }],
                "writes": [],
                "keys": ["container"], "unset": ["sealedBy"],
            });
            SourceView::new(vec![knobas_source::view::ViewSection {
                id: "page".into(),
                title: "Variables".into(),
                count: None,
                deferred: false,
                blocks: vec![serde_json::from_value(block).expect("a values by step block")],
            }])
        };
        let mut view = panel();
        trim_view(
            Version {
                major: 1,
                minor: 15,
                patch: 0,
            },
            &mut view,
        );
        let Some(knobas_source::view::Block::ValuesByStep { keys, unset, .. }) =
            view.every_block().pop()
        else {
            panic!("the block");
        };
        assert_eq!((keys.len(), unset.len()), (0, 0), "dropped before 1.16.0");
        let mut view = panel();
        trim_view(STEPS_FROM, &mut view);
        assert_eq!(view, panel());
    }

    /// A steps bar of one loop, its ticks as `passes` hands them.
    fn ticks(passes: serde_json::Value) -> SourceView {
        let block = serde_json::json!({ "type": "steps", "steps": [
            { "name": "Weigh", "tone": "ok", "tip": "Weigh, step", "passes": passes },
        ] });
        SourceView::new(vec![knobas_source::view::ViewSection {
            id: "page".into(),
            title: "Run".into(),
            count: None,
            deferred: false,
            blocks: vec![serde_json::from_value(block).expect("a steps block")],
        }])
    }

    /// An unnamed pass (#2962) is 1.16.0: a component built against an
    /// older minor hands every tick a label, and the bar it draws is the
    /// same, a stray `number` beside the label dropped, as an older knobas
    /// read none (clause 36 would refuse it). A 1.16.0 component keeps its
    /// unnamed ticks' numbers.
    #[test]
    fn a_component_before_1_16_hands_every_tick_its_label() {
        let older = Version {
            major: 1,
            minor: 15,
            patch: 0,
        };
        let named = serde_json::json!([
            { "label": "B01", "tone": "ok" },
            { "label": "B02", "tone": "err", "tip": "stopped" },
        ]);
        let mut view = ticks(named.clone());
        trim_view(older, &mut view);
        assert_eq!(view, ticks(named.clone()), "nothing it draws changes");
        let mut stray = named.clone();
        stray[1]["number"] = "2".into();
        let mut view = ticks(stray);
        trim_view(older, &mut view);
        assert_eq!(view, ticks(named), "a stray number dropped");
        let unnamed = serde_json::json!([
            { "number": "87", "tone": "ok" },
            { "label": "B02", "tone": "err" },
        ]);
        let mut view = ticks(unnamed.clone());
        trim_view(STEPS_FROM, &mut view);
        assert_eq!(view, ticks(unnamed));
    }

    /// The words of #2976 are 1.17.0: a 1.16.0 component's step says no
    /// `loop`, its values by step block no `values`, its dialog no
    /// `heading` and its instant column no `grain`, each dropped and the
    /// rest kept; a 1.17.0 component keeps all four.
    #[test]
    fn a_component_before_1_17_says_none_of_the_words_of_2976() {
        use knobas_source::view::Block;
        let worded = || {
            let blocks = serde_json::json!([
                { "type": "steps", "steps": [
                    { "name": "Seal", "tone": "ok", "tip": "Seal, step", "loop": "once for each hold" },
                ] },
                { "type": "values_by_step", "columns": [], "writes": [], "values": "Process variables" },
                { "type": "picture", "dialog": "Model", "heading": "The model, version 12",
                  "file": { "key": "model-load", "path": "Load/model", "content_type": "image/svg+xml",
                            "unchanging": true } },
                { "type": "table", "empty": "None.", "no_match": null, "rows": [],
                  "columns": [{ "label": "Logged", "kind": "instant", "grain": "second" }] },
            ]);
            SourceView::new(vec![knobas_source::view::ViewSection {
                id: "page".into(),
                title: "Run".into(),
                count: None,
                deferred: false,
                blocks: vec![Block::Stack {
                    blocks: serde_json::from_value(blocks).expect("the blocks"),
                }],
            }])
        };
        let mut view = worded();
        trim_view(
            Version {
                major: 1,
                minor: 16,
                patch: 0,
            },
            &mut view,
        );
        let json = serde_json::to_value(&view).expect("json");
        let blocks = &json["sections"][0]["blocks"][0]["blocks"];
        assert_eq!(blocks[0]["steps"][0].get("loop"), None, "{json}");
        assert_eq!(blocks[1].get("values"), None, "{json}");
        assert_eq!(blocks[2].get("heading"), None, "{json}");
        assert_eq!(blocks[2]["dialog"], "Model", "the rest kept: {json}");
        assert_eq!(blocks[3]["columns"][0].get("grain"), None, "{json}");
        let mut view = worded();
        trim_view(WORDS_FROM, &mut view);
        assert_eq!(view, worded());
    }

    /// A view's `zone` (#3002), a column's `align` and a tree row's quiet
    /// `length` (#3014) are 1.21.0: a 1.20.0 component has each dropped, in
    /// a panel and in a branch read too, and the rest of its view kept; a
    /// 1.21.0 component keeps all three.
    #[test]
    fn a_component_before_1_21_names_no_zone_no_align_and_no_quiet_length() {
        let older = Version {
            major: 1,
            minor: 20,
            patch: 0,
        };
        let tree = serde_json::json!([{
            "key": "a", "chip": { "context": "Orders", "name": "order" },
            "below": { "word": "1 failed under it", "tone": "err" },
            "quiet": [{ "type": "instant", "at": "2026-12-01T14:19:58Z" }, { "type": "length", "ms": 842 }],
            "rows": [{
                "key": "b", "chip": { "context": "Orders", "name": "ship" }, "here": true,
                "quiet": [{ "type": "length", "ms": 40, "since": "2026-12-01T14:19:58Z" }, { "type": "duration", "seconds": 1 }],
            }],
        }]);
        let table = serde_json::json!({
            "type": "table", "empty": "None.", "no_match": null,
            "columns": [
                { "label": "Took", "kind": "length" },
                { "label": "Step", "kind": "text", "align": "end" },
            ],
            "rows": [{ "key": "1", "cells": [{ "type": "length", "ms": 842 }, { "type": "text", "text": "Lash" }] }],
        });
        let timed = || -> SourceView {
            serde_json::from_value(serde_json::json!({
                "zone": "UTC", "actions": [],
                "sections": [{ "id": "page", "title": "Yard", "count": null, "deferred": false, "blocks": [
                    { "type": "call_tree", "rows": tree },
                    { "type": "panel", "heading": "The log", "block": table },
                ] }],
            }))
            .expect("the view")
        };
        let mut view = timed();
        trim_view(older, &mut view);
        let json = serde_json::to_value(&view).expect("json");
        assert_eq!(json.get("zone"), None, "{json}");
        let blocks = &json["sections"][0]["blocks"];
        let top = &blocks[0]["rows"][0];
        assert_eq!(top["quiet"].as_array().map(Vec::len), Some(1), "{json}");
        assert_eq!(top["quiet"][0]["type"], "instant", "{json}");
        assert_eq!(top["below"]["tone"], "err", "1.19.0's is kept: {json}");
        let here = &top["rows"][0]["quiet"];
        assert_eq!(here.as_array().map(Vec::len), Some(1), "{json}");
        assert_eq!(here[0]["type"], "duration", "{json}");
        let log = &blocks[1]["block"];
        assert_eq!(log["columns"][1].get("align"), None, "{json}");
        assert_eq!(
            log["rows"][0]["cells"][0]["ms"], 842,
            "a cell's length is 1.17.0's and kept: {json}"
        );

        let branch = || -> Vec<knobas_source::call_tree::CallRow> {
            serde_json::from_value(tree.clone()).expect("the rows")
        };
        let mut rows = branch();
        trim_call_rows(older, &mut rows);
        assert_eq!(rows[0].quiet.len(), 1);
        assert_eq!(rows[0].rows[0].quiet.len(), 1);

        let mut view = timed();
        trim_view(TIMES_FROM, &mut view);
        assert_eq!(view, timed());
        let mut rows = branch();
        trim_call_rows(TIMES_FROM, &mut rows);
        assert_eq!(rows, branch());
    }

    /// A held file's `tag` and a values by step block's `open` key are 1.17.0
    /// (#2973): a 1.16.0 component has both dropped, across writes, `before`
    /// and timeline changes, while a 1.17.0 component keeps them.
    #[test]
    fn a_component_before_1_17_carries_no_file_tag_or_open_key() {
        let file = |key: &str, tag: &str| {
            serde_json::json!({
                "type": "file",
                "file": { "key": key, "path": "Order/orderMessage", "unchanging": true },
                "opens": { "label": "orderMessage", "path": "transfer/1", "state": { "tab": ["messages"], "message": [key] } },
                "tag": tag,
            })
        };
        let tagged = || {
            let blocks = serde_json::json!([
                {
                    "type": "values_by_step",
                    "pick": "step",
                    "open": "value",
                    "columns": [{ "label": "Send", "tone": "ok", "first": 0, "last": 0 }],
                    "before": { "label": "Start", "values": [{ "name": "orderMessage", "value": file("m-1", "411") }] },
                    "writes": [{
                        "name": "orderMessage", "entry": 0, "at": "2026-12-01T11:59:40.250Z",
                        "before": file("m-1", "411"),
                        "after": file("m-2", "412"),
                    }],
                    "focus": 0,
                },
                {
                    "type": "timeline",
                    "entries": [{
                        "at": "2026-12-01T11:59:40.250Z", "tone": "ok", "label": "Send", "text": "Sent",
                        "changes": [{ "name": "orderMessage", "before": file("m-1", "411"), "after": file("m-2", "412") }],
                    }],
                },
            ]);
            SourceView::new(vec![knobas_source::view::ViewSection {
                id: "page".into(),
                title: "Values".into(),
                count: None,
                deferred: false,
                blocks: serde_json::from_value(blocks).expect("blocks"),
            }])
        };
        let mut view = tagged();
        trim_view(
            Version {
                major: 1,
                minor: 16,
                patch: 0,
            },
            &mut view,
        );
        let json = serde_json::to_value(&view).expect("json");
        let blocks = &json["sections"][0]["blocks"];
        assert_eq!(blocks[0].get("open"), None, "{json}");
        assert_eq!(blocks[0]["pick"], "step", "pick kept: {json}");
        assert_eq!(
            blocks[0]["before"]["values"][0]["value"].get("tag"),
            None,
            "{json}"
        );
        assert_eq!(blocks[0]["writes"][0]["before"].get("tag"), None, "{json}");
        assert_eq!(blocks[0]["writes"][0]["after"].get("tag"), None, "{json}");
        assert_eq!(
            blocks[1]["entries"][0]["changes"][0]["before"].get("tag"),
            None,
            "{json}"
        );
        assert_eq!(
            blocks[1]["entries"][0]["changes"][0]["after"].get("tag"),
            None,
            "{json}"
        );
        let mut view = tagged();
        trim_view(VALUE_DIALOG_FROM, &mut view);
        assert_eq!(view, tagged());
    }

    /// A list narrowed as the reader types is 1.17.0 (#2974): a 1.16.0
    /// component's columns are searched by nobody, its table says no total,
    /// its search no `ask`, and its pairs cells are empty cells in their
    /// place, in its view and in its rows read by key; a 1.17.0 component
    /// keeps all of them.
    #[test]
    fn a_component_before_1_17_narrows_no_list_as_the_reader_types() {
        use knobas_source::view::{Block, ViewValue};
        let narrowed = || {
            let blocks = serde_json::json!([
                { "type": "filters", "search": { "key": "q", "label": "Find",
                    "ask": { "key": "ask", "label": "Ask the server" } } },
                { "type": "table", "empty": "None.", "no_match": null, "total": 3000,
                  "columns": [{ "label": "Keys", "kind": "pairs", "searched": true },
                              { "label": "Bay", "kind": "number" }],
                  "rows": [{ "key": "1", "cells": [
                      { "type": "pairs", "pairs": [{ "name": "orderNo", "value": "RW-1" }] },
                      { "type": "number", "number": 4 },
                  ] }] },
            ]);
            SourceView::new(vec![knobas_source::view::ViewSection {
                id: "page".into(),
                title: "Scenario".into(),
                count: None,
                deferred: false,
                blocks: serde_json::from_value(blocks).expect("the blocks"),
            }])
        };
        let older = Version {
            major: 1,
            minor: 16,
            patch: 0,
        };
        let mut view = narrowed();
        trim_view(older, &mut view);
        let json = serde_json::to_value(&view).expect("json");
        let blocks = &json["sections"][0]["blocks"];
        assert_eq!(blocks[0]["search"].get("ask"), None, "{json}");
        assert_eq!(blocks[1].get("total"), None, "{json}");
        assert_eq!(blocks[1]["columns"][0].get("searched"), None, "{json}");
        assert_eq!(
            blocks[1]["rows"][0]["cells"][0],
            serde_json::Value::Null,
            "{json}"
        );
        assert_eq!(
            blocks[1]["rows"][0]["cells"][1]["number"], 4,
            "the rest kept: {json}"
        );
        let Some(Block::Table { mut rows, .. }) = narrowed().every_block().pop().cloned() else {
            panic!("the table");
        };
        trim_rows(older, &mut rows);
        assert_eq!(rows[0].cells[0], None, "a row read by key too");
        assert_eq!(rows[0].cells[1], Some(ViewValue::Number { number: 4 }));
        let mut view = narrowed();
        trim_view(NARROW_FROM, &mut view);
        assert_eq!(view, narrowed());
    }

    /// A 1.16.0 component's way in (#2972) is dropped and nothing repaired:
    /// its panel stands as its block, its lead and links as an empty stack,
    /// its head without keys, its row without a view state or a tone, its
    /// length and chips cells empty in their places, its column said on the
    /// clock, its `lives` view none; the rest kept, in rows read by key too.
    /// A 1.17.0 component keeps it all.
    #[test]
    fn a_component_before_1_17_draws_no_way_in() {
        use knobas_source::view::Block;
        let way_in = || {
            let blocks = serde_json::json!([
                { "type": "page_head", "crumbs": [], "title": "Thing 1", "chip": null, "tone": null,
                  "sub": null, "keys": [{ "name": "orderNo", "value": "4711" }] },
                { "type": "lead", "text": "2 steps." },
                { "type": "links", "links": [{ "label": "Step through it", "path": "thing/1" }] },
                { "type": "panel", "heading": "The run", "block":
                    { "type": "table", "empty": "None.", "no_match": null,
                      "columns": [{ "label": "Began", "kind": "instant", "since": "2026-12-01T12:00:00Z" }],
                      "rows": [{ "key": "1", "path": "thing/1", "state": { "tab": ["trace"] }, "tone": "err",
                                 "cells": [
                                    { "type": "instant", "at": "2026-12-01T12:00:00.040Z" },
                                    { "type": "length", "ms": 18 },
                                    { "type": "chips", "chips": [{ "context": "Yard", "name": "Weigh" }] },
                                    { "type": "number", "number": 4 },
                                 ] }] } },
                { "type": "values_by_step", "view": "lives", "columns": [], "writes": [] },
                { "type": "values_by_step", "view": "changes", "columns": [], "writes": [] },
            ]);
            SourceView::new(vec![knobas_source::view::ViewSection {
                id: "page".into(),
                title: "Overview".into(),
                count: None,
                deferred: false,
                blocks: vec![Block::Stack {
                    blocks: serde_json::from_value(blocks).expect("the blocks"),
                }],
            }])
        };
        let older = Version {
            major: 1,
            minor: 16,
            patch: 0,
        };
        let mut view = way_in();
        trim_view(older, &mut view);
        let json = serde_json::to_value(&view).expect("json");
        let blocks = &json["sections"][0]["blocks"][0]["blocks"];
        assert_eq!(blocks[0].get("keys"), None, "{json}");
        assert_eq!(blocks[0]["title"], "Thing 1", "the rest kept: {json}");
        let empty = serde_json::json!({ "type": "stack", "blocks": [] });
        assert_eq!((&blocks[1], &blocks[2]), (&empty, &empty), "{json}");
        assert_eq!(
            blocks[3]["type"], "table",
            "the panel stands as its block: {json}"
        );
        assert_eq!(blocks[3]["columns"][0].get("since"), None, "{json}");
        let row = &blocks[3]["rows"][0];
        assert_eq!((row.get("state"), row.get("tone")), (None, None), "{json}");
        assert_eq!(row["path"], "thing/1", "{json}");
        assert_eq!(
            row["cells"],
            serde_json::json!([{ "type": "instant", "at": "2026-12-01T12:00:00.040Z" }, null, null,
                               { "type": "number", "number": 4 }]),
            "{json}"
        );
        assert_eq!(blocks[4].get("view"), None, "{json}");
        assert_eq!(blocks[5]["view"], "changes", "{json}");
        let rows_of = |view: &SourceView| {
            view.every_block()
                .into_iter()
                .find_map(|block| match block {
                    Block::Table { rows, .. } => Some(rows.clone()),
                    _ => None,
                })
                .expect("a table")
        };
        let mut read = rows_of(&way_in());
        trim_rows(older, &mut read);
        assert_eq!(
            read,
            rows_of(&view),
            "a row read by key is trimmed as the view's"
        );
        let mut view = way_in();
        trim_view(WAY_IN_FROM, &mut view);
        assert_eq!(view, way_in());
        let mut read = rows_of(&way_in());
        trim_rows(WAY_IN_FROM, &mut read);
        assert_eq!(read, rows_of(&way_in()));
    }

    /// A picture drawn as a dialog, a mark with a detail (spec #2939, #2949).
    fn dialog_picture() -> SourceView {
        let block = serde_json::json!({ "type": "picture", "dialog": "Model",
            "file": { "key": "model-load", "path": "Load/model", "content_type": "image/png",
                      "unchanging": true },
            "marks": [{ "x": 0, "y": 0, "width": 96, "height": 48, "label": "1", "tone": "ok",
                        "state": { "step": ["0"] },
                        "detail": { "facts": [{ "label": "Kind", "value": "Start", "tone": null }] } }] });
        SourceView::new(vec![knobas_source::view::ViewSection {
            id: "page".into(),
            title: "Overview".into(),
            count: None,
            deferred: false,
            blocks: vec![knobas_source::view::Block::Stack {
                blocks: vec![serde_json::from_value(block).expect("a picture")],
            }],
        }])
    }

    /// A 1.15.0 component's picture has no `dialog` and its marks no
    /// `detail` (spec #2939, #2949): it is drawn inline, as before 1.16.0.
    /// A 1.16.0 component keeps both.
    #[test]
    fn a_component_before_1_16_draws_its_picture_inline() {
        let older = Version {
            major: 1,
            minor: 15,
            patch: 0,
        };
        let mut view = dialog_picture();
        trim_view(older, &mut view);
        let blocks = view.every_block();
        let json = serde_json::to_value(blocks.last().expect("the picture")).expect("json");
        assert_eq!(json.get("dialog"), None, "{json}");
        assert_eq!(json["marks"][0].get("detail"), None, "{json}");
        assert_eq!(
            json["marks"][0]["state"]["step"][0], "0",
            "the rest kept: {json}"
        );

        let mut view = dialog_picture();
        trim_view(DIALOG_FROM, &mut view);
        assert_eq!(view, dialog_picture());
    }

    /// A recovery form (spec #2879, #2882): its *Save* asks and the form
    /// opens `{}` once a direct write is done.
    fn recovery_form() -> SourceView {
        let block = serde_json::json!({ "type": "form", "item": "yard:T-1",
            "fields": [{ "id": "status", "label": "status", "kind": { "type": "text", "value": "held" } }],
            "save": { "id": "recover_with_changes", "label": "Recover", "ask": "Recover transfer T-1" },
            "after": {} });
        SourceView::new(vec![knobas_source::view::ViewSection {
            id: "page".into(),
            title: "Recover".into(),
            count: None,
            deferred: false,
            blocks: vec![serde_json::from_value(block).expect("a form")],
        }])
    }

    /// A component built before 1.16.0 asks nothing on a form's *Save*,
    /// names no address after, and declares no action direct only (#2882):
    /// its form saves as in 1.15.0. A 1.16.0 component keeps all three.
    #[test]
    fn a_component_before_1_16_declares_no_direct_only_action_and_no_ask() {
        let older = Version {
            major: 1,
            minor: 15,
            patch: 0,
        };
        let mut view = recovery_form();
        trim_view(older, &mut view);
        let json = serde_json::to_value(&view.sections[0].blocks[0]).expect("json");
        assert_eq!(json.get("after"), None, "{json}");
        assert_eq!(json["save"].get("ask"), None, "{json}");
        assert_eq!(json["save"]["label"], "Recover", "the rest kept: {json}");
        let mut view = recovery_form();
        trim_view(DIRECT_ONLY_FROM, &mut view);
        assert_eq!(view, recovery_form());

        let declaring = || {
            let mut descriptor = crate::placeholder_descriptor();
            descriptor.source_actions = vec!["recover_with_changes".into()];
            descriptor.direct_actions =
                vec![knobas_source::direct::DirectDecl::new("recover_with_changes").only()];
            descriptor
        };
        let mut descriptor = declaring();
        trim(older, &mut descriptor);
        assert_eq!(
            descriptor.direct_actions,
            [knobas_source::direct::DirectDecl::new(
                "recover_with_changes"
            )]
        );
        let mut descriptor = declaring();
        trim(DIRECT_ONLY_FROM, &mut descriptor);
        assert!(descriptor.direct_only("recover_with_changes"));
    }

    /// A component built before 1.16.0 draws no loose-file field (spec
    /// #2879, #2883): the host drops it from its form, the rest kept, as an
    /// older knobas, which could not read one, never saw it. A 1.16.0
    /// component keeps it.
    #[test]
    fn a_component_before_1_16_draws_no_loose_file_field() {
        let with_message = || {
            let mut view = recovery_form();
            view.each_block_mut(|block| {
                if let knobas_source::view::Block::Form { fields, .. } = block {
                    fields.push(
                        serde_json::from_value(serde_json::json!({ "id": "ordersOut", "label": "ordersOut",
                            "kind": { "type": "loose_file", "file": { "key": "T-1-m2", "path": "Load/ordersOut" } } }))
                        .expect("a loose-file field"),
                    );
                }
            });
            view
        };
        let older = Version {
            major: 1,
            minor: 15,
            patch: 0,
        };
        let mut view = with_message();
        trim_view(older, &mut view);
        let json = serde_json::to_value(&view.sections[0].blocks[0]).expect("json");
        assert_eq!(json["fields"].as_array().map(Vec::len), Some(1), "{json}");
        assert_eq!(json["fields"][0]["id"], "status", "{json}");
        let mut view = with_message();
        trim_view(LOOSE_FIELDS_FROM, &mut view);
        assert_eq!(view, with_message());
    }

    /// A values by step block's window links (#2959): a 1.16.0 component's
    /// block keeps its window and loses both links, so it draws as before; a
    /// 1.17.0 component keeps them.
    #[test]
    fn a_component_before_1_17_hands_its_values_by_step_no_window_links() {
        let linked = || {
            let block = serde_json::json!({
                "type": "values_by_step",
                "columns": [{ "label": "Lift", "tone": "ok", "first": 26, "last": 525 }],
                "writes": [{ "entry": 26, "name": "unit", "at": "2026-12-01T12:00:00Z",
                             "after": { "type": "text", "text": "QWRU 1" } }],
                "focus": 525,
                "window": { "first": 26, "last": 525, "total": 600 },
                "earlier": { "label": "Read the 500 before", "state": { "from": ["0"] } },
                "later": { "label": "Read the newest" },
            });
            SourceView::new(vec![knobas_source::view::ViewSection {
                id: "page".into(),
                title: "Variables".into(),
                count: None,
                deferred: false,
                blocks: vec![serde_json::from_value(block).expect("a values by step block")],
            }])
        };
        let older = Version {
            major: 1,
            minor: 16,
            patch: 0,
        };
        let mut view = linked();
        trim_view(older, &mut view);
        let drawn = serde_json::to_value(view.every_block()[0]).expect("json");
        assert_eq!(drawn.get("earlier"), None, "{drawn}");
        assert_eq!(drawn.get("later"), None, "{drawn}");
        assert_eq!(
            drawn["window"],
            serde_json::json!({ "first": 26, "last": 525, "total": 600 }),
            "the window stays"
        );

        let mut view = linked();
        trim_view(WINDOW_LINKS_FROM, &mut view);
        assert_eq!(view, linked());
    }

    /// A column's runs (#2964) cross from 1.17.0: a 1.16.0 component's
    /// columns and passes lose their `runs` and keep the rest, each read as
    /// one run, as an rc9 knobas reads the same bytes. The host repairs
    /// nothing: two columns whose runs interleaved then overlap, and clause
    /// 44 names it. A 1.17.0 component keeps every run.
    #[test]
    fn a_component_before_1_17_hands_each_column_as_one_run() {
        let paired = || {
            let block = serde_json::json!({
                "type": "values_by_step",
                "columns": [
                    { "label": "Unlash", "tone": "ok", "first": 1, "last": 5, "number": "1",
                      "runs": [{ "first": 1, "last": 2 }, { "first": 5, "last": 5 }] },
                    { "label": "Lift", "tone": "ok", "first": 3, "last": 6, "number": "2",
                      "runs": [{ "first": 3, "last": 4 }, { "first": 6, "last": 6 }],
                      "loop": "once for each lift", "passes": [
                        { "label": "lift 1", "tone": "ok", "first": 3, "last": 6,
                          "runs": [{ "first": 3, "last": 4 }, { "first": 6, "last": 6 }] },
                    ] },
                ],
                "writes": [
                    { "entry": 5, "name": "lashed", "at": "2026-12-01T12:00:05Z",
                      "after": { "type": "text", "text": "no" } },
                ],
                "focus": 6,
            });
            SourceView::new(vec![knobas_source::view::ViewSection {
                id: "page".into(),
                title: "Variables".into(),
                count: None,
                deferred: false,
                blocks: vec![serde_json::from_value(block).expect("a values by step block")],
            }])
        };
        assert_eq!(paired().check_values_by_step(&[]), Ok(()));
        let older = Version {
            major: 1,
            minor: 16,
            patch: 0,
        };
        let mut view = paired();
        trim_view(older, &mut view);
        let knobas_source::view::Block::ValuesByStep { columns, .. } = view.every_block()[0] else {
            panic!("a values by step block");
        };
        assert!(
            columns.iter().all(|column| column.runs.is_empty()
                && column.passes.iter().all(|pass| pass.runs.is_empty())),
            "{columns:?}"
        );
        assert_eq!(columns[1].passes.len(), 1, "its passes stay");
        assert_eq!(columns[1].number.as_deref(), Some("2"), "its number stays");
        let refused = view
            .check_values_by_step(&[])
            .expect_err("one run each, the two paths overlap");
        assert!(
            refused.contains("the runs of all columns stand apart"),
            "{refused}"
        );

        let mut view = paired();
        trim_view(RUNS_FROM, &mut view);
        assert_eq!(view, paired());
    }

    /// A component built before 1.18.0 (`FORM_PROPOSAL_FROM`, #3019) has a
    /// form's `proposal` and every field's `proposed` dropped; a 1.18.0
    /// component keeps both.
    #[test]
    fn a_component_before_1_18_drops_form_proposals_and_proposed_values() {
        let proposed = || {
            let block = serde_json::json!({
                "type": "form",
                "title": "Lane settings",
                "proposal": {
                    "from": "The values of version 1.",
                    "dismiss": { "tab": ["settings"] },
                    "unchanged_secrets": ["gate"],
                },
                "fields": [
                    { "id": "speed", "label": "Speed limit", "kind": { "type": "number", "value": "30", "proposed": "25" } },
                    { "id": "night", "label": "Night shifts", "kind": { "type": "on_off", "value": true, "proposed": false } },
                    { "id": "gate", "label": "Gate code", "kind": { "type": "secret", "set": true } },
                ],
                "save": { "id": "save_lane" },
            });
            SourceView::new(vec![knobas_source::view::ViewSection {
                id: "page".into(),
                title: "Settings".into(),
                count: None,
                deferred: false,
                blocks: vec![serde_json::from_value(block).expect("a form block")],
            }])
        };
        let older = Version {
            major: 1,
            minor: 17,
            patch: 0,
        };
        let mut trimmed = proposed();
        trim_view(older, &mut trimmed);
        let knobas_source::view::Block::Form {
            fields, proposal, ..
        } = trimmed.every_block()[0]
        else {
            panic!("a form block");
        };
        assert_eq!(*proposal, None);
        assert!(fields.iter().all(|field| !field.kind.has_proposed()));

        let mut kept = proposed();
        trim_view(FORM_PROPOSAL_FROM, &mut kept);
        assert_eq!(kept, proposed());
    }

    /// A component built before 1.19.0 (`BELOW_FROM`, #3039, #3041) has
    /// every call tree row's and table state cell's `below` state dropped, in
    /// views, branch reads and row reads alike; a 1.19.0 component keeps it.
    #[test]
    fn a_component_before_1_19_drops_below_states() {
        let tree_rows = || {
            let wire = serde_json::json!([
                {
                    "key": "rail-1",
                    "chip": { "context": "Rail lane", "name": "Discharge", "path": "transfer/rail-1" },
                    "state": { "word": "done", "tone": "ok" },
                    "below": { "word": "1 failed under it", "tone": "err" },
                    "rows": [
                        {
                            "key": "feeder-1",
                            "here": true,
                            "chip": { "context": "Feeder lane", "name": "Load", "path": "transfer/feeder-1" },
                            "state": { "word": "done", "tone": "ok" },
                            "below": { "word": "1 failed under it", "tone": "err" },
                            "unsent": { "count": 2 }
                        }
                    ]
                }
            ]);
            serde_json::from_value::<Vec<knobas_source::call_tree::CallRow>>(wire)
                .expect("call tree rows")
        };
        let table_rows = || {
            let wire = serde_json::json!([
                {
                    "key": "rail-1",
                    "state": { "tab": ["trace"] },
                    "tone": "ok",
                    "cells": [
                        {
                            "type": "state",
                            "word": "done",
                            "tone": "ok",
                            "below": { "word": "1 failed under it", "tone": "err" }
                        },
                        { "type": "pairs", "pairs": [{ "name": "seal", "value": "S-1" }] }
                    ]
                }
            ]);
            serde_json::from_value::<Vec<TableRow>>(wire).expect("table rows")
        };
        let tree_view = || {
            SourceView::new(vec![knobas_source::view::ViewSection {
                id: "page".into(),
                title: "Overview".into(),
                count: None,
                deferred: false,
                blocks: vec![
                    knobas_source::view::Block::CallTree { rows: tree_rows() },
                    knobas_source::view::Block::Table {
                        id: String::new(),
                        columns: vec![],
                        rows: table_rows(),
                        empty: String::new(),
                        no_match: None,
                        older: None,
                        total: None,
                    },
                ],
            }])
        };
        let older = Version {
            major: 1,
            minor: 18,
            patch: 0,
        };
        let mut trimmed_view = tree_view();
        trim_view(older, &mut trimmed_view);
        let knobas_source::view::Block::CallTree { rows } = trimmed_view.every_block()[0] else {
            panic!("a call tree block");
        };
        assert_eq!(rows[0].below, None);
        assert_eq!(rows[0].rows[0].below, None);
        let knobas_source::view::Block::Table { rows: trows, .. } = trimmed_view.every_block()[1]
        else {
            panic!("a table block");
        };
        assert!(matches!(
            &trows[0].cells[0],
            Some(knobas_source::view::ViewValue::State { below: None, .. })
        ));
        assert!(
            trows[0].cells[1].is_some() && !trows[0].state.is_empty() && trows[0].tone.is_some(),
            "1.17/1.18 table fields stay intact when only below is trimmed for 1.18"
        );

        let mut trimmed_branch = tree_rows();
        trim_call_rows(older, &mut trimmed_branch);
        assert_eq!(trimmed_branch[0].below, None);
        assert_eq!(trimmed_branch[0].rows[0].below, None);

        let mut trimmed_rows = table_rows();
        trim_rows(older, &mut trimmed_rows);
        assert!(matches!(
            &trimmed_rows[0].cells[0],
            Some(knobas_source::view::ViewValue::State { below: None, .. })
        ));

        let mut kept_view = tree_view();
        trim_view(BELOW_FROM, &mut kept_view);
        assert_eq!(kept_view, tree_view());

        let mut kept_branch = tree_rows();
        trim_call_rows(BELOW_FROM, &mut kept_branch);
        assert_eq!(kept_branch, tree_rows());

        let mut kept_rows = table_rows();
        trim_rows(BELOW_FROM, &mut kept_rows);
        assert_eq!(kept_rows, table_rows());
    }
}
