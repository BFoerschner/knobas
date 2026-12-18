//! The adapter pages' nav entries (spec #2719): a switch per page in
//! Settings that hides its entry (#2727), and the counts the entry shows,
//! with a switch per source that keeps its items out of them (#2741).
//!
//! One `knobas.setting` row per hidden page, `page.hidden.<role>` holding
//! `true`: no migration, a backup carries it, and it goes with the adapter
//! that brings the page ([`forget_adapter`], from `installed::uninstall`).
//! No row is shown, the default. Hidden, the page keeps its section: its
//! addresses still open from the launcher and from a link; only the nav
//! draws no entry ([`InstalledPage::hidden`](super::InstalledPage::hidden)).

use std::collections::HashSet;

use knobas_sync::scheduler::AdapterRegistry;
use sqlx::PgPool;

use crate::IpcError;

/// Where every hidden page's row starts.
const HIDDEN: &str = "page.hidden.";

/// The `knobas.setting` key of the page of custom role `role`.
#[must_use]
pub fn hidden_key(role: &str) -> String {
    format!("{HIDDEN}{role}")
}

/// The roles whose page the reader hid.
///
/// # Errors
///
/// The database's error if the read fails.
pub async fn hidden_roles(pool: &PgPool) -> Result<HashSet<String>, sqlx::Error> {
    let keys: Vec<String> = sqlx::query_scalar(
        "select key from knobas.setting where starts_with(key, $1) and value = 'true'::jsonb",
    )
    .bind(HIDDEN)
    .fetch_all(pool)
    .await?;
    Ok(keys
        .into_iter()
        .filter_map(|key| key.strip_prefix(HIDDEN).map(str::to_owned))
        .collect())
}

/// Refuse a role no installed adapter brings a page for: a row kept for such
/// a page would outlive any uninstall.
///
/// # Errors
///
/// [`NotFound`](crate::IpcErrorCode::NotFound), naming the role.
pub(super) fn brings_page(registry: &dyn AdapterRegistry, role: &str) -> Result<(), IpcError> {
    let brought = registry
        .descriptors()
        .iter()
        .flat_map(|template| &template.roles)
        .any(|claim| claim.role == role && claim.page.is_some());
    if brought {
        return Ok(());
    }
    Err(IpcError::not_found(format!(
        "no installed adapter brings a page for {role}"
    )))
}

/// Hide the nav entry of the page of `role`, or show it again, and answer
/// whether it is now hidden.
///
/// # Errors
///
/// [`NotFound`](crate::IpcErrorCode::NotFound) for a role no installed
/// adapter brings a page for: a row for it would outlive any uninstall.
/// [`Internal`](crate::IpcErrorCode::Internal) if the write fails.
pub async fn set_page_hidden(
    pool: &PgPool,
    registry: &dyn AdapterRegistry,
    role: &str,
    hidden: bool,
) -> Result<bool, IpcError> {
    brings_page(registry, role)?;
    if hidden {
        crate::settings::write_value(pool, &hidden_key(role), &serde_json::Value::Bool(true))
            .await?;
    } else {
        crate::settings::forget_key(pool, &hidden_key(role))
            .await
            .map_err(IpcError::internal)?;
    }
    Ok(hidden_roles(pool)
        .await
        .map_err(IpcError::internal)?
        .contains(role))
}

/// The installed external adapters, in the order they were first
/// installed: their pages' entries stand in it. An update keeps its
/// adapter's place (`installed::update` leaves `installed_at` alone).
///
/// # Errors
///
/// The database's error if the read fails.
pub async fn install_order(pool: &PgPool) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(
        "select adapter_kind from knobas.external_adapter order by installed_at, adapter_kind",
    )
    .fetch_all(pool)
    .await
}

/// Drop the switches of every page adapter `kind` brings, when it is
/// uninstalled: a custom role is namespaced to its adapter
/// (`<kind>:<name>`), so its rows are the ones under `page.hidden.<kind>:`.
///
/// # Errors
///
/// The database's error if the delete fails.
pub async fn forget_adapter(pool: &PgPool, kind: &str) -> Result<(), sqlx::Error> {
    sqlx::query("delete from knobas.setting where starts_with(key, $1)")
        .bind(format!("{HIDDEN}{kind}:"))
        .execute(pool)
        .await?;
    Ok(())
}

// -- The counts on a page's entry (#2741) ---------------------------------------

/// Where a source's *Count on the navigation* switch is kept, when off.
const UNCOUNTED: &str = "page.nav_count.";

/// The `knobas.setting` key of `source_id`'s *Count on the navigation*
/// switch: a row holding `false` while it is off, none while it is on (the
/// default).
#[must_use]
pub fn counted_key(source_id: &str) -> String {
    format!("{UNCOUNTED}{source_id}")
}

/// Whether `source_id`'s items count on its page's nav entry.
///
/// # Errors
///
/// [`Internal`](crate::IpcErrorCode::Internal) if the read fails.
pub async fn counted_on_nav(pool: &PgPool, source_id: &str) -> Result<bool, IpcError> {
    Ok(crate::settings::read_value(pool, &counted_key(source_id))
        .await?
        .is_none_or(|value| value != serde_json::Value::Bool(false)))
}

/// Switch whether `source_id`'s items count on its page's nav entry, and
/// answer whether they now do.
///
/// # Errors
///
/// [`NotFound`](crate::IpcErrorCode::NotFound) for a source that is not
/// configured, [`Internal`](crate::IpcErrorCode::Internal) if the write
/// fails.
pub async fn set_counted_on_nav(
    pool: &PgPool,
    source_id: &str,
    on: bool,
) -> Result<bool, IpcError> {
    let off = (!on).then_some(serde_json::Value::Bool(false));
    crate::settings::write_for_source(pool, source_id, &counted_key(source_id), off.as_ref())
        .await?;
    counted_on_nav(pool, source_id).await
}

