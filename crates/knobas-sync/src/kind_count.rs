//! A kind's counts, kept where the mirror changes (#2828, migration `0111`).
//!
//! How many live items of a kind hold each combination of values at its
//! state candidates and its parent's key paths: what the nav's counts
//! (#2741) and the rail drawn from the mirror (#2826) resolve to tones and
//! parents. Before #2828 both read every live payload of the kind each time
//! they were asked (1.8 to 2.3 s for a kind of 500,000 items); now they read
//! the rows here.
//!
//! - **A read** ([`read`]) counts a kind of a source first where it was
//!   never counted, or counted under other paths, then answers its rows.
//! - **Every batch of items** a run or a refresh writes moves the rows by
//!   what its items held before ([`Shares::before`]) and after
//!   ([`Shares::settle`]), in the writer's transaction; so does an item
//!   that expires after a run, and a refresh's tombstone.
//! - **A run whose sweep tombstoned** items nobody handed counts its
//!   source's counted kinds again ([`recount_in`]): it walked the source
//!   whole, so the count costs what it read anyway.
//!
//! Values are stored, never tones: the reader's tone for a word is applied
//! when the rows are read. Each element of a row's `vals` is `null` where
//! the item holds nothing at that path and `[value]` where it does, so a
//! JSON `null` held at a path stays apart from no value at all, as the
//! statement's columns kept them.

use std::collections::BTreeMap;

use knobas_source::KindPaths;
use sqlx::{PgConnection, PgPool, Row as _};

/// The paths a kind's count is grouped by, in order: each state candidate's
/// path, then for each key path of each parent candidate with a non-empty
/// `at`, the key where `at` leads to an object and where it leads to an
/// array (its last element, the direct parent). A kind that declares no
/// paths is counted by none: one row of all its live items.
#[must_use]
pub fn paths_of(paths: Option<&KindPaths>) -> Vec<Vec<String>> {
    let Some(paths) = paths else {
        return Vec::new();
    };
    let state = paths.state.iter().map(|c| c.at.segments().to_vec());
    let parents = paths
        .parent
        .iter()
        .filter(|parent| !parent.at.segments().is_empty())
        .flat_map(|parent| {
            parent.key.iter().flat_map(|key| {
                let at = parent.at.segments();
                let object = [at, key.segments()].concat();
                let array = [at, &["-1".to_owned()], key.segments()].concat();
                [object, array]
            })
        });
    state.chain(parents).collect()
}

/// One stored row: the values at the kind's paths ([`paths_of`]'s order),
/// `None` where the items hold nothing there, and how many live items hold
/// exactly those.
#[derive(Debug, Clone, PartialEq)]
pub struct Counted {
    /// One per path.
    pub vals: Vec<Option<serde_json::Value>>,
    /// How many live items.
    pub items: u64,
}

/// What a [`Counted`] row's items draw (#2830): their state chip's tone and
/// the key of the parent they name.
#[derive(Debug, Clone, PartialEq)]
pub struct Resolved {
    /// [`resolve_state`](knobas_core::payload::resolve_state)'s tone.
    pub tone: Option<knobas_source::Tone>,
    /// [`resolve_parent_key`](knobas_core::payload::resolve_parent_key)'s key.
    pub parent_key: Option<String>,
}

impl Counted {
    /// The tone and parent key of this row's items, read from the record
    /// its values stand for by the rules the records are read by. `paths`
    /// is the kind's declaration this row was counted by ([`paths_of`]),
    /// the reader's tones merged in: the rail and the nav both resolve
    /// through here.
    #[must_use]
    pub fn resolve(&self, paths: Option<&KindPaths>) -> Resolved {
        let Some(paths) = paths else {
            return Resolved {
                tone: None,
                parent_key: None,
            };
        };
        let mut record = serde_json::Value::Object(serde_json::Map::new());
        for (at, value) in paths_of(Some(paths)).iter().zip(&self.vals) {
            if let Some(value) = value {
                put(&mut record, at, value.clone());
            }
        }
        Resolved {
            tone: knobas_core::payload::resolve_state(&record, &paths.state)
                .and_then(|chip| chip.tone),
            parent_key: knobas_core::payload::resolve_parent_key(&record, &paths.parent),
        }
    }
}

