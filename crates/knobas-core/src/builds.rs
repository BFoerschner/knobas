//! The Builds frame's mirror reads (ADR-0022, #848; moved here by #1318,
//! spec #1303): the pipelines, the runs of a pipeline, the commits a run
//! names, the frame-kinds CTE and the run columns, beside the entity list
//! read ([`crate::entity_list`]). Since #1870 also the pins' write, *This
//! job*'s pipelines and the rule that links a run to its commit
//! ([`link_commits`]).
//!
//! What needs an adapter stays in the app crate: a run's log, tests,
//! artifacts and chain, a pipeline's settings and older runs, and the live
//! read that tells two mirrored commits of one sha apart (#1144), whose
//! answer [`link_commits`] takes. So do the declarations and the configured
//! identity, which every read here takes as a parameter.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use sqlx::{PgPool, Row};

use crate::CoreError;
use crate::entity::EntityRef;

/// One run of a pipeline, as the Builds view draws it (#848): every field
/// read through the run kind's declared paths (ADR-0007), and nothing else.
///
/// `started` and `finished` are the declared ISO 8601 instants, basic or
/// extended (`crate::payload::parse_instant`); a run in flight has no
/// `finished`, a queued one neither. `duration_seconds` is the one from the
/// other, only where both are read.
///
/// On the wire `started` and `finished` are RFC 3339, `None` while queued or in
/// flight.
#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
#[cfg_attr(feature = "test-util", derive(serde::Deserialize))]
#[ts(export_to = "entity.ts")]
pub struct RunRow {
    pub entity_id: String,
    /// The run's number in the source's own spelling; a queued TeamCity
    /// build has none yet.
    pub number: Option<String>,
    /// The declared state chip (#666): its text in the source's word and the
    /// tone the shell draws it in.
    pub state: Option<crate::payload::StateChip>,
    pub branch: Option<String>,
    pub started: Option<DateTime<Utc>>,
    pub finished: Option<DateTime<Utc>>,
    /// Whole seconds, only where both instants were read.
    pub duration_seconds: Option<i64>,
    /// The source's own timestamp for the row, what runs are ordered by.
    pub updated_at: Option<DateTime<Utc>>,
    pub web_url: Option<String>,
    /// How the run was started (#961): the declared `trigger`, in the
    /// shell's words.
    ///
    /// `None` where the declaration misses.
    pub trigger: Option<crate::payload::Trigger>,
    /// Who started it, as the source spells the account: the declared
    /// `started_by`. A run a change or a schedule started has none.
    pub started_by: Option<String>,
    /// Whether `started_by` is one of the configured usernames, the identity
    /// behind `@me` (*Started by me*, *you*).
    pub started_by_me: bool,
    /// The commit it built: the first of the declared `revision`s (#710), a
    /// full sha.
    pub revision: Option<String>,
    /// The mirrored commit `revision` names (#1004): the live item of kind
    /// `commit` whose declared `commit` is that sha, what the run page's
    /// *Commit* opens. `None` where the mirror holds no such commit.
    pub commit_id: Option<String>,
    /// The machine it ran on: the declared `agent` (#1004). A queued run has
    /// none.
    pub agent: Option<String>,
    /// What it is doing now, in the source's words: the declared
    /// `current_step` (#1004). Only a run in flight has one.
    pub current_step: Option<String>,
    /// Its test summary (#1448, R-9.6): the declared `tests_failed`,
    /// `tests_passed` and `tests_ignored`. `None` for a run that ran no
    /// tests, which declares none of the three.
    pub tests: Option<TestSummary>,
}

/// A run's test summary (#1448): how many tests failed, passed and were
/// ignored. A count the run's record leaves out while another reads is
/// zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[cfg_attr(feature = "test-util", derive(serde::Deserialize))]
#[ts(export_to = "entity.ts")]
pub struct TestSummary {
    pub failed: i64,
    pub passed: i64,
    pub ignored: i64,
}

/// One pipeline in the Builds list (R-9.4a, #848).
///
/// `source_name` is the configured source's display name: the one place the
/// source's word appears, in the list's header line (ADR-0022). `recent` is
/// its last runs newest first, at most [`PIPELINE_RECENT`]: the strip, the
/// latest time, and whether the latest run failed.
#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
#[cfg_attr(feature = "test-util", derive(serde::Deserialize))]
#[ts(export_to = "entity.ts")]
pub struct PipelineRow {
    pub entity_id: String,
    pub source_id: String,
    pub source_name: String,
    pub name: String,
    pub group: Option<String>,
    /// The chain of groups it sits in, outermost first (#849): the declared
    /// `group_path`. Empty where the source declares none or the record
    /// carries none; the list then draws it under its `group`.
    pub path: Vec<String>,
    /// Whether the reader pinned it (#849): knobas-local, never the
    /// source's ([`PINS_SETTING`]).
    pub pinned: bool,
    pub web_url: Option<String>,
    pub recent: Vec<RunRow>,
}

/// One pipeline as the Builds rail draws it (#2571): a [`PipelineRow`]
/// without its strip, which the rail has not drawn since 2026-11-13. The
/// whole list was 571 KB at Björn's scale, most of it the twelve runs of
/// every pipeline.
///
/// `recent` is the runs the rail reads, newest first by when each was made
/// (started, else the source's own time; the front's `runMade`): the latest
/// of its last [`PIPELINE_RECENT`] (its glyph, its time, *Failing*), then
/// every other one of them still in flight (*Running*). `commits` is the
/// mirrored commits those twelve built, each once, newest first: what *By
/// repository* groups it by. What the rail's right-click counts is the
/// counts' (`crate::run_read::RUN_COUNTS`, #2630), not the list's.
#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
#[cfg_attr(feature = "test-util", derive(serde::Deserialize))]
#[ts(export_to = "entity.ts")]
pub struct RailPipeline {
    pub entity_id: String,
    pub source_id: String,
    pub source_name: String,
    pub name: String,
    pub group: Option<String>,
    /// The chain of groups it sits in, outermost first, as [`PipelineRow::path`].
    pub path: Vec<String>,
    pub pinned: bool,
    pub web_url: Option<String>,
    pub recent: Vec<RunRow>,
    pub commits: Vec<String>,
}

impl From<PipelineRow> for RailPipeline {
    /// The row's runs as the rail reads them; its `commit_id`s already
    /// linked, so `commits` names what they name. The window's twin,
    /// `railRuns` in `app/src/lib/tf/builds/builds.ts`, lays a run's refresh
    /// the same way; `app/src/lib/tf/builds/rail-twin.json` holds both.
    fn from(row: PipelineRow) -> Self {
        // When a run counts as made, to the millisecond as the front parses
        // it; a run with neither instant is the oldest (`Option`'s `None`).
        let made = |run: &RunRow| {
            run.started
                .or(run.updated_at)
                .map(|at| at.timestamp_millis())
        };
        let mut runs = row.recent;
        // Stable: equals keep the read's order, as the front's sort does.
        runs.sort_by_key(|run| std::cmp::Reverse(made(run)));
        let mut commits: Vec<String> = Vec::new();
        for id in runs.iter().filter_map(|run| run.commit_id.as_ref()) {
            if !commits.contains(id) {
                commits.push(id.clone());
            }
        }
        let mut runs = runs.into_iter();
        let recent = runs
            .next()
            .into_iter()
            .chain(runs.filter(|run| run.started.is_some() && run.finished.is_none()))
            .collect();
        Self {
            entity_id: row.entity_id,
            source_id: row.source_id,
            source_name: row.source_name,
            name: row.name,
            group: row.group,
            path: row.path,
            pinned: row.pinned,
            web_url: row.web_url,
            recent,
            commits,
        }
    }
}

/// One run in Builds' *Recent* (2026-11-25): the run as a pipeline's runs
/// draw it, and the id of the pipeline it sits under, which
/// [`RecentRuns::pipelines`] names.
#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
#[cfg_attr(feature = "test-util", derive(serde::Deserialize))]
#[ts(export_to = "entity.ts")]
pub struct RecentRun {
    pub pipeline_id: String,
    pub run: RunRow,
}

/// A pipeline as *Recent* names it beside its runs: its name, its chain of
/// groups and its source, as the Builds list names it ([`PipelineRow`]).
#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
#[cfg_attr(feature = "test-util", derive(serde::Deserialize))]
#[ts(export_to = "entity.ts")]
pub struct RecentPipeline {
    pub entity_id: String,
    pub source_id: String,
    pub source_name: String,
    pub name: String,
    pub group: Option<String>,
    /// The chain of groups it sits in, outermost first, as [`PipelineRow::path`].
    pub path: Vec<String>,
}

/// Where a page of *Recent* ends: its last run's stored instant, in the
/// database's own spelling, and its id. Handed back as it came to read the
/// next page; nothing else reads it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct RecentCursor {
    pub made: String,
    pub entity_id: String,
}

/// What *Recent* asks for beyond its page: every field empty asks for every run.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct RecentFilter {
    /// The sources, by id; empty for every CI source.
    #[serde(default)]
    pub sources: Vec<String>,
    /// The results the Runs filter's chips name (`Failed`, `Running`,
    /// `Queued`, `Passed`); empty for any.
    #[serde(default)]
    pub results: Vec<String>,
    /// Only the runs the reader started (*Mine*).
    #[serde(default)]
    pub mine: bool,
    /// Only the runs built on these branches (*This job*); `None` for any.
    #[serde(default)]
    pub branches: Option<Vec<String>>,
    /// Only the runs of these pipelines, by entity id (#2570: a folder's
    /// scope); empty for every pipeline. Ids and not a folder's path, because
    /// *By repository*'s folders are not the source's.
    #[serde(default)]
    pub pipelines: Vec<String>,
}

/// A page of *Recent*: its runs newest first, the pipelines they sit under,
/// and where the next page starts, `None` once the mirror holds no more.
#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
#[cfg_attr(feature = "test-util", derive(serde::Deserialize))]
#[ts(export_to = "entity.ts")]
pub struct RecentRuns {
    pub runs: Vec<RecentRun>,
    pub pipelines: Vec<RecentPipeline>,
    pub next: Option<RecentCursor>,
}

/// How many runs a page of *Recent* answers when the caller names no cap.
pub const RECENT_PAGE: u32 = 200;

/// The most a page of *Recent* answers, whatever the caller asks.
const RECENT_PAGE_MAX: u32 = 1_000;

