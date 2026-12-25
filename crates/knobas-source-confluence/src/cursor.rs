//! The incremental position: `{"v":5,…}`, opaque to everything but this crate.
//!
//! ```text
//! {"v":5,
//!  "modified_to":"2026-08-22T10:40:00Z",  // the newest lastmodified delivered
//!  "tz_offset_secs":7200,                 // the zone that watermark was queried in
//!  "seen":[{"i":"98307","n":3,"u":"2026-08-22T10:40:00Z"}],
//!  "positions":{"98307":0,"98311":1},     // each placed page's place (#1138)
//!  "pages":["98307","98311"],             // the pages the mirror holds (#3152), but see `unswept`
//!  "walked_at":"2026-08-22T09:00:00Z",    // the last whole walk (#3152)
//!  "owed":["98311"],                      // pages with an undelivered comment or edit (#3184, #3224)
//!  "asked_to":"98311",                    // where owed reads by id stopped (#3260)
//!  "reread_to":"98311",                   // where the re-read stopped (#3260)
//!  "failing_since":{"98311":"2026-08-15T09:00:00Z"}, // first persistent refusal/thread failure (#3252)
//!  "unswept":true}                        // a whole walk is owed (#3224, #3227)
//! ```
//!
//! **No page takes `modified_to` past Confluence's own clock** (#3227). One dated
//! in the future would, and no run would find anything after that. It stands there
//! all the same where an earlier build left it, where that clock was set back, and
//! after a whole walk from such a position that met no page.
//! [`ConfluenceCursor::is_ahead`] tells.
//!
//! `seen` is the price of correctness. **CQL resolves to the minute**, so the
//! next query must start *before* the watermark -- and everything in that
//! window comes back. Dropping the records already delivered turns
//! re-delivery from a contract violation (battery clause 2: an idle
//! incremental emits nothing) into an invisible detail.
//!
//! # `(id, version)`, not `(id, timestamp)`
//!
//! A `(id, timestamp)` pair leaves a hole: a page edited twice within the
//! same second is missed (Jira's cursor had it until #345 keyed `seen` on a
//! fingerprint instead). Confluence hands out something better --
//! `version.number` increments on every edit -- so the identity of *this
//! version of this page* is exact, and two edits inside one second are two
//! versions. The timestamp is still stored, because it is what the window
//! filter needs, but it is not what identity is decided on.

use chrono::{DateTime, Utc};
use knobas_source::watermark::{self, Advanced, Bounds, Cql, Entry, MinuteLiteral};

/// Bump when the envelope's shape changes: an unrecognised version reads as
/// "no cursor", which is a full sync. Bumped to 2 by #860, whose `body_text`
/// carries the Docs search's marks: one full sync re-indexes every page that
/// was mirrored before them, where an incremental one would only reach the
/// pages edited since. Bumped to 3 by #953 for the same reason: one full sync
/// gives every mirrored page its `position` and its `mentioned_users`. Bumped
/// to 4 by #2435, whose `body_text` is built from the page's blocks: one full
/// sync rebuilds every mirrored page's search text. Bumped to 5 by #2683,
/// whose payload carries the accounts a page mentions (`map`'s `mentions`),
/// which the Inbox reads in place of a search of the text: one full sync
/// gives every mirrored page its list.
///
/// **The next bump, if it changes only the payload**, also reads the previous
/// version's `pages`, in the same pull request and nothing else of it, as the
/// names its whole walk is compared with (`crate::sync`, #3171). A position of
/// another version is not read, because a bump says a field may mean something
/// else. Without the names, that one walk retires a live page the search index
/// lacks at the moment.
pub(crate) const CURSOR_VERSION: u8 = 5;

// The overlap, the daylight-saving widening and the seen cap are
// `knobas_source::watermark`'s (#1622), shared with Jira: CQL's
// `lastmodified` takes a `"yyyy-MM-dd HH:mm"` literal and resolves to the
// minute, exactly as JQL's `updated` does.

/// How many of the comment walk's records the envelope remembers, apart from
/// the page walk's [`SEEN_CAP`](knobas_source::watermark::SEEN_CAP) (#2073).
///
/// A comment is newer than the watermark it was found under -- the comment
/// walk never moves the watermark -- so it stays in the window until a page
/// edit carries the watermark past it, and a busy discussion piles up entries
/// for as long as nobody edits a page. In one shared cap those would win (the
/// cap keeps the newest), push the page walk's entries out and re-deliver
/// their pages on every poll. Past this cap the oldest comments' pages are
/// re-delivered instead, which costs a request and an upsert each, never an
/// edit. About 60 bytes an entry, so a full cap adds ~120 kB to the cursor.
pub(crate) const COMMENT_SEEN_CAP: usize = 2_000;

/// How many index-lacked pages read by id the envelope remembers apart from the
/// page walk's [`SEEN_CAP`](knobas_source::watermark::SEEN_CAP) (#3246).
///
/// Pages read by id never move the watermark, so 500 recently edited ones newer
/// than the watermark would otherwise fill `seen`, evict the watermark page,
/// and have that page re-delivered on every poll. Stored in
/// [`ConfluenceCursor::seen_lacked`] under its own cap so they can never push
/// page-walk entries out of `seen`.
pub(crate) const LACKED_SEEN_CAP: usize = 2_000;

