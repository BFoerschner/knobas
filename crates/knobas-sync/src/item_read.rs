//! The marks a reader's items of an adapter's page carry (#3020, ADR-0073,
//! migration `0121`).
//!
//! A kind says in which tones of its state chip its items can be read
//! ([`KindPaths::unread`]). Such an item is **unread** until the reader opens
//! it or marks it: one row of `knobas.item_read`, knobas' own, of which no
//! source is told. The row keeps what the reader saw, the item's state and
//! its finished instant. An item that then holds another of either loses its
//! mark, so one that fails anew is unread again.
//!
//! - **What an item holds** is kept beside the mirror in
//!   `sync.item_readable`, one narrow row per live item of such a kind,
//!   written where the kinds' counts are ([`crate::kind_count`]): after every
//!   batch, expiry and tombstone, in the writer's transaction ([`moved`]).
//!   [`fill_ahead`] reads a kind once where it was never read, or by other
//!   paths.
//! - **The marks are settled at a writer's end** ([`settle`]), the last thing
//!   before it commits, under the lock every press takes ([`mark`],
//!   [`unmark`]). A run is open across its network work (contract section
//!   10.6(c)) and holds no mark until then, so a press during it answers at
//!   once.
//! - **A count** ([`unread_counts`]) is a kind's kept count less the marks of
//!   the same values. It reads no payload and no item, but once where a kind was
//!   never read, or by other paths.

use chrono::{DateTime, Utc};
use knobas_source::{KindPaths, Tone};
use sqlx::postgres::PgArguments;
use sqlx::query::{QueryAs, QueryScalar};
use sqlx::{PgConnection, PgPool, Postgres};

use crate::kind_count::{self, Resolved};

/// The paths an item of a kind that can be read is read by: a kind's row of
/// `sync.item_readable_paths`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Readable {
    /// The paths its count is grouped by ([`kind_count::paths_of`]); the
    /// first [`states`](Self::states) are its state candidates'.
    by: Vec<Vec<String>>,
    /// Each state candidate's words, none for an open one, which takes any.
    states: Vec<Vec<String>>,
    /// Where its finished instant is, the first that reads.
    finished: Vec<Vec<String>>,
}

impl Readable {
    /// How the items of `paths`' kind are read; `None` for a kind whose
    /// items are never unread.
    #[must_use]
    pub fn of(paths: &KindPaths) -> Option<Self> {
        (!paths.unread.is_empty() && !paths.state.is_empty()).then(|| Self {
            by: kind_count::paths_of(Some(paths)),
            states: paths.state.iter().map(words).collect(),
            finished: paths
                .expiry
                .iter()
                .flat_map(|expiry| &expiry.finished)
                .map(|at| at.segments().to_vec())
                .collect(),
        })
    }

    /// Its rows read from the mirror, the state as its chip's candidate holds
    /// it, as `sync.item_readable` holds them:
    /// `$1` the kind, `$2` the source, then [`Self::paths`], then with
    /// `by_ids` the ids.
    fn select_rows(&self, by_ids: bool) -> String {
        let path = |n: usize| format!("${}::text[]", n + 3);
        let held = |n: usize| {
            let at = path(n);
            format!(
                "case jsonb_typeof(i.payload #> {at}) \
                   when 'string' then nullif(btrim(i.payload #>> {at}), '') \
                   when 'boolean' then i.payload #>> {at} end"
            )
        };
        // The first candidate that holds one of its words, as the chip reads
        // it. A record no candidate reads is kept as all of them hold it.
        let words_from = self.by.len() + self.finished.len();
        let state = self
            .states
            .iter()
            .enumerate()
            .map(|(n, words)| {
                let (held, words_at) = (held(n), path(words_from + n));
                if words.is_empty() {
                    format!("case when cardinality({words_at}) = 0 then {held} end")
                } else {
                    format!("case when {held} = any({words_at}) then {held} end")
                }
            })
            .chain([format!(
                "concat_ws(chr(31), {})",
                (0..self.states.len())
                    .map(held)
                    .collect::<Vec<_>>()
                    .join(", ")
            )])
            .collect::<Vec<_>>()
            .join(", ");
        let finished = (0..self.finished.len())
            .map(|n| {
                format!(
                    "nullif(btrim(i.payload #>> {}), '')",
                    path(self.by.len() + n)
                )
            })
            .chain(["null".to_owned()])
            .collect::<Vec<_>>()
            .join(", ");
        let ids = if by_ids {
            format!(" and i.entity_id = any(${}::text[])", self.params())
        } else {
            String::new()
        };
        format!(
            "select i.entity_id, i.source_id, i.kind, \
                    coalesce({state}) as state, \
                    coalesce({finished}) as finished, \
                    {} as vals \
               from sync.item i \
              where i.kind = $1 and i.source_id = $2{ids} \
                and (select e.deleted_at is null from knobas.entity e where e.id = i.entity_id)",
            kind_count::hash_of(&kind_count::held(self.by.len()))
        )
    }

