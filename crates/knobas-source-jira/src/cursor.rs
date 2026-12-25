//! The incremental position: `{"v":7,…}`, opaque to everything but this crate.
//!
//! ```text
//! {"v":7,
//!  "updated_to":"2026-08-22T11:48:00Z",   // the newest `updated` delivered
//!  "tz_offset_secs":7200,                 // the zone that watermark was queried in
//!  "seen":[{"k":"PAY-231","u":"2026-08-22T11:48:00Z","h":"3f0c1a92be44d7e5"}],
//!  "tickets":{"PAY":[[1,229],[231,231]]}, // the tickets the runs met (#3186)
//!  "ahead_walked_at":"2026-08-22T12:00:00Z"} // the last walk from a position
//!                                         // past Jira's present (#3227)
//! ```
//!
//! And `"ahead_owed":true` while another such walk is owed.
//!
//! **No ticket takes `updated_to` past Jira's own clock** (#3227). One dated in the
//! future would, and no run would find anything after that. It stands there all the
//! same where an earlier build left it, and where that clock was set back.
//! [`JiraCursor::is_ahead`] tells.
//!
//! `seen` is the price of correctness. JQL resolves to the minute, so the next
//! query must start *before* the watermark (interfaces §4.2: the two-minute
//! overlap is mandatory) -- and everything in that window comes back. Dropping
//! the records already delivered turns re-delivery from a contract violation
//! (battery clause 2: an idle incremental emits nothing) into an invisible
//! detail.
//!
//! # `h` is the identity; `u` is only the window (issue #345)
//!
//! An entry carries both and they do different jobs, which is why neither can
//! be dropped:
//!
//! * **`h`** -- [`knobas_source::fingerprint`] of the raw `/search` record -- is what
//!   [`JiraCursor::already_delivered`] matches on. It replaced `u` in that role
//!   in cursor version 2. `/search` reports `updated` to the *second* while an
//!   issue changes to the millisecond, so two changes inside one second shared
//!   a `(key, updated)` pair: with a run in between them, the second change was
//!   dropped before the sink and lost for ever, because `updated` never moves
//!   again on its own. Measured on Jira DC 10.3.24 (#345): `GET issue/{key}`
//!   reports `22:54:59.036` where `/search` reports `22:54:59.000` for the same
//!   instant, and a comment through knobas followed within the second by a
//!   reassignment in Jira reaches it, because every landed write syncs.
//! * **`u`** is what [`JiraCursor::advanced`] filters the set on, so it holds
//!   the overlap window and nothing more. A fingerprint carries no date, so without
//!   `u` there would be nothing to bound the set by and it would grow until the
//!   cap dropped entries the next query still returns.

use chrono::{DateTime, Utc};
use knobas_source::watermark::{self, Advanced, Bounds, Entry, Jql};

/// Bump when the envelope's shape changes: an unrecognised version reads as
/// "no cursor", which is a full sync.
///
/// **2** since issue #345 gave `seen` a fingerprint. That path is the whole upgrade
/// plan and it needs no migration: every stored version-1 cursor stops parsing
/// the moment this build runs, each affected source does one full sync, and it
/// comes back with a version-2 cursor. A full sync is the correct recovery
/// here for its own reason as well as for convenience -- a mirror that has been
/// running on version 1 may be holding rows whose last change was dropped by
/// the bug this version fixes, and nothing cheaper than re-reading the source
/// finds them.
///
/// **3** since #598 stores a classic project's epic as `epic: {"key": …}`
/// beside the record (the deputy's ruling of 2026-10-12 on #598). A stored
/// item only gains it when it is emitted again, and an unchanged issue never
/// is -- the lesson of #610 -- so the bump is what makes every upgraded
/// source re-read every issue once, the same full sync #345's bump made. Jira
/// is `full_sync_exhaustive`, so that one run re-emits the whole corpus.
///
/// **4** since #811 stores every ticket's sprints as `sprints: [...]` beside
/// the record, for #598's reason: an unchanged issue is never emitted again,
/// so without the bump no stored ticket would gain the key.
///
/// **5** since #2404 added `attachment` to the field list
/// ([`crate::sync`]'s `BASE_FIELDS`): a name added there reaches a stored
/// ticket only when the ticket is emitted again, so the bump orders the one
/// full re-sync of every Jira source that fills `fields.attachment` on every
/// ticket mirrored before. The views and the board stamp go with the old
/// envelope and are read again on that run.
///
/// **6** since #2455 writes each comment's text under its author's line in
/// `body_text`: one full sync rewrites every mirrored ticket's search text, and
/// the excerpts of a ticket mirrored before it name their places.
///
/// **7** since #2683 writes the accounts each comment and the record mention
/// beside them (`map::with_mentions`), which the Inbox's *mentioned* rule now
/// reads in place of a search of the text: one full sync gives every ticket
/// mirrored before them its lists, where an incremental one would reach only
/// the tickets edited since, and their mentions would not reach the Inbox.
///
/// **The next bump, if it changes only the payload**, also reads the previous
/// version's `tickets`, in the same pull request and nothing else of it, as the
/// names its whole walk is compared with (`crate::sync`, #3186). A position of
/// another version is not read, because a bump says a field may mean something
/// else. Without the names, that one walk retires a live ticket the search
/// index lacks at the moment. It reads them for the position a backfill
/// discards too, or the walk after it has none (#3220's ruling).
pub(crate) const CURSOR_VERSION: u8 = 7;

/// How many tickets dated after Jira's present a Jira cursor remembers
/// (#3238). Higher than [`knobas_source::watermark::AHEAD_CAP`] (2,000) so a
/// clock skew that dated more than 2,000 tickets in the future still settles
/// on run 2 without re-handing excess tickets on every poll.
pub(crate) const JIRA_AHEAD_CAP: usize = 20_000;