/// `value` written into `record` at `segments`, what is on the way made
/// where missing. A `-1` segment where nothing is yet makes a chain of one
/// and goes into it, as the counting statement's `#>` reads `-1` of an
/// array as its last element; of an object, `-1` is a key, as there.
fn put(record: &mut serde_json::Value, segments: &[String], value: serde_json::Value) {
    let Some((first, rest)) = segments.split_first() else {
        *record = value;
        return;
    };
    if record.is_null() {
        *record = if first == "-1" {
            serde_json::Value::Array(Vec::new())
        } else {
            serde_json::Value::Object(serde_json::Map::new())
        };
    }
    let next = match record {
        serde_json::Value::Object(map) => {
            map.entry(first.clone()).or_insert(serde_json::Value::Null)
        }
        serde_json::Value::Array(chain) if first == "-1" => {
            if chain.is_empty() {
                chain.push(serde_json::Value::Null);
            }
            let last = chain.len() - 1;
            &mut chain[last]
        }
        _ => return,
    };
    put(next, rest, value);
}

/// The statement that counts a kind's live items of the sources `$2` by the
/// values at `candidates` paths (`$3`, `$4`, ...), one row per combination
/// of values; with `by_ids`, only the items whose entity is among the last
/// parameter. The mirror is read by kind and source
/// (`item_ticket_brief_idx`), never by payload, and each item's tombstone is
/// probed by its key: joined as `sync.live_item` joins it, an analyzed
/// mirror hashed every entity of every kind (the nav's statement, #2741).
fn statement(candidates: usize, by_ids: bool) -> String {
    use std::fmt::Write as _;
    let mut columns = String::new();
    for n in 0..candidates {
        let _ = write!(columns, "i.payload #> ${}::text[], ", n + 3);
    }
    let ids = if by_ids {
        format!(" and i.entity_id = any(${}::text[])", candidates + 3)
    } else {
        String::new()
    };
    let grouped = if candidates == 0 {
        String::new()
    } else {
        let groups = (1..=candidates)
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        format!(" group by {groups}")
    };
    format!(
        "select {columns}count(*) from sync.item i \
          where i.kind = $1 and i.source_id = any($2){ids} \
            and (select e.deleted_at is null from knobas.entity e where e.id = i.entity_id)\
         {grouped}"
    )
}

/// Count `kind` of `source_id` by `paths`, from the mirror as `conn` sees
/// it; only `ids` where given.
async fn count(
    conn: &mut PgConnection,
    source_id: &str,
    kind: &str,
    paths: &[Vec<String>],
    ids: Option<&[String]>,
) -> Result<Vec<Counted>, sqlx::Error> {
    let sql = statement(paths.len(), ids.is_some());
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(kind)
        .bind([source_id]);
    for path in paths {
        query = query.bind(path);
    }
    if let Some(ids) = ids {
        query = query.bind(ids);
    }
    let rows = query.fetch_all(&mut *conn).await?;
    let mut counted = Vec::with_capacity(rows.len());
    for row in rows {
        let mut vals = Vec::with_capacity(paths.len());
        for n in 0..paths.len() {
            vals.push(row.try_get::<Option<serde_json::Value>, _>(n)?);
        }
        let items: i64 = row.try_get(paths.len())?;
        counted.push(Counted {
            vals,
            items: u64::try_from(items).unwrap_or_default(),
        });
    }
    Ok(counted)
}

/// The stored form of a row's values ([`stored`]) read by a statement whose
/// item is `i` and whose paths are bound from `$3` on, `candidates` of them.
pub(crate) fn held(candidates: usize) -> String {
    let each = (0..candidates)
        .map(|n| {
            let at = format!("i.payload #> ${}::text[]", n + 3);
            format!("case when {at} is null then null else jsonb_build_array({at}) end")
        })
        .collect::<Vec<_>>()
        .join(", ");
    format!("jsonb_build_array({each})")
}