/// Drop `source_id`'s switch, when the source is deleted: one added again
/// under its id counts, as a new source does.
///
/// # Errors
///
/// The database's error if the delete fails.
pub async fn forget(pool: &PgPool, source_id: &str) -> Result<(), sqlx::Error> {
    crate::settings::forget_key(pool, &counted_key(source_id)).await
}

/// The sources whose switch is off.
async fn uncounted(pool: &PgPool) -> Result<HashSet<String>, sqlx::Error> {
    let keys: Vec<String> = sqlx::query_scalar(
        "select key from knobas.setting where starts_with(key, $1) and value = 'false'::jsonb",
    )
    .bind(UNCOUNTED)
    .fetch_all(pool)
    .await?;
    Ok(keys
        .into_iter()
        .filter_map(|key| key.strip_prefix(UNCOUNTED).map(str::to_owned))
        .collect())
}

/// One page's counts: for each tone a kind of its adapter counts on the
/// nav, the live items in that tone, the unread ones where the kind says
/// they can be read (#3020).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[ts(export_to = "sources.ts")]
pub struct PageCounts {
    /// The custom role the page belongs to.
    pub role: String,
    /// Each counted tone once, in the order the kinds declare them; none
    /// for a page whose adapter counts nothing.
    pub counts: Vec<ToneCount>,
}

/// The live items in one tone, or the unread ones of them (#3020).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[ts(export_to = "sources.ts")]
pub struct ToneCount {
    /// The tone the items' state chips draw.
    pub tone: knobas_source::Tone,
    /// How many live items draw it, unread ones alone in a tone their kind
    /// says can be read.
    pub count: u32,
}

/// Every installed page's counts (spec #2719, #2741): each kind of its
/// adapter that declares tones that count on the nav, its live items in
/// the mirror counted by the tone their state chip draws, the reader's
/// tone for a word included, over the page's enabled sources whose switch
/// is on; of a tone the kind declares can be read, the unread ones (#3020).
/// Read from the counts the mirror keeps ([`knobas_sync::kind_count`],
/// #2828), a few rows a kind: no source is asked, and no payload is read.
///
/// # Errors
///
/// The database's.
pub async fn page_counts(
    pool: &PgPool,
    registry: &dyn AdapterRegistry,
) -> Result<Vec<PageCounts>, sqlx::Error> {
    let pages = super::crud::installed_pages(pool, registry).await?;
    if pages.is_empty() {
        return Ok(Vec::new());
    }
    let (off, overrides) =
        tokio::try_join!(uncounted(pool), knobas_core::state_colours::overrides(pool))?;
    let templates = registry.descriptors();
    let mut answer = Vec::with_capacity(pages.len());
    for page in pages {
        let sources: Vec<&str> = page
            .sources
            .iter()
            .map(|source| source.id.as_str())
            .filter(|id| !off.contains(*id))
            .collect();
        let kinds: Vec<knobas_source::KindPaths> = templates
            .iter()
            .filter(|template| template.adapter_kind == page.adapter_kind)
            .flat_map(|template| template.payload_paths.iter())
            .filter(|paths| !paths.nav_counts.is_empty() && !paths.state.is_empty())
            .cloned()
            .collect();
        let kinds = knobas_core::state_colours::merged(kinds, &overrides);
        let mut counts: Vec<ToneCount> = Vec::new();
        for paths in &kinds {
            for tone in &paths.nav_counts {
                if !counts.iter().any(|c| c.tone == *tone) {
                    counts.push(ToneCount {
                        tone: *tone,
                        count: 0,
                    });
                }
            }
            if sources.is_empty() {
                continue;
            }
            for (tone, n) in kind_tones(pool, paths, &sources).await? {
                if let Some(count) = counts
                    .iter_mut()
                    .find(|c| c.tone == tone && paths.nav_counts.contains(&c.tone))
                {
                    count.count = count.count.saturating_add(n);
                }
            }
        }
        answer.push(PageCounts {
            role: page.role,
            counts,
        });
    }
    Ok(answer)
}

/// `paths`' kind's live items of `sources` by the tone their state chip
/// draws, those in a tone the kind declares can be read counted while unread
/// (#3020). From the mirror's kept counts ([`knobas_sync::kind_count`],
/// #2828), each row resolved as the rail resolves it
/// ([`Counted::resolve`](knobas_sync::kind_count::Counted::resolve), #2830),
/// less the kept number of the marks
/// ([`knobas_sync::item_read::unread_counts`]).
async fn kind_tones(
    pool: &PgPool,
    paths: &knobas_source::KindPaths,
    sources: &[&str],
) -> Result<Vec<(knobas_source::Tone, u32)>, sqlx::Error> {
    let number = |n: u64| u32::try_from(n).unwrap_or(u32::MAX);
    let unread = |tone: &knobas_source::Tone| paths.unread.contains(tone);
    let mut tones = Vec::new();
    if !paths.nav_counts.iter().all(unread) {
        let by = knobas_sync::kind_count::paths_of(Some(paths));
        let rows = knobas_sync::kind_count::read(pool, sources, &paths.kind, &by).await?;
        tones.extend(rows.iter().filter_map(|row| {
            let tone = row.resolve(Some(paths)).tone.filter(|tone| !unread(tone))?;
            Some((tone, number(row.items)))
        }));
    }
    let rows = knobas_sync::item_read::unread_counts(pool, sources, paths).await?;
    tones.extend(
        rows.into_iter()
            .filter_map(|row| Some((row.of.tone?, number(row.unread)))),
    );
    Ok(tones)
}