    /// The paths [`Self::select_rows`] binds, in order.
    fn paths(&self) -> impl Iterator<Item = &Vec<String>> {
        self.by.iter().chain(&self.finished).chain(&self.states)
    }

    /// The first parameter after [`Self::paths`].
    fn params(&self) -> usize {
        3 + self.by.len() + self.finished.len() + self.states.len()
    }
}

/// The words `candidate`'s map names, as text; none for an open one.
fn words(candidate: &knobas_source::StatePath) -> Vec<String> {
    if candidate.open {
        return Vec::new();
    }
    let words = candidate.values.iter().map(|entry| match &entry.value {
        serde_json::Value::String(word) => word.trim().to_owned(),
        other => other.to_string(),
    });
    words.collect()
}

/// How each of `paths`' kinds whose items can be read is read, by kind.
#[must_use]
pub fn readables(paths: &[KindPaths]) -> Vec<(String, Readable)> {
    paths
        .iter()
        .filter_map(|paths| Some((paths.kind.clone(), Readable::of(paths)?)))
        .collect()
}

/// Hold the marks of `source_id` until the transaction ends: a press and a
/// writer's [`settle`] take turns. The two-key form, in a space of its own,
/// never the run's lock.
async fn lock(conn: &mut PgConnection, source_id: &str) -> Result<(), sqlx::Error> {
    sqlx::query("select pg_advisory_xact_lock(hashtext('knobas.item_read'), hashtext($1))")
        .bind(source_id)
        .execute(conn)
        .await?;
    Ok(())
}

/// [`lock`] if no one holds it, and whether it was taken.
async fn try_lock(conn: &mut PgConnection, source_id: &str) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "select pg_try_advisory_xact_lock(hashtext('knobas.item_read'), hashtext($1))",
    )
    .bind(source_id)
    .fetch_one(conn)
    .await
}

/// The kinds of `source_id` whose items are kept, each with how.
async fn kept(
    conn: &mut PgConnection,
    source_id: &str,
) -> Result<Vec<(String, Readable)>, sqlx::Error> {
    let rows: Vec<(String, serde_json::Value)> =
        sqlx::query_as("select kind, declared from sync.item_readable_paths where source_id = $1")
            .bind(source_id)
            .fetch_all(conn)
            .await?;
    Ok(rows
        .into_iter()
        .filter_map(|(kind, declared)| Some((kind, serde_json::from_value(declared).ok()?)))
        .collect())
}