// The overlap, the daylight-saving widening and the seen cap are
// `knobas_source::watermark`'s (#1622), shared with Confluence. Interfaces
// §4.2: "**JQL time resolution is one minute**, so an exact-boundary
// watermark drops items. Re-delivery is free -- upserts are idempotent."

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct JiraCursor {
    pub v: u8,
    /// The newest `fields.updated` this source has delivered, or `None` for a
    /// source that has never delivered anything.
    pub updated_to: Option<DateTime<Utc>>,
    /// The server's UTC offset when that watermark was taken.
    pub tz_offset_secs: i32,
    /// What was delivered inside the overlap window, newest first.
    pub seen: Vec<Seen>,
    /// The Jira views the last run delivered (#877), each with the
    /// fingerprint of what it delivered: an unchanged view is not delivered
    /// again, and one no longer here is delivered as gone. A backfill also
    /// keeps the ones it found gone, for the next run to deliver so (#3142),
    /// and any run the ones a failed call could have given (#3226).
    /// Left out of the
    /// JSON when empty, so a source with no boards keeps the bytes it had --
    /// and an older cursor without the field reads as one with no views.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub views: Vec<SeenView>,
    /// The last run that read the boards (#1700, ruling
    /// D6). Optional with a default, so `CURSOR_VERSION` stayed 4 and an
    /// envelope written before the field reads as "never read". So does one a
    /// backfill left a view gone from Jira in: the next run reads the boards
    /// (#3142).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub board_read: Option<BoardRead>,
    /// The ticket scope the watermark was taken under (#2181): the JQL
    /// clause `projects` or `jql_filter` render to, empty for none. A run
    /// under another scope -- a project added, a filter changed -- walks the
    /// new one in full, because the watermark says nothing about tickets the
    /// old scope never asked for. Optional, so `CURSOR_VERSION` stayed 4; an
    /// envelope written before the field has no recorded scope and matches
    /// none, so every source walks in full once after the upgrade, which also
    /// brings in what a scope widened before this build missed. A backfill
    /// leaves it out where the whole walk is still owed at once (#3142), and not where
    /// that has to wait for the day to end (#3227).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    /// The tickets the runs' walks met, for a whole walk to find the ones the
    /// search index lacks (#3186). Nearly every ticket the mirror holds: one that
    /// only a refresh brought back is not named until a walk meets it. An ordinary run adds what it
    /// met and takes nothing out, since such a run retires nothing either. A
    /// whole walk that is swept after names what it met, and one that is not
    /// keeps the names it found too. So it may name a ticket deleted since,
    /// and one of a project taken out of the scope.
    ///
    /// Left out of the JSON when empty, and `CURSOR_VERSION` stayed 7: a
    /// position written before the field names nothing, so its first whole walk
    /// compares only what ordinary runs have met since, and writes the names.
    /// Until then a whole walk asks only for those names. A backfill names every
    /// ticket it meets and sweeps nothing, so one backfill closes this for a
    /// source. An older build drops the names, and a source that ran on one is in
    /// this state again. A bump would force that walk on every source at once. Only
    /// the walk for a position past Jira's present is not swept after without them,
    /// because the build makes it unasked (#3227).
    #[serde(default, skip_serializing_if = "Tickets::is_empty")]
    pub tickets: Tickets,
    /// When a whole walk under `scope` was first not swept after, because Jira still had a
    /// ticket that its search index lacked (#3186), because the walk missed
    /// more than a run asks for (#3206), or because Jira didn't say what became of
    /// a ticket or a project (#3211, #3220), by knobas' clock. A day
    /// later the walk is made again and swept, whatever it misses: an index may
    /// never list such a ticket.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unswept_since: Option<DateTime<Utc>>,
    /// When a run last walked whole because this position stood past Jira's
    /// present (#3227), by knobas' clock: no other does for a day, or a clock
    /// that goes back and forth would cost a walk each time. Counted apart from
    /// [`Self::unswept_since`]. Written by that walk, and by a backfill made in its
    /// place over a position without `tickets`, so the version stayed 7.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ahead_walked_at: Option<DateTime<Utc>>,
    /// Whether such a walk is owed (#3227): a run found this position past Jira's
    /// present less than a day after the last one and resumed from it. The first
    /// run after that day walks whole wherever the position stands by then, or
    /// what changed while it stood ahead would stay unread for good once the clock
    /// has passed it.
    ///
    /// Also after such a walk from a position without `tickets`: it was compared with
    /// nothing and not swept after, so another is made that has its names. And after a
    /// backfill over a position past Jira's present that met no ticket, or that met
    /// some where the position named none. Any whole walk that met a ticket clears it,
    /// but for the one that set it. Left out when false, so the version stayed 7.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ahead_owed: bool,
    /// When a run last checked the in-scope key set for tickets that entered
    /// with an `updated` older than the watermark (#3240), by knobas' clock.
    /// Left out when `None` so `CURSOR_VERSION` stays 7 and older cursors still
    /// parse.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_sweep_at: Option<DateTime<Utc>>,
    /// Known canonical keys and historical key sets for configured/checked
    /// projects (#3209). Left out when empty so `CURSOR_VERSION` stays 7.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub project_keys: std::collections::BTreeMap<String, KnownProject>,
    /// When a run last checked projects for key renames (#3209), by knobas'
    /// clock. Left out when `None` so `CURSOR_VERSION` stays 7.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_checked_at: Option<DateTime<Utc>>,
}

/// What Jira last reported for a project key via
/// `GET /rest/api/2/project/{key}?expand=projectKeys` (#3209).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct KnownProject {
    /// The project's canonical key (`ProjectMeta.key`).
    pub key: String,
    /// Every key the project has had, sorted and deduplicated, when
    /// `expand=projectKeys` returned them. Empty when no key history was
    /// reported.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub all: Vec<String>,
}

impl KnownProject {
    pub(crate) fn from_meta(queried: &str, meta: &crate::model::ProjectMeta) -> Self {
        let mut all = Vec::new();
        if !meta.project_keys.is_empty() {
            let mut set: std::collections::BTreeSet<&str> =
                meta.project_keys.iter().map(String::as_str).collect();
            set.insert(meta.key.as_str());
            set.insert(queried);
            all = set.into_iter().map(str::to_owned).collect();
        }
        Self {
            key: meta.key.clone(),
            all,
        }
    }

    /// Whether full key history from `expand=projectKeys` is available.
    pub(crate) fn has_history(&self) -> bool {
        !self.all.is_empty()
    }

    /// Whether `project` is this project's canonical key or any known
    /// historical key.
    pub(crate) fn contains_key(&self, project: &str) -> bool {
        self.key == project || self.all.iter().any(|k| k == project)
    }
}

