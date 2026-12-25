//! A **refresh**: one item read from its source and written into the mirror,
//! outside any run (`CONTEXT.md` *Refresh*, ADR-0031).
//!
//! The mirror's second writer, beside [`crate::run_once`] and its siblings,
//! and it writes the way a run does: under the source's run lock
//! (`pg_advisory_xact_lock` on the source id), through the run's own item and
//! entity writes (`PgSink`), and with a run's per-item work for its one item
//! (the role check, a monitor's sample, alerts and attachments, the
//! saved-view projection, the job contexts' follow). It moves no cursor,
//! sweeps nothing and writes no "synced" activity line. An item new to the
//! mirror by its read is noted, since no run has met it (#3183,
//! `crate::brought_in`), and so is one a removed source left that the source
//! added again has not handed (#3249).
//!
//! **Serialized, not versioned.** The read happens inside the lock, so a
//! refresh that arrives while a run of its source is in flight waits for that
//! run to commit and reads after it ([`Lock::Wait`], a landed write's read
//! back), or reads nothing and says so ([`Lock::Try`], the reader's
//! *Refresh*: a run holds the lock for the whole run, network included, 74 to
//! 242 s in the scale database's log, and the button said *Refreshing…* all
//! that while; the query audit of PR #2479, 2026-11-12). A run fetches inside its transaction and
//! item writes overwrite unconditionally, so a run that began before a write
//! could otherwise commit its older payload over what the refresh read.
//!
//! Links on arrival are the app's (`knobas_app::sources::write_queue`), which
//! resolves them once a refresh ends, as it does once a run ends.

use knobas_core::entity::EntityRef;
use knobas_source::{Cursor, RefreshAnswer, Sink, Source, SourceError, UnderAnswer};
use sqlx::{Connection, PgConnection, Postgres, Transaction};

use crate::scheduler::SchedulerDeps;
use crate::{
    Before, Declared, HOLD_AT_LEAST, HeldBy, HoldAt, LiveBefore, PerItem, PgSink, SyncError,
    check_source_id,
    item_read::{self, Compare},
    keep_hold,
    kind_count::Shares,
    per_item_work, role_check, would_hold,
};

/// What a refresh did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefreshOutcome {
    /// The item is in the mirror as the source holds it, live again if it
    /// was tombstoned.
    Refreshed,
    /// The source no longer has it: the entity is tombstoned.
    Gone,
    /// The adapter does not read this item by id. Nothing was written; the
    /// caller runs the source instead.
    NotOffered,
    /// Under [`Lock::Try`], or past [`Lock::WaitAtMost`]'s patience, a run
    /// of the source held its lock: nothing was
    /// read or written. That run writes the item as the source holds it when
    /// it ends, or, where the run started before what changed it, the next.
    RunInFlight,
    /// A walk under a parent (ADR-0047) emitted nothing: the mirror already
    /// holds the parent and what stands under it as the source does. Nothing
    /// was written, so nothing a page drew is out of date (the pr-state fix,
    /// 2026-11-24: a page that walks its repository each time it is shown
    /// must not drop every answer the window holds when nothing moved). Also
    /// one item read by id that arrived as the mirror holds it, which was
    /// only stamped (the TeamCity run fix, 2026-11-25).
    Unchanged,
}

/// Whether a refresh waits for the source's run lock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lock {
    /// Wait for a run in flight to commit, then read after it.
    Wait,
    /// Take the lock only if no run holds it, else answer
    /// [`RefreshOutcome::RunInFlight`] at once.
    Try,
    /// Wait for the lock at most this long, then answer
    /// [`RefreshOutcome::RunInFlight`] as [`Lock::Try`] does: a landed
    /// write's effect (ADR-0064), whose wait behind a run of another source
    /// that may not stand aside would otherwise hold up the write's own run.
    /// The bound is Postgres's `lock_timeout` on the lock's ask alone, so no
    /// read is dropped half done.
    WaitAtMost(std::time::Duration),
}

