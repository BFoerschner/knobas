//! `knobas.source_config`: the schedule, the credential verdict, and the
//! backoff the scheduler obeys.
//!
//! Spec §3: one configuration per source, a per-source sync schedule, and
//! credential health (credential expiry countdown, 401 detection). The secret
//! itself is **never** here -- interfaces §3 puts it in the OS keychain, keyed
//! by the source id, and this module has no field that could hold one.
//!
//! [`AuthState`] and [`CredentialHealth`] are [`crate::health`]'s, re-exported
//! rather than redeclared: they are the payload of the `source:health` event
//! and have a TypeScript mirror pinned against them, so a second spelling of
//! either would be a second wire format.
//!
//! # Why `next_run_at` is not a column
//!
//! P7: the interval means "seconds after the previous run *finished*", so the
//! next time is a function of `knobas.sync_run`'s newest `finished_at`, the
//! interval, and the persisted `backoff_until`. A stored column would be a
//! second truth that a crashed run, a manual sync or an edited interval
//! immediately falsifies.

use std::time::Duration;

use chrono::{DateTime, Utc};
use knobas_source::AuthMethod;
use sqlx::PgPool;

pub use crate::health::{AuthState, CredentialHealth, TombstoneHold};

/// P7's ladder, in seconds: 1 → 2 → 5 → 15 → 60 minutes, then flat.
pub const BACKOFF_LADDER_SECS: [i64; 5] = [60, 120, 300, 900, 3600];

/// How long to wait after `consecutive_failures` failed runs in a row.
///
/// Clamped at the top rung: a source that has been unreachable for a week is
/// retried hourly for ever, which is cheap and keeps it recovering by itself
/// the moment the network comes back. Clamped at the bottom too -- a caller
/// that computed zero (or, through its own arithmetic bug, a negative) still
/// gets the first rung rather than an instant retry loop.
#[must_use]
pub fn backoff_after(consecutive_failures: i64) -> Duration {
    let rung = consecutive_failures.max(1) - 1;
    let rung = usize::try_from(rung).unwrap_or(usize::MAX);
    let secs = BACKOFF_LADDER_SECS[rung.min(BACKOFF_LADDER_SECS.len() - 1)];
    Duration::from_secs(secs.unsigned_abs())
}

/// Reject an interval below `floor`, the adapter's declared
/// [`SourceDescriptor::min_sync_interval_secs`] (#1187). A source is a remote
/// system with a rate limit; letting a form store `1` is how knobas gets an
/// account blocked.
///
/// The floor is a parameter rather than a constant here because it is the
/// adapter's to declare: Uptime Kuma's is 45 s and TeamCity's 20 s, and this
/// crate never links an adapter.
///
/// # Errors
/// A message naming the floor, which the IPC layer turns into
/// `IpcErrorCode::Invalid`.
///
/// [`SourceDescriptor::min_sync_interval_secs`]: knobas_source::SourceDescriptor::min_sync_interval_secs
pub fn check_interval(secs: u32, floor: u32) -> Result<u32, String> {
    if secs < floor {
        return Err(format!(
            "a sync interval below {floor} seconds would hammer the source"
        ));
    }
    Ok(secs)
}

/// Parse a stored `auth_state`.
///
/// Anything unrecognised reads as [`AuthState::Unknown`] -- a row written by a
/// newer knobas must not stop this one from listing the source. Read through
/// the codec `closed_vocabulary!` generates off `ALL`, so a new variant is
/// readable the moment it is writable.
#[must_use]
fn auth_state_from_db(raw: &str) -> AuthState {
    raw.parse().unwrap_or(AuthState::Unknown)
}

/// How a source authenticates, including "it does not".
///
/// [`AuthKind::None`] exists for the compiled-in mock, which reaches nothing
/// and needs no credential. The IPC surface never produces it -- `NewSource`
/// carries a plain [`AuthMethod`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthKind {
    None,
    Method(AuthMethod),
}

impl AuthKind {
    /// The spelling stored in `source_config.auth_kind`.
    ///
    /// **No wildcard arm**: adding an [`AuthMethod`] variant must stop this
    /// module compiling until the variant has a stored spelling, rather than
    /// silently landing in the column as another one.
    #[must_use]
    pub fn as_db(self) -> &'static str {
        match self {
            AuthKind::None => "none",
            AuthKind::Method(AuthMethod::UserPassword) => "user_password",
            AuthKind::Method(AuthMethod::Pat) => "pat",
            AuthKind::Method(AuthMethod::ApiToken) => "api_token",
            AuthKind::Method(AuthMethod::OAuth) => "oauth",
        }
    }

    #[must_use]
    pub fn from_db(raw: &str) -> AuthKind {
        match raw {
            "user_password" => AuthKind::Method(AuthMethod::UserPassword),
            "pat" => AuthKind::Method(AuthMethod::Pat),
            "api_token" => AuthKind::Method(AuthMethod::ApiToken),
            "oauth" => AuthKind::Method(AuthMethod::OAuth),
            _ => AuthKind::None,
        }
    }

    /// The method a stored secret would be for, or `None` when the source
    /// needs no credential.
    #[must_use]
    pub fn method(self) -> Option<AuthMethod> {
        match self {
            AuthKind::None => None,
            AuthKind::Method(m) => Some(m),
        }
    }
}