/// The hash that stands for a row's stored values `vals` (an SQL
/// expression): equal values hash alike, however a number in them is written.
pub(crate) fn hash_of(vals: &str) -> String {
    format!("jsonb_hash_extended({vals}, 0::bigint)")
}

/// A row's values as stored: `null` for none, `[value]` for a value.
pub(crate) fn stored(vals: &[Option<serde_json::Value>]) -> serde_json::Value {
    serde_json::Value::Array(
        vals.iter()
            .map(|val| match val {
                Some(val) => serde_json::Value::Array(vec![val.clone()]),
                None => serde_json::Value::Null,
            })
            .collect(),
    )
}

/// [`stored`] read back; `None` for a row no writer here wrote.
fn unstored(vals: serde_json::Value) -> Option<Vec<Option<serde_json::Value>>> {
    let serde_json::Value::Array(vals) = vals else {
        return None;
    };
    vals.into_iter()
        .map(|val| match val {
            serde_json::Value::Null => Some(None),
            serde_json::Value::Array(mut one) if one.len() == 1 => Some(one.pop()),
            _ => None,
        })
        .collect()
}

/// Hold the counts of `source_id` until the transaction ends: a read's
/// first count, a run's recount and a batch's move take turns. The two-key
/// form, in a space of its own, never the run's lock. A run holds this one
/// from its first batch to its commit, so a read only tries it
/// ([`try_lock`], [`read`]).
pub(crate) async fn lock(conn: &mut PgConnection, source_id: &str) -> Result<(), sqlx::Error> {
    sqlx::query("select pg_advisory_xact_lock(hashtext('sync.kind_count'), hashtext($1))")
        .bind(source_id)
        .execute(conn)
        .await?;
    Ok(())
}

/// [`lock`] if no one holds it, and whether it was taken.
pub(crate) async fn try_lock(
    conn: &mut PgConnection,
    source_id: &str,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "select pg_try_advisory_xact_lock(hashtext('sync.kind_count'), hashtext($1))",
    )
    .bind(source_id)
    .fetch_one(conn)
    .await
}

/// Whether no run of `source_id` is counting ahead ([`count_ahead`]); if
/// none is, none starts until the transaction ends.
async fn try_ahead(conn: &mut PgConnection, source_id: &str) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "select pg_try_advisory_xact_lock_shared(hashtext('sync.kind_count.ahead'), hashtext($1))",
    )
    .bind(source_id)
    .fetch_one(conn)
    .await
}

/// Wait until no run of `source_id` is counting ahead: as long as one
/// count of its kinds, never a run's network work.
async fn wait_ahead(conn: &mut PgConnection, source_id: &str) -> Result<(), sqlx::Error> {
    sqlx::query(
        "select pg_advisory_xact_lock_shared(hashtext('sync.kind_count.ahead'), hashtext($1))",
    )
    .bind(source_id)
    .execute(conn)
    .await?;
    Ok(())
}

/// The kinds a reader asks the counts of, each with its [`paths_of`]: each
/// kind a page `draws` (the rail, #2826), under the first paths declared
/// for it or none, then each kind whose state the nav counts (#2741) or whose
/// items can be read (#3020).
/// Once each, in that order.
#[must_use]
pub fn wanted(
    roles: &[knobas_source::role::RoleClaim],
    payload_paths: &[KindPaths],
) -> Vec<(String, Vec<Vec<String>>)> {
    let drawn = roles
        .iter()
        .filter_map(|claim| claim.page.as_ref())
        .flat_map(|page| page.draws.iter())
        .map(|kind| {
            let paths = payload_paths.iter().find(|paths| &paths.kind == kind);
            (kind.clone(), paths_of(paths))
        });
    let counted = payload_paths
        .iter()
        .filter(|paths| !(paths.nav_counts.is_empty() && paths.unread.is_empty()))
        .filter(|paths| !paths.state.is_empty())
        .map(|paths| (paths.kind.clone(), paths_of(Some(paths))));
    let mut wanted: Vec<(String, Vec<Vec<String>>)> = Vec::new();
    for (kind, paths) in drawn.chain(counted) {
        if !wanted.iter().any(|(k, _)| *k == kind) {
            wanted.push((kind, paths));
        }
    }
    wanted
}

