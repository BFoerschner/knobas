//! Which sources can answer a filter, and which merely have nothing to say
//! (issue #141).
//!
//! # The gap this closes
//!
//! `author:` and `@` shipped in #39. TeamCity authorship shipped in #33, and
//! #106 measured what it is worth: **100 of 100** newest finished builds on a
//! live server name no user, because real CI builds are VCS-triggered. The
//! field is correctly absent, not mis-read -- so `author:someone` over a corpus
//! that includes TeamCity comes back empty, and until now *nothing on the wire
//! distinguished that from a token that is broken*.
//!
//! Björn ruled option 1 on 2026-08-31: the answer belongs on the response,
//! per-source and per-query. This module is the measurement behind it.
//!
//! # Measured on the corpus, and deliberately not on the match set
//!
//! The probe asks one question per source: **does anything this source
//! contributed to this query's corpus carry an author?** The line between what
//! narrows it and what does not is the whole design, and it is not the line
//! between "filter" and "no filter":
//!
//! * **the query's structural scope narrows it** -- `source:` and `kinds`, the
//!   two dimensions that decide *which of a source's rows are in this search at
//!   all*. A report about sources the query excluded is a report about somebody
//!   else's question, and `note: @jonas` naming a build server would explain an
//!   absence that authorship had nothing to do with;
//! * **the match set does not** -- neither the text nor the `updated:` window.
//!   Narrowed by those, a source whose authored items simply did not match the
//!   words typed would report as unable to answer, which collapses the two
//!   states this report exists to keep apart. Measured over the corpus,
//!   [`FilterAnswer::NoValues`] means *"an author query cannot be answered
//!   here"*, a claim that is still true on the next keystroke.
//!
//! `updated:` is on the match-set side of that line and it is the one judgement
//! call here. It is a *recency* window rather than a scope: "nothing in the last
//! week names a person" is a fact about a week, and reporting it as "this source
//! cannot answer an author query" would be the sparsity threshold the next
//! section refuses, arrived at sideways.
//!
//! A source with **no rows at all** in that scope is left out of the report
//! rather than given a verdict. It contributed no corpus, so authorship is not
//! why it is absent from the results, and saying anything about it here would
//! explain the wrong absence -- the same reason `Searcher::search`'s
//! short-circuits report nothing for `t `, `>` and `?`. (That list held
//! `asset:` too until #436 turned the prefix on; an estate query is now
//! reported on like any other, and answers with an empty report for the
//! ordinary reason -- no *source* has synced an asset.)
//!
//! # Why existence and not sparsity
//!
//! One authored row flips a source to [`FilterAnswer::Answered`], and that is
//! the intended line. "Under n% of this corpus names a person" would be a
//! threshold -- a judgement nobody ruled, and one that would call a source
//! unable to answer a query it can in fact answer. Strict existence is the only
//! non-arbitrary boundary, and it is the boundary the ruling named.
//!
//! # What it costs
//!
//! Nothing for an ordinary keystroke: all of it is asked only for a query that
//! filtered by author or by parent. A query that did pays up to five reads, and
//! the first three exist so that the fourth is usually not asked.
//!
//! 1. **[`NAMED_SQL`], a look at who the sources name**, for `author:` alone. The
//!    newest items that carry an author, 64 of each kind, off `item_named_idx`
//!    (migration `0123`), which holds no other item. A source that names nobody is
//!    an empty range of it.
//! 2. **[`KEPT_SQL`], the same look at what they hold at all**, off
//!    `item_kind_newest_idx`, over the sources the first did not answer for. It is
//!    what tells a source that names nobody from one with nothing in this corpus.
//! 3. **[`VOUCHED_SQL`], the live items an earlier whole read met** in the sources
//!    still open ([`Vouchers`]). Nearly always no source is open, and this and the
//!    next are skipped. What leaves one open is below.
//! 4. **[`AUTHOR_COVERAGE_SQL`], one grouped read over the sources open after that**,
//!    each read whole.
//! 5. **[`UNDER_COVERAGE_SQL`], for `under:` alone.** An index range per source,
//!    looked at from its far end first.
//!
//! The looks cost some buffers for each kind a source holds, however many items it
//! has and however old the one that answers. Withdrawn items at the head of a kind
//! cost about five each, 64 at most. `tests/it/coverage_looks.rs` holds a source to 150,
//! to 500 more for a kind with a run of withdrawn named items, and to 40 more for one
//! item it is vouched for by, which is looked up by its key. Until #3115 the looks were
//! at each source's newest 64 items and each kind's, where an absence proves nothing, so a source that names nobody was
//! read whole on every `author:` keystroke: 55,869 buffers for 302,000 items of an
//! Orchestra server.
//!
//! **What is still read whole** is a source where a look found no live item in any
//! kind, and in one of them stopped at 64 withdrawn ones with more behind. The index
//! holds a withdrawn item, because a sweep keeps the mirror's row, and only the
//! entity says it is withdrawn. A look that stopped short says so and is never
//! taken for a proof. The read remembers a live item behind the withdrawn ones, and the
//! next search asks for that item in its place (#3118), for as long as it is kept, live,
//! of a kind asked for and, where somebody may be named, names somebody.
//!
//! Two cases are read whole each time, because no item proves an absence: a source with
//! no live item in scope, and one whose live items name nobody while over 64 withdrawn
//! ones of a kind named somebody. An index of the live entities by kind and id would end
//! the first, and PostgreSQL keeps an index right by itself. A live state stored by every
//! writer would end both, and a writer that is missed is then a wrong verdict that
//! stays (#3118 has the rulings).
//!
//! **What a look walks past** is an index entry whose item no search can see yet or
//! any more: those of a source's first sync until it commits, and those of deleted
//! items until something clears them. The grouped read had to pass them too.
//!
//! The grouped read is over `sync.live_item` and not `sync.item`, which is cheaper:
//! dropping the tombstone join would let an authored item a source has since
//! withdrawn vouch for a capability the live corpus no longer has -- reinstating
//! this issue's own silence in the one case where it matters most, a source that
//! has *stopped* naming people. The looks ask each item's entity for the same
//! reason.
//!
//! The end-to-end reading is
//! `tests/coverage.rs::the_author_probe_stays_inside_the_launchers_budget`, the whole
//! keystroke over the exit criterion's 100,000-row corpus with a third of it a
//! source that names nobody. It is `#[ignore]`d and therefore **not an automatic
//! gate** -- seeding 100,000 rows costs tens of seconds and a timing on a shared
//! runner is a coin flip, which is `tests/perf.rs`'s reasoning and the same trade. It
//! is a measurement anyone can re-run, not a promise CI keeps. What the gate does
//! hold is the buffers, with no clock.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use sqlx::PgPool;

