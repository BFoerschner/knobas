//! What the launcher shows before anything is typed.
//!
//! Spec §4: an empty box is a **board**, not a query -- the newest items
//! across every kind (no lists since #2423, spec #2419). Answering it with the
//! search statement would be a full-corpus scan that returns nothing, which is
//! why [`crate::Searcher::search`] refuses a query with neither text nor a
//! filter and points here instead.
//!
//! # Why `recent` is not `order by item_updated_at desc limit 20`
//!
//! Because migration `0002` indexes `(kind, item_updated_at desc)` and
//! `(source_id, item_updated_at desc)` -- **not** `item_updated_at` alone. The
//! naive form has no index to walk, so it sorts the whole mirror on every
//! `⌘K`. Reading the newest per kind through the compound index and merging is
//! index-backed and bounded, and `tests/it/not_searchable.rs` asserts the
//! plan rather than trusting the comment: a later "small refactor" that turns
//! the board into a sequential scan fails there.
//!
//! # What the board promises, and what it does not
//!
//! It promises the newest `limit` items the launcher can find, ordered newest
//! first. It does **not** promise every kind a slot: a kind that genuinely
//! holds the twenty newest items owns the board, because that is what
//! "recent" means. Fetching `limit` rows *per kind* is what makes the read
//! index-backed and bounded, not a fairness device.
//!
//! # A kind its source keeps out of search
//!
//! An item of a kind its source declares not searchable (#3050, migration
//! `0116`) is not on the board either (#3065): the launcher never offers it.
//! The board reads each kind's rows newest first off the first-letter
//! index's empty start (`sync.item_initial` at `initial = ''`, migration
//! `0095`), which holds a row for every item the launcher can find and none
//! for such an item. So a kind kept out in every source that holds it is
//! not in the kinds read, and a kind kept out in one source and not in
//! another walks the rows of the other alone: no walk reads a row it leaves
//! out. Until bring-up's fill has given every item its row
//! (`sync.item_initial_whole`), the board reads the mirror's own index as it
//! did and leaves such an item out row by row.

use chrono::{DateTime, Utc};

use crate::SearchError;
use crate::types::EntityRow;

/// How many items the board shows.
pub const RECENT_LIMIT: u32 = 20;

/// The newest items of every kind the mirror holds, newest first, while the
/// first-letter index is not yet whole ([`RECENT_NAMED_SQL`] after).
///
/// `$1` is the kinds to read, `$2` the limit, `$3` the declarations each
/// row's path line reads its parent through (#596). `limit $2` appears twice on
/// purpose: once inside the lateral, so no kind's branch is unbounded, and once
/// outside, so the merge is too.
///
/// Live rows only, as `sync.live_item` means it, read from `sync.item` with
/// [`knobas_core::live_by_key!`]: each kind's branch walks
/// `item_kind_updated_idx` newest first and probes liveness for the rows it
/// walks, which is about twenty. Through the view, on tables never analyzed,
/// the branch was planned from `knobas.entity` instead, a probe into
/// `sync.item` per entity per kind: 300 ms of `launcher_home`'s 387 on the
/// probe's 22,000 items at `7818d65b` (#778; #777 read 748 with the seeded
/// Gitea synced too).
///
/// The columns are named rather than `select *`ed -- `sync.live_item` carries a
/// `tsvector` and reading one into a `FromRow` struct panics at runtime
/// (interfaces §1).
macro_rules! recent_sql {
    ($prefix:literal) => {
        recent_rows_sql!(
            $prefix,
            "from sync.item i\n       where i.kind = k.kind\n",
            // An item of a kind its source keeps out of search, row by row:
            // read only until the first-letter index is whole (#3065).
            "         and sync.searchable(i.source_id, i.kind)
       order by i.item_updated_at desc nulls last, i.entity_id\n"
        )
    };
}

