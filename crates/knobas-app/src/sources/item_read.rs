//! What an adapter's page shows of the marks its items carry (#3020,
//! ADR-0073): the unread numbers beside a rail, what a press marks, and a
//! list narrowed to the unread ones. The marks themselves and what an item
//! is unread by are the engine's ([`knobas_sync::item_read`]).
//!
//! Every number here is the mirror's: a count that led it would be one the
//! reader could neither open nor clear. A narrowed list is the mirror's too,
//! each row as the source answered it where it did. No source is told of a
//! mark.

use std::collections::HashSet;

use chrono::{DateTime, Utc};
use knobas_source::page::{PageAddress, PageRail, PageRecord, UnreadCount, UnreadOf};
use knobas_source::table::TableRow;
use knobas_source::view::{Block, SourceView};
use knobas_source::{KindPaths, Source};
use knobas_sync::item_read::{Ask, Of};
use knobas_sync::scheduler::AdapterRegistry;
use sqlx::PgPool;

/// What a *Mark … as read* covers (ADR-0073).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export_to = "entity.ts")]
pub enum ItemMarkScope {
    /// Items of a source by entity id: a list's row, or an item's page.
    Items {
        source_id: String,
        items: Vec<String>,
    },
    /// The unread items under some parents of a source: a rail row's, or a
    /// group's, which is the rows under it. Only what its counts name, or
    /// everything that can be read where they name nothing.
    Under {
        source_id: String,
        entities: Vec<String>,
        of: Vec<UnreadOf>,
    },
    /// Every unread item of a source: its top row.
    Source { source_id: String },
    /// Every unread item of every source of a page, the custom role: its nav
    /// entry.
    Page { page: String },
}

/// What a *Mark … as read* wrote: what its *Undo* hands back.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct ItemMarks {
    /// The items it marked, by entity id; one already read is not among
    /// them.
    pub items: Vec<String>,
    /// The press's instant, which each of its marks carries.
    #[ts(type = "string")]
    pub at: DateTime<Utc>,
}

/// What some items stand at: what a list draws its dots by, and which way
/// each row's menu marks it. An item that cannot be read is in neither.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct ItemsStand {
    pub unread: Vec<String>,
    pub read: Vec<String>,
}

/// A list narrowed to its unread items (the *New* pill): which ones.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct UnreadList {
    /// The kind and tone, as the rail's count names them.
    pub of: UnreadOf,
    /// The parents they stand under, by entity id; `None` for the whole
    /// source.
    #[serde(default)]
    #[ts(optional)]
    pub under: Option<Vec<String>>,
}

impl UnreadList {
    fn ask<'a>(&'a self, source_id: &'a str, paths: &'a KindPaths) -> Ask<'a> {
        Ask {
            source_id,
            paths,
            tones: std::slice::from_ref(&self.of.tone),
            of: self.under.as_deref().map_or(Of::All, Of::Under),
        }
    }
}

/// The declared paths of each kind of `paths` whose items can be read, the
/// reader's tone for a word merged in.
async fn readable(pool: &PgPool, paths: Vec<KindPaths>) -> Result<Vec<KindPaths>, sqlx::Error> {
    let paths: Vec<KindPaths> = paths
        .into_iter()
        .filter(|paths| !paths.unread.is_empty())
        .collect();
    if paths.is_empty() {
        return Ok(paths);
    }
    let overrides = knobas_core::state_colours::overrides(pool).await?;
    Ok(knobas_core::state_colours::merged(paths, &overrides))
}

/// [`readable`] of the adapter `source_id` is a source of: empty for a
/// source no longer configured.
async fn readable_of(
    pool: &PgPool,
    registry: &dyn AdapterRegistry,
    source_id: &str,
) -> Result<Vec<KindPaths>, sqlx::Error> {
    let Some(row) = knobas_sync::config::get(pool, source_id).await? else {
        return Ok(Vec::new());
    };
    let paths = registry
        .descriptors()
        .into_iter()
        .filter(|template| template.adapter_kind == row.adapter_kind)
        .flat_map(|template| template.payload_paths)
        .collect();
    readable(pool, paths).await
}