/// Issue keys, kept as each project's ranges of numbers (#3186). A project
/// numbers its issues in a row, so a whole one of any size is a few ranges, and
/// the engine writes the position on every run.
///
/// The ranges of a project are in order and never touch, so the same keys
/// always encode to the same bytes.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Tickets(std::collections::BTreeMap<String, Vec<(u64, u64)>>);

impl Tickets {
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The projects a ticket is named of, in order.
    pub(crate) fn project_names(&self) -> impl Iterator<Item = &str> {
        self.0.keys().map(String::as_str)
    }

    /// The `most` named tickets of `project` with the highest numbers, the
    /// highest first.
    pub(crate) fn newest_of(&self, project: &str, most: usize) -> Vec<String> {
        self.0
            .get(project)
            .into_iter()
            .flatten()
            .rev()
            .flat_map(|(first, last)| (*first..=*last).rev())
            .take(most)
            .map(|number| format!("{project}-{number}"))
            .collect()
    }

    /// How many projects a ticket is named of.
    pub(crate) fn projects(&self) -> usize {
        self.0.len()
    }

    /// The project a key belongs to: what stands before its number.
    pub(crate) fn project_of(key: &str) -> &str {
        key.rsplit_once('-').map_or(key, |(project, _)| project)
    }

    /// Whether a ticket of `project` is named.
    pub(crate) fn names_one_of(&self, project: &str) -> bool {
        self.0.contains_key(project)
    }

    /// The project and the number of `key`. `None` where they don't spell the
    /// key back, so no other key is ever read in its place.
    fn parts(key: &str) -> Option<(&str, u64)> {
        let (project, digits) = key.rsplit_once('-')?;
        let number: u64 = digits.parse().ok()?;
        (number.to_string() == digits).then_some((project, number))
    }

    /// Name `key`. One that is not a project and a number is left out.
    pub(crate) fn insert(&mut self, key: &str) {
        if let Some((project, number)) = Self::parts(key) {
            self.insert_range(project, number, number);
        }
    }

    fn insert_range(&mut self, project: &str, first: u64, last: u64) {
        let ranges = self.0.entry(project.to_owned()).or_default();
        // The ranges that overlap or touch the new one, which becomes one with
        // them.
        let from = ranges.partition_point(|(_, end)| end.saturating_add(1) < first);
        let to = ranges.partition_point(|(start, _)| *start <= last.saturating_add(1));
        let joined = ranges[from..to]
            .iter()
            .fold((first, last), |(a, b), (start, end)| {
                (a.min(*start), b.max(*end))
            });
        ranges.splice(from..to, [joined]);
    }

    /// Name every key `other` names too.
    pub(crate) fn extend(&mut self, other: &Self) {
        for (project, ranges) in &other.0 {
            for (first, last) in ranges {
                self.insert_range(project, *first, *last);
            }
        }
    }

    pub(crate) fn contains(&self, key: &str) -> bool {
        let Some((project, number)) = Self::parts(key) else {
            return false;
        };
        self.0.get(project).is_some_and(|ranges| {
            let at = ranges.partition_point(|(_, end)| *end < number);
            ranges.get(at).is_some_and(|(start, _)| *start <= number)
        })
    }

    /// The keys named here and not in `met`, of the projects `reads` admits, in
    /// order.
    pub(crate) fn missing_from(&self, met: &Self, reads: impl Fn(&str) -> bool) -> Vec<String> {
        self.0
            .iter()
            .filter(|(project, _)| reads(project))
            .flat_map(|(project, ranges)| {
                ranges
                    .iter()
                    .flat_map(|(first, last)| *first..=*last)
                    .map(move |number| format!("{project}-{number}"))
            })
            .filter(|key| !met.contains(key))
            .collect()
    }
}

/// When the boards were last read, and under which *Boards and filters*
/// setting: a changed setting is read at once, not an hour on.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct BoardRead {
    pub at: DateTime<Utc>,
    pub scope: String,
    /// What the source's row says of a read that could not get every view
    /// (#3226). The runs that leave the boards unread for the hour say it again,
    /// or the engine would clear it. Optional, so the version stayed 7.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_out: Option<String>,
}

/// One delivered Jira view: its item key and the fingerprint of its payload.
/// The fingerprint is empty where a backfill could not read the view: no payload
/// has it, so the next read that gets the view hands it (#3226).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct SeenView {
    pub k: String,
    pub h: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Seen {
    /// The issue key.
    pub k: String,
    /// Its `fields.updated`, which bounds the set to the overlap window.
    pub u: DateTime<Utc>,
    /// [`knobas_source::fingerprint`] of the raw record -- the identity.
    pub h: String,
}

/// The identity is the key and the fingerprint (#345); `u` only bounds the
/// window.
impl Entry for Seen {
    type Version = str;
    fn key(&self) -> &str {
        &self.k
    }
    fn stamp(&self) -> DateTime<Utc> {
        self.u
    }
    fn is_version(&self, fingerprint: &str) -> bool {
        self.h == fingerprint
    }
}

impl JiraCursor {
    /// A cursor for a source that has never delivered anything.
    pub(crate) fn empty(tz_offset_secs: i32) -> Self {
        Self {
            v: CURSOR_VERSION,
            updated_to: None,
            tz_offset_secs,
            seen: Vec::new(),
            views: Vec::new(),
            board_read: None,
            scope: None,
            tickets: Tickets::default(),
            unswept_since: None,
            ahead_walked_at: None,
            ahead_owed: false,
            key_sweep_at: None,
            project_keys: std::collections::BTreeMap::new(),
            project_checked_at: None,
        }
    }

    /// This cursor's issue half, kept only when it was taken under `scope`
    /// (#2181): under another, the watermark and the overlap's `seen` are
    /// dropped so the run walks the scope in full. The views and the board
    /// stamp stay -- they carry their own setting -- and so do the names of
    /// the tickets, which that walk is compared with (#3186).
    ///
    /// The day a walk waits to be made again goes too (#3221): it was a walk of
    /// the other scope. The first one of this scope is swept unread otherwise.
    pub(crate) fn under(mut self, scope: &str) -> Self {
        if self.scope.as_deref() != Some(scope) {
            self = self.rewound();
            self.unswept_since = None;
            self.key_sweep_at = None;
            self.project_keys.clear();
            self.project_checked_at = None;
            self.scope = Some(scope.to_owned());
        }
        self
    }

    /// This cursor without its watermark and the overlap's `seen`: a run from
    /// it walks the whole scope.
    pub(crate) fn rewound(mut self) -> Self {
        self.updated_to = None;
        self.seen.clear();
        self
    }

