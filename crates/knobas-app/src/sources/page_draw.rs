//! A page drawn from the mirror (spec #2719, #2738, ADR-0042): what the
//! app hands an adapter's page draw, and how it tells a held read from one
//! the mirror has overtaken.
//!
//! The page names the kinds it draws from
//! ([`RolePage::draws`](knobas_source::role::RolePage::draws)); an address
//! is drawn from the live records of those kinds of its source, newest
//! first, at most [`PAGE_DRAW_RECORDS`] of each kind (#2823). Nothing here
//! asks the source.

use std::sync::Arc;

use chrono::{DateTime, Utc};
use knobas_source::Source;
use knobas_source::page::{PAGE_DRAW_RECORDS, PageAddress, PageRecord};
use knobas_source::view::SourceView;
use sqlx::PgPool;

/// The kinds the page `role` of `source` is drawn from: none for a page
/// that draws nothing from the mirror, or a role with no page.
pub(crate) fn kinds(source: &dyn Source, role: &str) -> Vec<String> {
    source
        .descriptor()
        .roles
        .into_iter()
        .find(|claim| claim.role == role)
        .and_then(|claim| claim.page)
        .map(|page| page.draws)
        .unwrap_or_default()
}

/// When the items of source `source_id` last changed in the mirror: the
/// newest write, stamp or tombstone of any of them, by a run or a refresh.
/// A run stamps every item it sees, changed or not (`ITEM_STAMP` in
/// `knobas-sync`), and the mirror keeps no instant of a change alone, so
/// this is when a run or a refresh last saw any of them: a held read older
/// than that gives way to the draw, which is never older than the read it
/// replaces (as a held tree read gives way to the sync that saw its head,
/// ADR-0042's note of 2026-11-29). `None` for a source the mirror holds
/// nothing of, or a failed read.
///
/// `caught` are the items a watch's catch-up refreshed, each with the
/// instant it left the item stamped at (#2770): what such a refresh brought
/// the read before it already showed, so an item still at that stamp is no
/// change after the read. Stamped again since, it counts.
pub(crate) async fn changed_at(
    pool: &PgPool,
    source_id: &str,
    caught: &[(String, DateTime<Utc>)],
) -> Option<DateTime<Utc>> {
    let (ids, stamps): (Vec<&str>, Vec<DateTime<Utc>>) = caught
        .iter()
        .map(|(entity, stamp)| (entity.as_str(), *stamp))
        .unzip();
    sqlx::query_scalar::<_, Option<DateTime<Utc>>>(
        "select max(greatest(i.synced_at, e.deleted_at))
           from sync.item i join knobas.entity e on e.id = i.entity_id
          where i.source_id = $1
            and not exists (
                  select 1 from unnest($2::text[], $3::timestamptz[]) c(id, at)
                   where c.id = i.entity_id
                     and c.at = greatest(i.synced_at, e.deleted_at))",
    )
    .bind(source_id)
    .bind(&ids)
    .bind(&stamps)
    .fetch_one(pool)
    .await
    .ok()
    .flatten()
}

/// When source `source_id` last synced: the end of its newest run that
/// ended well. `None` for a source that never did.
pub(crate) async fn synced_at(pool: &PgPool, source_id: &str) -> Option<DateTime<Utc>> {
    sqlx::query_scalar::<_, Option<DateTime<Utc>>>(
        "select max(finished_at) from knobas.sync_run where source_id = $1 and outcome = 'ok'",
    )
    .bind(source_id)
    .fetch_one(pool)
    .await
    .ok()
    .flatten()
}

