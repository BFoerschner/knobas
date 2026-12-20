//! The items a [refresh](crate::refresh) brought into the mirror and no run
//! has handed yet (#3183, migration `0125`).
//!
//! An item created in knobas is read back by its id once the write lands. Its
//! source's listing may not have it yet (Confluence's is a search index), so
//! the next run doesn't meet it, and no position an adapter stores names it:
//! a refresh of one item moves none. To a whole walk it looks deleted.
//!
//! An item that a removed source left is no other, where the source added again
//! has not handed it yet (#3249): the refresh says that it is there, and the
//! position doesn't name it.
//!
//! So the engine keeps it in mind, until a run hands it at the latest. For a
//! day the sweep spares it ([`crate::SWEEP`]). A run asks the source for such
//! items by their id, at most eight of them ([`ask_again`]), which is also how
//! one deleted before any run met it leaves the mirror. A backfill asks for
//! none, and neither does a run that is held for any item: a walk from the top
//! after a refused position (#3205), and the first sync of a source added again
//! over the items it left (#3232).
//! After that day one answer is enough to forget it, and after
//! seven the first read of it that fails ([`settle`]). One no run asked for stays
//! until a run does, however old (#3208).

use knobas_source::{RefreshAnswer, Source};
use sqlx::{PgConnection, Postgres, Transaction};

/// The most items one run asks for. What it asks for waits on the source with
/// the run's transaction open.
const ASKED_AT_MOST: i64 = 8;

/// Note that a refresh brought `entity` into the mirror, which held no live
/// copy of it, or one that its source had not handed since it was added (#3249).
/// The caller wrote the item in the same transaction.
///
/// One already noted left the mirror in between, so its day starts again.
pub(crate) async fn note(
    conn: &mut PgConnection,
    source_id: &str,
    entity: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "insert into sync.item_brought_in (entity_id, source_id) values ($1, $2)
         on conflict (entity_id) do update set at = now(), asked_at = null",
    )
    .bind(entity)
    .bind(source_id)
    .execute(conn)
    .await?;
    Ok(())
}

/// What a run learned of the items it asked for ([`ask_again`]).
#[derive(Default)]
pub(crate) struct Asked {
    /// How many the source no longer has, tombstoned.
    pub(crate) removed: u64,
    /// The items read, in order, the one whose read failed included.
    read: Vec<String>,
    /// Those of them the source answered for.
    answered: Vec<String>,
    /// The one whose read failed, which is the last one made. One answered *gone*
    /// whose entity somebody held is neither this nor answered.
    failed: Option<String>,
}