/// How many items dated after Confluence's present the envelope remembers in
/// [`ConfluenceCursor::seen_ahead`] beyond the first
/// [`AHEAD_CAP`](knobas_source::watermark::AHEAD_CAP) kept in
/// [`ConfluenceCursor::seen`] (#3238).
///
/// Stored as compact `id -> version.number` (~10 bytes each, omitting the
/// timestamp because every entry is past `present`), so even a server whose
/// clock was wrong for days settles cleanly without re-handing excess
/// future-dated pages or comments on every run.
pub(crate) const AHEAD_OVERFLOW_CAP: usize = 50_000;

/// Total future-dated items a position remembers across `seen` and
/// `seen_ahead` (#3238).
pub(crate) const TOTAL_AHEAD_CAP: usize = watermark::AHEAD_CAP + AHEAD_OVERFLOW_CAP;

/// `seen`'s total order: newest first, the id breaking a tie, so one window
/// always encodes to the same bytes (`knobas_source::watermark::advanced`).
fn newest_first(a: &Seen, b: &Seen) -> std::cmp::Ordering {
    b.u.cmp(&a.u).then_with(|| a.i.cmp(&b.i))
}

/// The records a run observed in its window, kept apart by source so each
/// carries its own cap (#2073, #3246, #3238).
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct SeenInRun<'a> {
    /// Records met by the page walk (`SEEN_CAP`).
    pub pages: &'a [Seen],
    /// Records met by the comment walk (`COMMENT_SEEN_CAP`).
    pub comments: &'a [Seen],
    /// Records read by id because the search index lacked them (`LACKED_SEEN_CAP`).
    pub lacked: &'a [Seen],
    /// Earlier lower bound for `seen_lacked` when a backfill or >500 lacking
    /// pages left some pages unread while the watermark moved (#3196).
    pub lacked_since: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct ConfluenceCursor {
    pub v: u8,
    /// The newest `version.when` this source has delivered, or `None` for a
    /// source that has never delivered anything. A page that the page walk met
    /// and could not hand counts too: it is owed, or back for the next run (#3224,
    /// #3204).
    pub modified_to: Option<DateTime<Utc>>,
    /// The instance's UTC offset when that watermark was taken.
    pub tz_offset_secs: i32,
    /// What was delivered inside the overlap window, newest first.
    pub seen: Vec<Seen>,
    /// Where each page with a place among its siblings sat when the mirror
    /// last received it: content id to `extensions.position` (#1138). Pages
    /// in title order (`"none"`) are left out, so a space nobody reordered
    /// costs nothing here.
    ///
    /// `None` is a cursor written before #1138, which cannot tell a reorder
    /// from none: its next run re-reads every placed page once. That, rather
    /// than a version bump, is how the upgrade avoids a full sync. A map, so
    /// the same places always encode to the same bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub positions: Option<Positions>,
    /// The space list the watermark was taken under (#2181): the CQL clause
    /// `spaces` renders to, empty for none. A cursor under another list --
    /// a space added -- is read as no cursor, because the watermark says
    /// nothing about pages the old list never asked for. Optional, so it came
    /// without a version bump; an envelope written before the field matches
    /// no list, so every source syncs in full once after the upgrade. Left out
    /// where a full sync is still owed: after a backfill (#3142), after a run under
    /// another list that met no page (#3171), and after one that met none from a
    /// position past Confluence's present that names nothing (#3227). A backfill that
    /// met pages over such a position records it: the walk it owes has to wait a day.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    /// Every page the mirror holds from this source, for a run to find the
    /// ones its listing no longer names (#3152), and for a whole walk to find
    /// the ones the search index lacks (#3171): about ten bytes a page. A run
    /// that is not swept after keeps the ones its walk did not meet, of a space
    /// taken out of the list too, and a page that answers no record waits here
    /// for the next whole walk. Only a whole walk that could not settle every
    /// page takes out the ones a read found gone, whose rows wait under
    /// [`Self::unswept`].
    ///
    /// `None` is a cursor written before #3152, which can't tell a page that
    /// is gone from one it never named. Its next run compares nothing, and
    /// the list comes with the next run that hands something. Where such a position
    /// stands past Confluence's present, the walk made for it retires nothing (#3227).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pages: Option<Pages>,
    /// When a run last walked the pages whole, by knobas' clock. A page gone
    /// without a record costs such a walk, at most once a day
    /// (`crate::sync::SyncRun::missing`), and so do more missing pages than a run
    /// asks for, [`Self::unswept`] (#3224), and a watermark past Confluence's
    /// present (#3227). A backfill and a walk that met no page keep the one they
    /// found. Any other whole walk is stamped, swept after or not, so that the next is
    /// a day away, and so is a backfill over a position past that present that
    /// names no page or records no list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub walked_at: Option<DateTime<Utc>>,
    /// The pages with a comment the mirror doesn't have: a run's comment walk
    /// met it, and the run could not read the page or had not asked for it
    /// (#3184). `seen` holds the comment, so no later run hands the page for
    /// it. The first run that can read the page does. It leaves once a run
    /// handed it, or `pages` no longer names it. One that `pages` never named is
    /// not owed (#3199).
    ///
    /// Also a page whose edit or new place the mirror may lack (#3199, #3224, #3204):
    /// its comments could not be read when it was to be handed, or the run asked for
    /// it, by its id or among the pages read again, and that failed, or an earlier
    /// failure ended the reads before it. The window moves past such an edit with
    /// the next page handed. The reads by id add at most 500 from one run, and the
    /// pages read again as many as were to be.
    ///
    /// Left out of the JSON when empty, as it nearly always is, so it came
    /// without a version bump.
    #[serde(default, skip_serializing_if = "Pages::is_empty")]
    pub owed: Pages,
    /// Whether the mirror still holds rows of pages that a read found gone and
    /// `pages` no longer names (#3224). A whole walk over many missing pages asks
    /// for a part of them and is not swept after. It takes out the names it
    /// settled, so that the next one asks for others. The rows leave with the
    /// first whole walk that is swept after, which this owes: an ordinary run
    /// makes it once the last one is a day old.
    ///
    /// Also whether such a walk was owed and not swept after, from a position
    /// without a list or without `pages`, or one this build can't read (#3204):
    /// rows may wait that it never named (#3142). And whether a walk from a position
    /// past Confluence's present left more pages unread than a run asks for (#3227):
    /// what changed on them since is in no window, and the walk that is swept after
    /// reads them all. And whether a run found this position past that clock less
    /// than a day after a whole walk and resumed from it: what changed until the
    /// clock passes it is in no window either. And whether a walk from a position
    /// past that clock, a backfill's included, had no names to be compared with and
    /// was not swept after. And whether an ordinary run from a position without
    /// `pages` skipped a page it met (#3204): the mirror may hold the page, and it got
    /// no name.
    ///
    /// Left out of the JSON when false, so it came without a version bump. An
    /// older build drops it, and the rows wait for its next whole walk.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unswept: bool,
    /// The last owed page (or last waiting page when no owed page was asked)
    /// that a run asked for by id before leaving other owed pages unasked
    /// (#3260). The next run's owed reads by id -- and a whole walk's unmet
    /// owed reads -- start strictly behind this id in id order and wrap round,
    /// so ten pages that fail for good never starve the ones behind them.
    ///
    /// Left out of the JSON when unset, so it came without a version bump.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asked_to: Option<String>,
    /// The last page that a re-read read or asked for alone before ending
    /// early (#3260). The next run's re-read starts strictly behind this id in
    /// id order and wraps round. Left out when a re-read reached its end, and
    /// kept by a run without a re-read.
    ///
    /// Left out of the JSON when unset, so it came without a version bump.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reread_to: Option<String>,
    /// When each persistently refused (`403`) or thread-failing page was first
    /// witnessed failing without being handed (#3252). Once a page has stayed
    /// here for [`crate::sync::REFUSED_FOR_GOOD_DAYS`] days without ever
    /// succeeding, a whole walk stops holding the sweep for it: an unlisted
    /// `403` page is retired so deleted rows behind it can leave, and a live
    /// page whose comments fail for good is handed with whatever comments its
    /// record carries so it stays live and daily whole walks stop.
    ///
    /// Left out of the JSON when empty, so it came without a version bump.
    #[serde(default, skip_serializing_if = "FailingSince::is_empty")]
    pub failing_since: FailingSince,
    /// Versions of pages read by id because the search index lacked them
    /// (#3246), kept apart from [`Self::seen`] under [`LACKED_SEEN_CAP`] so
    /// recently edited index-lacked pages never evict the page walk's watermark
    /// entries.
    ///
    /// Left out of the JSON when empty, so it came without a version bump.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub seen_lacked: Vec<Seen>,
    /// Compact `id -> version.number` overflow for items dated after
    /// Confluence's present beyond [`watermark::AHEAD_CAP`] (#3238), capped at
    /// [`AHEAD_OVERFLOW_CAP`].
    ///
    /// Left out of the JSON when empty, so it came without a version bump.
    #[serde(default, skip_serializing_if = "AheadSeen::is_empty")]
    pub seen_ahead: AheadSeen,
    /// Earlier lower bound for pages the search index lacked while a backfill
    /// or >500-lacking outage moved the watermark past them (#3196). Cleared
    /// once a run checks all lacking pages (or walks whole with `<= ASKS_BY_ID`
    /// unmet).
    ///
    /// Left out of the JSON when unset, so it came without a version bump.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lacked_since: Option<DateTime<Utc>>,
    /// The last non-owed index-lacked page asked for by id during a whole walk
    /// that left more than [`crate::sync::ASKS_BY_ID`] unmet pages (#3196). The
    /// next whole walk starts strictly behind this id in id order and wraps
    /// round so pages past #500 are not starved indefinitely.
    ///
    /// Left out of the JSON when unset, so it came without a version bump.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lacked_to: Option<String>,
}

