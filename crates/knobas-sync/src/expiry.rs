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
//! * **After the run** ([`Enforce::sweep`]), over the mirror the run left: a
//!   live item past its keep time is expired. A shorter keep time takes
//!   effect here; a longer one brings nothing back by itself.
//!
//! Expired is a tombstone (`knobas.entity.deleted_at`) with the mark
//! `knobas.entity.expired` (migration `0110`), so the item leaves every
//! reader's view as a tombstoned one does, and the tombstone hold (#2702)
//! does not count it. An item that is linked, or anchors a job's context,
//! never expires. An expired item the source hands again in a state that is
//! kept is written as any item is, and is live again.
//!
//! The first sync's data check ([`ExpiryCheck`]) must resolve the finished
//! instant and the group on the records: a miss turns expiry off for the
//! kind and the health line names the path ([`misses`]).

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{DateTime, Utc};
use knobas_source::expiry::{ExpiryCheck, ExpiryVerdict, Keep, Resting};
use knobas_source::{KindPaths, SyncItem};
use sqlx::{PgConnection, PgPool};

tokio::task_local! {
    /// The instant expiry is judged at, where a test pins it ([`at`]).
    static CLOCK: DateTime<Utc>;
}

/// Run `work` with expiry judged at `now` rather than the wall clock: how a
/// test runs the clock forward with a source whose own clock it pinned.
/// Only runs inside `work`'s own task see it.
pub async fn at<F: std::future::Future>(now: DateTime<Utc>, work: F) -> F::Output {
    CLOCK.scope(now, work).await
}

/// The instant expiry is judged at.
#[must_use]
pub fn now() -> DateTime<Utc> {
    CLOCK.try_with(|now| *now).unwrap_or_else(|_| Utc::now())
}

/// Whether the entity `e` is linked or anchors a job's context: such an
/// item never expires.
macro_rules! exempt {
    () => {
        "(exists (select 1 from knobas.link l
                   where l.deleted_at is null
                     and (l.from_id = e.id or l.to_id = e.id))
          or exists (select 1 from knobas.context c where c.anchor_id = e.id))"
    };
}

/// The keep time an item of an expiring kind rests for.
///
/// The reader's settings are read in later work (the source, a parent, a
/// group); the adapter's suggestion is where each starts.
#[derive(Debug, Clone, Default)]
pub struct Keeps;

impl Keeps {
    /// The keep time for `resting`, an item of `paths.kind`.
    #[must_use]
    pub fn keep(&self, paths: &KindPaths, resting: &Resting) -> Option<Keep> {
        paths.expiry.as_ref()?.suggested(&resting.value)
    }
}

/// The expiring kinds of a run whose expiry is on, and the keep times.
#[derive(Debug, Clone, Default)]
pub struct Enforce {
    kinds: HashMap<String, KindPaths>,
    keeps: Keeps,
    now: DateTime<Utc>,
}

impl Enforce {
    /// What a run of `source_id` enforces: every kind `descriptor` declares
    /// expiring whose data check has not missed.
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
        if expiring.is_empty() {
            return Ok(Self::default());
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
            keeps: Keeps,
            now: now(),
        })
    }

    /// Turn expiry off for each kind a verdict of this run missed, before
    /// the run's own sweep.
    pub fn judged(&mut self, verdicts: &[ExpiryVerdict]) {
        for verdict in verdicts.iter().filter(|v| v.miss.is_some()) {
            self.kinds.remove(&verdict.kind);
        }
    }

    /// Whether this run expires anything at all.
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
            .keep(paths, &resting)
            .is_some_and(|keep| keep.expired(resting.finished, self.now))
    }

    /// On arrival: take out of `batch` each live item past its keep time
    /// that is not exempt, and expire it where the mirror holds it live.
    /// Answers the kinds of the items taken out, which arrived all the same.
    ///
    /// # Errors
    ///
    /// The database's.
    pub async fn arrived(
        &self,
        conn: &mut PgConnection,
        batch: &mut BTreeMap<String, SyncItem>,
    ) -> Result<HashSet<String>, sqlx::Error> {
        if self.is_empty() {
            return Ok(HashSet::new());
        }
        let past: Vec<String> = batch
            .iter()
            .filter(|(_, item)| !item.deleted && self.past(&item.kind, &item.payload))
            .map(|(id, _)| id.clone())
            .collect();
        if past.is_empty() {
            return Ok(HashSet::new());
        }
        let exempt: Vec<String> = sqlx::query_scalar(concat!(
            "select e.id from knobas.entity e where e.id = any($1) and ",
            exempt!()
        ))
        .bind(&past)
        .fetch_all(&mut *conn)
        .await?;
        let gone: Vec<String> = past.into_iter().filter(|id| !exempt.contains(id)).collect();
        let mut kinds = HashSet::new();
        for id in &gone {
            if let Some(item) = batch.remove(id) {
                kinds.insert(item.kind);
            }
        }
        expire(conn, &gone).await?;
        Ok(kinds)
    }

    /// After the run: expire every live item of the source's expiring kinds
    /// that is past its keep time and not exempt. Answers how many.
    ///
    /// # Errors
    ///
    /// The database's.
    pub async fn sweep(
        &self,
        conn: &mut PgConnection,
        source_id: &str,
    ) -> Result<u64, sqlx::Error> {
        if self.is_empty() {
            return Ok(0);
        }
        let kinds: Vec<&str> = self.kinds.keys().map(String::as_str).collect();
        let rows: Vec<(String, String, serde_json::Value)> = sqlx::query_as(concat!(
            "select i.entity_id, i.kind, i.payload
               from sync.item i
               join knobas.entity e on e.id = i.entity_id
              where i.source_id = $1 and i.kind = any($2)
                and e.deleted_at is null and not ",
            exempt!()
        ))
        .bind(source_id)
        .bind(&kinds)
        .fetch_all(&mut *conn)
        .await?;
        let gone: Vec<String> = rows
            .into_iter()
            .filter(|(_, kind, payload)| self.past(kind, payload))
            .map(|(id, _, _)| id)
            .collect();
        expire(conn, &gone).await
    }
}

/// Mark `ids` expired where they are live: a tombstone stamped as the sweep
/// stamps one, with the mark.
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