/// Ask `source` for the brought-in items this run did not hand, as a refresh
/// asks, and tombstone those it says are gone. Those never asked for come
/// first, the newest of them first, then the one asked for longest ago.
///
/// Only *gone* changes the mirror, or an item answered as deleted, which is the
/// same. An item that is still there is the next run's to hand, and writing it
/// here would count as handed what the walk missed.
///
/// The first read that fails is the last one made, and an answer about another
/// item is a failed read. It says nothing of the item and doesn't fail the run.
/// A source that hangs so costs a run one read's time and not eight.
///
/// It writes nothing to the table itself: [`settle`] does, as the run's last
/// step.
pub(crate) async fn ask_again(
    tx: &mut Transaction<'_, Postgres>,
    source: &dyn Source,
    source_id: &str,
) -> Result<Asked, sqlx::Error> {
    let unmet: Vec<(String, serde_json::Value)> = sqlx::query_as(
        "select b.entity_id, i.payload
           from sync.item_brought_in b
           join sync.item i on i.entity_id = b.entity_id
           join knobas.entity e on e.id = b.entity_id
          where b.source_id = $1 and i.synced_at < now() and e.deleted_at is null
          order by b.asked_at nulls first, b.at desc, b.entity_id
          limit $2",
    )
    .bind(source_id)
    .bind(ASKED_AT_MOST)
    .fetch_all(&mut **tx)
    .await?;
    let mut asked = Asked::default();
    // Every read before any write, so a run that wrote nothing so far takes no
    // lock it would hold while the source answers.
    let mut gone: Vec<String> = Vec::new();
    for (entity, payload) in unmet {
        asked.read.push(entity.clone());
        match source.refresh_with_payload(&entity, &payload).await {
            Ok(RefreshAnswer::Item(item)) if item.entity.to_string() != entity => {
                tracing::warn!(entity, answered = %item.entity, "the source answered another item");
                asked.failed = Some(entity);
                break;
            }
            Err(error) => {
                tracing::warn!(entity, %error, "an item no run has met yet could not be read");
                asked.failed = Some(entity);
                break;
            }
            Ok(RefreshAnswer::Gone) => gone.push(entity.clone()),
            Ok(RefreshAnswer::Item(item)) if item.deleted => gone.push(entity.clone()),
            Ok(_) => {}
        }
        asked.answered.push(entity);
    }
    if !gone.is_empty() {
        // Only those nobody holds. A source being deleted takes its items and
        // their entities first (`crate::config`'s purge) and then waits for the
        // source's row, which this run may hold since it recorded a role's
        // verdict. Waiting for an entity here would be a deadlock, and an item
        // somebody deletes needs no tombstone. One skipped for another reason
        // counts as not answered, so a later run asks for it again.
        let free: Vec<String> = sqlx::query_scalar(
            "select id from knobas.entity where id = any($1) for no key update skip locked",
        )
        .bind(&gone)
        .fetch_all(&mut **tx)
        .await?;
        asked
            .answered
            .retain(|id| !gone.contains(id) || free.contains(id));
        if !free.is_empty() {
            asked.removed = crate::refresh::tombstone(tx, source_id, &free).await?;
        }
    }
    Ok(asked)
}

/// Forget the items this run handed, and after a run that `asked`, those a day
/// old it got an answer for, and of those a week old the one whose read failed and
/// any that is live no longer, which no run asks for. Stamp the others it read, for
/// the next run's order. `None` is a run that asked for none, a backfill or one
/// held for any item (#3205, #3232).
///
/// One nobody asked for is not forgotten by its age, for it would stay in the
/// mirror for good where the source lost it (#3208). Each run reads the first in
/// the order and puts it behind the others, so a run gets to it, and a read that
/// fails each time costs no more than the first one past the week.
///
/// Only the rows nobody holds. A source being deleted takes its items first, and
/// with them these rows, and then waits for the source's row, which this run
/// holds by now (`crate::config::delete`). Waiting for it here would be a
/// deadlock.
pub(crate) async fn settle(
    conn: &mut PgConnection,
    source_id: &str,
    asked: Option<&Asked>,
) -> Result<(), sqlx::Error> {
    let none = Asked::default();
    let of = asked.unwrap_or(&none);
    sqlx::query(
        "delete from sync.item_brought_in
          where entity_id in (
                select b.entity_id
                  from sync.item_brought_in b
                  join sync.item i on i.entity_id = b.entity_id
                 where b.source_id = $1
                   and (i.synced_at = now()
                        or (b.entity_id = any($2) and b.at <= now() - interval '24 hours')
                        or ($3 and b.at <= now() - interval '7 days'
                            and (b.entity_id = $4
                                 or not exists (
                                    select 1 from knobas.entity e
                                     where e.id = b.entity_id and e.deleted_at is null))))
                   for update of b skip locked)",
    )
    .bind(source_id)
    .bind(&of.answered)
    .bind(asked.is_some())
    .bind(&of.failed)
    .execute(&mut *conn)
    .await?;
    if of.read.is_empty() {
        return Ok(());
    }
    // `now()` is one instant for the whole run, so the order is added to it.
    sqlx::query(
        "with held as (
             select entity_id from sync.item_brought_in
              where entity_id = any($1) for update skip locked
         )
         update sync.item_brought_in b
            set asked_at = now() + r.n * interval '1 microsecond'
           from held, unnest($1::text[]) with ordinality as r(entity_id, n)
          where b.entity_id = held.entity_id and r.entity_id = held.entity_id",
    )
    .bind(&of.read)
    .execute(conn)
    .await?;
    Ok(())
}