/// Mark what `scope` covers as read now, and answer what it wrote.
///
/// # Errors
///
/// The database's.
pub async fn mark(
    pool: &PgPool,
    registry: &dyn AdapterRegistry,
    scope: &ItemMarkScope,
) -> Result<ItemMarks, sqlx::Error> {
    // To the microsecond, as the database keeps it: *Undo* names it.
    let now = Utc::now();
    let at = DateTime::from_timestamp_micros(now.timestamp_micros()).unwrap_or(now);
    let sources = match scope {
        ItemMarkScope::Items { source_id, .. }
        | ItemMarkScope::Under { source_id, .. }
        | ItemMarkScope::Source { source_id } => vec![source_id.clone()],
        // The enabled ones, whose items the page and its nav entry show.
        ItemMarkScope::Page { page } => super::crud::installed_pages(pool, registry)
            .await?
            .into_iter()
            .filter(|one| one.role == *page)
            .flat_map(|one| one.sources.into_iter().map(|source| source.id))
            .collect(),
    };
    let mut kinds = Vec::new();
    for source_id in &sources {
        for paths in readable_of(pool, registry, source_id).await? {
            let tones = match scope {
                ItemMarkScope::Under { of, .. } if !of.is_empty() => of
                    .iter()
                    .filter(|of| of.kind == paths.kind)
                    .map(|of| of.tone)
                    .collect(),
                _ => paths.unread.clone(),
            };
            kinds.push((source_id.as_str(), paths, tones));
        }
    }
    let asks: Vec<Ask<'_>> = kinds
        .iter()
        .map(|(source_id, paths, tones)| Ask {
            source_id,
            paths,
            tones,
            of: match scope {
                ItemMarkScope::Items { items, .. } => Of::Items(items),
                ItemMarkScope::Under { entities, .. } => Of::Under(entities),
                ItemMarkScope::Source { .. } | ItemMarkScope::Page { .. } => Of::All,
            },
        })
        .collect();
    let items = knobas_sync::item_read::mark(pool, &asks, at).await?;
    Ok(ItemMarks { items, at })
}

/// The entity id of the item `address` shows on source `source_id`, as its
/// kind's `opens_at` builds the address: `None` for a list.
fn item_at(paths: &[KindPaths], source_id: &str, address: &PageAddress) -> Option<String> {
    paths.iter().find_map(|paths| {
        let opens = paths.opens_at.as_ref()?;
        let key = (opens.page == address.page).then(|| opens.key_of(&address.path))??;
        Some(knobas_core::entity::EntityRef::new(source_id, key).to_string())
    })
}

/// The reader opened `address` on source `source_id`: the item it shows is
/// read, if it was unread. Answers its id where a mark was written.
///
/// # Errors
///
/// The database's.
pub async fn opened(
    pool: &PgPool,
    registry: &dyn AdapterRegistry,
    source_id: &str,
    address: &PageAddress,
) -> Result<Option<String>, sqlx::Error> {
    let paths = readable_of(pool, registry, source_id).await?;
    let Some(item) = item_at(&paths, source_id, address) else {
        return Ok(None);
    };
    let scope = ItemMarkScope::Items {
        source_id: source_id.to_owned(),
        items: vec![item],
    };
    Ok(mark(pool, registry, &scope).await?.items.pop())
}

/// Which of `items` of source `source_id` are unread, and which the reader
/// has read.
///
/// # Errors
///
/// The database's.
pub async fn stand(
    pool: &PgPool,
    registry: &dyn AdapterRegistry,
    source_id: &str,
    items: &[String],
) -> Result<ItemsStand, sqlx::Error> {
    let mut stand = ItemsStand::default();
    if items.is_empty() {
        return Ok(stand);
    }
    for paths in readable_of(pool, registry, source_id).await? {
        let ask = Ask {
            source_id,
            paths: &paths,
            tones: &paths.unread,
            of: Of::Items(items),
        };
        let (mut unread, mut read) = tokio::try_join!(
            knobas_sync::item_read::unread_ids(pool, &ask),
            knobas_sync::item_read::read_ids(pool, &ask)
        )?;
        stand.unread.append(&mut unread);
        stand.read.append(&mut read);
    }
    Ok(stand)
}

