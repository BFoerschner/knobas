//! The items a [refresh](crate::refresh) brought into the mirror and no run
//! has handed yet (#3183, migration `0125`).
//!
//! An item created in knobas is read back by its id once the write lands. Its
//! source's listing may not have it yet (Confluence's is a search index), so
//! the next run doesn't meet it, and no position an adapter stores names it:
//! a refresh of one item moves none. To a whole walk it looks deleted.
//!
//! So the engine keeps it in mind. For [a day](SPARED) the sweep spares it
//! ([`crate::SWEEP`]), and each run asks the source for it by its id
//! ([`still_there`]), which is also how one deleted before any run met it
//! leaves the mirror. It is forgotten once a run handed it, or after the day.

use knobas_source::{RefreshAnswer, Source};
use sqlx::{PgConnection, Postgres, Transaction};

use crate::kind_count::Shares;

/// The most items one run asks for, the newest first. What it asks for waits
/// on the source with the run's transaction open.
const ASKED_AT_MOST: i64 = 8;

/// Note that a refresh brought `entity` into the mirror. The caller wrote the
/// item in the same transaction.
pub(crate) async fn note(
    conn: &mut PgConnection,
    source_id: &str,
    entity: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "insert into sync.item_brought_in (entity_id, source_id) values ($1, $2)
         on conflict do nothing",
    )
    .bind(entity)
    .bind(source_id)
    .execute(conn)
    .await?;
    Ok(())
}

/// Ask `source` for the brought-in items this run did not hand, as a refresh
/// asks, and tombstone those it says are gone. Answers how many those were.
///
/// Only *gone* changes anything, or an item answered as deleted, which is the
/// same. An item that is still there is the next run's
/// to hand, and writing it here would count as handed what the walk missed. A
/// read that failed says nothing of the item and doesn't fail the run.
pub(crate) async fn still_there(
    tx: &mut Transaction<'_, Postgres>,
    source: &dyn Source,
    source_id: &str,
) -> Result<u64, sqlx::Error> {
    let unmet: Vec<(String, serde_json::Value)> = sqlx::query_as(
        "select b.entity_id, i.payload
           from sync.item_brought_in b
           join sync.item i on i.entity_id = b.entity_id
           join knobas.entity e on e.id = b.entity_id
          where b.source_id = $1 and i.synced_at < now() and e.deleted_at is null
          order by b.at desc, b.entity_id
          limit $2",
    )
    .bind(source_id)
    .bind(ASKED_AT_MOST)
    .fetch_all(&mut **tx)
    .await?;
    // Every read before any write: the counts' lock waits on no network.
    let mut gone: Vec<String> = Vec::new();
    for (entity, payload) in unmet {
        match source.refresh_with_payload(&entity, &payload).await {
            Ok(RefreshAnswer::Gone) => gone.push(entity),
            Ok(RefreshAnswer::Item(item)) if item.entity.to_string() != entity => {
                tracing::warn!(entity, answered = %item.entity, "the source answered another item");
            }
            Ok(RefreshAnswer::Item(item)) if item.deleted => gone.push(entity),
            Ok(_) => {}
            Err(error) => {
                tracing::warn!(entity, %error, "an item no run has met yet could not be read");
            }
        }
    }
    if gone.is_empty() {
        return Ok(0);
    }
    let shares = Shares::before(tx, source_id, &gone).await?;
    let tombstoned = sqlx::query(
        "update knobas.entity set deleted_at = now() where id = any($1) and deleted_at is null",
    )
    .bind(&gone)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    shares.settle(tx, source_id, &gone).await?;
    crate::source_changed::stamp(tx, source_id).await?;
    Ok(tombstoned)
}

/// Forget the items this run handed, and where it `asked` ([`still_there`]),
/// those brought in more than a day ago. A backfill asks nothing. An old one it
/// forgot would stay in the mirror for good where the source no longer has it.
///
/// **After the run's closing update of the source's row.** A source being
/// deleted holds that row and takes its items, and with them these rows. A run
/// that held one of these first would wait for the source's row, and the delete
/// for the run.
pub(crate) async fn forget(
    conn: &mut PgConnection,
    source_id: &str,
    asked: bool,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "delete from sync.item_brought_in b
          using sync.item i
          where i.entity_id = b.entity_id and b.source_id = $1
            and (i.synced_at = now() or ($2 and b.at <= now() - interval '24 hours'))",
    )
    .bind(source_id)
    .bind(asked)
    .execute(conn)
    .await?;
    Ok(())
}
