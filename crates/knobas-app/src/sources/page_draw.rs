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
///
/// One query per kind, merged here, rather than one `lateral` over the
/// kinds: a kind bound as a value is planned for its own rows, so a kind of
/// few items is read through `item_ticket_brief_idx` and a busy one as the
/// single query read every kind before #2823, with the newest rows sorted
/// first and only those looked up in `knobas.entity`. A `lateral` takes the
/// kind as a parameter it can't plan for: on a mirror of 1.5 M items it
/// scanned `sync.item` and the whole of `knobas.entity` once per kind, with
/// twice the buffers of the query before it.
pub(crate) async fn records(pool: &PgPool, source_id: &str, kinds: &[String]) -> Vec<PageRecord> {
    let limit = i64::try_from(PAGE_DRAW_RECORDS).unwrap_or(i64::MAX);
    let mut drawn: Vec<(DateTime<Utc>, PageRecord)> = Vec::new();
    for (at, kind) in kinds.iter().enumerate() {
        if kinds[..at].contains(kind) {
            continue;
        }
        let Ok(rows) = sqlx::query_as::<_, (String, String, serde_json::Value, DateTime<Utc>)>(
            "select i.entity_id, i.kind, i.payload,
                    coalesce(i.item_updated_at, i.synced_at) as newest
               from sync.item i
               join knobas.entity e on e.id = i.entity_id and e.deleted_at is null
              where i.source_id = $1 and i.kind = $2
              order by newest desc, i.entity_id
              limit $3",
        )
        .bind(source_id)
        .bind(kind)
        .bind(limit)
        .fetch_all(pool)
        .await
        else {
            return Vec::new();
        };
        drawn.extend(
            rows.into_iter()
                .map(|(id, kind, payload, newest)| (newest, PageRecord { id, kind, payload })),
        );
    }
    // Newest first across the kinds, ties by id as the query breaks them
    // (`entity_id` compares bytewise, as `str` does).
    drawn.sort_by(|(a_at, a), (b_at, b)| b_at.cmp(a_at).then_with(|| a.id.cmp(&b.id)));
    drawn.into_iter().map(|(_, record)| record).collect()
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

#[cfg(test)]
mod tests {
    /// The kinds' records are merged newest first, by the item's own
    /// instant else its sync's, ties by id, with no tombstone among them
    /// and a kind named twice handed once (#2823).
    #[tokio::test]
    async fn the_kinds_records_are_handed_newest_first_and_live_only() {
        let pool = knobas_db::test_util::test_pool().await;
        knobas_db::migrate::run(&pool).await.expect("migrations");
        let source = format!("draw-merge-{}", std::process::id());
        // (key, kind, item instant in hours before noon, synced hours before
        // noon, tombstoned): `p3` and `s2` stand at the same instant, so the
        // id breaks their tie.
        let items: [(&str, &str, Option<i32>, i32, bool); 6] = [
            ("p1", "process", Some(1), 9, false),
            ("s1", "scenario", Some(2), 9, false),
            ("p2", "process", None, 3, false),
            ("s2", "scenario", Some(4), 9, false),
            ("p3", "process", Some(4), 9, false),
            ("p0", "process", Some(0), 9, true),
        ];
        for (key, kind, at, synced, tombstoned) in items {
            let id = format!("{source}:{key}");
            sqlx::query(
                "insert into knobas.entity (id, kind, deleted_at)
                 values ($1, $2, case when $3 then now() end)",
            )
            .bind(&id)
            .bind(kind)
            .bind(tombstoned)
            .execute(&pool)
            .await
            .unwrap();
            sqlx::query(
                "insert into sync.item (entity_id, source_id, kind, payload, item_updated_at, synced_at)
                 values ($1, $2, $3, '{}',
                         timestamptz '2026-12-01T12:00:00Z' - make_interval(hours => $4),
                         timestamptz '2026-12-01T12:00:00Z' - make_interval(hours => $5))",
            )
            .bind(&id)
            .bind(&source)
            .bind(kind)
            .bind(at)
            .bind(synced)
            .execute(&pool)
            .await
            .unwrap();
        }
        let kinds = ["scenario", "process", "scenario"].map(String::from);
        let handed: Vec<String> = super::records(&pool, &source, &kinds)
            .await
            .into_iter()
            .map(|record| {
                record
                    .id
                    .trim_start_matches(&format!("{source}:"))
                    .to_owned()
            })
            .collect();
        assert_eq!(handed, ["p1", "s1", "p2", "p3", "s2"]);
    }
}