use crate::SearchError;
use crate::query::EffectiveFilters;
use crate::types::{FilterAnswer, FilterCoverage, FilterDimension, SourceAnswer};
use crate::vocab::{SourceVocab, Vocabulary};

/// A look at the newest items of each kind a source holds: one row per source
/// that holds a kind this query keeps, and none for any other.
///
/// * `live`: one of the items seen is live, so the source has one.
/// * `more`: some kind ended the look with no live item seen and more behind it,
///   so the source may have one all the same.
///
/// With both false the source has none. `$named` says which items are looked at.
/// `$newest` is the order within a kind and `$first` what it adds to the order a kind
/// is asked for in, each an index's own ([`NAMED_SQL`], [`KEPT_SQL`]). `$2` and `$3`
/// are [`AUTHOR_COVERAGE_SQL`]'s.
///
/// * **The kinds are read off the index**, one descent each, and not off the
///   declarations: an item of a kind nothing declares is in the corpus too.
/// * **`$2` and `$3` filter the kinds, not the rows**, so a kind out of scope costs
///   its descent and no more, and a generic plan still bounds the index by the kind,
///   which `cardinality($2) = 0 or kind = any($2)` on the rows would hide from it.
/// * **Ranges and an `order by` that leads with the source, not equalities.** They
///   match the same rows. A column equated to the outer row is dropped from the
///   sort, and an index in the order of the date alone, or a scan of the table, then
///   looks fast under the `limit`: it expects a row soon and reads everything when
///   there is none (#2500, [`UNDER_COVERAGE_SQL`]). A range cannot be dropped.
/// * **The tombstone is asked last and one item at a time**, as a scalar subquery,
///   which no plan turns into a join over every entity. The look stops at the first
///   live item. `entity_id` is `sync.item`'s key, so it returns one row at most.
/// * **`offset 0` keeps `live` one answer.** Read through, the subquery would be
///   written out, and run, once for each place that names it.
/// * **A source turned off has no kind**, as `sync.live_item` has none of its items.
///   One nobody configured is kept, as there.
///
/// **Why 64.** A live item is nearly always the first. The length is what a run of
/// withdrawn ones may cost, about five buffers an item, before the source is read
/// whole instead.
macro_rules! look_sql {
    ($named:literal, $first:literal, $newest:literal) => {
        concat!(
            r"
with recursive kinds(source_id, kind) as (
    select s.id,
           (select i.kind
              from sync.item i
             where i.source_id >= s.id and i.source_id <= s.id",
            $named,
            r"
             order by i.source_id, i.kind",
            $first,
            r"
             limit 1)
      from unnest($1::text[]) s(id)
     where coalesce((select c.enabled from knobas.source_config c where c.id = s.id), true)
    union all
    select k.source_id,
           (select i.kind
              from sync.item i
             where (i.source_id, i.kind) > (k.source_id, k.kind)
               and i.source_id <= k.source_id",
            $named,
            r"
             order by i.source_id, i.kind",
            $first,
            r"
             limit 1)
      from kinds k
     where k.kind is not null
)
select look.source_id     as source_id,
       bool_or(look.live) as live,
       bool_or(look.more) as more
  from (select k.source_id,
               seen.live,
               case when seen.live then false
                    else exists (select 1
                                   from (select i.entity_id
                                           from sync.item i
                                          where (i.source_id, i.kind) >= (k.source_id, k.kind)
                                            and (i.source_id, i.kind) <= (k.source_id, k.kind)",
            $named,
            r"
                                          order by i.source_id, i.kind, ",
            $newest,
            r", i.entity_id
                                         offset 64
                                          limit 1) behind)
               end as more
          from kinds k
         cross join lateral (
               select exists (select 1
                                from (select i.entity_id
                                        from sync.item i
                                       where (i.source_id, i.kind) >= (k.source_id, k.kind)
                                         and (i.source_id, i.kind) <= (k.source_id, k.kind)",
            $named,
            r"
                                       order by i.source_id, i.kind, ",
            $newest,
            r", i.entity_id
                                       limit 64) newest
                               where (select e.deleted_at is null
                                        from knobas.entity e
                                       where e.id = newest.entity_id)) as live
               offset 0) seen
         where k.kind is not null
           and (cardinality($2::text[]) = 0 or k.kind = any($2))
           and k.kind <> all($3::text[])) look
 group by look.source_id
"
        )
    };
}