/// The board's newest of each kind in `$1`, at most `$2` of each and of
/// all, its path line and state chip read under the declarations `$3`:
/// each kind's walk is `$from` (which binds `i`, the item, and `k.kind`),
/// its live rows only, then `$then`. [`RECENT_SQL`]'s and
/// [`RECENT_NAMED_SQL`]'s one shape.
macro_rules! recent_rows_sql {
    ($prefix:literal, $from:literal, $then:literal) => {
        concat!(
            $prefix,
            "select s.entity_id, s.kind, s.source_id, s.title,\n",
            "       s.item_updated_at as updated_at, s.synced_at, s.path, s.state, s.key_cell as cell\n",
            "  from unnest($1::text[]) as k(kind)\n",
            "  cross join lateral (\n",
            "      select i.entity_id, i.kind, i.source_id, i.title,\n",
            "             i.item_updated_at, i.synced_at, i.key_cell,\n",
            "             ",
            $crate::mirror_path!("$3"),
            " as path,\n",
            "             ",
            $crate::mirror_state!("$3"),
            " as state\n",
            "        ",
            $from,
            "         and ",
            knobas_core::live_by_key!("i"),
            "\n",
            $then,
            "       limit $2\n",
            "  ) s\n",
            " order by s.item_updated_at desc nulls last, s.entity_id\n",
            " limit $2\n"
        )
    };
}

const RECENT_SQL: &str = recent_sql!("");

/// [`RECENT_SQL`] off the empty start of the first-letter index
/// (`item_initial_newest_idx`, migration `0095`), which holds no row of an
/// item the launcher cannot find (#3065): each kind's rows newest first,
/// each read in `sync.item` by its key. `$1`, `$2` and `$3` as there.
macro_rules! recent_named_sql {
    ($prefix:literal) => {
        recent_rows_sql!(
            $prefix,
            "from sync.item_initial x\n        join sync.item i on i.entity_id = x.entity_id\n       where x.initial = '' and x.kind = k.kind\n",
            "       order by x.leads desc, x.item_updated_at desc nulls last, x.entity_id\n"
        )
    };
}

const RECENT_NAMED_SQL: &str = recent_named_sql!("");

/// Whether every item has its rows in the first-letter index (migration
/// `0095`): the board reads it then.
const NAMED_WHOLE_SQL: &str = "select exists (select from sync.item_initial_whole)";

/// The board's newest-of-each-kind statement once the first-letter index is
/// whole, for a plan test: `$1` the kinds, `$2` the limit, `$3` the
/// declarations.
#[doc(hidden)]
#[must_use]
pub fn planned_recent() -> &'static str {
    RECENT_NAMED_SQL
}

/// The same statement, planned rather than run.
///
/// `analyze false` so it is a plan and not an execution, `costs false` so the
/// output is stable enough to assert on.
#[cfg(any(test, feature = "test-util"))]
const EXPLAIN_RECENT_SQL: &str = recent_named_sql!("explain (analyze false, costs false)\n");

/// Which kinds to read the newest of.
///
/// Read from the **mirror**, not from the kind catalog, and deliberately so.
/// The catalog says what the compiled-in adapters *declare*; the board shows
/// what the mirror *holds*. Those differ in both directions: a declared kind
/// with no rows contributes nothing to the board (so consulting the catalog
/// buys nothing), and a kind the catalog does not declare -- an adapter since
/// removed, a source the user disabled, a mirror older than the build -- still
/// has items the user can open, so leaving it out would be a board missing
/// rows.
///
/// # Why this is not `select distinct kind`
///
/// Because PostgreSQL has no loose index scan, and `select distinct kind from
/// sync.item` therefore plans as `HashAggregate → Seq Scan on item` -- a full
/// scan of the mirror, on the board's path, growing with the corpus. This is
/// the classic recursive emulation: start at the first key, then repeatedly ask
/// the index for the next one strictly greater. `item_kind_updated_idx` leads
/// with `kind`, so every step is an `Index Only Scan` and the whole read is
/// O(distinct kinds), flat in corpus size.
///
/// Measured at 3 200 rows, `analyze`d: 47 buffers / 0.31 ms for the `distinct`
/// against 16 buffers / 0.07 ms for this -- and only the first of those two
/// numbers grows. The cost was never the point; the *claim* was. This module's
/// whole stated rationale is that the board is index-backed, and a comment
/// asserting that above a sequential scan is worth less than no comment.
///
/// `sync.item` rather than `sync.live_item`: the view's join to
/// `knobas.entity` is what would cost the index-only scan its "only", and a
/// kind whose every row is tombstoned merely buys one lateral probe that
/// returns nothing.
macro_rules! recent_kinds_sql {
    ($prefix:literal) => {
        concat!(
            $prefix,
            "with recursive k as (\n",
            "    (select kind from sync.item order by kind limit 1)\n",
            "  union all\n",
            "    select (select i.kind from sync.item i\n",
            "              where i.kind > k.kind order by i.kind limit 1)\n",
            "      from k where k.kind is not null\n",
            ")\n",
            "select kind from k where kind is not null\n"
        )
    };
}