/// One configured source, as the scheduler and the sources view see it.
#[derive(Debug, Clone)]
pub struct SourceConfigRow {
    pub id: String,
    pub adapter_kind: String,
    pub display_name: String,
    pub base_url: String,
    pub auth_kind: AuthKind,
    pub config: serde_json::Value,
    pub sync_interval_secs: u32,
    /// The source syncs only when a person presses *Sync now* (ADR-0056):
    /// [`DUE`] never names it, and the interval above is the one it returns
    /// to when set back to a schedule.
    pub sync_by_hand: bool,
    pub enabled: bool,
    pub cursor: Option<String>,
    pub health: CredentialHealth,
    pub backoff_until: Option<DateTime<Utc>>,
}

/// What `add_source` writes. Deliberately holds **no secret**: the keychain
/// item is written first, by the caller, and this row records only what may
/// live in Postgres (§14).
#[derive(Debug, Clone)]
pub struct InsertConfig {
    pub id: String,
    pub adapter_kind: String,
    pub display_name: String,
    pub base_url: String,
    pub auth_kind: AuthKind,
    pub config: serde_json::Value,
    pub sync_interval_secs: u32,
    pub sync_by_hand: bool,
    pub enabled: bool,
}

/// What `update_source` may change. No `id` and no `adapter_kind`: the id is
/// the entity namespace and is immutable (P10).
#[derive(Debug, Clone, Default)]
pub struct PatchConfig {
    pub display_name: Option<String>,
    pub base_url: Option<String>,
    pub config: Option<serde_json::Value>,
    pub sync_interval_secs: Option<u32>,
    pub sync_by_hand: Option<bool>,
    pub enabled: Option<bool>,
}

/// A source the scheduler should run now.
#[derive(Debug, Clone)]
pub struct DueSource {
    pub id: String,
    /// No run has ever finished for it, so this run is the initial sync,
    /// logged as `first_run`.
    pub first_run: bool,
}

/// Every column this module reads, named. Never `select *`: `sync.live_item`
/// and this table are both read into `FromRow` structs elsewhere, and the
/// project rule is that a `tsvector` must never be able to wander into one.
const COLUMNS: &str = "id, kind as adapter_kind, display_name, base_url, auth_kind, config,
                       sync_interval_secs, sync_by_hand, enabled, cursor,
                       auth_state, auth_checked_at, auth_detail, secret_expires_at, backoff_until,
                       tombstone_hold";

/// The raw shape of a `source_config` row, before the enums are parsed.
#[derive(sqlx::FromRow)]
struct RawRow {
    id: String,
    adapter_kind: String,
    display_name: String,
    base_url: String,
    auth_kind: String,
    config: serde_json::Value,
    sync_interval_secs: i32,
    sync_by_hand: bool,
    enabled: bool,
    cursor: Option<String>,
    auth_state: String,
    auth_checked_at: Option<DateTime<Utc>>,
    auth_detail: Option<String>,
    secret_expires_at: Option<DateTime<Utc>>,
    backoff_until: Option<DateTime<Utc>>,
    tombstone_hold: Option<serde_json::Value>,
}

/// A stored `tombstone_hold` (`0108`). A value that no longer reads as one
/// is no hold: it would only ever keep an accept the reader cannot see.
pub(crate) fn hold_from_db(raw: Option<serde_json::Value>) -> Option<TombstoneHold> {
    raw.and_then(|value| serde_json::from_value(value).ok())
}

impl From<RawRow> for SourceConfigRow {
    fn from(raw: RawRow) -> Self {
        SourceConfigRow {
            health: CredentialHealth {
                source_id: raw.id.clone(),
                state: auth_state_from_db(&raw.auth_state),
                checked_at: raw.auth_checked_at,
                detail: raw.auth_detail,
                secret_expires_at: raw.secret_expires_at,
                hold: hold_from_db(raw.tombstone_hold),
            },
            id: raw.id,
            adapter_kind: raw.adapter_kind,
            display_name: raw.display_name,
            base_url: raw.base_url,
            auth_kind: AuthKind::from_db(&raw.auth_kind),
            config: raw.config,
            // The column is `int` and the interval is never negative; a
            // corrupted row clamps rather than panicking a scheduler tick.
            sync_interval_secs: u32::try_from(raw.sync_interval_secs)
                .unwrap_or(knobas_source::DEFAULT_MIN_SYNC_INTERVAL_SECS),
            sync_by_hand: raw.sync_by_hand,
            enabled: raw.enabled,
            cursor: raw.cursor,
            backoff_until: raw.backoff_until,
        }
    }
}