/// The content ids [`ConfluenceCursor::pages`] holds (#3152).
pub(crate) type Pages = std::collections::BTreeSet<String>;

/// Content id to its place among its siblings (#1138).
pub(crate) type Positions = std::collections::BTreeMap<String, i64>;

/// Content id to when its persistent refusal or thread failure began (#3252).
pub(crate) type FailingSince = std::collections::BTreeMap<String, DateTime<Utc>>;

/// Compact `content id -> version.number` map for future-dated overflow (#3238).
pub(crate) type AheadSeen = std::collections::BTreeMap<String, u64>;

/// One version of one page, as the window last saw it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Seen {
    /// The content id.
    pub i: String,
    /// `version.number` -- what makes this *this* version of that page.
    pub n: Option<u64>,
    /// `version.when`, which is what the window filter is applied to.
    pub u: DateTime<Utc>,
}

/// The identity is the id and `version.number`; `u` only bounds the window.
/// An entry stored with no number matches no version.
impl Entry for Seen {
    type Version = u64;
    fn key(&self) -> &str {
        &self.i
    }
    fn stamp(&self) -> DateTime<Utc> {
        self.u
    }
    fn is_version(&self, number: &u64) -> bool {
        self.n == Some(*number)
    }
}

impl ConfluenceCursor {
    /// A cursor for a source that has never delivered anything.
    pub(crate) fn empty(tz_offset_secs: i32) -> Self {
        Self {
            v: CURSOR_VERSION,
            modified_to: None,
            tz_offset_secs,
            seen: Vec::new(),
            positions: Some(Positions::new()),
            scope: None,
            pages: None,
            walked_at: None,
            owed: Pages::new(),
            unswept: false,
            asked_to: None,
            reread_to: None,
            failing_since: FailingSince::new(),
            seen_lacked: Vec::new(),
            seen_ahead: AheadSeen::new(),
            lacked_since: None,
            lacked_to: None,
        }
    }