/// Read `kind`'s live items, only `ids` where given, into
/// `sync.item_readable`; a row that holds the same already is not written.
async fn keep(
    conn: &mut PgConnection,
    source_id: &str,
    kind: &str,
    readable: &Readable,
    ids: Option<&[String]>,
) -> Result<(), sqlx::Error> {
    let sql = format!(
        "insert into sync.item_readable (entity_id, source_id, kind, state, finished, vals) {} \
         on conflict (entity_id) do update \
            set source_id = excluded.source_id, kind = excluded.kind, state = excluded.state, \
                finished = excluded.finished, vals = excluded.vals \
          where (item_readable.kind, item_readable.state, item_readable.finished, item_readable.vals) \
             is distinct from (excluded.kind, excluded.state, excluded.finished, excluded.vals)",
        readable.select_rows(ids.is_some())
    );
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(kind)
        .bind(source_id);
    for path in readable.paths() {
        query = query.bind(path);
    }
    if let Some(ids) = ids {
        query = query.bind(ids);
    }
    query.execute(conn).await?;
    Ok(())
}

/// Read every item of `kind` once into `sync.item_readable`, in place of the
/// rows another declaration wrote. Marks that held under that declaration
/// hold under this one: they are written over with what this one reads, so an
/// adapter that moves a path makes nothing unread. The caller holds the
/// counts' lock ([`kind_count`]).
async fn fill(
    conn: &mut PgConnection,
    source_id: &str,
    kind: &str,
    readable: &Readable,
) -> Result<(), sqlx::Error> {
    lock(&mut *conn, source_id).await?;
    let read_before: bool = sqlx::query_scalar(
        "select exists (select 1 from sync.item_readable_paths where source_id = $1 and kind = $2)",
    )
    .bind(source_id)
    .bind(kind)
    .fetch_one(&mut *conn)
    .await?;
    sqlx::query("delete from sync.item_readable where source_id = $1 and kind = $2")
        .bind(source_id)
        .bind(kind)
        .execute(&mut *conn)
        .await?;
    keep(&mut *conn, source_id, kind, readable, None).await?;
    sqlx::query(
        "insert into sync.item_readable_paths (source_id, kind, declared) values ($1, $2, $3)
         on conflict (source_id, kind) do update set declared = excluded.declared",
    )
    .bind(source_id)
    .bind(kind)
    .bind(sqlx::types::Json(readable))
    .execute(&mut *conn)
    .await?;
    if read_before {
        sqlx::query(
            "update knobas.item_read m
                set state = r.state, finished = r.finished, vals = r.vals
               from sync.item_readable r
              where m.source_id = $1 and m.kind = $2 and r.entity_id = m.entity_id",
        )
        .bind(source_id)
        .bind(kind)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Read each of `wanted` that `source_id`'s items are not kept by, in
/// `conn`'s transaction, which the caller commits at once: a run does this as
/// it begins, beside [`kind_count::count_ahead`] and under its locks, so its
/// batches have rows to move. Nothing to read, it takes no lock.
///
/// # Errors
///
/// The database's.
pub async fn fill_ahead(
    conn: &mut PgConnection,
    source_id: &str,
    wanted: &[(String, Readable)],
) -> Result<(), sqlx::Error> {
    if wanted.is_empty() {
        return Ok(());
    }
    let missing = |kept: &[(String, Readable)]| -> Vec<(String, Readable)> {
        wanted
            .iter()
            .filter(|want| !kept.contains(want))
            .cloned()
            .collect()
    };
    if missing(&kept(&mut *conn, source_id).await?).is_empty() {
        return Ok(());
    }
    kind_count::hold_for_run(&mut *conn, source_id).await?;
    for (kind, readable) in missing(&kept(&mut *conn, source_id).await?) {
        fill(&mut *conn, source_id, &kind, &readable).await?;
    }
    Ok(())
}

/// Whether `kind`'s items of `source_id` are kept as `readable` reads them,
/// read now where they are not and no run holds them. `false` only while a
/// run begun under another declaration is out: its batches move the rows it
/// began with, so a reader then reads the mirror itself.
async fn ensure(
    pool: &PgPool,
    source_id: &str,
    kind: &str,
    readable: &Readable,
) -> Result<bool, sqlx::Error> {
    const KEPT: &str = "select exists (select 1 from sync.item_readable_paths
                                where source_id = $1 and kind = $2 and declared = $3)";
    let is_kept: bool = sqlx::query_scalar(KEPT)
        .bind(source_id)
        .bind(kind)
        .bind(sqlx::types::Json(readable))
        .fetch_one(pool)
        .await?;
    if is_kept {
        return Ok(true);
    }
    let mut tx = pool.begin().await?;
    if !kind_count::try_lock(&mut tx, source_id).await? {
        return Ok(false);
    }
    let is_kept: bool = sqlx::query_scalar(KEPT)
        .bind(source_id)
        .bind(kind)
        .bind(sqlx::types::Json(readable))
        .fetch_one(&mut *tx)
        .await?;
    if !is_kept {
        fill(&mut tx, source_id, kind, readable).await?;
    }
    tx.commit().await?;
    Ok(true)
}

/// Move the kept rows of `ids` to what the mirror holds of them now: written,
/// tombstoned, raised or expired, each is one of these. Called where the
/// kinds' counts move ([`kind_count::Shares::settle`]), under their lock.
pub(crate) async fn moved(
    conn: &mut PgConnection,
    source_id: &str,
    ids: &[String],
) -> Result<(), sqlx::Error> {
    let kinds = kept(&mut *conn, source_id).await?;
    if kinds.is_empty() || ids.is_empty() {
        return Ok(());
    }
    for (kind, readable) in &kinds {
        keep(&mut *conn, source_id, kind, readable, Some(ids)).await?;
    }
    sqlx::query(
        "delete from sync.item_readable r
          where r.entity_id = any($1) and r.source_id = $2
            and not exists (select 1 from sync.item i
                              join knobas.entity e on e.id = i.entity_id and e.deleted_at is null
                             where i.entity_id = r.entity_id and i.kind = r.kind)",
    )
    .bind(ids)
    .bind(source_id)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Drop the kept rows of the items of `source_id` that are no longer live:
/// after a sweep, which tombstones items nobody handed.
pub(crate) async fn swept(conn: &mut PgConnection, source_id: &str) -> Result<(), sqlx::Error> {
    sqlx::query(
        "delete from sync.item_readable r using knobas.entity e
          where r.source_id = $1 and e.id = r.entity_id and e.deleted_at is not null",
    )
    .bind(source_id)
    .execute(conn)
    .await?;
    Ok(())
}

/// Read every kept kind of `source_id` again, in `conn`'s transaction: for
/// what wrote the mirror past the engine, as [`kind_count::recount`] is.
pub(crate) async fn refill(conn: &mut PgConnection, source_id: &str) -> Result<(), sqlx::Error> {
    for (kind, readable) in kept(&mut *conn, source_id).await? {
        sqlx::query("delete from sync.item_readable_paths where source_id = $1 and kind = $2")
            .bind(source_id)
            .bind(&kind)
            .execute(&mut *conn)
            .await?;
        fill(&mut *conn, source_id, &kind, &readable).await?;
    }
    settle(conn, source_id, Wrote::Run { full: false }).await
}

/// What a writer that settles the marks wrote.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Wrote<'a> {
    /// A run of the source; `full` where it walked the source from no
    /// position.
    Run { full: bool },
    /// A refresh or a direct write of one item.
    Item(&'a str),
}

/// Drop the marks of `source_id` that no longer hold: of an item that holds
/// another state or finished instant than the reader saw, or became another
/// kind, of a tombstone, and after a full run of one the mirror holds nothing
/// of. A mark that holds is counted under what its item holds now, such as
/// another parent.
///
/// **The last thing a writer does before its closing statement.** It takes
/// the marks' lock and row locks on the marks it drops, and keeps both until
/// it commits, so nothing that waits on the network may follow.
///
/// # Errors
///
/// The database's.
pub(crate) async fn settle(
    conn: &mut PgConnection,
    source_id: &str,
    wrote: Wrote<'_>,
) -> Result<(), sqlx::Error> {
    lock(&mut *conn, source_id).await?;
    let (one, full) = match wrote {
        Wrote::Run { full } => (None, full),
        Wrote::Item(entity) => (Some(entity), false),
    };
    sqlx::query(
        "delete from knobas.item_read m
          where m.source_id = $1 and ($2::text is null or m.entity_id = $2)
            and (exists (select 1 from knobas.entity e
                          where e.id = m.entity_id and e.deleted_at is not null)
                 or exists (select 1 from sync.item_readable r
                             where r.entity_id = m.entity_id
                               and (r.state, r.finished) is distinct from (m.state, m.finished))
                 or (not exists (select 1 from sync.item_readable r
                                  where r.entity_id = m.entity_id and r.kind = m.kind)
                     and exists (select 1 from sync.item i
                                  where i.entity_id = m.entity_id and i.kind <> m.kind)))",
    )
    .bind(source_id)
    .bind(one)
    .execute(&mut *conn)
    .await?;
    if full {
        sqlx::query(
            "delete from knobas.item_read m
              where m.source_id = $1
                and not exists (select 1 from sync.item i where i.entity_id = m.entity_id)",
        )
        .bind(source_id)
        .execute(&mut *conn)
        .await?;
    }
    sqlx::query(
        "update knobas.item_read m set vals = r.vals
           from sync.item_readable r
          where m.source_id = $1 and ($2::text is null or m.entity_id = $2)
            and r.entity_id = m.entity_id and m.vals <> r.vals",
    )
    .bind(source_id)
    .bind(one)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

// -- What a reader asks ---------------------------------------------------------

/// The unread items of one kind at one source that a read or a press means.
#[derive(Debug, Clone, Copy)]
pub struct Ask<'a> {
    pub source_id: &'a str,
    /// The kind's declaration, the reader's tones merged in.
    pub paths: &'a KindPaths,
    /// The tones meant; one the kind does not declare readable means nothing.
    pub tones: &'a [Tone],
    pub of: Of<'a>,
}

/// Which of them.
#[derive(Debug, Clone, Copy)]
pub enum Of<'a> {
    All,
    /// Those whose parent is one of these, by entity id.
    Under(&'a [String]),
    /// These, by entity id.
    Items(&'a [String]),
}

/// An [`Ask`] made ready: which values mean it, and where the items are read.
struct Ready {
    readable: Readable,
    /// The kind's kept combinations of values that draw one of the tones, as
    /// `sync.kind_count.vals` holds them.
    vals: Vec<serde_json::Value>,
    kept: bool,
}

impl Ask<'_> {
    /// `None` where no live item can answer it.
    async fn ready(&self, pool: &PgPool) -> Result<Option<Ready>, sqlx::Error> {
        let Some(readable) = Readable::of(self.paths) else {
            return Ok(None);
        };
        let rows =
            kind_count::read(pool, &[self.source_id], &self.paths.kind, &readable.by).await?;
        let vals: Vec<serde_json::Value> = rows
            .iter()
            .filter(|row| self.means(&row.resolve(Some(self.paths))))
            .map(|row| kind_count::stored(&row.vals))
            .collect();
        if vals.is_empty() {
            return Ok(None);
        }
        let kept = ensure(pool, self.source_id, &self.paths.kind, &readable).await?;
        Ok(Some(Ready {
            readable,
            vals,
            kept,
        }))
    }

    fn means(&self, row: &Resolved) -> bool {
        let tone = row
            .tone
            .is_some_and(|tone| self.tones.contains(&tone) && self.paths.unread.contains(&tone));
        tone && match self.of {
            Of::Under(parents) => row.parent_key.as_ref().is_some_and(|key| {
                let parent = format!("{}:{key}", self.source_id);
                parents.contains(&parent)
            }),
            Of::All | Of::Items(_) => true,
        }
    }
}

/// A statement over an [`Ask`]'s items, with its parameters bound in the
/// order [`Ready::meant`] numbers them.
macro_rules! bind_ready {
    ($query:expr, $ask:expr, $ready:expr) => {{
        let mut query = $query.bind(&$ask.paths.kind).bind($ask.source_id);
        if !$ready.kept {
            for path in $ready.readable.paths() {
                query = query.bind(path);
            }
        }
        query = query.bind(&$ready.vals);
        if let Of::Items(ids) = $ask.of {
            query = query.bind(ids);
        }
        query
    }};
}

impl Ready {
    /// The items meant that have no mark, as [`Self::meant`] answers them.
    fn unread(&self, ask: &Ask<'_>) -> (String, usize) {
        let (meant, next) = self.meant(ask);
        let unread = format!(
            "select q.* from ({meant}) q \
              where not exists (select 1 from knobas.item_read m \
                                 where m.entity_id = q.entity_id \
                                   and (m.state, m.finished) is not distinct from (q.state, q.finished))"
        );
        (unread, next)
    }

    /// The items meant, read or not, as a relation of `sync.item_readable`'s
    /// columns, and the number of the first parameter after its own.
    fn meant(&self, ask: &Ask<'_>) -> (String, usize) {
        let (rows, vals) = if self.kept {
            (
                "select * from sync.item_readable where kind = $1 and source_id = $2".to_owned(),
                3,
            )
        } else {
            (self.readable.select_rows(false), self.readable.params())
        };
        let (ids, next) = match ask.of {
            Of::Items(_) => (
                format!(" and r.entity_id = any(${}::text[])", vals + 1),
                vals + 2,
            ),
            Of::All | Of::Under(_) => (String::new(), vals + 1),
        };
        (
            format!(
                "select r.* from ({rows}) r \
                  where r.vals in (select {} from unnest(${vals}::jsonb[]) v){ids}",
                kind_count::hash_of("v")
            ),
            next,
        )
    }
}

/// Mark the unread items each of `asks` means as read at `at`, all of them in
/// one transaction, and answer the ids of the marks it wrote: *Undo* takes
/// back exactly those ([`unmark`] with the same `at`). It waits for another
/// press, for a writer's last step ([`settle`]), and once for a kind's first
/// [`fill`], never for a run's network work.
///
/// # Errors
///
/// The database's.
pub async fn mark(
    pool: &PgPool,
    asks: &[Ask<'_>],
    at: DateTime<Utc>,
) -> Result<Vec<String>, sqlx::Error> {
    // Which values are meant is read ahead of the lock: a run that commits in
    // between leaves an item it brought in under new values unread.
    let mut ready = Vec::new();
    for ask in asks {
        if let Some(one) = ask.ready(pool).await? {
            ready.push((ask, one));
        }
    }
    if ready.is_empty() {
        return Ok(Vec::new());
    }
    // In one order, so two presses over several sources never wait for each
    // other.
    ready.sort_by_key(|(ask, _)| ask.source_id);
    let mut tx = pool.begin().await?;
    let mut written = Vec::new();
    for (ask, ready) in &ready {
        let (unread, at_param) = ready.unread(ask);
        // Where a writer is at its last step, what is unread now is what the
        // reader saw, and not what it is about to commit: an item that is
        // something else once the lock is ours stays unread.
        let seen = if try_lock(&mut tx, ask.source_id).await? {
            None
        } else {
            let sql = format!("select u.entity_id, u.state, u.finished from ({unread}) u");
            let query: QueryAs<'_, Postgres, (String, String, Option<String>), PgArguments> =
                sqlx::query_as(sqlx::AssertSqlSafe(sql));
            let rows = bind_ready!(query, ask, ready).fetch_all(&mut *tx).await?;
            lock(&mut tx, ask.source_id).await?;
            Some(rows)
        };
        let from_seen = if seen.is_some() {
            let ids = at_param + 1;
            format!(
                " join unnest(${ids}::text[], ${}::text[], ${}::text[]) s(id, state, finished) \
                    on s.id = u.entity_id \
                   and (s.state, s.finished) is not distinct from (u.state, u.finished)",
                ids + 1,
                ids + 2
            )
        } else {
            String::new()
        };
        let sql = format!(
            "insert into knobas.item_read (entity_id, source_id, kind, read_at, state, finished, vals) \
             select u.entity_id, u.source_id, u.kind, ${at_param}, u.state, u.finished, u.vals \
               from ({unread}) u{from_seen} \
             on conflict (entity_id) do update \
                set source_id = excluded.source_id, kind = excluded.kind, read_at = excluded.read_at, \
                    state = excluded.state, finished = excluded.finished, vals = excluded.vals \
             returning entity_id"
        );
        let query: QueryScalar<'_, Postgres, String, PgArguments> =
            sqlx::query_scalar(sqlx::AssertSqlSafe(sql));
        let mut query = bind_ready!(query, ask, ready).bind(at);
        if let Some(rows) = seen {
            let (mut ids, mut states, mut finishes) = (Vec::new(), Vec::new(), Vec::new());
            for (id, state, finished) in rows {
                ids.push(id);
                states.push(state);
                finishes.push(finished);
            }
            query = query.bind(ids).bind(states).bind(finishes);
        }
        let mut ids = query.fetch_all(&mut *tx).await?;
        written.append(&mut ids);
    }
    tx.commit().await?;
    Ok(written)
}

/// Take the marks of `ids` back, and answer the ids that had one. With `at`,
/// only the marks that press wrote: one that went since, because its item
/// failed anew, and one the reader wrote since stay as they are.
///
/// # Errors
///
/// The database's.
pub async fn unmark(
    pool: &PgPool,
    ids: &[String],
    at: Option<DateTime<Utc>>,
) -> Result<Vec<String>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    // The locks of a press, in its order: a writer's last step and this never
    // hold some of each other's rows.
    let sources: Vec<String> = sqlx::query_scalar(
        "select distinct source_id from knobas.item_read where entity_id = any($1)
          order by source_id",
    )
    .bind(ids)
    .fetch_all(&mut *tx)
    .await?;
    for source_id in &sources {
        lock(&mut tx, source_id).await?;
    }
    let gone = sqlx::query_scalar(
        "delete from knobas.item_read
          where entity_id = any($1) and ($2::timestamptz is null or read_at = $2)
         returning entity_id",
    )
    .bind(ids)
    .bind(at)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(gone)
}

/// The ids of the unread items `ask` means.
///
/// # Errors
///
/// The database's.
pub async fn unread_ids(pool: &PgPool, ask: &Ask<'_>) -> Result<Vec<String>, sqlx::Error> {
    let Some(ready) = ask.ready(pool).await? else {
        return Ok(Vec::new());
    };
    let (unread, _) = ready.unread(ask);
    let sql = format!("select u.entity_id from ({unread}) u");
    let query: QueryScalar<'_, Postgres, String, PgArguments> =
        sqlx::query_scalar(sqlx::AssertSqlSafe(sql));
    bind_ready!(query, ask, ready).fetch_all(pool).await
}

/// Which of the items `ask` means the reader has read: in one of its tones,
/// with a mark.
///
/// # Errors
///
/// The database's.
pub async fn read_ids(pool: &PgPool, ask: &Ask<'_>) -> Result<Vec<String>, sqlx::Error> {
    let Some(ready) = ask.ready(pool).await? else {
        return Ok(Vec::new());
    };
    let (meant, _) = ready.meant(ask);
    let sql = format!(
        "select u.entity_id from ({meant}) u join knobas.item_read m on m.entity_id = u.entity_id"
    );
    let query: QueryScalar<'_, Postgres, String, PgArguments> =
        sqlx::query_scalar(sqlx::AssertSqlSafe(sql));
    bind_ready!(query, ask, ready).fetch_all(pool).await
}

/// One record of [`newest_unread`]: its entity id, its payload and the
/// instant it is ordered by.
pub type UnreadRecord = (String, serde_json::Value, DateTime<Utc>);

/// How many unread items are looked up one by one; past it the kind's items
/// are walked newest first until enough of them are unread.
const LOOKED_UP: u64 = 5_000;

/// The newest `most` unread items `ask` means, newest first (by the item's
/// own instant, else when the sync wrote it), with their payloads: what a
/// list of the unread ones is drawn from.
///
/// # Errors
///
/// The database's.
pub async fn newest_unread(
    pool: &PgPool,
    ask: &Ask<'_>,
    most: usize,
) -> Result<Vec<UnreadRecord>, sqlx::Error> {
    let Some(ready) = ask.ready(pool).await? else {
        return Ok(Vec::new());
    };
    let unread: u64 = unread_counts(pool, &[ask.source_id], ask.paths)
        .await?
        .iter()
        .filter(|row| ask.means(&row.of))
        .map(|row| row.unread)
        .sum();
    let (rows, limit) = ready.unread(ask);
    const NEWEST: &str = "coalesce(i.item_updated_at, i.changed_at)";
    // A few are found first and then read; of many, the newest index of the
    // kind meets enough within its first rows.
    let sql = if unread <= LOOKED_UP {
        format!(
            "with u as materialized ({rows}) \
             select i.entity_id, i.payload, {NEWEST} \
               from u join sync.item i on i.entity_id = u.entity_id \
              order by {NEWEST} desc, i.entity_id limit ${limit}"
        )
    } else {
        format!(
            "select i.entity_id, i.payload, {NEWEST} \
               from sync.item i \
              where i.source_id = $2 and i.kind = $1 \
                and exists (select 1 from ({rows}) u where u.entity_id = i.entity_id offset 0) \
              order by {NEWEST} desc, i.entity_id limit ${limit}"
        )
    };
    let query: QueryAs<'_, Postgres, UnreadRecord, PgArguments> =
        sqlx::query_as(sqlx::AssertSqlSafe(sql));
    bind_ready!(query, ask, ready)
        .bind(i64::try_from(most).unwrap_or(i64::MAX))
        .fetch_all(pool)
        .await
}

/// One kept count of a kind whose items can be read, with how many of its
/// items are unread.
#[derive(Debug, Clone, PartialEq)]
pub struct UnreadCount {
    /// The tone and the parent its items share.
    pub of: Resolved,
    /// How many of them have no mark.
    pub unread: u64,
}

/// How many live items of `paths`' kind over `sources` are unread, by the
/// tone and parent they share: each kept count ([`kind_count::read`]) in a
/// tone the kind declares, less the marks on its items. `paths` with the
/// reader's tones merged in. Reads the kept counts and an index of the marks,
/// no payload and no item; a kind counted or read by other paths is read anew
/// first, once.
///
/// # Errors
///
/// The database's.
pub async fn unread_counts(
    pool: &PgPool,
    sources: &[&str],
    paths: &KindPaths,
) -> Result<Vec<UnreadCount>, sqlx::Error> {
    let Some(readable) = Readable::of(paths) else {
        return Ok(Vec::new());
    };
    // Marks written under another declaration are counted by what that one
    // read, so they are read again first. Where nothing is marked there is
    // nothing to tell apart.
    let stale: Vec<String> = sqlx::query_scalar(
        "select s from unnest($1::text[]) s
          where exists (select 1 from knobas.item_read m where m.source_id = s and m.kind = $2)
            and not exists (select 1 from sync.item_readable_paths p
                             where p.source_id = s and p.kind = $2 and p.declared = $3)",
    )
    .bind(sources)
    .bind(&paths.kind)
    .bind(sqlx::types::Json(&readable))
    .fetch_all(pool)
    .await?;
    for source_id in &stale {
        ensure(pool, source_id, &paths.kind, &readable).await?;
    }
    Ok(
        kind_count::read_marked(pool, sources, &paths.kind, &readable.by)
            .await?
            .into_iter()
            .map(|(row, marked)| UnreadCount {
                of: row.resolve(Some(paths)),
                unread: row.items.saturating_sub(marked),
            })
            .filter(|row| row.unread > 0)
            .filter(|row| row.of.tone.is_some_and(|tone| paths.unread.contains(&tone)))
            .collect(),
    )
}