    /// The lower bound of a run from `position`, which is what
    /// [`parse`](Self::parse) and [`under`](Self::under) left of the stored
    /// one. `None` is a walk of the whole scope: no position, one taken
    /// under another scope, one that never delivered a ticket. A run says it
    /// walked the tickets whole on it, and a backfill reads off it whether
    /// the position it discards owed that walk (#3142).
    pub(crate) fn lower_bound(
        position: Option<&Self>,
        current_offset_secs: i32,
    ) -> Option<DateTime<Utc>> {
        position.and_then(|c| c.since(current_offset_secs))
    }

    /// Whether a run from this position would ask for nothing but what is dated
    /// after Jira's `present` (#3227): some ticket took the watermark there.
    pub(crate) fn is_ahead(&self, current_offset_secs: i32, present: DateTime<Utc>) -> bool {
        let since = self.since(current_offset_secs);
        watermark::starts_past::<Jql>(since, current_offset_secs, present)
    }

    /// `None` for anything this version does not recognise -- which the caller
    /// reads as "full sync".
    pub(crate) fn parse(raw: &str) -> Option<Self> {
        let cursor: Self = serde_json::from_str(raw).ok()?;
        (cursor.v == CURSOR_VERSION).then_some(cursor)
    }

    pub(crate) fn encode(&self) -> String {
        // The one sanctioned `expect` in this crate: a cursor is plain
        // fields whose one map is keyed by strings, with no non-finite numbers,
        // so the only way `to_string` fails is a `Serialize` impl that cannot exist here.
        serde_json::to_string(self).expect("a cursor is plain data and always serializes")
    }

    /// The lower bound of the next `updated >=` clause: two minutes before
    /// the watermark, an hour more on the one run after the server's offset
    /// changed ([`knobas_source::watermark::since`]).
    ///
    /// # What the caller owes, in full
    ///
    /// Re-delivery here is harmless only if the run satisfies **both** of the
    /// following. Either one alone leaves an idle source oscillating, and the
    /// two fail in different places, so neither substitutes for the other:
    ///
    /// 1. **[`Self::advanced`] is handed the previous watermark** in its
    ///    bounds, so a re-delivered *older* item cannot drag the watermark
    ///    backwards.
    /// 2. **`advanced` is handed every pair in the window, skipped ones
    ///    included** -- see its own contract. A run that passes only what it
    ///    emitted drops the pairs it recognised out of `seen`, and they come
    ///    back unrecognised next run. The watermark holds perfectly while this
    ///    happens; it is `seen` that oscillates, and the source emits an item
    ///    on every poll forever.
    ///
    /// Condition 2 hides from the obvious test: full-sync-then-idle is stable
    /// under it, because a full sync skips nothing. It takes **one new issue
    /// and then an idle poll** to show.
    pub(crate) fn since(&self, current_offset_secs: i32) -> Option<DateTime<Utc>> {
        watermark::since(self.updated_to, self.tz_offset_secs, current_offset_secs)
    }

    /// Was this exact version of this issue already handed to the sink?
    ///
    /// **The fingerprint is the identity and the timestamp takes no part in the
    /// answer** (issue #345). Matching on `updated` as well was not a harmless
    /// belt-and-braces: it *was* the identity until cursor version 2, and it
    /// answered "yes" to a record that had changed since, whenever the change
    /// landed in the same second as the one before it. `/search` reports whole
    /// seconds, an issue changes in milliseconds, and a sync between the two
    /// changes is the ordinary case rather than a rare one -- every landed
    /// write triggers one (`knobas_app::sources::write_queue::after_landing`).
    /// The dropped change was then permanent: `updated` does not move again on
    /// its own, so no later incremental run reached it either.
    ///
    /// Two records with the same fingerprint are the same record, whatever their
    /// clocks said, so re-adding `u` to this comparison could only ever make it
    /// wrong again in the same direction.
    pub(crate) fn already_delivered(&self, key: &str, fingerprint: &str) -> bool {
        watermark::delivered(&self.seen, key, fingerprint)
    }

    /// O(1) lookup index over [`Self::seen`] for walks with large future-dated
    /// `seen` sets (#3238).
    pub(crate) fn seen_index(&self) -> std::collections::HashSet<(&str, &str)> {
        self.seen
            .iter()
            .map(|s| (s.k.as_str(), s.h.as_str()))
            .collect()
    }

