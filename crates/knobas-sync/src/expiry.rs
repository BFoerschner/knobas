//! Expiry (ADR-0068, #2751): a kind whose adapter declares that its items
//! expire loses an item that has rested in a state longer than that state
//! is kept for, though the source still has it.
//!
//! knobas enforces it, because an adapter has no view of the mirror. Twice
//! in a run, inside its transaction:
//!
//! * **On arrival** ([`Enforce::arrived`]): an item already past its keep
//!   time is not written, so *do not keep* never writes a finished item. One
//!   the mirror holds live is expired there instead.
//! * **After the run** ([`Enforce::expire_past`]), over the mirror the run left: a
//!   live item past its keep time is expired. A shorter keep time takes
//!   effect here; a longer one brings nothing back by itself.
//!
//! Expired is a tombstone (`knobas.entity.deleted_at`) with the mark
//! `knobas.entity.expired` (migration `0110`), so the item leaves every
//! reader's view as a tombstoned one does, and the tombstone hold (#2702)
//! does not count it. A pass behind the run then deletes its rows
//! ([`crate::expired_rows`], #3138). An item that is linked, or anchors a job's context,
//! never expires. An expired item the source hands again in a state that is
//! kept is written as any item is, and is live again.
//!
//! A kind may also declare that its items **leave with their parent**
//! (#2855): after each run, a live item of such a kind whose parent is
//! expired or tombstoned expires as well, whatever its own state, unless it
//! is itself linked or anchors a job's context. Its parent may have gone in
//! any earlier run. One whose parent key names nothing in the mirror stays
//! (but see below for a parent this run refused),
//! and a parent that comes back live brings no item under it back: those
//! are live again only once the source hands them.
//!
//! A parent taken out on arrival that the mirror never held leaves no
//! tombstone to go by, so **the run remembers the parents it refused**
//! (#3082, [`Enforce::refused`]): an item handed after its parent, or with
//! it, is taken out on arrival as the parent was, and one written earlier in
//! the run, or held from an earlier one, expires after the run. The memory is
//! the run's own and is stored nowhere, so an item handed in a later run than
//! its refused parent stays. A refresh that walks a parent (ADR-0047) has the
//! same memory for the walk's length, and no expiry after it.
//!
//! The first sync's data check ([`ExpiryCheck`]) must resolve the finished
//! instant and the group on the records: a miss turns expiry off for the
//! kind and the health line names the path ([`misses`]).

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{DateTime, Utc};
use knobas_source::expiry::{ExpiryCheck, ExpiryVerdict, Keep, Resting};
use knobas_source::{KindPaths, ParentPath, SyncItem};
use sqlx::{PgConnection, PgPool};

#[cfg(feature = "test-util")]
tokio::task_local! {
    /// The instant expiry is judged at, where a test pins it ([`at`]).
    static CLOCK: DateTime<Utc>;
}

/// Run `work` with expiry judged at `now` rather than the wall clock: how a
/// test runs the clock forward with a source whose own clock it pinned.
/// Only runs inside `work`'s own task see it. Tests only (`test-util`).
#[cfg(feature = "test-util")]
pub async fn at<F: std::future::Future>(now: DateTime<Utc>, work: F) -> F::Output {
    CLOCK.scope(now, work).await
}

/// The instant expiry is judged at: the wall clock, or a test's (`at`).
#[must_use]
pub fn now() -> DateTime<Utc> {
    #[cfg(feature = "test-util")]
    if let Ok(now) = CLOCK.try_with(|now| *now) {
        return now;
    }
    Utc::now()
}

/// Whether the entity whose id is the SQL expression `$id` is linked or
/// anchors a job's context: such an item never expires. Linked means a
/// confirmed link: a proposal nobody confirmed is not one (#2769), and
/// `knobas.confirmed_link` holds only live, confirmed rows.
macro_rules! exempt {
    ($id:literal) => {
        concat!(
            "(exists (select 1 from knobas.confirmed_link l
                       where l.from_id = ",
            $id,
            " or l.to_id = ",
            $id,
            ")
              or exists (select 1 from knobas.context c where c.anchor_id = ",
            $id,
            "))"
        )
    };
}

/// The `knobas.setting` key of a source's keep times (#2752): a settings
/// row keyed by its source, carried in a backup with the `knobas` schema and
/// dropped with the source's items ([`forget`]).
#[must_use]
pub fn setting_key(source_id: &str) -> String {
    format!("expiry.keep.{source_id}")
}

/// A source's keep times as the reader set them, by kind: what its settings
/// row holds. A state with no entry at a level inherits from the next one
/// out, and the adapter's suggestion is the last.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct KeepSettings {
    #[serde(default)]
    pub kinds: BTreeMap<String, KindKeepSettings>,
}

/// One kind's keep times at the three levels.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct KindKeepSettings {
    /// The source's, by resting state.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub source: BTreeMap<String, Keep>,
    /// Each parent's, by the parent's entity id.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub parents: BTreeMap<String, ParentKeepSettings>,
}

/// One parent's keep times, and each of its groups'.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ParentKeepSettings {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub keep: BTreeMap<String, Keep>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub groups: BTreeMap<String, BTreeMap<String, Keep>>,
}

impl KindKeepSettings {
    fn is_empty(&self) -> bool {
        self.source.is_empty() && self.parents.is_empty()
    }
}

impl ParentKeepSettings {
    fn is_empty(&self) -> bool {
        self.keep.is_empty() && self.groups.is_empty()
    }
}

/// Where a keep time is set (ADR-0068): for the source, for one parent, or
/// for one group inside a parent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeepScope {
    Source,
    /// A parent, by its entity id.
    Parent(String),
    /// A group, by its name, inside a parent.
    Group {
        parent: String,
        group: String,
    },
}

impl KeepSettings {
    /// The value set at `scope` for `state` of `kind`, if any.
    #[must_use]
    pub fn at(&self, kind: &str, scope: &KeepScope, state: &str) -> Option<Keep> {
        let kind = self.kinds.get(kind)?;
        match scope {
            KeepScope::Source => kind.source.get(state).copied(),
            KeepScope::Parent(parent) => kind.parents.get(parent)?.keep.get(state).copied(),
            KeepScope::Group { parent, group } => kind
                .parents
                .get(parent)?
                .groups
                .get(group)?
                .get(state)
                .copied(),
        }
    }