/// The unread items of the kinds `draws` names, of source `source_id`, by
/// kind, tone and parent. From the kept counts of the items and the marks.
async fn counts(
    pool: &PgPool,
    source_id: &str,
    draws: &[String],
    paths: Vec<KindPaths>,
) -> Result<Vec<UnreadCount>, sqlx::Error> {
    let drawn = paths
        .into_iter()
        .filter(|paths| draws.contains(&paths.kind))
        .collect();
    let mut counts: Vec<UnreadCount> = Vec::new();
    for paths in readable(pool, drawn).await? {
        for row in knobas_sync::item_read::unread_counts(pool, &[source_id], &paths).await? {
            let Some(tone) = row.of.tone else { continue };
            let parent = row.of.parent_key.map(|key| format!("{source_id}:{key}"));
            match counts
                .iter_mut()
                .find(|c| c.kind == paths.kind && c.tone == tone && c.parent == parent)
            {
                Some(count) => count.count = count.count.saturating_add(row.unread),
                None => counts.push(UnreadCount {
                    kind: paths.kind.clone(),
                    tone,
                    parent,
                    count: row.unread,
                }),
            }
        }
    }
    Ok(counts)
}

/// The unread items of page `page` on source `source_id`, as [`on_rail`]
/// puts them beside its rail: what the rail reads again after a mark.
///
/// # Errors
///
/// The database's.
pub async fn page_unread(
    pool: &PgPool,
    registry: &dyn AdapterRegistry,
    source_id: &str,
    page: &str,
) -> Result<Vec<UnreadCount>, sqlx::Error> {
    let Some(row) = knobas_sync::config::get(pool, source_id).await? else {
        return Ok(Vec::new());
    };
    let Some(template) = registry
        .descriptors()
        .into_iter()
        .find(|template| template.adapter_kind == row.adapter_kind)
    else {
        return Ok(Vec::new());
    };
    let draws = draws(&template.roles, page);
    counts(pool, source_id, &draws, template.payload_paths).await
}

/// The kinds the page `page` of a source that claims `roles` draws from.
fn draws(roles: &[knobas_source::role::RoleClaim], page: &str) -> Vec<String> {
    roles
        .iter()
        .find(|claim| claim.role == page)
        .and_then(|claim| claim.page.as_ref())
        .map(|page| page.draws.clone())
        .unwrap_or_default()
}

/// `rail`, page `page`'s of source `source_id` as its adapter drew or
/// answered it, with the unread items its counts mean beside it
/// ([`PageRail::unread`]), read here and never the adapter's. A count that
/// names a kind or a tone not declared so stays the adapter's own, and so
/// does every count where the numbers cannot be read.
pub(crate) async fn on_rail(
    pool: &PgPool,
    source: &dyn Source,
    source_id: &str,
    page: &str,
    mut rail: PageRail,
) -> PageRail {
    let descriptor = source.descriptor();
    let draws = draws(&descriptor.roles, page);
    let paths = descriptor.payload_paths;
    rail.unread.clear();
    let mut asked = false;
    for count in rail.every_count_mut() {
        if count
            .unread
            .as_ref()
            .is_some_and(|of| !of.declared(&draws, &paths))
        {
            count.unread = None;
        }
        asked |= count.unread.is_some();
    }
    if !asked {
        return rail;
    }
    match counts(pool, source_id, &draws, paths).await {
        Ok(counts) => rail.unread = counts,
        Err(error) => {
            tracing::warn!(source_id, %error, "the unread items beside a rail were not read");
            for count in rail.every_count_mut() {
                count.unread = None;
            }
        }
    }
    rail
}

// -- A list narrowed to the unread items ----------------------------------------

/// The declaration of the kind `list` narrows, as `source` says it with the
/// reader's tones: `None` where its items in that tone cannot be read.
async fn narrowed(
    pool: &PgPool,
    source: &dyn Source,
    list: &UnreadList,
) -> Result<Option<KindPaths>, sqlx::Error> {
    let paths = readable(pool, source.descriptor().payload_paths).await?;
    Ok(paths
        .into_iter()
        .find(|paths| paths.kind == list.of.kind && paths.unread.contains(&list.of.tone)))
}

