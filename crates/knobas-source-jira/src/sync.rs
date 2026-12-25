//! One incremental (or full) sync run.
//!
//! The shape, and why each part is there:
//!
//! 0. `GET myself` -- that Jira answers as the configured account, not
//!    anonymously and not as another one ([`crate::identity`], #2704).
//! 1. `GET serverInfo` -- the server's UTC offset, because JQL date literals
//!    carry no zone.
//! 2. **The ceiling probe** ([`SyncRun::ceiling`], #1622): one row, the same
//!    scope, `ORDER BY updated DESC` -- the newest `updated` this source's
//!    corpus held when the run started.
//! 3. Read the cursor. Unreadable or absent ⇒ full sync (interfaces §4.1).
//!    Taken under another ticket scope (`projects` / `jql_filter`) ⇒ a full
//!    walk of this one, the views kept (#2181). A walk from no watermark
//!    tells the sink it walked the tickets whole, so the engine retires what
//!    it did not return: a project taken out of the scope (#2186). That walk
//!    reads the search index, so the tickets the position names and the walk
//!    did not meet are first read by their key from the database
//!    ([`SyncRun::missed_a_live_ticket`], #3186). A project out of the
//!    list is asked first whether it was renamed to one in it (#3211). Where Jira
//!    still has a ticket in scope, the run says nothing whole and nothing is
//!    retired. Nor where Jira fails to answer, or where the tickets or the
//!    projects are more than a run asks for, and then no further one is asked for
//!    (#3206).
//!    A day later
//!    the walk is made again and swept, whatever it misses, unless the scope
//!    changed: then it is the first of that scope and judged as such (#3221). Where the run was
//!    started by the reader accepting a held removal, the accept is spent on it
//!    all the same, and the walk a day later is judged anew. A failed read fails
//!    the run only where Jira doesn't say who the account is either (#3220). Before the run
//!    says the tickets whole, Jira is asked once more who the account is. A
//!    backfill sweeps nothing, so the position it returns still owes that walk where
//!    the one it discards did ([`SyncRun::run_anew`], #3142). A run handed no
//!    position has no names to compare, and the engine sweeps after it whatever
//!    it says. Over items a removed source left, it holds the run for any ticket
//!    it would retire (#3232).
//! 4. Query `updated >= watermark − 2 minutes ORDER BY created ASC, id ASC`,
//!    paging with `startAt` until `total` is reached -- ordered by keys an
//!    edit cannot move (`id` breaks ties on `created`, #1720), each page
//!    asked from the last issue read so one that left the listing under the
//!    walk cannot hide another ([`crate::walk`], #1979).
//! 5. Drop what the overlap re-delivered, complete truncated comment/worklog
//!    containers, push the rest into the sink. A page's worklog completions
//!    run [`WORKLOG_READS_IN_FLIGHT`] at a time once the page is read; its
//!    items still reach the sink in walk order.
//! 6. If nothing was pushed, hand back the cursor byte-identically. Otherwise
//!    advance the watermark to `max(previous, min(newest updated emitted,
//!    ceiling))` ([`knobas_source::watermark::advanced`]) -- never to `now()`,
//!    because Jira's search index lags its own writes by seconds and an issue
//!    updated in that gap would be skipped forever.
//!
//! # The ceiling (`CONTEXT.md`, *Watermark*)
//!
//! A run is not instantaneous. An issue edited while the walk pages carries a
//! stamp later than anything the run saw at its start; advancing the
//! watermark to it would put the run's whole duration below the next query's
//! bound, and every other issue edited during the run, on a page the walk had
//! already passed, would never be offered again. Held at the ceiling, the next
//! run re-walks from just before the run started; the edited issue is in
//! `seen`, so that re-walk does not emit it twice. Witnessed by the probe, not
//! clocked: a ceiling too low costs a re-fetch, one too high loses work.
//!
//! **A ticket dated in the future witnesses nothing** (#3227). Jira's own clock,
//! from `serverInfo`, says which dates are not believed, and a second probe asks
//! for the newest ticket before it. A stored position that stands past that
//! clock already, as an earlier build left it, is not resumed from: the run walks
//! the scope whole. Once such a walk met a ticket, no other follows for this for a
//! day. A run that finds the position ahead in that day stores that a walk is owed,
//! and the first run after it makes the walk, wherever the position stands. That
//! day is counted apart from the one of a walk not swept after (step 3). Where both
//! are due, one walk serves both, and it is swept unread as that one is.
//!
//! **Such a walk from a position that names no ticket retires nothing.** A position
//! an earlier build left in 2099 is one, and nothing could be asked about a live
//! ticket the index lacks. The walk stores the names it met and owes another a day
//! later, which is compared with them.
//!
//! # The two things the cursor layer is owed
//!
//! [`JiraCursor::since`] documents them and this is where they are honoured;
//! they fail in different places, so neither substitutes for the other.
//!
//! * **The previous watermark in [`Bounds`]**, so a re-delivered *older* item
//!   cannot drag the position backwards.
//! * **`seen_in_window` is every record the run saw**, skipped ones included --
//!   `seen` records what the *window* contained, not what crossed the SPI. A
//!   run that reports only what it emitted forgets, every run, whatever it
//!   recognised that run, and an idle poll never settles. The watermark holds
//!   perfectly while that happens, which is why the sequence that shows it is
//!   *one new issue and then an idle poll*, never a full sync and then one.
//!
//! # What "already delivered" means, and what it costs to get wrong
//!
//! An issue is recognised by [`knobas_source::fingerprint`] of the raw `/search` record and
//! **not** by its `updated` (issue #345, cursor version 2). `/search` reports
//! `updated` to the second, an issue changes in milliseconds, and this run is
//! fired after every landed write -- so keying on the timestamp dropped, for
//! ever, any change that landed in the same second as the one a run had just
//! recorded. The fingerprint is computed here, before the skip decision and before
//! `complete`, which is what keeps the comparison like-for-like across runs
//! without costing a request per issue.
//!
//! What that leaves, said plainly because it is #345's own shape: the
//! fingerprint covers what the skip decision sees, and `complete` then puts
//! more into what the sink receives. A change confined to a comment or worklog
//! beyond a truncated container, where the count does not move either, is
//! invisible to it, and if it also lands inside the second a previous run
//! recorded, that run skips it. That is narrower than the hole it replaced:
//! `(key, updated)` was blind to the same change and to every change that
//! needed no such coincidence.

use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};

use chrono::{DateTime, Utc};
use futures_util::{StreamExt, stream};
use knobas_http::{Offset, PageWalk, Walked};
use knobas_source::watermark::Bounds;
use knobas_source::{Sink, SourceError};

use crate::api::JiraApi;
use crate::cursor::{JIRA_AHEAD_CAP, JiraCursor, KnownProject, Tickets};
use crate::jql::{Within, build_ceiling_jql, build_jql, build_keys_jql};
use crate::map;
use crate::model::{RawIssue, SearchPage, ServerInfo};
use crate::refresh::held_by;
use crate::walk::{IssueWalk, SkippedTicket, WalkStep, is_page_failure};
use crate::{JiraConfig, time::parse_jira_time};

/// [`BASE_FIELDS`] without `comment` and `worklog`: the thinner field list
/// [`IssueWalk`] falls back to when a single ticket breaks `/search` (#3229).
const THIN_BASE_FIELDS: &str = "summary,description,issuetype,status,priority,assignee,reporter,\
project,created,updated,labels,parent,resolution,issuelinks,timeoriginalestimate,timespent,\
attachment";

/// The fields `/search` is asked for.
///
/// Explicit rather than Jira's `*navigable` default: a deterministic payload,
/// a smaller response, and no surprise when an instance changes its navigable
/// set. `comment` and `worklog` are in the list -- neither is navigable -- so
/// the common case costs one request per page instead of one per issue.
///
/// **Why these eighteen (issue #32), nineteen since #2404.** This list used to stop after twelve,
/// and the reason it gave was the wrong way round: `knobas-mockd` validated
/// `fields=` against a closed set, so anything wider was a 400 plus a recorded
/// `UnknownField` violation, and the list "stopped where the certification
/// stopped". That makes a mock's coverage decide what production fetches. The
/// mock is there to certify the query, not to bound it, so mockd's set was
/// widened first (its deviation 5) and this follows.
///
/// **`attachment` joined in #2404**, the nineteenth: the ticket page's
/// attachment list, which the descriptor's `attachments` path projects. The
/// list, never the bytes. Every ticket mirrored before it holds no
/// `fields.attachment`, so the change bumped [`crate::cursor`]'s
/// `CURSOR_VERSION` to 5, which orders one full re-sync of every Jira source
/// on the first run after the upgrade: the rule below, applied.
///
/// The six that came back are `labels`, `parent`, `resolution`, `issuelinks`,
/// `timeoriginalestimate` and `timespent`. The reader is **`payload`**: spec
/// §3a keeps the raw record precisely so a later, smarter mapping can
/// re-project existing data without re-syncing, and the §3a generic detail
/// view renders out of it. So the TeamCity rule -- ask for nothing no reader
/// looks at -- lands differently here: a name left out of this list is not a
/// slightly larger response saved, it is data the mirror never holds, and
/// recovering it costs a full re-fetch of every issue in the source. `parent`
/// in particular is where epic membership lives, which is what the Contexts
/// work reads.
///
/// `components`, `fixVersions` and `timeestimate` are still out, and now for
/// their own reason rather than for mockd's: the Tidewater fixture records no
/// source for any of them, so mockd would have to invent one, and an invented
/// value reaches `payload` and the search index as if the dataset had said it
/// (the #28 ruling). They are one fixture field away, not one constant away.
///
/// Certified at the wire, not here: `tests/it/mockd.rs`'s
/// `a_synced_issue_carries_epic_membership_links_and_resolution` runs this
/// exact query against the mock and ends in `assert_no_violations()`, so a
/// name this instance would refuse fails there rather than silently thinning
/// the payload in production.
const BASE_FIELDS: &str = "summary,description,issuetype,status,priority,assignee,reporter,\
project,created,updated,labels,parent,resolution,issuelinks,timeoriginalestimate,timespent,\
attachment,comment,worklog";

/// A stop so a server that keeps reporting "more" cannot spin a run forever.
/// It counts requests, the walk's asks from further back included
/// (`crate::walk`); at the default page size it is about half a million
/// issues.
///
/// Reaching it is a **failure**, never a quiet end to the walk. The one kind
/// this adapter emits claims `full_sync_exhaustive: true`, which is the
/// engine's licence to tombstone every row a `cursor: None` run did not
/// return, and since #2186 every row any walk from no watermark did not
/// return (a changed scope, an unreadable cursor), unless Jira still has one of
/// them in scope (#3186) or they are more than a run asks for (#3206) -- so a truncated walk reported as `Ok` authorises deleting whatever
/// fell off the end. The query is `ORDER BY created ASC`, so what falls off
/// the end is the *most recently filed* work: the tickets someone is looking
/// at today. And it is not a first-sync-only hazard, because any later
/// `cursor: None` run re-enters the same path against a populated mirror.
///
/// An incremental run gets the same refusal, and unconditionally. Two reasons,
/// the second of which was found by mutating the first away:
///
/// 1. The stop exists for a server that mispages -- one that keeps reporting
///    "more" without delivering it -- and "progress" measured against such a
///    server is progress against a number it is getting wrong, so advancing a
///    watermark on that basis skips whatever sat in the gap.
/// 2. **It is the only thing that terminates the loop.** The other exit is
///    the records read reaching `total`, and `total` is the very number the server is
///    inflating. Restricting the refusal to full syncs -- which looks like the
///    careful, narrower fix, since no sweep follows an incremental -- makes an
///    incremental against such a server run forever. Verified: the test below
///    does not terminate in 180 s with `&& cursor.is_none()` added here.
///
/// A source genuinely this large is narrowed with `projects` or `jql_filter`,
/// which is what the message says.
const MAX_PAGES: u32 = 5_000;

/// How many `GET /issue/{key}/worklog` a page's completion has in flight at
/// once (#2167). Data Center inlines at most 20 worklogs per issue in
/// `/search`, so every issue with more costs one read; one at a time, each
/// waiting its turn at the limiter, 200 such issues took a 1500-issue run
/// from 8.1 s to 45.2 s (#2163). Eight keeps the reads inside the default
/// burst of 40 (interfaces §4.1) with room for the walk's own pages.
const WORKLOG_READS_IN_FLIGHT: usize = 8;

/// The unit of the walk reading: the UI prints "120 of 300 issues".
const ISSUES: &str = "issues";

/// How long a whole walk of one scope is not swept after because the search
/// index lacks a ticket Jira still has (#3186), because the walk missed more
/// than a run asks for (#3206), or because Jira didn't say what became of a
/// ticket or a project (#3211, #3220). Then it is made again and swept, so a
/// ticket the index never lists can't keep what left the scope in the mirror for
/// good.
///
/// Also how long after a whole walk for a position past Jira's present no other is
/// made for that (#3227).
const SWEPT_AFTER_HOURS: i64 = 24;

/// How many tickets a whole walk missed a run asks Jira for, one after another
/// (#3206). A project whose key was changed, or a new filter, can leave every
/// ticket of it unmet. A judgment, not measured: a minute or so of requests.
///
/// Also how many projects out of the list it asks about (#3211), by up to
/// [`READS_OF_A_PROJECT_OUT_OF_THE_LIST`] tickets each. So a run makes 2,000 of
/// these requests at most, and so does each that repeats it while the removal is
/// held.
const READS_AFTER_A_WHOLE_WALK: usize = 500;

/// How many tickets of a project that is out of the list a run asks for, to
/// learn whether the project was renamed (#3211). One may have been deleted,
/// moved by itself or refused, or answers under a key out of scope, and then
/// says nothing of the project.
const READS_OF_A_PROJECT_OUT_OF_THE_LIST: usize = 3;

/// How many offsets the ceiling probe tries before giving up on witnessing a
/// ceiling when the newest ticket breaks `/search` (#3229).
const CEILING_PROBE_TRIES: u32 = 3;

/// How many keys or project names a `left_out` clause lists before summarising
/// the rest, matching `crate::views::NAMED_IN_THE_LINE`.
const NAMED_IN_THE_LINE: usize = 3;

/// How often an incremental run checks the in-scope key set (`fields=key`) for
/// tickets that entered the scope with an `updated` older than the watermark
/// (#3240).
const KEY_SWEEP_INTERVAL_HOURS: i64 = 24;

/// Page size for the periodic `fields=key` sweep (#3240): Jira Data Center's
/// search maximum, matching `views::KEYS_PAGE`.
const KEY_SWEEP_PAGE_SIZE: u32 = 1_000;

/// Cap on `fields=key` pages read in one periodic key-set check (#3240).
const KEY_SWEEP_MAX_PAGES: u32 = 200;

/// Maximum previously unseen keys fetched in one incremental run (#3240) so a
/// large historical import spreads cleanly across runs instead of blowing one
/// sync's budget. Any remainder is carried forward by leaving `key_sweep_at`
/// unchanged until caught up.
const KEY_SWEEP_FETCH_LIMIT: usize = 500;

/// Maximum keys placed in a single `key in (…)` search request (#3240), keeping
/// query strings compact well under URL limits.
const KEY_SWEEP_BATCH_SIZE: usize = 50;

/// How often an incremental run checks projects via
/// `GET /rest/api/2/project/{key}?expand=projectKeys` for key renames (#3209).
const PROJECT_CHECK_INTERVAL_HOURS: i64 = 24;

/// Maximum distinct projects checked via `project_meta` in one run (#3209).
const MAX_PROJECTS_TO_CHECK: usize = 50;

/// What reading a ticket's truncated comments or worklogs ended in (#3228).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Completion {
    /// Complete, or no completion request was needed.
    Complete,
    /// Jira answered 404: leave the ticket out and unmet.
    NotFound,
    /// Failed with something other than 401 or 404: hand the search's record
    /// as-is and report it in `left_out`.
    Degraded,
}

/// What the run-start ceiling probe resolved for the walk (#3229, #3230).
struct ResolvedScope {
    /// The configuration walked (may hold a subset of `self.cfg.projects` when
    /// some configured projects answered HTTP 400 individually).
    walk_cfg: JiraConfig,
    /// Configured projects that answered HTTP 400 individually (#3230).
    failed_projects: Vec<String>,
    /// The witnessed ceiling across the accessible scope.
    ceiling: Option<DateTime<Utc>>,
}

/// One issue of a page, read: whether the run delivers it (the overlap
/// re-delivered it if not), its `updated` (the watermark's input), and the
/// result of its worklog completion.
struct PageIssue {
    raw: RawIssue,
    deliver: bool,
    updated: Option<DateTime<Utc>>,
    worklog: Completion,
}

pub(crate) struct SyncRun<'a> {
    pub api: &'a (dyn JiraApi + 'a),
    pub cfg: &'a JiraConfig,
    /// The instance id -- the `EntityRef` namespace (P10), not the adapter kind.
    pub source_id: &'a str,
    pub base_url: &'a str,
    /// When the run starts, by this machine's clock. It decides when a whole walk
    /// is made again, for a sweep that is owed (#3186) or for a position past
    /// Jira's present (#3227), and it is the present where Jira doesn't say its own.
    pub now: DateTime<Utc>,
}