/// Count each of `wanted` ([`wanted`]) that `source_id` has no count of
/// under its paths, in `conn`'s transaction, which the caller commits at
/// once: a run does this as it begins (#2830), so a read during the run
/// finds the counts it asks for stored, even on a mirror no count was kept
/// of yet (an upgrade, a changed declaration). Nothing to count, it takes no
/// lock. Otherwise it holds the source's run lock, so no batch moves the
/// counts under it, and a lock of its own that a read waits on ([`read`]):
/// the read waits out this count, never a run.
///
/// # Errors
///
/// The database's.
pub async fn count_ahead(
    conn: &mut PgConnection,
    source_id: &str,
    wanted: &[(String, Vec<Vec<String>>)],
) -> Result<(), sqlx::Error> {
    let missing = |marks: &[(String, Vec<Vec<String>>)]| -> Vec<(String, Vec<Vec<String>>)> {
        wanted
            .iter()
            .filter(|(kind, paths)| !marks.iter().any(|(k, p)| k == kind && p == paths))
            .cloned()
            .collect()
    };
    if missing(&marks(&mut *conn, source_id).await?).is_empty() {
        return Ok(());
    }
    hold_for_run(&mut *conn, source_id).await?;
    for (kind, paths) in missing(&marks(&mut *conn, source_id).await?) {
        store(&mut *conn, source_id, &kind, &paths).await?;
    }
    Ok(())
}

/// The locks a run counts ahead under, until the transaction ends: the run's
/// own (`run_locked`), so no other run, refresh or expiry of the source moves
/// the counts while they are made; the one a read waits on ([`wait_ahead`]);
/// and the counts' ([`lock`]).
pub(crate) async fn hold_for_run(
    conn: &mut PgConnection,
    source_id: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("select pg_advisory_xact_lock(hashtext($1::text))")
        .bind(source_id)
        .execute(&mut *conn)
        .await?;
    sqlx::query("select pg_advisory_xact_lock(hashtext('sync.kind_count.ahead'), hashtext($1))")
        .bind(source_id)
        .execute(&mut *conn)
        .await?;
    lock(conn, source_id).await
}