/// The records a list narrowed by `list` is drawn from: the newest unread
/// items it means, at most [`PAGE_DRAW_RECORDS`](knobas_source::page::PAGE_DRAW_RECORDS),
/// in place of its kind's newest. `None` where nothing of the kind can be
/// read.
pub(crate) async fn records(
    pool: &PgPool,
    source: &dyn Source,
    source_id: &str,
    list: &UnreadList,
) -> Result<Option<Vec<PageRecord>>, sqlx::Error> {
    let Some(paths) = narrowed(pool, source, list).await? else {
        return Ok(None);
    };
    let ask = list.ask(source_id, &paths);
    let most = knobas_source::page::PAGE_DRAW_RECORDS;
    let newest = knobas_sync::item_read::newest_unread(pool, &ask, most).await?;
    Ok(Some(
        newest
            .into_iter()
            .map(|(id, payload, _)| PageRecord {
                id,
                kind: paths.kind.clone(),
                payload,
            })
            .collect(),
    ))
}

/// `answer`, the source's view of a list, narrowed to the unread items `list`
/// means: each table whose rows name items holds the rows `drawn` has of it,
/// from the mirror, each as the source answered it where it did, and no row
/// whose item is read. So an unread item the source did not send first is
/// listed, and one it sent that was read is not. The parents of `list` bound
/// what `drawn` was drawn from; the rows the source answers are those of the
/// address already. `drawn` is `None` where the
/// adapter draws nothing from the mirror.
pub(crate) async fn narrow(
    pool: &PgPool,
    source: &dyn Source,
    source_id: &str,
    list: &UnreadList,
    mut answer: SourceView,
    drawn: Option<SourceView>,
) -> Result<SourceView, sqlx::Error> {
    let Some(paths) = narrowed(pool, source, list).await? else {
        return Ok(answer);
    };
    let named: Vec<String> = [Some(&answer), drawn.as_ref()]
        .into_iter()
        .flatten()
        .flat_map(SourceView::every_block)
        .filter_map(table)
        .flat_map(|(_, rows)| rows.iter().filter_map(|row| row.entity.clone()))
        .collect();
    let ask = Ask {
        of: Of::Items(&named),
        ..list.ask(source_id, &paths)
    };
    let unread: HashSet<String> = knobas_sync::item_read::unread_ids(pool, &ask)
        .await?
        .into_iter()
        .collect();
    answer.each_block_mut(|block| {
        let Block::Table {
            id,
            rows,
            older,
            total,
            ..
        } = block
        else {
            return;
        };
        let mirrored = drawn.iter().flat_map(SourceView::every_block);
        let mirrored = mirrored
            .filter_map(table)
            .find(|(other, _)| *other == id.as_str())
            .map(|(_, rows)| rows);
        if !names_items(rows) && !mirrored.is_some_and(names_items) {
            return;
        }
        let answered = std::mem::take(rows);
        *rows = unread_rows(answered, mirrored, &unread);
        // Past the mirror no item has a mark, nor a number of them.
        *older = None;
        *total = None;
    });
    Ok(answer)
}

/// A table's `id` and rows.
fn table(block: &Block) -> Option<(&str, &[TableRow])> {
    match block {
        Block::Table { id, rows, .. } => Some((id, rows)),
        _ => None,
    }
}

fn names_items(rows: &[TableRow]) -> bool {
    rows.iter().any(|row| row.entity.is_some())
}

/// The rows of one table a list of the unread items holds: the mirror's, in
/// its order, each as the source answered it where it did, then those the
/// source alone answered; `unread` ones alone.
fn unread_rows(
    answered: Vec<TableRow>,
    mirrored: Option<&[TableRow]>,
    unread: &HashSet<String>,
) -> Vec<TableRow> {
    let is_unread = |row: &TableRow| {
        row.entity
            .as_ref()
            .is_some_and(|entity| unread.contains(entity))
    };
    let mut answered: Vec<Option<TableRow>> =
        answered.into_iter().filter(is_unread).map(Some).collect();
    let mut rows = Vec::with_capacity(answered.len());
    for row in mirrored
        .unwrap_or_default()
        .iter()
        .filter(|row| is_unread(row))
    {
        let fresh = answered
            .iter_mut()
            .find(|fresh| fresh.as_ref().is_some_and(|fresh| fresh.key == row.key))
            .and_then(Option::take);
        rows.push(fresh.unwrap_or_else(|| row.clone()));
    }
    rows.extend(answered.into_iter().flatten());
    rows
}