/// Every configured source, id order.
///
/// # Errors
/// [`sqlx::Error`] if the query fails.
pub async fn list(pool: &PgPool) -> Result<Vec<SourceConfigRow>, sqlx::Error> {
    let sql = format!("select {COLUMNS} from knobas.source_config order by id");
    let rows: Vec<RawRow> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .fetch_all(pool)
        .await?;
    Ok(rows.into_iter().map(Into::into).collect())
}

/// One source, or `None`.
///
/// # Errors
/// [`sqlx::Error`] if the query fails.
pub async fn get(pool: &PgPool, id: &str) -> Result<Option<SourceConfigRow>, sqlx::Error> {
    let sql = format!("select {COLUMNS} from knobas.source_config where id = $1");
    let row: Option<RawRow> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_optional(pool)
        .await?;
    Ok(row.map(Into::into))
}

/// Insert a new source and return the row as stored.
///
/// # Errors
/// [`sqlx::Error`] -- a duplicate id surfaces as a unique-violation
/// `Database` error, which the IPC layer maps to `IpcErrorCode::Conflict`.
pub async fn insert(pool: &PgPool, new: &InsertConfig) -> Result<SourceConfigRow, sqlx::Error> {
    let sql = format!(
        "insert into knobas.source_config
             (id, kind, display_name, base_url, auth_kind, config, sync_interval_secs, enabled,
              sync_by_hand)
         values ($1, $2, $3, $4, $5, $6, $7, $8, $9)
         returning {COLUMNS}"
    );
    let row: RawRow = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(&new.id)
        .bind(&new.adapter_kind)
        .bind(&new.display_name)
        .bind(&new.base_url)
        .bind(new.auth_kind.as_db())
        .bind(&new.config)
        .bind(i32::try_from(new.sync_interval_secs).unwrap_or(i32::MAX))
        .bind(new.enabled)
        .bind(new.sync_by_hand)
        .fetch_one(pool)
        .await?;
    Ok(row.into())
}

/// Apply a patch; `None` fields are left as they are.
///
/// One statement rather than a built one: `coalesce($n, column)` says "keep it"
/// for every absent field, so there is no dynamic SQL here at all.
///
/// # Errors
/// [`sqlx::Error`] if the update fails.
pub async fn patch(
    pool: &PgPool,
    id: &str,
    patch: &PatchConfig,
) -> Result<Option<SourceConfigRow>, sqlx::Error> {
    let sql = format!(
        "update knobas.source_config set
             display_name       = coalesce($2, display_name),
             base_url           = coalesce($3, base_url),
             config             = coalesce($4, config),
             sync_interval_secs = coalesce($5, sync_interval_secs),
             enabled            = coalesce($6, enabled),
             sync_by_hand       = coalesce($7, sync_by_hand)
         where id = $1
         returning {COLUMNS}"
    );
    let row: Option<RawRow> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(patch.display_name.as_deref())
        .bind(patch.base_url.as_deref())
        .bind(patch.config.as_ref())
        .bind(
            patch
                .sync_interval_secs
                .map(|s| i32::try_from(s).unwrap_or(i32::MAX)),
        )
        .bind(patch.enabled)
        .bind(patch.sync_by_hand)
        .fetch_optional(pool)
        .await?;
    Ok(row.map(Into::into))
}

/// Whether a stored config names `key` with a value a reader (or an earlier
/// discovery) put there: present, a string, and not blank.
#[must_use]
pub fn config_names(config: &serde_json::Value, key: &str) -> bool {
    config
        .get(key)
        .and_then(serde_json::Value::as_str)
        .is_some_and(|v| !v.trim().is_empty())
}

/// Record values an adapter discovered, **only** under keys the stored config
/// leaves empty (#889).
///
/// One statement, so a reader saving a typed id between the scheduler's read
/// and this write is never overwritten: the `where` in the sub-select is
/// evaluated against the row as it is when the update runs. Returns the row as
/// stored, or `None` for a source that is gone.
///
/// # Errors
/// [`sqlx::Error`] if the update fails.
pub async fn fill_missing(
    pool: &PgPool,
    id: &str,
    found: &std::collections::BTreeMap<String, String>,
) -> Result<Option<SourceConfigRow>, sqlx::Error> {
    let sql = format!(
        "update knobas.source_config set config = config || coalesce(
             (select jsonb_object_agg(e.k, e.v)
                from jsonb_each_text($2::jsonb) as e(k, v)
               where btrim(coalesce(config ->> e.k, '')) = ''),
             '{{}}'::jsonb)
         where id = $1
         returning {COLUMNS}"
    );
    let row: Option<RawRow> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(serde_json::to_value(found).unwrap_or_default())
        .fetch_optional(pool)
        .await?;
    Ok(row.map(Into::into))
}