/// Count `kind` of `source_id` by `paths` and store it in place of its last
/// count, under those paths.
async fn store(
    conn: &mut PgConnection,
    source_id: &str,
    kind: &str,
    paths: &[Vec<String>],
) -> Result<(), sqlx::Error> {
    let counted = count(&mut *conn, source_id, kind, paths, None).await?;
    sqlx::query(
        "insert into sync.kind_count_paths (source_id, kind, paths) values ($1, $2, $3)
         on conflict (source_id, kind) do update set paths = excluded.paths, counted_at = now()",
    )
    .bind(source_id)
    .bind(kind)
    .bind(serde_json::json!(paths))
    .execute(&mut *conn)
    .await?;
    sqlx::query("delete from sync.kind_count where source_id = $1 and kind = $2")
        .bind(source_id)
        .bind(kind)
        .execute(&mut *conn)
        .await?;
    let (vals, items): (Vec<serde_json::Value>, Vec<i64>) = counted
        .iter()
        .map(|row| {
            (
                stored(&row.vals),
                i64::try_from(row.items).unwrap_or(i64::MAX),
            )
        })
        .unzip();
    sqlx::query(
        "insert into sync.kind_count (source_id, kind, vals, items)
         select $1, $2, v, n from unnest($3::jsonb[], $4::bigint[]) as u(v, n)",
    )
    .bind(source_id)
    .bind(kind)
    .bind(&vals)
    .bind(&items)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// The stored paths of each counted kind of `source_id`.
async fn marks(
    conn: &mut PgConnection,
    source_id: &str,
) -> Result<Vec<(String, Vec<Vec<String>>)>, sqlx::Error> {
    let rows: Vec<(String, serde_json::Value)> =
        sqlx::query_as("select kind, paths from sync.kind_count_paths where source_id = $1")
            .bind(source_id)
            .fetch_all(&mut *conn)
            .await?;
    Ok(rows
        .into_iter()
        .filter_map(|(kind, paths)| Some((kind, serde_json::from_value(paths).ok()?)))
        .collect())
}

/// `kind`'s stored rows over `sources`, each source's count made first where
/// it has none under `paths` ([`paths_of`]). Rows of two sources holding the
/// same values come apart; the caller sums them.
///
/// **A read never waits out a run.** A run moves the counts under their lock
/// from its first batch to its commit, which is after its network work
/// (contract section 10.6(c)), so a read that must count first only tries
/// the lock. A run counts the kinds a reader asks for before that
/// ([`count_ahead`], #2830), so a read during it finds them stored; one that
/// comes while the run counts them waits for that count alone. Only a kind
/// no run counts ahead, read while a run holds the lock, is counted from
/// the mirror as committed, the way the readers did before #2828, and
/// stored by the next read after the run.
///
/// # Errors
///
/// The database's.
pub async fn read(
    pool: &PgPool,
    sources: &[&str],
    kind: &str,
    paths: &[Vec<String>],
) -> Result<Vec<Counted>, sqlx::Error> {
    let rows = read_marked(pool, sources, kind, paths).await?;
    Ok(rows.into_iter().map(|(row, _)| row).collect())
}

/// [`read`], each row with how many of its items carry a mark that reads
/// them (`knobas.item_read`, #3020), in one statement, so a run's commit in
/// between never sets the two apart.
///
/// # Errors
///
/// The database's.
pub async fn read_marked(
    pool: &PgPool,
    sources: &[&str],
    kind: &str,
    paths: &[Vec<String>],
) -> Result<Vec<(Counted, u64)>, sqlx::Error> {
    if sources.is_empty() {
        return Ok(Vec::new());
    }
    let want = serde_json::json!(paths);
    let counted_for: Vec<String> = sqlx::query_scalar(
        "select source_id from sync.kind_count_paths
          where kind = $1 and source_id = any($2) and paths = $3",
    )
    .bind(kind)
    .bind(sources)
    .bind(&want)
    .fetch_all(pool)
    .await?;
    let mut stored_for: Vec<&str> = Vec::with_capacity(sources.len());
    let mut answer = Vec::new();
    for source_id in sources.iter().copied() {
        if counted_for.iter().any(|m| m == source_id) {
            stored_for.push(source_id);
            continue;
        }
        let mut tx = pool.begin().await?;
        let mut locked = try_lock(&mut tx, source_id).await?;
        if !locked && !try_ahead(&mut tx, source_id).await? {
            // A run is counting its kinds before its first batch: wait for
            // that count, then read what it stored.
            wait_ahead(&mut tx, source_id).await?;
            locked = try_lock(&mut tx, source_id).await?;
        }
        // Another read or a run's count ahead may have counted it while this
        // one asked.
        let counted: bool = sqlx::query_scalar(
            "select exists (select 1 from sync.kind_count_paths
                             where source_id = $1 and kind = $2 and paths = $3)",
        )
        .bind(source_id)
        .bind(kind)
        .bind(&want)
        .fetch_one(&mut *tx)
        .await?;
        if !counted && !locked {
            // A run holds the counts and counted no such kind ahead: count
            // past them, store nothing.
            let rows: Vec<Counted> = count(&mut tx, source_id, kind, paths, None)
                .await?
                .into_iter()
                .filter(|row| row.items > 0)
                .collect();
            let marks = marks_of(&mut tx, source_id, kind, &rows).await?;
            answer.extend(rows.into_iter().zip(marks));
            tx.commit().await?;
            continue;
        }
        if !counted {
            store(&mut tx, source_id, kind, paths).await?;
        }
        tx.commit().await?;
        stored_for.push(source_id);
    }
    if stored_for.is_empty() {
        return Ok(answer);
    }
    // Only rows stored under these paths: a reader of other paths may have
    // counted the kind again since the check above.
    let rows: Vec<(serde_json::Value, i64, i64)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "select c.vals, c.items, coalesce(m.items, 0)
           from sync.kind_count c
           join sync.kind_count_paths p on p.source_id = c.source_id and p.kind = c.kind
           left join (select r.source_id, r.vals, count(*) as items
                        from knobas.item_read r
                       where r.kind = $1 and r.source_id = any($2)
                       group by r.source_id, r.vals) m
             on m.source_id = c.source_id and m.vals = {}
          where c.kind = $1 and c.source_id = any($2) and p.paths = $3",
        hash_of("c.vals")
    )))
    .bind(kind)
    .bind(&stored_for)
    .bind(&want)
    .fetch_all(pool)
    .await?;
    answer.extend(
        rows.into_iter()
            .filter(|(_, items, _)| *items > 0)
            .filter_map(|(vals, items, marked)| {
                let row = Counted {
                    vals: unstored(vals)?,
                    items: u64::try_from(items).ok()?,
                };
                Some((row, u64::try_from(marked).ok()?))
            }),
    );
    Ok(answer)
}