    /// The cursor for a run that emitted something.
    ///
    /// # `seen_in_window` is every record the run *saw*, not every one it sent
    ///
    /// The run must pass every [`Seen`] it observed inside the overlap window --
    /// **the ones it skipped as already-delivered just as much as the ones it
    /// pushed to the sink**. `seen` is a record of what the *window*
    /// contained, not of what crossed the SPI, and the two differ on exactly
    /// the items that make an idle poll idle.
    ///
    /// Pass only the emitted pairs and the cursor forgets, every run, whatever
    /// it recognised that run. Concretely, with the previous watermark
    /// correctly passed: run 3 emits PAY-3 and skips PAY-2, so
    /// PAY-2 leaves `seen`; run 4 no longer recognises PAY-2 and emits it,
    /// which pushes PAY-3 out; run 5 emits PAY-3 again. The watermark never
    /// moves and the source still emits an item on every poll, forever.
    ///
    /// This is why the parameter is not called `delivered`.
    ///
    /// # The watermark is held at the ceiling (#1622)
    ///
    /// `bounds` carries the previous watermark and the run-start ceiling:
    /// an issue edited during the walk is not where the watermark lands, and
    /// the watermark never moves back. Nor does it pass `present`, Jira's own
    /// clock at the run's start (#3227). The floor, the order and the caps are
    /// [`knobas_source::watermark::advanced`]'s, shared with Confluence.
    pub(crate) fn advanced(
        bounds: Bounds,
        present: DateTime<Utc>,
        newest: DateTime<Utc>,
        tz_offset_secs: i32,
        seen_in_window: &[Seen],
    ) -> Self {
        let Advanced {
            watermark,
            mut seen,
        } = watermark::advanced::<Jql, Seen>(
            bounds,
            present,
            newest,
            tz_offset_secs,
            seen_in_window,
        );
        // #3238: keep up to `JIRA_AHEAD_CAP` (20,000) future-dated items in
        // `seen` instead of truncating at `watermark::AHEAD_CAP` (2,000), using
        // the exact same floor and total order so cursors with <= 2,000
        // future-dated items stay byte-identical.
        let floor = <Jql as watermark::MinuteLiteral>::floor(
            watermark - chrono::Duration::minutes(watermark::OVERLAP_MINUTES),
            tz_offset_secs,
        );
        let ahead_count = seen_in_window
            .iter()
            .filter(|s| s.u >= floor && s.u > present)
            .count();
        if ahead_count > watermark::AHEAD_CAP {
            let mut window = seen.split_off(seen.partition_point(|s| s.u > present));
            let mut ahead: Vec<Seen> = seen_in_window
                .iter()
                .filter(|s| s.u >= floor && s.u > present)
                .cloned()
                .collect();
            ahead.sort_by(|a, b| b.u.cmp(&a.u).then_with(|| a.k.cmp(&b.k)));
            ahead.truncate(JIRA_AHEAD_CAP);
            ahead.append(&mut window);
            seen = ahead;
        }
        Self {
            v: CURSOR_VERSION,
            updated_to: Some(watermark),
            tz_offset_secs,
            seen,
            views: Vec::new(),
            board_read: None,
            scope: None,
            tickets: Tickets::default(),
            unswept_since: None,
            ahead_walked_at: None,
            ahead_owed: false,
            key_sweep_at: None,
            project_keys: std::collections::BTreeMap::new(),
            project_checked_at: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: &str) -> DateTime<Utc> {
        crate::time::parse_jira_time(s).unwrap()
    }

    /// A present that every stamp of these tests is before.
    const LATER: DateTime<Utc> = DateTime::<Utc>::MAX_UTC;

    /// One record the way a run reports it: key, `updated`, fingerprint.
    ///
    /// The fingerprint stands in for [`knobas_source::fingerprint::of`] over that issue's raw
    /// record. Derived from the key alone, so two *different* issues differ and
    /// two reports of the same **unchanged** issue agree -- which is the case
    /// every test here but [`a_record_that_changed_within_one_second_is_not_the_one_already_delivered`]
    /// is about. [`edited`] is the same issue with a different record.
    fn saw(key: &str, updated: DateTime<Utc>) -> Seen {
        Seen {
            k: key.to_owned(),
            u: updated,
            h: h(key),
        }
    }

    fn edited(key: &str, updated: DateTime<Utc>) -> Seen {
        Seen {
            k: key.to_owned(),
            u: updated,
            h: format!("h-{key}-edited"),
        }
    }

    /// The fingerprint [`saw`] would report for `key`.
    fn h(key: &str) -> String {
        format!("h-{key}")
    }

    /// #3227's two fields are left out of a position that never stood ahead.
    #[test]
    fn a_position_that_owes_no_walk_encodes_as_it_did() {
        let raw = r#"{"v":7,"updated_to":"2026-08-22T11:48:00Z","tz_offset_secs":0,"seen":[]}"#;
        let position = JiraCursor::parse(raw).expect("a position from before");
        assert!(!position.ahead_owed);
        assert_eq!(position.encode(), raw);
    }

    /// #3226 gave the stamp a line. One without it is the stamp it was.
    #[test]
    fn a_stamp_without_a_line_keeps_its_bytes() {
        let stamp = r#"{"at":"2026-10-17T10:00:00Z","scope":"Synced|true|PAY"}"#;
        let read: BoardRead = serde_json::from_str(stamp).expect("a stamp from before");
        assert_eq!(read.left_out, None);
        assert_eq!(serde_json::to_string(&read).unwrap(), stamp);
    }

    /// #2181: a cursor keeps its issue half only under the scope it was
    /// taken under. One written before the field records none, so it matches
    /// no scope -- the "everything" scope included -- and the views survive.
    #[test]
    fn a_cursor_under_another_scope_drops_its_watermark_and_keeps_its_views() {
        let old = r#"{"v":7,"updated_to":"2026-08-22T11:48:00Z","tz_offset_secs":0,"seen":[{"k":"PAY-1","u":"2026-08-22T11:48:00Z","h":"x"}],"views":[{"k":"board-1","h":"x"}]}"#;
        let legacy = JiraCursor::parse(old).expect("an envelope without the field reads");
        assert_eq!(legacy.scope, None);
        let walked = legacy.clone().under("");
        assert_eq!((walked.updated_to, walked.seen.len()), (None, 0));
        assert_eq!(walked.views, legacy.views);
        assert_eq!(walked.scope.as_deref(), Some(""));

        let same = walked.clone().under("");
        assert_eq!(same, walked);
        let mut kept = legacy;
        kept.scope = Some("project in (\"PAY\")".to_owned());
        assert_eq!(kept.clone().under("project in (\"PAY\")"), kept);
        assert_eq!(kept.under("project in (\"PAY\", \"OPS\")").updated_to, None);
    }

    /// Interfaces §4.1: "an unrecognised version means full sync". A corrupt or
    /// future cursor must not wedge a source -- it must re-sync.
    #[test]
    fn an_unreadable_cursor_means_full_sync() {
        assert!(JiraCursor::parse(r#"{"v":8,"updated_to":null}"#).is_none());
        // A *complete* envelope of a version this build does not know: the
        // version check has to be what rejects it, not a missing field.
        assert!(
            JiraCursor::parse(
                r#"{"v":8,"updated_to":"2026-08-22T11:48:00Z","tz_offset_secs":0,"seen":[]}"#
            )
            .is_none()
        );
        // **A version-6 cursor, which is what every source stored before
        // #2683.** Refusing it is the full sync that writes the `mentions`
        // lists into every stored ticket's payload.
        assert!(
            JiraCursor::parse(
                r#"{"v":6,"updated_to":"2026-08-22T11:48:00Z","tz_offset_secs":0,
                    "seen":[{"k":"PAY-231","u":"2026-08-22T11:48:00Z","h":"h-PAY-231"}],
                    "views":[{"k":"board-1","h":"x"}],"scope":""}"#
            )
            .is_none()
        );
        // **A version-5 cursor, which is what every source stored before
        // #2455.** Refusing it is the full sync that writes the comment marks
        // into every stored ticket's `body_text`.
        assert!(
            JiraCursor::parse(
                r#"{"v":5,"updated_to":"2026-08-22T11:48:00Z","tz_offset_secs":0,
                    "seen":[{"k":"PAY-231","u":"2026-08-22T11:48:00Z","h":"h-PAY-231"}],
                    "views":[{"k":"board-1","h":"x"}],"scope":""}"#
            )
            .is_none()
        );
        // **A version-4 cursor, which is what every source stored before
        // #2404**, scope, views and board stamp included. Refusing it is the
        // full sync that gives every stored ticket its `fields.attachment`.
        assert!(
            JiraCursor::parse(
                r#"{"v":4,"updated_to":"2026-08-22T11:48:00Z","tz_offset_secs":0,
                    "seen":[{"k":"PAY-231","u":"2026-08-22T11:48:00Z","h":"h-PAY-231"}],
                    "views":[{"k":"board-1","h":"x"}],"scope":""}"#
            )
            .is_none()
        );
        // **A version-3 cursor, which is what every source stored before
        // #811.** Refusing it is the full sync that gives every stored ticket
        // its `sprints`.
        assert!(
            JiraCursor::parse(
                r#"{"v":3,"updated_to":"2026-08-22T11:48:00Z","tz_offset_secs":0,
                    "seen":[{"k":"PAY-231","u":"2026-08-22T11:48:00Z","h":"h-PAY-231"}]}"#
            )
            .is_none()
        );
        // **A version-2 cursor, which is what every source stored before
        // #598.** Well-formed in every field, fingerprints included, so only
        // the version refuses it -- and refusing it is what makes the first run
        // after the upgrade the full sync that stores every classic epic as
        // `epic` (the deputy's ruling of 2026-10-12 on #598).
        assert!(
            JiraCursor::parse(
                r#"{"v":2,"updated_to":"2026-08-22T11:48:00Z","tz_offset_secs":0,
                    "seen":[{"k":"PAY-231","u":"2026-08-22T11:48:00Z","h":"h-PAY-231"}]}"#
            )
            .is_none()
        );
        // **A version-1 cursor, which is what every source stored before issue
        // #345.** This is the whole upgrade path and it is load-bearing: the
        // envelope is complete and its `seen` entries are well-formed apart
        // from the missing `h`, so a build that read it leniently would carry
        // the old identity forward and keep the bug. Refusing it is what makes
        // the first run after the upgrade a full sync.
        assert!(
            JiraCursor::parse(
                r#"{"v":1,"updated_to":"2026-08-22T11:48:00Z","tz_offset_secs":0,
                    "seen":[{"k":"PAY-231","u":"2026-08-22T11:48:00Z"}]}"#
            )
            .is_none()
        );
        assert!(JiraCursor::parse("tidewater-v1").is_none());
        assert!(JiraCursor::parse("").is_none());
    }

    /// A daylight-saving change moves the zone JQL literals are read in. The
    /// recorded offset detects it, and that one run widens the overlap past the
    /// shift instead of skipping an hour of issues.
    #[test]
    fn an_offset_change_widens_the_overlap_once() {
        let c = JiraCursor::advanced(
            Bounds::default(),
            LATER,
            t("2026-10-25T01:30:00.000+0000"),
            7_200,
            &[],
        );
        assert_eq!(c.since(3_600), Some(t("2026-10-25T00:25:00.000+0000")));
    }

    /// The overlap re-fetches; the seen set is what keeps the *sink* from
    /// seeing it twice, which is what battery clause 2 asserts.
    #[test]
    fn issues_already_delivered_at_the_watermark_are_recognised() {
        let updated = t("2026-08-22T11:48:00.000+0000");
        let c = JiraCursor::advanced(
            Bounds::default(),
            LATER,
            updated,
            0,
            &[saw("PAY-231", updated)],
        );
        assert!(c.already_delivered("PAY-231", &h("PAY-231")));
        // Edited since: a different record, so a real change.
        assert!(!c.already_delivered("PAY-231", &edited("PAY-231", updated).h));
        // Another issue, even one whose record happened to fingerprint the same.
        assert!(!c.already_delivered("PAY-240", &h("PAY-231")));
    }

    /// **A change that landed in the same second as the one already delivered
    /// is still a change** (issue #345).
    ///
    /// This is the whole of what cursor version 2 buys, and the old identity
    /// could not express it: `/search` reports `updated` to the second while an
    /// issue changes in milliseconds, so `(key, updated)` said *already
    /// delivered* to a record that had changed since. The run dropped it before
    /// the sink and no later run reached it either -- `updated` does not move
    /// again on its own -- so the change was lost until a backfill.
    ///
    /// The timestamp is deliberately **identical** in both halves, because a
    /// version that still consulted it would pass a test that let the stamp
    /// move.
    #[test]
    fn a_record_that_changed_within_one_second_is_not_the_one_already_delivered() {
        let one_second = t("2026-09-03T22:54:59.000+0000");
        let c = JiraCursor::advanced(
            Bounds::default(),
            LATER,
            one_second,
            0,
            &[saw("PAY-240", one_second)],
        );
        assert!(
            c.already_delivered("PAY-240", &h("PAY-240")),
            "the unchanged record is still recognised -- battery clause 2"
        );
        assert!(
            !c.already_delivered("PAY-240", &edited("PAY-240", one_second).h),
            "the reassignment landed 88 ms after the comment and shares its second; \
             recognising it here is how it was lost for ever"
        );
    }

    /// Only the overlap window needs remembering -- everything older can never
    /// come back from the next query.
    #[test]
    fn the_seen_set_covers_the_overlap_and_nothing_else() {
        let watermark = t("2026-08-22T11:48:00.000+0000");
        let c = JiraCursor::advanced(
            Bounds::default(),
            LATER,
            watermark,
            0,
            &[
                saw("PAY-231", watermark),
                saw("PAY-240", t("2026-08-22T11:47:10.000+0000")),
                saw("PAY-219", t("2026-08-22T09:00:00.000+0000")),
            ],
        );
        let keys: Vec<&str> = c.seen.iter().map(|s| s.k.as_str()).collect();
        assert_eq!(keys, vec!["PAY-231", "PAY-240"]);
    }

    /// The instant Jira will read this cursor's next `updated >=` literal as.
    ///
    /// Deliberately goes *through* the JQL rendering the query uses and parses
    /// the literal back by hand, rather than calling `Jql::floor` or
    /// recomputing a constant: the property under test is that the `seen`
    /// filter and the rendered query agree, so a test that recomputed the
    /// floor its own way could agree with neither and still pass.
    fn query_floor(c: &JiraCursor, offset: i32) -> DateTime<Utc> {
        let literal = <Jql as knobas_source::watermark::MinuteLiteral>::render(
            c.since(offset).expect("this cursor has a watermark"),
            offset,
        );
        let zone = chrono::FixedOffset::east_opt(offset).expect("a real offset");
        chrono::NaiveDateTime::parse_from_str(&literal, "%Y-%m-%d %H:%M")
            .expect("a literal this crate rendered")
            .and_local_timezone(zone)
            .single()
            .expect("a fixed offset has no ambiguous local times")
            .with_timezone(&Utc)
    }

    /// **Everything the next query returns and this run already delivered must
    /// be recognised.** Otherwise the overlap re-emits an item the sink has
    /// seen, and -- because the run takes its watermark from what it emitted --
    /// the watermark moves *backwards* onto that older item. The next run
    /// pushes it forward again, and an idle source alternates between two
    /// cursors on every poll, forever.
    ///
    /// The gap this pins was real: `advanced` filtered on
    /// `watermark - 2min` at full precision while the query truncates to the
    /// minute, so up to 59 s of delivered pairs sat inside the window and
    /// outside `seen`. A watermark carrying seconds is what exposes it, which
    /// is why this test does not use a round minute.
    #[test]
    fn nothing_the_next_query_returns_is_forgotten() {
        let watermark = t("2026-08-22T11:48:30.000+0000");
        let offset = 7_200;
        let delivered = [
            // Inside the truncated minute the literal will name, outside the
            // un-truncated arithmetic. This is the one that used to be lost.
            saw("PAY-1", t("2026-08-22T11:46:10.000+0000")),
            saw("PAY-2", t("2026-08-22T11:48:30.000+0000")),
            // Genuinely older than the window; the query will not return it.
            saw("PAY-0", t("2026-08-22T11:40:00.000+0000")),
        ];
        let c = JiraCursor::advanced(Bounds::default(), LATER, watermark, offset, &delivered);
        let floor = query_floor(&c, offset);

        for record in &delivered {
            let (key, updated) = (&record.k, record.u);
            if updated >= floor {
                assert!(
                    c.already_delivered(key, &record.h),
                    "{key} @ {updated} is inside the next query's window (>= {floor}) \
                     but is not in seen -- it will be re-emitted and drag the watermark back"
                );
            }
        }
        // The reviewer's demonstration, named outright.
        assert!(c.already_delivered("PAY-1", &h("PAY-1")));
        // And the set is still bounded: what the query cannot return is dropped.
        assert!(!c.already_delivered("PAY-0", &h("PAY-0")));
    }

    /// What a run holding `cursor` would emit, given what its query returned.
    ///
    /// The sync loop is task 5's; this is only the three lines of it that
    /// [`JiraCursor::already_delivered`] already decides, which is enough to
    /// show what [`JiraCursor::advanced`]'s input contract buys.
    fn would_emit<'a>(cursor: &JiraCursor, returned: &'a [Seen]) -> Vec<&'a str> {
        returned
            .iter()
            .filter(|s| !cursor.already_delivered(&s.k, &s.h))
            .map(|s| s.k.as_str())
            .collect()
    }

    /// **`advanced` must be given the pairs the run *skipped*, not just the
    /// ones it emitted.** `seen` records what the window contained; a run that
    /// passes only what it pushed to the sink drops everything it recognised,
    /// and those items come back unrecognised on the very next poll.
    ///
    /// The `max()` watermark does not save it -- the watermark here never moves
    /// at all. It is `seen` that oscillates, so the failure is invisible to
    /// anything watching the cursor's timestamp.
    ///
    /// Note what it takes to see this: a full sync skips nothing, so
    /// full-sync-then-idle is stable and a battery that certifies only that
    /// sequence passes. It needs **one new issue and then an idle poll**.
    #[test]
    fn seen_must_record_the_skipped_pairs_or_an_idle_source_never_settles() {
        let older = t("2026-08-22T11:47:00.000+0000");
        let newer = t("2026-08-22T11:48:00.000+0000");
        // What the next query returns: both are inside the overlap window.
        let window = [saw("PAY-2", older), saw("PAY-3", newer)];

        // Run 3 emitted PAY-3 and skipped PAY-2, having recognised it from run
        // 2. Contract honoured: `advanced` is handed both.
        let honoured = JiraCursor::advanced(Bounds::default(), LATER, newer, 0, &window);
        assert!(
            would_emit(&honoured, &window).is_empty(),
            "an idle poll must emit nothing"
        );
        // And it stays settled: the same window yields the same cursor, so the
        // engine reads "same cursor, no items" and writes no activity line.
        assert_eq!(
            JiraCursor::advanced(Bounds::default(), LATER, newer, 0, &window).encode(),
            honoured.encode()
        );

        // The same run passing only what it *emitted* -- the reading the old
        // parameter name invited.
        let run3 = JiraCursor::advanced(Bounds::default(), LATER, newer, 0, &window[1..]);
        assert_eq!(
            would_emit(&run3, &window),
            vec!["PAY-2"],
            "the skipped pair fell out of seen and comes back unrecognised"
        );

        // It does not converge. Run 4 emits PAY-2; its watermark is still
        // max(newer, older) == newer, so nothing looks wrong -- but its seen
        // now holds only PAY-2, so run 5 emits PAY-3, and so on forever.
        let run4 = JiraCursor::advanced(Bounds::default(), LATER, newer, 0, &[saw("PAY-2", older)]);
        assert_eq!(run4.updated_to, Some(newer), "the watermark never moved");
        assert_eq!(would_emit(&run4, &window), vec!["PAY-3"]);
    }

    /// A cursor is stored in a text column and read on every run; an unbounded
    /// seen list would grow with a mass edit of ten thousand issues.
    #[test]
    fn the_seen_set_is_capped_at_the_newest_entries() {
        let watermark = t("2026-08-22T11:48:00.000+0000");
        let delivered: Vec<Seen> = (0..knobas_source::watermark::SEEN_CAP + 50)
            .map(|i| {
                saw(
                    &format!("PAY-{i}"),
                    watermark - chrono::Duration::milliseconds(i as i64),
                )
            })
            .collect();
        let c = JiraCursor::advanced(Bounds::default(), LATER, watermark, 0, &delivered);
        assert_eq!(c.seen.len(), knobas_source::watermark::SEEN_CAP);
        // The newest survive the cap: they are the ones the next overlap query
        // will hand back again.
        assert!(c.already_delivered("PAY-0", &h("PAY-0")));
        let oldest = &delivered[knobas_source::watermark::SEEN_CAP + 49];
        assert!(!c.already_delivered(&oldest.k, &oldest.h));
    }

    /// Battery clause 2: a run that emitted nothing hands back the cursor it
    /// was given, byte-identically. The engine reads "same cursor, no items" as
    /// "nothing happened" and writes no activity line -- an adapter that
    /// re-encodes an idle poll turns a five-minute schedule into 288 log lines
    /// a day. Re-encoding must therefore be a no-op at the byte level.
    #[test]
    fn re_encoding_an_unchanged_cursor_is_byte_identical() {
        let encoded = JiraCursor::advanced(
            Bounds::default(),
            LATER,
            t("2026-08-22T11:48:00.000+0000"),
            7_200,
            &[
                saw("PAY-231", t("2026-08-22T11:48:00.000+0000")),
                saw("PAY-240", t("2026-08-22T11:47:10.000+0000")),
            ],
        )
        .encode();
        assert_eq!(JiraCursor::parse(&encoded).unwrap().encode(), encoded);
    }

    fn named(keys: &[&str]) -> Tickets {
        let mut tickets = Tickets::default();
        for key in keys {
            tickets.insert(key);
        }
        tickets
    }

    /// #3186: whatever order the keys come in, one encoding, and it reads back.
    #[test]
    fn the_names_encode_as_ranges_and_read_back() {
        let tickets = named(&[
            "PAY-5", "PAY-1", "OPS-77", "PAY-3", "PAY-2", "PAY-9", "PAY-4", "PAY-3",
        ]);
        let json = serde_json::to_string(&tickets).unwrap();
        assert_eq!(json, r#"{"OPS":[[77,77]],"PAY":[[1,5],[9,9]]}"#);
        assert_eq!(serde_json::from_str::<Tickets>(&json).unwrap(), tickets);

        for key in ["PAY-1", "PAY-5", "PAY-9", "OPS-77"] {
            assert!(tickets.contains(key), "{key}");
        }
        for key in ["PAY-6", "PAY-8", "PAY-10", "PAY-0", "OPS-1", "WEB-1"] {
            assert!(!tickets.contains(key), "{key}");
        }
        let met = named(&["PAY-2", "PAY-9"]);
        assert_eq!(
            tickets.missing_from(&met, |project| project == "PAY"),
            ["PAY-1", "PAY-3", "PAY-4", "PAY-5"]
        );

        let mut both = named(&["PAY-7", "PAY-20"]);
        both.extend(&tickets);
        both.extend(&named(&["PAY-6", "PAY-8"]));
        assert_eq!(
            serde_json::to_string(&both).unwrap(),
            r#"{"OPS":[[77,77]],"PAY":[[1,9],[20,20]]}"#
        );
    }

    /// A number that is not spelled as Jira spells it would be read back as
    /// another key, so it names nothing.
    #[test]
    fn a_key_that_does_not_read_back_is_not_named() {
        for key in ["PAY-007", "PAY-+7", "PAY-", "PAY", "-", "PAY-x"] {
            assert!(named(&[key]).is_empty(), "{key}");
        }
        assert!(!named(&["PAY-7"]).contains("PAY-007"));
    }

    /// A position from before #3186 keeps its bytes until a run moves it.
    #[test]
    fn a_position_without_names_keeps_its_bytes() {
        let old = r#"{"v":7,"updated_to":"2026-08-22T11:48:00Z","tz_offset_secs":0,"seen":[],"scope":""}"#;
        assert_eq!(JiraCursor::parse(old).unwrap().encode(), old);
    }

    /// #3238: more than 2,000 future-dated tickets all survive in `seen` up to
    /// `JIRA_AHEAD_CAP`, beside the normal overlap window, and edits on the
    /// earliest future-dated ticket are still detected.
    #[test]
    fn more_than_2000_future_dated_tickets_are_all_remembered() {
        let present = t("2026-08-22T11:48:00.000+0000");
        let future_base = t("2099-01-01T00:00:00.000+0000");
        let mut window: Vec<Seen> = (1..=2_050)
            .map(|i| {
                saw(
                    &format!("PAY-{i}"),
                    future_base + chrono::Duration::seconds(i as i64),
                )
            })
            .collect();
        window.push(saw("REAL-1", present));
        window.push(saw("REAL-2", present - chrono::Duration::seconds(30)));

        let c = JiraCursor::advanced(
            Bounds {
                previous: None,
                ceiling: Some(present),
            },
            present,
            future_base + chrono::Duration::seconds(2_050),
            0,
            &window,
        );
        assert_eq!(c.updated_to, Some(present));
        assert_eq!(c.seen.len(), 2_052);
        let idx = c.seen_index();
        for i in 1..=2_050 {
            let key = format!("PAY-{i}");
            let fp = h(&key);
            assert!(c.already_delivered(&key, &fp), "{key} must stay in seen");
            assert!(idx.contains(&(key.as_str(), fp.as_str())));
        }
        assert!(c.already_delivered("REAL-1", &h("REAL-1")));
        assert!(c.already_delivered("REAL-2", &h("REAL-2")));
        // An edit to the earliest future-dated ticket (which previously fell
        // off the 2,000 cap) is still detected as changed.
        assert!(!c.already_delivered("PAY-1", &edited("PAY-1", future_base).h));
    }

    /// #3240, #3209: optional periodic-check and project-key fields omit when
    /// absent and round-trip cleanly when populated.
    #[test]
    fn periodic_and_project_key_fields_round_trip() {
        let mut c = JiraCursor::empty(0);
        c.key_sweep_at = Some(t("2026-08-23T12:00:00.000+0000"));
        c.project_checked_at = Some(t("2026-08-23T12:00:00.000+0000"));
        c.project_keys.insert(
            "PAY".to_owned(),
            KnownProject {
                key: "BANK".to_owned(),
                all: vec!["BANK".to_owned(), "PAY".to_owned()],
            },
        );
        let encoded = c.encode();
        assert_eq!(JiraCursor::parse(&encoded), Some(c));
    }
}
