//! **When a source last changed in the mirror** (#3054, spec #3047,
//! migration `0113`): a stamp per source in `sync.source_changed`, written
//! in the transaction of every run or refresh that writes, tombstones or
//! expires one of its items, and read in one probe.
//!
//! A run stamps every item it sees (`synced_at`), changed or not, so the
//! newest of those is when a run last *saw* the source, not when anything
//! in it changed. This stamp moves only where the mirror's copy did: an
//! item written with something new (`PgSink`'s rewritten rows), a tombstone
//! (the sweep, a refresh that finds the item gone, the adapter's own) or an
//! expiry. A page's held answer read after it is no older than the mirror
//! (ADR-0042), and is not set aside by a run that changed nothing.
//!
//! The stamp is the transaction's `now()`, the instant every row the run
//! wrote is stamped with, so it is when the run began, as `synced_at` is.

use chrono::{DateTime, Utc};
use sqlx::{PgConnection, PgPool};

/// Stamp source `source_id` as changed by the transaction `conn` is in.
/// Written once a transaction: a later stamp in the same one finds it set.
///
/// # Errors
///
/// The database's.
pub(crate) async fn stamp(conn: &mut PgConnection, source_id: &str) -> Result<(), sqlx::Error> {
    sqlx::query(
        "insert into sync.source_changed (source_id, changed_at) values ($1, now())
         on conflict (source_id) do update set changed_at = excluded.changed_at
          where sync.source_changed.changed_at <> excluded.changed_at",
    )
    .bind(source_id)
    .execute(conn)
    .await?;
    Ok(())
}

/// When source `source_id` last changed in the mirror; `None` for one no
/// run or refresh has changed since the stamp was kept.
///
/// # Errors
///
/// The database's.
pub async fn at(pool: &PgPool, source_id: &str) -> Result<Option<DateTime<Utc>>, sqlx::Error> {
    sqlx::query_scalar("select changed_at from sync.source_changed where source_id = $1")
        .bind(source_id)
        .fetch_optional(pool)
        .await
}