    /// Set `state` of `kind` at `scope` to `keep`, or put it back to inherit
    /// with `None`. Empty levels are dropped.
    pub fn set(&mut self, kind: &str, scope: &KeepScope, state: &str, keep: Option<Keep>) {
        let entry = self.kinds.entry(kind.to_owned()).or_default();
        let map = match scope {
            KeepScope::Source => &mut entry.source,
            KeepScope::Parent(parent) => &mut entry.parents.entry(parent.clone()).or_default().keep,
            KeepScope::Group { parent, group } => entry
                .parents
                .entry(parent.clone())
                .or_default()
                .groups
                .entry(group.clone())
                .or_default(),
        };
        match keep {
            Some(keep) => {
                map.insert(state.to_owned(), keep);
            }
            None => {
                map.remove(state);
            }
        }
        for parent in entry.parents.values_mut() {
            parent.groups.retain(|_, states| !states.is_empty());
        }
        entry.parents.retain(|_, parent| !parent.is_empty());
        self.kinds.retain(|_, kind| !kind.is_empty());
    }
}

/// A source's keep times.
///
/// # Errors
///
/// The database's. A row that does not read as keep times reads as none.
pub async fn settings<'c>(
    db: impl sqlx::PgExecutor<'c>,
    source_id: &str,
) -> Result<KeepSettings, sqlx::Error> {
    let value: Option<serde_json::Value> =
        sqlx::query_scalar("select value from knobas.setting where key = $1")
            .bind(setting_key(source_id))
            .fetch_optional(db)
            .await?;
    Ok(value
        .and_then(|value| serde_json::from_value(value).ok())
        .unwrap_or_default())
}

/// Set one keep time of a source (`None`: inherit), and answer the source's
/// keep times after it. The next run applies it.
///
/// # Errors
///
/// The database's.
pub async fn set_keep(
    pool: &PgPool,
    source_id: &str,
    kind: &str,
    scope: &KeepScope,
    state: &str,
    keep: Option<Keep>,
) -> Result<KeepSettings, sqlx::Error> {
    let mut tx = pool.begin().await?;
    // One writer at a time per source's row: the read and the write below
    // are one change.
    lock(&mut tx, source_id).await?;
    let mut kept = settings(&mut *tx, source_id).await?;
    kept.set(kind, scope, state, keep);
    store(&mut tx, source_id, &kept).await?;
    tx.commit().await?;
    Ok(kept)
}

/// Hold the lock on `source_id`'s keep times until the transaction ends.
///
/// The two-key form, in a space of its own: a run's lock is the one-key
/// `hashtext(source id)`, which a key's hash could otherwise collide with
/// and make a person's choice wait out another source's run.
async fn lock(conn: &mut PgConnection, source_id: &str) -> Result<(), sqlx::Error> {
    sqlx::query("select pg_advisory_xact_lock(hashtext('expiry.keep'), hashtext($1))")
        .bind(source_id)
        .execute(conn)
        .await?;
    Ok(())
}

async fn store(
    conn: &mut PgConnection,
    source_id: &str,
    kept: &KeepSettings,
) -> Result<(), sqlx::Error> {
    if kept.kinds.is_empty() {
        sqlx::query("delete from knobas.setting where key = $1")
            .bind(setting_key(source_id))
            .execute(conn)
            .await?;
    } else {
        sqlx::query(
            "insert into knobas.setting (key, value) values ($1, $2)
             on conflict (key) do update set value = excluded.value, updated_at = now()",
        )
        .bind(setting_key(source_id))
        .bind(serde_json::to_value(kept).expect("keep settings serialize"))
        .execute(conn)
        .await?;
    }
    Ok(())
}

/// Drop the keep times of a source removed with its items. Where its items stay,
/// so do these (#3235).
///
/// # Errors
///
/// The database's.
pub async fn forget(pool: &PgPool, source_id: &str) -> Result<(), sqlx::Error> {
    sqlx::query("delete from knobas.setting where key = $1")
        .bind(setting_key(source_id))
        .execute(pool)
        .await?;
    Ok(())
}

/// The keep time an item of an expiring kind rests for: the nearest the
/// reader set, then the adapter's suggestion.
#[derive(Debug, Clone, Default)]
pub struct Keeps {
    source_id: String,
    settings: KeepSettings,
}

/// Where the keep time an item rests for comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "sources.ts")]
pub enum KeepFrom {
    /// The adapter's suggestion: nothing nearer is set.
    Adapter,
    /// The source's, in Settings.
    Source,
    /// The parent's, on the adapter page.
    Parent,
    /// The group's inside its parent.
    Group,
}

impl Keeps {
    /// The keep times of `source_id`, from its settings.
    #[must_use]
    pub fn new(source_id: &str, settings: KeepSettings) -> Self {
        Self {
            source_id: source_id.to_owned(),
            settings,
        }
    }

    /// The keep time for `resting`, an item of `paths.kind` whose record is
    /// `payload`: its group's inside its parent, its parent's, the source's,
    /// then the adapter's suggestion.
    #[must_use]
    pub fn keep(
        &self,
        paths: &KindPaths,
        resting: &Resting,
        payload: &serde_json::Value,
    ) -> Option<Keep> {
        let parent = knobas_core::payload::resolve_parent_key(payload, &paths.parent)
            .map(|key| format!("{}:{key}", self.source_id));
        self.resolve(
            paths,
            &resting.value,
            parent.as_deref(),
            resting.group.as_deref(),
        )
        .map(|(keep, _)| keep)
    }

    /// The keep time of `state` of `paths.kind` for an item under `parent`
    /// in `group`, and where it comes from.
    #[must_use]
    pub fn resolve(
        &self,
        paths: &KindPaths,
        state: &str,
        parent: Option<&str>,
        group: Option<&str>,
    ) -> Option<(Keep, KeepFrom)> {
        let suggested = paths.expiry.as_ref()?.suggested(state)?;
        let kind = paths.kind.as_str();
        let at = |scope: KeepScope| self.settings.at(kind, &scope, state);
        let nearest = parent
            .zip(group)
            .and_then(|(parent, group)| {
                at(KeepScope::Group {
                    parent: parent.to_owned(),
                    group: group.to_owned(),
                })
                .map(|k| (k, KeepFrom::Group))
            })
            .or_else(|| {
                parent.and_then(|parent| {
                    at(KeepScope::Parent(parent.to_owned())).map(|k| (k, KeepFrom::Parent))
                })
            })
            .or_else(|| at(KeepScope::Source).map(|k| (k, KeepFrom::Source)));
        Some(nearest.unwrap_or((suggested, KeepFrom::Adapter)))
    }
}