/// What the looks are planned under, for their transaction alone: no sort, bitmap or
/// scan of a table where an index gives the order asked for, whatever the estimates
/// say. `tests/it/coverage_looks.rs` holds what that reads in the five states of the
/// tables it lists.
///
/// Left to its estimates the planner may sort instead. On a mirror of 16,000 items,
/// vacuumed and never analyzed, it took `item_source_updated_idx`, whose order begins
/// as the look's does, sorted each source's items by the rest of it, and read the
/// source once for each of its kinds: 1,384 buffers for 4,000 items. It did not on the
/// larger mirrors measured (#3115), which is an estimate's luck and no promise.
pub(crate) const LOOK_PLANNING: &str = "select set_config('enable_sort', 'off', true), \
     set_config('enable_incremental_sort', 'off', true), \
     set_config('enable_bitmapscan', 'off', true), \
     set_config('enable_seqscan', 'off', true)";

/// The look at the items that name somebody. The predicate is `item_named_idx`'s,
/// letter for letter, or the planner could not use it. Blank is nobody, as in
/// [`AUTHOR_COVERAGE_SQL`].
///
/// **A kind is asked for in the index's whole order**, though any item of it would
/// do. `item_kind_newest_idx` leads with the source and the kind too, so ordered by
/// those alone it needs no sort either, with the author left to a filter. An index
/// keeps its size when a source leaves the mirror, and `item_named_idx`, mostly empty
/// then, may look the dearer of the two: every item of a source that names nobody
/// would be read to find none.
pub(crate) const NAMED_SQL: &str = look_sql!(
    "
               and nullif(i.author, '') is not null",
    ", i.item_updated_at desc nulls last, i.entity_id",
    "i.item_updated_at desc nulls last"
);

/// The look at every item, in the order of `item_kind_newest_idx`.
pub(crate) const KEPT_SQL: &str =
    look_sql!("", "", "coalesce(i.item_updated_at, i.changed_at) desc");

/// One row per named source that put **anything** into this query's corpus, over all its
/// rows ([`AUTHOR_COVERAGE_SQL`]) or over a few of them ([`VOUCHED_SQL`]). Asked only for
/// the sources the looks left open.
///
/// A source with nothing in scope contributes no row, and [`coverage_of`] leaves
/// it out of the report entirely: the grouping saying "there was nothing here to
/// aggregate" is exactly the state where authorship is not the reason a source
/// is absent from the results.
///
/// **`$2` is the kind scope, and the `cardinality` guard is what keeps this one
/// statement.** An empty array means "every kind", so the predicate has to
/// disappear rather than match nothing -- and writing that as a conditional
/// fragment would be runtime SQL, which roadmap §4 gotcha 2 confines to
/// [`crate::sql`]. A guard the planner folds away is the cheaper answer and
/// keeps this module out of that business entirely.
///
/// `nullif(author, '')` rather than `author is not null`: an author column that
/// is present and blank is nobody, the same reading `Vocabulary::load` already
/// gives a blank configured username. A source that writes `''` where it means
/// "no user" must not read as able to answer a question it cannot.
///
/// **`$4` is the sources already known to be in the corpus**, for which only an
/// authored row can change anything: in the whole read its other rows stay out of
/// the join to the entities. ([`VOUCHED_SQL`] has joined by then, and is spared
/// nothing.) A source it does not name passes every row in scope, since the
/// corpus question is still open. A known source has a row here only if it is
/// authored, so its `authored` is true whenever it appears, and [`merge`] keeps
/// what was known when it does not.
///
/// `sync.live_item`, never `sync.item` -- see the module docs for what that
/// costs and why it is worth it. The columns are named rather than `select *`ed:
/// the view carries a `tsvector` and reading one into a `FromRow` struct panics
/// at run time (interfaces §1).
///
/// **`kept` and `named` are one live item each**, any and one that names somebody,
/// for [`Vouchers`].
macro_rules! coverage_sql {
    ($items:literal) => {
        concat!(
            r"
select i.source_id                            as source_id,
       count(nullif(i.author, '')) > 0        as authored,
       min(i.entity_id)                       as kept,
       min(i.entity_id) filter (where nullif(i.author, '') is not null) as named
  from ",
            $items,
            r" i
 where i.source_id = any($1)
   and (cardinality($2::text[]) = 0 or i.kind = any($2))
   and i.kind <> all($3::text[])
   and (i.source_id <> all($4::text[]) or nullif(i.author, '') is not null)
 group by i.source_id
"
        )
    };
}