/// The `knobas.setting` key holding the pinned pipelines (#849, R-9.3): a
/// JSON array of entity ids. In `knobas.setting` rather than a table of its
/// own, for the reason the clones root is (`0002`, comment 6): a short list
/// of app-level state with no other home. [`PIPELINES`] spells it as a
/// literal, and `the_pins_are_read_by_their_constant` holds the two together.
pub const PINS_SETTING: &str = "builds.pins";

/// How many runs a pipeline row carries: the strip of the last twelve.
pub const PIPELINE_RECENT: i64 = 12;

/// How many runs `pipeline_runs` answers when the caller names no cap.
const PIPELINE_RUNS: i64 = 100;

/// The (source, kind) pairs the declarations put in the Builds frame, with
/// their part: `pipeline` or `run`. `$1` is the declarations. Read once a
/// statement, so the live corpus is joined on its `(source_id, kind)` rather
/// than every row's declaration being looked up.
///
/// Exported at the crate root so a statement spells it `crate::frame_kinds_cte!()`
/// inside a `concat!`; [`JOB_PIPELINES`] joins the frame's kinds too, as
/// `frame_kinds_cte!(materialized)`: a statement that reads `frames` once gets
/// it inlined otherwise, and on tables never analyzed the planner then cannot
/// count it (#2192). `(@body)` is the shared text, not for callers.
#[macro_export]
macro_rules! frame_kinds_cte {
    () => {
        concat!("frames as ", $crate::frame_kinds_cte!(@body))
    };
    // Kept as a table of its own whatever the statement reads it by, for a
    // statement that reads it once and must not have it inlined (#2192).
    (materialized) => {
        concat!("frames as materialized ", $crate::frame_kinds_cte!(@body))
    };
    (@body) => {
        $crate::bound_frame_kinds!("$1", "'pipeline', 'run'")
    };
}