impl SyncRun<'_> {
    pub(crate) async fn run(
        &self,
        cursor: Option<String>,
        sink: &mut (dyn Sink + Send),
    ) -> Result<String, SourceError> {
        self.walk(cursor, None, sink).await
    }

    /// A **backfill**'s walk from the top, handed the position it discards
    /// (`Source::sync_anew`). It hands what `run(None)` does and nothing as
    /// gone. What a run from the discarded position would have found gone, the
    /// position it returns leaves to the next run, which the engine judges
    /// (#2702, #3142):
    ///
    /// * **The whole walk.** Where a run from `discarded` would have walked
    ///   the tickets whole, the engine would have retired what it did not
    ///   return. A backfill sweeps nothing, so the position returned records
    ///   no scope. That matches none, and the next run walks whole.
    /// * **The tickets it did not meet.** They stay named in the position
    ///   returned, and that run asks Jira for them, if they are not too many
    ///   (#3186, #3206).
    /// * **A walk that met no ticket** read nothing (#3227). The position returned is
    ///   then the one discarded, but for the views, so the next run does what it
    ///   would have done without the backfill.
    /// * **A position that stood past Jira's present and names no ticket** (#3227).
    ///   Where this walk met tickets it is the first of the two such a position
    ///   needs. The position returned has their names and the scope, and owes the
    ///   walk that is compared with them a day later. Without the scope that would
    ///   follow at once, off the same index.
    /// * **The views.** They are never said to be walked whole, so one Jira no
    ///   longer lists is found only against the position, which goes on
    ///   holding it. Such a position has no board stamp: the next run reads
    ///   the boards, also inside the hour, and so does the run that carries a
    ///   held removal out. A walk of one view is not offered from it.
    pub(crate) async fn run_anew(
        &self,
        discarded: &str,
        sink: &mut (dyn Sink + Send),
    ) -> Result<String, SourceError> {
        self.walk(None, Some(discarded), sink).await
    }

    /// The walk both share. `discarded` is a backfill's, whose `cursor` is
    /// `None`.
    async fn walk(
        &self,
        cursor: Option<String>,
        discarded: Option<&str>,
        sink: &mut (dyn Sink + Send),
    ) -> Result<String, SourceError> {
        // Who answers, before anything is read (#2704, `crate::identity`).
        crate::identity::confirm(self.api, self.cfg).await?;
        let server: ServerInfo = self.api.server_info().await?;
        let offset = server.offset_secs();
        // Jira's own clock, read once (#3227). This machine's only where Jira
        // doesn't say.
        let server_now = server.server_time.as_deref().and_then(parse_jira_time);
        let present = server_now.unwrap_or(self.now);
        let resolved = self.resolve_scope_and_ceiling(present, offset).await?;
        let ceiling = resolved.ceiling;
        let mut failed_projects = resolved.failed_projects;
        let mut walk_incomplete = !failed_projects.is_empty();
        let parsed = cursor.as_deref().and_then(JiraCursor::parse);
        // A cursor taken under another ticket scope walks this one in full
        // (#2181); one written under this scope is the cursor as it was.
        let scope = crate::jql::scope_key(self.cfg);
        let scope_moved = parsed
            .as_ref()
            .is_some_and(|c| c.scope.as_deref() != Some(scope.as_str()));
        let previous = parsed.map(|c| c.under(&scope));
        // A whole walk of this scope that was not swept after, a day ago
        // (#3186): this run makes it again. Never right after the scope changed,
        // since `under` dropped the day (#3221).
        let overdue = previous.as_ref().is_some_and(|c| self.sweep_is_due(c));
        // A position some ticket dated in the future took past Jira's present
        // (#3227). A run from it finds nothing, and what changed since is unread
        // with no bound known, so this one walks whole. Its names stay, and the
        // walk is compared with them as under a changed scope.
        //
        // Not within a day of the last such walk. Then the position is resumed
        // from, and stores that a walk is owed (`ahead_owed`): the clock may pass
        // it before the day is over, and nothing would tell any more.
        let stands_ahead = previous
            .as_ref()
            .is_some_and(|c| c.is_ahead(offset, present));
        let is_owed = previous.as_ref().is_some_and(|c| c.ahead_owed);
        let within_the_day = previous
            .as_ref()
            .is_some_and(|c| !self.is_a_day_ago(c.ahead_walked_at));
        let ahead = (stands_ahead || is_owed) && !within_the_day;
        let left_alone = stands_ahead && within_the_day;
        if ahead {
            tracing::warn!(
                "jira: the stored position is later than Jira's own clock, or a whole walk is \
                 still owed because one was, so a run from it could miss something; walking the \
                 whole scope once"
            );
        }
        if left_alone && !is_owed && !overdue {
            tracing::warn!(
                "jira: the stored position is later than Jira's own clock, and a whole walk was \
                 made for that within the day; another is owed when the day ends"
            );
        }
        let backfill = discarded.is_some();
        // Periodic project-key rename check (#3209): on an incremental run once
        // every `PROJECT_CHECK_INTERVAL_HOURS`, ask Jira for each project's
        // canonical key and historical `projectKeys`. If a project's key
        // changed, rewind so this run walks the whole scope, mirrors the
        // renamed tickets, and lets the sweep retire the old keys.
        let previous_project_keys = previous
            .as_ref()
            .map(|c| c.project_keys.clone())
            .unwrap_or_default();
        let previous_project_checked_at = previous.as_ref().and_then(|c| c.project_checked_at);
        let mut project_keys = previous_project_keys.clone();
        let mut project_checked_at = previous_project_checked_at;
        let mut project_renamed = false;
        if !backfill
            && !overdue
            && !ahead
            && !left_alone
            && let Some(pos) = previous.as_ref()
            && pos.since(offset).is_some()
            && self.project_check_is_due(pos)
        {
            let projects_to_check = self.projects_to_check(pos);
            if !projects_to_check.is_empty() {
                for project in &projects_to_check {
                    if let Some(meta) = self.api.project_meta(project).await? {
                        let known = KnownProject::from_meta(project, &meta);
                        let canonical_changed = project_keys
                            .get(project)
                            .is_some_and(|prev| prev.key != meta.key);
                        let holds_old_alias = (project.as_str() != meta.key
                            && pos.tickets.names_one_of(project))
                            || meta.project_keys.iter().any(|alias| {
                                alias.as_str() != meta.key && pos.tickets.names_one_of(alias)
                            });
                        if canonical_changed || holds_old_alias {
                            project_renamed = true;
                            tracing::warn!(
                                configured = %project,
                                canonical = %meta.key,
                                "jira: project key changed; walking whole scope to mirror renamed \
                                 tickets and retire old keys"
                            );
                        }
                        project_keys.insert(project.clone(), known);
                    }
                }
                project_checked_at = Some(self.now);
            }
        }
        let previous = match previous {
            Some(position) if overdue || ahead || project_renamed => Some(position.rewound()),
            previous => previous,
        };
        let since = JiraCursor::lower_bound(previous.as_ref(), offset);
        // What a run from the position a backfill discards would have started
        // from, and whether it would have walked whole.
        let discarded = discarded
            .and_then(JiraCursor::parse)
            .map(|c| c.under(&scope));
        let still_owed = backfill && JiraCursor::lower_bound(discarded.as_ref(), offset).is_none();
        let fields = self.fields();
        let thin_fields = self.thin_fields();

        let mut emitted: usize = 0;
        let mut omitted_404: usize = 0;
        let mut skipped_tickets: Vec<SkippedTicket> = Vec::new();
        let mut degraded_tickets: Vec<String> = Vec::new();
        let mut checked_alive = false;
        // Every record this run *saw* in the window -- see the module docs.
        // Skipped ones belong here as much as emitted ones.
        let mut seen_in_window: Vec<crate::cursor::Seen> = Vec::new();
        // Seeded from the previous position, so `None` here means neither
        // the run nor the previous cursor carries a stamp. That the new
        // position never falls below the previous one is `Bounds::previous`'s
        // job in `advanced`, which holds it after the ceiling clamp too.
        let mut watermark: Option<DateTime<Utc>> = previous.as_ref().and_then(|c| c.updated_to);

        // The last page's own total, which the refusal quotes and the walk
        // reading draws against (#1381).
        let mut total = 0;
        // Issues the walk has got through, delivered or skipped: the walk
        // reading's numerator (#1381).
        let mut walked: u64 = 0;
        // Every ticket it met, delivered or already delivered (#3186). A ticket
        // whose comment or worklog read answered 404 is left out and unmet
        // (#3228).
        let mut met = Tickets::default();

        // Paged so an issue leaving the listing cannot hide another
        // (`crate::walk`, #1979), one broken ticket cannot wedge the run
        // (#3229), and a multi-project query that answers 400 falls back to
        // walking each configured project individually (#3230).
        let base_walk_cfg = resolved.walk_cfg;
        let mut pending_cfgs = VecDeque::from([base_walk_cfg.clone()]);
        let mut split_walk_error: Option<SourceError> = None;
        let mut succeeded_walks: usize = 0;
        {
            // O(1) lookup index over `previous.seen` so large future-dated
            // `seen` sets (#3238) do not pay quadratic scan cost during a walk.
            let seen_index = previous.as_ref().map(JiraCursor::seen_index);
            while let Some(walk_cfg) = pending_cfgs.pop_front() {
                let jql = build_jql(&walk_cfg, since, offset);
                let mut walk = IssueWalk::new(
                    self.api,
                    &jql,
                    &fields,
                    &thin_fields,
                    self.cfg.page_size,
                    MAX_PAGES,
                );
                let mut walk_got_page = false;
                loop {
                    let page: SearchPage = match walk.next().await {
                        Ok(WalkStep::Page(page)) => {
                            walk_got_page = true;
                            page
                        }
                        Ok(WalkStep::Skipped(skipped)) => {
                            walk_got_page = true;
                            walk_incomplete = true;
                            if skipped.unreachable && !checked_alive {
                                checked_alive = true;
                                crate::identity::confirm(self.api, self.cfg).await?;
                            }
                            skipped_tickets.push(skipped);
                            sink.walked(walked, Some(u64::from(total).max(walked)), ISSUES)
                                .await;
                            walked += 1;
                            continue;
                        }
                        Ok(WalkStep::End) => {
                            succeeded_walks += 1;
                            break;
                        }
                        Ok(WalkStep::Capped) => {
                            // Not a `break`: see the note on MAX_PAGES. Leaving the
                            // loop here and returning `Ok` would hand the engine a
                            // partial walk wearing a completed one's clothes.
                            return Err(SourceError::protocol(format!(
                                "the Jira search did not reach its own reported total of {total} \
                                 issues within {MAX_PAGES} pages of {}; refusing to report a \
                                 partial walk as a completed sync. Narrow this source with \
                                 `projects` or `jql_filter`.",
                                self.cfg.page_size
                            )));
                        }
                        Err(error)
                            if error.status() == Some(400)
                                && !walk_got_page
                                && walk_cfg.jql_filter.is_none()
                                && unique_projects(&walk_cfg.projects).len() > 1 =>
                        {
                            split_walk_error.get_or_insert(error);
                            for project in unique_projects(&walk_cfg.projects) {
                                pending_cfgs.push_back(JiraConfig {
                                    projects: vec![project],
                                    ..walk_cfg.clone()
                                });
                            }
                            break;
                        }
                        Err(error)
                            if error.status() == Some(400)
                                && !walk_got_page
                                && split_walk_error.is_some()
                                && walk_cfg.projects.len() == 1 =>
                        {
                            let project = walk_cfg.projects[0].clone();
                            tracing::warn!(
                                %project,
                                %error,
                                "jira: configured project answered 400 during walk; leaving it out"
                            );
                            if !failed_projects.contains(&project) {
                                failed_projects.push(project);
                            }
                            walk_incomplete = true;
                            break;
                        }
                        Err(error) => return Err(error),
                    };
                    total = page.total;
                    let mut page_issues: Vec<PageIssue> = Vec::new();
                    for raw in page.issues {
                        let updated = raw
                            .issue
                            .fields
                            .updated
                            .as_deref()
                            .and_then(parse_jira_time);
                        // Taken before `complete`, which is what makes the value
                        // comparable across runs -- see the module docs, *What
                        // "already delivered" means*.
                        let fingerprint = knobas_source::fingerprint::of(&raw.raw);
                        if let Some(u) = updated {
                            seen_in_window.push(crate::cursor::Seen {
                                k: raw.issue.key.clone(),
                                u,
                                h: fingerprint.clone(),
                            });
                        }
                        // The overlap exists so nothing is missed; this is what keeps
                        // it from also meaning "everything arrives twice".
                        let deliver = !seen_index.as_ref().is_some_and(|idx| {
                            idx.contains(&(raw.issue.key.as_str(), fingerprint.as_str()))
                        });
                        page_issues.push(PageIssue {
                            raw,
                            deliver,
                            updated,
                            worklog: Completion::Complete,
                        });
                    }
                    // Before any of the page reaches the sink, so a 401 fails the
                    // run with nothing on the page pushed (#2167, #3228).
                    let due_indices: Vec<usize> = page_issues
                        .iter()
                        .enumerate()
                        .filter(|(_, issue)| issue.deliver)
                        .map(|(at, _)| at)
                        .collect();
                    let mut due: Vec<&mut RawIssue> = page_issues
                        .iter_mut()
                        .filter(|issue| issue.deliver)
                        .map(|issue| &mut issue.raw)
                        .collect();
                    let worklog_outcomes = self.complete_worklogs(&mut due).await?;
                    for (at, outcome) in due_indices.into_iter().zip(worklog_outcomes) {
                        page_issues[at].worklog = outcome;
                    }
                    for PageIssue {
                        mut raw,
                        deliver,
                        updated,
                        worklog,
                    } in page_issues
                    {
                        // Before each issue, over the search's own total, so an
                        // incremental run that pushes nothing still moves the bar.
                        // A total that shrank under the run never reads below `done`.
                        sink.walked(walked, Some(u64::from(total).max(walked)), ISSUES)
                            .await;
                        walked += 1;
                        if !deliver {
                            met.insert(&raw.issue.key);
                            continue;
                        }
                        if worklog == Completion::NotFound {
                            walk_incomplete = true;
                            omitted_404 += 1;
                            if let Some(u) = updated {
                                watermark = Some(watermark.map_or(u, |w| w.max(u)));
                            }
                            continue;
                        }
                        let comment = self.complete_comments(&mut raw).await?;
                        if comment == Completion::NotFound {
                            walk_incomplete = true;
                            omitted_404 += 1;
                            if let Some(u) = updated {
                                watermark = Some(watermark.map_or(u, |w| w.max(u)));
                            }
                            continue;
                        }
                        if (worklog == Completion::Degraded || comment == Completion::Degraded)
                            && !degraded_tickets.contains(&raw.issue.key)
                        {
                            degraded_tickets.push(raw.issue.key.clone());
                        }
                        met.insert(&raw.issue.key);
                        let item = self.item_of(&raw);
                        // Sink failures are never swallowed (SPI doc on `Source::sync`).
                        sink.item(item).await?;
                        emitted += 1;
                        if let Some(u) = updated {
                            watermark = Some(watermark.map_or(u, |w| w.max(u)));
                        }
                    }
                }
            }
        }
        if let Some(error) = split_walk_error
            && succeeded_walks == 0
        {
            return Err(error);
        }

        // Periodic key-set sweep (#3240): on an incremental run once every
        // `KEY_SWEEP_INTERVAL_HOURS`, list `fields=key` in scope and fetch any
        // keys not yet known to the cursor (e.g., imported or moved tickets
        // carrying an `updated` older than the watermark). Bounded per run so a
        // huge import spreads across runs cleanly; zero full fetches when
        // nothing is missing.
        let mut key_sweep_at = previous
            .as_ref()
            .or(discarded.as_ref())
            .and_then(|c| c.key_sweep_at);
        if since.is_some()
            && !backfill
            && !left_alone
            && let Some(pos) = previous.as_ref()
            && self.key_sweep_is_due(pos)
        {
            let key_sweep_cfg = if failed_projects.is_empty() {
                base_walk_cfg
            } else {
                JiraConfig {
                    projects: base_walk_cfg
                        .projects
                        .into_iter()
                        .filter(|p| !failed_projects.contains(p))
                        .collect(),
                    ..base_walk_cfg
                }
            };
            let mut known = pos.tickets.clone();
            known.extend(&met);
            match self
                .key_sweep_missing(&key_sweep_cfg, offset, &known)
                .await?
            {
                None => {
                    // Rejected or unavailable: skip gracefully until the next interval.
                    key_sweep_at = Some(self.now);
                }
                Some(missing) if missing.is_empty() => {
                    // Nothing missing: zero full ticket fetches.
                    key_sweep_at = Some(self.now);
                }
                Some(missing) => {
                    let has_remainder = missing.len() > KEY_SWEEP_FETCH_LIMIT;
                    let batch = &missing[..missing.len().min(KEY_SWEEP_FETCH_LIMIT)];
                    let chunk_size = (self.cfg.page_size as usize).clamp(1, KEY_SWEEP_BATCH_SIZE);
                    let mut batch_incomplete = false;
                    for chunk in batch.chunks(chunk_size) {
                        let jql = build_keys_jql(&key_sweep_cfg, chunk);
                        let mut walk = IssueWalk::new(
                            self.api,
                            &jql,
                            &fields,
                            &thin_fields,
                            self.cfg.page_size,
                            MAX_PAGES,
                        );
                        loop {
                            let page = match walk.next().await {
                                Ok(WalkStep::Page(page)) => page,
                                Ok(WalkStep::Skipped(skipped)) => {
                                    if skipped.unreachable && !checked_alive {
                                        checked_alive = true;
                                        crate::identity::confirm(self.api, self.cfg).await?;
                                    }
                                    skipped_tickets.push(skipped);
                                    continue;
                                }
                                Ok(WalkStep::End | WalkStep::Capped) => break,
                                Err(error) if is_401(&error) => return Err(error),
                                Err(error) => {
                                    tracing::warn!(
                                        %error,
                                        "jira: failed to fetch missing tickets discovered by \
                                         key-set check; will retry on next run"
                                    );
                                    batch_incomplete = true;
                                    break;
                                }
                            };
                            let mut page_issues: Vec<PageIssue> = Vec::new();
                            for raw in page.issues {
                                let updated = raw
                                    .issue
                                    .fields
                                    .updated
                                    .as_deref()
                                    .and_then(parse_jira_time);
                                let fingerprint = knobas_source::fingerprint::of(&raw.raw);
                                if let Some(u) = updated {
                                    seen_in_window.push(crate::cursor::Seen {
                                        k: raw.issue.key.clone(),
                                        u,
                                        h: fingerprint,
                                    });
                                }
                                page_issues.push(PageIssue {
                                    raw,
                                    deliver: true,
                                    updated,
                                    worklog: Completion::Complete,
                                });
                            }
                            let mut due: Vec<&mut RawIssue> =
                                page_issues.iter_mut().map(|issue| &mut issue.raw).collect();
                            let worklog_outcomes = self.complete_worklogs(&mut due).await?;
                            for (issue, outcome) in page_issues.iter_mut().zip(worklog_outcomes) {
                                issue.worklog = outcome;
                            }
                            for PageIssue {
                                mut raw,
                                updated,
                                worklog,
                                ..
                            } in page_issues
                            {
                                if worklog == Completion::NotFound {
                                    omitted_404 += 1;
                                    continue;
                                }
                                let comment = self.complete_comments(&mut raw).await?;
                                if comment == Completion::NotFound {
                                    omitted_404 += 1;
                                    continue;
                                }
                                if (worklog == Completion::Degraded
                                    || comment == Completion::Degraded)
                                    && !degraded_tickets.contains(&raw.issue.key)
                                {
                                    degraded_tickets.push(raw.issue.key.clone());
                                }
                                met.insert(&raw.issue.key);
                                let item = self.item_of(&raw);
                                sink.item(item).await?;
                                emitted += 1;
                                if let Some(u) = updated {
                                    watermark = Some(watermark.map_or(u, |w| w.max(u)));
                                }
                            }
                        }
                        if batch_incomplete {
                            break;
                        }
                    }
                    if !has_remainder && !batch_incomplete {
                        key_sweep_at = Some(self.now);
                    }
                }
            }
        }

        // Once after the last issue (#1381).
        sink.walked(walked, Some(u64::from(total).max(walked)), ISSUES)
            .await;

        // The Jira views (#877), after the issues: their keys are the issues'
        // keys, and a view read first would name tickets this run had not yet
        // mirrored.
        // Bounded (#1700, ruling D6): every board's and favourite's keys are
        // paged through on a read, so an idle run within the hour skips it and
        // carries the last read's views forward. A source with no views to
        // read asks nothing, so it always "reads".
        let read_views = emitted > 0
            || crate::views::due(
                previous.as_ref().and_then(|c| c.board_read.as_ref()),
                server_now,
                self.cfg,
            );
        // What the mirror was last handed, as the stored position says, the
        // one a backfill discards included.
        let delivered = previous
            .as_ref()
            .or(discarded.as_ref())
            .map(|c| c.views.as_slice())
            .unwrap_or_default();
        let mut views_emitted = 0_usize;
        let (now, board_read, views_line): (Vec<crate::cursor::SeenView>, _, Option<String>) =
            if read_views {
                let read = crate::views::read(self.api, self.cfg, self.base_url).await?;
                let mut now: Vec<crate::cursor::SeenView> = read
                    .views
                    .iter()
                    .map(|view| crate::cursor::SeenView {
                        k: view.key.clone(),
                        h: knobas_source::fingerprint::of(&view.payload),
                    })
                    .collect();
                for (view, seen) in read.views.iter().zip(&now) {
                    if !backfill && delivered.contains(seen) {
                        continue;
                    }
                    sink.item(crate::views::item(self.source_id, view)).await?;
                    views_emitted += 1;
                }
                let line = read.line();
                // The views gone from Jira that a backfill leaves to the next run.
                let mut kept: Vec<crate::cursor::SeenView> = Vec::new();
                for old in delivered {
                    if now.iter().any(|seen| seen.k == old.k) {
                        continue;
                    }
                    // Boards Jira Software would not list (#2374), and views a
                    // failed call could have given (#3226), are not deleted in
                    // Jira: they stay as they were, neither re-sent nor gone,
                    // until a read answers again. A backfill hands every view, so
                    // it owes the ones it could not read.
                    if read.keeps(&old.k) {
                        let mut stays = old.clone();
                        if backfill {
                            stays.h.clear();
                        }
                        now.push(stays);
                        continue;
                    }
                    if backfill {
                        kept.push(old.clone());
                        continue;
                    }
                    sink.item(crate::views::gone(self.source_id, &old.k))
                        .await?;
                    views_emitted += 1;
                }
                // A refused listing read no board, so the hour does not restart
                // on it: the next run asks again. Nor on a read that left a view
                // to the next run. It does on one that kept a view it could not
                // read (#3226), or one broken board would have every run read all.
                let board_read = if read.boards_refused || !kept.is_empty() {
                    let stood = previous.as_ref().and_then(|c| c.board_read.clone());
                    stood.map(|stood| crate::cursor::BoardRead {
                        left_out: None,
                        ..stood
                    })
                } else {
                    server_now
                        .filter(|_| crate::views::reads_any(self.cfg))
                        .map(|at| crate::cursor::BoardRead {
                            at,
                            scope: crate::views::scope(self.cfg),
                            left_out: line.clone(),
                        })
                };
                now.extend(kept);
                (now, board_read, line)
            } else {
                let board_read = previous.as_ref().and_then(|c| c.board_read.clone());
                let line = board_read.as_ref().and_then(|read| read.left_out.clone());
                (delivered.to_vec(), board_read, line)
            };

        if let Some(line) = left_out_line(
            &failed_projects,
            &skipped_tickets,
            &degraded_tickets,
            views_line.as_deref(),
        ) {
            sink.left_out(&line).await;
        }

        // A walk from no watermark read the whole ticket scope, whatever the
        // engine handed us: say so, so it reconciles the tickets this walk
        // did not return (#2186) -- a project taken out of the scope, a
        // ticket the new filter no longer matches. The views are read against
        // what was delivered, not walked whole, and say nothing.
        //
        // Not where the walk met no ticket, which the engine never sweeps
        // after. Nor where the walk was incomplete: a ticket left out on 404
        // (#3228), skipped after failing search (#3229), or a configured
        // project that answered 400 (#3230). Nor, for a day, where it missed
        // more than a run asks for (#3206), where Jira didn't say what became
        // of a project or a ticket, or where Jira still has a ticket that its
        // index lacks (#3186): nothing can be handed for it, because an item is
        // made of the search's record alone, so only a run that isn't swept
        // after keeps it. A backfill is never swept after and asks nothing.
        //
        // Nor where the position stood past Jira's present and names no ticket
        // (#3227). Nobody asked for this walk, and it has nothing to be compared
        // with: a live ticket that the index lacks now would leave. It stores the
        // names, and another walk is owed a day later. Not by `unswept_since`, whose
        // walk is swept unread. So it is after a backfill over such a position, or over
        // one that still owes a walk for it.
        let stood = previous.as_ref().or(discarded.as_ref());
        let owed_before = stood.is_some_and(|c| c.ahead_owed);
        let unread_ahead = discarded
            .as_ref()
            .is_some_and(|c| c.is_ahead(offset, present));
        let unread = unread_ahead || (backfill && owed_before);
        let nameless = (ahead || unread) && stood.is_some_and(|c| c.tickets.is_empty());
        // A walk that met no ticket read nothing, and pays nothing.
        let walked_whole = since.is_none() && walked > 0;
        if nameless && walked_whole {
            tracing::warn!(
                "jira: the stored position names no ticket to compare this whole walk with, so \
                 no ticket is retired after it; it is made again in a day"
            );
        }
        let ahead_walked_at = if (ahead || nameless) && walked_whole {
            Some(self.now)
        } else {
            stood.and_then(|c| c.ahead_walked_at)
        };
        // Also after a backfill that met nothing over a position past the present: the
        // clock may pass it before the next run looks.
        let ahead_owed = !walked_whole && (owed_before || left_alone || unread_ahead);
        let mut tickets = stood.map(|c| c.tickets.clone()).unwrap_or_default();
        let mut unswept_since = stood.and_then(|c| c.unswept_since);
        let mut swept = walked_whole && !nameless && !walk_incomplete;
        if walked_whole
            && !nameless
            && !backfill
            && walk_incomplete
            && (overdue || unswept_since.is_none())
        {
            // Keep a day before retrying a whole walk; never sweep while the
            // walk itself is incomplete (#3228, #3229, #3230).
            unswept_since = Some(self.now);
        }
        if swept
            && !backfill
            && !overdue
            && self
                .missed_a_live_ticket(&tickets, &met, &mut project_keys)
                .await?
        {
            // The first time, kept: without a watermark each run is a whole walk,
            // and a day begun anew by each would never end.
            unswept_since = unswept_since.or(Some(self.now));
            swept = false;
        }
        // Who answers, once more (#3186). Jira serves a token it can't resolve
        // as nobody, who sees fewer tickets and gets a 404 for the others, and
        // the engine would retire them on this word. That it does so with one
        // that expires during a walk is assumed: no run of ours has seen it.
        if swept {
            crate::identity::confirm(self.api, self.cfg).await?;
            sink.walked_whole(crate::KIND_TICKET).await;
        }
        // The tickets named now: what this walk met, and unless it is swept
        // after, every one named before.
        if swept && !backfill {
            tickets = met;
            unswept_since = None;
        } else {
            tickets.extend(&met);
        }

        // A completed whole walk already walked every ticket in scope, so both
        // 24-hour periodic checks start a fresh interval from now. If a rename-
        // triggered whole walk met no ticket, do not record the new key yet so
        // the next run retries once Jira's index catches up.
        if walked_whole && !walk_incomplete {
            key_sweep_at = Some(self.now);
            project_checked_at = Some(self.now);
        } else if project_renamed && !walked_whole {
            project_keys = previous_project_keys;
            project_checked_at = previous_project_checked_at;
        }

        // Battery clause 2: nothing happened, so the position did not move.
        // Returning the *input string* rather than a re-encoded struct makes
        // that byte-identical by construction.
        // A board read that moved the read stamp is a change to the cursor too,
        // or the hour would never restart. So is a walk that came to be owed
        // (#3227), or a periodic key-set / project-key check that completed
        // (#3240, #3209).
        let stamp_moved = previous.as_ref().is_some_and(|c| {
            c.board_read != board_read
                || c.key_sweep_at != key_sweep_at
                || c.project_checked_at != project_checked_at
                || c.project_keys != project_keys
        }) || (previous.is_none() && board_read.is_some());
        if emitted == 0
            && omitted_404 == 0
            && views_emitted == 0
            && !stamp_moved
            && ahead_owed == owed_before
            && !scope_moved
            && let Some(cursor) = cursor
        {
            return Ok(cursor);
        }
        let bounds = Bounds {
            previous: previous.as_ref().and_then(|c| c.updated_to),
            ceiling,
        };
        let mut next = match (emitted + omitted_404, watermark) {
            // No issue moved: the issue half of the position is where it was.
            // Also where items arrived but neither they nor the previous
            // cursor carry a readable `updated`; advancing to anything would
            // be a guess. An issue with no `updated` at all is therefore
            // re-delivered on every run -- it never enters `seen`, because
            // `advanced` bounds that set by the timestamp such an issue does
            // not have. Real Jira always sets the field, and mockd synthesizes
            // it for the fixture's one null, so this is a tolerated shape and
            // not a supported one.
            //
            // A backfill that met no ticket leaves the half it was to replace
            // (#3227). Without its watermark the next run would walk whole, and be
            // swept after, sooner than the position allows.
            (0, _) | (_, None) => previous
                .or_else(|| discarded.filter(|_| walked == 0))
                .unwrap_or_else(|| JiraCursor::empty(offset)),
            (_, Some(w)) => JiraCursor::advanced(bounds, present, w, offset, &seen_in_window),
        };
        let dated_ahead = seen_in_window.iter().filter(|s| s.u > present).count();
        if dated_ahead > JIRA_AHEAD_CAP {
            tracing::warn!(
                dated_ahead,
                cap = JIRA_AHEAD_CAP,
                "jira: more tickets are dated after Jira's own clock than a position remembers, \
                 so the rest are read again on every run"
            );
        }
        next.views = now;
        next.board_read = board_read;
        next.scope = (!still_owed || (nameless && walked_whole)).then_some(scope);
        next.tickets = tickets;
        next.unswept_since = unswept_since;
        next.ahead_walked_at = ahead_walked_at;
        // After a walk from a position that named nothing another is owed, which has the
        // names this one met. Where it met none, the position left names nothing either
        // and is past the present no more, so the next walk has to be told.
        next.ahead_owed = ahead_owed || nameless;
        next.key_sweep_at = key_sweep_at;
        next.project_keys = project_keys;
        next.project_checked_at = project_checked_at;
        Ok(next.encode())
    }

    /// Whether the periodic `fields=key` sweep (#3240) is due.
    fn key_sweep_is_due(&self, position: &JiraCursor) -> bool {
        !position.tickets.is_empty()
            && position.key_sweep_at.is_none_or(|at| {
                at > self.now || self.now - at >= chrono::Duration::hours(KEY_SWEEP_INTERVAL_HOURS)
            })
    }

    /// Whether the periodic project-key rename check (#3209) is due.
    fn project_check_is_due(&self, position: &JiraCursor) -> bool {
        position.project_checked_at.is_none_or(|at| {
            at > self.now || self.now - at >= chrono::Duration::hours(PROJECT_CHECK_INTERVAL_HOURS)
        })
    }

    /// Which project keys to inspect via `GET /rest/api/2/project/{key}?expand=projectKeys`
    /// (#3209): configured projects when set, else projects already seen in `tickets`.
    fn projects_to_check(&self, position: &JiraCursor) -> Vec<String> {
        if !self.cfg.projects.is_empty() {
            unique_projects(&self.cfg.projects)
                .into_iter()
                .take(MAX_PROJECTS_TO_CHECK)
                .collect()
        } else {
            position
                .tickets
                .project_names()
                .filter(|project| crate::config::is_project_key(project))
                .take(MAX_PROJECTS_TO_CHECK)
                .map(str::to_owned)
                .collect()
        }
    }

    /// Walk `fields=key` over `walk_cfg`'s whole scope (#3240) and return the
    /// valid issue keys not already in `known`.
    ///
    /// Returns `Ok(None)` when the server rejects or fails the keys-only search
    /// so the run skips the check gracefully; 401 still fails immediately.
    async fn key_sweep_missing(
        &self,
        walk_cfg: &JiraConfig,
        offset_secs: i32,
        known: &Tickets,
    ) -> Result<Option<Vec<String>>, SourceError> {
        let jql = build_jql(walk_cfg, None, offset_secs);
        let mut start_at: u32 = 0;
        let mut seen_keys: HashSet<String> = HashSet::new();
        let mut missing: Vec<String> = Vec::new();
        for page_num in 0..KEY_SWEEP_MAX_PAGES {
            match self
                .api
                .search_keys(&jql, start_at, KEY_SWEEP_PAGE_SIZE)
                .await
            {
                Ok(page) => {
                    let count = u32::try_from(page.issues.len()).unwrap_or(u32::MAX);
                    for item in page.issues {
                        if !crate::source::is_issue_key(&item.key) {
                            continue;
                        }
                        if !known.contains(&item.key) && seen_keys.insert(item.key.clone()) {
                            missing.push(item.key);
                        }
                    }
                    if count == 0 {
                        break;
                    }
                    start_at = start_at.saturating_add(count);
                    if start_at >= page.total {
                        break;
                    }
                    if page_num + 1 == KEY_SWEEP_MAX_PAGES {
                        tracing::warn!(
                            total = page.total,
                            pages = KEY_SWEEP_MAX_PAGES,
                            "jira: periodic key-set check reached page cap; checking what was read"
                        );
                    }
                }
                Err(error) if is_401(&error) => return Err(error),
                Err(error) => {
                    tracing::warn!(
                        %error,
                        "jira: periodic key-set check failed; skipping until next interval"
                    );
                    return Ok(None);
                }
            }
        }
        Ok(Some(missing))
    }

    /// Whether the whole walk `position` was not swept after is to be made
    /// again. A time later than now is a clock that was set back, and holds
    /// nothing.
    ///
    /// The day is counted by this machine's clock. A clock that was wrong when the
    /// time was stored and is right at a later run ends the day early, in either
    /// direction, and that walk is swept unread. Jira's clock can be wrong the
    /// same way, so taking it would close nothing.
    fn sweep_is_due(&self, position: &JiraCursor) -> bool {
        position.unswept_since.is_some() && self.is_a_day_ago(position.unswept_since)
    }

    /// Whether `at` is a day ago, or never was. A time later than now is a clock
    /// that was set back, and holds nothing.
    fn is_a_day_ago(&self, at: Option<DateTime<Utc>>) -> bool {
        at.is_none_or(|at| {
            at > self.now || self.now - at >= chrono::Duration::hours(SWEPT_AFTER_HOURS)
        })
    }

    /// Whether a whole walk missed a ticket of `named` that Jira has in scope
    /// (#3186): the search index lacks it, or did when the walk passed. One is
    /// enough to keep the sweep away, and then the other reads protect nothing,
    /// so they stop at the first.
    ///
    /// **Not asked of more than [`READS_AFTER_A_WHOLE_WALK`]** (#3206). With more
    /// the answer is yes, unread: the rest would be unknown, and the run could
    /// not say whole either way. The walk a day later is swept without a read.
    ///
    /// **A project that is out of scope may be in it under a new key** (#3211):
    /// the reader put the new one in the list, and that is what made this walk.
    /// Each such project is asked first, and one that was renamed has its names
    /// judged like any others. The first answer that shows a missed ticket, or
    /// that is none, ends the reads.
    async fn missed_a_live_ticket(
        &self,
        named: &Tickets,
        met: &Tickets,
        known_projects: &mut BTreeMap<String, KnownProject>,
    ) -> Result<bool, SourceError> {
        // #3209: when a configured project list does not match `met` one-to-one
        // (e.g. a listed project showed no tickets or appeared under another
        // key), fetch `expand=projectKeys` metadata so `may_be_in_scope` uses
        // the exact set of keys listed projects have had instead of counting
        // distinct prefixes in `met`.
        let listed: BTreeSet<&str> = self.cfg.projects.iter().map(String::as_str).collect();
        let needs_project_history = self.cfg.jql_filter.is_none()
            && !listed.is_empty()
            && (listed.iter().any(|p| !met.names_one_of(p))
                || met.project_names().any(|p| !listed.contains(p)));
        if needs_project_history {
            for &project in &listed {
                if known_projects
                    .get(project)
                    .is_some_and(KnownProject::has_history)
                {
                    continue;
                }
                if let Some(meta) = self.api.project_meta(project).await? {
                    known_projects
                        .insert(project.to_owned(), KnownProject::from_meta(project, &meta));
                }
            }
        }
        let out: Vec<&str> = named
            .project_names()
            .filter(|project| !self.may_be_in_scope(project, met, known_projects))
            .collect();
        if out.len() > READS_AFTER_A_WHOLE_WALK {
            tracing::warn!(
                projects = out.len(),
                "jira: more projects left the scope than a run asks about, so no ticket is \
                 retired after this whole walk; it is made again a day after the first such walk \
                 and then counts"
            );
            return Ok(true);
        }
        let mut renamed = BTreeSet::new();
        for project in out {
            match self
                .was_renamed_into_scope(project, named, met, known_projects)
                .await?
            {
                OutOfTheList::Out => {}
                OutOfTheList::Renamed => {
                    renamed.insert(project);
                }
                OutOfTheList::MissedATicket(key) => {
                    tracing::warn!(
                        key,
                        "jira: a ticket of a project that left the scope could not be read, or is \
                         in scope under another key and was missed, so no ticket is retired after \
                         this whole walk; it is made again a day after the first such walk"
                    );
                    return Ok(true);
                }
            }
        }
        let unmet = named.missing_from(met, |project| {
            renamed.contains(project) || self.may_be_in_scope(project, met, known_projects)
        });
        if unmet.len() > READS_AFTER_A_WHOLE_WALK {
            tracing::warn!(
                unmet = unmet.len(),
                "jira: a whole walk missed more tickets than a run asks for, so none is retired \
                 after it; it is made again a day after the first such walk and then counts"
            );
            return Ok(true);
        }
        for key in unmet {
            if self.the_index_lacks(&key, met, known_projects).await? {
                tracing::warn!(
                    key,
                    "jira: the search index lacks a ticket Jira still has, so no ticket is \
                     retired after this whole walk; it is made again a day after the first such \
                     walk"
                );
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Whether tickets of `project` may be in the source's scope, as far as the
    /// list, any `expand=projectKeys` metadata, and what a whole walk met can
    /// tell. One taken out of the list is not. Nor, by this alone, is one the
    /// reader lists by its new key after a rename:
    /// [`Self::was_renamed_into_scope`] asks about both.
    ///
    /// A project may be listed by a key it had before: Jira goes on accepting
    /// the old one in a search (documented since 6.1, not seen by a run of ours)
    /// and answers the tickets under the new. So a project the walk met is in
    /// scope whatever the list calls it. Where `expand=projectKeys` metadata is
    /// available (#3209), the exact set of keys each listed project has had
    /// replaces the prefix-count heuristic, so a listed project met under two
    /// keys is not miscounted as two projects and cannot hide another listed
    /// project that showed no ticket. Where metadata is unavailable, falls back
    /// to counting unmatched prefixes against unresolved listed projects (#3206).
    fn may_be_in_scope(
        &self,
        project: &str,
        met: &Tickets,
        known_projects: &BTreeMap<String, KnownProject>,
    ) -> bool {
        let listed: BTreeSet<&str> = self.cfg.projects.iter().map(String::as_str).collect();
        if self.cfg.jql_filter.is_some()
            || listed.is_empty()
            || listed.contains(project)
            || met.names_one_of(project)
        {
            return true;
        }
        let mut resolved_listed: usize = 0;
        let mut met_matched_by_resolved: BTreeSet<&str> = BTreeSet::new();
        for &configured in &listed {
            let Some(info) = known_projects
                .get(configured)
                .filter(|info| info.has_history())
            else {
                continue;
            };
            resolved_listed += 1;
            if info.contains_key(project) {
                return true;
            }
            for met_proj in met.project_names() {
                if info.contains_key(met_proj) {
                    met_matched_by_resolved.insert(met_proj);
                }
            }
        }
        let unresolved_listed = listed.len() - resolved_listed;
        if unresolved_listed == 0 {
            return false;
        }
        let unmatched_met = met
            .project_names()
            .filter(|met_proj| !met_matched_by_resolved.contains(met_proj))
            .count();
        unmatched_met < unresolved_listed
    }

    /// Whether `project`, which is out of scope by its key, was renamed to one
    /// that may be in it (#3211).
    ///
    /// Its newest named tickets are asked for by their keys, the newest first,
    /// since it had the least time to be deleted or moved.
    ///
    /// * One that answers under its own key says the project still has it.
    /// * One under another key that may be in scope and that the walk did not meet
    ///   is a live ticket the walk missed, whatever became of the project.
    /// * The same number under the key of a project that may be in scope, where the
    ///   walk met the ticket, says the project was renamed: a ticket moved by
    ///   itself gets the next free number there, and says nothing of the project it
    ///   left. One that got its old number by chance keeps a project that was only
    ///   taken out for a day longer, which is accepted.
    /// * One under a key that is out of scope says nothing, whatever its number. It
    ///   was moved by itself and may have got its old number by chance, or the
    ///   project was renamed out of the scope, which costs all three reads.
    /// * One that is gone says nothing either, nor does one Jira refuses (403).
    ///   An account that lost a project should not keep it for a day.
    /// * Any other failure counts as a missed ticket, where Jira still says who the
    ///   account is ([`Self::answered`]). It may hide one, and a Jira
    ///   that fails would be asked for three tickets of every project while the
    ///   run holds the source's lock.
    ///
    /// Where none says anything the project is out, as it would be unasked. A
    /// ticket moved by itself to a listed project is noticed only if it is asked
    /// for before the first answer that settles the project. Another one leaves
    /// with it, though the index may lack it under its new key. That is accepted.
    /// The position names the old key alone only while no run has met the new one,
    /// so the move is recent, and the next ordinary run hands the ticket under its
    /// new key once the index has it.
    async fn was_renamed_into_scope(
        &self,
        project: &str,
        named: &Tickets,
        met: &Tickets,
        known_projects: &BTreeMap<String, KnownProject>,
    ) -> Result<OutOfTheList, SourceError> {
        for key in named.newest_of(project, READS_OF_A_PROJECT_OUT_OF_THE_LIST) {
            let read = self.api.issue_stamp(&key).await;
            if matches!(&read, Err(error) if error.status() == Some(403)) {
                continue;
            }
            let stamp = match self.answered(&key, read).await? {
                None => return Ok(OutOfTheList::MissedATicket(key)),
                Some(None) => continue,
                Some(Some(stamp)) => stamp,
            };
            if stamp.key == key {
                return Ok(OutOfTheList::Out);
            }
            let now = Tickets::project_of(&stamp.key);
            if !self.may_be_in_scope(now, met, known_projects) {
                continue;
            }
            if !met.contains(&stamp.key) {
                return Ok(OutOfTheList::MissedATicket(key));
            }
            if stamp.key.strip_prefix(now) == key.strip_prefix(project) {
                return Ok(OutOfTheList::Renamed);
            }
        }
        Ok(OutOfTheList::Out)
    }

    /// Whether Jira has the ticket `key`, which a whole walk did not meet, in
    /// scope. The database says whether it is there ([`crate::refresh`] has why
    /// it is asked). One that is gone is the sweep's to retire.
    ///
    /// **One that answers under another key** was moved, or its project was
    /// renamed. Where the walk met it under that key, or it is out of scope by
    /// it, the old row is the sweep's. Otherwise the mirror has nothing but that
    /// row, and the new key is judged as any the walk missed (#3206).
    ///
    /// Which tickets a filter matches only the index can say, and only of a
    /// ticket it holds as new as the database does. The scope is asked last,
    /// since the index may have caught up since the walk.
    ///
    /// As new is to the second, which is all the search reports. A ticket that
    /// left the filter and came back within one second is left to the sweep while
    /// the index holds only the first change. The next ordinary run hands it
    /// again, since that change is inside its window.
    ///
    /// **A read that neither answers nor says the ticket is gone keeps it**
    /// ([`Self::answered`]): failed, the run would leave its position where it was and
    /// make the same walk again, so one such ticket would stop the source for
    /// good.
    async fn the_index_lacks(
        &self,
        key: &str,
        met: &Tickets,
        known_projects: &BTreeMap<String, KnownProject>,
    ) -> Result<bool, SourceError> {
        let read = self.api.issue_stamp(key).await;
        let stamp = match self.answered(key, read).await? {
            None => return Ok(true),
            Some(None) => return Ok(false),
            Some(Some(stamp)) => stamp,
        };
        let now = stamp.key.as_str();
        if now != key
            && (met.contains(now)
                || !self.may_be_in_scope(Tickets::project_of(now), met, known_projects))
        {
            return Ok(false);
        }
        if self.cfg.jql_filter.is_none() {
            return Ok(true);
        }
        let held = held_by(&stamp);
        let anywhere = self.indexed(now, Within::Anywhere, held, "updated").await;
        if self.answered(now, anywhere).await?.flatten().is_none() {
            return Ok(true);
        }
        let scope = self.indexed(now, Within::Scope, held, "updated").await;
        let scope = self.answered(now, scope).await?;
        Ok(scope.is_none_or(|record| record.is_some()))
    }

    /// What a read of the ticket `key` after a whole walk answered, or `None`
    /// where Jira refused or failed it (#3186): then the tickets are kept, and no
    /// other is read.
    ///
    /// **A read that got no answer, and a 401, may be about Jira and not about
    /// the ticket** (#3220). So Jira is asked who the account is. Where it says
    /// so, the failure was the ticket's, and failing the run for it would stop
    /// the source: the next run would make the same walk and the same read.
    /// Where it doesn't, that failure is the run's. It is asked once a run, as
    /// the first read that fails is the last.
    async fn answered<T>(
        &self,
        key: &str,
        read: Result<T, SourceError>,
    ) -> Result<Option<T>, SourceError> {
        let error = match read {
            Ok(answer) => return Ok(Some(answer)),
            Err(error) => error,
        };
        if matches!(
            error,
            SourceError::Unreachable(_)
                | SourceError::Unauthorized {
                    status: None | Some(401)
                }
        ) {
            crate::identity::confirm(self.api, self.cfg).await?;
        }
        tracing::warn!(key, %error, "jira: a ticket asked for after a whole walk could not be read");
        Ok(None)
    }

    /// The run-start probe (#1622), with per-project HTTP 400 fallback (#3230).
    ///
    /// When a configured `projects` list fails with HTTP 400, each configured
    /// project is probed individually: those that answer are walked, the rest
    /// are named in `left_out`, and the walk is marked incomplete so the sweep
    /// does not retire tickets from inaccessible projects. If none answers, the
    /// original 400 is returned.
    async fn resolve_scope_and_ceiling(
        &self,
        present: DateTime<Utc>,
        offset_secs: i32,
    ) -> Result<ResolvedScope, SourceError> {
        match self.ceiling_for(self.cfg, present, offset_secs).await {
            Ok(ceiling) => Ok(ResolvedScope {
                walk_cfg: self.cfg.clone(),
                failed_projects: Vec::new(),
                ceiling,
            }),
            Err(error) if error.status() == Some(400) && self.cfg.jql_filter.is_none() => {
                let projects = unique_projects(&self.cfg.projects);
                if projects.len() <= 1 {
                    return Err(error);
                }
                let mut working: Vec<String> = Vec::new();
                let mut failed: Vec<String> = Vec::new();
                let mut ceiling: Option<DateTime<Utc>> = None;
                for project in projects {
                    let single = JiraConfig {
                        projects: vec![project.clone()],
                        ..self.cfg.clone()
                    };
                    match self.ceiling_for(&single, present, offset_secs).await {
                        Ok(proj_ceiling) => {
                            working.push(project);
                            if let Some(at) = proj_ceiling {
                                ceiling = Some(ceiling.map_or(at, |c| c.max(at)));
                            }
                        }
                        Err(err) if err.status() == Some(400) => {
                            tracing::warn!(
                                %project,
                                %err,
                                "jira: configured project answered 400; leaving it out"
                            );
                            failed.push(project);
                        }
                        Err(err) => return Err(err),
                    }
                }
                if working.is_empty() {
                    return Err(error);
                }
                Ok(ResolvedScope {
                    walk_cfg: JiraConfig {
                        projects: working,
                        ..self.cfg.clone()
                    },
                    failed_projects: failed,
                    ceiling,
                })
            }
            Err(error) => Err(error),
        }
    }

    /// The run-start probe (#1622) for `cfg`: the newest `updated` in `cfg`'s
    /// scope, which the watermark may not pass this run. One row and one
    /// field; `None` for an empty corpus, which clamps nothing.
    ///
    /// A ticket dated after Jira's `present` is no ceiling (#3227): taken for
    /// one, every later query would start there. So the newest one at or before
    /// the present is asked for. Where there is none, nothing is witnessed, and
    /// the watermark is held at the present itself
    /// ([`knobas_source::watermark::advanced`]).
    async fn ceiling_for(
        &self,
        cfg: &JiraConfig,
        present: DateTime<Utc>,
        offset_secs: i32,
    ) -> Result<Option<DateTime<Utc>>, SourceError> {
        let newest = self.newest_for(cfg, None, offset_secs).await?;
        if newest.is_none_or(|at| at <= present) {
            return Ok(newest);
        }
        let before = self.newest_for(cfg, Some(present), offset_secs).await?;
        Ok(before.filter(|at| *at <= present))
    }

    /// The newest `updated` in `cfg`'s scope, `before` a present or of all.
    ///
    /// If the newest ticket breaks `/search` (parse error, body cap, timeout,
    /// or 5xx, #3229), probes up to [`CEILING_PROBE_TRIES`] offsets and falls
    /// back to `None` (clamped by `present` in [`JiraCursor::advanced`]).
    /// Never swallows 401, 403, or 400.
    async fn newest_for(
        &self,
        cfg: &JiraConfig,
        before: Option<DateTime<Utc>>,
        offset_secs: i32,
    ) -> Result<Option<DateTime<Utc>>, SourceError> {
        let jql = build_ceiling_jql(cfg, before, offset_secs);
        for start_at in 0..CEILING_PROBE_TRIES {
            match self.api.search(&jql, start_at, 1, "updated").await {
                Ok(page) => {
                    return Ok(page
                        .issues
                        .first()
                        .and_then(|raw| raw.issue.fields.updated.as_deref())
                        .and_then(parse_jira_time));
                }
                Err(error) if is_page_failure(&error) => {
                    if matches!(error, SourceError::Unreachable(_)) && start_at == 0 {
                        crate::identity::confirm(self.api, self.cfg).await?;
                    }
                    tracing::warn!(
                        start_at,
                        %error,
                        "jira: ceiling probe could not read ticket; trying next offset"
                    );
                }
                Err(error) => return Err(error),
            }
        }
        Ok(None)
    }

    /// Fill in what `/search` truncated. Returns `Ok(false)` when either
    /// completion answered 404 (the ticket is gone).
    ///
    /// A container that is absent is treated as truncated: a server that
    /// ignored `fields=comment` must not be read as "this issue has no
    /// comments" -- that would silently drop the discussion out of the search
    /// corpus.
    pub(crate) async fn complete(&self, raw: &mut RawIssue) -> Result<bool, SourceError> {
        if self.complete_comments(raw).await? == Completion::NotFound {
            return Ok(false);
        }
        let worklogs = self.complete_worklogs(&mut [raw]).await?;
        Ok(worklogs.first() != Some(&Completion::NotFound))
    }

    /// [`complete`](Self::complete)'s comment half, one issue at a time:
    /// Data Center inlines every comment, so it rarely asks anything.
    ///
    /// On 401: fails immediately. On 404: returns [`Completion::NotFound`].
    /// On any other failure (403, 500, timeout, etc.): keeps the search record
    /// as-is and returns [`Completion::Degraded`] (#3228).
    async fn complete_comments(&self, raw: &mut RawIssue) -> Result<Completion, SourceError> {
        let key = raw.issue.key.clone();

        let comments_truncated = match &raw.issue.fields.comment {
            None => true,
            Some(c) => c.total.unwrap_or(0) as usize > c.comments.len(),
        };
        if comments_truncated {
            let mut all = Vec::new();
            // No cap: the walk ends on the server's total or an empty page,
            // as it always has.
            let mut walk = PageWalk::new(Offset, u32::MAX, |start_at| {
                self.api.comments(&key, start_at, self.cfg.page_size)
            });
            loop {
                match walk.next().await {
                    Ok(Walked::Page(page)) => all.extend(page.comments),
                    Ok(Walked::End | Walked::Capped) => break,
                    Err(error) if is_401(&error) => return Err(error),
                    Err(error) if error.status() == Some(404) => {
                        tracing::warn!(
                            %key,
                            %error,
                            "jira: comment read answered 404; leaving ticket out"
                        );
                        return Ok(Completion::NotFound);
                    }
                    Err(error) => {
                        tracing::warn!(
                            %key,
                            %error,
                            "jira: comment read failed; keeping search record as-is"
                        );
                        return Ok(Completion::Degraded);
                    }
                }
            }
            raw.set_comments(all);
        }
        Ok(Completion::Complete)
    }

    /// [`complete`](Self::complete)'s worklog half, for a page of issues at
    /// once: every truncated or absent container is read,
    /// [`WORKLOG_READS_IN_FLIGHT`] at a time (#2167).
    ///
    /// On 401: fails immediately in walk order, dropping reads still in flight.
    /// On 404: records [`Completion::NotFound`]. On any other failure (403,
    /// 500, timeout, etc.): keeps the search record as-is and records
    /// [`Completion::Degraded`] (#3228).
    async fn complete_worklogs(
        &self,
        raws: &mut [&mut RawIssue],
    ) -> Result<Vec<Completion>, SourceError> {
        let mut outcomes = vec![Completion::Complete; raws.len()];
        let due: Vec<(usize, String)> = raws
            .iter()
            .enumerate()
            .filter(|(_, raw)| worklogs_truncated(raw))
            .map(|(at, raw)| (at, raw.issue.key.clone()))
            .collect();
        if due.is_empty() {
            return Ok(outcomes);
        }
        // Collected first: a stream holding the `map` closure across an
        // await is not provably `Send` to the `Source::sync` future.
        // No paging: the WADL declares no query parameters on this
        // resource. What the server returns is what M1 records;
        // `fields.worklog.total` keeps the truth visible. M3's time work
        // uses /rest/api/2/worklog/updated + /worklog/list instead.
        let reads: Vec<_> = due.iter().map(|(_, key)| self.api.worklogs(key)).collect();
        let mut pages = Box::pin(stream::iter(reads).buffered(WORKLOG_READS_IN_FLIGHT));
        let mut due_iter = due.iter();
        while let Some(result) = pages.next().await {
            let Some((at, key)) = due_iter.next() else {
                break;
            };
            match result {
                Ok(page) => raws[*at].set_worklogs(page.worklogs),
                Err(error) if is_401(&error) => return Err(error),
                Err(error) if error.status() == Some(404) => {
                    tracing::warn!(
                        %key,
                        %error,
                        "jira: worklog read answered 404; leaving ticket out"
                    );
                    outcomes[*at] = Completion::NotFound;
                }
                Err(error) => {
                    tracing::warn!(
                        %key,
                        %error,
                        "jira: worklog read failed; keeping search record as-is"
                    );
                    outcomes[*at] = Completion::Degraded;
                }
            }
        }
        Ok(outcomes)
    }

    /// One completed record as the item this source emits for it: the walk's
    /// and a refresh's one mapping (#2097).
    pub(crate) fn item_of(&self, raw: &RawIssue) -> knobas_source::SyncItem {
        map::to_sync_item(
            self.source_id,
            self.base_url,
            self.cfg.epic_link_field.as_deref(),
            self.cfg.sprint_field.as_deref(),
            raw,
        )
    }

    pub(crate) fn fields(&self) -> String {
        self.fields_from(BASE_FIELDS)
    }

    fn thin_fields(&self) -> String {
        self.fields_from(THIN_BASE_FIELDS)
    }

    fn fields_from(&self, base: &str) -> String {
        let mut fields = base.to_owned();
        for extra in self
            .cfg
            .epic_link_field
            .iter()
            .chain(&self.cfg.sprint_field)
        {
            fields.push(',');
            fields.push_str(extra);
        }
        fields
    }
}

/// Whether `error` is a rejected or missing credential (401 or unattributed
/// `Unauthorized`), which must always fail the run immediately.
fn is_401(error: &SourceError) -> bool {
    matches!(
        error,
        SourceError::Unauthorized {
            status: None | Some(401)
        }
    )
}

/// Deduplicate `projects` while preserving configured order.
fn unique_projects(projects: &[String]) -> Vec<String> {
    let mut out = Vec::with_capacity(projects.len());
    for project in projects {
        if !out.contains(project) {
            out.push(project.clone());
        }
    }
    out
}

/// Format a list of keys or project names, naming at most [`NAMED_IN_THE_LINE`]
/// and counting the rest (`"A, B, C and 2 more"`).
fn named_list(items: &[String]) -> String {
    let named = items.len().min(NAMED_IN_THE_LINE);
    let mut out = items[..named].join(", ");
    if items.len() > named {
        out.push_str(&format!(" and {} more", items.len() - named));
    }
    out
}

/// Combine every `Sink::left_out` reason for a run into one line, joined with
/// `"; "`. The sync engine keeps only the last line it receives, so all
/// reasons are combined before calling `sink.left_out`.
fn left_out_line(
    failed_projects: &[String],
    skipped_tickets: &[SkippedTicket],
    degraded_tickets: &[String],
    views_line: Option<&str>,
) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    if !failed_projects.is_empty() {
        parts.push(format!(
            "projects not synced (HTTP 400): {}",
            named_list(failed_projects)
        ));
    }
    if !skipped_tickets.is_empty() {
        let keys: Vec<String> = skipped_tickets
            .iter()
            .filter_map(|s| s.key.clone())
            .collect();
        let unnamed = skipped_tickets.len() - keys.len();
        if keys.is_empty() {
            let noun = if unnamed == 1 { "ticket" } else { "tickets" };
            parts.push(format!("{unnamed} {noun} skipped"));
        } else {
            let named = keys.len().min(NAMED_IN_THE_LINE);
            let rest = (keys.len() - named) + unnamed;
            let mut clause = format!("tickets skipped: {}", keys[..named].join(", "));
            if rest > 0 {
                clause.push_str(&format!(" and {rest} more"));
            }
            parts.push(clause);
        }
    }
    if !degraded_tickets.is_empty() {
        parts.push(format!(
            "comments or worklogs incomplete: {}",
            named_list(degraded_tickets)
        ));
    }
    if let Some(line) = views_line {
        parts.push(line.to_owned());
    }
    (!parts.is_empty()).then(|| parts.join("; "))
}

/// What became of a project that is neither listed nor met
/// ([`SyncRun::was_renamed_into_scope`]).
enum OutOfTheList {
    Out,
    /// To a key that may be in scope.
    Renamed,
    /// Asked for under this key, a ticket is live in scope and was not met, or
    /// Jira failed to say.
    MissedATicket(String),
}

/// Whether a record's worklog container needs reading whole: it carries
/// fewer than its `total`, or it is absent, which is never read as "no
/// worklogs" (see [`SyncRun::complete`]).
fn worklogs_truncated(raw: &RawIssue) -> bool {
    match &raw.issue.fields.worklog {
        None => true,
        Some(w) => w.total.unwrap_or(0) as usize > w.worklogs.len(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // `super::*` already brings in Sink, SourceError, JiraApi, SearchPage and
    // ServerInfo; the fake also has to answer the other three calls.
    use crate::model::{CommentPage, Myself, WorklogPage};
    use knobas_source::contract::{VecSink, Walking};
    use std::collections::HashMap;
    use std::sync::Mutex;

    /// An issue as `/search` would return it, with a comment container that may
    /// claim more comments than it carries.
    fn issue(key: &str, updated: &str, inline: usize, total: usize) -> serde_json::Value {
        serde_json::json!({
            "key": key,
            "fields": {
                "summary": format!("{key} summary"),
                "updated": updated,
                "comment": {
                    "startAt": 0, "maxResults": inline, "total": total,
                    "comments": (0..inline).map(|i| serde_json::json!({
                        "id": format!("{key}-c{i}"), "body": format!("inline {i}")
                    })).collect::<Vec<_>>()
                },
                "worklog": { "startAt": 0, "maxResults": 0, "total": 0, "worklogs": [] }
            }
        })
    }

    #[derive(Clone, Copy)]
    enum SearchFault {
        /// Fails only when full fields (`comment`/`worklog`) are requested.
        FullOnly(u16),
        /// Fails full and thin fields; `fields=key` and `fields=updated` answer.
        FullAndThin(u16),
        /// Fails every search including ceiling (`fields=updated`) and `fields=key`.
        EverySearch(u16),
    }

    struct FakeApi {
        issues: Vec<serde_json::Value>,
        comments: HashMap<String, Vec<serde_json::Value>>,
        worklogs: HashMap<String, Vec<serde_json::Value>>,
        /// The zone `serverInfo` reports and JQL literals are resolved in.
        /// Defaults to `+02:00` like `knobas-mockd`, and deliberately not to
        /// UTC: a fake on UTC cannot tell a watermark rendered in the server's
        /// zone from one rendered in UTC, which is the trap this adapter's
        /// whole `serverInfo` call exists to avoid.
        offset_secs: i32,
        /// The server's clock, after every ticket these tests stamp but for the
        /// ones dated ahead. `None` is a server that doesn't say.
        server_now: Option<DateTime<Utc>>,
        /// A server that never stops promising more: every page carries one
        /// fresh issue and a `total` the walk can never reach.
        endless: bool,
        unauthorized: bool,
        /// Who `/myself` says the credential is; `None` is the anonymous
        /// answer, a 401 (measured on Jira 10.3.24, `live_jira_seeded`'s
        /// `a_rejected_credential_is_a_real_401…`), while every other call
        /// answers as anonymous may.
        answered_as: Option<&'static str>,
        /// Edits made while the walk pages: `(key, updated)` applied to every
        /// page after the first, so an issue the walk has not reached yet
        /// arrives edited and one it already passed does not.
        edited_mid_walk: Vec<(&'static str, &'static str)>,
        /// Milliseconds a key's worklog read takes, so reads can overlap and
        /// finish out of walk order.
        worklog_ms: HashMap<String, u64>,
        /// Per-key worklog completion failures (status code; 0 = unreachable).
        worklog_failures: HashMap<&'static str, u16>,
        /// Per-key comment completion failures (status code; 0 = unreachable).
        comment_failures: HashMap<&'static str, u16>,
        /// Projects that cause any `/search` naming them to answer HTTP 400 (#3230).
        bad_projects: Vec<&'static str>,
        /// Projects that cause only walk `/search` queries to answer HTTP 400 (#3230).
        walk_only_bad_projects: Vec<&'static str>,
        /// Per-project single-project probe failures (e.g. 401 during #3230 fallback).
        project_probe_failures: HashMap<&'static str, u16>,
        /// Per-ticket search failures (#3229).
        search_faults: HashMap<&'static str, SearchFault>,
        /// What the search index holds of a key where that is not the
        /// database's record (`issues`): nothing, or an older one.
        indexed_as: HashMap<&'static str, Option<serde_json::Value>>,
        /// Old key to the key the issue is read under now.
        moved: HashMap<&'static str, &'static str>,
        /// Tickets the index lists only once the walk has passed.
        indexed_after_the_walk: Vec<&'static str>,
        /// A ticket the index lists only from the second question by key on.
        indexed_after_a_question: Option<&'static str>,
        /// A project's former key and the one it has now: a search for the
        /// former answers its tickets under the latter.
        renamed: Option<(&'static str, &'static str)>,
        /// The status every read of one issue by key fails with, 0 for none:
        /// a connection that died.
        issue_status: Option<u16>,
        /// The one key whose read is refused (403).
        refused_key: Option<&'static str>,
        /// The status every search for one key fails with.
        key_search_status: Option<u16>,
        /// The status a periodic `fields=key` sweep fails with (#3240).
        key_sweep_status: Option<u16>,
        /// Responses for `GET /rest/api/2/project/{key}?expand=projectKeys`
        /// (#3209). Absent keys answer `Ok(None)`.
        project_metas: HashMap<&'static str, crate::model::ProjectMeta>,
        /// Optional failure status for `project_meta` calls (e.g. 401).
        project_meta_status: Option<u16>,
        /// How many times `/myself` names the account before it answers as
        /// nobody: a token that expires during the run.
        named_times: Option<usize>,
        calls: Mutex<Vec<String>>,
    }

    impl Default for FakeApi {
        fn default() -> Self {
            Self {
                issues: Vec::new(),
                comments: HashMap::new(),
                worklogs: HashMap::new(),
                offset_secs: 2 * 3600,
                server_now: Some("2026-08-23T14:00:00Z".parse().expect("a time")),
                endless: false,
                unauthorized: false,
                answered_as: Some("mara.lindqvist"),
                edited_mid_walk: Vec::new(),
                worklog_ms: HashMap::new(),
                worklog_failures: HashMap::new(),
                comment_failures: HashMap::new(),
                bad_projects: Vec::new(),
                walk_only_bad_projects: Vec::new(),
                project_probe_failures: HashMap::new(),
                search_faults: HashMap::new(),
                indexed_as: HashMap::new(),
                moved: HashMap::new(),
                indexed_after_the_walk: Vec::new(),
                indexed_after_a_question: None,
                renamed: None,
                issue_status: None,
                refused_key: None,
                key_search_status: None,
                key_sweep_status: None,
                project_metas: HashMap::new(),
                project_meta_status: None,
                named_times: None,
                calls: Mutex::new(Vec::new()),
            }
        }
    }

    impl FakeApi {
        fn calls(&self) -> Vec<String> {
            self.calls.lock().unwrap().clone()
        }
        fn count(&self, prefix: &str) -> usize {
            self.calls()
                .iter()
                .filter(|c| c.starts_with(prefix))
                .count()
        }
        /// Rewrite one issue's `updated`, the way an edit upstream would.
        fn edit(&mut self, key: &str, updated: &str) {
            self.field_of(key)["updated"] = serde_json::json!(updated);
        }

        /// Rewrite one issue's assignee and **leave `updated` where it is** --
        /// the shape issue #345 is about, since `/search` renders two changes
        /// inside one second as one stamp. See
        /// [`two_changes_inside_one_second_are_two_versions_and_both_are_delivered`].
        fn reassign(&mut self, key: &str, name: &str) {
            self.field_of(key)["assignee"] = serde_json::json!({
                "name": name, "displayName": name, "active": true
            });
        }

        /// The records the search answers from.
        fn index(&self) -> Vec<serde_json::Value> {
            self.issues
                .iter()
                .filter_map(|issue| {
                    let key = issue["key"].as_str().unwrap_or_default();
                    match self.indexed_as.get(key) {
                        Some(indexed) => indexed.clone(),
                        None => Some(issue.clone()),
                    }
                })
                .collect()
        }

        /// The keys read from the database, and those asked of the index by
        /// key, since the last look.
        fn asked_by_key(&self) -> Vec<String> {
            let mut calls = self.calls.lock().unwrap();
            let asked = calls
                .iter()
                .filter(|c| c.starts_with("issue:") || c.starts_with("key:"))
                .cloned()
                .collect();
            calls.clear();
            asked
        }

        fn field_of(&mut self, key: &str) -> &mut serde_json::Value {
            let hit = self
                .issues
                .iter_mut()
                .find(|i| i["key"] == key)
                .unwrap_or_else(|| panic!("no {key} in the fake"));
            &mut hit["fields"]
        }
    }

    /// The fake honours the one JQL clause the run depends on. Without it the
    /// incremental tests would prove nothing.
    ///
    /// The literal is resolved **in the server's zone**, never in UTC -- that
    /// is what a real Jira does, what mockd does, and the only reason the
    /// adapter reads `serverInfo.serverTime` at all.
    fn since_of(jql: &str, offset_secs: i32) -> Option<chrono::DateTime<chrono::Utc>> {
        bound_of(jql, "updated >= \"", offset_secs)
    }

    /// The upper bound of the second ceiling probe (#3227).
    fn before_of(jql: &str, offset_secs: i32) -> Option<chrono::DateTime<chrono::Utc>> {
        bound_of(jql, "updated <= \"", offset_secs)
    }

    fn bound_of(
        jql: &str,
        clause: &str,
        offset_secs: i32,
    ) -> Option<chrono::DateTime<chrono::Utc>> {
        use chrono::TimeZone;
        let rest = jql.split(clause).nth(1)?;
        let literal = rest.split('"').next()?;
        let naive = chrono::NaiveDateTime::parse_from_str(literal, "%Y-%m-%d %H:%M").ok()?;
        let zone = chrono::FixedOffset::east_opt(offset_secs)?;
        zone.from_local_datetime(&naive)
            .single()
            .map(|t| t.with_timezone(&chrono::Utc))
    }

    /// Whether `issue` is inside the query's `project in (…)` clause, as Jira
    /// reads it: a query without one names every project.
    fn in_projects(jql: &str, issue: &serde_json::Value) -> bool {
        let Some(rest) = jql.split("project in (").nth(1) else {
            return true;
        };
        let list = rest.split(')').next().unwrap_or_default();
        let project = issue["key"]
            .as_str()
            .and_then(|key| key.split('-').next())
            .unwrap_or_default();
        list.split(", ")
            .any(|quoted| quoted.trim_matches('"') == project)
    }

    /// Whether `issue` matches the query's one filter these tests write,
    /// `priority = High`.
    fn in_filter(jql: &str, issue: &serde_json::Value) -> bool {
        !jql.contains("(priority = High)") || issue["fields"]["priority"]["name"] == "High"
    }

    /// Whether `issue` is inside a `key in (…)` batch-fetch clause (#3240).
    fn in_keys(jql: &str, issue: &serde_json::Value) -> bool {
        let Some(rest) = jql.split("key in (").nth(1) else {
            return true;
        };
        let list = rest.split(')').next().unwrap_or_default();
        let key = issue["key"].as_str().unwrap_or_default();
        list.split(", ")
            .any(|quoted| quoted.trim_matches('"') == key)
    }

    #[async_trait::async_trait]
    impl JiraApi for FakeApi {
        async fn server_info(&self) -> Result<ServerInfo, SourceError> {
            self.calls.lock().unwrap().push("serverInfo".to_owned());
            let Some(now) = self.server_now else {
                return Ok(serde_json::from_value(serde_json::json!({})).unwrap());
            };
            let (sign, mins) = if self.offset_secs < 0 {
                ('-', -self.offset_secs / 60)
            } else {
                ('+', self.offset_secs / 60)
            };
            Ok(serde_json::from_value(serde_json::json!({
                "version": "9.17.0", "deploymentType": "Server",
                // The same instant on whatever wall clock the zone reads: a zone
                // change is not an hour passing.
                "serverTime": format!(
                    "{}{sign}{:02}{:02}",
                    (now.naive_utc() + chrono::Duration::seconds(i64::from(self.offset_secs)))
                    .format("%Y-%m-%dT%H:%M:%S.000"),
                    mins / 60,
                    mins % 60
                )
            }))
            .unwrap())
        }

        async fn myself(&self) -> Result<Myself, SourceError> {
            self.calls.lock().unwrap().push("myself".to_owned());
            let expired = self.named_times.is_some_and(|n| self.count("myself") > n);
            let Some(name) = self.answered_as.filter(|_| !expired) else {
                return Err(SourceError::Unauthorized { status: Some(401) });
            };
            Ok(serde_json::from_value(serde_json::json!({ "name": name })).unwrap())
        }

        /// A Jira Software with no boards: it answers, and the call is counted.
        async fn boards(
            &self,
            _project: Option<&str>,
            _start_at: u32,
            _max: u32,
        ) -> Result<crate::views::BoardPage, SourceError> {
            self.calls.lock().unwrap().push("boards".to_owned());
            Ok(
                serde_json::from_value(serde_json::json!({ "values": [], "isLast": true }))
                    .unwrap(),
            )
        }

        /// A sync run never asks for the field table -- discovery is
        /// `test_connection`'s, once per *Test connection*. An empty answer
        /// here is therefore not a fixture gap: a fake that returned fields
        /// would be describing a call these tests would never see made.
        ///
        /// The call is still **recorded**, and that is the point: every
        /// assertion below reads `calls` as an exact sequence, so a sync run
        /// that started probing the field table would show up as a `"field"`
        /// nobody expected rather than as one extra silent request per run.
        async fn fields(&self) -> Result<Vec<crate::model::FieldMeta>, SourceError> {
            self.calls.lock().unwrap().push("field".to_owned());
            Ok(Vec::new())
        }

        async fn search(
            &self,
            jql: &str,
            start_at: u32,
            max_results: u32,
            fields: &str,
        ) -> Result<SearchPage, SourceError> {
            let now_called;
            let jql = match self.renamed {
                Some((former, now)) => {
                    now_called = jql.replace(former, now);
                    now_called.as_str()
                }
                None => jql,
            };
            if self.unauthorized {
                return Err(SourceError::unauthorized());
            }
            if let Some(project) = mentions_bad_project(jql, &self.bad_projects) {
                return Err(SourceError::Protocol {
                    status: Some(400),
                    message: format!(
                        "HTTP 400 Bad Request: The value '{project}' does not exist for the field 'project'."
                    ),
                });
            }
            // The ceiling probe: the newest issue, as the walk would first
            // see it. Recorded apart from the walk's pages so the page
            // sequences below read as the walk alone.
            if jql.ends_with("ORDER BY updated DESC") {
                if let Some((_, status)) = self
                    .project_probe_failures
                    .iter()
                    .find(|(p, _)| jql.contains(&format!("project in (\"{p}\")")))
                {
                    return Err(failure(*status));
                }
                let before = before_of(jql, self.offset_secs);
                let asked = if before.is_some() {
                    "ceiling before"
                } else {
                    "ceiling"
                };
                self.calls.lock().unwrap().push(asked.to_owned());
                let mut candidates: Vec<&serde_json::Value> = self
                    .issues
                    .iter()
                    .filter(|i| in_projects(jql, i))
                    .filter(|i| {
                        let updated = i["fields"]["updated"].as_str();
                        let updated = updated.and_then(crate::time::parse_jira_time);
                        before.is_none_or(|before| updated.is_some_and(|at| at <= before))
                    })
                    .collect();
                candidates.sort_by(|a, b| {
                    let ta = a["fields"]["updated"]
                        .as_str()
                        .and_then(crate::time::parse_jira_time);
                    let tb = b["fields"]["updated"]
                        .as_str()
                        .and_then(crate::time::parse_jira_time);
                    tb.cmp(&ta)
                });
                let picked = candidates.get(start_at as usize).copied();
                if let Some(hit) = picked
                    && let Some(key) = hit["key"].as_str()
                    && let Some(SearchFault::EverySearch(code)) = self.search_faults.get(key)
                {
                    return Err(failure(*code));
                }
                return Ok(serde_json::from_value(serde_json::json!({
                    "startAt": start_at, "maxResults": max_results,
                    "total": candidates.len(), "issues": picked.into_iter().collect::<Vec<_>>()
                }))
                .unwrap());
            }
            // One issue asked for by its key, in the scope or anywhere.
            if let Some((scope, key)) = jql.split_once("key = \"") {
                let key = key.trim_end_matches('"');
                let within = if scope.is_empty() {
                    "anywhere"
                } else {
                    "scope"
                };
                self.calls
                    .lock()
                    .unwrap()
                    .push(format!("key:{key} {within}"));
                if let Some(status) = self.key_search_status {
                    return Err(failure(status));
                }
                let not_yet = self.indexed_after_a_question == Some(key) && self.count("key:") == 1;
                let hits: Vec<serde_json::Value> = self
                    .index()
                    .into_iter()
                    .filter(|i| i["key"] == key && in_projects(jql, i) && in_filter(jql, i))
                    .filter(|_| !not_yet)
                    .collect();
                return Ok(serde_json::from_value(serde_json::json!({
                    "startAt": 0, "maxResults": max_results,
                    "total": hits.len(), "issues": hits
                }))
                .unwrap());
            }
            if let Some(project) = mentions_bad_project(jql, &self.walk_only_bad_projects) {
                return Err(SourceError::Protocol {
                    status: Some(400),
                    message: format!(
                        "HTTP 400 Bad Request: The value '{project}' does not exist for the field 'project'."
                    ),
                });
            }
            if fields == "key" {
                self.calls
                    .lock()
                    .unwrap()
                    .push(format!("search_keys@{start_at}"));
                if let Some(status) = self.key_sweep_status {
                    return Err(failure(status));
                }
            } else if jql.contains("key in (") {
                self.calls
                    .lock()
                    .unwrap()
                    .push(format!("search_batch@{start_at}"));
            } else {
                self.calls
                    .lock()
                    .unwrap()
                    .push(format!("search@{start_at}"));
            }
            // A listing without end, two rows a page so a page asked from
            // the last issue read still brings a new one.
            if self.endless {
                let row = |n: u32| issue(&format!("PAY-{n}"), "2026-08-22T11:48:00.000+0000", 0, 0);
                return Ok(serde_json::from_value(serde_json::json!({
                    "startAt": start_at, "maxResults": max_results, "total": u32::MAX,
                    "issues": [row(start_at), row(start_at + 1)]
                }))
                .unwrap());
            }
            let since = since_of(jql, self.offset_secs);
            let index = self.index();
            let matching: Vec<serde_json::Value> = index
                .iter()
                .filter(|i| in_projects(jql, i) && in_filter(jql, i) && in_keys(jql, i))
                .filter(|i| {
                    let mut later = self
                        .indexed_after_the_walk
                        .iter()
                        .chain(&self.indexed_after_a_question);
                    !later.any(|key| i["key"] == *key)
                })
                .filter(|i| {
                    let updated = i["fields"]["updated"]
                        .as_str()
                        .and_then(crate::time::parse_jira_time);
                    match (since, updated) {
                        (Some(s), Some(u)) => u >= s,
                        (Some(_), None) => false,
                        (None, _) => true,
                    }
                })
                .cloned()
                .collect();
            let mut window: Vec<serde_json::Value> = matching
                .iter()
                .skip(start_at as usize)
                .take(max_results as usize)
                .cloned()
                .collect();
            let is_full = fields.contains("comment");
            let is_key_only = fields == "key";
            for hit in &window {
                if let Some(key) = hit["key"].as_str()
                    && let Some(fault) = self.search_faults.get(key)
                {
                    match *fault {
                        SearchFault::FullOnly(code) if is_full => return Err(failure(code)),
                        SearchFault::FullAndThin(code) if !is_key_only => {
                            return Err(failure(code));
                        }
                        SearchFault::EverySearch(code) => return Err(failure(code)),
                        _ => {}
                    }
                }
            }
            if !is_full && !is_key_only {
                for hit in &mut window {
                    if let Some(obj) = hit["fields"].as_object_mut() {
                        obj.remove("comment");
                        obj.remove("worklog");
                    }
                }
            }
            if start_at > 0 {
                for (key, updated) in &self.edited_mid_walk {
                    for hit in window.iter_mut().filter(|i| i["key"] == *key) {
                        hit["fields"]["updated"] = serde_json::json!(updated);
                    }
                }
            }
            Ok(serde_json::from_value(serde_json::json!({
                "startAt": start_at, "maxResults": max_results,
                "total": matching.len() as u32, "issues": window
            }))
            .unwrap())
        }

        async fn comments(
            &self,
            key: &str,
            start_at: u32,
            max_results: u32,
        ) -> Result<CommentPage, SourceError> {
            self.calls
                .lock()
                .unwrap()
                .push(format!("comments:{key}@{start_at}"));
            if let Some(&status) = self.comment_failures.get(key) {
                return Err(failure(status));
            }
            let all = self.comments.get(key).cloned().unwrap_or_default();
            let window: Vec<serde_json::Value> = all
                .iter()
                .skip(start_at as usize)
                .take(max_results as usize)
                .cloned()
                .collect();
            Ok(serde_json::from_value(serde_json::json!({
                "startAt": start_at, "maxResults": max_results,
                "total": all.len(), "comments": window
            }))
            .unwrap())
        }

        /// The database's answer, whatever the index holds.
        async fn issue_stamp(&self, key: &str) -> Result<Option<crate::model::Issue>, SourceError> {
            self.calls.lock().unwrap().push(format!("issue:{key}"));
            if let Some(status) = self.issue_status {
                return Err(failure(status));
            }
            if self.refused_key == Some(key) {
                return Err(failure(403));
            }
            let by_the_new_key = self.renamed.and_then(|(former, now)| {
                key.strip_prefix(former)
                    .filter(|rest| rest.starts_with('-'))
                    .map(|rest| format!("{now}{rest}"))
            });
            // A ticket that had left its project before the project was renamed
            // has no part in that.
            let now = match (self.moved.get(key), &by_the_new_key) {
                (Some(now), _) => now,
                (None, Some(now)) => now.as_str(),
                (None, None) => key,
            };
            Ok(self.issues.iter().find(|i| i["key"] == now).map(|issue| {
                serde_json::from_value(serde_json::json!({
                    "key": now, "fields": { "updated": issue["fields"]["updated"] }
                }))
                .unwrap()
            }))
        }

        async fn worklogs(&self, key: &str) -> Result<WorklogPage, SourceError> {
            self.calls.lock().unwrap().push(format!("worklogs:{key}"));
            if let Some(ms) = self.worklog_ms.get(key) {
                tokio::time::sleep(std::time::Duration::from_millis(*ms)).await;
            }
            if let Some(&status) = self.worklog_failures.get(key) {
                return Err(failure(status));
            }
            let all = self.worklogs.get(key).cloned().unwrap_or_default();
            Ok(serde_json::from_value(serde_json::json!({
                "startAt": 0, "maxResults": all.len(), "total": all.len(), "worklogs": all
            }))
            .unwrap())
        }

        async fn project_meta(
            &self,
            key: &str,
        ) -> Result<Option<crate::model::ProjectMeta>, SourceError> {
            self.calls.lock().unwrap().push(format!("project:{key}"));
            if let Some(status) = self.project_meta_status {
                return Err(failure(status));
            }
            Ok(self.project_metas.get(key).cloned())
        }
    }

    fn mentions_bad_project<'a>(jql: &str, bad: &[&'a str]) -> Option<&'a str> {
        let rest = jql.split("project in (").nth(1)?;
        let list = rest.split(')').next().unwrap_or_default();
        bad.iter().copied().find(|project| {
            list.split(", ")
                .any(|quoted| quoted.trim_matches('"') == *project)
        })
    }

    /// A failure as the client classifies it; 0 is a connection that died,
    /// 1 is a parse error / body-cap refusal (`Protocol` with no HTTP status).
    fn failure(status: u16) -> SourceError {
        match status {
            0 => SourceError::Unreachable("connection reset".to_owned()),
            1 => SourceError::protocol("response body exceeded 32 MiB or failed to parse"),
            401 | 403 => SourceError::Unauthorized {
                status: Some(status),
            },
            _ => SourceError::Protocol {
                status: Some(status),
                message: format!("HTTP {status}"),
            },
        }
    }

    #[derive(Default)]
    struct RecordingSink {
        items: Vec<knobas_source::SyncItem>,
        whole: Vec<String>,
        left_out: Vec<String>,
    }

    #[async_trait::async_trait]
    impl Sink for RecordingSink {
        async fn item(&mut self, item: knobas_source::SyncItem) -> Result<(), SourceError> {
            self.items.push(item);
            Ok(())
        }
        async fn walked_whole(&mut self, kind: &str) {
            self.whole.push(kind.to_owned());
        }
        async fn left_out(&mut self, why: &str) {
            self.left_out.push(why.to_owned());
        }
    }

    /// When every run of these tests starts, but for the ones that say.
    fn noon() -> DateTime<Utc> {
        "2026-08-23T12:00:00Z".parse().expect("a time")
    }

    struct FailingSink;
    #[async_trait::async_trait]
    impl Sink for FailingSink {
        async fn item(&mut self, _item: knobas_source::SyncItem) -> Result<(), SourceError> {
            Err(SourceError::Sink("sink is down".to_owned()))
        }
    }

    fn cfg(value: serde_json::Value) -> crate::JiraConfig {
        crate::JiraConfig::from_json(&value).unwrap()
    }

    async fn run(
        api: &dyn JiraApi,
        cfg: &crate::JiraConfig,
        cursor: Option<String>,
        sink: &mut (dyn Sink + Send),
    ) -> Result<String, SourceError> {
        SyncRun {
            api,
            cfg,
            source_id: "jira",
            base_url: "https://jira.example",
            now: noon(),
        }
        .run(cursor, sink)
        .await
    }

    /// One run, returning the keys it emitted and the cursor it handed back.
    async fn keys_of(
        api: &dyn JiraApi,
        cfg: &crate::JiraConfig,
        cursor: Option<String>,
    ) -> (Vec<String>, String) {
        let mut sink = VecSink(Vec::new());
        let next = run(api, cfg, cursor, &mut sink)
            .await
            .expect("run succeeds");
        (sink.0.iter().map(|i| i.entity.key.clone()).collect(), next)
    }

    /// [`issue`] with an assignee, which is what §4.1's `author` maps from on
    /// Jira (`crate::map`).
    fn assigned(key: &str, updated: &str, name: &str) -> serde_json::Value {
        let mut raw = issue(key, updated, 0, 0);
        raw["fields"]["assignee"] = serde_json::json!({
            "name": name, "displayName": name, "active": true
        });
        raw
    }

    fn five_issues() -> Vec<serde_json::Value> {
        vec![
            issue("PAY-219", "2026-08-18T10:00:00.000+0000", 0, 0),
            issue("OPS-77", "2026-08-19T10:00:00.000+0000", 0, 0),
            issue("PAY-236", "2026-08-20T10:00:00.000+0000", 0, 0),
            issue("PAY-228", "2026-08-21T16:05:00.000+0000", 0, 0),
            issue("PAY-231", "2026-08-22T11:48:00.000+0000", 2, 2),
        ]
    }

    /// #2181: a project added to the scope brings in its tickets older than
    /// the watermark. The cursor records the scope it was taken under, and a
    /// run under another scope walks the new one in full.
    #[tokio::test]
    async fn a_project_added_to_the_scope_brings_its_older_tickets() {
        let api = FakeApi {
            issues: five_issues(),
            ..FakeApi::default()
        };
        let pay = cfg(serde_json::json!({ "projects": ["PAY"] }));
        let (first, cursor) = keys_of(&api, &pay, None).await;
        assert!(!first.contains(&"OPS-77".to_owned()), "{first:?}");
        let (idle, _) = keys_of(&api, &pay, Some(cursor.clone())).await;
        assert!(idle.is_empty(), "{idle:?}");

        let both = cfg(serde_json::json!({ "projects": ["PAY", "OPS"] }));
        let (widened, after) = keys_of(&api, &both, Some(cursor)).await;
        assert!(
            widened.contains(&"OPS-77".to_owned()),
            "OPS-77 is older than the watermark: {widened:?}"
        );
        let (idle, again) = keys_of(&api, &both, Some(after.clone())).await;
        assert!(idle.is_empty(), "settled under the new scope: {idle:?}");
        assert_eq!(again, after);
    }

    /// #2186: narrowing the scope walks what is left in full and says so, so
    /// the engine sweeps the tickets the walk did not return -- the removed
    /// project's among them. The run itself reads nothing of the removed
    /// project and emits no tombstone for it; the views are not walked whole.
    /// An incremental run under an unchanged scope says nothing.
    #[tokio::test]
    async fn a_project_taken_out_of_the_scope_leaves_the_tickets_walked_whole() {
        let api = FakeApi {
            issues: five_issues(),
            ..FakeApi::default()
        };
        let both = cfg(serde_json::json!({ "projects": ["PAY", "OPS"] }));
        let (_, cursor) = keys_of(&api, &both, None).await;
        let pay = cfg(serde_json::json!({ "projects": ["PAY"] }));
        let mut sink = Walking::default();
        let after = run(&api, &pay, Some(cursor), &mut sink).await.unwrap();
        let keys: Vec<(&str, bool)> = sink
            .items
            .iter()
            .map(|i| (i.entity.key.as_str(), i.deleted))
            .collect();
        assert!(!keys.iter().any(|(k, _)| k.starts_with("OPS-")), "{keys:?}");
        assert!(
            keys.contains(&("PAY-219", false)),
            "the rest is walked in full: {keys:?}"
        );
        assert_eq!(sink.whole, [crate::KIND_TICKET]);
        assert_eq!(
            api.asked_by_key(),
            ["issue:OPS-77"],
            "a project taken out is asked whether it was renamed"
        );
        assert_eq!(
            names(&after),
            json!({ "PAY": [[219, 219], [228, 228], [231, 231], [236, 236]] }),
            "and is no longer named"
        );

        let mut idle = Walking::default();
        run(&api, &pay, Some(after), &mut idle).await.unwrap();
        assert!(idle.items.is_empty(), "{:?}", idle.items);
        assert!(idle.whole.is_empty(), "{:?}", idle.whole);
    }

    /// A backfill that is handed `discarded`: the keys it handed, none of them
    /// as gone, and the position it returned.
    async fn backfill(
        api: &dyn JiraApi,
        cfg: &crate::JiraConfig,
        discarded: &str,
    ) -> (Vec<String>, String) {
        let mut sink = Walking::default();
        let next = SyncRun {
            api,
            cfg,
            source_id: "jira",
            base_url: "https://jira.example",
            now: noon(),
        }
        .run_anew(discarded, &mut sink)
        .await
        .expect("the backfill succeeds");
        assert!(sink.items.iter().all(|i| !i.deleted), "{:?}", sink.items);
        (sorted_keys(&sink.items), next)
    }

    fn sorted_keys(items: &[knobas_source::SyncItem]) -> Vec<String> {
        let mut keys: Vec<String> = items.iter().map(|i| i.entity.key.clone()).collect();
        keys.sort();
        keys
    }

    /// The run from `position` walks the tickets whole and hands `every`, and
    /// the one after it is idle: the walk is owed once, not for ever (#3142).
    async fn owes_the_whole_walk(
        api: &dyn JiraApi,
        cfg: &crate::JiraConfig,
        position: String,
        every: &[&str],
    ) {
        let mut owed = Walking::default();
        let after = run(api, cfg, Some(position), &mut owed).await.unwrap();
        assert_eq!(sorted_keys(&owed.items), every, "every ticket in scope");
        assert_eq!(owed.whole, [crate::KIND_TICKET]);

        let mut idle = Walking::default();
        let again = run(api, cfg, Some(after.clone()), &mut idle).await.unwrap();
        assert!(idle.items.is_empty(), "{:?}", idle.items);
        assert!(idle.whole.is_empty(), "{:?}", idle.whole);
        assert_eq!(again, after);
    }

    const PAY_ISSUES: [&str; 4] = ["PAY-219", "PAY-228", "PAY-231", "PAY-236"];

    /// #3142: a backfill sweeps nothing, so one that comes before the first
    /// run under a narrowed scope must leave that run its whole walk, or the
    /// project taken out stays in the mirror.
    #[tokio::test]
    async fn a_backfill_after_a_project_was_taken_out_owes_the_whole_walk() {
        let api = FakeApi {
            issues: five_issues(),
            ..FakeApi::default()
        };
        let both = cfg(serde_json::json!({ "projects": ["PAY", "OPS"] }));
        let (_, cursor) = keys_of(&api, &both, None).await;
        let pay = cfg(serde_json::json!({ "projects": ["PAY"] }));
        let (handed, position) = backfill(&api, &pay, &cursor).await;
        assert_eq!(handed, PAY_ISSUES, "the backfill walks from the top");
        owes_the_whole_walk(&api, &pay, position, &PAY_ISSUES).await;
    }

    /// The debt outlives any number of backfills: only an ordinary run sweeps.
    #[tokio::test]
    async fn a_second_backfill_still_owes_the_walk() {
        let api = FakeApi {
            issues: five_issues(),
            ..FakeApi::default()
        };
        let both = cfg(serde_json::json!({ "projects": ["PAY", "OPS"] }));
        let (_, cursor) = keys_of(&api, &both, None).await;
        let pay = cfg(serde_json::json!({ "projects": ["PAY"] }));
        let (_, first) = backfill(&api, &pay, &cursor).await;
        let (_, second) = backfill(&api, &pay, &first).await;
        owes_the_whole_walk(&api, &pay, second, &PAY_ISSUES).await;
    }

    /// A position no run can resume from owes a whole walk too: garbage, and
    /// one of another version, as an upgrade leaves it.
    #[tokio::test]
    async fn a_backfill_over_a_position_it_cannot_read_owes_the_whole_walk() {
        let api = FakeApi {
            issues: five_issues(),
            ..FakeApi::default()
        };
        let pay = cfg(serde_json::json!({ "projects": ["PAY"] }));
        let (_, cursor) = keys_of(&api, &pay, None).await;
        let mut older: serde_json::Value = serde_json::from_str(&cursor).unwrap();
        older["v"] = serde_json::json!(1);
        for unreadable in ["tidewater-v1".to_owned(), older.to_string()] {
            let (_, position) = backfill(&api, &pay, &unreadable).await;
            owes_the_whole_walk(&api, &pay, position, &PAY_ISSUES).await;
        }
    }

    /// A scope narrowed to a project without a ticket: the run under it hands
    /// nothing, so the engine sweeps nothing, and its position has the new
    /// scope and no watermark. Every run from it walks whole until a ticket
    /// comes, and a backfill that brings the first one must not end that.
    #[tokio::test]
    async fn a_backfill_over_a_position_without_a_watermark_owes_the_whole_walk() {
        let mut api = FakeApi {
            issues: vec![issue("PAY-219", "2026-08-18T10:00:00.000+0000", 0, 0)],
            ..FakeApi::default()
        };
        let both = cfg(serde_json::json!({ "projects": ["PAY", "OPS"] }));
        let (_, cursor) = keys_of(&api, &both, None).await;
        let ops = cfg(serde_json::json!({ "projects": ["OPS"] }));
        let (none, empty) = keys_of(&api, &ops, Some(cursor)).await;
        assert!(none.is_empty(), "{none:?}");
        let held = crate::cursor::JiraCursor::parse(&empty).unwrap();
        assert!(held.updated_to.is_none() && held.scope.is_some(), "{empty}");

        api.issues
            .push(issue("OPS-77", "2026-08-19T10:00:00.000+0000", 0, 0));
        let (handed, position) = backfill(&api, &ops, &empty).await;
        assert_eq!(handed, ["OPS-77"]);
        owes_the_whole_walk(&api, &ops, position, &["OPS-77"]).await;
    }

    // ---- #3186: a whole walk over an index that lacks a live ticket ----

    use serde_json::json;

    /// The tickets `cursor` names.
    fn names(cursor: &str) -> serde_json::Value {
        serde_json::from_str::<serde_json::Value>(cursor).unwrap()["tickets"].clone()
    }

    fn unswept_since(cursor: &str) -> Option<DateTime<Utc>> {
        crate::cursor::JiraCursor::parse(cursor)
            .unwrap()
            .unswept_since
    }

    /// One run that starts `hours` after noon: the keys it handed, sorted,
    /// none of them as gone, whether it said the tickets whole, and its
    /// position.
    async fn run_at(
        api: &FakeApi,
        cfg: &crate::JiraConfig,
        hours: i64,
        cursor: &str,
    ) -> (Vec<String>, bool, String) {
        let mut sink = Walking::default();
        let next = SyncRun {
            api,
            cfg,
            source_id: "jira",
            base_url: "https://jira.example",
            now: noon() + chrono::Duration::hours(hours),
        }
        .run(Some(cursor.to_owned()), &mut sink)
        .await
        .expect("run succeeds");
        assert!(sink.items.iter().all(|i| !i.deleted), "{:?}", sink.items);
        let whole = sink.whole == [crate::KIND_TICKET];
        assert!(whole || sink.whole.is_empty(), "{:?}", sink.whole);
        (sorted_keys(&sink.items), whole, next)
    }

    /// [`five_issues`], synced in full with no scope, and the position.
    async fn synced() -> (FakeApi, String) {
        let api = FakeApi {
            issues: five_issues(),
            ..FakeApi::default()
        };
        let (_, cursor) = keys_of(&api, &cfg(json!({})), None).await;
        api.asked_by_key();
        (api, cursor)
    }

    /// A source narrowed to its tickets of high priority: PAY-219, PAY-228 and
    /// PAY-236 have it, the other two don't.
    async fn narrowed_by_a_filter() -> (FakeApi, crate::JiraConfig, String) {
        let (mut api, cursor) = synced().await;
        for key in ["PAY-219", "PAY-228", "PAY-236"] {
            api.field_of(key)["priority"] = json!({ "name": "High" });
        }
        (api, cfg(json!({ "jql_filter": "priority = High" })), cursor)
    }

    const EVERY_NAME: &str = r#"{"OPS":[[77,77]],"PAY":[[219,219],[228,228],[231,231],[236,236]]}"#;

    fn every_name() -> serde_json::Value {
        serde_json::from_str(EVERY_NAME).unwrap()
    }

    fn pay() -> crate::JiraConfig {
        cfg(json!({ "projects": ["PAY"] }))
    }

    /// The fault: the index lacks PAY-228 while the scope changes, and the
    /// sweep took it though Jira still has it. Nothing can be handed for it,
    /// so the run isn't swept after. It settles otherwise as any run.
    #[tokio::test]
    async fn a_whole_walk_keeps_a_ticket_the_index_lacks_and_jira_answers() {
        let (mut api, cursor) = synced().await;
        api.indexed_as.insert("PAY-228", None);
        let (handed, whole, after) = run_at(&api, &pay(), 0, &cursor).await;
        assert_eq!(handed, ["PAY-219", "PAY-231", "PAY-236"]);
        assert!(!whole, "the walk missed a live ticket");
        assert_eq!(api.asked_by_key(), ["issue:OPS-77", "issue:PAY-228"]);
        let position = crate::cursor::JiraCursor::parse(&after).unwrap();
        assert_eq!(position.scope.as_deref(), Some(r#"project in ("PAY")"#));
        assert!(position.updated_to.is_some());
        assert_eq!(names(&after), every_name(), "nothing left the mirror");
        assert_eq!(unswept_since(&after), Some(noon()));

        let (handed, whole, again) = run_at(&api, &pay(), 1, &after).await;
        assert!(handed.is_empty() && !whole, "{handed:?}");
        assert_eq!(again, after, "an ordinary run, and idle");
        assert!(api.asked_by_key().is_empty());
    }

    /// Within the day the source syncs as usual, and the walk is not made on
    /// every run.
    #[tokio::test]
    async fn a_run_within_the_day_runs_from_its_watermark() {
        let (mut api, cursor) = synced().await;
        api.indexed_as.insert("PAY-228", None);
        let (.., after) = run_at(&api, &pay(), 0, &cursor).await;
        api.edit("PAY-231", "2026-08-23T13:00:00.000+0000");
        let (handed, whole, later) = run_at(&api, &pay(), 23, &after).await;
        assert_eq!(handed, ["PAY-231"]);
        assert!(!whole);
        assert_eq!(unswept_since(&later), Some(noon()), "the day runs on");
        assert_eq!(names(&later), every_name());
    }

    /// A day later the index has caught up: the walk meets every ticket in
    /// scope, and what left the scope is retired.
    #[tokio::test]
    async fn the_walk_is_made_again_a_day_later_and_then_swept() {
        let (mut api, cursor) = synced().await;
        api.indexed_as.insert("PAY-228", None);
        let (.., after) = run_at(&api, &pay(), 0, &cursor).await;
        api.indexed_as.clear();
        api.asked_by_key();
        let (handed, whole, later) = run_at(&api, &pay(), 24, &after).await;
        assert_eq!(handed, PAY_ISSUES);
        assert!(whole);
        assert!(api.asked_by_key().is_empty());
        assert_eq!(unswept_since(&later), None);
        assert_eq!(
            names(&later),
            json!({ "PAY": [[219, 219], [228, 228], [231, 231], [236, 236]] })
        );
        let (handed, whole, again) = run_at(&api, &pay(), 48, &later).await;
        assert!(handed.is_empty() && !whole, "owed once: {handed:?}");
        // At 48h the 24h periodic checks refreshed their timestamps; an hour
        // later the cursor is byte-identical.
        let (handed, whole, settled) = run_at(&api, &pay(), 49, &again).await;
        assert!(handed.is_empty() && !whole, "{handed:?}");
        assert_eq!(settled, again);
    }

    /// A ticket the index never lists (an archived one may be such) must not
    /// keep the sweep away for good.
    #[tokio::test]
    async fn a_ticket_still_unindexed_a_day_later_leaves_with_the_sweep() {
        let (mut api, cursor) = synced().await;
        api.indexed_as.insert("PAY-228", None);
        let (.., after) = run_at(&api, &pay(), 0, &cursor).await;
        api.asked_by_key();
        let (handed, whole, later) = run_at(&api, &pay(), 30, &after).await;
        assert_eq!(handed, ["PAY-219", "PAY-231", "PAY-236"]);
        assert!(whole);
        assert!(api.asked_by_key().is_empty(), "nothing is asked any more");
        assert_eq!(unswept_since(&later), None);
    }

    /// The day is over and the walk meets no ticket. The engine sweeps nothing
    /// after such a run, so the walk stays owed.
    #[tokio::test]
    async fn an_overdue_walk_that_met_no_ticket_stays_owed() {
        let (mut api, cursor) = synced().await;
        api.indexed_as.insert("PAY-228", None);
        let (.., after) = run_at(&api, &pay(), 0, &cursor).await;
        for key in ["PAY-219", "PAY-231", "PAY-236"] {
            api.indexed_as.insert(key, None);
        }
        let (handed, whole, later) = run_at(&api, &pay(), 24, &after).await;
        assert!(handed.is_empty() && !whole, "{handed:?}");
        assert_eq!(unswept_since(&later), Some(noon()));
        assert_eq!(names(&later), every_name());

        api.indexed_as.clear();
        let (handed, whole, _) = run_at(&api, &pay(), 25, &later).await;
        assert_eq!(handed, PAY_ISSUES);
        assert!(whole);
    }

    /// The day belongs to the scope whose walk missed something. Kept, the
    /// walk of another would be swept unread when the first one's day ends.
    #[tokio::test]
    async fn a_changed_scope_starts_the_day_anew() {
        let (mut api, cursor) = synced().await;
        api.indexed_as.insert("PAY-228", None);
        let (.., after) = run_at(&api, &pay(), 0, &cursor).await;
        let every = cfg(json!({}));
        let (_, whole, after) = run_at(&api, &every, 5, &after).await;
        assert!(!whole);
        let at_five = noon() + chrono::Duration::hours(5);
        assert_eq!(unswept_since(&after), Some(at_five));
        let (idle, whole, again) = run_at(&api, &every, 24, &after).await;
        assert!(idle.is_empty() && !whole, "{idle:?}");
        assert_eq!(again, after);
        let (_, whole, _) = run_at(&api, &every, 29, &after).await;
        assert!(whole);
    }

    /// No ticket carries a readable `updated`, so the position gets no watermark
    /// and each run walks whole. Counted from the last one, the day would never
    /// end and nothing that left the scope would ever be swept.
    #[tokio::test]
    async fn the_day_ends_though_each_run_walks_whole() {
        let (mut api, cursor) = synced().await;
        api.indexed_as.insert("PAY-228", None);
        for key in ["OPS-77", "PAY-219", "PAY-228", "PAY-231", "PAY-236"] {
            api.field_of(key)["updated"] = json!(null);
        }
        let (_, whole, mut after) = run_at(&api, &pay(), 0, &cursor).await;
        assert!(!whole);
        for hours in [1, 23] {
            let (handed, whole, next) = run_at(&api, &pay(), hours, &after).await;
            assert_eq!(handed, ["PAY-219", "PAY-231", "PAY-236"], "a whole walk");
            assert!(!whole);
            assert_eq!(unswept_since(&next), Some(noon()));
            after = next;
        }
        api.asked_by_key();
        let (_, whole, after) = run_at(&api, &pay(), 24, &after).await;
        assert!(whole);
        assert!(api.asked_by_key().is_empty());
        assert_eq!(unswept_since(&after), None);
    }

    /// #3221: the app was closed for three days, and the reader changed the
    /// scope before the first sync. Nothing has been asked about under it yet.
    #[tokio::test]
    async fn a_scope_changed_after_the_day_is_asked_about_before_it_is_swept() {
        let (mut api, cursor) = synced().await;
        api.indexed_as.insert("PAY-228", None);
        let (.., after) = run_at(&api, &pay(), 0, &cursor).await;
        api.asked_by_key();
        let both = listing(&["PAY", "OPS"]);
        let (_, whole, after) = run_at(&api, &both, 72, &after).await;
        assert!(!whole);
        assert_eq!(api.asked_by_key(), ["issue:PAY-228"]);
        assert_eq!(names(&after), every_name());
        let at_72 = noon() + chrono::Duration::hours(72);
        assert_eq!(unswept_since(&after), Some(at_72));

        let (idle, whole, again) = run_at(&api, &both, 73, &after).await;
        assert!(idle.is_empty() && !whole, "{idle:?}");
        assert_eq!(again, after);
        let (_, whole, _) = run_at(&api, &both, 96, &after).await;
        assert!(whole);
        assert!(api.asked_by_key().is_empty());
    }

    #[tokio::test]
    async fn a_changed_scope_whose_walk_misses_nothing_is_swept_at_once() {
        let (mut api, cursor) = synced().await;
        api.indexed_as.insert("PAY-228", None);
        let (.., after) = run_at(&api, &pay(), 0, &cursor).await;
        api.asked_by_key();
        api.indexed_as.clear();
        let (_, whole, after) = run_at(&api, &listing(&["PAY", "OPS"]), 72, &after).await;
        assert!(whole);
        assert!(api.asked_by_key().is_empty());
        assert_eq!(unswept_since(&after), None);
    }

    /// Nor does a backfill carry the day into another scope. The run after it
    /// still owes that scope's first walk, and asks.
    #[tokio::test]
    async fn a_backfill_under_another_scope_leaves_no_day() {
        let (mut api, cursor) = synced().await;
        api.indexed_as.insert("PAY-228", None);
        let (.., after) = run_at(&api, &pay(), 0, &cursor).await;
        let both = listing(&["PAY", "OPS"]);
        let (_, position) = backfill(&api, &both, &after).await;
        assert_eq!(unswept_since(&position), None);
        api.asked_by_key();
        let (_, whole, _) = run_at(&api, &both, 72, &position).await;
        assert!(!whole);
        assert_eq!(api.asked_by_key(), ["issue:PAY-228"]);
    }

    /// What a reader can do for a source whose position names nothing: one
    /// backfill, and the next change of the scope is asked about.
    #[tokio::test]
    async fn a_backfill_over_a_position_without_names_names_every_ticket_it_met() {
        let (mut api, cursor) = synced().await;
        let mut nameless: serde_json::Value = serde_json::from_str(&cursor).unwrap();
        nameless.as_object_mut().unwrap().remove("tickets");
        let (_, position) = backfill(&api, &cfg(json!({})), &nameless.to_string()).await;
        assert_eq!(names(&position), every_name());
        assert!(api.asked_by_key().is_empty());

        api.indexed_as.insert("PAY-228", None);
        let (_, whole, _) = run_at(&api, &pay(), 0, &position).await;
        assert!(!whole);
        assert_eq!(api.asked_by_key(), ["issue:OPS-77", "issue:PAY-228"]);
    }

    /// A clock set back holds nothing.
    #[tokio::test]
    async fn a_time_later_than_now_does_not_hold_the_walk() {
        let (mut api, cursor) = synced().await;
        api.indexed_as.insert("PAY-228", None);
        let (.., after) = run_at(&api, &pay(), 0, &cursor).await;
        let (_, whole, _) = run_at(&api, &pay(), -2, &after).await;
        assert!(whole);
    }

    /// Deleted, so the database answers 404.
    #[tokio::test]
    async fn a_deleted_ticket_is_left_to_the_sweep() {
        let (mut api, cursor) = synced().await;
        api.issues.retain(|i| i["key"] != "PAY-228");
        let (_, whole, after) = run_at(&api, &pay(), 0, &cursor).await;
        assert!(whole);
        assert_eq!(api.asked_by_key(), ["issue:OPS-77", "issue:PAY-228"]);
        assert!(!names(&after).to_string().contains("228"), "{after}");
    }

    /// Moved: Jira answers it under its new key, which the walk met.
    #[tokio::test]
    async fn a_ticket_moved_to_another_project_leaves_under_its_old_key() {
        let (mut api, cursor) = synced().await;
        let moved = api.issues.iter_mut().find(|i| i["key"] == "PAY-228");
        moved.unwrap()["key"] = json!("OPS-78");
        api.moved.insert("PAY-228", "OPS-78");
        let both = cfg(json!({ "projects": ["PAY", "OPS"] }));
        let (handed, whole, after) = run_at(&api, &both, 0, &cursor).await;
        assert!(handed.contains(&"OPS-78".to_owned()), "{handed:?}");
        assert!(whole);
        assert_eq!(api.asked_by_key(), ["issue:PAY-228"]);
        assert_eq!(
            names(&after),
            json!({ "OPS": [[77, 78]], "PAY": [[219, 219], [231, 231], [236, 236]] })
        );
    }

    /// The index holds the two others as new as the database does, and the
    /// filter doesn't match them.
    #[tokio::test]
    async fn a_ticket_the_new_filter_no_longer_matches_is_left_to_the_sweep() {
        let (api, high, cursor) = narrowed_by_a_filter().await;
        let (handed, whole, _) = run_at(&api, &high, 0, &cursor).await;
        assert_eq!(handed, ["PAY-219", "PAY-228", "PAY-236"]);
        assert!(whole);
        assert_eq!(
            api.asked_by_key(),
            [
                "issue:OPS-77",
                "key:OPS-77 anywhere",
                "key:OPS-77 scope",
                "issue:PAY-231",
                "key:PAY-231 anywhere",
                "key:PAY-231 scope"
            ]
        );
    }

    #[tokio::test]
    async fn a_ticket_the_index_lacks_under_a_filter_is_kept() {
        let (mut api, high, cursor) = narrowed_by_a_filter().await;
        api.indexed_as.insert("PAY-228", None);
        let (_, whole, after) = run_at(&api, &high, 0, &cursor).await;
        assert!(!whole);
        assert_eq!(names(&after), every_name());
    }

    /// The index has PAY-228 as it was before it got its priority, so it can't
    /// say whether the filter matches it now.
    #[tokio::test]
    async fn a_record_older_than_the_database_settles_nothing() {
        let (mut api, high, cursor) = narrowed_by_a_filter().await;
        let old = issue("PAY-228", "2026-08-21T16:05:00.000+0000", 0, 0);
        api.indexed_as.insert("PAY-228", Some(old));
        api.edit("PAY-228", "2026-08-21T17:00:00.000+0000");
        let (_, whole, _) = run_at(&api, &high, 0, &cursor).await;
        assert!(!whole);
    }

    /// The index caught up between the walk and the question: the walk missed
    /// PAY-228 all the same.
    #[tokio::test]
    async fn a_ticket_indexed_only_after_the_walk_is_kept() {
        let (mut api, high, cursor) = narrowed_by_a_filter().await;
        api.indexed_after_the_walk = vec!["PAY-228"];
        let (_, whole, _) = run_at(&api, &high, 0, &cursor).await;
        assert!(!whole);
    }

    /// It caught up between the two questions. Asked for the scope first, it
    /// would answer no and then yes, which reads as a ticket the filter doesn't
    /// match.
    #[tokio::test]
    async fn a_ticket_indexed_between_the_two_questions_is_kept() {
        let (mut api, _, cursor) = narrowed_by_a_filter().await;
        for key in ["OPS-77", "PAY-231"] {
            api.field_of(key)["priority"] = json!({ "name": "High" });
        }
        api.indexed_after_a_question = Some("PAY-228");
        let high = cfg(json!({ "jql_filter": "priority = High" }));
        let (_, whole, _) = run_at(&api, &high, 0, &cursor).await;
        assert!(!whole);
    }

    /// The source lists the project by the key it had before. Jira's own
    /// re-index after the rename is when its index may lack tickets.
    #[tokio::test]
    async fn a_ticket_of_a_project_listed_by_its_former_key_is_kept() {
        let (mut api, cursor) = synced().await;
        api.renamed = Some(("BANK", "PAY"));
        api.indexed_as.insert("PAY-228", None);
        let bank = cfg(json!({ "projects": ["BANK"] }));
        let (handed, whole, _) = run_at(&api, &bank, 0, &cursor).await;
        assert_eq!(handed, ["PAY-219", "PAY-231", "PAY-236"]);
        assert!(!whole);
        assert_eq!(api.asked_by_key(), ["issue:OPS-77", "issue:PAY-228"]);
    }

    #[tokio::test]
    async fn the_reads_stop_at_the_first_ticket_the_index_lacks() {
        let (mut api, cursor) = synced().await;
        for key in ["PAY-219", "PAY-228", "PAY-236"] {
            api.indexed_as.insert(key, None);
        }
        let (_, whole, _) = run_at(&api, &pay(), 0, &cursor).await;
        assert!(!whole);
        assert_eq!(api.asked_by_key(), ["issue:OPS-77", "issue:PAY-219"]);
    }

    /// Nor does Jira say who the account is, so it is about the source and not the
    /// ticket. What the run fails with is that answer.
    #[tokio::test]
    async fn a_failed_issue_read_after_a_whole_walk_fails_the_run() {
        // Where OPS is out of the list its ticket is the first one read, and
        // where both are listed it is the one the walk missed.
        for (status, listed) in [
            (401, listing(&["PAY"])),
            (0, listing(&["PAY"])),
            (401, listing(&["PAY", "OPS"])),
            (0, listing(&["PAY", "OPS"])),
        ] {
            let (mut api, cursor) = synced().await;
            api.indexed_as.insert("PAY-228", None);
            api.issue_status = Some(status);
            api.named_times = Some(1);
            let mut sink = Walking::default();
            let error = run(&api, &listed, Some(cursor), &mut sink)
                .await
                .expect_err("the run fails");
            assert_eq!(error.status(), Some(401), "{status}");
            assert!(sink.whole.is_empty(), "{:?}", sink.whole);
        }
    }

    /// The read of one ticket never answers, or is refused as if the credential
    /// were bad, while Jira says who the account is. Failed, the run would meet
    /// the same ticket every time (#3220).
    #[tokio::test]
    async fn a_read_that_fails_alone_is_kept_while_jira_says_who_answers() {
        let both = listing(&["PAY", "OPS"]);
        for status in [0, 401] {
            let (mut api, cursor) = synced().await;
            for key in ["PAY-228", "PAY-231"] {
                api.indexed_as.insert(key, None);
            }
            api.issue_status = Some(status);
            let (_, whole, after) = run_at(&api, &both, 0, &cursor).await;
            assert!(!whole, "{status}");
            assert_eq!(api.count("myself"), 2, "before the walk, and once after");
            assert_eq!(api.asked_by_key(), ["issue:PAY-228"]);
            assert_eq!(names(&after), every_name());
            assert_eq!(unswept_since(&after), Some(noon()));

            let (idle, whole, again) = run_at(&api, &both, 1, &after).await;
            assert!(idle.is_empty() && !whole, "{idle:?}");
            assert_eq!(again, after);
            assert!(api.asked_by_key().is_empty());
            let (_, whole, _) = run_at(&api, &both, 24, &after).await;
            assert!(whole);
            assert!(api.asked_by_key().is_empty());
        }
    }

    #[tokio::test]
    async fn a_key_search_that_never_answers_keeps_the_ticket() {
        let (mut api, high, cursor) = narrowed_by_a_filter().await;
        api.key_search_status = Some(0);
        let (_, whole, after) = run_at(&api, &high, 0, &cursor).await;
        assert!(!whole);
        assert_eq!(unswept_since(&after), Some(noon()));
    }

    /// One ticket Jira always refuses or fails on must not stop the source: the
    /// run keeps it, stores where it stands, and the day runs.
    #[tokio::test]
    async fn a_ticket_that_answers_403_or_500_is_kept_and_the_run_ends() {
        // Both listed, so the ticket the walk missed is the one that is read.
        let listed = cfg(json!({ "projects": ["PAY", "OPS"] }));
        for status in [403, 500] {
            let (mut api, cursor) = synced().await;
            api.indexed_as.insert("PAY-228", None);
            api.issue_status = Some(status);
            let (_, whole, after) = run_at(&api, &listed, 0, &cursor).await;
            assert!(!whole, "{status}");
            assert_eq!(unswept_since(&after), Some(noon()));
            assert_eq!(names(&after), every_name());
            // Jira answered, so nobody asks whether it is there. It might fail
            // that too, and the run would store nothing.
            assert_eq!(api.count("myself"), 1);
            api.asked_by_key();
            let (idle, whole, again) = run_at(&api, &listed, 1, &after).await;
            assert!(idle.is_empty() && !whole, "{idle:?}");
            assert_eq!(again, after);
            assert!(api.asked_by_key().is_empty());
            let (_, whole, _) = run_at(&api, &listed, 24, &after).await;
            assert!(whole, "and then the sweep decides");
        }
    }

    /// Jira may refuse a query that names a key its index doesn't know.
    #[tokio::test]
    async fn a_key_search_refused_with_400_keeps_the_ticket() {
        let (mut api, high, cursor) = narrowed_by_a_filter().await;
        api.key_search_status = Some(400);
        let (_, whole, after) = run_at(&api, &high, 0, &cursor).await;
        assert!(!whole);
        assert_eq!(unswept_since(&after), Some(noon()));
    }

    /// The token expires during the walk, and Jira answers the rest as nobody.
    #[tokio::test]
    async fn an_answer_as_nobody_after_the_walk_fails_the_run_before_it_says_whole() {
        let (mut api, cursor) = synced().await;
        api.calls.lock().unwrap().clear();
        api.named_times = Some(1);
        let mut sink = Walking::default();
        let error = run(&api, &pay(), Some(cursor), &mut sink)
            .await
            .expect_err("the run fails");
        assert_eq!(error.status(), Some(401));
        assert!(sink.whole.is_empty(), "{:?}", sink.whole);
    }

    /// No ticket met: the engine sweeps nothing, so nothing needs a read, and
    /// the names wait for a walk that meets one.
    #[tokio::test]
    async fn a_whole_walk_that_met_no_ticket_reads_none_and_keeps_the_names() {
        let (mut api, cursor) = synced().await;
        api.indexed_as.insert("OPS-77", None);
        let ops = cfg(json!({ "projects": ["OPS"] }));
        let (handed, whole, after) = run_at(&api, &ops, 0, &cursor).await;
        assert!(handed.is_empty() && !whole);
        assert!(api.asked_by_key().is_empty());
        assert_eq!(names(&after), every_name());
        assert_eq!(unswept_since(&after), None);

        api.indexed_as.clear();
        let (handed, whole, _) = run_at(&api, &ops, 1, &after).await;
        assert_eq!(handed, ["OPS-77"]);
        assert!(whole, "the walk was still owed");
    }

    /// A backfill retires nothing, so it asks nothing, and the run after it
    /// finds what the one it stood in for would have.
    #[tokio::test]
    async fn a_backfill_keeps_the_names_it_discards_and_reads_none() {
        let (mut api, cursor) = synced().await;
        api.indexed_as.insert("PAY-228", None);
        let (_, position) = backfill(&api, &pay(), &cursor).await;
        assert!(api.asked_by_key().is_empty());
        assert_eq!(names(&position), every_name());

        let (_, whole, after) = run_at(&api, &pay(), 0, &position).await;
        assert!(!whole);
        assert_eq!(api.asked_by_key(), ["issue:OPS-77", "issue:PAY-228"]);
        let (_, position) = backfill(&api, &pay(), &after).await;
        assert_eq!(unswept_since(&position), Some(noon()), "still owed");
        let (_, whole, _) = run_at(&api, &pay(), 24, &position).await;
        assert!(whole);
    }

    /// A new ticket is named. One that is gone stays named: no ordinary run
    /// retires it either.
    #[tokio::test]
    async fn an_ordinary_run_names_what_it_meets_and_keeps_the_rest() {
        let (mut api, cursor) = synced().await;
        api.issues.retain(|i| i["key"] != "PAY-219");
        api.issues
            .push(issue("OPS-78", "2026-08-22T12:00:00.000+0000", 0, 0));
        let (handed, _, after) = run_at(&api, &cfg(json!({})), 0, &cursor).await;
        assert_eq!(handed, ["OPS-78"]);
        assert_eq!(names(&after)["OPS"], json!([[77, 78]]));
        assert_eq!(names(&after)["PAY"], every_name()["PAY"]);
    }

    /// What every source holds after the upgrade. Its first whole walk is the
    /// old one, and writes the names.
    #[tokio::test]
    async fn a_position_without_names_compares_nothing() {
        let (mut api, cursor) = synced().await;
        let mut old: serde_json::Value = serde_json::from_str(&cursor).unwrap();
        old.as_object_mut().unwrap().remove("tickets").unwrap();
        api.indexed_as.insert("PAY-228", None);
        let (_, whole, after) = run_at(&api, &pay(), 0, &old.to_string()).await;
        assert!(whole);
        assert!(api.asked_by_key().is_empty());
        assert_eq!(
            names(&after),
            json!({ "PAY": [[219, 219], [231, 231], [236, 236]] })
        );
    }

    /// Two runs from one position, as after a held run was rolled back, ask
    /// the same and say the same.
    #[tokio::test]
    async fn two_runs_from_one_position_find_the_same() {
        let (mut api, cursor) = synced().await;
        api.indexed_as.insert("PAY-228", None);
        let first = run_at(&api, &pay(), 0, &cursor).await;
        let asked = api.asked_by_key();
        assert_eq!(run_at(&api, &pay(), 0, &cursor).await, first);
        assert_eq!(api.asked_by_key(), asked);
    }

    // ---- #3206: many tickets missed, and tickets under another key ----

    /// [`five_issues`] and a project BIG of `n` tickets, synced in full with no
    /// scope, and the position. Every ticket has a high priority.
    async fn synced_with_a_project_of(n: usize) -> (FakeApi, String) {
        let mut issues = five_issues();
        issues.extend(
            (1..=n).map(|i| issue(&format!("BIG-{i}"), "2026-08-17T10:00:00.000+0000", 0, 0)),
        );
        for issue in &mut issues {
            issue["fields"]["priority"] = json!({ "name": "High" });
        }
        let api = FakeApi {
            issues,
            ..FakeApi::default()
        };
        let (_, cursor) = keys_of(&api, &cfg(json!({})), None).await;
        api.asked_by_key();
        (api, cursor)
    }

    fn high() -> crate::JiraConfig {
        cfg(json!({ "jql_filter": "priority = High" }))
    }

    fn delete_project(api: &mut FakeApi, project: &str) {
        api.issues
            .retain(|i| Tickets::project_of(i["key"].as_str().unwrap()) != project);
    }

    /// The project's key is changed: every ticket has a new one, and both
    /// searches and reads go on accepting the old.
    fn rename(api: &mut FakeApi, former: &'static str, now: &'static str) {
        for issue in &mut api.issues {
            let key = issue["key"].as_str().unwrap().to_owned();
            if Tickets::project_of(&key) == former {
                issue["key"] = json!(key.replace(former, now));
            }
        }
        api.renamed = Some((former, now));
    }

    fn move_ticket(api: &mut FakeApi, from: &'static str, to: &'static str) {
        let issue = api.issues.iter_mut().find(|i| i["key"] == from).unwrap();
        issue["key"] = json!(to);
        api.moved.insert(from, to);
    }

    /// One more than a run asks for: it asks for none, retires nothing, and
    /// leaves the question to the walk a day later.
    #[tokio::test]
    async fn more_unmet_tickets_than_a_run_reads_cost_no_request() {
        let (mut api, cursor) = synced_with_a_project_of(501).await;
        delete_project(&mut api, "BIG");
        let three = cfg(json!({ "projects": ["PAY", "OPS", "BIG"] }));
        let (_, whole, after) = run_at(&api, &three, 0, &cursor).await;
        assert!(!whole);
        assert!(api.asked_by_key().is_empty());
        assert_eq!(names(&after)["BIG"], json!([[1, 501]]));
        assert_eq!(unswept_since(&after), Some(noon()));
        let position = crate::cursor::JiraCursor::parse(&after).unwrap();
        assert!(position.scope.unwrap().contains("BIG"));
        let (idle, whole, again) = run_at(&api, &three, 1, &after).await;
        assert!(idle.is_empty() && !whole);
        assert_eq!(again, after);
    }

    #[tokio::test]
    async fn as_many_unmet_tickets_as_a_run_reads_are_read() {
        let (mut api, cursor) = synced_with_a_project_of(500).await;
        delete_project(&mut api, "BIG");
        let three = cfg(json!({ "projects": ["PAY", "OPS", "BIG"] }));
        let (_, whole, _) = run_at(&api, &three, 0, &cursor).await;
        assert!(whole, "each is gone");
        assert_eq!(api.asked_by_key().len(), 500);
    }

    /// What a filter no longer matches leaves all the same, a day later.
    #[tokio::test]
    async fn a_narrowing_over_the_limit_is_swept_a_day_later_unread() {
        let (mut api, cursor) = synced_with_a_project_of(501).await;
        for i in 1..=501 {
            api.field_of(&format!("BIG-{i}"))["priority"] = json!({ "name": "Low" });
        }
        let (_, whole, after) = run_at(&api, &high(), 0, &cursor).await;
        assert!(!whole);
        let (handed, whole, later) = run_at(&api, &high(), 24, &after).await;
        assert_eq!(handed.len(), 5);
        assert!(whole);
        assert!(api.asked_by_key().is_empty());
        assert!(names(&later)["BIG"].is_null());
    }

    /// Out of the list and unmet, with every listed project met: its newest
    /// ticket says it still has its key, and no other name of it is in question.
    #[tokio::test]
    async fn a_large_project_taken_out_of_the_scope_costs_one_read_and_leaves_at_once() {
        let (api, cursor) = synced_with_a_project_of(501).await;
        let both = cfg(json!({ "projects": ["PAY", "OPS"] }));
        let (_, whole, _) = run_at(&api, &both, 0, &cursor).await;
        assert!(whole);
        assert_eq!(api.asked_by_key(), ["issue:BIG-501"]);
    }

    #[tokio::test]
    async fn a_renamed_project_over_the_limit_costs_no_request() {
        let (mut api, cursor) = synced_with_a_project_of(501).await;
        rename(&mut api, "BIG", "HUGE");
        let (handed, whole, _) = run_at(&api, &high(), 0, &cursor).await;
        assert_eq!(handed.len(), 506, "every ticket, under its key of now");
        assert!(!whole);
        assert!(api.asked_by_key().is_empty());
    }

    #[tokio::test]
    async fn a_small_renamed_project_costs_one_read_a_ticket_and_no_search() {
        let (mut api, cursor) = synced_with_a_project_of(2).await;
        rename(&mut api, "BIG", "HUGE");
        let (_, whole, after) = run_at(&api, &high(), 0, &cursor).await;
        assert!(whole, "the walk met each under its key of now");
        assert_eq!(api.asked_by_key(), ["issue:BIG-1", "issue:BIG-2"]);
        assert_eq!(names(&after)["HUGE"], json!([[1, 2]]));
        assert!(names(&after)["BIG"].is_null());
    }

    /// BANK is PAY's former key, and the index lacks every ticket of it. Nothing
    /// the walk met says so, but that it met one project of two.
    #[tokio::test]
    async fn a_project_listed_by_its_former_key_that_the_index_lacks_whole_is_kept() {
        let (mut api, cursor) = synced().await;
        api.renamed = Some(("BANK", "PAY"));
        for key in PAY_ISSUES {
            api.indexed_as.insert(key, None);
        }
        let listed = cfg(json!({ "projects": ["BANK", "OPS"] }));
        let (handed, whole, _) = run_at(&api, &listed, 0, &cursor).await;
        assert_eq!(handed, ["OPS-77"]);
        assert!(!whole);
        assert_eq!(api.asked_by_key(), ["issue:PAY-219"]);
    }

    /// The price of that: WEB has no ticket, so OPS may be what it is called
    /// now, and leaves a day later.
    #[tokio::test]
    async fn a_project_taken_out_beside_a_listed_one_without_a_ticket_leaves_a_day_later() {
        let (api, cursor) = synced().await;
        let listed = cfg(json!({ "projects": ["PAY", "WEB"] }));
        let (_, whole, after) = run_at(&api, &listed, 0, &cursor).await;
        assert!(!whole);
        assert_eq!(api.asked_by_key(), ["issue:OPS-77"]);
        let (_, whole, later) = run_at(&api, &listed, 24, &after).await;
        assert!(whole);
        assert!(names(&later)["OPS"].is_null());
    }

    /// Moved, and the index lacks it under its new key too: the old row is all
    /// the mirror has of it.
    #[tokio::test]
    async fn a_ticket_that_answers_under_a_key_the_walk_did_not_meet_is_kept() {
        let (mut api, cursor) = synced().await;
        move_ticket(&mut api, "PAY-228", "OPS-78");
        api.indexed_as.insert("OPS-78", None);
        let both = cfg(json!({ "projects": ["PAY", "OPS"] }));
        let (_, whole, _) = run_at(&api, &both, 0, &cursor).await;
        assert!(!whole);
        assert_eq!(api.asked_by_key(), ["issue:PAY-228"]);
    }

    #[tokio::test]
    async fn a_renamed_project_the_index_has_not_caught_up_with_is_kept() {
        let (mut api, cursor) = synced().await;
        rename(&mut api, "PAY", "BANK");
        for key in ["BANK-219", "BANK-228", "BANK-231", "BANK-236"] {
            api.indexed_as.insert(key, None);
        }
        let both = cfg(json!({ "projects": ["PAY", "OPS"] }));
        let (handed, whole, _) = run_at(&api, &both, 0, &cursor).await;
        assert_eq!(handed, ["OPS-77"]);
        assert!(!whole);
        assert_eq!(api.asked_by_key(), ["issue:PAY-219"]);
    }

    #[tokio::test]
    async fn a_ticket_moved_out_of_the_scope_is_left_to_the_sweep() {
        let (mut api, cursor) = synced().await;
        move_ticket(&mut api, "PAY-228", "WEB-1");
        let both = cfg(json!({ "projects": ["PAY", "OPS"] }));
        let (_, whole, _) = run_at(&api, &both, 0, &cursor).await;
        assert!(whole);
        assert_eq!(api.asked_by_key(), ["issue:PAY-228"]);
    }

    /// The index knows a ticket by the key it has now.
    #[tokio::test]
    async fn a_moved_ticket_is_asked_of_the_index_under_its_new_key() {
        let (mut api, cursor) = synced_with_a_project_of(0).await;
        move_ticket(&mut api, "PAY-228", "OPS-78");
        api.field_of("OPS-78")["priority"] = json!({ "name": "Low" });
        let (_, whole, _) = run_at(&api, &high(), 0, &cursor).await;
        assert!(whole, "the filter doesn't match it");
        assert_eq!(
            api.asked_by_key(),
            ["issue:PAY-228", "key:OPS-78 anywhere", "key:OPS-78 scope"]
        );
    }

    // ---- #3211: a renamed project the reader lists by its new key ----

    fn listing(projects: &[&str]) -> crate::JiraConfig {
        cfg(json!({ "projects": projects }))
    }

    /// PAY is BANK now, and the reader put BANK in the list. The index holds a
    /// part of it, so every listed project was met and PAY is out of the list.
    #[tokio::test]
    async fn a_renamed_project_listed_by_its_new_key_that_the_index_holds_part_of_is_kept() {
        let (mut api, cursor) = synced().await;
        rename(&mut api, "PAY", "BANK");
        api.indexed_as.insert("BANK-228", None);
        let listed = listing(&["BANK", "OPS"]);
        let (_, whole, after) = run_at(&api, &listed, 0, &cursor).await;
        assert!(!whole);
        assert_eq!(
            api.asked_by_key(),
            ["issue:PAY-236", "issue:PAY-219", "issue:PAY-228"]
        );
        assert_eq!(names(&after)["PAY"], every_name()["PAY"]);
        assert_eq!(unswept_since(&after), Some(noon()));

        api.indexed_as.clear();
        let (handed, whole, later) = run_at(&api, &listed, 24, &after).await;
        assert!(whole);
        assert!(handed.contains(&"BANK-228".to_owned()), "{handed:?}");
        assert!(names(&later)["PAY"].is_null());
    }

    /// With the index whole, the walk met each ticket under its new key, and the
    /// old rows need not wait a day.
    #[tokio::test]
    async fn a_renamed_project_listed_by_its_new_key_leaves_under_its_old_keys_at_once() {
        let (mut api, cursor) = synced().await;
        rename(&mut api, "PAY", "BANK");
        let (_, whole, after) = run_at(&api, &listing(&["BANK", "OPS"]), 0, &cursor).await;
        assert!(whole);
        assert_eq!(api.asked_by_key().len(), 5, "one, and then each name");
        assert!(names(&after)["PAY"].is_null());
    }

    #[tokio::test]
    async fn a_renamed_project_whose_newest_ticket_is_gone_is_asked_for_the_next() {
        let (mut api, cursor) = synced().await;
        rename(&mut api, "PAY", "BANK");
        api.issues.retain(|i| i["key"] != "BANK-236");
        api.indexed_as.insert("BANK-228", None);
        let (_, whole, _) = run_at(&api, &listing(&["BANK", "OPS"]), 0, &cursor).await;
        assert!(!whole);
        assert_eq!(
            api.asked_by_key(),
            [
                "issue:PAY-236",
                "issue:PAY-231",
                "issue:PAY-219",
                "issue:PAY-228"
            ]
        );
    }

    #[tokio::test]
    async fn a_deleted_project_taken_out_of_the_scope_costs_three_reads() {
        let (mut api, cursor) = synced_with_a_project_of(5).await;
        delete_project(&mut api, "BIG");
        let (_, whole, _) = run_at(&api, &listing(&["PAY", "OPS"]), 0, &cursor).await;
        assert!(whole);
        assert_eq!(
            api.asked_by_key(),
            ["issue:BIG-5", "issue:BIG-4", "issue:BIG-3"]
        );
    }

    /// Moved by itself it got another number, so BIG is not OPS now.
    #[tokio::test]
    async fn a_ticket_moved_by_itself_to_a_listed_project_says_nothing_of_the_one_it_left() {
        let (mut api, cursor) = synced_with_a_project_of(2).await;
        move_ticket(&mut api, "BIG-2", "OPS-78");
        let (_, whole, _) = run_at(&api, &listing(&["PAY", "OPS"]), 0, &cursor).await;
        assert!(whole);
        assert_eq!(api.asked_by_key(), ["issue:BIG-2", "issue:BIG-1"]);
    }

    /// Each answer is out of scope and says nothing, and a run asks for three at
    /// most.
    #[tokio::test]
    async fn a_project_renamed_and_taken_out_of_the_scope_costs_three_reads_and_leaves_at_once() {
        let (mut api, cursor) = synced_with_a_project_of(5).await;
        rename(&mut api, "BIG", "HUGE");
        let (_, whole, _) = run_at(&api, &listing(&["PAY", "OPS"]), 0, &cursor).await;
        assert!(whole);
        assert_eq!(
            api.asked_by_key(),
            ["issue:BIG-5", "issue:BIG-4", "issue:BIG-3"]
        );
    }

    /// PAY is BANK now. Its newest ticket had been moved to WEB by itself, and by
    /// chance got the number it had. Read as the project's new key, it hid the
    /// rename, and the tickets the index lacks left unread.
    #[tokio::test]
    async fn a_ticket_that_kept_its_number_out_of_the_list_hides_no_rename() {
        let (mut api, cursor) = synced().await;
        move_ticket(&mut api, "PAY-236", "WEB-236");
        rename(&mut api, "PAY", "BANK");
        api.indexed_as.insert("BANK-228", None);
        let listed = listing(&["BANK", "OPS"]);
        let (_, whole, after) = run_at(&api, &listed, 0, &cursor).await;
        assert!(!whole);
        assert_eq!(
            api.asked_by_key(),
            [
                "issue:PAY-236",
                "issue:PAY-231",
                "issue:PAY-219",
                "issue:PAY-228"
            ]
        );
        assert_eq!(names(&after)["PAY"], every_name()["PAY"]);

        api.indexed_as.clear();
        let (handed, whole, later) = run_at(&api, &listed, 24, &after).await;
        assert!(whole);
        assert!(handed.contains(&"BANK-228".to_owned()), "{handed:?}");
        assert!(names(&later)["PAY"].is_null());
    }

    #[tokio::test]
    async fn two_tickets_moved_out_of_the_list_are_followed_by_the_third() {
        let (mut api, cursor) = synced().await;
        move_ticket(&mut api, "PAY-236", "WEB-236");
        move_ticket(&mut api, "PAY-231", "HUGE-231");
        rename(&mut api, "PAY", "BANK");
        api.indexed_as.insert("BANK-219", None);
        let (_, whole, _) = run_at(&api, &listing(&["BANK", "OPS"]), 0, &cursor).await;
        assert!(!whole);
        assert_eq!(
            api.asked_by_key(),
            [
                "issue:PAY-236",
                "issue:PAY-231",
                "issue:PAY-228",
                "issue:PAY-219"
            ]
        );
    }

    /// `n` projects of one ticket each beside [`five_issues`], synced in full with
    /// no scope, and the position.
    async fn synced_with_projects(n: usize) -> (FakeApi, String) {
        let mut issues = five_issues();
        issues.extend(
            (1..=n).map(|i| issue(&format!("P{i}-1"), "2026-08-17T10:00:00.000+0000", 0, 0)),
        );
        let api = FakeApi {
            issues,
            ..FakeApi::default()
        };
        let (_, cursor) = keys_of(&api, &cfg(json!({})), None).await;
        api.asked_by_key();
        (api, cursor)
    }

    /// A source without a scope gets a list, and one more project than a run
    /// asks about is not in it.
    #[tokio::test]
    async fn more_projects_out_of_the_list_than_a_run_reads_cost_no_request() {
        let (api, cursor) = synced_with_projects(501).await;
        let listed = listing(&["PAY", "OPS"]);
        let (_, whole, after) = run_at(&api, &listed, 0, &cursor).await;
        assert!(!whole);
        let (_, whole, _) = run_at(&api, &listed, 24, &after).await;
        assert!(whole);
        assert!(api.asked_by_key().is_empty());
    }

    #[tokio::test]
    async fn as_many_projects_out_of_the_list_as_a_run_reads_are_read() {
        let (api, cursor) = synced_with_projects(500).await;
        let (_, whole, _) = run_at(&api, &listing(&["PAY", "OPS"]), 0, &cursor).await;
        assert!(whole, "each still has its key");
        assert_eq!(api.asked_by_key().len(), 500);
    }

    /// Nor does a refusal keep the project: one removed together with the
    /// account's access to it would wait a day for nothing.
    #[tokio::test]
    async fn a_refused_read_of_a_project_out_of_the_list_says_nothing() {
        let (mut api, cursor) = synced().await;
        api.issue_status = Some(403);
        let (_, whole, _) = run_at(&api, &pay(), 0, &cursor).await;
        assert!(whole);
        assert_eq!(api.asked_by_key(), ["issue:OPS-77"]);
    }

    /// Refused for one ticket, the project is asked by the next.
    #[tokio::test]
    async fn a_refused_ticket_of_a_renamed_project_is_followed_by_the_next() {
        let (mut api, cursor) = synced().await;
        rename(&mut api, "PAY", "BANK");
        api.refused_key = Some("PAY-236");
        api.indexed_as.insert("BANK-228", None);
        let (_, whole, _) = run_at(&api, &listing(&["BANK", "OPS"]), 0, &cursor).await;
        assert!(!whole);
        assert_eq!(
            api.asked_by_key(),
            [
                "issue:PAY-236",
                "issue:PAY-231",
                "issue:PAY-219",
                "issue:PAY-228"
            ]
        );
    }

    /// A Jira that fails, perhaps because it re-indexes after the rename, says
    /// nothing that the sweep may go by.
    #[tokio::test]
    async fn a_failed_read_of_a_project_out_of_the_list_counts_as_a_missed_ticket() {
        for status in [500, 503, 429, 0] {
            let (mut api, cursor) = synced().await;
            rename(&mut api, "PAY", "BANK");
            api.indexed_as.insert("BANK-228", None);
            api.issue_status = Some(status);
            let listed = listing(&["BANK", "OPS"]);
            let (_, whole, after) = run_at(&api, &listed, 0, &cursor).await;
            assert!(!whole, "{status}");
            assert_eq!(api.asked_by_key(), ["issue:PAY-236"]);
            assert_eq!(names(&after)["PAY"], every_name()["PAY"]);
            assert_eq!(unswept_since(&after), Some(noon()));

            let (idle, whole, again) = run_at(&api, &listed, 1, &after).await;
            assert!(idle.is_empty() && !whole);
            assert_eq!(again, after);
            api.indexed_as.clear();
            let (handed, whole, later) = run_at(&api, &listed, 24, &after).await;
            assert!(whole);
            assert!(handed.contains(&"BANK-228".to_owned()), "{handed:?}");
            assert!(names(&later)["PAY"].is_null());
            assert!(api.asked_by_key().is_empty());
        }
    }

    /// Else a failing Jira would be asked for three tickets of every project.
    #[tokio::test]
    async fn the_first_failed_read_of_a_project_out_of_the_list_ends_the_reads() {
        for status in [503, 0] {
            let (mut api, cursor) = synced_with_a_project_of(2).await;
            api.issue_status = Some(status);
            let (_, whole, _) = run_at(&api, &pay(), 0, &cursor).await;
            assert!(!whole, "{status}");
            assert_eq!(api.asked_by_key(), ["issue:BIG-2"]);
        }
    }

    /// BIG-2 is OPS-78 now and the index lacks it, so the old row is all the
    /// mirror has of a ticket in scope.
    #[tokio::test]
    async fn a_ticket_moved_to_a_listed_project_that_the_walk_did_not_meet_is_kept() {
        let (mut api, cursor) = synced_with_a_project_of(2).await;
        move_ticket(&mut api, "BIG-2", "OPS-78");
        api.indexed_as.insert("OPS-78", None);
        let listed = listing(&["PAY", "OPS"]);
        let (_, whole, after) = run_at(&api, &listed, 0, &cursor).await;
        assert!(!whole);
        assert_eq!(api.asked_by_key(), ["issue:BIG-2"]);
        assert_eq!(names(&after)["BIG"], json!([[1, 2]]));
        api.indexed_as.clear();
        let (handed, whole, later) = run_at(&api, &listed, 24, &after).await;
        assert!(whole);
        assert!(handed.contains(&"OPS-78".to_owned()), "{handed:?}");
        assert!(names(&later)["BIG"].is_null());
    }

    #[tokio::test]
    async fn a_ticket_moved_out_of_the_list_says_nothing_of_the_project_it_left() {
        let (mut api, cursor) = synced_with_a_project_of(2).await;
        move_ticket(&mut api, "BIG-2", "WEB-1");
        let (_, whole, _) = run_at(&api, &listing(&["PAY", "OPS"]), 0, &cursor).await;
        assert!(whole);
        assert_eq!(api.asked_by_key(), ["issue:BIG-2", "issue:BIG-1"]);
    }

    /// Renamed is said of the one project and not of the other: BIG-1 and BIG-2
    /// answer under their own keys, and would hold the run if they were judged.
    #[tokio::test]
    async fn a_project_taken_out_beside_a_renamed_one_leaves_at_once() {
        let (mut api, cursor) = synced_with_a_project_of(2).await;
        rename(&mut api, "PAY", "BANK");
        let (_, whole, after) = run_at(&api, &listing(&["BANK", "OPS"]), 0, &cursor).await;
        assert!(whole);
        assert_eq!(
            api.asked_by_key(),
            [
                "issue:BIG-2",
                "issue:PAY-236",
                "issue:PAY-219",
                "issue:PAY-228",
                "issue:PAY-231",
                "issue:PAY-236"
            ]
        );
        assert!(names(&after)["BIG"].is_null());
    }

    /// Both were renamed, and the index lacks a ticket of the second alone.
    #[tokio::test]
    async fn a_second_renamed_project_is_asked_about_too() {
        let (mut api, cursor) = synced_with_a_project_of(2).await;
        rename(&mut api, "BIG", "HUGE");
        rename(&mut api, "PAY", "BANK");
        for (former, now) in [("BIG-1", "HUGE-1"), ("BIG-2", "HUGE-2")] {
            api.moved.insert(former, now);
        }
        api.indexed_as.insert("BANK-228", None);
        let listed = listing(&["HUGE", "BANK", "OPS"]);
        let (_, whole, _) = run_at(&api, &listed, 0, &cursor).await;
        assert!(!whole);
        assert_eq!(
            api.asked_by_key(),
            [
                "issue:BIG-2",
                "issue:PAY-236",
                "issue:BIG-1",
                "issue:BIG-2",
                "issue:PAY-219",
                "issue:PAY-228"
            ]
        );
    }

    /// The first answer shows the walk missed a ticket, so no name is read.
    #[tokio::test]
    async fn a_renamed_project_whose_newest_ticket_the_walk_did_not_meet_costs_one_read() {
        let (mut api, cursor) = synced().await;
        rename(&mut api, "PAY", "BANK");
        api.indexed_as.insert("BANK-236", None);
        let (_, whole, _) = run_at(&api, &listing(&["BANK", "OPS"]), 0, &cursor).await;
        assert!(!whole);
        assert_eq!(api.asked_by_key(), ["issue:PAY-236"]);
    }

    #[tokio::test]
    async fn a_large_renamed_project_listed_by_its_new_key_leaves_a_day_later() {
        let (mut api, cursor) = synced_with_a_project_of(501).await;
        rename(&mut api, "BIG", "HUGE");
        let listed = listing(&["HUGE", "PAY", "OPS"]);
        let (_, whole, after) = run_at(&api, &listed, 0, &cursor).await;
        assert!(!whole);
        assert_eq!(api.asked_by_key(), ["issue:BIG-501"]);
        let (_, whole, later) = run_at(&api, &listed, 24, &after).await;
        assert!(whole);
        assert!(names(&later)["BIG"].is_null());
    }

    /// The `ticket` kind claims `full_sync_exhaustive: true`, and the engine
    /// tombstones every row of such a kind that a full sync did not return. A
    /// run that stopped after the first page would therefore not merely sync
    /// less -- it would delete the rest of the corpus from the mirror. So the
    /// claim's paging
    /// half is pinned separately from the "which requests went out" assertion
    /// above: *every* key arrives, whatever the page size.
    #[tokio::test]
    async fn a_full_sync_walks_the_whole_total_not_just_the_first_page() {
        let api = FakeApi {
            issues: five_issues(),
            ..FakeApi::default()
        };
        for page_size in [1, 2, 3, 4, 5, 100] {
            let (mut keys, _) = keys_of(
                &api,
                &cfg(serde_json::json!({ "page_size": page_size })),
                None,
            )
            .await;
            keys.sort();
            assert_eq!(
                keys,
                vec!["OPS-77", "PAY-219", "PAY-228", "PAY-231", "PAY-236"],
                "page_size {page_size} did not deliver the whole corpus"
            );
        }
    }

    /// `total` is a live number and can shrink under the run. An empty page
    /// must end the loop, or the adapter spins forever against a server that
    /// keeps saying "there are more".
    #[tokio::test]
    async fn an_empty_page_ends_the_run() {
        let api = FakeApi {
            issues: Vec::new(),
            ..FakeApi::default()
        };
        let mut sink = VecSink(Vec::new());
        let cursor = run(&api, &cfg(serde_json::json!({})), None, &mut sink)
            .await
            .unwrap();
        assert!(sink.0.is_empty());
        assert_eq!(api.count("search@"), 1);
        // A full sync that found nothing still hands back a readable cursor.
        let parsed = crate::cursor::JiraCursor::parse(&cursor).unwrap();
        assert_eq!(parsed.updated_to, None);
    }

    /// The comment endpoint pages like `/search` does, and a discussion longer
    /// than one page is exactly the case the completion exists for. Stopping
    /// after the first page would put a *shorter* comment list in `payload`
    /// than the container's own `total` claims -- and the next run would
    /// re-fetch the issue forever, because the container would still look
    /// truncated.
    #[tokio::test]
    async fn completion_pages_the_comment_endpoint_too() {
        let api = FakeApi {
            issues: vec![issue("PAY-231", "2026-08-22T11:48:00.000+0000", 0, 5)],
            comments: HashMap::from([(
                "PAY-231".to_owned(),
                (0..5)
                    .map(|i| {
                        serde_json::json!({ "id": format!("c{i}"), "body": format!("full {i}") })
                    })
                    .collect(),
            )]),
            ..FakeApi::default()
        };
        let mut sink = VecSink(Vec::new());
        run(
            &api,
            &cfg(serde_json::json!({ "page_size": 2 })),
            None,
            &mut sink,
        )
        .await
        .unwrap();
        assert_eq!(
            api.calls()
                .iter()
                .filter(|c| c.starts_with("comments:"))
                .collect::<Vec<_>>(),
            vec![
                "comments:PAY-231@0",
                "comments:PAY-231@2",
                "comments:PAY-231@4"
            ]
        );
        let item = &sink.0[0];
        assert_eq!(
            item.payload["fields"]["comment"]["comments"]
                .as_array()
                .unwrap()
                .len(),
            5
        );
        assert!(item.body_text.contains("full 4"), "{}", item.body_text);
    }

    /// A server that ignored `fields=comment` returns no container at all --
    /// the adapter must not read that as "no comments".
    #[tokio::test]
    async fn fetches_comments_when_the_container_is_absent() {
        let api = FakeApi {
            issues: vec![serde_json::json!({
                "key": "PAY-231",
                "fields": { "summary": "s", "updated": "2026-08-22T11:48:00.000+0000" }
            })],
            comments: HashMap::from([(
                "PAY-231".to_owned(),
                vec![serde_json::json!({ "id": "c0", "body": "fetched" })],
            )]),
            worklogs: HashMap::from([(
                "PAY-231".to_owned(),
                vec![serde_json::json!({ "id": "w0", "timeSpentSeconds": 900 })],
            )]),
            ..FakeApi::default()
        };
        let mut sink = VecSink(Vec::new());
        run(&api, &cfg(serde_json::json!({})), None, &mut sink)
            .await
            .unwrap();
        assert_eq!(api.count("comments:PAY-231"), 1);
        assert_eq!(api.count("worklogs:PAY-231"), 1);
        assert!(sink.0[0].body_text.contains("fetched"));
        assert_eq!(
            sink.0[0].payload["fields"]["worklog"]["worklogs"][0]["id"],
            "w0"
        );
    }

    /// `n` issues on one page whose worklog containers inline 20 of 25, the
    /// Data Center cut (#2167); each key's read takes longer the earlier it
    /// is in the walk, so reads finish in the reverse of walk order.
    fn truncated_worklogs(n: usize) -> FakeApi {
        let keys: Vec<String> = (0..n).map(|i| format!("PAY-{}", 300 + i)).collect();
        let worklog = |key: &str, i: usize| serde_json::json!({ "id": format!("{key}-w{i}") });
        FakeApi {
            issues: keys
                .iter()
                .enumerate()
                .map(|(i, key)| {
                    let mut raw = issue(key, &format!("2026-08-22T11:{i:02}:00.000+0000"), 0, 0);
                    raw["fields"]["worklog"] = serde_json::json!({
                        "startAt": 0, "maxResults": 20, "total": 25,
                        "worklogs": (0..20).map(|w| worklog(key, w)).collect::<Vec<_>>()
                    });
                    raw
                })
                .collect(),
            worklogs: keys
                .iter()
                .map(|key| (key.clone(), (0..25).map(|w| worklog(key, w)).collect()))
                .collect(),
            worklog_ms: keys
                .iter()
                .enumerate()
                .map(|(i, key)| (key.clone(), 2 * (n - i) as u64))
                .collect(),
            ..FakeApi::default()
        }
    }

    /// A 401 on a worklog completion still fails the run immediately, and
    /// nothing on the page reaches the sink (#2167, #3228).
    #[tokio::test]
    async fn a_401_worklog_completion_fails_the_run_and_stops_the_page() {
        let mut api = truncated_worklogs(10);
        api.worklog_failures.insert("PAY-303", 401);
        let mut sink = VecSink(Vec::new());
        let err = run(&api, &cfg(serde_json::json!({})), None, &mut sink)
            .await
            .expect_err("a 401 worklog completion fails the run");
        assert!(
            matches!(err, SourceError::Unauthorized { status: Some(401) }),
            "{err:?}"
        );
        assert!(sink.0.is_empty(), "{:?} reached the sink", sink.0);
    }

    /// Battery clause 2, and the reason the cursor carries a `seen` set: the
    /// two-minute overlap re-fetches, and the run must still emit nothing and
    /// return the *same bytes*.
    ///
    /// Necessary and **not** sufficient on its own -- a full sync skips
    /// nothing, so this sequence is stable even with the `seen_in_window`
    /// defect. See
    /// [`one_new_issue_then_an_idle_poll_settles`](fn@one_new_issue_then_an_idle_poll_settles).
    #[tokio::test]
    async fn an_idle_incremental_emits_nothing_and_returns_the_same_cursor() {
        let api = FakeApi {
            issues: five_issues(),
            ..FakeApi::default()
        };
        let config = cfg(serde_json::json!({}));
        let mut first = VecSink(Vec::new());
        let cursor = run(&api, &config, None, &mut first).await.unwrap();
        assert_eq!(first.0.len(), 5);

        let mut second = VecSink(Vec::new());
        let again = run(&api, &config, Some(cursor.clone()), &mut second)
            .await
            .unwrap();
        assert!(second.0.is_empty(), "{:?}", second.0);
        assert_eq!(
            again, cursor,
            "an idle run must hand back the cursor it was given"
        );
    }

    /// The sequence that actually certifies cursor discipline: **one new issue
    /// and then an idle poll**, twice over.
    ///
    /// Full-sync-then-idle passes even when the run hands
    /// [`JiraCursor::advanced`](crate::cursor::JiraCursor::advanced) only what
    /// it *emitted*, because a full sync skips nothing and `seen` therefore
    /// comes out the same either way. This one does not: run 2 skips PAY-231
    /// as already delivered, and if that pair drops out of `seen`, run 3 --
    /// whose window still reaches back over it -- emits it again. The watermark
    /// holds perfectly the whole time, so nothing watching the cursor's
    /// timestamp can see the failure.
    ///
    /// The edits are one minute apart on purpose: the overlap is two minutes,
    /// so each run's window still contains the pair the previous run skipped.
    #[tokio::test]
    async fn one_new_issue_then_an_idle_poll_settles() {
        let mut api = FakeApi {
            issues: five_issues(),
            ..FakeApi::default()
        };
        let config = cfg(serde_json::json!({}));

        let (full, c1) = keys_of(&api, &config, None).await;
        assert_eq!(full.len(), 5);

        // One issue edited: it is the only thing that comes back, and PAY-231
        // -- still inside the two-minute window -- is recognised, not re-sent.
        api.edit("PAY-236", "2026-08-22T11:49:00.000+0000");
        let (second, c2) = keys_of(&api, &config, Some(c1)).await;
        assert_eq!(second, vec!["PAY-236".to_owned()]);

        // A second edit, one minute on. PAY-231 *and* PAY-236 are both still in
        // the window; both must be recognised. This is the assertion that goes
        // red when `advanced` is fed only the emitted pairs.
        api.edit("OPS-77", "2026-08-22T11:50:00.000+0000");
        let (third, c3) = keys_of(&api, &config, Some(c2)).await;
        assert_eq!(
            third,
            vec!["OPS-77".to_owned()],
            "a pair skipped as already-delivered must stay in `seen`, or it comes back \
             unrecognised on the next run"
        );

        // And now nothing at all changed: the run is idle and says so.
        let (idle, c4) = keys_of(&api, &config, Some(c3.clone())).await;
        assert!(idle.is_empty(), "{idle:?}");
        assert_eq!(
            c4, c3,
            "an idle poll must hand back the cursor it was given"
        );
    }

    /// The trap the `serverInfo` call exists for, at the layer that sends the
    /// query.
    ///
    /// JQL date literals carry no zone and are read in the **server's**. A
    /// watermark rendered in UTC and sent to a `+02:00` server therefore names
    /// an instant two hours earlier, and the query returns two extra hours of
    /// issues on every incremental run. That is invisible in the emitted items
    /// as long as everything in the extra band is still in `seen` -- so the
    /// issue here sits *outside* the two-minute overlap the cursor remembers
    /// and inside the two-hour band the mistake would open. Under the correct
    /// rendering the idle run does not see it at all; under a UTC rendering it
    /// comes back unrecognised and is emitted.
    ///
    /// `time.rs` pins the renderer itself. This pins that the run hands it the
    /// zone the server reported rather than a zero.
    #[tokio::test]
    async fn the_watermark_literal_is_read_in_the_servers_zone() {
        let mut issues = five_issues();
        // 11:46Z is the floor an idle run really queries from; 09:46Z is the
        // floor a UTC-rendered literal would open on a +02:00 server.
        issues.push(issue("PAY-500", "2026-08-22T10:30:00.000+0000", 0, 0));
        let api = FakeApi {
            issues,
            ..FakeApi::default()
        };
        let config = cfg(serde_json::json!({}));
        let (full, cursor) = keys_of(&api, &config, None).await;
        assert_eq!(full.len(), 6);
        // Outside the overlap window, so the cursor does not remember it -- the
        // only thing keeping it out of the next run is the query's lower bound.
        let seen: Vec<String> = crate::cursor::JiraCursor::parse(&cursor)
            .unwrap()
            .seen
            .into_iter()
            .map(|s| s.k)
            .collect();
        assert!(!seen.contains(&"PAY-500".to_owned()), "{seen:?}");

        let (idle, again) = keys_of(&api, &config, Some(cursor.clone())).await;
        assert!(
            idle.is_empty(),
            "the query floor reached back further than the server's zone puts it: {idle:?}"
        );
        assert_eq!(again, cursor);
    }

    /// Battery clause 2 says an idle run returns the cursor it was handed
    /// **byte-identically**, and the run keeps that promise by handing back the
    /// input string rather than re-encoding the struct. Re-encoding looks
    /// equivalent and is not: the envelope carries the zone its watermark was
    /// taken in, so the first idle poll after the server crossed a daylight
    /// saving boundary would come back with a different `tz_offset_secs` and a
    /// window widened to 65 minutes -- a changed cursor for a run in which
    /// nothing happened, which is exactly the activity line the clause exists
    /// to suppress.
    #[tokio::test]
    async fn an_idle_run_after_the_server_changed_zone_returns_the_same_bytes() {
        let mut api = FakeApi {
            issues: five_issues(),
            offset_secs: 2 * 3600,
            ..FakeApi::default()
        };
        let config = cfg(serde_json::json!({}));
        let (full, cursor) = keys_of(&api, &config, None).await;
        assert_eq!(full.len(), 5);

        // Winter time: the server is now an hour west of where the cursor was
        // written, so the next run widens its overlap. Nothing changed upstream.
        api.offset_secs = 3600;
        let (idle, again) = keys_of(&api, &config, Some(cursor.clone())).await;
        assert!(idle.is_empty(), "{idle:?}");
        assert_eq!(
            again, cursor,
            "a run that emitted nothing must return the bytes it was handed, zone change included"
        );
    }

    /// A walk that hits the page cap **fails**; it never comes back as a
    /// completed sync.
    ///
    /// This is the one that matters most, and it is the one mockd structurally
    /// cannot see: the fixture is seven issues, so the cap is a real-server-only
    /// failure mode. The `ticket` kind claims `full_sync_exhaustive: true`,
    /// which is the engine's licence to tombstone every row of that kind a
    /// `cursor: None` run did not return. An `Ok` here is therefore not "we
    /// synced a bit less" -- it is authorisation to delete everything past the
    /// cap. And because
    /// the query is `ORDER BY created ASC`, what falls off the end is the
    /// newest work, so the rows offered up for deletion are exactly the ones
    /// someone is looking at today.
    ///
    /// The assertion is the *outcome*, not the emission: items do reach the
    /// sink before the cap, and that is fine. What must not happen is the run
    /// telling the engine it saw the whole corpus.
    #[tokio::test]
    async fn a_walk_that_hits_the_page_cap_fails_instead_of_reporting_a_completed_sync() {
        let api = FakeApi {
            endless: true,
            ..FakeApi::default()
        };
        let mut sink = VecSink(Vec::new());
        let got = run(&api, &cfg(serde_json::json!({})), None, &mut sink)
            .await
            .unwrap_err();
        assert!(
            matches!(&got, SourceError::Protocol { message: m, .. } if m.contains("partial walk")),
            "{got:?}"
        );
        // The cap fired where it is meant to, rather than the run ending for
        // some other reason that happens to look the same.
        assert_eq!(api.count("search@"), MAX_PAGES as usize);
        assert!(
            !sink.0.is_empty(),
            "the items before the cap are still delivered; it is the verdict that changes"
        );
    }

    /// The one run after the server's UTC offset changed reaches back an hour
    /// further than the overlap, and it is the **current** offset that decides
    /// that -- comparing the cursor's zone against itself would make the
    /// widening unreachable.
    ///
    /// `cursor.rs` pins that [`JiraCursor::since`] widens; this pins that the
    /// run gives it something to compare against. The issue in the seam is
    /// outside the two-minute overlap and therefore not in `seen`, so the only
    /// thing that can bring it back is the wider floor -- and the watermark
    /// must not follow it backwards.
    #[tokio::test]
    async fn the_run_after_a_zone_change_widens_its_window_once() {
        let mut issues = five_issues();
        // 48 minutes before the watermark: inside the 65-minute widening,
        // outside the 2-minute overlap.
        issues.push(issue("PAY-501", "2026-08-22T11:00:00.000+0000", 0, 0));
        let mut api = FakeApi {
            issues,
            offset_secs: 2 * 3600,
            ..FakeApi::default()
        };
        let config = cfg(serde_json::json!({}));
        let (_, cursor) = keys_of(&api, &config, None).await;

        // Same corpus, unchanged; only the server's zone moved.
        api.offset_secs = 3600;
        let (widened, advanced) = keys_of(&api, &config, Some(cursor)).await;
        assert_eq!(
            widened,
            vec!["PAY-501".to_owned()],
            "the run after a zone change must re-read the daylight-saving seam"
        );
        assert_eq!(
            crate::cursor::JiraCursor::parse(&advanced)
                .unwrap()
                .updated_to,
            crate::time::parse_jira_time("2026-08-22T11:48:00.000+0000"),
            "re-reading the seam must not drag the watermark back into it"
        );
    }

    /// **Two changes inside one second are two versions, and both are
    /// delivered** (issue #345).
    ///
    /// This is the fix's own test, and its fixture is the sequence a real
    /// installation runs constantly: something changes, a sync records the
    /// issue, and something else changes it again before that second is out.
    /// `knobas_app::sources::write_queue::after_landing` runs a sync after every
    /// landed write, so *comment through knobas, then reassign in Jira* is
    /// exactly this shape -- measured on Jira DC 10.3.24 with 88 ms between the
    /// two.
    ///
    /// **The stamp does not move between the two changes, and that is the
    /// point.** `/search` reports `updated` to the second while an issue
    /// changes in milliseconds, so a run cannot see a difference in the
    /// timestamp even though there is one. While `seen` was keyed on
    /// `(key, updated)` the second change was therefore dropped before the
    /// sink -- and dropped **for ever**, because `updated` never moves again on
    /// its own and no later incremental run reaches it. Only
    /// `knobas_sync::run_backfill` recovered it, and nothing knew to run one.
    ///
    /// What it cost downstream is why this is not a cosmetic miss: `author` is
    /// the assignee on Jira (`crate::map`), and `sync.live_item.author` is what
    /// the standup digest's mirror half, the inbox's author matching (#82) and
    /// every `@me` filter key on.
    ///
    /// The last poll is here so the assertion cannot be satisfied by an adapter
    /// that simply stopped recognising anything: once the change is delivered
    /// the source must go **quiet** again, which is battery clause 2.
    #[tokio::test]
    async fn two_changes_inside_one_second_are_two_versions_and_both_are_delivered() {
        let mut issues = five_issues();
        // Its own stamp is the newest in the fixture, so it sets the watermark
        // and the whole question is `seen`, never the query's lower bound.
        issues[4] = assigned("PAY-231", "2026-08-22T11:48:00.000+0000", "mara.lindqvist");
        let mut api = FakeApi {
            issues,
            ..FakeApi::default()
        };
        let config = cfg(serde_json::json!({}));

        let mut first = VecSink(Vec::new());
        let cursor = run(&api, &config, None, &mut first).await.unwrap();
        assert_eq!(
            first
                .0
                .iter()
                .find(|i| i.entity.key == "PAY-231")
                .map(|i| i.author.clone()),
            Some(Some("mara.lindqvist".to_owned())),
            "the run that records the issue is what puts the old assignee in the mirror"
        );

        // The second change, inside the second that run recorded: the assignee
        // moves and `updated` -- as `/search` renders it -- does not.
        api.reassign("PAY-231", "knobas");

        let mut second = VecSink(Vec::new());
        let advanced = run(&api, &config, Some(cursor.clone()), &mut second)
            .await
            .unwrap();
        assert_eq!(
            second
                .0
                .iter()
                .map(|i| i.entity.key.as_str())
                .collect::<Vec<_>>(),
            vec!["PAY-231"],
            "the reassigned issue is delivered although its `updated` is unchanged"
        );
        assert_eq!(
            second.0[0].author.as_deref(),
            Some("knobas"),
            "and it carries the new assignee, which is what every `@me` reader needs"
        );
        assert_ne!(advanced, cursor, "the cursor records the new record");

        // ...and the source settles: nothing changed since, so nothing is
        // emitted and the position is handed back byte-identically.
        let mut third = VecSink(Vec::new());
        let settled = run(&api, &config, Some(advanced.clone()), &mut third)
            .await
            .unwrap();
        assert!(
            third.0.is_empty(),
            "an idle poll after the delivery must emit nothing: {:?}",
            third.0.iter().map(|i| &i.entity.key).collect::<Vec<_>>()
        );
        assert_eq!(settled, advanced, "byte-identical");
    }

    /// **The first run after the upgrade that dropped the changelog re-delivers
    /// the overlap window once, and nothing more** (#2166, spec #2163).
    ///
    /// A cursor recorded before #2165 holds fingerprints of records that
    /// carried `changelog`; the same tickets now arrive without it. The ones
    /// inside the overlap window fingerprint differently and are delivered
    /// again, once. The ones outside it are never asked for, so the run is an
    /// incremental one, and the poll after it is idle and hands the cursor
    /// back byte-identically. The version a cursor from before the upgrade
    /// carried was still read then (version 4; 5 since #2404, which orders
    /// its own full re-sync).
    #[tokio::test]
    async fn the_run_after_the_changelog_left_redelivers_only_its_overlap_window() {
        let mut issues = five_issues();
        issues.push(issue("PAY-232", "2026-08-22T11:47:30.000+0000", 0, 0));
        for raw in &mut issues {
            raw["changelog"] = serde_json::json!({
                "startAt": 0, "total": 1,
                "histories": [{"id": "1", "items": [{"field": "status", "toString": "Done"}]}]
            });
        }
        let mut api = FakeApi {
            issues,
            ..FakeApi::default()
        };
        let config = cfg(serde_json::json!({}));
        let (full, before) = keys_of(&api, &config, None).await;
        assert_eq!(full.len(), 6, "the run before the upgrade delivers all six");

        for raw in &mut api.issues {
            raw.as_object_mut().unwrap().remove("changelog");
        }
        let (mut keys, after) = keys_of(&api, &config, Some(before)).await;
        keys.sort();
        assert_eq!(
            keys,
            vec!["PAY-231", "PAY-232"],
            "only the two tickets inside the two-minute overlap come back"
        );

        let (idle, settled) = keys_of(&api, &config, Some(after.clone())).await;
        assert!(idle.is_empty(), "the next poll is idle: {idle:?}");
        assert_eq!(settled, after, "byte-identical");
    }

    /// The watermark is `max(previous, newest emitted)`, never just "newest
    /// emitted".
    ///
    /// An item can enter the window carrying an `updated` *older* than the
    /// current watermark -- an issue whose project was added to the scope, or
    /// one the credential could not see until a permission changed. Taking the
    /// newest emitted alone drags the position backwards onto it, and the next
    /// query's window widens to everything since. That is recoverable exactly
    /// while `seen` can hold the whole widened window; past
    /// [`SEEN_CAP`](knobas_source::watermark::SEEN_CAP) it is re-delivery on every poll,
    /// forever.
    #[tokio::test]
    async fn the_watermark_never_moves_backwards() {
        let mut api = FakeApi {
            issues: five_issues(),
            ..FakeApi::default()
        };
        let config = cfg(serde_json::json!({}));
        let (_, cursor) = keys_of(&api, &config, None).await;
        let before = crate::cursor::JiraCursor::parse(&cursor)
            .unwrap()
            .updated_to;
        assert_eq!(
            before,
            crate::time::parse_jira_time("2026-08-22T11:48:00.000+0000")
        );

        // Newly visible, and older than the watermark -- but inside the window,
        // so the query returns it and the run has never seen the pair.
        api.issues
            .push(issue("PAY-999", "2026-08-22T11:47:00.000+0000", 0, 0));
        let (keys, advanced) = keys_of(&api, &config, Some(cursor)).await;
        assert_eq!(keys, vec!["PAY-999".to_owned()]);
        assert_eq!(
            crate::cursor::JiraCursor::parse(&advanced)
                .unwrap()
                .updated_to,
            before,
            "emitting an item older than the watermark must not move the watermark back to it"
        );
    }

    /// **The ceiling** (#1622). While the walk pages, PAY-3 (not reached yet)
    /// is edited and arrives on the second page stamped 11:44:30, past the
    /// newest issue the probe saw at the run's start (11:20). PAY-1, on the
    /// page already walked, is edited at 11:30 in the same minutes.
    ///
    /// Advancing to 11:44:30 would put the next query's bound at 11:42 and
    /// lose PAY-1's edit for good. Held at the ceiling, the next run queries
    /// from 11:18, delivers PAY-1 and recognises PAY-3, which it already has.
    #[tokio::test]
    async fn an_issue_edited_during_the_walk_does_not_carry_the_watermark_past_the_ceiling() {
        let mut api = FakeApi {
            issues: vec![
                issue("PAY-1", "2026-08-22T11:00:00.000+0000", 0, 0),
                issue("PAY-2", "2026-08-22T11:10:00.000+0000", 0, 0),
                issue("PAY-3", "2026-08-22T11:20:00.000+0000", 0, 0),
            ],
            edited_mid_walk: vec![("PAY-3", "2026-08-22T11:44:30.000+0000")],
            ..FakeApi::default()
        };
        let config = cfg(serde_json::json!({ "page_size": 2 }));
        let (keys, cursor) = keys_of(&api, &config, None).await;
        assert_eq!(keys, vec!["PAY-1", "PAY-2", "PAY-3"]);
        assert_eq!(
            crate::cursor::JiraCursor::parse(&cursor)
                .unwrap()
                .updated_to,
            crate::time::parse_jira_time("2026-08-22T11:20:00.000+0000"),
            "the watermark is held at the ceiling the run witnessed at its start"
        );

        // The world after that run: both edits landed.
        api.edited_mid_walk.clear();
        api.edit("PAY-3", "2026-08-22T11:44:30.000+0000");
        api.edit("PAY-1", "2026-08-22T11:30:00.000+0000");
        let (keys, _) = keys_of(&api, &config, Some(cursor)).await;
        assert_eq!(
            keys,
            vec!["PAY-1"],
            "the edit behind the walk is delivered; the one it saw is recognised"
        );
    }

    // ---- #3227: a ticket dated in the future ----

    fn updated_to(cursor: &str) -> Option<DateTime<Utc>> {
        crate::cursor::JiraCursor::parse(cursor).unwrap().updated_to
    }

    /// The newest of [`five_issues`].
    fn newest_real() -> Option<DateTime<Utc>> {
        crate::time::parse_jira_time("2026-08-22T11:48:00.000+0000")
    }

    /// [`five_issues`] and one ticket dated in 2099, synced in full.
    async fn synced_with_one_ahead() -> (FakeApi, String) {
        let mut api = FakeApi {
            issues: five_issues(),
            ..FakeApi::default()
        };
        api.issues
            .push(issue("PAY-300", "2099-01-01T00:00:00.000+0000", 0, 0));
        let (handed, cursor) = keys_of(&api, &cfg(json!({})), None).await;
        assert_eq!(handed.len(), 6, "the ticket dated ahead arrives too");
        (api, cursor)
    }

    /// The position `cursor` with the watermark an earlier build took off a
    /// ticket dated in 2099.
    fn taken_to_2099(cursor: &str) -> String {
        let mut position: serde_json::Value = serde_json::from_str(cursor).unwrap();
        position["updated_to"] = json!("2099-01-01T00:00:00Z");
        position["seen"] = json!([]);
        position.to_string()
    }

    /// The fault: the watermark went to 2099, and no later edit was asked for.
    #[tokio::test]
    async fn a_ticket_dated_ahead_does_not_silence_the_source() {
        let (mut api, cursor) = synced_with_one_ahead().await;
        api.edit("PAY-236", "2026-08-23T13:00:00.000+0000");
        let (handed, whole, _) = run_at(&api, &cfg(json!({})), 1, &cursor).await;
        assert_eq!(handed, ["PAY-236"]);
        assert!(!whole);
    }

    /// Not the clock. A ticket the index lists late is newer than any the run
    /// saw and older than its start, and a watermark at the clock hides it.
    #[tokio::test]
    async fn the_ceiling_under_an_item_dated_ahead_is_the_newest_before_the_present() {
        let (mut api, cursor) = synced_with_one_ahead().await;
        assert_eq!(updated_to(&cursor), newest_real());
        assert_eq!(api.count("ceiling before"), 1);
        api.issues
            .push(issue("OPS-90", "2026-08-23T09:00:00.000+0000", 0, 0));
        let (handed, ..) = run_at(&api, &cfg(json!({})), 1, &cursor).await;
        assert_eq!(handed, ["OPS-90"]);

        let (api, _) = synced().await;
        assert_eq!(api.count("ceiling before"), 0, "nothing is dated ahead");
    }

    /// No ticket witnesses a time, so the clock is all there is.
    #[tokio::test]
    async fn a_scope_with_nothing_before_the_present_ends_at_the_present() {
        let mut api = FakeApi {
            issues: vec![issue("PAY-300", "2099-01-01T00:00:00.000+0000", 0, 0)],
            ..FakeApi::default()
        };
        let (_, cursor) = keys_of(&api, &cfg(json!({})), None).await;
        assert_eq!(updated_to(&cursor), api.server_now);

        // The first ticket filed since.
        let filed = "2026-08-23T14:30:00.000+0000";
        api.server_now = Some("2026-08-23T15:00:00Z".parse().expect("a time"));
        api.issues.push(issue("PAY-301", filed, 0, 0));
        let (handed, _, after) = run_at(&api, &cfg(json!({})), 3, &cursor).await;
        assert_eq!(handed, ["PAY-301"]);
        assert_eq!(updated_to(&after), crate::time::parse_jira_time(filed));
    }

    #[tokio::test]
    async fn one_edit_beside_an_item_dated_ahead_then_an_idle_poll_settles() {
        let (mut api, cursor) = synced_with_one_ahead().await;
        api.edit("PAY-236", "2026-08-23T13:00:00.000+0000");
        let (.., after) = run_at(&api, &cfg(json!({})), 1, &cursor).await;
        for hours in [2, 3] {
            let (idle, whole, again) = run_at(&api, &cfg(json!({})), hours, &after).await;
            assert!(idle.is_empty() && !whole, "{idle:?}");
            assert_eq!(again, after);
        }
    }

    #[tokio::test]
    async fn an_item_dated_ahead_is_handed_again_when_it_changes() {
        let (mut api, cursor) = synced_with_one_ahead().await;
        api.reassign("PAY-300", "ravi.menon");
        let (handed, _, after) = run_at(&api, &cfg(json!({})), 1, &cursor).await;
        assert_eq!(handed, ["PAY-300"], "still dated ahead");
        assert_eq!(updated_to(&after), newest_real());

        api.edit("PAY-300", "2026-08-23T13:30:00.000+0000");
        let (handed, _, after) = run_at(&api, &cfg(json!({})), 2, &after).await;
        assert_eq!(handed, ["PAY-300"], "its date is corrected");
        let (idle, _, again) = run_at(&api, &cfg(json!({})), 3, &after).await;
        assert!(idle.is_empty(), "{idle:?}");
        assert_eq!(again, after);
    }

    /// A position an earlier build left in 2099. The ticket that took it there
    /// is gone, and everything that changed since is unread.
    #[tokio::test]
    async fn a_position_past_the_present_walks_whole_once() {
        let (api, cursor) = synced().await;
        let all = cfg(json!({}));
        let (handed, whole, after) = run_at(&api, &all, 0, &taken_to_2099(&cursor)).await;
        assert_eq!(handed.len(), 5, "{handed:?}");
        assert!(whole);
        assert_eq!(updated_to(&after), newest_real());
        let (idle, whole, again) = run_at(&api, &all, 1, &after).await;
        assert!(idle.is_empty() && !whole, "{idle:?}");
        assert_eq!(again, after);
    }

    /// Nothing was read, so the position stays, and the walk is made again.
    #[tokio::test]
    async fn a_walk_from_a_position_past_the_present_that_met_no_ticket_is_made_again() {
        let (mut api, cursor) = synced().await;
        let all = cfg(json!({}));
        for key in ["OPS-77", "PAY-219", "PAY-228", "PAY-231", "PAY-236"] {
            api.indexed_as.insert(key, None);
        }
        let ahead = taken_to_2099(&cursor);
        let (idle, whole, same) = run_at(&api, &all, 0, &ahead).await;
        assert!(idle.is_empty() && !whole, "{idle:?}");
        assert_eq!(same, ahead);
        api.indexed_as.clear();
        let (handed, whole, _) = run_at(&api, &all, 1, &same).await;
        assert_eq!(handed.len(), 5, "{handed:?}");
        assert!(whole);
    }

    // ---- a position a few hours ahead, within the day of a walk for it ----

    /// No boards and no filters, whose hourly read moves the position too.
    fn tickets_alone() -> crate::JiraConfig {
        cfg(json!({ "boards": "none", "favourite_filters": false }))
    }

    /// One run `hours` after noon, by both clocks.
    async fn run_by_the_clock(
        api: &mut FakeApi,
        hours: i64,
        cursor: &str,
    ) -> (Vec<String>, bool, String) {
        api.server_now = Some(noon() + chrono::Duration::hours(hours));
        run_at(api, &tickets_alone(), hours, cursor).await
    }

    fn ahead_owed(cursor: &str) -> bool {
        crate::cursor::JiraCursor::parse(cursor).unwrap().ahead_owed
    }

    /// `cursor` with its watermark `hours` after noon, as a fast server clock that
    /// was set back leaves it.
    fn standing_at(cursor: &str, hours: i64) -> String {
        let mut position: serde_json::Value = serde_json::from_str(cursor).unwrap();
        position["updated_to"] = json!(noon() + chrono::Duration::hours(hours));
        position["seen"] = json!([]);
        position.to_string()
    }

    /// A walk for a position past the present was made at noon, and the position
    /// stands at four o'clock again.
    async fn ahead_again() -> (FakeApi, String) {
        let (mut api, cursor) = synced().await;
        let (_, whole, walked) = run_by_the_clock(&mut api, 0, &taken_to_2099(&cursor)).await;
        assert!(whole);
        api.asked_by_key();
        (api, standing_at(&walked, 4))
    }

    /// PAY-236 is edited at half past one. The clock passes four o'clock before
    /// the day is over, and then nothing but the debt tells of it.
    #[tokio::test]
    async fn a_position_left_alone_within_the_day_owes_the_walk_when_the_day_ends() {
        let (mut api, ahead) = ahead_again().await;
        let (idle, whole, left) = run_by_the_clock(&mut api, 1, &ahead).await;
        assert!(idle.is_empty() && !whole, "{idle:?}");
        assert!(ahead_owed(&left));
        api.edit("PAY-236", "2026-08-23T13:30:00.000+0000");
        let (idle, whole, same) = run_by_the_clock(&mut api, 5, &left).await;
        assert!(idle.is_empty() && !whole, "{idle:?}");
        assert_eq!(same, left);
        let (handed, whole, after) = run_by_the_clock(&mut api, 24, &left).await;
        assert!(handed.contains(&"PAY-236".to_owned()), "{handed:?}");
        assert!(whole && !ahead_owed(&after), "{after}");
    }

    #[tokio::test]
    async fn a_second_run_that_leaves_the_position_alone_returns_its_cursor() {
        let (mut api, ahead) = ahead_again().await;
        let (.., left) = run_by_the_clock(&mut api, 1, &ahead).await;
        assert_ne!(left, ahead, "the debt is stored");
        let (idle, whole, same) = run_by_the_clock(&mut api, 2, &left).await;
        assert!(idle.is_empty() && !whole, "{idle:?}");
        assert_eq!(same, left);
    }

    /// It would stop being ahead before the day is over, and walks no sooner for
    /// that: a clock that goes back and forth stands like this on every other run.
    #[tokio::test]
    async fn a_position_a_little_past_the_present_within_the_day_is_not_walked() {
        let (mut api, ahead) = ahead_again().await;
        let (idle, whole, left) = run_by_the_clock(&mut api, 1, &standing_at(&ahead, 3)).await;
        assert!(idle.is_empty() && !whole, "{idle:?}");
        assert_eq!(updated_to(&left), Some(noon() + chrono::Duration::hours(3)));
    }

    #[tokio::test]
    async fn a_run_that_hands_a_record_keeps_the_walk_owed() {
        let (mut api, ahead) = ahead_again().await;
        let (.., left) = run_by_the_clock(&mut api, 1, &ahead).await;
        api.edit("PAY-231", "2026-08-23T16:30:00.000+0000");
        let (handed, _, after) = run_by_the_clock(&mut api, 2, &left).await;
        assert_eq!(handed, ["PAY-231"]);
        assert!(ahead_owed(&after));
        let (_, whole, _) = run_by_the_clock(&mut api, 24, &after).await;
        assert!(whole);
    }

    #[tokio::test]
    async fn the_owed_walk_is_made_once() {
        let (mut api, ahead) = ahead_again().await;
        let (.., left) = run_by_the_clock(&mut api, 1, &ahead).await;
        let (.., after) = run_by_the_clock(&mut api, 24, &left).await;
        let (idle, whole, same) = run_by_the_clock(&mut api, 48, &after).await;
        assert!(idle.is_empty() && !whole, "{idle:?}");
        // At 48h the 24h periodic checks refreshed their timestamps; an hour
        // later the cursor is byte-identical.
        let (idle, whole, settled) = run_by_the_clock(&mut api, 49, &same).await;
        assert!(idle.is_empty() && !whole, "{idle:?}");
        assert_eq!(settled, same);
    }

    #[tokio::test]
    async fn the_owed_walk_starts_a_new_day() {
        let (mut api, ahead) = ahead_again().await;
        let (.., left) = run_by_the_clock(&mut api, 1, &ahead).await;
        let (.., after) = run_by_the_clock(&mut api, 24, &left).await;
        let again = standing_at(&after, 28);
        let (idle, whole, left) = run_by_the_clock(&mut api, 25, &again).await;
        assert!(idle.is_empty() && !whole, "{idle:?}");
        assert!(ahead_owed(&left));
    }

    #[tokio::test]
    async fn the_owed_walk_is_compared_with_its_names() {
        let (mut api, ahead) = ahead_again().await;
        let (.., left) = run_by_the_clock(&mut api, 1, &ahead).await;
        api.indexed_as.insert("PAY-228", None);
        let (_, whole, after) = run_by_the_clock(&mut api, 24, &left).await;
        assert!(!whole, "the walk missed a live ticket");
        assert_eq!(api.asked_by_key(), ["issue:PAY-228"]);
        assert_eq!(names(&after), every_name());
    }

    #[tokio::test]
    async fn an_owed_walk_that_met_no_ticket_is_still_owed() {
        let (mut api, ahead) = ahead_again().await;
        let (.., left) = run_by_the_clock(&mut api, 1, &ahead).await;
        for key in ["OPS-77", "PAY-219", "PAY-228", "PAY-231", "PAY-236"] {
            api.indexed_as.insert(key, None);
        }
        let (idle, whole, same) = run_by_the_clock(&mut api, 24, &left).await;
        assert!(idle.is_empty() && !whole, "{idle:?}");
        assert_eq!(same, left);
        api.indexed_as.clear();
        let (handed, whole, _) = run_by_the_clock(&mut api, 25, &same).await;
        assert_eq!(handed.len(), 5, "{handed:?}");
        assert!(whole);
    }

    /// The hourly read of the boards stores a position, though the index was empty.
    #[tokio::test]
    async fn a_walk_that_met_no_ticket_starts_no_day() {
        let (mut api, cursor) = synced().await;
        for key in ["OPS-77", "PAY-219", "PAY-228", "PAY-231", "PAY-236"] {
            api.indexed_as.insert(key, None);
        }
        let past = taken_to_2099(&cursor);
        let all = cfg(json!({}));
        // An hour after the first sync read them, by Jira's clock.
        api.server_now = Some("2026-08-23T15:30:00Z".parse().expect("a time"));
        let (_, whole, after) = run_at(&api, &all, 2, &past).await;
        assert!(!whole);
        assert_ne!(after, past, "the boards were read");
        let position = crate::cursor::JiraCursor::parse(&after).unwrap();
        assert_eq!(position.ahead_walked_at, None);
        api.indexed_as.clear();
        let (_, whole, _) = run_at(&api, &all, 3, &after).await;
        assert!(whole);
    }

    // ---- a position past the present that names no ticket ----

    /// `cursor` as a build from before #3186 left it once a ticket dated in 2099
    /// came by.
    fn nameless_in_2099(cursor: &str) -> String {
        let mut position: serde_json::Value = serde_json::from_str(&taken_to_2099(cursor)).unwrap();
        assert!(
            position
                .as_object_mut()
                .unwrap()
                .remove("tickets")
                .is_some()
        );
        position.to_string()
    }

    /// Every update starts this walk by itself, for a source nobody has touched. The
    /// index lacks PAY-228 at that moment, and Jira still has it.
    #[tokio::test]
    async fn a_walk_from_a_position_past_the_present_without_names_retires_nothing() {
        let (mut api, cursor) = synced().await;
        api.indexed_as.insert("PAY-228", None);
        let past = nameless_in_2099(&cursor);
        let (handed, whole, after) = run_by_the_clock(&mut api, 0, &past).await;
        assert_eq!(handed.len(), 4, "{handed:?}");
        assert!(!whole, "a live ticket would leave");
        assert!(api.asked_by_key().is_empty());
        assert_eq!(
            names(&after),
            json!({ "OPS": [[77, 77]], "PAY": [[219, 219], [231, 231], [236, 236]] })
        );
        assert!(ahead_owed(&after), "{after}");
        assert_eq!(unswept_since(&after), None);
        let (idle, whole, same) = run_by_the_clock(&mut api, 1, &after).await;
        assert!(idle.is_empty() && !whole, "{idle:?}");
        assert_eq!(same, after);

        api.indexed_as.clear();
        let (handed, whole, after) = run_by_the_clock(&mut api, 24, &after).await;
        assert!(handed.contains(&"PAY-228".to_owned()), "{handed:?}");
        assert!(whole && !ahead_owed(&after), "{after}");
    }

    #[tokio::test]
    async fn the_walk_a_day_after_one_without_names_is_compared_with_them() {
        let (mut api, cursor) = synced().await;
        let (_, whole, after) = run_by_the_clock(&mut api, 0, &nameless_in_2099(&cursor)).await;
        assert!(!whole);
        assert_eq!(names(&after), every_name());
        api.asked_by_key();
        api.indexed_as.insert("PAY-231", None);
        let (_, whole, after) = run_by_the_clock(&mut api, 24, &after).await;
        assert!(!whole, "the walk missed a live ticket");
        assert_eq!(api.asked_by_key(), ["issue:PAY-231"]);
        assert!(unswept_since(&after).is_some(), "{after}");
    }

    /// The boards are read, so a position is stored, and it is past the present no
    /// more. The next walk has no names either.
    #[tokio::test]
    async fn a_walk_without_names_that_met_no_ticket_stays_owed() {
        let (mut api, cursor) = synced().await;
        for key in ["OPS-77", "PAY-219", "PAY-228", "PAY-231", "PAY-236"] {
            api.indexed_as.insert(key, None);
        }
        let past = nameless_in_2099(&cursor);
        let all = cfg(json!({}));
        api.server_now = Some("2026-08-23T15:30:00Z".parse().expect("a time"));
        let (_, whole, after) = run_at(&api, &all, 2, &past).await;
        assert!(!whole);
        assert_ne!(after, past, "the boards were read");
        assert!(ahead_owed(&after), "{after}");

        api.indexed_as.retain(|key, _| *key == "PAY-228");
        let (handed, whole, after) = run_at(&api, &all, 3, &after).await;
        assert_eq!(handed.len(), 4, "{handed:?}");
        assert!(!whole, "a live ticket would leave");
        assert!(ahead_owed(&after), "{after}");
    }

    /// The index is empty when the reader presses it. The next run meets a part of
    /// the tickets, and has no name to ask Jira about.
    #[tokio::test]
    async fn a_backfill_that_met_no_ticket_keeps_the_walk_owed() {
        let (mut api, cursor) = synced().await;
        for key in ["OPS-77", "PAY-219", "PAY-228", "PAY-231", "PAY-236"] {
            api.indexed_as.insert(key, None);
        }
        let past = nameless_in_2099(&cursor);
        let (handed, position) = backfill(&api, &tickets_alone(), &past).await;
        assert!(handed.is_empty(), "{handed:?}");
        assert!(ahead_owed(&position), "{position}");
        assert!(names(&position).is_null(), "{position}");

        api.indexed_as.retain(|key, _| *key == "PAY-228");
        let (handed, whole, after) = run_by_the_clock(&mut api, 1, &position).await;
        assert_eq!(handed.len(), 4, "{handed:?}");
        assert!(!whole, "a live ticket would leave");
        assert!(ahead_owed(&after), "{after}");
    }

    /// The index is empty, and a first press or an ordinary run that read the boards
    /// leaves a position that names nothing. The next press meets all but PAY-228. Were
    /// the walk after it made at once, it would be compared with those four names.
    #[tokio::test]
    async fn a_backfill_over_a_position_that_names_nothing_is_the_first_walk() {
        for after_an_ordinary_run in [false, true] {
            let (mut api, cursor) = synced().await;
            for key in ["OPS-77", "PAY-219", "PAY-228", "PAY-231", "PAY-236"] {
                api.indexed_as.insert(key, None);
            }
            let past = nameless_in_2099(&cursor);
            let marked = if after_an_ordinary_run {
                api.server_now = Some("2026-08-23T15:30:00Z".parse().expect("a time"));
                run_at(&api, &cfg(json!({})), 2, &past).await.2
            } else {
                backfill(&api, &tickets_alone(), &past).await.1
            };
            assert!(ahead_owed(&marked), "{marked}");

            api.indexed_as.retain(|key, _| *key == "PAY-228");
            let (handed, after) = backfill(&api, &tickets_alone(), &marked).await;
            assert_eq!(handed.len(), 4, "{handed:?}");
            let position = crate::cursor::JiraCursor::parse(&after).unwrap();
            assert!(position.scope.is_some() && position.ahead_owed, "{after}");
            assert_eq!(position.ahead_walked_at, Some(noon()));
            assert!(!position.tickets.contains("PAY-228") && position.tickets.contains("PAY-231"));
            let (idle, whole, _) = run_by_the_clock(&mut api, 1, &after).await;
            assert!(
                idle.is_empty() && !whole,
                "{after_an_ordinary_run}: {idle:?}"
            );

            api.indexed_as.clear();
            let (handed, whole, after) = run_by_the_clock(&mut api, 24, &after).await;
            assert!(handed.contains(&"PAY-228".to_owned()), "{handed:?}");
            assert!(whole && !ahead_owed(&after), "{after}");
        }
    }

    /// The index is emptied for a rebuild, within the day of the first walk. Without
    /// its watermark the position would have the second walk made at once.
    #[tokio::test]
    async fn a_backfill_that_met_no_ticket_brings_no_walk_forward() {
        let (mut api, cursor) = synced().await;
        api.indexed_as.insert("PAY-228", None);
        let (.., walked) = run_by_the_clock(&mut api, 0, &nameless_in_2099(&cursor)).await;
        for key in ["OPS-77", "PAY-219", "PAY-231", "PAY-236"] {
            api.indexed_as.insert(key, None);
        }
        let (handed, position) = backfill(&api, &tickets_alone(), &walked).await;
        assert!(handed.is_empty(), "{handed:?}");
        assert!(updated_to(&position).is_some(), "{position}");
        assert_eq!(updated_to(&position), updated_to(&walked));
        assert_eq!(names(&position), names(&walked));
        assert!(ahead_owed(&position), "{position}");

        api.indexed_as.retain(|key, _| *key == "PAY-228");
        let (idle, whole, _) = run_by_the_clock(&mut api, 2, &position).await;
        assert!(idle.is_empty() && !whole, "{idle:?}");
    }

    /// The clock may pass the position before the next run looks, and then nothing but
    /// the debt tells of it.
    #[tokio::test]
    async fn a_backfill_that_met_no_ticket_stores_that_a_walk_is_owed() {
        let (mut api, cursor) = synced().await;
        for key in ["OPS-77", "PAY-219", "PAY-228", "PAY-231", "PAY-236"] {
            api.indexed_as.insert(key, None);
        }
        let past = taken_to_2099(&cursor);
        let (_, position) = backfill(&api, &tickets_alone(), &past).await;
        assert!(ahead_owed(&position), "{position}");
        assert_eq!(names(&position), every_name());
    }

    /// The reader asked for this walk, and its sweep is what they asked for.
    #[tokio::test]
    async fn a_changed_scope_from_a_position_past_the_present_is_swept_at_once() {
        let (api, cursor) = synced().await;
        let (_, whole, after) = run_at(&api, &pay(), 0, &nameless_in_2099(&cursor)).await;
        assert!(whole && !ahead_owed(&after), "{after}");
    }

    /// It names every ticket it meets, and reads everything.
    #[tokio::test]
    async fn a_backfill_pays_the_walk_owed_after_one_without_names() {
        let (mut api, cursor) = synced().await;
        let (.., after) = run_by_the_clock(&mut api, 0, &nameless_in_2099(&cursor)).await;
        assert!(ahead_owed(&after), "{after}");
        let (_, position) = backfill(&api, &tickets_alone(), &after).await;
        assert!(!ahead_owed(&position), "{position}");
        let (idle, whole, _) = run_by_the_clock(&mut api, 24, &position).await;
        assert!(idle.is_empty() && !whole, "{idle:?}");
    }

    /// It hands every ticket it meets.
    #[tokio::test]
    async fn a_backfill_pays_the_walk_a_position_owed() {
        let (mut api, ahead) = ahead_again().await;
        let (.., left) = run_by_the_clock(&mut api, 1, &ahead).await;
        let (_, position) = backfill(&api, &tickets_alone(), &left).await;
        assert!(!ahead_owed(&position), "{position}");
        let (idle, whole, _) = run_by_the_clock(&mut api, 24, &position).await;
        assert!(idle.is_empty() && !whole, "{idle:?}");
    }

    /// The runs between hand a ticket, and the day is not forgotten for it.
    #[tokio::test]
    async fn a_run_that_hands_a_ticket_keeps_the_day_of_the_walk() {
        let (mut api, cursor) = synced().await;
        let all = cfg(json!({}));
        let (.., after) = run_at(&api, &all, 0, &taken_to_2099(&cursor)).await;
        api.edit("PAY-236", "2026-08-23T13:00:00.000+0000");
        let (.., after) = run_at(&api, &all, 1, &after).await;
        let again = taken_to_2099(&after);
        let (idle, whole, _) = run_at(&api, &all, 2, &again).await;
        assert!(idle.is_empty() && !whole, "{idle:?}");
    }

    #[tokio::test]
    async fn the_walk_from_a_position_past_the_present_is_compared_with_its_names() {
        let (mut api, cursor) = synced().await;
        api.indexed_as.insert("PAY-228", None);
        let all = cfg(json!({}));
        let (_, whole, after) = run_at(&api, &all, 0, &taken_to_2099(&cursor)).await;
        assert!(!whole, "the walk missed a live ticket");
        assert_eq!(api.asked_by_key(), ["issue:PAY-228"]);
        assert_eq!(names(&after), every_name());
        assert_eq!(unswept_since(&after), Some(noon()));
        assert_eq!(updated_to(&after), newest_real());
    }

    #[tokio::test]
    async fn without_a_server_time_the_present_is_this_machines_clock() {
        let mut api = FakeApi {
            issues: five_issues(),
            server_now: None,
            ..FakeApi::default()
        };
        api.issues
            .push(issue("PAY-300", "2099-01-01T00:00:00.000+0000", 0, 0));
        let (_, cursor) = keys_of(&api, &cfg(json!({})), None).await;
        assert_eq!(updated_to(&cursor), newest_real());
    }

    /// The reader's way out: before, the walk landed on that date again.
    #[tokio::test]
    async fn a_backfill_over_an_item_dated_ahead_ends_before_the_present() {
        let (api, cursor) = synced_with_one_ahead().await;
        let (handed, position) = backfill(&api, &cfg(json!({})), &taken_to_2099(&cursor)).await;
        assert_eq!(handed.len(), 6, "{handed:?}");
        assert_eq!(updated_to(&position), newest_real());
    }

    /// What upstream does to the listing between two of the walk's pages.
    type Upstream = Box<dyn FnOnce(&mut Vec<serde_json::Value>) + Send>;

    /// A server whose listing **changes under the walk** (#1623). It sorts by
    /// the keys the JQL's `ORDER BY` names, as Jira does, and once it has
    /// served the walk `n` pages it applies `between[n]` before answering the
    /// next, so an edit or a deletion lands between two requests the way a
    /// colleague's does. Every call that is not `/search` goes to a plain
    /// [`FakeApi`].
    ///
    /// `issues` is kept in **index order**: rows the sort keys leave tied come
    /// back in it, and an edit moves the edited issue to its end. That is what
    /// the seeded Jira does (#1720, measured on 10.3.24): an edit reindexes the
    /// issue, a delete plus an add, and a group tied on `created` comes back in
    /// document order.
    struct LiveIndex {
        issues: Mutex<Vec<serde_json::Value>>,
        between: Mutex<HashMap<u32, Upstream>>,
        served: Mutex<u32>,
        /// The most rows one answer holds, whatever `maxResults` asked:
        /// Jira's own `jira.search.views.default.max`.
        clamp: u32,
        rest: FakeApi,
    }

    impl LiveIndex {
        fn new(
            issues: Vec<serde_json::Value>,
            between: impl IntoIterator<Item = (u32, Upstream)>,
        ) -> Self {
            Self {
                issues: Mutex::new(issues),
                between: Mutex::new(between.into_iter().collect()),
                served: Mutex::new(0),
                clamp: u32::MAX,
                rest: FakeApi::default(),
            }
        }

        /// This server, answering at most `clamp` rows a page.
        fn clamped(self, clamp: u32) -> Self {
            Self { clamp, ..self }
        }
    }

    fn stamp(issue: &serde_json::Value, field: &str) -> Option<chrono::DateTime<chrono::Utc>> {
        issue["fields"][field]
            .as_str()
            .and_then(crate::time::parse_jira_time)
    }

    /// Jira's numeric issue id, which `ORDER BY id` sorts on.
    fn id_of(issue: &serde_json::Value) -> u64 {
        issue["id"]
            .as_str()
            .and_then(|id| id.parse().ok())
            .expect("a filed issue has a numeric id")
    }

    /// [`issue`] with the `created` stamp an ordering over it reads, and an id
    /// that follows the key's number, as Jira's do for issues filed in turn.
    fn filed(key: &str, created: &str, updated: &str) -> serde_json::Value {
        let mut raw = issue(key, updated, 0, 0);
        raw["fields"]["created"] = serde_json::json!(created);
        let number: u64 = key
            .rsplit('-')
            .next()
            .and_then(|n| n.parse().ok())
            .expect("a key ends in its number");
        raw["id"] = serde_json::json!((10_000 + number).to_string());
        raw
    }

    /// PAY-1 to PAY-5, created a day apart and last updated ten minutes
    /// apart, in the same order: before anything changes, both orderings
    /// agree.
    fn five_filed() -> Vec<serde_json::Value> {
        (1..=5)
            .map(|n| {
                filed(
                    &format!("PAY-{n}"),
                    &format!("2026-08-0{n}T09:00:00.000+0000"),
                    &format!("2026-08-22T11:{}0:00.000+0000", n - 1),
                )
            })
            .collect()
    }

    /// An edit upstream: `key`'s `updated` moves to `updated`, and the issue,
    /// reindexed, moves to the end of the index order.
    fn edit_to(key: &'static str, updated: &'static str) -> Upstream {
        Box::new(move |issues| {
            let at = issues
                .iter()
                .position(|i| i["key"] == key)
                .unwrap_or_else(|| panic!("no {key} to edit"));
            let mut hit = issues.remove(at);
            hit["fields"]["updated"] = serde_json::json!(updated);
            issues.push(hit);
        })
    }

    /// A deletion upstream.
    fn delete(keys: &'static [&'static str]) -> Upstream {
        Box::new(move |issues| issues.retain(|i| !keys.iter().any(|k| i["key"] == *k)))
    }

    #[async_trait::async_trait]
    impl JiraApi for LiveIndex {
        async fn server_info(&self) -> Result<ServerInfo, SourceError> {
            self.rest.server_info().await
        }
        async fn myself(&self) -> Result<Myself, SourceError> {
            self.rest.myself().await
        }
        async fn fields(&self) -> Result<Vec<crate::model::FieldMeta>, SourceError> {
            self.rest.fields().await
        }
        async fn search(
            &self,
            jql: &str,
            start_at: u32,
            max_results: u32,
            _fields: &str,
        ) -> Result<SearchPage, SourceError> {
            let page = {
                let mut issues = self.issues.lock().unwrap();
                if jql.ends_with("ORDER BY updated DESC") {
                    let newest = issues.iter().max_by_key(|i| stamp(i, "updated")).cloned();
                    serde_json::json!({
                        "startAt": 0, "maxResults": max_results, "total": issues.len(),
                        "issues": newest.into_iter().collect::<Vec<_>>()
                    })
                } else {
                    let mut served = self.served.lock().unwrap();
                    if let Some(change) = self.between.lock().unwrap().remove(&served) {
                        change(&mut issues);
                    }
                    *served += 1;
                    let keys: Vec<&str> = jql
                        .rsplit_once("ORDER BY ")
                        .map_or("", |(_, order)| order)
                        .split(", ")
                        .map(|key| match key {
                            "created ASC" => "created",
                            "updated ASC" => "updated",
                            "id ASC" => "id",
                            _ => panic!("an order this server does not model: {jql}"),
                        })
                        .collect();
                    let since = since_of(jql, self.rest.offset_secs);
                    let mut matching: Vec<serde_json::Value> = issues
                        .iter()
                        .filter(|i| since.is_none_or(|s| stamp(i, "updated") >= Some(s)))
                        .cloned()
                        .collect();
                    // Stable, so what the keys leave tied stays in index order.
                    matching.sort_by(|a, b| {
                        keys.iter().fold(std::cmp::Ordering::Equal, |o, &key| {
                            o.then_with(|| match key {
                                "id" => id_of(a).cmp(&id_of(b)),
                                stamp_key => stamp(a, stamp_key).cmp(&stamp(b, stamp_key)),
                            })
                        })
                    });
                    let window: Vec<serde_json::Value> = matching
                        .iter()
                        .skip(start_at as usize)
                        .take(max_results.min(self.clamp) as usize)
                        .cloned()
                        .collect();
                    serde_json::json!({
                        "startAt": start_at, "maxResults": max_results.min(self.clamp),
                        "total": matching.len(), "issues": window
                    })
                }
            };
            Ok(serde_json::from_value(page).unwrap())
        }
        async fn comments(
            &self,
            key: &str,
            start_at: u32,
            max_results: u32,
        ) -> Result<CommentPage, SourceError> {
            self.rest.comments(key, start_at, max_results).await
        }
        async fn worklogs(&self, key: &str) -> Result<WorklogPage, SourceError> {
            self.rest.worklogs(key).await
        }
    }

    /// **An edit cannot move a row across a page boundary** (#1623, ADPT-1).
    /// Five issues, two to a page; between the first page and the second,
    /// PAY-1 -- on the page already read -- is edited. Over `updated` that
    /// edit moves PAY-1 to the end and shifts every row behind it up by one,
    /// so PAY-3, the first unread issue, lands on the page already read and no
    /// request returns it: `total` is unchanged, the walk ends `Ok`, and the
    /// engine's sweep tombstones a live ticket. Over `created` nothing moves.
    #[tokio::test]
    async fn an_issue_edited_behind_the_walk_does_not_shift_an_unread_one_past_it() {
        let api = LiveIndex::new(
            five_filed(),
            [(1, edit_to("PAY-1", "2026-08-22T11:50:00.000+0000"))],
        );
        let (keys, cursor) = keys_of(&api, &cfg(serde_json::json!({ "page_size": 2 })), None).await;
        assert_eq!(keys, vec!["PAY-1", "PAY-2", "PAY-3", "PAY-4", "PAY-5"]);
        assert_eq!(
            crate::cursor::JiraCursor::parse(&cursor)
                .unwrap()
                .updated_to,
            crate::time::parse_jira_time("2026-08-22T11:40:00.000+0000"),
            "held at the ceiling: PAY-1's edit came after the run started"
        );
    }

    /// **An edit cannot move a row out of a tie group either** (#1720). Five
    /// issues filed in one import share one `created` stamp, so `created`
    /// leaves the whole group to Jira's own tiebreak, the index order. Between
    /// the first page and the second PAY-1, on the page already read, is
    /// edited and reindexed to the end of the group; without a second sort key
    /// PAY-3 shifts onto the page already read and no request returns it, with
    /// `total` unchanged. `id` breaks the tie on a value nothing changes.
    #[tokio::test]
    async fn an_issue_edited_in_a_tie_group_does_not_shift_an_unread_one_past_it() {
        let imported = (1..=5)
            .map(|n| {
                filed(
                    &format!("PAY-{n}"),
                    "2026-08-01T09:00:00.000+0000",
                    &format!("2026-08-22T11:{}0:00.000+0000", n - 1),
                )
            })
            .collect();
        let api = LiveIndex::new(
            imported,
            [(1, edit_to("PAY-1", "2026-08-22T11:50:00.000+0000"))],
        );
        let (keys, _) = keys_of(&api, &cfg(serde_json::json!({ "page_size": 2 })), None).await;
        assert_eq!(keys, vec!["PAY-1", "PAY-2", "PAY-3", "PAY-4", "PAY-5"]);
    }

    /// **A deletion behind the walk hides nothing and fails nothing** (#1979,
    /// ruling A5 as amended). PAY-1 is deleted after the first page; offset 2
    /// of the four left starts at PAY-4, so plain offset paging steps over
    /// PAY-3, and A5's shrinking-total check failed the run for it. The walk
    /// asks from the last issue read, finds the page opens on PAY-3, which it
    /// has not read, and asks again from the start: every issue arrives once,
    /// and the run is `Ok`.
    #[tokio::test]
    async fn an_issue_deleted_behind_the_walk_hides_no_unread_one() {
        let api = LiveIndex::new(five_filed(), [(1, delete(&["PAY-1"]))]);
        let (keys, _) = keys_of(&api, &cfg(serde_json::json!({ "page_size": 2 })), None).await;
        assert_eq!(keys, vec!["PAY-1", "PAY-2", "PAY-3", "PAY-4", "PAY-5"]);
    }

    /// An issue entering the scope **behind** the walk -- reopened under a
    /// `resolution = Unresolved` filter, say -- shifts every row the other
    /// way, so the next page opens on issues already read. They are handed
    /// out once, and the walk goes on to the end.
    #[tokio::test]
    async fn an_issue_entering_behind_the_walk_repeats_no_issue() {
        let api = LiveIndex::new(
            five_filed(),
            [(
                1,
                Box::new(|issues: &mut Vec<serde_json::Value>| {
                    issues.push(filed(
                        "PAY-0",
                        "2026-07-31T09:00:00.000+0000",
                        "2026-08-22T11:45:00.000+0000",
                    ));
                }) as Upstream,
            )],
        );
        let (keys, _) = keys_of(&api, &cfg(serde_json::json!({ "page_size": 2 })), None).await;
        assert_eq!(keys, vec!["PAY-1", "PAY-2", "PAY-3", "PAY-4", "PAY-5"]);
    }

    /// **A page asked from far back can stop short of the walk** and still
    /// end nothing (merge review of #2006). Twelve issues, two a page, on a
    /// server that clamps every answer at three rows (Jira's
    /// `jira.search.views.default.max`). Eight are read when PAY-1 to PAY-4
    /// are deleted; the walk steps back to offset 0, and the three rows there
    /// (PAY-5 to PAY-7) are all read and end short of where it stood. That is
    /// the clamp, not the listing's end: the walk goes on from PAY-7, and
    /// PAY-9 to PAY-12 arrive.
    #[tokio::test]
    async fn a_step_back_answered_short_of_the_walk_ends_nothing() {
        let twelve = (1..=12)
            .map(|n| {
                filed(
                    &format!("PAY-{n}"),
                    &format!("2026-08-{n:02}T09:00:00.000+0000"),
                    &format!("2026-08-22T10:{n:02}:00.000+0000"),
                )
            })
            .collect();
        let api =
            LiveIndex::new(twelve, [(4, delete(&["PAY-1", "PAY-2", "PAY-3", "PAY-4"]))]).clamped(3);
        let (keys, _) = keys_of(&api, &cfg(serde_json::json!({ "page_size": 2 })), None).await;
        let want: Vec<String> = (1..=12).map(|n| format!("PAY-{n}")).collect();
        assert_eq!(keys, want);
    }

    /// Interfaces §4.1: "an unrecognised version means full sync".
    #[tokio::test]
    async fn an_unreadable_cursor_falls_back_to_a_full_sync() {
        let api = FakeApi {
            issues: five_issues(),
            ..FakeApi::default()
        };
        let mut sink = VecSink(Vec::new());
        run(
            &api,
            &cfg(serde_json::json!({})),
            Some("tidewater-v1".to_owned()),
            &mut sink,
        )
        .await
        .unwrap();
        assert_eq!(sink.0.len(), 5);
    }

    /// Battery clause 6: a sink error aborts the run rather than being
    /// swallowed, and it keeps its own variant.
    #[tokio::test]
    async fn a_sink_failure_aborts_the_run() {
        let api = FakeApi {
            issues: five_issues(),
            ..FakeApi::default()
        };
        let got = run(&api, &cfg(serde_json::json!({})), None, &mut FailingSink)
            .await
            .unwrap_err();
        assert!(matches!(got, SourceError::Sink(_)), "{got:?}");
    }

    /// Battery clause 4: the classification raised mid-sync is the one the user
    /// actually sees, because `test_connection` ran once when the source was
    /// added.
    #[tokio::test]
    async fn an_auth_failure_mid_sync_keeps_its_classification() {
        let api = FakeApi {
            unauthorized: true,
            issues: five_issues(),
            ..FakeApi::default()
        };
        let mut sink = VecSink(Vec::new());
        let got = run(&api, &cfg(serde_json::json!({})), None, &mut sink)
            .await
            .unwrap_err();
        assert!(matches!(got, SourceError::Unauthorized { .. }), "{got:?}");
    }

    /// #2704: a credential Jira serves anonymously, on an instance that lets
    /// anonymous users reach `/serverInfo` and search. Anonymous sees no
    /// issue, so a whole walk would hand the engine an empty corpus to
    /// reconcile against. The run fails as unauthorized and asks nothing but
    /// who it is, on a first sync and on an incremental one alike.
    #[tokio::test]
    async fn a_sync_answered_anonymously_fails_as_unauthorized_before_it_walks() {
        let configured = FakeApi {
            issues: five_issues(),
            ..FakeApi::default()
        };
        let config = cfg(serde_json::json!({ "username": "mara.lindqvist" }));
        let (_, cursor) = keys_of(&configured, &config, None).await;
        let anonymous = FakeApi {
            answered_as: None,
            ..FakeApi::default()
        };
        for previous in [None, Some(cursor)] {
            let mut sink = Walking::default();
            let got = run(&anonymous, &config, previous.clone(), &mut sink).await;
            assert!(
                matches!(got, Err(SourceError::Unauthorized { status: Some(401) })),
                "from {previous:?}: {got:?}"
            );
            assert!(sink.items.is_empty(), "{:?}", sink.items);
            assert!(
                sink.whole.is_empty(),
                "nothing walked whole: {:?}",
                sink.whole
            );
        }
        assert!(
            anonymous.calls().iter().all(|c| c == "myself"),
            "nothing is asked before the identity is: {:?}",
            anonymous.calls()
        );
    }

    /// #2704: a credential that is another account's -- a PAT pasted from the
    /// wrong profile, a username changed since -- reads what that account
    /// sees, which is not this source's corpus. The run fails as the
    /// anonymous one does. Jira's usernames are case-blind, so a configured
    /// name in other letters is still the account.
    #[tokio::test]
    async fn a_sync_answered_as_another_user_fails_as_unauthorized() {
        let config = cfg(serde_json::json!({ "username": "mara.lindqvist" }));
        let another = FakeApi {
            issues: five_issues(),
            answered_as: Some("pia.berg"),
            ..FakeApi::default()
        };
        let mut sink = Walking::default();
        let got = run(&another, &config, None, &mut sink).await;
        assert!(
            matches!(got, Err(SourceError::Unauthorized { status: Some(401) })),
            "{got:?}"
        );
        assert!(sink.items.is_empty() && sink.whole.is_empty());
        assert_eq!(another.calls(), ["myself"]);

        let same = FakeApi {
            issues: five_issues(),
            answered_as: Some("Mara.Lindqvist"),
            ..FakeApi::default()
        };
        let (keys, _) = keys_of(&same, &config, None).await;
        assert_eq!(keys.len(), 5, "the configured account, in other letters");
    }

    /// A source saved with no username (a bearer token needs none) has no
    /// account to compare: any signed-in answer is taken, the anonymous one
    /// still is not.
    #[tokio::test]
    async fn a_source_with_no_username_still_refuses_the_anonymous_answer() {
        let config = cfg(serde_json::json!({}));
        let signed_in = FakeApi {
            issues: five_issues(),
            answered_as: Some("pia.berg"),
            ..FakeApi::default()
        };
        let (keys, _) = keys_of(&signed_in, &config, None).await;
        assert_eq!(keys.len(), 5);
        let anonymous = FakeApi {
            answered_as: None,
            ..FakeApi::default()
        };
        let got = run(&anonymous, &config, None, &mut Walking::default()).await;
        assert!(
            matches!(got, Err(SourceError::Unauthorized { .. })),
            "{got:?}"
        );
    }

    /// Jira's golden records -- the two issues of a real `/search` page and
    /// an epic read whole -- fingerprint as they did before #1314 moved the
    /// algorithm from this crate into `knobas_source::fingerprint`. The
    /// literals are what this crate's own copy gave them, run on that copy. A
    /// value that moves here would re-deliver every issue in the overlap
    /// window once after the upgrade.
    #[test]
    fn golden_records_keep_their_fingerprints() {
        let page: serde_json::Value =
            serde_json::from_str(include_str!("../tests/golden/search-page.json")).unwrap();
        let issues = page["issues"].as_array().unwrap();
        assert_eq!(issues[0]["key"], "PAY-231");
        assert_eq!(
            knobas_source::fingerprint::of(&issues[0]),
            "bf376862bfa5eae0"
        );
        assert_eq!(issues[1]["key"], "PAY-240");
        assert_eq!(
            knobas_source::fingerprint::of(&issues[1]),
            "d7d2e69253c3cee3"
        );
        assert_eq!(knobas_source::fingerprint::of(&page), "4b19d7a7866cebd1");
        let epic: serde_json::Value =
            serde_json::from_str(include_str!("../tests/golden/issue-epic.json")).unwrap();
        assert_eq!(knobas_source::fingerprint::of(&epic), "58f840f0d1e66aea");
    }

    // ---- #3228: comments / worklogs completion resilience ----

    /// #3228: a 403, 500, or timeout reading a ticket's worklogs hands the
    /// search's record as-is, reports the ticket in `left_out`, and advances
    /// the sync cursor so the next idle run emits nothing.
    #[tokio::test]
    async fn a_degraded_worklog_completion_hands_search_record_and_reports_left_out() {
        for status in [403, 500, 0] {
            let mut api = truncated_worklogs(3);
            api.worklog_ms.clear();
            api.worklog_failures.insert("PAY-301", status);
            let config = cfg(serde_json::json!({}));
            let mut sink = RecordingSink::default();
            let cursor = run(&api, &config, None, &mut sink).await.unwrap();
            let keys: Vec<&str> = sink.items.iter().map(|i| i.entity.key.as_str()).collect();
            assert_eq!(keys, ["PAY-300", "PAY-301", "PAY-302"], "status {status}");
            let degraded = sink
                .items
                .iter()
                .find(|i| i.entity.key == "PAY-301")
                .unwrap();
            assert_eq!(
                degraded.payload["fields"]["worklog"]["worklogs"]
                    .as_array()
                    .unwrap()
                    .len(),
                20,
                "status {status}: keeps the 20 inline worklogs from /search"
            );
            let complete = sink
                .items
                .iter()
                .find(|i| i.entity.key == "PAY-302")
                .unwrap();
            assert_eq!(
                complete.payload["fields"]["worklog"]["worklogs"]
                    .as_array()
                    .unwrap()
                    .len(),
                25
            );
            assert_eq!(
                sink.left_out,
                ["comments or worklogs incomplete: PAY-301"],
                "status {status}"
            );
            assert_eq!(sink.whole, [crate::KIND_TICKET], "status {status}");

            // Cursor advanced: next idle run skips everything and emits nothing.
            let mut idle = RecordingSink::default();
            let next = run(&api, &config, Some(cursor.clone()), &mut idle)
                .await
                .unwrap();
            assert!(idle.items.is_empty(), "status {status}: {:?}", idle.items);
            assert_eq!(next, cursor, "status {status}");
        }
    }

    /// #3228: a 403, 500, or timeout reading a ticket's comments hands the
    /// search's record as-is, reports the ticket in `left_out`, and advances
    /// the sync cursor. A 401 still fails immediately.
    #[tokio::test]
    async fn comment_completion_degrades_on_non_401_and_fails_on_401() {
        for status in [403, 500, 0] {
            let mut api = FakeApi {
                issues: vec![
                    issue("PAY-1", "2026-08-22T10:00:00.000+0000", 1, 3),
                    issue("PAY-2", "2026-08-22T10:05:00.000+0000", 0, 0),
                ],
                ..FakeApi::default()
            };
            api.comment_failures.insert("PAY-1", status);
            let config = cfg(serde_json::json!({}));
            let mut sink = RecordingSink::default();
            let cursor = run(&api, &config, None, &mut sink).await.unwrap();
            let keys: Vec<&str> = sink.items.iter().map(|i| i.entity.key.as_str()).collect();
            assert_eq!(keys, ["PAY-1", "PAY-2"], "status {status}");
            let pay1 = &sink.items[0];
            assert_eq!(
                pay1.payload["fields"]["comment"]["comments"]
                    .as_array()
                    .unwrap()
                    .len(),
                1,
                "status {status}: keeps inline comment"
            );
            assert_eq!(
                sink.left_out,
                ["comments or worklogs incomplete: PAY-1"],
                "status {status}"
            );

            let mut idle = RecordingSink::default();
            let next = run(&api, &config, Some(cursor.clone()), &mut idle)
                .await
                .unwrap();
            assert!(idle.items.is_empty());
            assert_eq!(next, cursor);
        }

        let mut unauth = FakeApi {
            issues: vec![issue("PAY-1", "2026-08-22T10:00:00.000+0000", 1, 3)],
            ..FakeApi::default()
        };
        unauth.comment_failures.insert("PAY-1", 401);
        let err = run(
            &unauth,
            &cfg(serde_json::json!({})),
            None,
            &mut RecordingSink::default(),
        )
        .await
        .unwrap_err();
        assert!(
            matches!(err, SourceError::Unauthorized { status: Some(401) }),
            "{err:?}"
        );
    }

    /// #3228: a 404 on worklogs or comments leaves the ticket out and unmet,
    /// withholds `walked_whole` so sweep does not delete live items, and does
    /// not stall the sync cursor.
    #[tokio::test]
    async fn a_404_on_worklogs_or_comments_leaves_ticket_out_and_withholds_sweep() {
        // Worklog 404
        let mut api = truncated_worklogs(3);
        api.worklog_ms.clear();
        api.worklog_failures.insert("PAY-301", 404);
        let config = cfg(serde_json::json!({}));
        let mut sink = RecordingSink::default();
        let cursor = run(&api, &config, None, &mut sink).await.unwrap();
        let keys: Vec<&str> = sink.items.iter().map(|i| i.entity.key.as_str()).collect();
        assert_eq!(keys, ["PAY-300", "PAY-302"]);
        assert!(
            sink.whole.is_empty(),
            "404 leaves walk incomplete: {:?}",
            sink.whole
        );
        let parsed = JiraCursor::parse(&cursor).unwrap();
        assert!(parsed.tickets.contains("PAY-300"));
        assert!(!parsed.tickets.contains("PAY-301"));
        assert!(parsed.tickets.contains("PAY-302"));

        // Comment 404 as the sole ticket on an incremental run still advances
        // the cursor so the next run does not stall.
        let mut api = FakeApi {
            issues: vec![issue("PAY-1", "2026-08-22T10:00:00.000+0000", 0, 0)],
            ..FakeApi::default()
        };
        let mut first = RecordingSink::default();
        let c1 = run(&api, &config, None, &mut first).await.unwrap();
        assert_eq!(first.whole, [crate::KIND_TICKET]);

        api.issues
            .push(issue("PAY-2", "2026-08-22T10:05:00.000+0000", 1, 3));
        api.comment_failures.insert("PAY-2", 404);
        let mut second = RecordingSink::default();
        let c2 = run(&api, &config, Some(c1.clone()), &mut second)
            .await
            .unwrap();
        assert!(second.items.is_empty(), "404 ticket is left out");
        assert!(second.whole.is_empty());
        assert_ne!(c2, c1, "cursor advances past the 404 ticket");

        let mut third = RecordingSink::default();
        let c3 = run(&api, &config, Some(c2.clone()), &mut third)
            .await
            .unwrap();
        assert!(third.items.is_empty());
        assert_eq!(c3, c2, "next run sees PAY-2 in seen and stays idle");
    }

    // ---- #3229: search page bisection, thin retry, skip, ceiling probe ----

    /// #3229: a ticket that breaks full `/search` (500, timeout, body-cap/parse
    /// error) is isolated by halving the page size, read thinner without
    /// comments/worklogs, and delivered cleanly.
    #[tokio::test]
    async fn a_ticket_breaking_full_search_recovers_via_halving_and_thin_retry() {
        for code in [500, 0, 1] {
            let mut api = FakeApi {
                issues: five_issues(),
                ..FakeApi::default()
            };
            api.search_faults
                .insert("PAY-228", SearchFault::FullOnly(code));
            let config = cfg(serde_json::json!({ "page_size": 4 }));
            let mut sink = RecordingSink::default();
            run(&api, &config, None, &mut sink).await.unwrap();
            let keys: Vec<&str> = sink.items.iter().map(|i| i.entity.key.as_str()).collect();
            assert_eq!(
                keys,
                ["PAY-219", "OPS-77", "PAY-236", "PAY-228", "PAY-231"],
                "code {code}"
            );
            assert!(sink.left_out.is_empty(), "code {code}: {:?}", sink.left_out);
            assert_eq!(sink.whole, [crate::KIND_TICKET], "code {code}");
        }
    }

    /// #3229: a ticket that fails both full and thin `/search` is skipped,
    /// reported in `left_out`, withholds `walked_whole`, and the walk delivers
    /// every other ticket past it.
    #[tokio::test]
    async fn an_unrecoverable_ticket_is_skipped_reported_and_withholds_sweep() {
        let mut api = FakeApi {
            issues: five_issues(),
            ..FakeApi::default()
        };
        api.search_faults
            .insert("PAY-228", SearchFault::FullAndThin(500));
        let config = cfg(serde_json::json!({ "page_size": 4 }));
        let mut sink = RecordingSink::default();
        run(&api, &config, None, &mut sink).await.unwrap();
        let keys: Vec<&str> = sink.items.iter().map(|i| i.entity.key.as_str()).collect();
        assert_eq!(keys, ["PAY-219", "OPS-77", "PAY-236", "PAY-231"]);
        assert_eq!(sink.left_out, ["tickets skipped: PAY-228"]);
        assert!(
            sink.whole.is_empty(),
            "skipped ticket must withhold sweep: {:?}",
            sink.whole
        );
    }

    /// #3229: when the newest ticket breaks the ceiling probe itself, the
    /// probe falls back to the next ticket and the run still succeeds.
    #[tokio::test]
    async fn a_broken_newest_ticket_on_the_ceiling_probe_does_not_fail_the_run() {
        let mut api = FakeApi {
            issues: vec![
                issue("PAY-1", "2026-08-22T10:00:00.000+0000", 0, 0),
                issue("PAY-2", "2026-08-22T11:00:00.000+0000", 0, 0),
                issue("PAY-3", "2026-08-22T12:00:00.000+0000", 0, 0),
            ],
            ..FakeApi::default()
        };
        api.search_faults
            .insert("PAY-3", SearchFault::EverySearch(500));
        let config = cfg(serde_json::json!({ "page_size": 2 }));
        let mut sink = RecordingSink::default();
        let cursor = run(&api, &config, None, &mut sink).await.unwrap();
        let keys: Vec<&str> = sink.items.iter().map(|i| i.entity.key.as_str()).collect();
        assert_eq!(keys, ["PAY-1", "PAY-2"]);
        assert_eq!(sink.left_out, ["1 ticket skipped"]);
        assert!(sink.whole.is_empty());
        assert_eq!(
            updated_to(&cursor),
            crate::time::parse_jira_time("2026-08-22T11:00:00.000+0000")
        );
    }

    /// #3229: a 401 on a search page or ceiling probe still fails immediately.
    #[tokio::test]
    async fn a_401_on_search_is_never_swallowed_or_bisected() {
        let mut api = FakeApi {
            issues: five_issues(),
            ..FakeApi::default()
        };
        api.search_faults
            .insert("PAY-228", SearchFault::FullOnly(401));
        let err = run(
            &api,
            &cfg(serde_json::json!({ "page_size": 4 })),
            None,
            &mut RecordingSink::default(),
        )
        .await
        .unwrap_err();
        assert!(
            matches!(err, SourceError::Unauthorized { status: Some(401) }),
            "{err:?}"
        );
    }

    // ---- #3230: gone/archived/hidden project HTTP 400 fallback ----

    /// #3230: when `project in ("PAY", "OPS", "GONE")` fails with HTTP 400 on
    /// the ceiling probe, each project is probed individually, the accessible
    /// projects are walked, `GONE` is reported in `left_out`, and `walked_whole`
    /// is withheld so previously mirrored tickets of `GONE` are not dropped.
    #[tokio::test]
    async fn a_gone_project_falls_back_to_probing_each_project_and_withholds_sweep() {
        let mut api = FakeApi {
            issues: vec![
                issue("PAY-1", "2026-08-22T10:00:00.000+0000", 0, 0),
                issue("OPS-1", "2026-08-22T10:05:00.000+0000", 0, 0),
                issue("GONE-1", "2026-08-22T10:10:00.000+0000", 0, 0),
            ],
            ..FakeApi::default()
        };
        let config = cfg(serde_json::json!({ "projects": ["PAY", "OPS", "GONE"] }));
        // Initial healthy sync mirrors all three projects.
        let mut first = RecordingSink::default();
        let c1 = run(&api, &config, None, &mut first).await.unwrap();
        assert_eq!(first.items.len(), 3);
        assert_eq!(first.whole, [crate::KIND_TICKET]);

        // Now GONE is archived/deleted so any search naming it returns 400.
        api.bad_projects.push("GONE");
        api.edit("PAY-1", "2026-08-22T11:00:00.000+0000");

        // Incremental sync still delivers PAY-1's edit and reports GONE.
        let mut inc = RecordingSink::default();
        let c2 = run(&api, &config, Some(c1), &mut inc).await.unwrap();
        let inc_keys: Vec<&str> = inc.items.iter().map(|i| i.entity.key.as_str()).collect();
        assert_eq!(inc_keys, ["PAY-1"]);
        assert_eq!(inc.left_out, ["projects not synced (HTTP 400): GONE"]);
        assert!(inc.whole.is_empty());

        // Full walk under the same config (e.g. cursor without watermark) walks
        // PAY and OPS, withholds `walked_whole`, and keeps GONE-1 named.
        let rewound = JiraCursor::parse(&c2).unwrap().rewound().encode();
        let mut full = RecordingSink::default();
        let c3 = run(&api, &config, Some(rewound), &mut full).await.unwrap();
        let full_keys: Vec<&str> = full.items.iter().map(|i| i.entity.key.as_str()).collect();
        assert_eq!(full_keys, ["PAY-1", "OPS-1"]);
        assert_eq!(full.left_out, ["projects not synced (HTTP 400): GONE"]);
        assert!(
            full.whole.is_empty(),
            "inaccessible project must withhold sweep: {:?}",
            full.whole
        );
        let parsed = JiraCursor::parse(&c3).unwrap();
        assert_eq!(
            parsed.scope.as_deref(),
            Some(crate::jql::scope_key(&config).as_str()),
            "cursor keeps configured scope so next run stays incremental"
        );
        assert!(
            parsed.tickets.contains("GONE-1"),
            "previous GONE ticket names are preserved"
        );
    }

    /// #3230: a walk-time 400 on a multi-project query also falls back per
    /// project.
    #[tokio::test]
    async fn a_walk_time_400_on_multiple_projects_falls_back_per_project() {
        let mut api = FakeApi {
            issues: vec![
                issue("PAY-1", "2026-08-22T10:00:00.000+0000", 0, 0),
                issue("GONE-1", "2026-08-22T10:05:00.000+0000", 0, 0),
            ],
            ..FakeApi::default()
        };
        api.walk_only_bad_projects.push("GONE");
        let config = cfg(serde_json::json!({ "projects": ["PAY", "GONE"] }));
        let mut sink = RecordingSink::default();
        run(&api, &config, None, &mut sink).await.unwrap();
        let keys: Vec<&str> = sink.items.iter().map(|i| i.entity.key.as_str()).collect();
        assert_eq!(keys, ["PAY-1"]);
        assert_eq!(sink.left_out, ["projects not synced (HTTP 400): GONE"]);
        assert!(sink.whole.is_empty());
    }

    /// #3230: when every configured project answers 400, the run fails with
    /// the 400 error so the user sees Jira's message.
    #[tokio::test]
    async fn when_every_configured_project_answers_400_the_run_fails() {
        let mut api = FakeApi::default();
        api.bad_projects.extend(["GONE1", "GONE2"]);
        let config = cfg(serde_json::json!({ "projects": ["GONE1", "GONE2"] }));
        let err = run(&api, &config, None, &mut RecordingSink::default())
            .await
            .unwrap_err();
        assert_eq!(err.status(), Some(400), "{err:?}");
    }

    /// #3230: a 401 while probing projects individually fails immediately.
    #[tokio::test]
    async fn a_401_while_probing_projects_fails_immediately() {
        let mut api = FakeApi::default();
        api.bad_projects.push("GONE");
        api.project_probe_failures.insert("PAY", 401);
        let config = cfg(serde_json::json!({ "projects": ["PAY", "GONE"] }));
        let err = run(&api, &config, None, &mut RecordingSink::default())
            .await
            .unwrap_err();
        assert!(
            matches!(err, SourceError::Unauthorized { status: Some(401) }),
            "{err:?}"
        );
    }

    // ---- #3240: periodic key-set check for tickets entering with old dates ----

    /// #3240: a ticket entering scope with an `updated` older than the
    /// watermark is not seen by ordinary incremental runs before the 24h
    /// interval (which make zero extra key-sweep requests), is discovered and
    /// mirrored when the periodic key-set check runs, and subsequent key sweeps
    /// finding nothing missing make zero full ticket fetches.
    #[tokio::test]
    async fn key_sweep_discovers_old_dated_ticket_and_skips_fetches_when_nothing_is_missing() {
        let mut api = FakeApi {
            issues: five_issues(),
            ..FakeApi::default()
        };
        let config = tickets_alone();
        let (_, cursor) = keys_of(&api, &config, None).await;
        let watermark_before = updated_to(&cursor);

        // An imported ticket enters scope with an `updated` months older than
        // the watermark.
        api.issues
            .push(issue("PAY-100", "2026-01-15T08:00:00.000+0000", 0, 0));

        // Before the 24h interval: zero key-sweep requests, cursor unchanged.
        api.calls.lock().unwrap().clear();
        for hours in [1, 23] {
            let (handed, whole, same) = run_at(&api, &config, hours, &cursor).await;
            assert!(handed.is_empty() && !whole, "{handed:?}");
            assert_eq!(same, cursor);
        }
        assert_eq!(
            api.count("search_keys@"),
            0,
            "ordinary runs before the interval make zero key-sweep requests"
        );

        // At 24h: key sweep lists keys, finds PAY-100 missing, fetches and
        // mirrors it without dragging the watermark backwards.
        let (handed, whole, after) = run_at(&api, &config, 24, &cursor).await;
        assert_eq!(handed, ["PAY-100"]);
        assert!(!whole);
        assert_eq!(api.count("search_keys@"), 1);
        assert_eq!(api.count("search_batch@"), 1);
        assert_eq!(updated_to(&after), watermark_before);
        assert!(
            JiraCursor::parse(&after)
                .unwrap()
                .tickets
                .contains("PAY-100")
        );

        // An hour later: idle, zero key-sweep requests, byte-identical cursor.
        api.calls.lock().unwrap().clear();
        let (handed, whole, same) = run_at(&api, &config, 25, &after).await;
        assert!(handed.is_empty() && !whole);
        assert_eq!(same, after);
        assert_eq!(api.count("search_keys@"), 0);

        // Next 24h interval (48h) with nothing missing: key sweep runs, zero
        // full ticket fetches happen.
        api.calls.lock().unwrap().clear();
        let (handed, whole, later) = run_at(&api, &config, 48, &after).await;
        assert!(handed.is_empty() && !whole);
        assert_eq!(api.count("search_keys@"), 1);
        assert_eq!(
            api.count("search_batch@"),
            0,
            "zero full ticket fetches when key sweep finds nothing missing"
        );
        assert_ne!(later, after, "key_sweep_at advances so interval restarts");
    }

    /// #3240: a large historical import is bounded to `KEY_SWEEP_FETCH_LIMIT`
    /// per run and carries the remainder forward cleanly to the next run.
    #[tokio::test]
    async fn key_sweep_bounds_fetches_per_run_and_carries_remainder_forward() {
        let mut api = FakeApi {
            issues: five_issues(),
            ..FakeApi::default()
        };
        let config = tickets_alone();
        let (_, cursor) = keys_of(&api, &config, None).await;

        // Import 505 old-dated tickets (5 past KEY_SWEEP_FETCH_LIMIT = 500).
        for i in 1..=(KEY_SWEEP_FETCH_LIMIT + 5) {
            api.issues.push(issue(
                &format!("OLD-{i}"),
                "2026-01-15T08:00:00.000+0000",
                0,
                0,
            ));
        }

        // First run at 24h fetches the first 500 and leaves `key_sweep_at`
        // unchanged so the remainder is picked up immediately on the next run.
        let (batch1, whole, c1) = run_at(&api, &config, 24, &cursor).await;
        assert_eq!(batch1.len(), KEY_SWEEP_FETCH_LIMIT);
        assert!(!whole);
        assert_eq!(
            JiraCursor::parse(&c1).unwrap().key_sweep_at,
            JiraCursor::parse(&cursor).unwrap().key_sweep_at
        );

        // Next run picks up the remaining 5 and advances `key_sweep_at`.
        let (batch2, whole, c2) = run_at(&api, &config, 24, &c1).await;
        assert_eq!(batch2.len(), 5);
        assert!(!whole);
        assert_eq!(
            JiraCursor::parse(&c2).unwrap().key_sweep_at,
            Some(noon() + chrono::Duration::hours(24))
        );

        // Subsequent run within the interval makes zero key-sweep calls.
        api.calls.lock().unwrap().clear();
        let (idle, _, same) = run_at(&api, &config, 25, &c2).await;
        assert!(idle.is_empty());
        assert_eq!(same, c2);
        assert_eq!(api.count("search_keys@"), 0);
    }

    /// #3240: a server that rejects or fails `fields=key` skips the key sweep
    /// gracefully without failing the sync; a 401 still fails immediately.
    #[tokio::test]
    async fn key_sweep_skips_gracefully_on_server_rejection_and_fails_on_401() {
        let config = tickets_alone();
        for status in [400, 403, 500] {
            let mut api = FakeApi {
                issues: five_issues(),
                ..FakeApi::default()
            };
            let (_, cursor) = keys_of(&api, &config, None).await;
            api.key_sweep_status = Some(status);
            let (handed, whole, after) = run_at(&api, &config, 24, &cursor).await;
            assert!(handed.is_empty() && !whole, "status {status}");
            assert_eq!(
                JiraCursor::parse(&after).unwrap().key_sweep_at,
                Some(noon() + chrono::Duration::hours(24)),
                "status {status}: advances stamp so a rejecting server is not hammered"
            );
        }

        let mut api = FakeApi {
            issues: five_issues(),
            ..FakeApi::default()
        };
        let (_, cursor) = keys_of(&api, &config, None).await;
        api.key_sweep_status = Some(401);
        let err = SyncRun {
            api: &api,
            cfg: &config,
            source_id: "jira",
            base_url: "https://jira.example",
            now: noon() + chrono::Duration::hours(24),
        }
        .run(Some(cursor), &mut RecordingSink::default())
        .await
        .unwrap_err();
        assert!(
            matches!(err, SourceError::Unauthorized { status: Some(401) }),
            "{err:?}"
        );
    }

    // ---- #3209: project key rename detection and `may_be_in_scope` history ----

    /// #3209: when a configured project's key is renamed and Jira reports the
    /// new canonical key via `GET /rest/api/2/project/{key}?expand=projectKeys`,
    /// the periodic check triggers a whole walk that mirrors the renamed
    /// tickets and sweeps the old keys, then settles on subsequent runs.
    #[tokio::test]
    async fn project_key_rename_detected_via_project_meta_triggers_whole_walk_and_sweeps() {
        let mut api = FakeApi {
            issues: five_issues(),
            ..FakeApi::default()
        };
        let config = cfg(json!({
            "projects": ["PAY"],
            "boards": "none",
            "favourite_filters": false
        }));
        let (mut initial, cursor) = keys_of(&api, &config, None).await;
        initial.sort();
        assert_eq!(initial, PAY_ISSUES);

        // Admin renames PAY -> BANK in Jira.
        rename(&mut api, "PAY", "BANK");
        api.project_metas.insert(
            "PAY",
            crate::model::ProjectMeta {
                key: "BANK".to_owned(),
                project_keys: vec!["PAY".to_owned(), "BANK".to_owned()],
            },
        );

        // At 24h, project check notices PAY -> BANK, rewinds and walks whole.
        let (handed, whole, after) = run_at(&api, &config, 24, &cursor).await;
        assert_eq!(handed, ["BANK-219", "BANK-228", "BANK-231", "BANK-236"]);
        assert!(whole, "sweep retires old PAY-* keys");
        let parsed = JiraCursor::parse(&after).unwrap();
        assert!(!parsed.tickets.names_one_of("PAY"));
        assert!(parsed.tickets.names_one_of("BANK"));
        assert_eq!(parsed.project_keys["PAY"].key, "BANK");
        assert_eq!(parsed.project_keys["PAY"].all, ["BANK", "PAY"]);

        // Next run within interval and at next 24h boundary both settle without
        // re-triggering a whole walk.
        let (idle, whole, same) = run_at(&api, &config, 25, &after).await;
        assert!(idle.is_empty() && !whole);
        assert_eq!(same, after);

        let (idle, whole, _) = run_at(&api, &config, 48, &after).await;
        assert!(idle.is_empty() && !whole);
    }

    /// #3209 (comment 2): when a walk meets one listed project under two keys
    /// (its old and new key) while another listed project is missing from the
    /// search index, `may_be_in_scope` uses `projectKeys` history instead of
    /// counting distinct prefixes in `met`, so the missing listed project is
    /// not falsely treated as out of scope and its tickets are not swept.
    #[tokio::test]
    async fn may_be_in_scope_uses_project_keys_when_one_project_is_seen_under_two_keys() {
        let mut api = FakeApi {
            issues: vec![
                issue("OLD1-1", "2026-08-22T10:00:00.000+0000", 0, 0),
                issue("NEW1-2", "2026-08-22T10:05:00.000+0000", 0, 0),
                issue("NEW2-1", "2026-08-22T10:10:00.000+0000", 0, 0),
            ],
            ..FakeApi::default()
        };
        // Scope lists both projects by their former keys OLD1 and OLD2.
        // The search index returns OLD1 under BOTH OLD1-1 and NEW1-2 (two
        // distinct prefixes for one listed project!) and lacks NEW2-1 whole.
        let listed = cfg(json!({
            "projects": ["OLD1", "OLD2"],
            "boards": "none",
            "favourite_filters": false
        }));
        api.project_metas.insert(
            "OLD1",
            crate::model::ProjectMeta {
                key: "NEW1".to_owned(),
                project_keys: vec!["OLD1".to_owned(), "NEW1".to_owned()],
            },
        );
        api.project_metas.insert(
            "OLD2",
            crate::model::ProjectMeta {
                key: "NEW2".to_owned(),
                project_keys: vec!["OLD2".to_owned(), "NEW2".to_owned()],
            },
        );
        api.indexed_as.insert("NEW2-1", None);
        api.renamed = Some(("OLD1", "NEW1"));

        // Direct unit check on `may_be_in_scope`: `met` has 2 prefixes (OLD1,
        // NEW1) == `listed.len()` (2), yet NEW2 is recognized as in-scope via
        // `projectKeys`, while an unrelated project OTHER is not.
        let mut met = Tickets::default();
        met.insert("OLD1-1");
        met.insert("NEW1-2");
        let mut known_projects = BTreeMap::new();
        for (k, meta) in &api.project_metas {
            known_projects.insert((*k).to_owned(), KnownProject::from_meta(k, meta));
        }
        let sync_run = SyncRun {
            api: &api,
            cfg: &listed,
            source_id: "jira",
            base_url: "https://jira.example",
            now: noon(),
        };
        assert!(
            sync_run.may_be_in_scope("NEW2", &met, &known_projects),
            "NEW2 is a key of listed project OLD2"
        );
        assert!(
            !sync_run.may_be_in_scope("OTHER", &met, &known_projects),
            "OTHER has never been a key of any listed project"
        );

        // Whole-walk check: with OLD1 and NEW1 both present in `met` and NEW2-1
        // missing from the index (still in Jira DB), `missed_a_live_ticket`
        // fetches `project_meta`, recognizes NEW2 as in-scope, probes NEW2-1,
        // and withholds the sweep so NEW2-1 is not tombstoned.
        let mut named = Tickets::default();
        named.insert("OLD1-1");
        named.insert("NEW1-2");
        named.insert("NEW2-1");
        let mut fetched_projects = BTreeMap::new();
        let missed = sync_run
            .missed_a_live_ticket(&named, &met, &mut fetched_projects)
            .await
            .unwrap();
        assert!(
            missed,
            "NEW2-1 is live in Jira and in scope via OLD2's projectKeys, so sweep must be withheld"
        );
        assert_eq!(api.asked_by_key(), ["issue:NEW2-1"]);
        assert_eq!(fetched_projects["OLD2"].key, "NEW2");
    }

    // ---- #3238: more than 2,000 future-dated tickets settle cleanly ----

    /// #3238: a corpus with 2,050 future-dated tickets settles on run 2 with 0
    /// tickets handed and a byte-identical cursor, and a subsequent edit on
    /// the earliest future-dated ticket (which previously fell off the 2,000
    /// cap) IS handed cleanly.
    #[tokio::test]
    async fn more_than_2000_future_dated_tickets_settle_and_deliver_edits() {
        let base = "2099-01-01T00:00:00Z".parse::<DateTime<Utc>>().unwrap();
        let mut issues: Vec<serde_json::Value> = (1..=2_050)
            .map(|i| {
                let ts = (base + chrono::Duration::seconds(i as i64))
                    .format("%Y-%m-%dT%H:%M:%S.000+0000")
                    .to_string();
                issue(&format!("FUT-{i}"), &ts, 0, 0)
            })
            .collect();
        issues.push(issue("PAY-1", "2026-08-22T11:48:00.000+0000", 0, 0));

        let mut api = FakeApi {
            issues,
            ..FakeApi::default()
        };
        let config = tickets_alone();

        // Run 1: full sync mirrors all 2,051 tickets.
        let (first, c1) = keys_of(&api, &config, None).await;
        assert_eq!(first.len(), 2_051);
        assert_eq!(
            updated_to(&c1),
            crate::time::parse_jira_time("2026-08-22T11:48:00.000+0000")
        );

        // Run 2: incremental sync settles cleanly with 0 tickets handed and
        // byte-identical cursor.
        let (idle, whole, c2) = run_at(&api, &config, 1, &c1).await;
        assert!(idle.is_empty() && !whole, "re-handed: {}", idle.len());
        assert_eq!(c2, c1);

        // Edit FUT-1 (the earliest future-dated ticket, which previously fell
        // off the 2,000 cap).
        api.reassign("FUT-1", "ravi.menon");
        let (edited_keys, whole, c3) = run_at(&api, &config, 2, &c2).await;
        assert_eq!(edited_keys, ["FUT-1"]);
        assert!(!whole);

        // Run 4: settles cleanly again with 0 tickets handed.
        let (idle2, whole, c4) = run_at(&api, &config, 3, &c3).await;
        assert!(idle2.is_empty() && !whole, "re-handed: {}", idle2.len());
        assert_eq!(c4, c3);
    }
}