/// The expiring kinds of a run whose expiry is on, with the keep times,
/// and the kinds whose items leave with their parent.
#[derive(Debug, Clone, Default)]
pub struct Enforce {
    kinds: HashMap<String, KindPaths>,
    /// The kinds that declare `leaves_with_parent` (#2855).
    following: Vec<Following>,
    /// The kinds whose items knobas lets go itself: those that declare that
    /// they expire, whether or not their data check missed, and those
    /// [`Self::following`] names.
    let_go: HashSet<String>,
    /// The ids this run took out on arrival and has not written since, of the
    /// kinds [`Self::following`] names as a parent (#3082): none where no
    /// kind leaves with its parent. By the kind whose keep time had passed,
    /// also for an item taken out with its parent, so that a kind whose
    /// expiry the run turns off takes its refusals along ([`Self::judged`]).
    refused: HashMap<String, HashSet<String>>,
    keeps: Keeps,
    now: DateTime<Utc>,
}

/// A kind whose items leave with their parent.
#[derive(Debug, Clone)]
struct Following {
    kind: String,
    /// Where its items name their parent.
    parent: Vec<ParentPath>,
    /// The same, keyed by source and kind as
    /// [`declared_parent_key!`](knobas_core::declared_parent_key) reads it.
    declared: serde_json::Value,
}

/// Read the parent of each live item of a kind that has not been read since
/// the item last changed, or was read by another declaration, into
/// `sync.item_leaves_with` (migration `0120`). `$1` the declaration, `$2` the
/// source, `$3` the kind. The only read of these items' payloads: each once,
/// and again when it changes. The items to read are picked by id first:
/// picked together with their payloads, 300,000 of 400 bytes spilled the
/// join to disk and took three times as long.
macro_rules! read_parents {
    ($which:literal) => {
        concat!(
            "with by as materialized (select hashtextextended(($1::jsonb)::text, 0) as hash),
                  stale as materialized (
                    select i.entity_id
                      from sync.item i
                     cross join by
                      join knobas.entity e on e.id = i.entity_id and e.deleted_at is null
                      left join sync.item_leaves_with l on l.entity_id = i.entity_id
                     where i.source_id = $2 and i.kind = $3",
            $which,
            "
                       and (l.entity_id is null or l.read_at <> i.changed_at
                            or l.declared <> by.hash))
             insert into sync.item_leaves_with
                    (entity_id, source_id, kind, parent_id, read_at, declared)
             select i.entity_id, i.source_id, i.kind, i.source_id || ':' || ",
            knobas_core::declared_parent_key!("$1"),
            ", i.changed_at, by.hash
               from stale s
               join sync.item i on i.entity_id = s.entity_id
              cross join by
             on conflict (entity_id) do update
                set source_id = excluded.source_id, kind = excluded.kind,
                    parent_id = excluded.parent_id, read_at = excluded.read_at,
                    declared = excluded.declared"
        )
    };
}
const READ_PARENTS: &str = read_parents!("");
/// [`READ_PARENTS`], of the items `$4` alone: what a refresh or a direct write
/// wrote. Read there too, since the parent may be gone before the source's next
/// run, and an expired parent is kept only for the items whose parent is stored
/// (`crate::expired_rows`).
const READ_PARENTS_OF: &str = read_parents!(" and i.entity_id = any($4)");

/// The live items of kind `$3` at source `$2` whose parent in
/// `sync.item_leaves_with` is missing, stale or read by another declaration
/// `$1`: the fallback list when [`READ_PARENTS`] hits an overlong parent key
/// (#3248).
const STALE_PARENTS: &str =
    "with by as materialized (select hashtextextended(($1::jsonb)::text, 0) as hash)
     select i.entity_id
       from sync.item i
      cross join by
       join knobas.entity e on e.id = i.entity_id and e.deleted_at is null
       left join sync.item_leaves_with l on l.entity_id = i.entity_id
      where i.source_id = $2 and i.kind = $3
        and (l.entity_id is null or l.read_at <> i.changed_at
             or l.declared <> by.hash)
      order by i.entity_id";

/// Record no parent for the one item `$4` whose parent key exceeds the
/// `item_leaves_with_parent_idx` index limit (#3248): no parent entity with an
/// id that long can exist in the mirror either, so storing `null` is equivalent
/// and keeps later runs from retrying the same key.
const READ_PARENTS_NONE: &str =
    "with by as materialized (select hashtextextended(($1::jsonb)::text, 0) as hash)
     insert into sync.item_leaves_with
            (entity_id, source_id, kind, parent_id, read_at, declared)
     select i.entity_id, i.source_id, i.kind, null, i.changed_at, by.hash
       from sync.item i
      cross join by
      where i.entity_id = $4 and i.source_id = $2 and i.kind = $3
     on conflict (entity_id) do update
        set source_id = excluded.source_id, kind = excluded.kind,
            parent_id = excluded.parent_id, read_at = excluded.read_at,
            declared = excluded.declared";

/// The live items of kind `$2` at source `$1` whose parent the mirror holds
/// as a tombstone, expired or not, and which are not exempt themselves, from
/// what [`READ_PARENTS`] stored. A parent whose item went with a removed
/// source left only its entity behind: the mirror does not hold it, so it
/// takes nothing along. The items are joined, and the exemption asked, for
/// the few whose parent is gone alone; one that another writer changed since
/// its parent was read waits for the next run, which reads it again.
///
/// **The item is joined by its id alone** (#3082). Its source and kind are the
/// stored row's, read at this very `changed_at`. Asked of the item as well,
/// they have Postgres expect a row or two of a kind it has no statistics of
/// yet, and read through the kind's items again for each one that leaves: at
/// 100,000 of them, five billion rows and 281 s in [`UNDER_REFUSED`].
const ORPHANED: &str = concat!(
    "with gone as materialized (
       select l.entity_id as id, l.parent_id, l.read_at
         from sync.item_leaves_with l
         join knobas.entity p on p.id = l.parent_id and p.deleted_at is not null
         join knobas.entity live on live.id = l.entity_id and live.deleted_at is null
        where l.source_id = $1 and l.kind = $2)
     select gone.id
       from gone
       join sync.item i on i.entity_id = gone.id and i.changed_at = gone.read_at
       join sync.item parent on parent.entity_id = gone.parent_id
      where not ",
    exempt!("gone.id")
);