/// Purge one source's mirror: drop its `sync.item` rows and tombstone the
/// entities they named.
///
/// **One statement, in one place, because three callers apply it and they must
/// not drift.** [`delete`] runs it inside the delete's own transaction, and the
/// scheduler -- or, for its own run, *Load demo data* ([`purge_if_gone`]) --
/// runs it again when a run that was still in flight at delete time finally
/// settles -- that run's late commit writes the mirror back, and worse,
/// its entity upsert sets `deleted_at = excluded.deleted_at`, which un-does the
/// tombstone and puts the purged entities back in `sync.live_item` for ever
/// (#127). A second copy of this CTE is a second thing to keep in step with
/// `knobas.entity`'s tombstone rule.
///
/// Tombstoned, never deleted, for the reason [`delete`] gives: links, notes and
/// activity rows point at these entities and `sync.item.entity_id` cascades.
///
/// **It takes only the rows nobody holds (#632).** A run upserts into a
/// transaction it commits only after its network work (contract §10.6(c)), and
/// `ITEM_UPSERT`'s `on conflict ... do update` row-locks every existing item it
/// rewrites until then -- after `ENTITY_UPSERT` has locked the item's entity.
/// A purge that waited on those rows held `delete_source` for the rest of the
/// run, against #127's "same non-blocking timing", and deadlocked with it when
/// the run went on to rewrite a row the purge had already deleted. So `taken`
/// locks the item *and* its entity, `skip locked`, and the purge acts on those
/// rows only: an item whose entity the run holds is left whole rather than
/// deleted and then waited on at its entity. The entity takes `for no key
/// update`, the lock the tombstone's update needs anyway, so that a link or a
/// note being written against the entity (`for key share`) is not a reason to
/// skip it.
///
/// The rows skipped are the in-flight run's, and the scheduler re-applies this
/// statement when that run settles. That is why one statement can serve every
/// caller with the same locking: after a deleted source's run settles,
/// no run holds its rows -- only a run of a source writes that source's
/// items and locks their entities for update -- so in [`purge_items`]
/// `skip locked` skips nothing -- **except during a recompute**
/// (`delete_source`'s fifth residual). `sync.parent_declaration`'s trigger
/// inserts `sync.item_parent` rows, whose foreign key takes `KEY
/// SHARE` on each `sync.item` it reaches, and `for update` conflicts with
/// that, so either purge skips those items and, with no run in flight, nobody
/// purges them again. Bring-up's recompute commits before `delete_source` is
/// ready; a later `searcher()` recompute after bring-up's write failed, or a
/// second binary with other declarations (ADR-0019), can still overlap one.
/// Waiting for it instead is the wait #632 removed.
///
/// **A run the scheduler did not start purges behind itself.** `run_once`
/// called directly -- *Load demo data* -- is a run the scheduler holds no claim
/// on, so the demo load applies this statement once its run settles, through
/// [`purge_if_gone`] (#636). The same holds there: after the run, nothing
/// but a recompute holds the deleted source's rows.
const PURGE_ITEMS: &str = r#"with taken as (
     select i.entity_id
       from sync.item i
       join knobas.entity e on e.id = i.entity_id
      where i.source_id = $1
        for update of i skip locked
        for no key update of e skip locked
   ),
   gone as (
     delete from sync.item i using taken
      where i.entity_id = taken.entity_id
     returning i.entity_id
   )
   update knobas.entity e
      set deleted_at = coalesce(e.deleted_at, now())
     from gone
    where e.id = gone.entity_id"#;

/// Drop one source's kept counts (#2828, migration `0111`): its
/// `sync.kind_count_paths` and `sync.kind_count` rows.
///
/// **It takes only the rows nobody holds**, as [`PURGE_ITEMS`] does and for
/// the same reason. A run moves the counts in its transaction, which commits
/// only after its network work (contract section 10.6(c)), and row-locks each
/// count it moved until then. A delete that waited on those rows held
/// `delete_source` for the rest of the run and then deadlocked with it: the
/// run's closing cursor update waits on the delete's lock on the source's
/// row (#2828's review). So the tables have no foreign keys to cascade, and
/// this skips what a run holds. What it skips is taken when that run settles
/// ([`purge_items`]); a count it leaves without its paths row is replaced by
/// the next read's first count, which deletes the kind's rows before it
/// stores its own.
const FORGET_COUNTS: &str = r#"with paths as (
     delete from sync.kind_count_paths p
      using (select source_id, kind from sync.kind_count_paths
              where source_id = $1 for update skip locked) t
      where p.source_id = t.source_id and p.kind = t.kind
   )
   delete from sync.kind_count c
    using (select ctid from sync.kind_count
            where source_id = $1 for update skip locked) t
    where c.ctid = t.ctid"#;

/// Drop what is stored of the parents one source's items leave with (#2855,
/// migration `0120`). Only the rows nobody holds, for [`FORGET_COUNTS`]'
/// reason: a run writes them in its transaction, for items it did not write
/// itself too. What it skips is taken when that run settles
/// ([`purge_items`]), unless the source went and its items stayed: then the
/// rows stay with them, and no run reads them.
const FORGET_PARENTS: &str = "delete from sync.item_leaves_with l
    using (select entity_id from sync.item_leaves_with
            where source_id = $1 for update skip locked) t
    where l.entity_id = t.entity_id";

