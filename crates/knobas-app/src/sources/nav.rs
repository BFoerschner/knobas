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
    let brought = registry
        .descriptors()
        .iter()
        .flat_map(|template| &template.roles)
        .any(|claim| claim.role == role && claim.page.is_some());
    if !brought {
        return Err(IpcError::not_found(format!(
            "no installed adapter brings a page for {role}"
        )));
    }
    if hidden {
        crate::settings::write_value(pool, &hidden_key(role), &serde_json::Value::Bool(true))
            .await?;
    } else {
        sqlx::query("delete from knobas.setting where key = $1")
            .bind(hidden_key(role))
            .execute(pool)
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
    let known: bool =
        sqlx::query_scalar("select exists (select 1 from knobas.source_config where id = $1)")
            .bind(source_id)
            .fetch_one(pool)
            .await
            .map_err(IpcError::internal)?;
    if !known {
        return Err(IpcError::not_found(format!("no source {source_id}")));
    }
    if on {
        forget_source(pool, source_id)
            .await
            .map_err(IpcError::internal)?;
    } else {
        crate::settings::write_value(
            pool,
            &counted_key(source_id),
            &serde_json::Value::Bool(false),
        )
        .await?;
    }
    counted_on_nav(pool, source_id).await
}

/// Drop `source_id`'s switch, when the source is deleted: one added again
/// under its id counts, as a new source does.
///
/// # Errors
///
/// The database's error if the delete fails.
pub async fn forget_source(pool: &PgPool, source_id: &str) -> Result<(), sqlx::Error> {
    sqlx::query("delete from knobas.setting where key = $1")
        .bind(counted_key(source_id))
        .execute(pool)
        .await?;
    Ok(())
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
/// nav, the live items in that tone.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[ts(export_to = "sources.ts")]
pub struct PageCounts {
    /// The custom role the page belongs to.
    pub role: String,
    /// Each counted tone once, in the order the kinds declare them; none
    /// for a page whose adapter counts nothing.
    pub counts: Vec<ToneCount>,
}

/// The live items in one tone.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[ts(export_to = "sources.ts")]
pub struct ToneCount {
    /// The tone the items' state chips draw.
    pub tone: knobas_source::Tone,
    /// How many live items draw it.
    pub count: u32,
}

/// The statement that counts a kind's live items of the sources `$2` by the
/// values at its `candidates` state candidates (`$3`, `$4`, ...), one row
/// per combination of values: what the nav's counts resolve to tones. The
/// mirror is read by kind and source (`item_ticket_brief_idx`), never by
/// payload, and each item's tombstone is probed by its key: joined as
/// `sync.live_item` joins it, an analyzed mirror hashed every entity of
/// every kind (`tests/it/page_counts_plan.rs`). The sources are enabled
/// ones already ([`super::crud::installed_pages`]' fillers).
#[must_use]
pub fn count_statement(candidates: usize) -> String {
    use std::fmt::Write as _;
    let mut columns = String::new();
    for n in 0..candidates {
        let _ = write!(columns, "i.payload #> ${}::text[], ", n + 3);
    }
    let groups = (1..=candidates)
        .map(|n| n.to_string())
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "select {columns}count(*) from sync.item i \
          where i.kind = $1 and i.source_id = any($2) \
            and (select e.deleted_at is null from knobas.entity e where e.id = i.entity_id) \
          group by {groups}"
    )
}

/// Every installed page's counts (spec #2719, #2741): each kind of its
/// adapter that declares tones that count on the nav, its live items in
/// the mirror counted by the tone their state chip draws, the reader's
/// tone for a word included, over the page's enabled sources whose switch
/// is on. Read from the mirror alone: no source is asked.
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
            for (tone, n) in kind_tones(pool, &paths.kind, &paths.state, &sources).await? {
                if let Some(count) = counts
                    .iter_mut()
                    .find(|c| Some(c.tone) == tone && paths.nav_counts.contains(&c.tone))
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

/// `kind`'s live items of `sources` by the tone their state chip draws
/// ([`knobas_core::payload::resolve_state`] over the values the statement groups
/// by).
async fn kind_tones(
    pool: &PgPool,
    kind: &str,
    state: &[knobas_source::StatePath],
    sources: &[&str],
) -> Result<Vec<(Option<knobas_source::Tone>, u32)>, sqlx::Error> {
    use sqlx::Row as _;
    let sql = count_statement(state.len());
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(kind)
        .bind(sources);
    for candidate in state {
        query = query.bind(candidate.at.segments());
    }
    let rows = query.fetch_all(pool).await?;
    let mut tones = Vec::with_capacity(rows.len());
    for row in rows {
        let mut payload = serde_json::Value::Object(serde_json::Map::new());
        for (n, candidate) in state.iter().enumerate() {
            if let Some(value) = row.try_get::<Option<serde_json::Value>, _>(n)? {
                put(&mut payload, candidate.at.segments(), value);
            }
        }
        let n: i64 = row.try_get(state.len())?;
        let tone = knobas_core::payload::resolve_state(&payload, state).and_then(|chip| chip.tone);
        tones.push((tone, u32::try_from(n).unwrap_or(u32::MAX)));
    }
    Ok(tones)
}

/// `value` written into `payload` at `segments`, the objects on the way
/// made where missing: a record holding only what the candidates read.
fn put(payload: &mut serde_json::Value, segments: &[String], value: serde_json::Value) {
    let Some((last, way)) = segments.split_last() else {
        return;
    };
    let mut at = payload;
    for segment in way {
        let serde_json::Value::Object(map) = at else {
            return;
        };
        at = map
            .entry(segment.clone())
            .or_insert_with(|| serde_json::Value::Object(serde_json::Map::new()));
    }
    if let serde_json::Value::Object(map) = at {
        map.insert(last.clone(), value);
    }
}