/// The live items of kind `$2` at source `$1` whose parent is among `$3`, the
/// parents the run refused, and not live in the mirror, and which are not
/// exempt themselves: [`ORPHANED`], for a parent that left no tombstone.
///
/// The item is joined by its id alone, as in [`ORPHANED`].
const UNDER_REFUSED: &str = concat!(
    "with gone as materialized (
       select l.entity_id as id, l.read_at
         from sync.item_leaves_with l
         join unnest($3::text[]) as refused (id) on refused.id = l.parent_id
         join knobas.entity live on live.id = l.entity_id and live.deleted_at is null
        where l.source_id = $1 and l.kind = $2
          and not exists (select 1 from knobas.entity p
                           where p.id = l.parent_id and p.deleted_at is null))
     select gone.id
       from gone
       join sync.item i on i.entity_id = gone.id and i.changed_at = gone.read_at
      where not ",
    exempt!("gone.id")
);

impl Following {
    /// `None` for a kind that does not declare it.
    fn of(source_id: &str, paths: &KindPaths) -> Option<Self> {
        paths.leaves_with_parent.then(|| Self {
            kind: paths.kind.clone(),
            parent: paths.parent.clone(),
            declared: serde_json::json!({
                source_id: { paths.kind.as_str(): { "parent": paths.parent } }
            }),
        })
    }

    async fn read_parents(
        &self,
        conn: &mut PgConnection,
        source_id: &str,
    ) -> Result<(), sqlx::Error> {
        sqlx::query("savepoint read_parents")
            .execute(&mut *conn)
            .await?;
        let outcome = sqlx::query(READ_PARENTS)
            .bind(&self.declared)
            .bind(source_id)
            .bind(&self.kind)
            .execute(&mut *conn)
            .await;
        match outcome {
            Ok(_) => {
                sqlx::query("release savepoint read_parents")
                    .execute(&mut *conn)
                    .await?;
                Ok(())
            }
            Err(error) if crate::not_stored::too_large(&error) => {
                sqlx::query("rollback to savepoint read_parents")
                    .execute(&mut *conn)
                    .await?;
                sqlx::query("release savepoint read_parents")
                    .execute(&mut *conn)
                    .await?;
                let stale: Vec<String> = sqlx::query_scalar(STALE_PARENTS)
                    .bind(&self.declared)
                    .bind(source_id)
                    .bind(&self.kind)
                    .fetch_all(&mut *conn)
                    .await?;
                self.read_parents_guarded(conn, source_id, &stale).await
            }
            Err(error) => Err(error),
        }
    }

    /// [`Self::read_parents`], of the items `ids`.
    async fn read_parents_of(
        &self,
        conn: &mut PgConnection,
        source_id: &str,
        ids: &[String],
    ) -> Result<(), sqlx::Error> {
        self.read_parents_guarded(conn, source_id, ids).await
    }

    /// Write the parents of `ids` into `sync.item_leaves_with`, halving under a
    /// savepoint on PostgreSQL `54000` (overlong parent key for
    /// `item_leaves_with_parent_idx`, #3248) until an offending item stands
    /// alone and storing `null` as its parent.
    async fn read_parents_guarded(
        &self,
        conn: &mut PgConnection,
        source_id: &str,
        ids: &[String],
    ) -> Result<(), sqlx::Error> {
        let mut waiting: Vec<&[String]> = if ids.is_empty() {
            Vec::new()
        } else {
            vec![ids]
        };
        while let Some(chunk) = waiting.pop() {
            sqlx::query("savepoint read_parents")
                .execute(&mut *conn)
                .await?;
            let outcome = sqlx::query(READ_PARENTS_OF)
                .bind(&self.declared)
                .bind(source_id)
                .bind(&self.kind)
                .bind(chunk)
                .execute(&mut *conn)
                .await;
            let refused = match outcome {
                Ok(_) => None,
                Err(error) if crate::not_stored::too_large(&error) => {
                    sqlx::query("rollback to savepoint read_parents")
                        .execute(&mut *conn)
                        .await?;
                    Some(error)
                }
                Err(error) => return Err(error),
            };
            sqlx::query("release savepoint read_parents")
                .execute(&mut *conn)
                .await?;
            let Some(why) = refused else { continue };
            if chunk.len() > 1 {
                let (left, right) = chunk.split_at(chunk.len() / 2);
                waiting.push(right);
                waiting.push(left);
                continue;
            }
            let id = &chunk[0];
            tracing::warn!(
                source_id,
                kind = self.kind,
                id = crate::not_stored::shown(id),
                %why,
                "a parent key is too large to index; storing no parent for this item"
            );
            sqlx::query(READ_PARENTS_NONE)
                .bind(&self.declared)
                .bind(source_id)
                .bind(&self.kind)
                .bind(id)
                .execute(&mut *conn)
                .await?;
        }
        Ok(())
    }

    /// Expire the items of the kind whose parent is gone, and drop what was
    /// stored of them. Answers how many.
    async fn expire_orphaned(
        &self,
        conn: &mut PgConnection,
        source_id: &str,
    ) -> Result<u64, sqlx::Error> {
        let orphaned: Vec<String> = sqlx::query_scalar(ORPHANED)
            .bind(source_id)
            .bind(&self.kind)
            .fetch_all(&mut *conn)
            .await?;
        expire_under(conn, source_id, &orphaned).await
    }

    /// Expire the items of the kind under a parent in `refused`, as
    /// [`Self::expire_orphaned`] does the others. Answers how many.
    async fn expire_under_refused(
        &self,
        conn: &mut PgConnection,
        source_id: &str,
        refused: &[&str],
    ) -> Result<u64, sqlx::Error> {
        let under: Vec<String> = sqlx::query_scalar(UNDER_REFUSED)
            .bind(source_id)
            .bind(&self.kind)
            .bind(refused)
            .fetch_all(&mut *conn)
            .await?;
        expire_under(conn, source_id, &under).await
    }
}

/// Expire `gone`, items that leave with their parent, and drop what was
/// stored of them. Answers how many were live.
async fn expire_under(
    conn: &mut PgConnection,
    source_id: &str,
    gone: &[String],
) -> Result<u64, sqlx::Error> {
    let left = expire_counted(&mut *conn, source_id, gone).await?;
    if left > 0 {
        sqlx::query("delete from sync.item_leaves_with where entity_id = any($1)")
            .bind(gone)
            .execute(&mut *conn)
            .await?;
    }
    Ok(left)
}