/// Why a refresh did not happen, or failed.
#[derive(Debug, thiserror::Error)]
pub enum RefreshError {
    /// Not an entity id at all.
    #[error("{0:?} is not an entity id")]
    NotAnEntity(String),
    /// No source holds this id's namespace.
    #[error("source {0:?} is not configured")]
    NotConfigured(String),
    /// The reader turned the source off: nothing is read from it.
    #[error("source {0:?} is turned off")]
    TurnedOff(String),
    /// The adapter could not be built: its keychain entry, or its config.
    #[error("{0}")]
    Build(String),
    /// The read or the write failed. Nothing was written.
    #[error(transparent)]
    Sync(#[from] SyncError),
}

/// Refresh `entity_id` from the source its namespace names, as configured:
/// refused for a source the reader turned off before anything is read, and
/// [`RefreshOutcome::NotOffered`] off the built adapter's descriptor
/// ([`knobas_source::SourceDescriptor::refreshes`]) before a connection is
/// opened. Otherwise [`refresh_item`] on a connection of its own (§10.6(c),
/// as a run has), which it may hold while it waits behind a run in flight.
///
/// # Errors
///
/// [`RefreshError`].
pub async fn of_entity(
    deps: &SchedulerDeps,
    entity_id: &str,
    lock: Lock,
) -> Result<RefreshOutcome, RefreshError> {
    let entity =
        EntityRef::parse(entity_id).map_err(|_| RefreshError::NotAnEntity(entity_id.to_owned()))?;
    let cfg = crate::config::get(&deps.pool, &entity.namespace)
        .await
        .map_err(SyncError::Db)?
        .ok_or_else(|| RefreshError::NotConfigured(entity.namespace.clone()))?;
    if !cfg.enabled {
        return Err(RefreshError::TurnedOff(cfg.id));
    }
    let source = crate::scheduler::build_source(deps, &cfg)
        .await
        .map_err(|failure| RefreshError::Build(failure.message()))?;
    if !source.descriptor().refreshes() {
        return Ok(RefreshOutcome::NotOffered);
    }
    let mut conn = deps.connections.open().await.map_err(SyncError::Db)?;
    let outcome = refresh_item_under(&mut conn, source.as_ref(), entity_id, lock).await;
    if let Err(error) = Connection::close(conn).await {
        tracing::debug!(entity_id, %error, "closing the refresh's connection failed");
    }
    // A walk that was held replaced the hold the reader knows of, if one stood
    // that they had not accepted (#3137): they accept what they were shown. An
    // accepted one stands as it was, and is its run's to tell of.
    if let Err(SyncError::Held(_)) = &outcome {
        match crate::config::health_of(&deps.pool, &cfg.id).await {
            Ok(Some(health)) if health.hold.as_ref().is_some_and(|hold| !hold.accepted) => {
                deps.events.source_health(health);
            }
            Ok(_) => {}
            Err(error) => tracing::warn!(entity_id, %error, "reading the health failed"),
        }
    }
    Ok(outcome?)
}

/// Read `entity` from `source` under the source's run lock and write what it
/// answered, in one transaction on `conn`. Where the mirror holds the item
/// live, the source is asked [`Source::refresh_with_payload`], handed the
/// payload it holds (#2778); otherwise [`Source::refresh`].
///
/// * [`RefreshAnswer::Item`] goes through the run's item write, which also
///   clears a tombstone: an item that answers again is live again. An item
///   the source answers deleted is tombstoned, as a run would.
/// * [`RefreshAnswer::Gone`] tombstones the entity, keeping the first
///   deletion's time as the sweep does. An id the mirror never held stays
///   unheld.
/// * [`RefreshAnswer::NotOffered`] writes nothing.
///
/// # Errors
///
/// [`SyncError::BadSourceId`] before anything is read;
/// [`SyncError::Source`] for a failed read, an id outside the source's
/// namespace, or an answer about another item; [`SyncError::Db`] for a failed
/// statement. Every one rolls back, which releases the lock.
pub async fn refresh_item(
    conn: &mut PgConnection,
    source: &dyn Source,
    entity: &str,
) -> Result<RefreshOutcome, SyncError> {
    refresh_item_under(conn, source, entity, Lock::Wait).await
}

/// [`refresh_item`], waiting for the run lock or not as `lock` says.
///
/// # Errors
///
/// As [`refresh_item`].
pub async fn refresh_item_under(
    conn: &mut PgConnection,
    source: &dyn Source,
    entity: &str,
    lock: Lock,
) -> Result<RefreshOutcome, SyncError> {
    let descriptor = source.descriptor();
    check_source_id(&descriptor.id)?;
    let (source_id, declared) = Declared::of(descriptor);
    let in_namespace = EntityRef::parse(entity).is_ok_and(|e| e.namespace == source_id);
    if !in_namespace {
        return Err(SyncError::Source(SourceError::protocol(format!(
            "{entity:?} is not an item of source {source_id:?}"
        ))));
    }
    let mut tx = conn.begin().await?;
    let mut row_instance = None;
    // The explicit rollback, for the reason `run_inner` gives: on a
    // connection of its own, a dropped transaction keeps the lock.
    match refresh_locked(
        &mut tx,
        source,
        &source_id,
        declared,
        entity,
        lock,
        &mut row_instance,
    )
    .await
    {
        Ok(outcome) => {
            tx.commit().await?;
            Ok(outcome)
        }
        Err(error) => {
            if let Err(rollback) = tx.rollback().await {
                tracing::warn!(source_id, %rollback, "rolling the failed refresh back failed");
            }
            // A walk held as a run is (below) keeps its hold for the health
            // line and the reader's accept, unless one is accepted already.
            if let SyncError::Held(hold) = &error {
                keep_hold(
                    &mut *conn,
                    &source_id,
                    row_instance.as_deref(),
                    hold,
                    HeldBy::Walk,
                )
                .await;
            }
            Err(error)
        }
    }
}

/// Ask for the source's run lock in `tx`, waiting at most `patience`
/// ([`Lock::WaitAtMost`]). Answers whether it is held. The ask runs in a
/// savepoint under `lock_timeout`, so one that runs out leaves `tx` usable,
/// and the setting is put back once the lock is held, so the refresh's own
/// writes wait as they always have.
async fn wait_at_most(
    tx: &mut Transaction<'_, Postgres>,
    source_id: &str,
    patience: std::time::Duration,
) -> Result<bool, sqlx::Error> {
    /// Postgres's `lock_not_available`, what a `lock_timeout` raises.
    const LOCK_NOT_AVAILABLE: &str = "55P03";
    let before: String = sqlx::query_scalar("select current_setting('lock_timeout')")
        .fetch_one(&mut **tx)
        .await?;
    sqlx::query("savepoint run_lock").execute(&mut **tx).await?;
    sqlx::query("select set_config('lock_timeout', $1, true)")
        .bind(format!("{}ms", patience.as_millis().max(1)))
        .execute(&mut **tx)
        .await?;
    let asked = sqlx::query("select pg_advisory_xact_lock(hashtext($1::text))")
        .bind(source_id)
        .execute(&mut **tx)
        .await;
    match asked {
        Ok(_) => {
            sqlx::query("release savepoint run_lock")
                .execute(&mut **tx)
                .await?;
            sqlx::query("select set_config('lock_timeout', $1, true)")
                .bind(before)
                .execute(&mut **tx)
                .await?;
            Ok(true)
        }
        Err(sqlx::Error::Database(error))
            if error.code().as_deref() == Some(LOCK_NOT_AVAILABLE) =>
        {
            // Rolling back to the savepoint puts `lock_timeout` back too.
            sqlx::query("rollback to savepoint run_lock")
                .execute(&mut **tx)
                .await?;
            Ok(false)
        }
        Err(error) => Err(error),
    }
}

/// Tombstone the entities `ids`, which the source says are gone, keeping a
/// tombstone's first time. The kinds' counts move with them (#2828). Answers how
/// many it tombstoned.
pub(crate) async fn tombstone(
    tx: &mut Transaction<'_, Postgres>,
    source_id: &str,
    ids: &[String],
) -> Result<u64, sqlx::Error> {
    let shares = Shares::before(tx, source_id, ids).await?;
    let tombstoned = sqlx::query(
        "update knobas.entity set deleted_at = now() where id = any($1) and deleted_at is null",
    )
    .bind(ids)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    shares.settle(tx, source_id, ids).await?;
    if tombstoned > 0 {
        crate::source_changed::stamp(tx, source_id).await?;
    }
    Ok(tombstoned)
}

async fn refresh_locked(
    tx: &mut Transaction<'_, Postgres>,
    source: &dyn Source,
    source_id: &str,
    declared: Declared,
    entity: &str,
    lock: Lock,
    row_instance: &mut Option<String>,
) -> Result<RefreshOutcome, SyncError> {
    let Declared {
        kinds,
        exhaustive: _,
        monitor_paths,
        saved_views,
        role_check,
        payload_paths,
        private_titles,
        passwords: _,
        plurals,
        expiry_check: _,
    } = declared;
    // The run's lock: waits for a run in flight to commit, or under
    // `Lock::Try` reads nothing while one holds it; either way holds off the
    // next run until this commits.
    match lock {
        Lock::Wait => {
            sqlx::query("select pg_advisory_xact_lock(hashtext($1::text))")
                .bind(source_id)
                .execute(&mut **tx)
                .await?;
        }
        Lock::WaitAtMost(patience) => {
            if !wait_at_most(tx, source_id, patience).await? {
                return Ok(RefreshOutcome::RunInFlight);
            }
        }
        Lock::Try => {
            let taken: bool =
                sqlx::query_scalar("select pg_try_advisory_xact_lock(hashtext($1::text))")
                    .bind(source_id)
                    .fetch_one(&mut **tx)
                    .await?;
            if !taken {
                return Ok(RefreshOutcome::RunInFlight);
            }
        }
    }

    // The payload the mirror holds live for the item, read inside the lock
    // as the run's own writes are (#2778): a source that dropped the item
    // answers it from this, and a tombstoned or expired one is never handed
    // back, so a refresh cannot raise what the mirror let go. And whether the
    // source never handed it (#3249), before the write stamps it.
    let held: Option<(serde_json::Value, bool)> = sqlx::query_as(
        "select i.payload, coalesce(i.synced_at < c.created_at, false)
           from sync.item i
           join knobas.entity e on e.id = i.entity_id
           left join knobas.source_config c on c.id = i.source_id
          where i.entity_id = $1 and i.source_id = $2 and e.deleted_at is null",
    )
    .bind(entity)
    .bind(source_id)
    .fetch_optional(&mut **tx)
    .await?;
    let (payload, never_handed) = held.unzip();
    let answer = match &payload {
        Some(payload) => source.refresh_with_payload(entity, payload).await?,
        None => source.refresh(entity).await?,
    };
    let outcome = match answer {
        RefreshAnswer::NotOffered => {
            // The read of the item with what stands under it (ADR-0047),
            // from the position the source stands at, read inside the lock
            // as a run reads it: a run's end writes the whole cursor, and a
            // position read before the lock could be one that run replaced.
            let stored: Option<(Option<Cursor>, String)> = sqlx::query_as(
                "select cursor, instance_id::text from knobas.source_config where id = $1",
            )
            .bind(source_id)
            .fetch_optional(&mut **tx)
            .await?;
            let (stored, instance_id) = match stored {
                Some((cursor, instance_id)) => (cursor, Some(instance_id)),
                None => (None, None),
            };
            *row_instance = instance_id.clone();
            let (items, cursor) = match source.refresh_under(entity, stored.as_deref()).await? {
                UnderAnswer::NotOffered => return Ok(RefreshOutcome::NotOffered),
                UnderAnswer::Walked { items, cursor } => (items, cursor),
            };
            if items.is_empty() {
                // From the position a run just left, an unchanged source
                // emits nothing (contract clause 13): nothing to write, and
                // no per-item work for an item nothing touched.
                if let (Some(cursor), Some(instance_id)) = (cursor, instance_id.as_deref()) {
                    sqlx::query(
                        "update knobas.source_config set cursor = $1
                          where id = $2 and instance_id = $3::uuid",
                    )
                    .bind(&cursor)
                    .bind(source_id)
                    .bind(instance_id)
                    .execute(&mut **tx)
                    .await?;
                }
                return Ok(RefreshOutcome::Unchanged);
            }
            let gone = items
                .iter()
                .any(|item| item.deleted && item.entity.to_string() == entity);
            // The walk may hand any number of tombstones (ADR-0047: a parent
            // the source no longer has, with what stood under it), so it is
            // held as a run is (#2702; the final review of #2638, finding
            // 1): counted against what was live before it, each item for the
            // kind the mirror held it in, read before the write (#3195), and
            // rolled back past the threshold. Also where the reader accepted
            // a removal (#3137): the accept is for the one run it starts, and a walk
            // that used it too would let as many go again. A walk that hands
            // fewer than the hold's floor is never held, and counts nothing
            // (#3112). Items handed under an expiring kind are read too, in
            // case live items of another kind are reclassified and expire on
            // arrival (#3198).
            let expiring_kinds: std::collections::HashSet<&str> = payload_paths
                .iter()
                .filter(|paths| paths.expiry.is_some() || paths.leaves_with_parent)
                .map(|paths| paths.kind.as_str())
                .collect();
            let handed: Vec<String> = items
                .iter()
                .filter(|item| item.deleted || expiring_kinds.contains(item.kind.as_str()))
                .map(|item| item.entity.to_string())
                .collect();
            let live_before = if handed.len() as u64 >= HOLD_AT_LEAST {
                Some(LiveBefore::read(tx, source_id, &handed).await?)
            } else {
                None
            };
            let (rewritten, expired_reclassified) = write_items(
                tx,
                source_id,
                kinds,
                &private_titles,
                role_check,
                &payload_paths,
                items,
            )
            .await?;
            if let Some(live_before) = live_before
                && let Some(hold) = would_hold(
                    tx,
                    source_id,
                    Before::Read(&live_before),
                    &plurals,
                    HoldAt::MostOfAKind,
                    &std::collections::HashSet::new(),
                    &expired_reclassified,
                )
                .await?
            {
                return Err(SyncError::Held(Box::new(hold)));
            }
            // The parent's position moves with its rows, in this transaction:
            // Gitea's change gates compare the forge with the position, so
            // rows written past it would be judged against a forge that may
            // since have gone back to it (ADR-0047).
            if let (Some(cursor), Some(instance_id)) = (cursor, instance_id.as_deref()) {
                sqlx::query(
                    "update knobas.source_config set cursor = $1
                      where id = $2 and instance_id = $3::uuid",
                )
                .bind(&cursor)
                .bind(source_id)
                .bind(instance_id)
                .execute(&mut **tx)
                .await?;
            }
            if gone {
                RefreshOutcome::Gone
            } else if rewritten == 0 && tombstoned(tx, entity).await?.is_none() {
                // Past its keep time, and deleted since it expired (#3138):
                // nothing was written, as for one item below.
                RefreshOutcome::Unchanged
            } else {
                RefreshOutcome::Refreshed
            }
        }
        RefreshAnswer::Gone => {
            tombstone(tx, source_id, &[entity.to_owned()]).await?;
            RefreshOutcome::Gone
        }
        RefreshAnswer::Item(item) => {
            if item.entity.to_string() != entity {
                return Err(SyncError::Source(SourceError::protocol(format!(
                    "asked for {entity}, the source answered {}",
                    item.entity
                ))));
            }
            let deleted = item.deleted;
            // New to the mirror by this read, or left by the source that was
            // removed.
            let brought_in = never_handed.unwrap_or(true);
            let (rewritten, _) = write_items(
                tx,
                source_id,
                kinds,
                &private_titles,
                role_check,
                &payload_paths,
                vec![item],
            )
            .await?;
            // No run has handed it, so no position names it (#3183, #3249).
            if brought_in && tombstoned(tx, entity).await? == Some(false) {
                crate::brought_in::note(tx, source_id, entity).await?;
            }
            if deleted || (rewritten == 0 && tombstoned(tx, entity).await? == Some(true)) {
                // Answered deleted, or past its keep time on arrival and so
                // not written (#2751): either way the mirror holds no live
                // copy of it now.
                RefreshOutcome::Gone
            } else if rewritten == 0 {
                // The item arrived as the mirror holds it (the TeamCity run
                // fix, 2026-11-25): a run in flight read again while it waits
                // for an agent tells nothing, as a walk with no news does.
                RefreshOutcome::Unchanged
            } else {
                RefreshOutcome::Refreshed
            }
        }
    };

    per_item_work(
        tx,
        source_id,
        &PerItem {
            monitor_paths,
            saved_views,
            payload_paths,
        },
        Some(entity),
    )
    .await?;
    // The marks last (#3020): of this one item, or of all a walk wrote.
    item_read::settle(tx, source_id, Compare::Noted).await?;
    Ok(outcome)
}

/// Write the item a **direct write** answered (ADR-0056) into the mirror, as
/// a refresh writes the item it read: under the source's run lock, through
/// the run's item write and its checks (the role's record, the title kept in
/// the mirror), then the per-item work. No run follows: a source by hand is
/// asked nothing more. It waits for a run in flight; its caller stops one
/// that may stand aside and starts that one again (#2908, ADR-0031 as
/// amended 2026-12-18).
///
/// # Errors
/// [`SyncError`] for an item of another source, or the database's.
pub async fn write_direct(
    conn: &mut PgConnection,
    source: &dyn Source,
    item: knobas_source::SyncItem,
) -> Result<(), SyncError> {
    let descriptor = source.descriptor();
    check_source_id(&descriptor.id)?;
    let (source_id, declared) = Declared::of(descriptor);
    let entity = item.entity.to_string();
    if item.entity.namespace != source_id {
        return Err(SyncError::Source(SourceError::protocol(format!(
            "{entity:?} is not an item of source {source_id:?}"
        ))));
    }
    let Declared {
        kinds,
        exhaustive: _,
        monitor_paths,
        saved_views,
        role_check,
        payload_paths,
        private_titles,
        passwords: _,
        plurals: _,
        expiry_check: _,
    } = declared;
    let mut tx = conn.begin().await?;
    let written = async {
        sqlx::query("select pg_advisory_xact_lock(hashtext($1::text))")
            .bind(&source_id)
            .execute(&mut *tx)
            .await?;
        let _ = write_items(
            &mut tx,
            &source_id,
            kinds,
            &private_titles,
            role_check,
            &payload_paths,
            vec![item],
        )
        .await?;
        per_item_work(
            &mut tx,
            &source_id,
            &PerItem {
                monitor_paths,
                saved_views,
                payload_paths,
            },
            Some(&entity),
        )
        .await?;
        item_read::settle(&mut tx, &source_id, Compare::Noted).await?;
        Ok::<(), SyncError>(())
    }
    .await;
    match written {
        Ok(()) => {
            tx.commit().await?;
            Ok(())
        }
        Err(error) => {
            if let Err(rollback) = tx.rollback().await {
                tracing::warn!(source_id, %rollback, "rolling the direct write's item back failed");
            }
            Err(error)
        }
    }
}

/// Write what a refresh read through the run's item write, judged as a run
/// judges: the same role rule an incremental run's handful of records is
/// held to, and expiry on arrival (#2751, ADR-0068): an item past its keep
/// time is not written, and expired where the mirror holds it live, and so is
/// one that leaves with a parent the same walk was refused (#3082). One that
/// the mirror doesn't hold live, under a parent it doesn't hold live and the
/// walk doesn't hand, isn't written either (#3138). An item the mirror can't take
/// (#3231) fails the write, and the caller rolls all of it back. Answers how many
/// rows the write rewrote: 0 when every item arrived as the mirror holds it and was
/// only stamped, or was not written.
async fn write_items(
    tx: &mut Transaction<'_, Postgres>,
    source_id: &str,
    kinds: std::collections::HashSet<String>,
    private_titles: &std::collections::HashSet<String>,
    role_check: knobas_source::role::data::DataCheck,
    payload_paths: &[knobas_core::payload::KindPaths],
    mut items: Vec<knobas_source::SyncItem>,
) -> Result<(u64, std::collections::HashMap<String, String>), SyncError> {
    // Before anything is asked of the database by what they hold (#3231).
    items.iter_mut().for_each(crate::not_stored::repair);
    let kept_roles = role_check::load(tx, source_id).await?;
    let role_check = (!role_check.is_empty() && role_check::wanted(&role_check, &kept_roles))
        .then_some(role_check);
    let enforce = crate::expiry::Enforce::load(tx, source_id, payload_paths).await?;
    let items = enforce.drop_orphans(tx, source_id, items).await?;
    let handed: Vec<(String, String)> = items
        .iter()
        .filter(|item| !item.deleted)
        .map(|item| (item.entity.to_string(), item.kind.clone()))
        .collect();
    let (roles, rewritten, expired_reclassified, enforce) = {
        let mut sink = PgSink::new(tx, source_id.to_owned(), kinds, role_check)
            .with_private_titles(private_titles.clone())
            .with_expiry(enforce, None);
        for item in items {
            sink.item(item).await?;
        }
        sink.flush().await?;
        // No run, so no source's row to say it on (#3231).
        if let Some(refusal) = sink.not_stored.refusal() {
            return Err(SyncError::Source(SourceError::Sink(refusal)));
        }
        (
            sink.roles,
            sink.rewritten,
            sink.expired_reclassified,
            sink.expiry,
        )
    };
    enforce.read_their_parents(tx, source_id, &handed).await?;
    if let Some(check) = roles {
        role_check::record(tx, source_id, &kept_roles, &check.finish()).await?;
    }
    Ok((rewritten, expired_reclassified))
}

/// Whether the mirror holds `entity` as a tombstone; `None` where it doesn't
/// hold it at all.
async fn tombstoned(
    tx: &mut Transaction<'_, Postgres>,
    entity: &str,
) -> Result<Option<bool>, SyncError> {
    let tombstoned: Option<bool> =
        sqlx::query_scalar("select deleted_at is not null from knobas.entity where id = $1")
            .bind(entity)
            .fetch_optional(&mut **tx)
            .await?;
    Ok(tombstoned)
}