/// The grouped read over every item of the sources, for those still open after
/// [`VOUCHED_SQL`].
const AUTHOR_COVERAGE_SQL: &str = coverage_sql!("sync.live_item");

/// The same read over the items `$5` alone, the ones [`Vouchers`] holds. Its conditions
/// are the same text, so a row of it says what the whole read would say of those items:
/// none for one that was withdrawn, deleted or moved out of the kinds asked for, and for
/// one that was blanked a row that names nobody, or none where `$4` names its source.
///
/// **Each item is looked up by its key, by itself**, before any condition is asked of it.
/// With `entity_id = any($5)` beside the conditions on the source, the planner may walk
/// `item_kind_newest_idx` over the source, or over its items of the kinds asked for, and
/// look for the id on the way: up to 51 buffers for one item of a source of 4,000, and
/// 200 of one of 40,000 (#3118, [run](https://github.com/BFoerschner/knobas/actions/runs/50615268106)). `offset 0`
/// keeps the lookup from being read through to them. It costs 8 to 20 at either size.
pub(crate) const VOUCHED_SQL: &str = coverage_sql!(
    "(select kept.source_id, kept.kind, kept.author, kept.entity_id
          from unnest($5::text[]) vouched(id)
         cross join lateral (
               select l.source_id, l.kind, l.author, l.entity_id
                 from sync.live_item l
                where l.entity_id = vouched.id
               offset 0) kept)"
);

/// A few live items of each source that a search had to read whole (#3118): what the
/// next one asks for before it reads the source again.
///
/// **Nothing here is believed.** [`VOUCHED_SQL`] reads each item again, as it stands now
/// and for the kinds now asked for, so no writer has to tell this store anything. An item
/// that no longer vouches costs its probe, and the source is read whole as if nothing
/// had been kept.
///
/// A cheap clone, as [`Picker`](crate::picker::Picker) is: the app keeps one for as long
/// as it runs and hands it to every searcher
/// ([`Searcher::with_vouchers`](crate::Searcher::with_vouchers)).
#[derive(Debug, Clone, Default)]
pub struct Vouchers(Arc<Mutex<HashMap<String, Vec<String>>>>);

impl Vouchers {
    /// How many items of one source are kept. A search asks for a kind or for all of
    /// them, by author or not, so a source has a few that answer; more only cost probes.
    pub const BOUND: usize = 8;

    /// Keep `entity` for `source` as its newest, and drop the oldest past
    /// [`Self::BOUND`].
    pub fn keep(&self, source: &str, entity: String) {
        let mut sources = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let held = sources.entry(source.to_owned()).or_default();
        held.retain(|kept| *kept != entity);
        held.push(entity);
        if held.len() > Self::BOUND {
            held.remove(0);
        }
    }

    /// What is kept for `source`, the oldest first.
    #[must_use]
    pub fn held(&self, source: &str) -> Vec<String> {
        let sources = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        sources.get(source).cloned().unwrap_or_default()
    }
}