impl Enforce {
    /// What a run of `source_id` enforces: every kind `descriptor_paths`
    /// declares expiring whose data check has not missed, and every kind
    /// they declare to leave with its parent.
    ///
    /// # Errors
    ///
    /// The database's.
    pub async fn load(
        conn: &mut PgConnection,
        source_id: &str,
        descriptor_paths: &[KindPaths],
    ) -> Result<Self, sqlx::Error> {
        let expiring: Vec<&KindPaths> = descriptor_paths
            .iter()
            .filter(|paths| paths.expiry.is_some())
            .collect();
        let following = descriptor_paths
            .iter()
            .filter_map(|paths| Following::of(source_id, paths))
            .collect();
        let let_go = descriptor_paths
            .iter()
            .filter(|paths| paths.expiry.is_some() || paths.leaves_with_parent)
            .map(|paths| paths.kind.clone())
            .collect();
        if expiring.is_empty() {
            return Ok(Self {
                following,
                let_go,
                ..Self::default()
            });
        }
        let missed: Vec<String> = sqlx::query_scalar(
            "select kind from sync.expiry_check
              where source_id = $1 and missed_path is not null",
        )
        .bind(source_id)
        .fetch_all(&mut *conn)
        .await?;
        let kinds = expiring
            .into_iter()
            .filter(|paths| !missed.contains(&paths.kind))
            .map(|paths| (paths.kind.clone(), paths.clone()))
            .collect();
        Ok(Self {
            kinds,
            following,
            let_go,
            refused: HashMap::new(),
            keeps: Keeps::new(source_id, settings(&mut *conn, source_id).await?),
            now: now(),
        })
    }

    /// Turn expiry off for each kind a verdict of this run missed, before
    /// the run's own expiry ([`Self::expire_past`]). What the run refused by
    /// the kind's keep times takes nothing more along (Fable's ruling on
    /// #3082).
    pub fn judged(&mut self, verdicts: &[ExpiryVerdict]) {
        for verdict in verdicts.iter().filter(|v| v.miss.is_some()) {
            self.kinds.remove(&verdict.kind);
            self.refused.remove(&verdict.kind);
        }
    }