    /// This cursor, recording `scope` as the space list it was taken under.
    /// `None` matches no list: the next run syncs in full, which is what a
    /// backfill leaves owed (#3142).
    pub(crate) fn with_scope(mut self, scope: Option<String>) -> Self {
        self.scope = scope;
        self
    }

    /// Whether the position was taken under the space list `scope`. A run
    /// resumes from no other (#2181), and compares its whole walk with the
    /// pages one under another list names (#3171).
    pub(crate) fn is_under(&self, scope: &str) -> bool {
        self.scope.as_deref() == Some(scope)
    }

    /// The lower bound of a run from `position`. `None` is a walk of every
    /// page in scope: no position, or one that never delivered a page. A run
    /// says it walked the pages whole on it, and a backfill reads off it
    /// whether the position it discards owed that walk (#3142).
    pub(crate) fn lower_bound(
        position: Option<&Self>,
        current_offset_secs: i32,
    ) -> Option<DateTime<Utc>> {
        position.and_then(|c| c.since(current_offset_secs))
    }

    /// Whether a run from this position would ask for nothing but what is dated
    /// after Confluence's `present` (#3227): some page took the watermark there.
    pub(crate) fn is_ahead(&self, current_offset_secs: i32, present: DateTime<Utc>) -> bool {
        let since = self.since(current_offset_secs);
        watermark::starts_past::<Cql>(since, current_offset_secs, present)
    }

    /// This position with its watermark at `at`, the newest page a run may
    /// believe, for a whole walk that met a page and must not carry the old one on
    /// (#3227). One that met none keeps the stored one.
    pub(crate) fn held_at(mut self, at: DateTime<Utc>) -> Self {
        self.modified_to = Some(at);
        self
    }

    /// This cursor, recording `positions` as the places the mirror now holds.
    pub(crate) fn with_positions(mut self, positions: Positions) -> Self {
        self.positions = Some(positions);
        self
    }

    /// This cursor, recording the pages the mirror holds and the time of the
    /// last whole walk (#3152).
    pub(crate) fn with_pages(mut self, pages: Pages, walked_at: Option<DateTime<Utc>>) -> Self {
        self.pages = Some(pages);
        self.walked_at = walked_at;
        self
    }

    /// This cursor, recording the pages with a comment the mirror doesn't have
    /// (#3184).
    pub(crate) fn with_owed(mut self, owed: Pages) -> Self {
        self.owed = owed;
        self
    }

    /// This cursor, recording whether a whole walk is owed (#3224, #3227).
    pub(crate) fn with_unswept(mut self, unswept: bool) -> Self {
        self.unswept = unswept;
        self
    }

    /// This cursor, recording where owed reads by id stopped (#3260).
    pub(crate) fn with_asked_to(mut self, asked_to: Option<String>) -> Self {
        self.asked_to = asked_to;
        self
    }

    /// This cursor, recording where the re-read stopped (#3260).
    pub(crate) fn with_reread_to(mut self, reread_to: Option<String>) -> Self {
        self.reread_to = reread_to;
        self
    }

    /// This cursor, recording when persistently failing pages first failed (#3252).
    pub(crate) fn with_failing_since(mut self, failing_since: FailingSince) -> Self {
        self.failing_since = failing_since;
        self
    }

    /// This cursor, recording where non-owed unmet reads by id stopped (#3196).
    pub(crate) fn with_lacked_to(mut self, lacked_to: Option<String>) -> Self {
        self.lacked_to = lacked_to;
        self
    }

    /// `None` for anything this version does not recognise -- which the caller
    /// reads as "full sync".
    pub(crate) fn parse(raw: &str) -> Option<Self> {
        let cursor: Self = serde_json::from_str(raw).ok()?;
        (cursor.v == CURSOR_VERSION).then_some(cursor)
    }

    pub(crate) fn encode(&self) -> String {
        // The one sanctioned `expect` in this crate: a cursor is plain fields
        // whose one map is keyed by strings, with no non-finite numbers, so the only way
        // `to_string` fails is a `Serialize` impl that cannot exist here.
        serde_json::to_string(self).expect("a cursor is plain data and always serializes")
    }