/// How many marks (`knobas.item_read`) the items of each of `rows` carry, in
/// their order: for rows counted past the kept ones.
async fn marks_of(
    conn: &mut PgConnection,
    source_id: &str,
    kind: &str,
    rows: &[Counted],
) -> Result<Vec<u64>, sqlx::Error> {
    let vals: Vec<serde_json::Value> = rows.iter().map(|row| stored(&row.vals)).collect();
    let marks: Vec<i64> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "select (select count(*) from knobas.item_read r
                  where r.source_id = $1 and r.kind = $2 and r.vals = {})
           from unnest($3::jsonb[]) with ordinality as u(v, n) order by n",
        hash_of("u.v")
    )))
    .bind(source_id)
    .bind(kind)
    .bind(&vals)
    .fetch_all(conn)
    .await?;
    Ok(marks
        .into_iter()
        .map(|n| u64::try_from(n).unwrap_or_default())
        .collect())
}

/// Count every counted kind of `source_id` again under its stored paths, in
/// `conn`'s transaction: a run whose sweep tombstoned items nobody handed,
/// and anything that wrote the mirror past the engine (a test's
/// hand-written rows).
///
/// # Errors
///
/// The database's.
pub async fn recount_in(conn: &mut PgConnection, source_id: &str) -> Result<(), sqlx::Error> {
    lock(&mut *conn, source_id).await?;
    for (kind, paths) in marks(&mut *conn, source_id).await? {
        store(&mut *conn, source_id, &kind, &paths).await?;
    }
    Ok(())
}

/// [`recount_in`] in a transaction of its own, with the items that can be
/// read ([`crate::item_read`]) read again too.
///
/// # Errors
///
/// The database's.
pub async fn recount(pool: &PgPool, source_id: &str) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    recount_in(&mut tx, source_id).await?;
    crate::item_read::refill(&mut tx, source_id).await?;
    tx.commit().await
}

/// What some items of a source held in the counted kinds before a write:
/// the write's rows move by the difference ([`Shares::settle`]).
#[derive(Debug)]
pub(crate) struct Shares {
    marks: Vec<(String, Vec<Vec<String>>)>,
    before: BTreeMap<(String, String), i64>,
}

impl Shares {
    /// What `ids` of `source_id` hold now, live, in each counted kind. Takes
    /// the counts' lock until the transaction ends, so no read counts the
    /// kind between this and [`Self::settle`].
    pub(crate) async fn before(
        conn: &mut PgConnection,
        source_id: &str,
        ids: &[String],
    ) -> Result<Shares, sqlx::Error> {
        lock(&mut *conn, source_id).await?;
        let marks = marks(&mut *conn, source_id).await?;
        let before = tally(&mut *conn, source_id, &marks, ids).await?;
        Ok(Shares { marks, before })
    }