/// The sources among `$1` that have synced something naming a parent: a live
/// item with a **child-arm** row in `sync.item_parent` (migration `0029`) under
/// the adapter the source is configured with (Björn's ruling on #642).
///
/// * **The child arm, never both.** A row from the names-as-parent arm says an
///   item answers to a name, and every Jira ticket answers to its own key: an
///   unconfigured classic Jira, whose tickets carry neither `epic` nor
///   `fields.parent`, has those rows and can match no epic's children.
/// * **Every kind of the source, not the query's kind scope.** `under:` also
///   returns the parent itself, so `kind:repo under:payout` shows the repo,
///   and Gitea answers it because its commits name repos -- a kind-scoped test
///   would call it unable to while it showed the repo. The kind scope still
///   decides *who is listed*, through [`KEPT_SQL`] and [`AUTHOR_COVERAGE_SQL`].
/// * **Existence**, as for `author:` (the module docs): one row answers. So a
///   source whose adapter declares a parent but whose corpus names none -- a
///   Jira project where no ticket is in an epic -- gets
///   [`FilterAnswer::NoValues`], which is true of that corpus; a source with no
///   declaring kind has no child row and gets it too.
///
/// One probe per source, which stops at that source's first live row. The
/// copied `source_id` is what lets it ask with no join (Björn's sign-off on
/// #642): through `sync.item`, a second source on one adapter read every child
/// row of the first to prove its absence, about 150 ms at the 100k benchmark.
/// * **The far end of the range first (#2504).** A withdrawn child row passes
///   nothing, so reading from the head of the range goes on past it with an item
///   and an entity lookup. The sweep keeps withdrawn rows on purpose (`SWEEP`,
///   `crates/knobas-sync/src/lib.rs`), so a run of them can stay at the head for
///   good: 4 to 8 ms a keystroke for 5,000 of them and 40 to 90 for 46,668, by
///   whether `sync.item_parent` has statistics. An index holds
///   equal keys in the order of the rows' places in the table, and a sync rewrites
///   an item's parents when it changes the item (`sync.resolve_item_parents`), so
///   the far end is what the source wrote last, which is usually live. It is a
///   bounded look, so it costs next to nothing when wrong, and it only ever says
///   yes: a live row anywhere is a live row. The head's read stays behind it, as
///   the proof for a source with none. Its cost is unchanged, plus the look, which
///   is 0.5 ms for a source whose far end is a withdrawn run. A run at each end costs
///   the head's run and that look, and the far run is not read past its 256 rows.
/// * **Why 256, not a look's 64.** Equal keys share posting lists of about 220
///   rows, a sixth of a page, and a backward scan reads each one from its low end
///   (`_bt_readpage`). So the live rows at the very end of the range can sit behind
///   the first 220 rows it reads. Fewer than that can miss them: over 750 run lengths
///   the last row written sat up to 221 rows in, past a budget of 64 in 71% of them,
///   128 in 41%, 200 in 9% and 222 in none. A budget too small only costs this one
///   shape a slower read. The budget is only spent on withdrawn rows: the look stops
///   at the first live one.
/// * **No grouped join behind the look,** which is what #2504 proposed. It reads
///   every child row of the source and has nothing to stop it at the first live one,
///   so it would read a source's whole range to answer for one with a short run of
///   withdrawn rows at each end. Nor is it cheaper where it has to read them all. Over
///   46,668 withdrawn rows the read from the head took 40 to 44 ms and a plain grouped
///   join 45 to 48, and the forms that look each entity up once or start from the live
///   items took more. Over the benchmark's sources the plain join took 33 ms against
///   0.04.
/// * **Each `limit` is inside a subquery of its `exists`.** Once `sync.item_parent`
///   has statistics the planner turns a correlated `exists` into a hash semi-join
///   that reads every child-arm row, every item and every entity to answer four
///   sources: 61 ms over 100,000 items, on every `under:` keystroke (#2495). An
///   `exists` under an `or` is not pulled up into a join, and the `order by` and
///   `limit` of an `exists`'s own query are thrown away, while those of a subquery
///   in its `from` are kept.
/// * **A range and an `order by`, not `ip.source_id = s.id`.** They read as one
///   equality, and the database's collation is deterministic, so they match
///   exactly the rows it would. They are what keeps the probe on
///   `item_parent_child_idx`, `(source_id, adapter_kind) where arm = 'child'`,
///   where a source with no child row answers from an empty range. Written as
///   an equality the planner drops the sort, since a column equated to the
///   outer row is already in order, sees a table scan start as fast as an index
///   scan under `limit 1` because it expects a row soon, and takes it once it
///   has statistics. A source with no child row then reads the table whole, 16 ms
///   per keystroke at two rows an item. Where one source holds nearly all the
///   child rows the plan moves to `sync.item` and reads every item's parents,
///   750 ms at two rows an item and 1.3 s at ten (#2500). A range cannot be dropped
///   from the sort, a scan has to read everything before a sort gives its first
///   row, and so no estimate makes the scan look fast.
pub(crate) const UNDER_COVERAGE_SQL: &str = r"
select s.id
  from knobas.source_config s
 where s.id = any($1)
   and (exists (select 1
                  from (select ip.entity_id
                          from sync.item_parent ip
                         where ip.arm = 'child'
                           and ip.source_id >= s.id
                           and ip.source_id <= s.id
                           and ip.adapter_kind = s.kind
                         order by ip.source_id desc
                         limit 256) last_written
                  join sync.live_item i on i.entity_id = last_written.entity_id)
        or exists (select 1
                     from (select 1
                             from sync.item_parent ip
                             join sync.live_item i on i.entity_id = ip.entity_id
                            where ip.arm = 'child'
                              and ip.source_id >= s.id
                              and ip.source_id <= s.id
                              and ip.adapter_kind = s.kind
                            order by ip.source_id
                            limit 1) first_live))
";

/// What the probe answered about one source that put rows in scope.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub(crate) struct SourceProbe {
    source_id: String,
    /// Whether any of them carries a non-empty author. Only read for a query
    /// that filtered by author, and only final for one.
    authored: bool,
}

/// One row of the grouped read, and the items of it that vouch for its answer.
#[derive(Debug, sqlx::FromRow)]
struct Covered {
    #[sqlx(flatten)]
    probe: SourceProbe,
    kept: Option<String>,
    named: Option<String>,
}

/// A source whose verdict may lie past where a look stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Open {
    source_id: String,
    /// Whether it may name somebody all the same: the look at the named stopped short.
    /// Where it ran out nobody is named, and any live item settles the source.
    may_name: bool,
}

/// One source's row of a look ([`NAMED_SQL`], [`KEPT_SQL`]).
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
struct Look {
    source_id: String,
    live: bool,
    more: bool,
}