    /// Whether no kind of this run has keep times.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.kinds.is_empty()
    }

    /// Whether an item of `kind` with `payload` is past its keep time.
    #[must_use]
    pub fn past(&self, kind: &str, payload: &serde_json::Value) -> bool {
        let Some(paths) = self.kinds.get(kind) else {
            return false;
        };
        let Some(expiry) = &paths.expiry else {
            return false;
        };
        let Some(resting) = expiry.resting(&paths.state, payload) else {
            return false;
        };
        self.keeps
            .keep(paths, &resting, payload)
            .is_some_and(|keep| keep.expired(resting.finished, self.now))
    }

    /// On arrival: take out of `batch` each live item past its keep time
    /// that is not exempt, and expire it where the mirror holds it live. An
    /// item that leaves with its parent goes the same way where the run
    /// refused that parent, in this batch or an earlier one (#3082). Answers
    /// the kinds of the items taken out, which arrived all the same, and how
    /// many live copies expired.
    ///
    /// # Errors
    ///
    /// The database's.
    pub async fn arrived(
        &mut self,
        conn: &mut PgConnection,
        batch: &mut BTreeMap<String, SyncItem>,
    ) -> Result<Arrived, sqlx::Error> {
        if self.is_empty() {
            return Ok(Arrived::default());
        }
        let past: Vec<(String, String)> = batch
            .iter()
            .filter(|(_, item)| !item.deleted && self.past(&item.kind, &item.payload))
            .map(|(id, item)| (id.clone(), item.kind.clone()))
            .collect();
        if past.is_empty() && self.refused.values().all(HashSet::is_empty) {
            return Ok(Arrived::default());
        }
        // Every item handed again is judged anew: one refused earlier in the
        // run and written now is a parent like any other again.
        for (id, _) in batch.iter().filter(|(_, item)| !item.deleted) {
            for ids in self.refused.values_mut() {
                ids.remove(id);
            }
        }
        let under = self.under(batch);
        // The exemption is asked once, of everything that would leave if
        // nothing were exempt; what then leaves is a part of that.
        let may_leave: Vec<String> = self
            .leaving(&past, &under, &HashSet::new())
            .into_keys()
            .collect();
        if may_leave.is_empty() {
            return Ok(Arrived::default());
        }
        let rows: Vec<(String, String, bool, bool)> = sqlx::query_as(concat!(
            "select e.id, e.kind, e.deleted_at is null, ",
            exempt!("e.id"),
            " from knobas.entity e where e.id = any($1)"
        ))
        .bind(&may_leave)
        .fetch_all(&mut *conn)
        .await?;
        let mut exempt = HashSet::new();
        let mut live_kinds = HashMap::new();
        for (id, kind, live, is_exempt) in rows {
            if is_exempt {
                exempt.insert(id);
            } else if live {
                live_kinds.insert(id, kind);
            }
        }
        let leaving = self.leaving(&past, &under, &exempt);
        let mut kinds = HashSet::new();
        let mut gone = Vec::with_capacity(leaving.len());
        let mut reclassified = HashMap::new();
        for (id, by) in leaving {
            if let Some(item) = batch.remove(&id) {
                if self.is_a_parent_kind(&item.kind) {
                    self.refused.entry(by).or_default().insert(id.clone());
                }
                if live_kinds.get(&id).is_some_and(|old| old != &item.kind) {
                    reclassified.insert(id.clone(), item.kind.clone());
                }
                kinds.insert(item.kind);
            }
            gone.push(id);
        }
        let expired = expire(conn, &gone).await?;
        Ok(Arrived {
            kinds,
            expired,
            reclassified,
        })
    }

    /// Take out of `batch` each tombstone the adapter hands that says nothing
    /// (#3138). Answers the kinds of what it took out, which arrived all the
    /// same.
    ///
    /// * **Of an item the mirror doesn't hold**, of a kind whose items knobas
    ///   lets go itself. Written, it would be a new tombstone, not marked as
    ///   expired, so it would stay for good. (The tombstone hold doesn't count it
    ///   either way: the item was not live, #3195.)
    /// * **Of an item still marked as expired**, of any kind. The mark says it
    ///   already, and the pass that deletes the item may be at it: between the
    ///   two upserts of this batch it would leave the second without its entity.
    ///
    /// # Errors
    ///
    /// The database's.
    pub async fn drop_tombstones_of_nothing(
        &self,
        conn: &mut PgConnection,
        batch: &mut BTreeMap<String, SyncItem>,
    ) -> Result<HashSet<String>, sqlx::Error> {
        let tombstones: Vec<String> = batch
            .iter()
            .filter(|(_, item)| item.deleted)
            .map(|(id, _)| id.clone())
            .collect();
        if tombstones.is_empty() {
            return Ok(HashSet::new());
        }
        let held: Vec<(String, bool)> =
            sqlx::query_as("select id, expired from knobas.entity where id = any($1)")
                .bind(&tombstones)
                .fetch_all(conn)
                .await?;
        let held: HashMap<String, bool> = held.into_iter().collect();
        let mut kinds = HashSet::new();
        for id in tombstones {
            let says_nothing = match held.get(&id) {
                Some(expired) => *expired,
                None => self.let_go.contains(&batch[&id].kind),
            };
            if says_nothing && let Some(item) = batch.remove(&id) {
                kinds.insert(item.kind);
            }
        }
        Ok(kinds)
    }

    /// What a refresh or a direct write may write of `items`: all but each one
    /// that leaves with its parent where the mirror holds neither of the two
    /// live and the parent isn't handed beside it (#3138).
    ///
    /// Its parent may have expired and been deleted. Written alone, nothing
    /// would ever take the item along. A run brings it, with its parent, for
    /// the source still has it.
    ///
    /// # Errors
    ///
    /// The database's.
    pub async fn drop_orphans(
        &self,
        conn: &mut PgConnection,
        source_id: &str,
        mut items: Vec<SyncItem>,
    ) -> Result<Vec<SyncItem>, sqlx::Error> {
        let parents: HashMap<String, String> = items
            .iter()
            .filter_map(|item| Some((item.entity.to_string(), self.parent(source_id, item)?)))
            .collect();
        if parents.is_empty() {
            return Ok(items);
        }
        let asked: Vec<&String> = parents.keys().chain(parents.values()).collect();
        let live: HashSet<String> = sqlx::query_scalar(
            "select id from knobas.entity where id = any($1) and deleted_at is null",
        )
        .bind(&asked)
        .fetch_all(conn)
        .await?
        .into_iter()
        .collect();
        // Again while one was left out: it may be the parent of another.
        loop {
            let handed: HashSet<String> = items
                .iter()
                .filter(|item| !item.deleted)
                .map(|item| item.entity.to_string())
                .collect();
            let before = items.len();
            items.retain(|item| {
                let id = item.entity.to_string();
                parents.get(&id).is_none_or(|parent| {
                    live.contains(&id) || live.contains(parent) || handed.contains(parent)
                })
            });
            if items.len() == before {
                return Ok(items);
            }
        }
    }

    /// Store the parents of what a refresh or a direct write wrote, `items` by
    /// id and kind ([`READ_PARENTS_OF`]).
    ///
    /// # Errors
    ///
    /// The database's.
    pub async fn read_their_parents(
        &self,
        conn: &mut PgConnection,
        source_id: &str,
        items: &[(String, String)],
    ) -> Result<(), sqlx::Error> {
        for following in &self.following {
            let ids: Vec<String> = items
                .iter()
                .filter(|(_, kind)| *kind == following.kind)
                .map(|(id, _)| id.clone())
                .collect();
            if !ids.is_empty() {
                following
                    .read_parents_of(&mut *conn, source_id, &ids)
                    .await?;
            }
        }
        Ok(())
    }

    /// The entity id of the parent that live `item` leaves with: none for an
    /// item of another kind, or that names none.
    fn parent(&self, source_id: &str, item: &SyncItem) -> Option<String> {
        if item.deleted {
            return None;
        }
        let following = self.following.iter().find(|f| f.kind == item.kind)?;
        let key = knobas_core::payload::resolve_parent_key(&item.payload, &following.parent)?;
        Some(format!("{source_id}:{key}"))
    }

    /// Whether a kind that leaves with its parent names `kind` as one.
    fn is_a_parent_kind(&self, kind: &str) -> bool {
        self.following
            .iter()
            .any(|following| following.parent.iter().any(|parent| parent.kind == kind))
    }

    /// Each live item of `batch` that leaves with its parent, and that
    /// parent's entity id.
    fn under(&self, batch: &BTreeMap<String, SyncItem>) -> Vec<(String, String)> {
        batch
            .iter()
            .filter_map(|(id, item)| Some((id.clone(), self.parent(&self.keeps.source_id, item)?)))
            .collect()
    }

    /// The kind by whose keep time the run refused `id`, if it did.
    fn refused_by(&self, id: &str) -> Option<&String> {
        self.refused
            .iter()
            .find_map(|(kind, ids)| ids.contains(id).then_some(kind))
    }

    /// What leaves a batch, by id, each with the kind whose keep time had
    /// passed: the `past` (an id and its kind), and of the items `under` a
    /// parent ([`Self::under`]) each whose parent leaves too or was refused
    /// before. None that is `exempt`, nor what only such an item would have
    /// taken along.
    fn leaving(
        &self,
        past: &[(String, String)],
        under: &[(String, String)],
        exempt: &HashSet<String>,
    ) -> HashMap<String, String> {
        let mut gone: HashMap<String, String> = past
            .iter()
            .filter(|(id, _)| !exempt.contains(id))
            .cloned()
            .collect();
        // Again while something joined: an item may stand under one that
        // leaves with its own parent.
        loop {
            let before = gone.len();
            for (id, parent) in under {
                if exempt.contains(id) || gone.contains_key(id) {
                    continue;
                }
                if let Some(by) = gone
                    .get(parent)
                    .or_else(|| self.refused_by(parent))
                    .cloned()
                {
                    gone.insert(id.clone(), by);
                }
            }
            if gone.len() == before {
                return gone;
            }
        }
    }

    /// After the run: expire every live item of the source's expiring kinds
    /// that is past its keep time, then every one that leaves with a parent
    /// that is gone or that the run refused, none of them exempt. Answers how
    /// many.
    ///
    /// # Errors
    ///
    /// The database's.
    pub async fn expire_past(
        &self,
        conn: &mut PgConnection,
        source_id: &str,
    ) -> Result<u64, sqlx::Error> {
        let past = self.rested_out(&mut *conn, source_id).await?;
        let mut expired = expire_counted(&mut *conn, source_id, &past).await?;
        for kind in &self.following {
            kind.read_parents(&mut *conn, source_id).await?;
        }
        if !self.refused.is_empty() {
            let refused: Vec<&str> = self
                .refused
                .values()
                .flatten()
                .map(String::as_str)
                .collect();
            for kind in &self.following {
                expired += kind
                    .expire_under_refused(&mut *conn, source_id, &refused)
                    .await?;
            }
        }
        // Again while something left: an item that left may be the parent
        // of another that leaves with it.
        loop {
            let mut left = 0;
            for kind in &self.following {
                left += kind.expire_orphaned(&mut *conn, source_id).await?;
            }
            if left == 0 {
                break;
            }
            expired += left;
        }
        if expired > 0 {
            crate::source_changed::stamp(&mut *conn, source_id).await?;
        }
        Ok(expired)
    }

    /// Expire live items that leave with a parent that is now tombstoned (for
    /// example by [`crate::brought_in::ask_again`] after the hold check).
    /// Answers how many.
    ///
    /// # Errors
    ///
    /// The database's.
    pub async fn expire_following(
        &self,
        conn: &mut PgConnection,
        source_id: &str,
    ) -> Result<u64, sqlx::Error> {
        if self.following.is_empty() {
            return Ok(0);
        }
        let mut expired = 0;
        loop {
            let mut left = 0;
            for kind in &self.following {
                left += kind.expire_orphaned(&mut *conn, source_id).await?;
            }
            if left == 0 {
                break;
            }
            expired += left;
        }
        if expired > 0 {
            crate::source_changed::stamp(&mut *conn, source_id).await?;
        }
        Ok(expired)
    }

    /// The live items of the source's expiring kinds that are past their
    /// keep time and not exempt.
    async fn rested_out(
        &self,
        conn: &mut PgConnection,
        source_id: &str,
    ) -> Result<Vec<String>, sqlx::Error> {
        if self.is_empty() {
            return Ok(Vec::new());
        }
        let kinds: Vec<&str> = self.kinds.keys().map(String::as_str).collect();
        let rows: Vec<(String, String, serde_json::Value)> = sqlx::query_as(concat!(
            "select i.entity_id, i.kind, i.payload
               from sync.item i
               join knobas.entity e on e.id = i.entity_id
              where i.source_id = $1 and i.kind = any($2)
                and e.deleted_at is null and not ",
            exempt!("e.id")
        ))
        .bind(source_id)
        .bind(&kinds)
        .fetch_all(&mut *conn)
        .await?;
        Ok(rows
            .into_iter()
            .filter(|(_, kind, payload)| self.past(kind, payload))
            .map(|(id, _, _)| id)
            .collect())
    }
}