    /// Move the stored rows by what `ids` hold now against what they held
    /// [`Self::before`].
    pub(crate) async fn settle(
        self,
        conn: &mut PgConnection,
        source_id: &str,
        ids: &[String],
    ) -> Result<(), sqlx::Error> {
        // What can be read of them moves too, whether or not a count does: a
        // run that failed again holds the same values and another finish.
        crate::item_read::moved(&mut *conn, source_id, ids).await?;
        let mut moved = tally(&mut *conn, source_id, &self.marks, ids).await?;
        for (key, n) in self.before {
            *moved.entry(key).or_default() -= n;
        }
        moved.retain(|_, n| *n != 0);
        if moved.is_empty() {
            return Ok(());
        }
        let (mut kinds, mut vals, mut ns) = (Vec::new(), Vec::new(), Vec::new());
        for ((kind, at), n) in moved {
            kinds.push(kind);
            vals.push(serde_json::from_str::<serde_json::Value>(&at).unwrap_or_default());
            ns.push(n);
        }
        sqlx::query(
            // Summed by value in SQL: two spellings of one JSON value (`1`
            // and `1.0`) are two keys in Rust but one row here, and an
            // `update ... from` applies only one of two matching rows.
            "with d(kind, vals, n) as (select k, v, sum(n)::bigint
                                         from unnest($2::text[], $3::jsonb[], $4::bigint[]) as u(k, v, n)
                                        group by k, v),
                  up as (update sync.kind_count c set items = c.items + d.n
                           from d
                          where c.source_id = $1 and c.kind = d.kind and c.vals = d.vals
                         returning c.kind, c.vals)
             insert into sync.kind_count (source_id, kind, vals, items)
             select $1, d.kind, d.vals, d.n from d
              where d.n > 0 and not exists (select 1 from up where up.kind = d.kind and up.vals = d.vals)",
        )
        .bind(source_id)
        .bind(&kinds)
        .bind(&vals)
        .bind(&ns)
        .execute(&mut *conn)
        .await?;
        sqlx::query("delete from sync.kind_count where source_id = $1 and items <= 0")
            .bind(source_id)
            .execute(&mut *conn)
            .await?;
        Ok(())
    }
}