/// Drop what is kept of one source's items that can be read (#3020, migration
/// `0121`), only the rows nobody holds, as [`FORGET_COUNTS`] and for its
/// reason. The paths row a run in flight may have skipped leaves its items
/// to [`purge_items`] too.
const FORGET_READABLE: &str = "with paths as (
     delete from sync.item_readable_paths p
      using (select source_id, kind from sync.item_readable_paths
              where source_id = $1 for update skip locked) t
      where p.source_id = t.source_id and p.kind = t.kind
   )
   delete from sync.item_readable r
    using (select entity_id from sync.item_readable
            where source_id = $1 for update skip locked) t
    where r.entity_id = t.entity_id";

/// Apply [`PURGE_ITEMS`] on its own, outside any transaction of the caller's.
///
/// The scheduler's half of #127: `delete_source` purged already, but the run
/// that was in flight at the time had not committed yet, so the purge has to
/// happen once more after it does.
///
/// # Errors
/// [`sqlx::Error`] if the statement fails.
pub async fn purge_items(pool: &PgPool, id: &str) -> Result<(), sqlx::Error> {
    let mut conn = pool.acquire().await?;
    sqlx::query(PURGE_ITEMS)
        .bind(id)
        .execute(&mut *conn)
        .await?;
    // What a run in flight at the delete still held. The marks after what can
    // be read: a press that takes their lock after this finds nothing to mark.
    forget_derived(&mut conn, id).await?;
    crate::item_read::forget(&mut conn, id).await
}

/// Drop what the engine derived from one source's items in tables with no
/// foreign key: its kept counts (#2828), its items' parents (#2855) and what
/// can be read of them (#3020).
async fn forget_derived(conn: &mut sqlx::PgConnection, id: &str) -> Result<(), sqlx::Error> {
    for forget in [FORGET_COUNTS, FORGET_PARENTS, FORGET_READABLE] {
        sqlx::query(forget).bind(id).execute(&mut *conn).await?;
    }
    Ok(())
}

/// Apply [`PURGE_ITEMS`] if no source holds `id` any more, and say whether it
/// did.
///
/// The purge behind a run nobody else will purge behind: *Load demo data* calls
/// `run_once` directly, so the scheduler has no claim on that run and
/// `forget_source` has nothing to arm (#636). The caller runs this once its
/// run has settled, committed or rolled back, which is when the scheduler
/// re-applies its own purge.
///
/// **A source under the id wins (#154).** If a configuration row exists, the
/// source was never deleted, or was added back since: the user's newest
/// instruction about the id is to keep it, so nothing is purged. The read and
/// the purge are two statements, so an add committing between them is purged
/// behind anyway. That is a residual, recorded on `delete_source`.
///
/// **A failed read purges nothing**, the opposite of the scheduler's guard,
/// which warns and purges as the delete asked. The scheduler asks only after a
/// delete has happened, so a blip there costs at most a purge of a source the
/// user deleted. This runs after *every* demo load, deleted or not, so purging
/// on a blip would take the mirror of a source that exists. The error is the
/// caller's to report, and a deleted source's rows then stay until the next
/// purge -- the re-applied purge's own failure mode.
///
/// # Errors
/// [`sqlx::Error`] if the read or the purge fails.
pub async fn purge_if_gone(pool: &PgPool, id: &str) -> Result<bool, sqlx::Error> {
    if get(pool, id).await?.is_some() {
        return Ok(false);
    }
    purge_items(pool, id).await?;
    Ok(true)
}