/// Expire `gone` after a run, the kinds' counts moved with them (#2828).
/// Answers how many were live.
async fn expire_counted(
    conn: &mut PgConnection,
    source_id: &str,
    gone: &[String],
) -> Result<u64, sqlx::Error> {
    if gone.is_empty() {
        return Ok(0);
    }
    let shares = crate::kind_count::Shares::before(&mut *conn, source_id, gone).await?;
    let expired = expire(&mut *conn, gone).await?;
    shares.settle(&mut *conn, source_id, gone).await?;
    Ok(expired)
}

/// What [`Enforce::arrived`] took out of a batch.
#[derive(Debug, Default)]
pub struct Arrived {
    /// The kinds of the items taken out, which arrived all the same.
    pub kinds: HashSet<String>,
    /// How many live mirror copies of them expired.
    pub expired: u64,
    /// Live items that arrived under a different kind than the mirror held them
    /// in and expired on arrival (`entity_id -> incoming_kind`, #3198): counted
    /// as removals under their prior live kind by the tombstone hold.
    pub reclassified: HashMap<String, String>,
}

/// Drop the keep times of every parent of `source_id` that is no longer a
/// live item (#2753): a parent that no longer exists takes its settings
/// with it. Run at the end of each run, in its transaction.
///
/// The row's lock is taken only when a parent is gone, and is then held to
/// the run's commit: a person's choice made meanwhile waits for it. Every
/// other run reads the row and takes nothing.
///
/// # Errors
///
/// The database's.
pub async fn forget_gone_parents(
    conn: &mut PgConnection,
    source_id: &str,
) -> Result<(), sqlx::Error> {
    let unlocked = settings(&mut *conn, source_id).await?;
    if gone_parents(&mut *conn, &unlocked).await?.is_empty() {
        return Ok(());
    }
    lock(conn, source_id).await?;
    // Read again under the lock: a choice may have landed since.
    let mut kept = settings(&mut *conn, source_id).await?;
    let gone = gone_parents(&mut *conn, &kept).await?;
    if gone.is_empty() {
        return Ok(());
    }
    for kind in kept.kinds.values_mut() {
        kind.parents.retain(|parent, _| !gone.contains(parent));
    }
    kept.kinds.retain(|_, kind| !kind.is_empty());
    store(conn, source_id, &kept).await
}

/// The parents `kept` holds settings for that are no longer live items.
async fn gone_parents(
    conn: &mut PgConnection,
    kept: &KeepSettings,
) -> Result<HashSet<String>, sqlx::Error> {
    let parents: Vec<String> = kept
        .kinds
        .values()
        .flat_map(|kind| kind.parents.keys().cloned())
        .collect();
    if parents.is_empty() {
        return Ok(HashSet::new());
    }
    let live: Vec<String> = sqlx::query_scalar(
        "select id from knobas.entity where id = any($1) and deleted_at is null",
    )
    .bind(&parents)
    .fetch_all(conn)
    .await?;
    Ok(parents
        .into_iter()
        .filter(|parent| !live.contains(parent))
        .collect())
}

/// Mark `ids` expired where they are live: a tombstone stamped as a run's
/// tombstones are, with the mark.
async fn expire(conn: &mut PgConnection, ids: &[String]) -> Result<u64, sqlx::Error> {
    if ids.is_empty() {
        return Ok(0);
    }
    Ok(sqlx::query(
        "update knobas.entity set deleted_at = now(), expired = true
          where id = any($1) and deleted_at is null",
    )
    .bind(ids)
    .execute(conn)
    .await?
    .rows_affected())
}

/// A run's data check of its expiring kinds, `check`, or `None` when none
/// is left to judge: every one of them already passed.
///
/// # Errors
///
/// The database's.
pub async fn wanted(
    conn: &mut PgConnection,
    source_id: &str,
    check: ExpiryCheck,
) -> Result<Option<ExpiryCheck>, sqlx::Error> {
    if check.is_empty() {
        return Ok(None);
    }
    let passed: Vec<String> = sqlx::query_scalar(
        "select kind from sync.expiry_check where source_id = $1 and missed_path is null",
    )
    .bind(source_id)
    .fetch_all(&mut *conn)
    .await?;
    let unjudged = check.kinds().any(|kind| !passed.iter().any(|p| p == kind));
    Ok(unjudged.then_some(check))
}