/// What the looks settled: a probe for every source they saw in the corpus, and the
/// sources whose verdict may lie past where one stopped.
///
/// * A named item is in the corpus, so `named` alone settles a source that has one.
/// * Any other is in the corpus if `kept` saw a live item of it, and out of it, with no
///   probe at all, if that look ran out: that is how [`coverage_of`] knows to leave it
///   out.
/// * A look that stopped short proves no absence, so the source is left open, for the
///   items it is vouched for by ([`vouch`]) and then the grouped read. If `kept` saw a
///   live item of it, it has a probe already, which says nobody is named until one of
///   those says otherwise.
///
/// For `under:` alone nobody is looked for, and `named` is empty.
fn settle(ids: &[String], named: &[Look], kept: &[Look]) -> (Vec<SourceProbe>, Vec<Open>) {
    let of = |looks: &[Look], id: &String| {
        looks
            .iter()
            .find(|look| look.source_id == *id)
            .map_or((false, false), |look| (look.live, look.more))
    };
    let mut probes = Vec::new();
    let mut open = Vec::new();
    for id in ids {
        let (names_somebody, more_named) = of(named, id);
        let (holds_one, more_held) = of(kept, id);
        if names_somebody || holds_one {
            probes.push(SourceProbe {
                source_id: id.clone(),
                authored: names_somebody,
            });
        }
        if !names_somebody && (more_named || (!holds_one && more_held)) {
            open.push(Open {
                source_id: id.clone(),
                may_name: more_named,
            });
        }
    }
    (probes, open)
}

/// Ask for the items `vouchers` holds of the sources a look left open, and drop each
/// source they settle: one they name somebody for, and one they show to be in the corpus
/// where nobody is named. On the looks' own transaction, under [`LOOK_PLANNING`].
async fn vouch(
    tx: &mut sqlx::PgTransaction<'_>,
    (kinds, hidden): (&[String], &[String]),
    vouchers: &Vouchers,
    probes: &mut Vec<SourceProbe>,
    open: &mut Vec<Open>,
) -> Result<(), SearchError> {
    let held: Vec<String> = open
        .iter()
        .flat_map(|source| vouchers.held(&source.source_id))
        .collect();
    if held.is_empty() {
        return Ok(());
    }
    let ids: Vec<&str> = open.iter().map(|o| o.source_id.as_str()).collect();
    let read: Vec<Covered> = sqlx::query_as(VOUCHED_SQL)
        .bind(ids)
        .bind(kinds)
        .bind(hidden)
        .bind(sources_of(probes))
        .bind(&held)
        .fetch_all(&mut **tx)
        .await?;
    merge(probes, read.into_iter().map(|row| row.probe).collect());
    open.retain(|source| {
        !probes.iter().any(|probe| {
            probe.source_id == source.source_id && (probe.authored || !source.may_name)
        })
    });
    Ok(())
}

/// Ask one of the looks about these sources, on a transaction that has set
/// [`LOOK_PLANNING`].
async fn look(
    tx: &mut sqlx::PgTransaction<'_>,
    statement: &'static str,
    ids: &[String],
    kinds: &[String],
    hidden: &[String],
) -> Result<Vec<Look>, SearchError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    Ok(sqlx::query_as(statement)
        .bind(ids)
        .bind(kinds)
        .bind(hidden)
        .fetch_all(&mut **tx)
        .await?)
}

/// What the looks and the items `vouchers` holds settle before anything has to read a
/// source whole: a probe for every source they saw in the corpus, and the sources left
/// for [`AUTHOR_COVERAGE_SQL`].
pub(crate) async fn look_at_sources(
    pool: &PgPool,
    ids: &[String],
    kinds: &[String],
    hidden: &[String],
    by_author: bool,
    vouchers: &Vouchers,
) -> Result<(Vec<SourceProbe>, Vec<String>), SearchError> {
    let mut tx = pool.begin().await?;
    sqlx::query(LOOK_PLANNING).execute(&mut *tx).await?;
    let named = if by_author {
        look(&mut tx, NAMED_SQL, ids, kinds, hidden).await?
    } else {
        Vec::new()
    };
    let rest: Vec<String> = ids
        .iter()
        .filter(|id| !named.iter().any(|look| look.live && look.source_id == **id))
        .cloned()
        .collect();
    let kept = look(&mut tx, KEPT_SQL, &rest, kinds, hidden).await?;
    let (mut probes, mut open) = settle(ids, &named, &kept);
    vouch(&mut tx, (kinds, hidden), vouchers, &mut probes, &mut open).await?;
    tx.commit().await?;
    let unsettled = open.into_iter().map(|source| source.source_id).collect();
    Ok((probes, unsettled))
}

/// The rows of the grouped read, or of the same read over a few items ([`vouch`]), over
/// what is known already: a source it names takes its answer, and a source it does not
/// name keeps what it had.
///
/// The assertion is the gate's only witness that [`report`] and [`vouch`] bind `$4`. An
/// unbound `$4` changes no answer, only what the whole read costs. No lock can show it
/// either, because both read the same relations. But without it a known source
/// with no authored row comes back as a row saying so, and that row is what `$4`
/// exists to keep out of the whole read's join.
fn merge(probes: &mut Vec<SourceProbe>, read: Vec<SourceProbe>) {
    for row in read {
        match probes.iter_mut().find(|p| p.source_id == row.source_id) {
            Some(known) => {
                debug_assert!(row.authored, "$4 let {row:?} past the scan");
                known.authored = row.authored;
            }
            None => probes.push(row),
        }
    }
}

/// The sources with a corpus here, the only ones a verdict can be about.
fn sources_of(probes: &[SourceProbe]) -> Vec<&str> {
    probes.iter().map(|p| p.source_id.as_str()).collect()
}