/// `ids`' live items in each of `marks`' kinds, by kind and stored values.
async fn tally(
    conn: &mut PgConnection,
    source_id: &str,
    marks: &[(String, Vec<Vec<String>>)],
    ids: &[String],
) -> Result<BTreeMap<(String, String), i64>, sqlx::Error> {
    let mut tally = BTreeMap::new();
    if ids.is_empty() {
        return Ok(tally);
    }
    for (kind, paths) in marks {
        for row in count(&mut *conn, source_id, kind, paths, Some(ids)).await? {
            *tally
                .entry((kind.clone(), stored(&row.vals).to_string()))
                .or_default() += i64::try_from(row.items).unwrap_or(i64::MAX);
        }
    }
    Ok(tally)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_value_and_no_value_are_stored_apart() {
        let vals = vec![
            Some(serde_json::json!("failed")),
            None,
            Some(serde_json::Value::Null),
        ];
        let stored = super::stored(&vals);
        assert_eq!(stored, serde_json::json!([["failed"], null, [null]]));
        assert_eq!(super::unstored(stored), Some(vals));
    }

    /// A process under a scenario object or a chain of stages, by `state`,
    /// with a tone the reader turned to red.
    fn process() -> knobas_source::KindPaths {
        use knobas_source::{ParentPath, PayloadPath, StatePath, StateValue, Tone};
        knobas_source::KindPaths {
            kind: "process".into(),
            state: vec![StatePath {
                at: PayloadPath::of(["state"]),
                open: false,
                text_at: None,
                values: vec![
                    StateValue::of("running", Tone::Info),
                    StateValue::of("waiting", Tone::Err),
                ],
            }],
            parent: vec![
                ParentPath {
                    kind: "scenario".into(),
                    at: PayloadPath::of(["scenario"]),
                    names: Vec::new(),
                    key: vec![PayloadPath::of(["key"]), PayloadPath::of(["id"])],
                },
                ParentPath {
                    kind: "stage".into(),
                    at: PayloadPath::of(["stages"]),
                    names: Vec::new(),
                    key: vec![PayloadPath::of(["key"])],
                },
            ],
            ..knobas_source::KindPaths::default()
        }
    }

    /// A run counts what a reader will ask for (#2830): each kind a page
    /// draws, under its declared paths or none, then each kind the nav
    /// counts; once each, and nothing else the source declares.
    #[test]
    fn a_run_counts_the_kinds_its_pages_draw_and_its_nav_counts() {
        use knobas_source::{PayloadPath, StatePath, StateValue, Tone};
        let roles: Vec<knobas_source::role::RoleClaim> = serde_json::from_value(serde_json::json!([
            { "role": "integration", "page": { "name": "Yard", "draws": ["scenario", "process"] } },
            { "role": "ci", "page": { "name": "Lanes", "draws": ["process"] } },
            { "role": "tickets" }
        ]))
        .unwrap();
        let transfer = knobas_source::KindPaths {
            kind: "transfer".into(),
            state: vec![StatePath {
                at: PayloadPath::of(["status"]),
                open: false,
                text_at: None,
                values: vec![StateValue::of("failed", Tone::Err)],
            }],
            nav_counts: vec![Tone::Err],
            ..knobas_source::KindPaths::default()
        };
        let quiet = knobas_source::KindPaths {
            kind: "lane".into(),
            ..transfer.clone()
        };
        let quiet = knobas_source::KindPaths {
            nav_counts: Vec::new(),
            ..quiet
        };
        let declared = [quiet, process(), transfer.clone()];
        assert_eq!(
            super::wanted(&roles, &declared),
            [
                ("scenario".to_owned(), Vec::<Vec<String>>::new()),
                ("process".to_owned(), super::paths_of(Some(&process()))),
                ("transfer".to_owned(), super::paths_of(Some(&transfer))),
            ]
        );
    }

    /// The tone and the parent key of a kept row are what the record's
    /// state chip and parent declaration read (#2830): one helper for the
    /// rail and the nav. Values at the paths in `paths_of`'s order: state,
    /// then scenario `key` (object, chain), scenario `id` (object, chain),
    /// stage `key` (object, chain).
    #[test]
    fn a_kept_row_resolves_its_tone_and_parent_key_as_its_record_would() {
        use knobas_source::Tone;
        use serde_json::json;
        let paths = process();
        assert_eq!(super::paths_of(Some(&paths)).len(), 7);
        let row = |vals: Vec<Option<serde_json::Value>>| super::Counted { vals, items: 1 };
        let cases = [
            // An object parent's key.
            (
                vec![
                    Some(json!("running")),
                    Some(json!(" s1 ")),
                    None,
                    None,
                    None,
                    None,
                    None,
                ],
                Some(Tone::Info),
                Some("s1"),
            ),
            // A blank key passes to the object's next key path.
            (
                vec![
                    Some(json!("waiting")),
                    Some(json!(" ")),
                    None,
                    Some(json!("s2")),
                    None,
                    None,
                    None,
                ],
                Some(Tone::Err),
                Some("s2"),
            ),
            // A scenario with no usable key passes to the next candidate, a
            // chain: its last stage.
            (
                vec![
                    None,
                    Some(json!(7)),
                    None,
                    None,
                    None,
                    None,
                    Some(json!("g3")),
                ],
                None,
                Some("g3"),
            ),
            // A word the state map does not name, and no parent.
            (
                vec![Some(json!("gone")), None, None, None, None, None, None],
                None,
                None,
            ),
        ];
        for (vals, tone, parent) in cases {
            let resolved = row(vals.clone()).resolve(Some(&paths));
            assert_eq!(resolved.tone, tone, "{vals:?}");
            assert_eq!(resolved.parent_key.as_deref(), parent, "{vals:?}");
        }
        // A kind that declares no paths: one row, no tone, no parent.
        let none = row(Vec::new()).resolve(None);
        assert_eq!((none.tone, none.parent_key), (None, None));
    }
}