/// The live records of `kinds` of source `source_id`, newest first (by
/// the item's own instant, else when the sync wrote it), at most
/// [`PAGE_DRAW_RECORDS`] of each kind: what a page draw is handed. Capped
/// per kind (#2823), so a kind of few items, such as the scenarios a busy
/// server's processes run under, is handed whole however many newer items
/// another kind has. Empty on a failed read, which draws nothing.
pub(crate) async fn records(pool: &PgPool, source_id: &str, kinds: &[String]) -> Vec<PageRecord> {
    if kinds.is_empty() {
        return Vec::new();
    }
    let rows: Vec<(String, String, serde_json::Value)> = sqlx::query_as(
        "select r.entity_id, r.kind, r.payload
           from (select distinct kind from unnest($2::text[]) kind) k
           cross join lateral (
                 select i.entity_id, i.kind, i.payload,
                        coalesce(i.item_updated_at, i.synced_at) as newest
                   from sync.item i
                   join knobas.entity e on e.id = i.entity_id and e.deleted_at is null
                  where i.source_id = $1 and i.kind = k.kind
                  order by newest desc, i.entity_id
                  limit $3) r
          order by r.newest desc, r.entity_id",
    )
    .bind(source_id)
    .bind(kinds)
    .bind(i64::try_from(PAGE_DRAW_RECORDS).unwrap_or(i64::MAX))
    .fetch_all(pool)
    .await
    .unwrap_or_default();
    rows.into_iter()
        .map(|(id, kind, payload)| PageRecord { id, kind, payload })
        .collect()
}

/// The most rows one read past the mirror asks for (#2747).
pub(crate) const OLDER_ROWS_MAX: u32 = 200;

/// The rows of table `table` (its `id`, #2773) that `address` draws from
/// `items`, the source's items past the mirror as its sync would have
/// emitted them (#2747): drawn with the page's own draw, stored nowhere.
/// Empty where the adapter draws nothing of them, or draws no table of that
/// `id`. Off the async workers, as [`draw`].
pub(crate) async fn older_rows(
    source: &Arc<dyn Source>,
    address: &PageAddress,
    table: &str,
    items: Vec<knobas_source::SyncItem>,
) -> Vec<knobas_source::view::TableRow> {
    let records: Vec<PageRecord> = items
        .into_iter()
        .filter(|item| !item.deleted)
        .map(|item| PageRecord {
            id: item.entity.to_string(),
            kind: item.kind,
            payload: item.payload,
        })
        .collect();
    if records.is_empty() {
        return Vec::new();
    }
    let (source, address) = (Arc::clone(source), address.clone());
    let view = tokio::task::spawn_blocking(move || source.page_draw(&address, &records))
        .await
        .ok()
        .flatten();
    // The table of that `id`, wherever an arrangement holds it (#2731).
    view.iter()
        .flat_map(knobas_source::view::SourceView::every_block)
        .find_map(|block| match block {
            knobas_source::view::Block::Table { id, rows, .. } if id == table => Some(rows.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

/// The rail of page `role` of source `source_id` drawn from the mirror's
/// records of the page's kinds (#2739): `None` where the page draws from no
/// kind, the source never synced and the mirror holds none of its records,
/// or the adapter draws nothing; the source's row then stands alone. Off
/// the async workers, as [`draw`].
pub(crate) async fn rail(
    pool: &PgPool,
    source: &Arc<dyn Source>,
    source_id: &str,
    role: &str,
) -> Option<knobas_source::page::PageRail> {
    let kinds = kinds(source.as_ref(), role);
    if kinds.is_empty() {
        return None;
    }
    let (records, synced) =
        tokio::join!(records(pool, source_id, &kinds), synced_at(pool, source_id));
    if records.is_empty() && synced.is_none() {
        return None;
    }
    let (source, role) = (Arc::clone(source), role.to_owned());
    tokio::task::spawn_blocking(move || source.rail_draw(&role, &records))
        .await
        .ok()?
}

/// `address` drawn from the mirror's records of the page's kinds, and the
/// instant it is as of: the source's last sync, else `changed` (its
/// [`changed_at`], which the caller has read). `None` where the page
/// draws from no kind, the source never synced and the mirror holds none
/// of its records, or the adapter draws nothing. The draw runs off the
/// async workers: it blocks on its own instance until it answers or its
/// deadline passes.
pub(crate) async fn draw(
    pool: &PgPool,
    source: &Arc<dyn Source>,
    source_id: &str,
    address: &PageAddress,
    changed: Option<DateTime<Utc>>,
) -> Option<(SourceView, DateTime<Utc>)> {
    let kinds = kinds(source.as_ref(), &address.page);
    if kinds.is_empty() {
        return None;
    }
    let (records, synced) =
        tokio::join!(records(pool, source_id, &kinds), synced_at(pool, source_id));
    let at = synced.or(if records.is_empty() { None } else { changed })?;
    let (source, address) = (Arc::clone(source), address.clone());
    let view = tokio::task::spawn_blocking(move || source.page_draw(&address, &records))
        .await
        .ok()??;
    Some((view, at))
}