/// The kinds the bound declarations `$decl` frame one of `$frames` (SQL
/// string literals, comma-separated), as a table expression `(source_id,
/// kind, frame)`, one row a source and kind: the one walk over bound
/// declarations that [`frame_kinds_cte!`] and [`run_kinds!`] both read (the
/// final whole-branch review of #2638, finding 11). A declaration that is no
/// object, at either level, frames nothing. Not for callers outside the
/// two.
#[doc(hidden)]
#[macro_export]
macro_rules! bound_frame_kinds {
    ($decl:literal, $frames:literal) => {
        concat!(
            "(select s.key as source_id, k.key as kind, k.value->>'frame' as frame
    from jsonb_each(case when jsonb_typeof(",
            $decl,
            "::jsonb) = 'object' then ",
            $decl,
            "::jsonb else '{}'::jsonb end) s
    cross join lateral jsonb_each(case when jsonb_typeof(s.value) = 'object' then s.value else '{}'::jsonb end) k
   where jsonb_typeof(k.value) = 'object' and k.value->>'frame' in (",
            $frames,
            "))"
        )
    };
}

/// The kinds the declarations `$decl` frame a run, as `(source_id, kind)`, one
/// row a source and kind: how the shell finds a source's runs wherever it
/// reads them by kind (#2706), as the CI role does (`KindOf::Frame(Frame::Run)`
/// in `knobas_source::role`), so an adapter may call its runs anything
/// (TeamCity `build`, the fixture adapter `run`). A table expression; the
/// Inbox's failed-build rule, the room signals and their `has:` walk read it
/// as a materialized CTE, a few rows a statement.
#[macro_export]
macro_rules! run_kinds {
    ($decl:literal) => {
        concat!(
            "(select rk.source_id, rk.kind from ",
            $crate::bound_frame_kinds!($decl, "'run'"),
            " rk)"
        )
    };
}

/// Whether the row `$row` is a run, inside a statement that holds the run
/// kinds as the CTE `runs`, `(source_id, kind)` (#2706): [`run_kinds!`] over
/// bound declarations, or [`crate::stored_frame_kinds!`] of `'run'` where a
/// statement binds none (`suggest.rs`' build-parameters rule). Its kind is
/// tested against the run kinds' names first, an array computed once a
/// statement, so a scan of
/// `sync.item` stays an index scan of those kinds (`item_kind_updated_idx`)
/// as it was under `kind = 'build'`; then the pair, since another source may
/// call a kind that is not its run by the same name. A semi-join alone left
/// the planner scanning every item and resolving each one's state before the
/// join (the Inbox's stream 28 to 96 ms and `has:failing-build` 32 to 207 ms
/// on Björn's scale database).
#[macro_export]
macro_rules! is_run {
    ($row:literal) => {
        $crate::in_frame_kinds!($row, "runs")
    };
}

/// Whether the row `$row` is of one of the `(source_id, kind)` pairs the CTE
/// `$cte` holds, spelled for the planner as [`is_run!`] explains: its kind
/// against the CTE's kind names first, an array computed once a statement,
/// so a scan of `sync.item` stays on its kind index, then the pair. The one
/// spelling of that trick (the final whole-branch review of #2638, finding
/// 11); [`crate::link_set_member_fits!`] carries it inside a member's case.
#[doc(hidden)]
#[macro_export]
macro_rules! in_frame_kinds {
    ($row:literal, $cte:literal) => {
        concat!(
            "(",
            $row,
            ".kind = any(array(select fk.kind from ",
            $cte,
            " fk)) and (",
            $row,
            ".source_id, ",
            $row,
            ".kind) in (select fk.source_id, fk.kind from ",
            $cte,
            " fk))"
        )
    };
}

/// A run's columns, the row alias `i` and the declarations `$1`: each from the
/// run's stored row (`sync.item_run`, migration `0088`, joined as `ru` by
/// [`crate::run_join!`]) where it has one, and walked out of its payload
/// through its kind's declarations where it has none: the same answer, since a
/// row is read only under the declarations the statement binds. A statement that reads it holds
/// [`crate::run_keys!`] among its CTEs and the join after its `i`.
macro_rules! stored_run_columns {
    () => {
        concat!(
            "i.entity_id, i.source_id, i.web_url, i.item_updated_at, ",
            crate::row_or!("ru", "pkey", crate::declared_string!("$1", "pipeline")),
            " as pkey, ",
            crate::row_or!("ru", "number", crate::declared_string!("$1", "number")),
            " as number, ",
            crate::row_or!("ru", "state", crate::declared_state!("$1")),
            " as state, ",
            crate::row_or!("ru", "branch", crate::declared_string!("$1", "branch")),
            " as branch, ",
            crate::row_or!("ru", "started", crate::declared_string!("$1", "started")),
            " as started, ",
            crate::row_or!("ru", "finished", crate::declared_string!("$1", "finished")),
            " as finished, ",
            crate::row_or!("ru", "trig", crate::declared_trigger!("$1")),
            " as trig, ",
            crate::row_or!(
                "ru",
                "started_by",
                crate::declared_string!("$1", "started_by")
            ),
            " as started_by, ",
            crate::row_or!("ru", "agent", crate::declared_string!("$1", "agent")),
            " as agent, ",
            crate::row_or!(
                "ru",
                "current_step",
                crate::declared_string!("$1", "current_step")
            ),
            " as current_step, ",
            crate::row_or!(
                "ru",
                "tests_failed",
                crate::declared_integer!("$1", "tests_failed")
            ),
            " as tests_failed, ",
            crate::row_or!(
                "ru",
                "tests_passed",
                crate::declared_integer!("$1", "tests_passed")
            ),
            " as tests_passed, ",
            crate::row_or!(
                "ru",
                "tests_ignored",
                crate::declared_integer!("$1", "tests_ignored")
            ),
            " as tests_ignored, ",
            crate::row_or!(
                "ru",
                "revision",
                "(select l.value from ",
                crate::declared_list!("$1", "revision"),
                " l limit 1)"
            ),
            " as revision"
        )
    };
}

/// A run of `r` (the alias [`stored_run_columns!`] reads into) as one jsonb object in
/// [`RawRun`]'s fields: what a pipeline's runs are aggregated into.
macro_rules! run_object {
    () => {
        "jsonb_build_object(
           'entity_id', r.entity_id, 'number', r.number, 'state', r.state,
           'branch', r.branch, 'started', r.started, 'finished', r.finished,
           'updated_at', r.item_updated_at, 'web_url', r.web_url,
           'trigger', r.trig, 'started_by', r.started_by,
           'agent', r.agent, 'current_step', r.current_step,
           'tests_failed', r.tests_failed, 'tests_passed', r.tests_passed,
           'tests_ignored', r.tests_ignored,
           'revision', r.revision)"
    };
}

/// A pipeline item `i`'s declared chain of groups (#849), in order, as a jsonb
/// array of names; the declarations are `$1`. One candidate is what a source
/// declares; a second's names would follow the first's.
macro_rules! pipeline_path {
    () => {
        concat!(
            "(select coalesce(jsonb_agg(btrim(e.elem #>> c.entry_segs) order by e.ord), '[]'::jsonb) from ",
            crate::declared_list_candidates!("$1", "group_path"),
            " c cross join lateral jsonb_array_elements(
             case when jsonb_typeof(i.payload #> c.at_segs) = 'array'
                  then i.payload #> c.at_segs else '[]'::jsonb end) with ordinality as e(elem, ord)
           where jsonb_typeof(e.elem #> c.entry_segs) = 'string'
             and nullif(btrim(e.elem #>> c.entry_segs), '') is not null)"
        )
    };
}

/// A pipeline's newest live runs, by the stored rows (#2185, migration
/// `0062`): `sync.item_pipeline` keeps each run's declared `pipeline` as the
/// database writes the run, and `item_pipeline_runs_idx` holds one
/// pipeline's runs in the order every reader draws them, so the newest `n`
/// are the head of one index range whatever the source's history holds. The
/// outer row is `$pipeline` with `source_id`, `pkey` and `adapter_kind` (the
/// source's configured adapter, which the stored rows are matched to); a
/// tombstoned run's row is passed over inside the range.
///
/// Exported at the crate root, as [`frame_kinds_cte!`] is, so the app's
/// link-set member rows read a pipeline's newest run by the same range.
#[macro_export]
macro_rules! newest_runs {
    ($pipeline:literal, $limit:literal) => {
        concat!(
            "(select ip.entity_id from sync.item_pipeline ip
       where ip.source_id = ",
            $pipeline,
            ".source_id and ip.pkey = ",
            $pipeline,
            ".pkey and ip.adapter_kind = ",
            $pipeline,
            ".adapter_kind
         and exists (select 1 from knobas.entity e
                      where e.id = ip.entity_id and e.deleted_at is null)
       order by ip.at desc nulls last, ip.entity_id desc
       limit ",
            $limit,
            ")"
        )
    };
}

/// Every live pipeline, by name, each with its last [`PIPELINE_RECENT`] runs
/// as a jsonb array newest first. A run sits under the pipeline of its own
/// source whose declared `pipeline` equals its own; a pipeline whose name or
/// identity misses is not drawn. Runs are ordered by the source's own
/// timestamp, newest first. `$3` is the CI role's fillers (#1295): a
/// pipeline of any other source is not drawn, and a run is drawn only under
/// a drawn pipeline.
///
/// Each pipeline's runs are the head of its range of the stored rows
/// (`newest_runs!`, #2185), and only those are read through every
/// declaration. Before #2160 the runs were re-derived for every pipeline,
/// pipelines × runs (2.5 s at 130 × 3,000); #2160 ranked every run once on
/// its derived `pipeline` (140 ms, growing with the runs); the stored rows
/// make it the pipelines × twelve, whatever TeamCity's history holds. No
/// read of the whole history: the unread failures #2543 named here, about
/// 3.5 µs a run, went with #2630 once the counts gave the rail's right-click
/// its N (`crate::run_read::RUN_COUNTS`). The pipelines are `materialized` and read once: inlined, a pipeline's
/// declarations were read for every pair of pipelines the final join
/// compared (1.35 s against 0.59 s at 400 × 30,000).
///
/// Public so the app's `tests/it/builds_list_plan.rs` can read its plan.
pub const PIPELINES: &str = concat!(
    "with ",
    frame_kinds_cte!(),
    ", ",
    crate::run_keys!("$1"),
    ",
p as materialized (
  select i.entity_id, i.source_id, i.web_url, coalesce(c.display_name, i.source_id) as source_name,
         c.kind as adapter_kind, ",
    crate::declared_string!("$1", "name"),
    " as name, ",
    crate::declared_string!("$1", "group"),
    " as grp, ",
    crate::declared_string!("$1", "pipeline"),
    " as pkey,
         ",
    pipeline_path!(),
    " as path
    from frames f
    join sync.live_item i on i.source_id = f.source_id and i.kind = f.kind
    left join knobas.source_config c on c.id = i.source_id
   where f.frame = 'pipeline' and i.source_id = any($3::text[])
),
pins as (
  select jsonb_array_elements_text(value) as id
    from knobas.setting
   where key = 'builds.pins' and jsonb_typeof(value) = 'array'
),
r as materialized (
  select p.entity_id as pipeline, ",
    stored_run_columns!(),
    "
    from p
    cross join lateral ",
    crate::newest_runs!("p", "$2"),
    " k
    join sync.item i on i.entity_id = k.entity_id",
    crate::run_join!("ru", "i"),
    "
   where p.pkey is not null and p.name is not null
),
recent as materialized (
  select r.pipeline, jsonb_agg(",
    run_object!(),
    "
           order by r.item_updated_at desc nulls last, r.entity_id desc) as runs
    from r
   group by r.pipeline
)
select p.entity_id, p.source_id, p.source_name, p.name, p.grp, p.web_url, p.path,
       exists (select 1 from pins where pins.id = p.entity_id) as pinned,
       coalesce(rc.runs, '[]'::jsonb) as recent
  from p
  left join recent rc on rc.pipeline = p.entity_id
 where p.pkey is not null and p.name is not null
 order by lower(p.name), p.entity_id
"
);

/// One pipeline that builds a repository, for the repository's Builds tab
/// (the repo-builds pass, 2026-11-13, `mockups/builds/repo-builds.md`): the
/// pipeline as the Builds list names it, and its newest run on each branch
/// among the runs that built one of the repository's mirrored commits.
///
/// `latest` holds one run per branch, newest first; the branch is as the run
/// spells it, so `refs/heads/main` and `main` are two entries where a source
/// writes both.
#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
#[cfg_attr(feature = "test-util", derive(serde::Deserialize))]
#[ts(export_to = "entity.ts")]
pub struct RepoPipelineRow {
    pub entity_id: String,
    pub source_id: String,
    pub source_name: String,
    pub name: String,
    pub group: Option<String>,
    /// The chain of groups it sits in, outermost first, as [`PipelineRow::path`].
    pub path: Vec<String>,
    pub web_url: Option<String>,
    pub latest: Vec<RunRow>,
}

/// An open pull request of a repository, by the branch it is opened from: what
/// puts a branch in the Builds tab's *Pull requests* group.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[cfg_attr(feature = "test-util", derive(serde::Deserialize))]
#[ts(export_to = "entity.ts")]
pub struct PullHead {
    /// The branch it is opened from, as the source names it (declared `head`).
    pub branch: String,
    pub entity_id: String,
    /// Its key as the source writes it (`#142`), where the record carries one.
    pub cell: Option<String>,
}

/// A branch of a repository as the mirror holds it, with the open pull
/// request opened from it (the forge-rounds pass, 2026-11-15): what the
/// repository header's *New pull request* is decided on, with no read of the
/// branch's own view.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[cfg_attr(feature = "test-util", derive(serde::Deserialize))]
#[ts(export_to = "entity.ts")]
pub struct BranchPull {
    pub entity_id: String,
    /// Its name, as the branch's record is titled.
    pub name: String,
    /// The commit at its head as the mirror holds it (declared `commit`).
    pub tip: Option<String>,
    /// The repository's default branch, by the repository's declared
    /// `default_branch`.
    pub is_default: bool,
    /// The open pull request opened from it, as [`REPO_PULL_HEADS`] finds it.
    pub pull: Option<PullHead>,
}

/// A repository's Builds tab in one answer: the pipelines that built its
/// commits ([`RepoPipelineRow`]) and its open pull requests' branches.
#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
#[cfg_attr(feature = "test-util", derive(serde::Deserialize))]
#[ts(export_to = "entity.ts")]
pub struct RepoBuilds {
    pub pipelines: Vec<RepoPipelineRow>,
    pub pull_requests: Vec<PullHead>,
}

/// A mirrored commit's repository: what *By repository* on the Builds list
/// groups a pipeline by, through the commits its runs built.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[cfg_attr(feature = "test-util", derive(serde::Deserialize))]
#[ts(export_to = "entity.ts")]
pub struct CommitRepository {
    pub commit_id: String,
    pub repo_id: String,
    pub repo_title: String,
}

/// The pipelines that build the repository `$2`, each with its newest run per
/// branch ([`RepoPipelineRow`]). `$1` is the declarations, `$3` the CI role's
/// fillers, as for [`PIPELINES`].
///
/// **A run builds the repository when its commit is one of the repository's
/// mirrored commits**, nothing else: the commits that name the repository as
/// their parent (`sync.item_parent`, `item_parent_name_idx`), their declared
/// shas, the runs that built a sha (`item_revision_revision_idx`), and each
/// run's stored pipeline and branch (`sync.item_pipeline`,
/// `item_pipeline_entity_idx`). A branch name alone would be shared: every
/// repository has a `main`.
///
/// **So it sees only the runs of commits the mirror holds.** A queued run
/// that has no commit yet is not here until it starts. A run of a commit the
/// code host has not synced yet is not here until its next sync, so for that
/// while the branch shows the run before it. Runs of commits older than the
/// code host's window (`commits_per_repo`), and runs that name no branch, are
/// not here at all.
///
/// **Its cost is the repository's, not the mirror's.** It reads one
/// repository's commits (Gitea keeps `commits_per_repo`, 100 by default) and
/// the runs of those shas, and reads each pipeline's declared `pipeline` once
/// but its name and chain only for the pipelines that matched: a declared read
/// is about 17 µs a row (`first_string_of!`). `tests/it/read_plans.rs` holds
/// the plan to that.
///
/// Public so the app's plan test can read its plan.
pub const REPO_PIPELINES: &str = concat!(
    "with ",
    frame_kinds_cte!(),
    ", ",
    crate::run_keys!("$1"),
    ",
repo as (
  select i.source_id, lower(i.title) as name
    from sync.live_item i
   where i.entity_id = $2
),
shas as materialized (
  select distinct ",
    crate::declared_string!("$1", "commit"),
    " as sha
    from repo
    join sync.item_parent ip
      on ip.arm = 'child' and lower(ip.name) = repo.name and ip.source_id = repo.source_id
    join sync.live_item i on i.entity_id = ip.entity_id and i.kind = 'commit'
),
built as materialized (
  select distinct on (ip.source_id, ip.pkey, ip.adapter_kind, ip.branch)
         ip.source_id, ip.pkey, ip.adapter_kind, ip.entity_id
    from shas
    join sync.item_revision rv on rv.revision = shas.sha
    join sync.item_pipeline ip on ip.entity_id = rv.entity_id and ip.adapter_kind = rv.adapter_kind
    join knobas.entity e on e.id = ip.entity_id and e.deleted_at is null
   where shas.sha is not null and ip.branch is not null and ip.source_id = any($3::text[])
   order by ip.source_id, ip.pkey, ip.adapter_kind, ip.branch, ip.at desc nulls last, ip.entity_id desc
),
keyed as materialized (
  select i.entity_id, i.source_id, c.kind as adapter_kind, ",
    crate::declared_string!("$1", "pipeline"),
    " as pkey
    from frames f
    join sync.live_item i on i.source_id = f.source_id and i.kind = f.kind
    left join knobas.source_config c on c.id = i.source_id
   where f.frame = 'pipeline' and i.source_id in (select b.source_id from built b)
),
p as materialized (
  select i.entity_id, i.source_id, i.web_url, coalesce(c.display_name, i.source_id) as source_name, ",
    crate::declared_string!("$1", "name"),
    " as name, ",
    crate::declared_string!("$1", "group"),
    " as grp, ",
    pipeline_path!(),
    " as path
    from keyed k
    join sync.live_item i on i.entity_id = k.entity_id
    left join knobas.source_config c on c.id = i.source_id
   where exists (select 1 from built b
                  where b.source_id = k.source_id and b.pkey = k.pkey and b.adapter_kind = k.adapter_kind)
),
r as materialized (
  select k.entity_id as pipeline, ",
    stored_run_columns!(),
    "
    from built b
    join keyed k on k.source_id = b.source_id and k.pkey = b.pkey and k.adapter_kind = b.adapter_kind
    join sync.item i on i.entity_id = b.entity_id",
    crate::run_join!("ru", "i"),
    "
),
latest as (
  select r.pipeline, jsonb_agg(",
    run_object!(),
    "
           order by r.item_updated_at desc nulls last, r.entity_id desc) as runs
    from r
   group by r.pipeline
)
select p.entity_id, p.source_id, p.source_name, p.name, p.grp, p.web_url, p.path, l.runs
  from p
  join latest l on l.pipeline = p.entity_id
 where p.name is not null
 order by lower(p.name), p.entity_id
"
);

/// The open pull requests of the repository `$2` by the branch each is opened
/// from, `$1` the declarations: those naming the repository as their parent
/// (`item_parent_name_idx`), open by their declared state, opened from a branch
/// of the repository itself. A fork's same-named branch is not this one's, and
/// nor is a deleted fork's pull request, whose `head_repo` is gone. One per
/// branch, the most recently updated where two name it.
pub const REPO_PULL_HEADS: &str = concat!(
    "with repo as (
  select i.source_id, lower(i.title) as name
    from sync.live_item i
   where i.entity_id = $2
)
select distinct on (p.branch) p.branch, p.entity_id, p.cell from (
  select i.entity_id, i.key_cell as cell, i.item_updated_at, repo.name as repo_name, ",
    crate::declared_string!("$1", "head"),
    " as branch, ",
    crate::declared_string!("$1", "head_repo"),
    " as head_repo, ",
    crate::declared_state!("$1"),
    " as state
    from repo
    join sync.item_parent ip
      on ip.arm = 'child' and lower(ip.name) = repo.name and ip.source_id = repo.source_id
    join sync.live_item i on i.entity_id = ip.entity_id and i.kind = 'pr'
) p
 where p.branch is not null and lower(p.state->>'text') = 'open'
   and lower(p.head_repo) = p.repo_name
 order by p.branch, p.item_updated_at desc nulls last, p.entity_id
"
);

/// The live branches of the repository `$2`, `$1` the declarations: those
/// naming it as their parent (`item_parent_name_idx`), each with the commit
/// its record names at its head and whether it is the repository's declared
/// default branch, newest first.
pub const REPO_BRANCHES: &str = concat!(
    "with repo as (
  select i.source_id, lower(i.title) as name, ",
    crate::declared_string!("$1", "default_branch"),
    " as default_branch
    from sync.live_item i
   where i.entity_id = $2
)
select i.entity_id, i.title as name, ",
    crate::declared_string!("$1", "commit"),
    " as tip, i.title = repo.default_branch as is_default
  from repo
  join sync.item_parent ip
    on ip.arm = 'child' and lower(ip.name) = repo.name and ip.source_id = repo.source_id
  join sync.live_item i on i.entity_id = ip.entity_id and i.kind = 'branch'
 order by i.item_updated_at desc nulls last, i.entity_id
"
);

/// The repositories of the mirrored commits `$1`: each commit's stored parent
/// (`item_parent_entity_idx`) matched to the live item of that kind and title
/// in its source. A commit the mirror does not hold answers nothing.
pub const COMMIT_REPOSITORIES: &str = "
select distinct ip.entity_id as commit_id, r.entity_id as repo_id, r.title as repo_title
  from sync.item_parent ip
  join sync.live_item r
    on r.source_id = ip.source_id and r.kind = ip.kind and lower(r.title) = lower(ip.name)
 where ip.arm = 'child' and ip.entity_id = any($1::text[])
 order by ip.entity_id, r.entity_id
";

/// The runs of the pipeline `$2`, newest first, at most `$3`: the head of its
/// range of the stored rows (`newest_runs!`, #2185), each read through its
/// kind's declarations.
const PIPELINE_RUNS_OF: &str = concat!(
    "with ",
    frame_kinds_cte!(),
    ", ",
    crate::run_keys!("$1"),
    ",
target as (
  select i.source_id, s.kind as adapter_kind, ",
    crate::declared_string!("$1", "pipeline"),
    " as pkey
    from frames f
    join sync.live_item i on i.source_id = f.source_id and i.kind = f.kind
    left join knobas.source_config s on s.id = i.source_id
   where f.frame = 'pipeline' and i.entity_id = $2
)
select t.pkey is not null as found, x.* from target t
  left join lateral (
    select ",
    stored_run_columns!(),
    "
      from ",
    crate::newest_runs!("t", "$3"),
    " k
      join sync.item i on i.entity_id = k.entity_id",
    crate::run_join!("ru", "i"),
    "
     order by i.item_updated_at desc nulls last, i.entity_id desc) x on true
"
);

/// What [`RECENT_RUNS`] keeps of a run `m` (`sync.run_made`), in both of its
/// arms: after the cursor, live, and through the bar's filters.
macro_rules! recent_kept {
    () => {
        concat!(
            "($5::text is null or (m.made, m.entity_id) < ($5::timestamptz, $6::text))
     and (select e.deleted_at is null from knobas.entity e where e.id = m.entity_id)
     and ((cardinality($8::text[]) = 0 and $9::text[] is null and cardinality($7::text[]) = 0) or exists (
       select 1 from sync.run_made rm
         join sync.item i on i.entity_id = rm.entity_id",
            crate::run_join!("ru", "i"),
            "
        where rm.entity_id = m.entity_id
          and (cardinality($8::text[]) = 0 or ru.started_by = any($8::text[]))
          and ($9::text[] is null or ru.branch = any($9::text[]))
          and (cardinality($7::text[]) = 0 or
               (case when sync.run_instant(ru.finished) is null
                     then case when sync.run_instant(ru.started) is null then 'Queued' else 'Running' end
                     when ru.state->>'tone' = 'err' then 'Failed'
                     when ru.state->>'tone' = 'ok' then 'Passed' end) = any($7::text[]))))"
        )
    };
}

/// The newest runs across every drawn pipeline (Builds' *Recent*,
/// 2026-11-25): the head of `run_made_idx` (migration `0103`), newest first
/// by when each run started or, not started, was queued, as `runMade` orders
/// every list of runs. `$1` the declarations, `$2` the limit, `$3` the CI
/// fillers, `$4` the sources asked (empty: all), `$5`/`$6` the cursor (the
/// last answered run's instant as text and its id; null: from the top), `$7`
/// the results asked (`Failed`, `Running`, `Queued`, `Passed`; empty: all),
/// `$8` who started it (empty: anyone), `$9` the branches (null: any), `$10`
/// the pipelines (empty: all; below).
///
/// A pipeline is drawn as [`PIPELINES`] draws it; a run sits under it by its
/// stored `sync.item_pipeline` row, as a pipeline's own runs do, and only a
/// run with a stored row has an instant here, so the filters read its row.
///
/// **The head of the index, whatever the limit** (#2569,
/// `docs/decisions/2026-11-27-builds-first-open.md`): the run's stored row is
/// read only for a filter that reads it, in an `exists` that folds away when
/// none is set (the statement is planned with its values, below). Joined per
/// run as it was, through `run_keys` (estimated at 10,000 rows, holding a
/// handful), the planner priced walking the index above reading every run's
/// pipeline and sorting them all: 16 ms for 200 runs of 2,620, growing with
/// the history, where the walk takes 3 ms. A run's liveness is a probe of
/// its entity, never a join: on tables never analyzed the live entities are
/// estimated at a few dozen, and a join of them made every run look filtered
/// out and the sort free. With a filter, the runs it keeps are one hashed set
/// of the runs (`run_made`, not every item), then the walk.
///
/// **A scope** (#2570): `$10` the pipelines to keep, by entity id (empty:
/// every one). Planned with its values, one of `k`'s two arms folds away. With
/// none, the walk above. With some, each pipeline's runs are its range of
/// `item_pipeline_runs_idx` (as [`runs_of!`](crate::runs_of) reads them), each
/// run's instant a probe of `run_made`'s key, then sorted: the set's history,
/// not the mirror's. The walk filtered by the set read every run of the mirror
/// before a folder of quiet pipelines filled its page.
const RECENT_RUNS: &str = concat!(
    "with ",
    frame_kinds_cte!(),
    ", ",
    crate::run_keys!("$1"),
    ",
p as materialized (
  select i.entity_id, i.source_id, c.kind as adapter_kind, ",
    crate::declared_string!("$1", "pipeline"),
    " as pkey, ",
    crate::declared_string!("$1", "name"),
    " as name
    from frames f
    join sync.live_item i on i.source_id = f.source_id and i.kind = f.kind
    left join knobas.source_config c on c.id = i.source_id
   where f.frame = 'pipeline' and i.source_id = any($3::text[])
     and (cardinality($4::text[]) = 0 or i.source_id = any($4::text[]))
     and (cardinality($10::text[]) = 0 or i.entity_id = any($10::text[]))
),
dp as materialized (select * from p where p.pkey is not null and p.name is not null),
k as materialized (
  (select m.entity_id, m.made, w.pipeline
    from sync.run_made m
    cross join lateral (
      select dp.entity_id as pipeline from sync.item_pipeline ip
        join dp on dp.source_id = ip.source_id and dp.pkey = ip.pkey and dp.adapter_kind = ip.adapter_kind
       where ip.entity_id = m.entity_id
       limit 1) w
   where cardinality($10::text[]) = 0 and ",
    recent_kept!(),
    "
   order by m.made desc, m.entity_id desc
   limit $2)
  union all
  (select m.entity_id, m.made, dp.entity_id as pipeline
    from dp
    join sync.item_pipeline ip on ip.source_id = dp.source_id and ip.pkey = dp.pkey and ip.adapter_kind = dp.adapter_kind
    join sync.run_made m on m.entity_id = ip.entity_id
   where cardinality($10::text[]) > 0 and ",
    recent_kept!(),
    "
   order by m.made desc, m.entity_id desc
   limit $2)
)
select k.pipeline, k.made::text as made_text, ",
    stored_run_columns!(),
    "
  from k
  join sync.item i on i.entity_id = k.entity_id
  -- `run_join!` as one probe of the stored row per run: joined, `run_keys` (one row a source and kind) is estimated at
  -- 10,000 rows, and analyzed tables then joined every item to it, or hashed every stored row, before the page's runs.
  left join lateral (
    select ru.* from sync.item_run ru
     where ru.entity_id = i.entity_id
       and ru.paths_key = (select ru_k.k from run_keys ru_k where ru_k.source_id = i.source_id and ru_k.kind = i.kind)
     limit 1) ru on true
 order by k.made desc, k.entity_id desc
"
);

/// The drawn pipelines `$2` names, as *Recent* names them: `$1` the
/// declarations.
const RECENT_PIPELINES: &str = concat!(
    "select i.entity_id, i.source_id, coalesce(c.display_name, i.source_id) as source_name, ",
    crate::declared_string!("$1", "name"),
    " as name, ",
    crate::declared_string!("$1", "group"),
    " as grp, ",
    pipeline_path!(),
    " as path
    from sync.live_item i
    left join knobas.source_config c on c.id = i.source_id
   where i.entity_id = any($2::text[])
   order by i.entity_id"
);

/// *Recent*'s statement, for the app's plan test. It binds what
/// [`recent_runs_page`] binds.
#[doc(hidden)]
#[must_use]
pub fn planned_recent_runs() -> &'static str {
    RECENT_RUNS
}

/// One pipeline's runs statement, for the app's plan test
/// (`tests/it/read_plans.rs`, #2185). It binds what [`pipeline_runs`] binds.
#[doc(hidden)]
#[must_use]
pub fn planned_pipeline_runs() -> &'static str {
    PIPELINE_RUNS_OF
}

/// *This job*'s statement, for the app's plan test
/// (`tests/it/read_plans.rs`, #2185). It binds what [`job_pipelines`] binds.
#[doc(hidden)]
#[must_use]
pub fn planned_job_pipelines() -> &'static str {
    JOB_PIPELINES
}

/// A run as it leaves a statement or a `recent` array: the declared times
/// still in the source's spelling.
///
/// Public for the app's live reads, which read a run the source answered
/// into one ([`RunRow::read`]) as a mirrored run is.
#[derive(serde::Deserialize)]
pub struct RawRun {
    pub entity_id: String,
    pub number: Option<String>,
    pub state: Option<crate::payload::StateChip>,
    pub branch: Option<String>,
    pub started: Option<String>,
    pub finished: Option<String>,
    pub updated_at: Option<DateTime<Utc>>,
    pub web_url: Option<String>,
    pub trigger: Option<crate::payload::Trigger>,
    pub started_by: Option<String>,
    pub agent: Option<String>,
    pub current_step: Option<String>,
    pub tests_failed: Option<i64>,
    pub tests_passed: Option<i64>,
    pub tests_ignored: Option<i64>,
    pub revision: Option<String>,
}

impl RunRow {
    /// A run as a statement or a source answered it, `identity` being the
    /// configured usernames (the app's `identity_of`).
    #[must_use]
    pub fn read(raw: RawRun, identity: &[String]) -> Self {
        let instant = |t: Option<String>| t.as_deref().and_then(crate::payload::parse_instant);
        let started = instant(raw.started);
        let finished = instant(raw.finished);
        RunRow {
            started_by_me: raw
                .started_by
                .as_ref()
                .is_some_and(|who| identity.contains(who)),
            trigger: raw.trigger,
            started_by: raw.started_by,
            revision: raw.revision,
            commit_id: None,
            agent: raw.agent,
            current_step: raw.current_step,
            tests: (raw.tests_failed.is_some()
                || raw.tests_passed.is_some()
                || raw.tests_ignored.is_some())
            .then(|| TestSummary {
                failed: raw.tests_failed.unwrap_or(0),
                passed: raw.tests_passed.unwrap_or(0),
                ignored: raw.tests_ignored.unwrap_or(0),
            }),
            entity_id: raw.entity_id,
            number: raw.number,
            state: raw.state,
            branch: raw.branch,
            duration_seconds: started
                .zip(finished)
                .map(|(from, to)| (to - from).num_seconds().max(0)),
            started,
            finished,
            updated_at: raw.updated_at,
            web_url: raw.web_url,
        }
    }
}

/// Every mirrored commit of every sha in `$2`, by the declarations `$1`: the
/// live items of kind `commit` whose declared `commit` is that sha. Two rows
/// for one sha are two mirrored repositories holding it, a fork or a mirror
/// on a second forge (#1144).
///
/// A commit's sha is stored (`sync.item_run`, migration `0088`): the asked
/// shas find their commits through `item_run_sha_idx`, and only a commit with
/// no row under the bound declarations' key is walked, the walk it always
/// was. Not one `= any($2)` over every commit: in the plan PostgreSQL keeps
/// for a prepared statement the array is a parameter, and each of 5,636
/// commits was compared with each of 600 shas one by one, 62 ms where the
/// stored range answers in 2. The commits with no row are a fenced subquery
/// (`offset 0`), so the sha test is not pushed down under the test for the
/// row, which walked every commit again.
const COMMITS_OF: &str = concat!(
    "with ",
    crate::run_keys!("$1"),
    "
select c.sha, c.entity_id from (
  select ru.sha, i.entity_id
    from (select distinct s.sha from unnest($2::text[]) as s(sha)) s
    join sync.item_run ru on ru.sha = s.sha
    join sync.live_item i on i.entity_id = ru.entity_id and i.kind = 'commit'
    join run_keys ru_k on ru_k.source_id = i.source_id and ru_k.kind = i.kind and ru_k.k = ru.paths_key
  union all
  select ",
    crate::declared_string!("$1", "commit"),
    " as sha, i.entity_id
    from (select l.entity_id, l.source_id, l.kind, l.payload
            from sync.live_item l",
    crate::run_join!("ru", "l"),
    "
           where l.kind = 'commit' and ru.entity_id is null
          offset 0) i) c
 where c.sha = any($2::text[])
 order by c.sha, c.entity_id"
);

/// Whether `$2` is a live pipeline of the declarations `$1`.
const IS_PIPELINE: &str = concat!(
    "with ",
    frame_kinds_cte!(),
    "
select exists (
  select 1 from frames f
    join sync.live_item i on i.source_id = f.source_id and i.kind = f.kind
   where f.frame = 'pipeline' and i.entity_id = $2)"
);

/// Every live pipeline of the sources in `fillers`, by name, each with its
/// last [`PIPELINE_RECENT`] runs ([`PIPELINES`]). `identity` is the configured
/// usernames, what *Started by me* matches; no run's `commit_id` is filled
/// here (the app links them, [`commits_of`] and a live read).
///
/// # Errors
///
/// [`CoreError::Db`] if the query fails.
pub async fn pipelines(
    pool: &PgPool,
    declarations: &crate::payload::Declarations,
    identity: &[String],
    fillers: &[String],
) -> Result<Vec<PipelineRow>, CoreError> {
    let rows = sqlx::query(PIPELINES)
        .bind(declarations.as_param())
        .bind(PIPELINE_RECENT)
        .bind(fillers)
        .fetch_all(pool)
        .await?;
    rows.iter()
        .map(|row| {
            let recent: sqlx::types::Json<Vec<RawRun>> = row.get("recent");
            let path: sqlx::types::Json<Vec<String>> = row.get("path");
            Ok(PipelineRow {
                entity_id: row.get("entity_id"),
                source_id: row.get("source_id"),
                source_name: row.get("source_name"),
                name: row.get("name"),
                group: row.get("grp"),
                path: path.0,
                pinned: row.get("pinned"),
                web_url: row.get("web_url"),
                recent: recent
                    .0
                    .into_iter()
                    .map(|raw| RunRow::read(raw, identity))
                    .collect(),
            })
        })
        .collect()
}

/// The repository `repo`'s Builds tab ([`RepoBuilds`]): the pipelines that
/// build it, each with its newest run per branch ([`REPO_PIPELINES`]), the
/// sources in `fillers` only and `identity` the configured usernames as for
/// [`pipelines`], and its open pull requests by branch ([`REPO_PULL_HEADS`]).
/// No run's `commit_id` is filled here. Empty for an id no live repository
/// carries.
///
/// # Errors
///
/// [`CoreError::Db`] if the query fails.
pub async fn repo_pipelines(
    pool: &PgPool,
    declarations: &crate::payload::Declarations,
    identity: &[String],
    fillers: &[String],
    repo: &EntityRef,
) -> Result<RepoBuilds, CoreError> {
    let rows = sqlx::query(REPO_PIPELINES)
        .bind(declarations.as_param())
        .bind(repo.to_string())
        .bind(fillers)
        .fetch_all(pool)
        .await?;
    let pipelines = rows
        .iter()
        .map(|row| {
            let latest: sqlx::types::Json<Vec<RawRun>> = row.get("runs");
            let path: sqlx::types::Json<Vec<String>> = row.get("path");
            RepoPipelineRow {
                entity_id: row.get("entity_id"),
                source_id: row.get("source_id"),
                source_name: row.get("source_name"),
                name: row.get("name"),
                group: row.get("grp"),
                path: path.0,
                web_url: row.get("web_url"),
                latest: latest
                    .0
                    .into_iter()
                    .map(|raw| RunRow::read(raw, identity))
                    .collect(),
            }
        })
        .collect();
    let pull_requests = sqlx::query_as::<_, (String, String, Option<String>)>(REPO_PULL_HEADS)
        .bind(declarations.as_param())
        .bind(repo.to_string())
        .fetch_all(pool)
        .await?
        .into_iter()
        .map(|(branch, entity_id, cell)| PullHead {
            branch,
            entity_id,
            cell,
        })
        .collect();
    Ok(RepoBuilds {
        pipelines,
        pull_requests,
    })
}

/// The branches of the repository `repo` ([`REPO_BRANCHES`]), each with the
/// open pull request opened from it ([`REPO_PULL_HEADS`]), from the mirror
/// alone. Empty for an id no live repository carries.
///
/// # Errors
///
/// [`CoreError::Db`] if a query fails.
pub async fn repo_branch_pulls(
    pool: &PgPool,
    declarations: &crate::payload::Declarations,
    repo: &EntityRef,
) -> Result<Vec<BranchPull>, CoreError> {
    let branches =
        sqlx::query_as::<_, (String, String, Option<String>, Option<bool>)>(REPO_BRANCHES)
            .bind(declarations.as_param())
            .bind(repo.to_string())
            .fetch_all(pool)
            .await?;
    let pulls = sqlx::query_as::<_, (String, String, Option<String>)>(REPO_PULL_HEADS)
        .bind(declarations.as_param())
        .bind(repo.to_string())
        .fetch_all(pool)
        .await?;
    let mut by_branch: std::collections::HashMap<String, PullHead> = pulls
        .into_iter()
        .map(|(branch, entity_id, cell)| {
            (
                branch.clone(),
                PullHead {
                    branch,
                    entity_id,
                    cell,
                },
            )
        })
        .collect();
    Ok(branches
        .into_iter()
        .map(|(entity_id, name, tip, is_default)| BranchPull {
            pull: by_branch.remove(&name),
            entity_id,
            name,
            tip,
            is_default: is_default.unwrap_or(false),
        })
        .collect())
}

/// The repositories of the mirrored commits `commits` ([`COMMIT_REPOSITORIES`]).
///
/// # Errors
///
/// [`CoreError::Db`] if the query fails.
pub async fn commit_repositories(
    pool: &PgPool,
    commits: &[String],
) -> Result<Vec<CommitRepository>, CoreError> {
    Ok(
        sqlx::query_as::<_, (String, String, String)>(COMMIT_REPOSITORIES)
            .bind(commits)
            .fetch_all(pool)
            .await?
            .into_iter()
            .map(|(commit_id, repo_id, repo_title)| CommitRepository {
                commit_id,
                repo_id,
                repo_title,
            })
            .collect(),
    )
}

/// Every run of `pipelines`, each with the id of its pipeline: what the app
/// links to its commit.
pub fn recent_runs(pipelines: &mut [PipelineRow]) -> Vec<(&str, &mut RunRow)> {
    pipelines
        .iter_mut()
        .flat_map(|p| {
            let PipelineRow {
                entity_id, recent, ..
            } = p;
            let entity_id: &str = entity_id;
            recent.iter_mut().map(move |r| (entity_id, r))
        })
        .collect()
}

/// The runs of the live pipeline `pipeline`, newest first, at most `limit`
/// (100 when `None`), read through the run kind's declarations
/// ([`PIPELINE_RUNS_OF`]). `None` when no live pipeline carries the id. No
/// run's `commit_id` is filled here, as in [`pipelines`].
///
/// # Errors
///
/// [`CoreError::Db`] if the query fails.
pub async fn pipeline_runs(
    pool: &PgPool,
    declarations: &crate::payload::Declarations,
    identity: &[String],
    pipeline: &EntityRef,
    limit: Option<u32>,
) -> Result<Option<Vec<RunRow>>, CoreError> {
    let rows = sqlx::query(PIPELINE_RUNS_OF)
        .bind(declarations.as_param())
        .bind(pipeline.to_string())
        .bind(limit.map_or(PIPELINE_RUNS, i64::from))
        .fetch_all(pool)
        .await?;
    if !rows.first().is_some_and(|row| row.get::<bool, _>("found")) {
        return Ok(None);
    }
    Ok(Some(
        rows.iter()
            .filter_map(|row| {
                let entity_id: Option<String> = row.get("entity_id");
                Some(RunRow::read(
                    RawRun {
                        entity_id: entity_id?,
                        number: row.get("number"),
                        state: row
                            .get::<Option<sqlx::types::Json<crate::payload::StateChip>>, _>("state")
                            .map(|chip| chip.0),
                        branch: row.get("branch"),
                        started: row.get("started"),
                        finished: row.get("finished"),
                        updated_at: row.get("item_updated_at"),
                        web_url: row.get("web_url"),
                        trigger: row.get::<Option<String>, _>("trig").and_then(|word| {
                            serde_json::from_value(serde_json::Value::String(word)).ok()
                        }),
                        started_by: row.get("started_by"),
                        agent: row.get("agent"),
                        current_step: row.get("current_step"),
                        tests_failed: row.get("tests_failed"),
                        tests_passed: row.get("tests_passed"),
                        tests_ignored: row.get("tests_ignored"),
                        revision: row.get("revision"),
                    },
                    identity,
                ))
            })
            .collect(),
    ))
}

/// A page of Builds' *Recent* ([`RECENT_RUNS`]): at most `limit` runs
/// ([`RECENT_PAGE`] when `None`, never more than 1,000) of the sources in
/// `fillers`, newest first by when each started or, not started, was queued,
/// after `before` where given, narrowed by `filter`; `identity` the configured
/// usernames, what *Mine* and *started by me* match. No run's `commit_id` is
/// filled here, as in [`pipelines`].
///
/// # Errors
///
/// [`CoreError::Db`] if a query fails.
pub async fn recent_runs_page(
    pool: &PgPool,
    declarations: &crate::payload::Declarations,
    identity: &[String],
    fillers: &[String],
    filter: &RecentFilter,
    before: Option<&RecentCursor>,
    limit: Option<u32>,
) -> Result<RecentRuns, CoreError> {
    let limit = limit.unwrap_or(RECENT_PAGE).clamp(1, RECENT_PAGE_MAX);
    let who: &[String] = if filter.mine { identity } else { &[] };
    // *Mine* with no configured username keeps nothing, as `started_by_me` does.
    if filter.mine && identity.is_empty() {
        return Ok(RecentRuns {
            runs: Vec::new(),
            pipelines: Vec::new(),
            next: None,
        });
    }
    let rows = sqlx::query(RECENT_RUNS)
        .bind(declarations.as_param())
        .bind(i64::from(limit))
        .bind(fillers)
        .bind(&filter.sources)
        .bind(before.map(|c| c.made.as_str()))
        .bind(before.map(|c| c.entity_id.as_str()))
        .bind(&filter.results)
        .bind(who)
        .bind(filter.branches.as_deref())
        .bind(&filter.pipelines)
        // The unnamed statement, planned with the values in hand. Its filters are `$n is null or …` and `cardinality($n)
        // = 0 or …`, which a generic plan cannot read: once PostgreSQL kept one for the named statement (from a
        // connection's sixth run), a page took 3.2 s on the scale database where it takes 23 ms (the probes,
        // 2026-11-25).
        .persistent(false)
        .fetch_all(pool)
        .await?;
    let next = (rows.len() == limit as usize)
        .then(|| rows.last())
        .flatten()
        .map(|row| RecentCursor {
            made: row.get("made_text"),
            entity_id: row.get("entity_id"),
        });
    let runs: Vec<RecentRun> = rows
        .iter()
        .map(|row| RecentRun {
            pipeline_id: row.get("pipeline"),
            run: RunRow::read(
                RawRun {
                    entity_id: row.get("entity_id"),
                    number: row.get("number"),
                    state: row
                        .get::<Option<sqlx::types::Json<crate::payload::StateChip>>, _>("state")
                        .map(|chip| chip.0),
                    branch: row.get("branch"),
                    started: row.get("started"),
                    finished: row.get("finished"),
                    updated_at: row.get("item_updated_at"),
                    web_url: row.get("web_url"),
                    trigger: row.get::<Option<String>, _>("trig").and_then(|word| {
                        serde_json::from_value(serde_json::Value::String(word)).ok()
                    }),
                    started_by: row.get("started_by"),
                    agent: row.get("agent"),
                    current_step: row.get("current_step"),
                    tests_failed: row.get("tests_failed"),
                    tests_passed: row.get("tests_passed"),
                    tests_ignored: row.get("tests_ignored"),
                    revision: row.get("revision"),
                },
                identity,
            ),
        })
        .collect();
    let mut ids: Vec<&str> = runs.iter().map(|r| r.pipeline_id.as_str()).collect();
    ids.sort_unstable();
    ids.dedup();
    let pipelines = sqlx::query(RECENT_PIPELINES)
        .bind(declarations.as_param())
        .bind(&ids)
        .fetch_all(pool)
        .await?
        .iter()
        .map(|row| {
            let path: sqlx::types::Json<Vec<String>> = row.get("path");
            RecentPipeline {
                entity_id: row.get("entity_id"),
                source_id: row.get("source_id"),
                source_name: row.get("source_name"),
                name: row.get::<Option<String>, _>("name").unwrap_or_default(),
                group: row.get("grp"),
                path: path.0,
            }
        })
        .collect();
    Ok(RecentRuns {
        runs,
        pipelines,
        next,
    })
}

/// Every mirrored commit of every sha in `shas`, by sha ([`COMMITS_OF`]): one
/// id for a sha one repository holds, two or more for a sha two hold (#1144),
/// none for a sha the mirror lacks.
///
/// # Errors
///
/// [`CoreError::Db`] if the query fails.
pub async fn commits_of(
    pool: &PgPool,
    declarations: &crate::payload::Declarations,
    shas: &[&str],
) -> Result<HashMap<String, Vec<String>>, CoreError> {
    let mut held: HashMap<String, Vec<String>> = HashMap::new();
    for (sha, commit) in sqlx::query_as::<_, (String, String)>(COMMITS_OF)
        .bind(declarations.as_param())
        .bind(shas)
        .fetch_all(pool)
        .await?
    {
        held.entry(sha).or_default().push(commit);
    }
    Ok(held)
}

/// Whether `entity` is a live pipeline of `declarations` ([`IS_PIPELINE`]).
///
/// # Errors
///
/// [`CoreError::Db`] if the query fails.
pub async fn is_pipeline(
    pool: &PgPool,
    declarations: &crate::payload::Declarations,
    entity: &EntityRef,
) -> Result<bool, CoreError> {
    Ok(sqlx::query_scalar(IS_PIPELINE)
        .bind(declarations.as_param())
        .bind(entity.to_string())
        .fetch_one(pool)
        .await?)
}

/// The shas of `runs` that two or more mirrored commits hold (`held`, from
/// [`commits_of`]), grouped by the pipeline whose run names them, each once
/// (#1144). Only these need the pipeline's settings to be told apart: a sha
/// one commit holds links that commit, and one the mirror lacks links
/// nothing.
#[must_use]
pub fn shared_shas<'a>(
    runs: &[(&'a str, &mut RunRow)],
    held: &HashMap<String, Vec<String>>,
) -> std::collections::BTreeMap<&'a str, Vec<String>> {
    let mut shared: std::collections::BTreeMap<&'a str, Vec<String>> =
        std::collections::BTreeMap::new();
    for (pipeline, run) in runs {
        if let Some(sha) = run.revision.as_ref()
            && held.get(sha).is_some_and(|commits| commits.len() > 1)
        {
            let wanted = shared.entry(*pipeline).or_default();
            if !wanted.contains(sha) {
                wanted.push(sha.clone());
            }
        }
    }
    shared
}

/// What a pipeline's settings said each of its shared shas is (#1144), by
/// pipeline id, then sha, then the commit's entity id: what
/// [`link_commits`] links a shared sha by.
pub type ResolvedCommits<'a> = HashMap<&'a str, HashMap<String, String>>;

/// Fills each run's [`RunRow::commit_id`] from its `revision` (#1004): the
/// one commit `held` names for that sha, or, for a sha two hold (#1144), the
/// one `resolved` names for the run's pipeline -- what its settings say it
/// builds -- and only if `held` names that one too. Anything else links
/// nothing: a commit in another repository is never offered as the one the
/// run built. A run that names no revision is left as it is.
pub fn link_commits(
    runs: &mut [(&str, &mut RunRow)],
    held: &HashMap<String, Vec<String>>,
    resolved: &ResolvedCommits<'_>,
) {
    for (pipeline, run) in runs {
        let Some(sha) = run.revision.as_ref() else {
            continue;
        };
        run.commit_id = match held.get(sha).map(Vec::as_slice) {
            Some([only]) => Some(only.clone()),
            Some(commits) => resolved
                .get(*pipeline)
                .and_then(|found| found.get(sha))
                .filter(|commit| commits.contains(commit))
                .cloned(),
            None => None,
        };
    }
}

/// Pin or unpin `pipeline` (#849, R-9.3) in [`PINS_SETTING`], and answer
/// whether it is pinned now.
///
/// The pins are a set: pinning twice keeps one, unpinning what is not pinned
/// changes nothing. They are kept by entity id and never checked against the
/// mirror, so a pin outlives a sync that withdrew its pipeline and is drawn
/// again when it comes back. A stored value that is not an array (an older or
/// a broken knobas) reads as no pins and is replaced by the first write.
///
/// # Errors
///
/// [`CoreError::Db`] if the write fails.
pub async fn set_pinned(
    pool: &PgPool,
    pipeline: &EntityRef,
    pinned: bool,
) -> Result<bool, CoreError> {
    let id = pipeline.to_string();
    let stored: serde_json::Value = sqlx::query_scalar(SET_PINNED)
        .bind(PINS_SETTING)
        .bind(&id)
        .bind(pinned)
        .fetch_one(pool)
        .await?;
    Ok(stored
        .as_array()
        .is_some_and(|ids| ids.iter().any(|v| v.as_str() == Some(id.as_str()))))
}

/// [`set_pinned`]'s upsert: `$1` the key, `$2` the pipeline, `$3` whether it
/// is pinned.
const SET_PINNED: &str = "insert into knobas.setting as s (key, value)
         values ($1, case when $3 then jsonb_build_array($2::text) else '[]'::jsonb end)
         on conflict (key) do update set
           value = (select coalesce(jsonb_agg(distinct x order by x), '[]'::jsonb)
                      from (select jsonb_array_elements_text(
                                     case when jsonb_typeof(s.value) = 'array'
                                          then s.value else '[]'::jsonb end) as x
                            union select $2::text where $3) kept
                     where $3 or x <> $2),
           updated_at = now()
         returning value";

/// Why a pipeline is on a job (#850, R-9.1, R-9.2). Tagged on `kind`, so a
/// link set (#866) joins as one more arm without changing these.
///
/// - `branch`: One of its runs built a branch the job reaches: a reached
///   branch, by its title, or the branch a reached pull request is opened from
///   (its declared `head`). *your branch*.
/// - `pr_check`: One of its runs checked a pull request the job reaches: it ran
///   on the pull request's declared `commit` (its head), or the job reaches the
///   run through the pull request. *PR check*.
/// - `linked`: The job reaches the pipeline, or one of its runs, some other
///   way: a direct link, the parent's links (R-7.3), or a link set (#866).
///   `step` and `origin` are the reach's own ([`knobas_core::reach::Reached`]).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export_to = "entity.ts")]
pub enum PipelineReason {
    Branch {
        branch: String,
    },
    PrCheck {
        pr: String,
    },
    Linked {
        step: String,
        origin: crate::reach::Origin,
    },
}

/// One pipeline on a job, with every reason it is there (#850): branches
/// first, then pull requests, then links, as prototype-6 lists them.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct JobPipeline {
    pub pipeline_id: String,
    pub reasons: Vec<PipelineReason>,
}