    /// The lower bound of the next `lastmodified >=` clause: two minutes
    /// before the watermark, an hour more on the one run after the instance's
    /// offset changed ([`knobas_source::watermark::since`]).
    ///
    /// # What the caller owes, in full
    ///
    /// Re-delivery here is harmless only if the run satisfies **both** of the
    /// following. Either one alone leaves an idle source oscillating, and the
    /// two fail in different places, so neither substitutes for the other:
    ///
    /// 1. **[`Self::advanced`] is handed the previous watermark and the
    ///    ceiling** in its bounds. Otherwise a re-delivered *older* page drags
    ///    the watermark backwards, or a page edited during the walk carries it
    ///    past edits the walk never saw.
    /// 2. **`advanced` is handed every record in the window, skipped ones
    ///    included** -- see its own contract. A run that passes only what it
    ///    emitted drops the records it recognised out of `seen`, and they come
    ///    back unrecognised next run. The watermark holds perfectly while this
    ///    happens; it is `seen` that oscillates, and the source emits an item
    ///    on every poll forever.
    ///
    /// Condition 2 hides from the obvious test: full-sync-then-idle is stable
    /// under it, because a full sync skips nothing. It takes **one edited page
    /// and then an idle poll** to show.
    pub(crate) fn since(&self, current_offset_secs: i32) -> Option<DateTime<Utc>> {
        watermark::since(self.modified_to, self.tz_offset_secs, current_offset_secs)
    }

    /// Was this exact version of this page already handed to the sink?
    ///
    /// Identity is `(id, version.number)`. A record with **no** version number
    /// is never recognised -- a page whose version Confluence would not report
    /// is re-delivered on every run rather than skipped on a guess, which is
    /// the direction that costs bandwidth instead of losing an edit.
    pub(crate) fn already_delivered(&self, id: &str, number: Option<u64>) -> bool {
        number.is_some_and(|number| {
            watermark::delivered(&self.seen, id, &number)
                || watermark::delivered(&self.seen_lacked, id, &number)
                || self.seen_ahead.get(id) == Some(&number)
        })
    }