/// The coverage for one query, one entry per reported dimension it filtered
/// on, or nothing to report.
///
/// Empty -- and **no round trip** -- unless the query actually filtered by
/// author or by parent. `mine` counts: `@me` runs through the same
/// `author = any(...)` predicate and hits the same gap.
///
/// **`under:` (#595) shares the probe and has a verdict of its own.** Which
/// sources put rows in this query's corpus is the same question for both
/// dimensions, so it is asked once. Whether a source can answer `under:` is
/// measured on what it synced (Björn's ruling on #642, replacing #595's "read
/// off the declaration"): [`UNDER_COVERAGE_SQL`], asked only for a query that
/// filtered by parent and only about the sources with a corpus, since no other
/// gets a verdict. A source swept whole keeps its child rows, and asked about, it
/// would read every one of them to find none live: 123 ms for 46,668.
///
/// # Errors
///
/// [`SearchError::Db`] if the probe fails.
pub(crate) async fn report(
    pool: &PgPool,
    vocab: &Vocabulary,
    filters: &EffectiveFilters,
    vouchers: &Vouchers,
) -> Result<Vec<FilterCoverage>, SearchError> {
    let by_author = filters.filters_by_author();
    let by_under = filters.filters_by_under();
    if !by_author && !by_under {
        return Ok(Vec::new());
    }
    let scoped = in_scope(vocab, filters);
    if scoped.is_empty() {
        return Ok(Vec::new());
    }

    let ids: Vec<String> = scoped.iter().map(|source| source.id.clone()).collect();
    let kinds = filters.kind_scope();
    let (mut probes, unsettled) = look_at_sources(
        pool,
        &ids,
        &kinds,
        &filters.hidden_kinds,
        by_author,
        vouchers,
    )
    .await?;
    if !unsettled.is_empty() {
        let read: Vec<Covered> = sqlx::query_as(AUTHOR_COVERAGE_SQL)
            .bind(&unsettled)
            .bind(&kinds)
            .bind(&filters.hidden_kinds)
            .bind(sources_of(&probes))
            .fetch_all(pool)
            .await?;
        for row in &read {
            for item in [&row.kept, &row.named].into_iter().flatten() {
                vouchers.keep(&row.probe.source_id, item.clone());
            }
        }
        merge(&mut probes, read.into_iter().map(|row| row.probe).collect());
    }

    let mut report = Vec::new();
    if by_author {
        report.push(coverage_of(
            &scoped,
            &probes,
            FilterDimension::Author,
            |probe| probe.authored,
        ));
    }
    if by_under {
        let naming: Vec<String> = sqlx::query_scalar(UNDER_COVERAGE_SQL)
            .bind(sources_of(&probes))
            .fetch_all(pool)
            .await?;
        // As `merge`'s is for `$4`, the gate's witness of the bind: no answer changes
        // without it, and neither would a lock, since the statement reads what
        // `under:` itself reads.
        debug_assert!(
            naming
                .iter()
                .all(|id| sources_of(&probes).contains(&id.as_str())),
            "the probe was asked about a source with no corpus: {naming:?}"
        );
        report.push(coverage_of(
            &scoped,
            &probes,
            FilterDimension::Under,
            |probe| naming.contains(&probe.source_id),
        ));
    }
    // A dimension whose sources in scope all contributed nothing to this
    // query's corpus has no gap to explain -- only a kind or a source filter
    // that matched nothing, which the results already say.
    report.retain(|coverage| !coverage.sources.is_empty());
    Ok(report)
}

/// The **enabled** configured sources this query is narrowed to, in vocabulary
/// order.
///
/// #200 widened this to include disabled sources, on the premise that their
/// rows stayed searchable and therefore still owed an explanation. **Issue #202
/// overturned that premise**: Björn ruled that a source the user turned off is
/// invisible to every reader, and migration `0012` moved the filter into
/// `sync.live_item` where it belongs. A disabled source now contributes nothing
/// to any corpus, so a verdict on it would explain an absence authorship had
/// nothing to do with -- the same error as verdicting a source the kind scope
/// excluded, and the same reason the short-circuits report nothing for a
/// prefix that names no corpus at all.
///
/// So the population is the one the grammar can name, and the two questions
/// #200 separated have converged on one answer again. The separation itself is
/// kept, in [`Vocabulary::nameable`] and this filter, because they are still
/// *different questions* -- they merely have the same answer now, and a later
/// reader that needs the wider list can have it without another migration.
///
/// A `source:` filter naming something the vocabulary does not have contributes
/// nothing -- the parser already reports such a token as unknown, and inventing
/// a coverage row for it would have the report claim a source exists.
fn in_scope<'a>(vocab: &'a Vocabulary, filters: &EffectiveFilters) -> Vec<&'a SourceVocab> {
    vocab
        .sources
        .iter()
        .filter(|source| source.enabled)
        .filter(|source| filters.sources.is_empty() || filters.sources.contains(&source.id))
        .collect()
}