const RECENT_KINDS_SQL: &str = recent_kinds_sql!("");

/// [`RECENT_KINDS_SQL`] off the first-letter index's empty start, the same
/// loose scan (`item_initial_newest_idx` leads with `initial` and `kind`):
/// the kinds of the items the launcher can find, so a kind kept out of
/// search in every source that holds it is not read (#3065).
macro_rules! recent_named_kinds_sql {
    ($prefix:literal) => {
        concat!(
            $prefix,
            "with recursive k as (\n",
            "    (select x.kind from sync.item_initial x\n",
            "      where x.initial = '' order by x.kind limit 1)\n",
            "  union all\n",
            "    select (select x.kind from sync.item_initial x\n",
            "              where x.initial = '' and x.kind > k.kind order by x.kind limit 1)\n",
            "      from k where k.kind is not null\n",
            ")\n",
            "select kind from k where kind is not null\n"
        )
    };
}

const RECENT_NAMED_KINDS_SQL: &str = recent_named_kinds_sql!("");

#[cfg(any(test, feature = "test-util"))]
const EXPLAIN_RECENT_KINDS_SQL: &str =
    recent_named_kinds_sql!("explain (analyze false, costs false)\n");

/// What an empty box answers with (interfaces §2.4).
///
/// The IPC `LauncherHome` adds `sources` and `pending_writes` on top of this
/// (open question **E-Q5**); those belong to streams F and G, and neither is
/// this crate's to read.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct LauncherBoard {
    /// What the reader favourited, in that order (#2428,
    /// [`crate::favourites`]): entities and saved lists, one block.
    pub favourites: Vec<EntityRow>,
    pub recent: Vec<EntityRow>,
}

/// One row of [`RECENT_SQL`], before it becomes an [`EntityRow`].
///
/// A struct of its own rather than a `FromRow` on the IPC type: the wire shape
/// is a contract and the column names are a query's business, and tying them
/// together means a renamed column is a renamed JSON field.
#[derive(sqlx::FromRow)]
struct RecentRow {
    entity_id: String,
    kind: String,
    source_id: String,
    title: String,
    updated_at: Option<DateTime<Utc>>,
    synced_at: DateTime<Utc>,
    /// Where the row sits inside its source (#284, #596); null for a record
    /// whose kind declares no parent or whose declared parent misses (#646).
    path: Option<String>,
    /// The row's state chip (#666); null for a kind that declares none.
    state: Option<sqlx::types::Json<knobas_core::payload::StateChip>>,
    /// The key cell (#2452), `sync.item.key_cell`.
    cell: Option<String>,
}