/// Delete a source's configuration, optionally purging its synced mirror.
///
/// The entities are **tombstoned, never deleted**: links, notes and activity
/// rows point at them, and `sync.item.entity_id` cascades from
/// `knobas.entity`, so deleting entities would take the mirror with it and
/// strand every reference (interfaces §3, Delete). Returns whether a
/// configuration row was there to remove.
///
/// The source's `knobas.sync_run` history is deliberately **kept**: there is no
/// FK, and deleting a source must not rewrite what happened (interfaces §1).
///
/// **The purge does not wait for a run in flight (#632).** It takes the rows
/// nobody holds and skips the ones a run of this source has rewritten and not
/// yet committed (see [`PURGE_ITEMS`]); rows that run inserts are invisible to
/// it anyway. Both kinds are purged when that run settles -- by the scheduler
/// for a run it started (`Scheduler::forget_source`), by the demo load for its
/// own ([`purge_if_gone`]) -- so until then the mirror can still hold them.
///
/// **The reader's marks on purged items (#3020) go in the same transaction**,
/// unless a press or a run's last step holds them at that moment. Then they go
/// in one of their own right after, which waits for it: milliseconds, never a
/// run's network work. An app that quits or a database that fails in between
/// leaves them, and a source added again under the id in between loses the
/// marks it got by then. Both are residuals.
///
/// # Errors
/// [`sqlx::Error`] if any statement fails; all of them share one transaction,
/// but for those marks, whose failure is logged.
pub async fn delete(pool: &PgPool, id: &str, purge_items: bool) -> Result<bool, sqlx::Error> {
    let mut tx = pool.begin().await?;
    if purge_items {
        sqlx::query(PURGE_ITEMS).bind(id).execute(&mut *tx).await?;
    }
    let removed = sqlx::query("delete from knobas.source_config where id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    // After the source's row, which a run may hold until it commits: held
    // before it, these rows would make that run wait for this delete in turn.
    forget_derived(&mut tx, id).await?;
    let marks_stay = purge_items && !crate::item_read::try_forget(&mut tx, id).await?;
    tx.commit().await?;
    // Waited for once nothing of the source is held: a run's last step waits
    // for the source's row. The source is gone by now, so a failure here is
    // said and not answered.
    if marks_stay {
        let forgotten = async {
            let mut conn = pool.acquire().await?;
            crate::item_read::forget(&mut conn, id).await
        };
        if let Err(error) = forgotten.await {
            tracing::warn!(source_id = id, %error, "the marks of a removed source's items stayed");
        }
    }
    Ok(removed > 0)
}

/// Record a credential verdict, and say whether it *moved*.
///
/// One statement, because the answer depends on the row's value **before** the
/// update and Postgres' `RETURNING` yields the new one. A CTE reading the row
/// alongside the `UPDATE` sees the statement's snapshot -- the pre-update
/// values -- which is exactly the comparison "emit `source:health` on a health
/// change only" (interfaces §2.3) needs.
///
/// `auth_checked_at` moves on **every** call, changed or not: the sources view
/// shows "checked 4 min ago", and freshness is not a change.
const SET_HEALTH: &str = r#"
with old as (
  select auth_state, auth_detail from knobas.source_config where id = $1
),
upd as (
  update knobas.source_config
     set auth_state        = $2,
         auth_detail       = $3,
         auth_checked_at   = now(),
         -- A connection test that learned nothing about expiry must not erase
         -- what an earlier one learned.
         secret_expires_at = coalesce($4, secret_expires_at)
   where id = $1
   returning auth_state, auth_checked_at, auth_detail, secret_expires_at, tombstone_hold
)
select upd.auth_state, upd.auth_checked_at, upd.auth_detail, upd.secret_expires_at,
       upd.tombstone_hold,
       (old.auth_state is distinct from upd.auth_state
        or old.auth_detail is distinct from upd.auth_detail) as changed
  from upd cross join old
"#;

#[derive(sqlx::FromRow)]
struct HealthRow {
    auth_state: String,
    auth_checked_at: Option<DateTime<Utc>>,
    auth_detail: Option<String>,
    secret_expires_at: Option<DateTime<Utc>>,
    tombstone_hold: Option<serde_json::Value>,
    changed: bool,
}

impl HealthRow {
    fn into_health(self, id: &str) -> (CredentialHealth, bool) {
        (
            CredentialHealth {
                source_id: id.to_owned(),
                state: auth_state_from_db(&self.auth_state),
                checked_at: self.auth_checked_at,
                detail: self.auth_detail,
                secret_expires_at: self.secret_expires_at,
                hold: hold_from_db(self.tombstone_hold),
            },
            self.changed,
        )
    }
}

/// Write the verdict; `Ok(None)` means no such source.
///
/// The `bool` is **changed**, and it is the only thing that may fire
/// `source:health`.
///
/// # Errors
/// [`sqlx::Error`] if the statement fails.
pub async fn set_health(
    pool: &PgPool,
    id: &str,
    state: AuthState,
    detail: Option<&str>,
    secret_expires_at: Option<DateTime<Utc>>,
) -> Result<Option<(CredentialHealth, bool)>, sqlx::Error> {
    let row: Option<HealthRow> = sqlx::query_as(SET_HEALTH)
        .bind(id)
        .bind(state.as_str())
        .bind(detail)
        .bind(secret_expires_at)
        .fetch_optional(pool)
        .await?;
    Ok(row.map(|r| r.into_health(id)))
}

/// Drop a stored `unreachable` to `unknown`, and touch no other state.
///
/// A run that ended in an error did not re-witness the far end, so the
/// `unreachable` an earlier run or *Test connection* left is stale, and the
/// sources view would draw it over the run's own outcome for as long as the
/// error repeats (#1477). Nothing the error says vouches for the credential,
/// so the state becomes `unknown` rather than `ok`; and any other state is a
/// verdict an error says nothing about, so it stays.
///
/// The same answer as [`set_health`], so the scheduler reads both one way:
/// `Ok(None)` when there was nothing to clear, and a returned row always
/// `changed`.
///
/// # Errors
/// [`sqlx::Error`] if the statement fails.
pub async fn clear_unreachable(
    pool: &PgPool,
    id: &str,
) -> Result<Option<(CredentialHealth, bool)>, sqlx::Error> {
    let row: Option<HealthRow> = sqlx::query_as(
        "update knobas.source_config
            set auth_state = $2, auth_detail = null, auth_checked_at = now()
          where id = $1 and auth_state = $3
      returning auth_state, auth_checked_at, auth_detail, secret_expires_at, tombstone_hold,
                true as changed",
    )
    .bind(id)
    .bind(AuthState::Unknown.as_str())
    .bind(AuthState::Unreachable.as_str())
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|r| r.into_health(id)))
}