/// Turn the probes into the report: every scoped source that has a corpus here,
/// in the scope's order.
///
/// Pure, and separate from the round trip, so every verdict is testable without
/// a database. The **scope** drives the order and the names, and the **probe**
/// decides membership: a source with no rows in scope has no verdict to give,
/// because whatever it is missing from the results, authorship is not the
/// reason. Iterating the probes instead would order the report by whatever the
/// grouping happened to return.
fn coverage_of(
    scoped: &[&SourceVocab],
    probes: &[SourceProbe],
    dimension: FilterDimension,
    answers: impl Fn(&SourceProbe) -> bool,
) -> FilterCoverage {
    FilterCoverage {
        dimension,
        sources: scoped
            .iter()
            .filter_map(|source| {
                let probe = probes.iter().find(|probe| probe.source_id == source.id)?;
                Some(SourceAnswer {
                    source_id: source.id.clone(),
                    display_name: source.display_name.clone(),
                    answer: if answers(probe) {
                        FilterAnswer::Answered
                    } else {
                        FilterAnswer::NoValues
                    },
                })
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filters(mine: bool, named: &[&str], sources: &[&str]) -> EffectiveFilters {
        EffectiveFilters {
            sources: sources.iter().map(|s| (*s).to_owned()).collect(),
            mine,
            named_authors: named.iter().map(|s| (*s).to_owned()).collect(),
            ..EffectiveFilters::default()
        }
    }

    fn probe(source_id: &str, authored: bool) -> SourceProbe {
        SourceProbe {
            source_id: source_id.to_owned(),
            authored,
        }
    }

    fn seen(source_id: &str, live: bool, more: bool) -> Look {
        Look {
            source_id: source_id.to_owned(),
            live,
            more,
        }
    }

    /// A look that stopped short proves nothing, and one that ran out does.
    #[test]
    fn only_a_look_that_ran_out_proves_an_absence() {
        let ids = ["named", "nobody", "out", "short", "held-short"].map(str::to_owned);
        let (probes, open) = settle(
            &ids,
            &[
                seen("named", true, true),
                seen("short", false, true),
                seen("nobody", false, false),
            ],
            &[
                seen("nobody", true, true),
                seen("out", false, false),
                seen("short", true, false),
                seen("held-short", false, true),
            ],
        );
        assert_eq!(
            probes,
            [
                probe("named", true),
                probe("nobody", false),
                probe("short", false)
            ]
        );
        let open: Vec<(&str, bool)> = open
            .iter()
            .map(|source| (source.source_id.as_str(), source.may_name))
            .collect();
        assert_eq!(open, [("short", true), ("held-short", false)]);
    }

    /// The newest few of each source, and one kept again is the newest.
    #[test]
    fn a_source_keeps_its_newest_items_and_no_more() {
        let vouchers = Vouchers::default();
        for n in 1..=Vouchers::BOUND {
            vouchers.keep("jira", format!("jira:{n}"));
        }
        vouchers.keep("gitea", "gitea:1".to_owned());
        vouchers.keep("jira", "jira:1".to_owned());
        vouchers.keep("jira", "jira:9".to_owned());
        assert_eq!(
            vouchers.held("jira"),
            [3, 4, 5, 6, 7, 8, 1, 9].map(|n| format!("jira:{n}"))
        );
        assert_eq!(vouchers.held("gitea"), ["gitea:1"]);
        assert!(vouchers.held("teamcity").is_empty());
    }

    #[test]
    fn a_source_filter_narrows_the_report_and_no_filter_covers_everything() {
        let vocab = Vocabulary::fixture();
        let all: Vec<&str> = in_scope(&vocab, &filters(false, &["jonas"], &[]))
            .iter()
            .map(|source| source.id.as_str())
            .collect();
        assert_eq!(all, ["gitea", "jira", "jira-eu", "teamcity"]);

        let narrowed: Vec<&str> = in_scope(&vocab, &filters(false, &["jonas"], &["teamcity"]))
            .iter()
            .map(|source| source.id.as_str())
            .collect();
        assert_eq!(narrowed, ["teamcity"]);

        // A source nobody configured is not invented into the report.
        assert!(in_scope(&vocab, &filters(false, &["jonas"], &["nope"])).is_empty());
    }

    /// Both verdicts, in the scope's order -- and the sources with nothing in
    /// scope left out rather than accused.
    #[test]
    fn a_source_with_nothing_in_scope_gets_no_verdict_at_all() {
        let vocab = Vocabulary::fixture();
        let scoped = in_scope(&vocab, &filters(false, &["jonas"], &[]));
        // Deliberately out of probe order, and two of the four sources
        // deliberately absent: a source with no rows in scope has no group.
        let probes = [probe("teamcity", false), probe("jira", true)];

        let coverage = coverage_of(&scoped, &probes, FilterDimension::Author, |probe| {
            probe.authored
        });
        assert_eq!(coverage.dimension, FilterDimension::Author);
        assert_eq!(
            coverage
                .sources
                .iter()
                .map(|s| (s.source_id.as_str(), s.display_name.as_str(), s.answer))
                .collect::<Vec<_>>(),
            [
                ("jira", "Jira", FilterAnswer::Answered),
                // The one the issue is about: a corpus with nothing in it that
                // names a person, which is not the same as an answer of
                // "nobody by that name".
                ("teamcity", "Buildserver", FilterAnswer::NoValues),
            ],
            "gitea and jira-eu put no rows in this query's corpus, so \
             authorship is not why they are absent from the results"
        );
    }
}