/// The newest items across every kind the mirror holds.
///
/// # Errors
///
/// [`SearchError::Db`] if either read fails.
pub async fn recent(
    pool: &sqlx::PgPool,
    limit: u32,
    declarations: &knobas_core::payload::Declarations,
) -> Result<Vec<EntityRow>, SearchError> {
    // No runs, commits or Jira views' mirror rows, and pipelines under the
    // shell's word (#2422, `crate::frames`): the kinds left out are never
    // read, so they cannot crowd the newest rows off the board either.
    let frames = crate::frames::LauncherFrames::of(declarations);
    let board = Board::now(pool).await?;
    let kinds: Vec<String> = board
        .kinds(pool)
        .await?
        .into_iter()
        .filter(|kind| !frames.leaves_out(kind))
        .collect();
    let rows = sqlx::query_as::<_, RecentRow>(board.rows)
        .bind(&kinds)
        .bind(i64::from(limit))
        .bind(declarations.as_param())
        .fetch_all(pool)
        .await?;
    Ok(rows
        .into_iter()
        .map(|row| EntityRow {
            entity_id: row.entity_id,
            kind: frames.answered_as(&row.kind).to_owned(),
            source_id: row.source_id,
            title: row.title,
            updated_at: row.updated_at,
            synced_at: row.synced_at,
            path: row.path,
            state: row.state.map(|chip| chip.0),
            cell: row.cell,
        })
        .collect())
}

/// The plans `recent` runs under, for the test that keeps it index-backed.
///
/// **Both** statements, and that is the whole point of the helper's shape.
/// [`recent`] runs [`RECENT_NAMED_KINDS_SQL`] and then [`RECENT_NAMED_SQL`]; a probe that
/// explained only the second would report "no sequential scan" while the board
/// sequentially scanned the mirror in the statement it did not look at. That is
/// exactly what this helper did in review round 1, and a mutation reverting the
/// kinds read to `select distinct` left every home test green -- a detector
/// that was sound but scoped to half of what it claimed to cover.
///
/// # Errors
///
/// [`SearchError::Db`] if either plan cannot be read.
#[cfg(any(test, feature = "test-util"))]
pub async fn explain_recent(pool: &sqlx::PgPool, limit: u32) -> Result<String, SearchError> {
    let kinds_plan: Vec<String> = sqlx::query_scalar(EXPLAIN_RECENT_KINDS_SQL)
        .fetch_all(pool)
        .await?;
    let kinds = Board::NAMED.kinds(pool).await?;
    // The declarations are a bound value the path line reads per returned
    // row, never a table: what they say cannot move the plan's scans.
    let rows_plan: Vec<String> = sqlx::query_scalar(EXPLAIN_RECENT_SQL)
        .bind(&kinds)
        .bind(i64::from(limit))
        .bind(knobas_core::payload::Declarations::empty().as_param())
        .fetch_all(pool)
        .await?;
    Ok(format!(
        "-- kinds --\n{}\n-- rows --\n{}",
        kinds_plan.join("\n"),
        rows_plan.join("\n")
    ))
}

/// The board's two statements, the kinds it walks and its rows: off the
/// first-letter index's empty start where that index is whole, which holds
/// no item the launcher cannot find (#3065), else off the mirror's own.
#[derive(Clone, Copy)]
struct Board {
    kinds: &'static str,
    rows: &'static str,
}

impl Board {
    const NAMED: Board = Board {
        kinds: RECENT_NAMED_KINDS_SQL,
        rows: RECENT_NAMED_SQL,
    };
    const MIRROR: Board = Board {
        kinds: RECENT_KINDS_SQL,
        rows: RECENT_SQL,
    };

    /// The statements the board reads now ([`NAMED_WHOLE_SQL`]).
    async fn now(pool: &sqlx::PgPool) -> Result<Board, SearchError> {
        let named: bool = sqlx::query_scalar(NAMED_WHOLE_SQL).fetch_one(pool).await?;
        Ok(if named { Self::NAMED } else { Self::MIRROR })
    }

    /// The kinds it walks.
    async fn kinds(self, pool: &sqlx::PgPool) -> Result<Vec<String>, SearchError> {
        Ok(sqlx::query_scalar::<_, String>(self.kinds)
            .fetch_all(pool)
            .await?)
    }
}

/// The kinds [`recent`] walks now, for a test (#3065).
///
/// # Errors
///
/// [`SearchError::Db`] if a read fails.
#[cfg(any(test, feature = "test-util"))]
pub async fn kinds_walked(pool: &sqlx::PgPool) -> Result<Vec<String>, SearchError> {
    Board::now(pool).await?.kinds(pool).await
}