/// The pipelines a job's reach puts on it, with their reasons (#850).
///
/// `$1` is the declarations; `$2`, `$3` and `$4` are the reach's rows as
/// three arrays: what is reached, the first step of its path, and its
/// origin. Every field is a declared one (ADR-0007): a run's `branch` and
/// `pipeline`, a pull request's `head` and `commit`, a run's revisions as
/// `sync.item_revision` keeps them (#732). A run's `pipeline` is read from
/// `sync.item_pipeline` (#2185, migration `0062`), which the database keeps as
/// the run is written, and a run reached by id or by a commit is found
/// through its index. A run's `branch` is stored beside its pipeline (#2192,
/// migration `0065`), so the runs on a branch the job reaches are an index
/// lookup per name, `item_pipeline_branch_idx`, whatever the runs number.
/// A branch's name is its title, which is what Gitea titles a branch with and
/// what a pull request's `head` names (#712). `frames` is materialized: read
/// once here, PostgreSQL would inline it into `p` as a function scan it cannot
/// count, and on tables never analyzed it then probed every live item to find
/// the pipelines (#2192). A run built on `refs/heads/<name>` counts as `<name>`.
const JOB_PIPELINES: &str = concat!(
    "with ",
    crate::frame_kinds_cte!(materialized),
    ",
reached as (
  select * from unnest($2::text[], $3::text[], $4::text[]) as r(id, step, origin)
),
names as (
  select i.title as name
    from reached r join sync.live_item i on i.entity_id = r.id
   where i.kind = 'branch'
  union
  select ",
    crate::declared_string!("$1", "head"),
    "
    from reached r join sync.live_item i on i.entity_id = r.id
),
heads as materialized (
  select r.id as pr, ",
    crate::declared_string!("$1", "commit"),
    " as sha
    from reached r join sync.live_item i on i.entity_id = r.id
   where i.kind = 'pr'
),
p as materialized (
  select i.entity_id, i.source_id, ",
    crate::declared_string!("$1", "pipeline"),
    " as pkey
    from frames f
    join sync.live_item i on i.source_id = f.source_id and i.kind = f.kind
   where f.frame = 'pipeline'
),
run as not materialized (
  select ip.entity_id, ip.source_id, ip.pkey, ip.adapter_kind
    from sync.item_pipeline ip
    join knobas.source_config s on s.id = ip.source_id and s.kind = ip.adapter_kind
    join sync.live_item i on i.entity_id = ip.entity_id
),
on_branches as materialized (
  select distinct k.source_id, k.pkey, n.name
    from names n
   cross join lateral (values (n.name), ('refs/heads/' || n.name)) as q(branch)
   -- Its own joins, not `run`'s: fenced here, each spelling is one probe of
   -- `item_pipeline_branch_idx`, where `run` inlined would read the table.
   cross join lateral (
     select ib.source_id, ib.pkey
       from sync.item_pipeline ib
       join knobas.source_config s on s.id = ib.source_id and s.kind = ib.adapter_kind
       join sync.live_item i on i.entity_id = ib.entity_id
      where ib.branch = q.branch
     offset 0) k
   where n.name is not null
),
checked as materialized (
  select h.pr, k.source_id, k.pkey
    from heads h
   cross join lateral (
     select run.source_id, run.pkey
       from sync.item_revision rv
       join run on run.entity_id = rv.entity_id and run.adapter_kind = rv.adapter_kind
      where rv.revision = h.sha
     offset 0) k
),
reached_runs as materialized (
  select r.step, r.origin, k.source_id, k.pkey
    from reached r
   cross join lateral (
     select run.source_id, run.pkey from run where run.entity_id = r.id offset 0) k
),
reasons as (
  select p.entity_id as pipeline, 1 as ord, 'branch' as kind, b.name as value, null::text as origin
    from on_branches b
    join p on p.source_id = b.source_id and p.pkey = b.pkey
  union
  select p.entity_id, 2, 'pr_check', c.pr, null
    from checked c
    join p on p.source_id = c.source_id and p.pkey = c.pkey
  union
  select l.pipeline,
         case when se.kind = 'pr' and l.origin = 'own' then 2 else 3 end,
         case when se.kind = 'pr' and l.origin = 'own' then 'pr_check' else 'linked' end,
         l.step,
         case when se.kind = 'pr' and l.origin = 'own' then null else l.origin end
    from (select p.entity_id as pipeline, r.step, r.origin
            from reached r join p on p.entity_id = r.id
          union all
          select p.entity_id, r.step, r.origin
            from reached_runs r join p on p.source_id = r.source_id and p.pkey = r.pkey) l
    left join knobas.entity se on se.id = l.step
)
select pipeline, kind, value, origin from reasons order by pipeline, ord, value
"
);