/// One source's health as stored, or `None` for no such source.
///
/// # Errors
/// [`sqlx::Error`] if the query fails.
pub async fn health_of(pool: &PgPool, id: &str) -> Result<Option<CredentialHealth>, sqlx::Error> {
    let row: Option<HealthRow> = sqlx::query_as(
        "select auth_state, auth_checked_at, auth_detail, secret_expires_at, tombstone_hold,
                false as changed
           from knobas.source_config where id = $1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|r| r.into_health(id).0))
}

/// The cheap poll the top strip's sync monograms use (interfaces §2.2).
///
/// # Errors
/// [`sqlx::Error`] if the query fails.
pub async fn health_all(pool: &PgPool) -> Result<Vec<CredentialHealth>, sqlx::Error> {
    #[derive(sqlx::FromRow)]
    struct Row {
        id: String,
        auth_state: String,
        auth_checked_at: Option<DateTime<Utc>>,
        auth_detail: Option<String>,
        secret_expires_at: Option<DateTime<Utc>>,
        tombstone_hold: Option<serde_json::Value>,
    }
    let rows: Vec<Row> = sqlx::query_as(
        "select id, auth_state, auth_checked_at, auth_detail, secret_expires_at, tombstone_hold
           from knobas.source_config order by id",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| CredentialHealth {
            source_id: r.id,
            state: auth_state_from_db(&r.auth_state),
            checked_at: r.auth_checked_at,
            detail: r.auth_detail,
            secret_expires_at: r.secret_expires_at,
            hold: hold_from_db(r.tombstone_hold),
        })
        .collect())
}