/// Keep a run's verdicts: a miss is kept, a complete pass is kept, and a
/// pass on a kind that missed before clears the miss. Writes nothing for a
/// source with no configuration row.
///
/// # Errors
///
/// The database's.
pub async fn record(
    conn: &mut PgConnection,
    source_id: &str,
    verdicts: &[ExpiryVerdict],
) -> Result<(), sqlx::Error> {
    for verdict in verdicts {
        let (field, path) = match &verdict.miss {
            Some(miss) => (Some(&miss.field), Some(&miss.path)),
            None if verdict.complete => (None, None),
            None => continue,
        };
        sqlx::query(
            "insert into sync.expiry_check (source_id, kind, missed_field, missed_path)
             select $1, $2, $3, $4
              where exists (select 1 from knobas.source_config where id = $1)
             on conflict (source_id, kind) do update
                set missed_field = excluded.missed_field,
                    missed_path = excluded.missed_path,
                    checked_at = now()",
        )
        .bind(source_id)
        .bind(&verdict.kind)
        .bind(field)
        .bind(path)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// The role word an expiring kind's miss is listed under among a source's
/// role misses (`SourceSummary.role_misses`): no role is called so, since a
/// built-in role is a word of the list and a custom one has a colon.
pub const MISS_ROLE: &str = "expiry";

/// One expiring kind whose declared path missed: what the health line says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Miss {
    pub kind: String,
    pub field: String,
    pub path: String,
}

/// Every standing miss, by source.
///
/// # Errors
///
/// The database's.
pub async fn misses(pool: &PgPool) -> Result<HashMap<String, Vec<Miss>>, sqlx::Error> {
    let rows: Vec<(String, String, String, String)> = sqlx::query_as(
        "select source_id, kind, missed_field, missed_path
           from sync.expiry_check
          where missed_path is not null
          order by source_id, kind",
    )
    .fetch_all(pool)
    .await?;
    let mut out: HashMap<String, Vec<Miss>> = HashMap::new();
    for (source_id, kind, field, path) in rows {
        out.entry(source_id)
            .or_default()
            .push(Miss { kind, field, path });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The items under as many parents, and few enough to seed in a moment.
    const ITEMS: i32 = 3_000;

    /// The most rows one node of `plan` handles over all its loops: what it
    /// hands on and what it reads and throws away.
    fn most_handled(plan: &serde_json::Value) -> f64 {
        let of = |name: &str| plan[name].as_f64().unwrap_or_default();
        let here = of("Actual Loops")
            * (of("Actual Rows")
                + of("Rows Removed by Filter")
                + of("Rows Removed by Join Filter"));
        plan["Plans"]
            .as_array()
            .map_or(&[][..], Vec::as_slice)
            .iter()
            .map(most_handled)
            .fold(here, f64::max)
    }

    /// As a run leaves them before it commits, so with no statistics of any
    /// table: [`ITEMS`] live slips of source `s`, each under a run of its
    /// own, whose parents are read. The runs are tombstones where
    /// `with_runs`, and not held at all otherwise.
    async fn slips(tx: &mut PgConnection, with_runs: bool) {
        sqlx::query(
            "insert into knobas.source_config (id, kind, display_name, base_url, auth_kind)
             values ('s', 'runs', 'Runs', '', 'Pat')",
        )
        .execute(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "insert into knobas.entity (id, kind, title, deleted_at)
             select 's:slip' || g, 'slip', '', null::timestamptz from generate_series(1, $1) g
             union all
             select 's:run' || g, 'run', '', '2026-12-01T12:00:00Z' from generate_series(1, $1) g where $2",
        )
        .bind(ITEMS)
        .bind(with_runs)
        .execute(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "insert into sync.item (entity_id, source_id, kind, title, body_text, payload)
             select id, 's', kind, '', '', '{}' from knobas.entity where starts_with(id, 's:')",
        )
        .execute(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "insert into sync.item_leaves_with
                    (entity_id, source_id, kind, parent_id, read_at, declared)
             select entity_id, 's', kind, replace(entity_id, 'slip', 'run'), changed_at, 0
               from sync.item where kind = 'slip'",
        )
        .execute(&mut *tx)
        .await
        .unwrap();
    }

    /// Hold `plan`, of a statement that finds every slip, to a few rows for
    /// each: reading through the slips again for every one is millions here.
    fn assert_reads_no_slip_per_slip(plan: &serde_json::Value) {
        let plan = &plan[0]["Plan"];
        assert_eq!(
            plan["Actual Rows"].as_f64(),
            Some(f64::from(ITEMS)),
            "every slip is found: {plan}"
        );
        let handled = most_handled(plan);
        assert!(
            handled <= 10.0 * f64::from(ITEMS),
            "a node handles {handled} rows for {ITEMS} slips: {plan}"
        );
    }

    /// **The plan is the assertion** (#3082): the statement after a run that
    /// refused parents reads each item once, though Postgres knows nothing
    /// yet of the kind's size.
    #[tokio::test]
    async fn the_items_under_refused_parents_are_each_read_once() {
        let pool = knobas_db::test_util::scratch_database("expiry_refused_plan")
            .await
            .pool(1)
            .await
            .unwrap();
        let mut tx = pool.begin().await.unwrap();
        slips(&mut tx, false).await;
        let refused: Vec<String> = (1..=ITEMS).map(|n| format!("s:run{n}")).collect();
        let plan: serde_json::Value = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "explain (analyze, format json) {UNDER_REFUSED}"
        )))
        .bind("s")
        .bind("slip")
        .bind(&refused)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_reads_no_slip_per_slip(&plan);
    }

    /// The same of the items whose parent is a tombstone, where Postgres has
    /// learnt how many parents were read and not yet how many items the kind
    /// has: the tables are analyzed one by one, each once it grew enough.
    #[tokio::test]
    async fn the_items_of_parents_that_are_gone_are_each_read_once() {
        let pool = knobas_db::test_util::scratch_database("expiry_orphaned_plan")
            .await
            .pool(1)
            .await
            .unwrap();
        let mut tx = pool.begin().await.unwrap();
        slips(&mut tx, true).await;
        sqlx::query("analyze sync.item_leaves_with, knobas.entity")
            .execute(&mut *tx)
            .await
            .unwrap();
        let plan: serde_json::Value = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "explain (analyze, format json) {ORPHANED}"
        )))
        .bind("s")
        .bind("slip")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_reads_no_slip_per_slip(&plan);
    }
}