/// The pipelines on the job whose reach is `reached` ([`crate::reach::reach`],
/// #850), each once with its reasons, by entity id. A job that reaches
/// nothing has none.
///
/// # Errors
///
/// [`CoreError::Db`] if the query fails.
pub async fn job_pipelines(
    pool: &PgPool,
    declarations: &crate::payload::Declarations,
    reached: &[crate::reach::Reached],
) -> Result<Vec<JobPipeline>, CoreError> {
    use crate::reach::Origin;
    let ids: Vec<&str> = reached.iter().map(|r| r.entity_id.as_str()).collect();
    let steps: Vec<&str> = reached.iter().map(|r| r.step.as_str()).collect();
    let origins: Vec<&str> = reached
        .iter()
        .map(|r| match r.origin {
            Origin::Own => "own",
            Origin::Parent { .. } => "parent",
            Origin::LinkSet { .. } => "link_set",
        })
        .collect();
    let rows: Vec<(String, String, String, Option<String>)> = sqlx::query_as(JOB_PIPELINES)
        .bind(declarations.as_param())
        .bind(&ids)
        .bind(&steps)
        .bind(&origins)
        .fetch_all(pool)
        .await?;
    let mut out: Vec<JobPipeline> = Vec::new();
    for (pipeline, kind, value, origin) in rows {
        let reason = match kind.as_str() {
            "branch" => PipelineReason::Branch { branch: value },
            "pr_check" => PipelineReason::PrCheck { pr: value },
            _ => PipelineReason::Linked {
                origin: match origin.as_deref() {
                    Some("parent") => Origin::Parent {
                        ticket: value.clone(),
                    },
                    // A set's member is its own first step (#866), so the
                    // reach row it came from names the set.
                    Some("link_set") => reached
                        .iter()
                        .find(|r| r.step == value && matches!(r.origin, Origin::LinkSet { .. }))
                        .map_or(Origin::Own, |r| r.origin.clone()),
                    _ => Origin::Own,
                },
                step: value,
            },
        };
        match out.last_mut() {
            Some(last) if last.pipeline_id == pipeline => last.reasons.push(reason),
            _ => out.push(JobPipeline {
                pipeline_id: pipeline,
                reasons: vec![reason],
            }),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// [`PIPELINES`] spells the pins' key as a literal (a `concat!` takes no
    /// constant), so this holds it to [`PINS_SETTING`] (#849).
    #[test]
    fn the_pins_are_read_by_their_constant() {
        assert!(PIPELINES.contains(&format!("key = '{PINS_SETTING}'")));
    }

    fn run(revision: Option<&str>) -> RunRow {
        RunRow::read(
            RawRun {
                entity_id: "tc:run".to_owned(),
                number: None,
                state: None,
                branch: None,
                started: None,
                finished: None,
                updated_at: None,
                web_url: None,
                trigger: None,
                started_by: None,
                agent: None,
                current_step: None,
                tests_failed: None,
                tests_passed: None,
                tests_ignored: None,
                revision: revision.map(str::to_owned),
            },
            &[],
        )
    }

    fn held() -> HashMap<String, Vec<String>> {
        HashMap::from([
            ("aaa".to_owned(), vec!["gitea:one@aaa".to_owned()]),
            (
                "bbb".to_owned(),
                vec!["gitea:one@bbb".to_owned(), "gitea:two@bbb".to_owned()],
            ),
        ])
    }

    /// Only a sha two mirrored commits hold needs the pipeline's settings,
    /// asked once per pipeline however many of its runs name it (#1144).
    #[test]
    fn only_a_shared_sha_is_asked_of_its_pipeline() {
        let (mut a, mut b, mut c, mut d) = (
            run(Some("aaa")),
            run(Some("bbb")),
            run(Some("bbb")),
            run(None),
        );
        let runs = vec![
            ("p1", &mut a),
            ("p1", &mut b),
            ("p1", &mut c),
            ("p2", &mut d),
        ];
        let shared = shared_shas(&runs, &held());
        assert_eq!(
            shared,
            std::collections::BTreeMap::from([("p1", vec!["bbb".to_owned()])])
        );
    }

    /// One holder links it; two link the one the pipeline's repository names,
    /// and only when the mirror holds that one too; none links nothing.
    #[test]
    fn a_shared_sha_links_only_the_commit_its_pipeline_builds() {
        let (mut only, mut told, mut stranger, mut untold, mut missing) = (
            run(Some("aaa")),
            run(Some("bbb")),
            run(Some("bbb")),
            run(Some("bbb")),
            run(Some("ccc")),
        );
        let mut runs = vec![
            ("p1", &mut only),
            ("p1", &mut told),
            ("p2", &mut stranger),
            ("p3", &mut untold),
            ("p1", &mut missing),
        ];
        let resolved = HashMap::from([
            (
                "p1",
                HashMap::from([("bbb".to_owned(), "gitea:two@bbb".to_owned())]),
            ),
            // A commit the mirror does not hold for that sha is never offered.
            (
                "p2",
                HashMap::from([("bbb".to_owned(), "gitea:three@bbb".to_owned())]),
            ),
        ]);
        link_commits(&mut runs, &held(), &resolved);
        assert_eq!(only.commit_id.as_deref(), Some("gitea:one@aaa"));
        assert_eq!(told.commit_id.as_deref(), Some("gitea:two@bbb"));
        assert_eq!(stranger.commit_id, None);
        assert_eq!(untold.commit_id, None);
        assert_eq!(missing.commit_id, None);
    }

    /// A run of a pipeline row as the rail test lays it: its id, when it
    /// started (`None` while queued), whether it finished, the source's own
    /// time for it and the mirrored commit it built.
    fn laid(
        id: &str,
        started: Option<&str>,
        finished: bool,
        updated: &str,
        commit: Option<&str>,
    ) -> RunRow {
        let at = |s: &str| DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc);
        let mut row = run(None);
        row.entity_id = id.to_owned();
        row.started = started.map(at);
        row.finished = finished.then(|| at(updated));
        row.updated_at = Some(at(updated));
        row.commit_id = commit.map(str::to_owned);
        row
    }

    fn row(recent: Vec<RunRow>) -> PipelineRow {
        PipelineRow {
            entity_id: "tc:pipe".to_owned(),
            source_id: "tc".to_owned(),
            source_name: "TeamCity".to_owned(),
            name: "Build".to_owned(),
            group: Some("Payments".to_owned()),
            path: vec!["Payments".to_owned()],
            pinned: true,
            web_url: None,
            recent,
        }
    }

    /// **The rail reads no strip** (#2571): of a pipeline's last twelve it
    /// keeps its latest by when the run was made (started, else the source's
    /// time, as the front's `runMade`), then every other run still in flight,
    /// and the commits all twelve built, each once, newest first.
    #[test]
    fn a_rail_row_keeps_the_latest_run_the_runs_in_flight_and_the_commits() {
        // In the read's order, the source's last word first: the long run
        // that finished last started before the short one.
        let rail = RailPipeline::from(row(vec![
            laid(
                "long",
                Some("2026-08-21T09:00:00Z"),
                true,
                "2026-08-21T12:00:00Z",
                Some("c1"),
            ),
            laid(
                "short",
                Some("2026-08-21T11:00:00Z"),
                true,
                "2026-08-21T11:05:00Z",
                Some("c2"),
            ),
            laid(
                "stuck",
                Some("2026-08-21T08:00:00Z"),
                false,
                "2026-08-21T08:00:00Z",
                Some("c1"),
            ),
            laid(
                "passed",
                Some("2026-08-21T07:00:00Z"),
                true,
                "2026-08-21T07:10:00Z",
                Some("c3"),
            ),
            laid(
                "old",
                Some("2026-08-21T06:00:00Z"),
                true,
                "2026-08-21T06:10:00Z",
                None,
            ),
        ]));
        let ids: Vec<&str> = rail.recent.iter().map(|r| r.entity_id.as_str()).collect();
        assert_eq!(
            ids,
            ["short", "stuck"],
            "the latest started, then the one in flight"
        );
        assert_eq!(
            rail.commits,
            ["c2", "c1", "c3"],
            "each commit once, newest first"
        );
        assert_eq!(rail.name, "Build");
        assert_eq!(rail.path, ["Payments"]);
        assert!(rail.pinned);
    }

    /// A queued run is made when the source last touched it, and a run with
    /// neither instant comes last; between equals the read's order stands.
    #[test]
    fn a_queued_run_is_the_latest_when_queued_after_the_rest_started() {
        let rail = RailPipeline::from(row(vec![
            laid(
                "ran",
                Some("2026-08-21T09:00:00Z"),
                true,
                "2026-08-21T09:30:00Z",
                None,
            ),
            laid("queued", None, false, "2026-08-21T10:00:00Z", None),
        ]));
        let ids: Vec<&str> = rail.recent.iter().map(|r| r.entity_id.as_str()).collect();
        assert_eq!(
            ids,
            ["queued"],
            "queued last, and not in flight: the passed run is dropped"
        );

        let mut blank = laid("blank", None, false, "2026-08-21T10:00:00Z", None);
        blank.updated_at = None;
        let tie_a = laid(
            "a",
            Some("2026-08-21T09:00:00Z"),
            true,
            "2026-08-21T09:30:00Z",
            None,
        );
        let tie_b = laid(
            "b",
            Some("2026-08-21T09:00:00Z"),
            true,
            "2026-08-21T09:20:00Z",
            None,
        );
        let rail = RailPipeline::from(row(vec![blank, tie_a, tie_b]));
        let ids: Vec<&str> = rail.recent.iter().map(|r| r.entity_id.as_str()).collect();
        assert_eq!(
            ids,
            ["a"],
            "no instant is the oldest; equals keep the read's order"
        );
        assert_eq!(
            RailPipeline::from(row(vec![])).recent.len(),
            0,
            "nothing ran"
        );
    }

    /// The window's twin (`railRuns` in `app/src/lib/tf/builds/builds.ts`)
    /// reads the same cases: a run's refresh lays its pipeline's runs into the
    /// row as this read laid them. The statement reads the first
    /// [`PIPELINE_RECENT`]; the twin slices its runs to the same count.
    #[test]
    fn the_rail_twin_fixture_holds() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../app/src/lib/tf/builds/rail-twin.json"
        ))
        .unwrap();
        assert_eq!(fixture["rail_runs"].as_i64(), Some(PIPELINE_RECENT));
        let at = |v: &serde_json::Value| {
            v.as_str()
                .map(|s| DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc))
        };
        let strs = |v: &serde_json::Value| -> Vec<String> {
            v.as_array()
                .unwrap()
                .iter()
                .map(|s| s.as_str().unwrap().to_owned())
                .collect()
        };
        let cases = fixture["cases"].as_array().unwrap();
        assert!(cases.len() >= 8);
        for case in cases {
            let name = case["name"].as_str().unwrap();
            let runs = case["runs"]
                .as_array()
                .unwrap()
                .iter()
                .take(usize::try_from(PIPELINE_RECENT).unwrap())
                .map(|r| {
                    let mut run = run(None);
                    run.entity_id = r["id"].as_str().unwrap().to_owned();
                    run.started = at(&r["started"]);
                    run.finished = at(&r["finished"]);
                    run.updated_at = at(&r["updated"]);
                    run.commit_id = r["commit"].as_str().map(str::to_owned);
                    run
                })
                .collect();
            let rail = RailPipeline::from(row(runs));
            let ids: Vec<String> = rail.recent.iter().map(|r| r.entity_id.clone()).collect();
            assert_eq!(ids, strs(&case["recent"]), "{name}: recent");
            assert_eq!(rail.commits, strs(&case["commits"]), "{name}: commits");
        }
    }
}