/// Accept the source's held run (#2702) for the one run that is about to
/// start. `Scheduler::accept_tombstones` is its caller, which starts that run
/// under the same lock: an accept with no run of its own would wait for
/// whatever run comes next (#3137).
///
/// `shown` is the hold the reader was shown. A walk can put another in its
/// place before they press, so the stored one is accepted only where `shown`
/// [covers](TombstoneHold::covers) it, compared and written under one lock on
/// the row, and as it is stored. Answers the source's health with the accepted
/// hold, or `None` when none such stands (or there is no such source), and
/// then changes nothing.
///
/// # Errors
/// [`sqlx::Error`] if a statement fails.
pub async fn accept_tombstones(
    pool: &PgPool,
    id: &str,
    shown: &TombstoneHold,
) -> Result<Option<CredentialHealth>, sqlx::Error> {
    let shown = TombstoneHold {
        accepted: true,
        ..shown.clone()
    };
    let mut tx = pool.begin().await?;
    let stored: Option<Option<serde_json::Value>> = sqlx::query_scalar(
        "select tombstone_hold from knobas.source_config where id = $1 for no key update",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    if !hold_from_db(stored.flatten()).is_some_and(|stored| shown.covers(&stored)) {
        tx.rollback().await?;
        return Ok(None);
    }
    let row: Option<HealthRow> = sqlx::query_as(
        "update knobas.source_config
            set tombstone_hold = jsonb_set(tombstone_hold, '{accepted}', 'true')
          where id = $1
      returning auth_state, auth_checked_at, auth_detail, secret_expires_at, tombstone_hold,
                true as changed",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(row.map(|r| r.into_health(id).0))
}

/// Take the accept of the source's held run back: the run it was given to
/// ended without committing, so the hold waits for an answer again (#3137).
/// Answers the health where there was an accept, which is a change the caller
/// emits; `None` when there was none.
///
/// # Errors
/// [`sqlx::Error`] if the statement fails.
pub async fn withdraw_accept(
    pool: &PgPool,
    id: &str,
) -> Result<Option<CredentialHealth>, sqlx::Error> {
    let row: Option<HealthRow> = sqlx::query_as(
        "update knobas.source_config
            set tombstone_hold = jsonb_set(tombstone_hold, '{accepted}', 'false')
          where id = $1 and (tombstone_hold->>'accepted')::boolean
      returning auth_state, auth_checked_at, auth_detail, secret_expires_at, tombstone_hold,
                true as changed",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|r| r.into_health(id).0))
}

/// [`withdraw_accept`] for every source, at the scheduler's start: no run is
/// in flight then, so an accept that is stored belongs to a run of a process
/// that is gone (#3137). Answers how many there were.
///
/// # Errors
/// [`sqlx::Error`] if the statement fails.
pub async fn withdraw_every_accept(pool: &PgPool) -> Result<u64, sqlx::Error> {
    let done = sqlx::query(
        "update knobas.source_config
            set tombstone_hold = jsonb_set(tombstone_hold, '{accepted}', 'false')
          where (tombstone_hold->>'accepted')::boolean",
    )
    .execute(pool)
    .await?;
    Ok(done.rows_affected())
}

/// Hold a source off until `until`. Persisted, so a dead source is not
/// hammered again on the next app start (interfaces §1, point 3).
///
/// # Errors
/// [`sqlx::Error`] if the update fails.
pub async fn set_backoff(pool: &PgPool, id: &str, until: DateTime<Utc>) -> Result<(), sqlx::Error> {
    sqlx::query("update knobas.source_config set backoff_until = $2 where id = $1")
        .bind(id)
        .bind(until)
        .execute(pool)
        .await?;
    Ok(())
}

/// Release a source: a successful run, or a re-entered credential.
///
/// # Errors
/// [`sqlx::Error`] if the update fails.
pub async fn clear_backoff(pool: &PgPool, id: &str) -> Result<(), sqlx::Error> {
    sqlx::query("update knobas.source_config set backoff_until = null where id = $1")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

/// Which sources are due right now.
///
/// The whole P7 schedule in one statement:
///
/// * `next = last finished + interval`, or **now** if nothing has finished yet
///   (a never-synced source runs at once -- that is the first-run sync);
/// * clamped up by the persisted `backoff_until`. **`greatest` ignores NULLs**
///   in PostgreSQL (unlike the SQL standard), which is precisely what is wanted
///   here: no backoff means the interval decides, and a backoff on a
///   never-finished source still holds it off;
/// * `enabled = false` and the two states that need a human are excluded
///   outright -- no request, no backoff churn (interfaces §3, "Missing");
/// * a source that syncs **only by hand** (`sync_by_hand`, ADR-0056) is never
///   due: not at first, not after its interval, not for a backoff's retry. A
///   press (*Sync now*, a role page's *Sync now*, *Sync all*, *Backfill*)
///   triggers it directly and does not come through here.
///
/// A run *in flight* must not reset the schedule -- a source with an open run
/// on top of a finished one is not never-synced, or the scheduler would start
/// a second run of something already running and call it a first sync. What
/// actually guarantees that is `max()` ignoring NULLs, so the explicit
/// `finished_at is not null` is **redundant for correctness**: deleting it
/// changes no result, and a mutation test confirms it changes none.
///
/// It is kept for the index rather than the semantics -- it is the predicate
/// of `sync_run_running_idx`'s complement, and it says in the query what the
/// lateral is for. The behaviour itself is pinned by
/// `a_run_still_in_flight_does_not_reset_the_schedule`, which asserts the
/// outcome and not this clause.
///
/// `$1` is the one source to ask about, or null for all of them.
const DUE: &str = r#"
select c.id,
       f.last_finished_at is null as first_run
  from knobas.source_config c
  left join lateral (
      select max(finished_at) as last_finished_at
        from knobas.sync_run
       where source_id = c.id and finished_at is not null
  ) f on true
 where c.enabled
   and not c.sync_by_hand
   and c.auth_state not in ('unauthorized', 'missing_secret')

   and coalesce(
         greatest(
           f.last_finished_at + make_interval(secs => c.sync_interval_secs::double precision),
           c.backoff_until
         ),
         now()
       ) <= now()
   and ($1::text is null or c.id = $1)
 order by c.id
"#;

/// # Errors
/// [`sqlx::Error`] if the query fails.
pub async fn due(pool: &PgPool) -> Result<Vec<DueSource>, sqlx::Error> {
    #[derive(sqlx::FromRow)]
    struct Row {
        id: String,
        first_run: bool,
    }
    let rows: Vec<Row> = sqlx::query_as(DUE)
        .bind(None::<&str>)
        .fetch_all(pool)
        .await?;
    Ok(rows
        .into_iter()
        .map(|r| DueSource {
            id: r.id,
            first_run: r.first_run,
        })
        .collect())
}

/// Whether `source_id` is due right now, by the same statement as [`due`]. A
/// source that does not exist is not.
///
/// # Errors
/// [`sqlx::Error`] if the query fails.
pub async fn is_due(pool: &PgPool, source_id: &str) -> Result<bool, sqlx::Error> {
    let row = sqlx::query(DUE)
        .bind(source_id)
        .fetch_optional(pool)
        .await?;
    Ok(row.is_some())
}

/// Whether `source_id` syncs only when a person presses *Sync now*
/// (`knobas.source_config.sync_by_hand`, ADR-0056). A source that does not
/// exist answers `false`: the trigger after it names the missing source.
///
/// # Errors
/// [`sqlx::Error`] if the read fails.
pub async fn syncs_by_hand(pool: &PgPool, source_id: &str) -> Result<bool, sqlx::Error> {
    let by_hand: Option<bool> =
        sqlx::query_scalar("select sync_by_hand from knobas.source_config where id = $1")
            .bind(source_id)
            .fetch_optional(pool)
            .await?;
    Ok(by_hand.unwrap_or(false))
}