    /// The cursor for a run that emitted something.
    ///
    /// # `seen_in_run` is every record the run *saw*, not every one it sent
    ///
    /// The run must pass every `(id, version, when)` it observed inside the
    /// overlap window -- **the ones it skipped as already-delivered just as
    /// much as the ones it pushed to the sink**. `seen` is a record of what the
    /// *window* contained, not of what crossed the SPI, and the two differ on
    /// exactly the items that make an idle poll idle.
    ///
    /// This is why the parameter is not called `delivered`.
    ///
    /// `seen_in_run.comments` is the comment walk's share of the window, kept
    /// under [`COMMENT_SEEN_CAP`] rather than the page walk's cap: the two are
    /// filtered and ordered alike and stored as one list, so the envelope's
    /// shape is what it was. `seen_in_run.lacked` is the by-id reads' share
    /// (#3246), kept apart in [`Self::seen_lacked`] under [`LACKED_SEEN_CAP`]
    /// so recently edited index-lacked pages never evict page-walk entries.
    ///
    /// `bounds` carries the previous watermark and the run-start ceiling. The
    /// clamp, and the page walk's floor, order and cap, are
    /// [`knobas_source::watermark::advanced`]'s, shared with Jira; the
    /// comments' share repeats its floor and order here, because a second
    /// call would cut it at the shared cap. `present` is Confluence's own clock
    /// at the run's start: the watermark stops there. The first
    /// [`AHEAD_CAP`](knobas_source::watermark::AHEAD_CAP) future-dated entries
    /// stay in `seen` (#3227); any excess (and future-dated index-lacked pages)
    /// spill into [`Self::seen_ahead`] up to [`AHEAD_OVERFLOW_CAP`] (#3238).
    pub(crate) fn advanced(
        bounds: Bounds,
        present: DateTime<Utc>,
        newest: DateTime<Utc>,
        tz_offset_secs: i32,
        seen_in_run: SeenInRun<'_>,
    ) -> Self {
        let Advanced {
            watermark,
            mut seen,
        } = watermark::advanced::<Cql, Seen>(
            bounds,
            present,
            newest,
            tz_offset_secs,
            seen_in_run.pages,
        );
        // The comments' share: the same band and order, under its own cap.
        // Not a second `watermark::advanced` call, which would cut it at
        // `SEEN_CAP`; that cap is shared with Jira and stays as it is.
        let floor = Cql::floor(
            watermark - chrono::Duration::minutes(watermark::OVERLAP_MINUTES),
            tz_offset_secs,
        );
        let lacked_since = seen_in_run.lacked_since.filter(|&at| at < floor);
        let lacked_floor = lacked_since.map_or(floor, |at| floor.min(at));
        let split_band = |entries: &[Seen], min_stamp: DateTime<Utc>| -> (Vec<Seen>, Vec<Seen>) {
            let mut filtered: Vec<Seen> = entries
                .iter()
                .filter(|s| s.u >= min_stamp)
                .cloned()
                .collect();
            filtered.sort_by(newest_first);
            let split = filtered.partition_point(|s| s.u > present);
            let in_window = filtered.split_off(split);
            (filtered, in_window)
        };

        // Pages dated ahead that `watermark::advanced` had to truncate past `AHEAD_CAP`.
        let (pages_ahead_all, _) = split_band(seen_in_run.pages, floor);
        let pages_ahead_in_seen = seen.partition_point(|s| s.u > present);
        let pages_ahead_overflow = pages_ahead_all.into_iter().skip(watermark::AHEAD_CAP);

        // Those dated ahead come first in either share, and have one cap in `seen`;
        // overflow spills into `seen_ahead` (#3238).
        let (mut comments_ahead, in_window) = split_band(seen_in_run.comments, floor);
        let room = watermark::AHEAD_CAP.saturating_sub(pages_ahead_in_seen);
        let comments_ahead_overflow = if comments_ahead.len() > room {
            comments_ahead.split_off(room)
        } else {
            Vec::new()
        };
        seen.extend(comments_ahead);
        seen.extend(in_window.into_iter().take(COMMENT_SEEN_CAP));
        seen.sort_by(newest_first);

        // Index-lacked pages read by id (#3246), capped apart from `seen`.
        let (lacked_ahead, mut seen_lacked) = split_band(seen_in_run.lacked, lacked_floor);
        let mut seen_lacked_ids = std::collections::HashSet::new();
        seen_lacked.retain(|s| seen_lacked_ids.insert(s.i.clone()));
        seen_lacked.truncate(LACKED_SEEN_CAP);

        // Compact `id -> version` overflow for items dated past `present` (#3238).
        let mut ahead_overflow: Vec<Seen> = pages_ahead_overflow
            .chain(comments_ahead_overflow)
            .chain(lacked_ahead)
            .collect();
        ahead_overflow.sort_by(newest_first);
        let in_seen_ids: std::collections::HashSet<&str> =
            seen.iter().map(|s| s.i.as_str()).collect();
        let mut seen_ahead = AheadSeen::new();
        for entry in ahead_overflow {
            if seen_ahead.len() >= AHEAD_OVERFLOW_CAP {
                break;
            }
            if let Some(number) = entry.n
                && !in_seen_ids.contains(entry.i.as_str())
            {
                seen_ahead.entry(entry.i).or_insert(number);
            }
        }

        Self {
            v: CURSOR_VERSION,
            modified_to: Some(watermark),
            tz_offset_secs,
            seen,
            positions: None,
            scope: None,
            pages: None,
            walked_at: None,
            owed: Pages::new(),
            unswept: false,
            asked_to: None,
            reread_to: None,
            failing_since: FailingSince::new(),
            seen_lacked,
            seen_ahead,
            lacked_since,
            lacked_to: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc(s: &str) -> DateTime<Utc> {
        s.parse().expect("a test timestamp")
    }

    /// A present that every stamp of these tests is before, but for the ones that
    /// are about it.
    const LATER: DateTime<Utc> = DateTime::<Utc>::MAX_UTC;

    /// Comments dated ahead leave the comments of the window their cap, and share
    /// the one of the pages dated ahead (#3227).
    #[test]
    fn a_comment_dated_ahead_counts_against_the_ahead_share() {
        let at = utc("2026-08-22T10:40:00Z");
        let records = |prefix: &str, n: usize, u: DateTime<Utc>| -> Vec<Seen> {
            (0..n)
                .map(|i| Seen {
                    i: format!("{prefix}{i}"),
                    n: Some(1),
                    u,
                })
                .collect()
        };
        let far = utc("2099-01-01T00:00:00Z");
        let pages = records("7", 5, far);
        let mut comments = records("8", watermark::AHEAD_CAP, far);
        comments.extend(records("9", COMMENT_SEEN_CAP, at));
        let cursor = ConfluenceCursor::advanced(
            Bounds::default(),
            at,
            far,
            0,
            SeenInRun {
                pages: &pages,
                comments: &comments,
                ..SeenInRun::default()
            },
        );
        assert_eq!(cursor.modified_to, Some(at));
        let held = |prefix: &str| {
            cursor
                .seen
                .iter()
                .filter(|s| s.i.starts_with(prefix))
                .count()
        };
        assert_eq!(held("7"), 5);
        assert_eq!(held("8"), watermark::AHEAD_CAP - 5);
        assert_eq!(held("9"), COMMENT_SEEN_CAP);
        // #3238: the 5 overflow future-dated comments spill into `seen_ahead`.
        assert_eq!(cursor.seen_ahead.len(), 5);
        assert!(cursor.already_delivered("8999", Some(1)));
    }

    fn seen(id: &str, n: u64, when: &str) -> Seen {
        Seen {
            i: id.to_owned(),
            n: Some(n),
            u: utc(when),
        }
    }

    /// Contract §4.1: the cursor is a versioned JSON envelope, so a later
    /// shape change is detectable -- and an unrecognised version means "full
    /// sync" rather than a parse failure that strands the source.
    #[test]
    fn an_unrecognised_envelope_reads_as_no_cursor() {
        let good = ConfluenceCursor::advanced(
            Bounds::default(),
            LATER,
            utc("2026-08-22T10:40:00Z"),
            7200,
            SeenInRun {
                pages: &[seen("98307", 3, "2026-08-22T10:40:00Z")],
                ..SeenInRun::default()
            },
        );
        let encoded = good.encode();
        // The stored bytes, literally: the shared watermark (#1622) moved the
        // arithmetic and none of the envelope, so no stored cursor re-syncs.
        assert_eq!(
            encoded,
            r#"{"v":5,"modified_to":"2026-08-22T10:40:00Z","tz_offset_secs":7200,"seen":[{"i":"98307","n":3,"u":"2026-08-22T10:40:00Z"}]}"#
        );
        assert_eq!(
            good.clone()
                .with_positions(Positions::from([("98307".to_owned(), 0)]))
                .encode(),
            r#"{"v":5,"modified_to":"2026-08-22T10:40:00Z","tz_offset_secs":7200,"seen":[{"i":"98307","n":3,"u":"2026-08-22T10:40:00Z"}],"positions":{"98307":0}}"#
        );
        assert_eq!(ConfluenceCursor::parse(&encoded), Some(good));
        assert_eq!(ConfluenceCursor::parse("not json"), None);
        assert_eq!(ConfluenceCursor::parse(r#"{"v":99}"#), None);
        // A cursor from before #860's marks is a full sync, which re-indexes.
        let mut old: serde_json::Value = serde_json::from_str(&encoded).unwrap();
        old["v"] = serde_json::json!(1);
        assert_eq!(ConfluenceCursor::parse(&old.to_string()), None);
        // So is one from before #953's positions and looked-up users.
        old["v"] = serde_json::json!(2);
        assert_eq!(ConfluenceCursor::parse(&old.to_string()), None);
        // So is one from before #2435's search text from the blocks: one full
        // sync rebuilds every page's `body_text`.
        old["v"] = serde_json::json!(3);
        assert_eq!(ConfluenceCursor::parse(&old.to_string()), None);
        // So is one from before #2683's `mentions`: one full sync gives every
        // page its list.
        old["v"] = serde_json::json!(4);
        assert_eq!(ConfluenceCursor::parse(&old.to_string()), None);
        // A TeamCity or Jira cursor handed to this adapter is not this
        // adapter's cursor, and reads as a full sync rather than as a position.
        assert_eq!(
            ConfluenceCursor::parse(r#"{"v":1,"updated_to":"2026-08-22T10:40:00Z"}"#),
            None,
            "a cursor with no `tz_offset_secs` is not one this adapter wrote"
        );
    }

    /// The overlap is mandatory, and it is two minutes because the literal has
    /// minute resolution: a query starting *at* the watermark drops every edit
    /// that shares the watermark's minute.
    #[test]
    fn the_next_query_starts_before_the_watermark() {
        let cursor = ConfluenceCursor::advanced(
            Bounds::default(),
            LATER,
            utc("2026-08-22T10:40:00Z"),
            7200,
            SeenInRun::default(),
        );
        assert_eq!(cursor.since(7200), Some(utc("2026-08-22T10:38:00Z")));
        // A source that never delivered anything has no lower bound at all,
        // which is what makes its first run a full sync.
        assert_eq!(ConfluenceCursor::empty(7200).since(7200), None);
    }

    /// After a daylight-saving shift the window widens for exactly one run, so
    /// nothing falls in the seam between the zone the watermark was taken in
    /// and the zone the next query is read in.
    #[test]
    fn a_changed_offset_widens_the_window_for_one_run() {
        let cursor = ConfluenceCursor::advanced(
            Bounds::default(),
            LATER,
            utc("2026-10-25T10:40:00Z"),
            7200,
            SeenInRun::default(),
        );
        assert_eq!(cursor.since(3600), Some(utc("2026-10-25T09:35:00Z")));
        assert!(
            cursor.since(3600).unwrap() < cursor.since(7200).unwrap(),
            "the widened window reaches strictly further back"
        );
    }

    /// Identity is `(id, version)`. Two edits in one second are two versions,
    /// which is the hole a `(id, timestamp)` pair would leave -- and the whole
    /// reason this adapter stores the number.
    #[test]
    fn a_page_is_recognised_by_its_version_not_by_its_timestamp() {
        let cursor = ConfluenceCursor::advanced(
            Bounds::default(),
            LATER,
            utc("2026-08-22T10:40:00Z"),
            7200,
            SeenInRun {
                pages: &[seen("98307", 3, "2026-08-22T10:40:00Z")],
                ..SeenInRun::default()
            },
        );
        assert!(cursor.already_delivered("98307", Some(3)));
        // The same page, edited again inside the same second: a new version,
        // so it is *not* already delivered.
        assert!(!cursor.already_delivered("98307", Some(4)));
        // Another page that happens to be at version 3.
        assert!(!cursor.already_delivered("98999", Some(3)));
        // A record whose version the server would not report is re-delivered
        // rather than skipped on a guess.
        assert!(!cursor.already_delivered("98307", None));
    }

    /// `seen` covers exactly the band the next query returns. Filtering on the
    /// un-truncated watermark instead would drop the records delivered in the
    /// sub-minute tail while the query keeps returning them, and an idle poll
    /// would never settle.
    #[test]
    fn seen_covers_the_band_the_next_query_really_returns() {
        // The watermark is 59 s past a minute boundary, so the query's true
        // lower bound is 10:38:00 -- not 10:38:59.
        let watermark = utc("2026-08-22T10:40:59Z");
        let cursor = ConfluenceCursor::advanced(
            Bounds::default(),
            LATER,
            watermark,
            0,
            SeenInRun {
                pages: &[
                    seen("in-band", 1, "2026-08-22T10:38:30Z"),
                    seen("out-of-band", 1, "2026-08-22T10:37:00Z"),
                ],
                ..SeenInRun::default()
            },
        );
        let ids: Vec<&str> = cursor.seen.iter().map(|s| s.i.as_str()).collect();
        assert_eq!(
            ids,
            vec!["in-band"],
            "a record inside the band the query returns is remembered; one before it is not"
        );
        assert!(cursor.already_delivered("in-band", Some(1)));
    }

    /// A position from before #3184 owes nothing, and one that owes nothing is
    /// written as before.
    #[test]
    fn a_position_that_owes_nothing_keeps_its_bytes() {
        let old = r#"{"v":5,"modified_to":"2026-08-22T10:40:00Z","tz_offset_secs":0,"seen":[],"positions":{},"scope":"","pages":["98307"],"walked_at":"2026-08-22T09:00:00Z"}"#;
        let cursor = ConfluenceCursor::parse(old).unwrap();
        assert!(cursor.owed.is_empty());
        assert_eq!(cursor.encode(), old);
    }

    /// #3224: only a position whose rows wait says so.
    #[test]
    fn a_position_that_owes_no_walk_keeps_its_bytes() {
        let old = r#"{"v":5,"modified_to":"2026-08-22T10:40:00Z","tz_offset_secs":0,"seen":[],"positions":{},"scope":"","pages":["98307"],"walked_at":"2026-08-22T09:00:00Z"}"#;
        let cursor = ConfluenceCursor::parse(old).unwrap();
        assert!(!cursor.unswept);
        assert_eq!(cursor.encode(), old);
        let owes = cursor.with_unswept(true).encode();
        assert!(owes.ends_with(r#","unswept":true}"#), "{owes}");
        assert!(ConfluenceCursor::parse(&owes).unwrap().unswept);
    }

    /// #3260, #3252: a position without `asked_to`, `reread_to`, or
    /// `failing_since` reads as empty and keeps its exact bytes when encoded.
    #[test]
    fn a_position_without_rotation_or_failure_stamps_keeps_its_bytes() {
        let old = r#"{"v":5,"modified_to":"2026-08-22T10:40:00Z","tz_offset_secs":0,"seen":[],"positions":{},"scope":"","pages":["98307"],"walked_at":"2026-08-22T09:00:00Z"}"#;
        let cursor = ConfluenceCursor::parse(old).unwrap();
        assert_eq!(cursor.asked_to, None);
        assert_eq!(cursor.reread_to, None);
        assert!(cursor.failing_since.is_empty());
        assert_eq!(cursor.encode(), old);

        let at = utc("2026-08-15T09:00:00Z");
        let enriched = cursor
            .with_asked_to(Some("109".to_owned()))
            .with_reread_to(Some("108".to_owned()))
            .with_failing_since(FailingSince::from([("98307".to_owned(), at)]));
        let encoded = enriched.encode();
        let parsed = ConfluenceCursor::parse(&encoded).unwrap();
        assert_eq!(parsed, enriched);
    }

    /// #3246: 500+ recently edited index-lacked pages newer than the watermark
    /// keep their own bounded bucket (`seen_lacked`) and never evict the
    /// watermark page from `seen`.
    #[test]
    fn index_lacked_entries_do_not_evict_the_page_walk_window() {
        let watermark = utc("2026-08-22T10:40:00Z");
        let newer = utc("2026-08-22T10:45:00Z");
        let page_at_mark = seen("99999", 3, "2026-08-22T10:40:00Z");
        let lacked: Vec<Seen> = (0..550)
            .map(|i| Seen {
                i: format!("lacked-{i:04}"),
                n: Some(7),
                u: newer,
            })
            .collect();
        let cursor = ConfluenceCursor::advanced(
            Bounds::default(),
            LATER,
            watermark,
            0,
            SeenInRun {
                pages: std::slice::from_ref(&page_at_mark),
                lacked: &lacked,
                ..SeenInRun::default()
            },
        );
        assert_eq!(cursor.seen, vec![page_at_mark]);
        assert_eq!(cursor.seen_lacked.len(), 550);
        assert!(cursor.already_delivered("99999", Some(3)));
        assert!(cursor.already_delivered("lacked-0000", Some(7)));
        assert!(cursor.already_delivered("lacked-0549", Some(7)));
        assert!(!cursor.already_delivered("lacked-0549", Some(8)));
        let parsed = ConfluenceCursor::parse(&cursor.encode()).unwrap();
        assert_eq!(parsed, cursor);
    }

    /// #3238: more than `AHEAD_CAP` (2,000) future-dated items spill into the
    /// compact `seen_ahead` map so every one of them is recognised on the next
    /// run and a version bump is still detected.
    #[test]
    fn more_than_ahead_cap_future_entries_are_remembered_in_seen_ahead() {
        let present = utc("2026-08-22T10:40:00Z");
        let far = utc("2099-01-01T00:00:00Z");
        let total_future = watermark::AHEAD_CAP + 50;
        let mut pages: Vec<Seen> = (0..total_future)
            .map(|i| Seen {
                i: format!("future-{i:04}"),
                n: Some(1),
                u: far + chrono::Duration::seconds(i as i64),
            })
            .collect();
        pages.push(seen("real-mark", 3, "2026-08-22T10:40:00Z"));
        let cursor = ConfluenceCursor::advanced(
            Bounds {
                previous: None,
                ceiling: Some(present),
            },
            present,
            far,
            0,
            SeenInRun {
                pages: &pages,
                ..SeenInRun::default()
            },
        );
        assert_eq!(cursor.modified_to, Some(present));
        assert_eq!(cursor.seen.len(), watermark::AHEAD_CAP + 1);
        assert_eq!(cursor.seen_ahead.len(), 50);
        assert!(cursor.already_delivered("real-mark", Some(3)));
        for i in 0..total_future {
            let id = format!("future-{i:04}");
            assert!(cursor.already_delivered(&id, Some(1)), "missing {id}");
        }
        assert!(!cursor.already_delivered("future-0000", Some(2)));
        let parsed = ConfluenceCursor::parse(&cursor.encode()).unwrap();
        assert_eq!(parsed, cursor);
    }
}
