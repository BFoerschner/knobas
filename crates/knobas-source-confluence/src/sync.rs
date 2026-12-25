//! One incremental (or full) sync run.
//!
//! The shape, and why each part is there:
//!
//! 1. `GET /rest/api/user/current` -- the credential check that a content
//!    search cannot be. A search may be answered anonymously with an empty
//!    result set, and the `page` kind claims `full_sync_exhaustive`, so an
//!    empty run reported `Ok` is the engine's licence to tombstone the whole
//!    mirror. This call is first for that reason, and the live suite pins the
//!    ordering so a later "optimization" cannot quietly remove the guard.
//! 2. **The ceiling probe**: one row, the same scope, `order by lastmodified
//!    desc`. It answers two questions at once -- what the newest page in this
//!    corpus was when the run started (the ceiling), and which UTC offset this
//!    instance renders timestamps in (the zone every CQL literal is read in).
//! 3. Read the cursor. Unreadable or absent ⇒ full sync (contract §4.1).
//!    Taken under another space list ⇒ the same (#2181), and a walk from no
//!    watermark tells the sink it walked the pages whole, so the engine
//!    retires what it did not return: a space taken out of the list (#2186).
//!    That walk reads the search index, so each page the old position names
//!    and the walk did not meet is first read by its id, and one still there
//!    is handed (#3171). Pages of a space taken out are told by a search. Where
//!    one can't be read, or they are more than [`ASKS_BY_ID`], or up to ten
//!    pages the walk met have comments that can't be read, the run says nothing
//!    whole. Where it could hand no page at all for that, it fails. The walk is
//!    made again a day later where rows wait that the position doesn't name
//!    (#3224), and where one from a cursor it can't read skipped a page (#3204).
//!    A backfill sweeps nothing, so the position it returns still owes that
//!    walk where the one it discards did ([`SyncRun::run_anew`], #3142).
//!    A run handed no cursor names no page to check, and over items a removed
//!    source left the engine holds it for any page it would retire (#3232).
//! 4. **The positions sweep** ([`SyncRun::positions_sweep`], incremental runs
//!    only): every page's place among its siblings (#1138). A reorder makes
//!    no new version, so step 5 never sees it. Sent before the walk, so the
//!    places the cursor records are never newer than what the mirror holds.
//!    The same listing shows which pages of the cursor are no longer there
//!    ([`SyncRun::missing`], #3152). Each is read by its id and handed as
//!    deleted once that read says so, from its record in the trash where that
//!    read is a 404. One that answers no record at all makes the run walk
//!    whole, at most once a day, and such a walk hands a page the index lacks
//!    from a read by its id. So do more missing pages than [`ASKS_BY_ID`],
//!    of which none but the owed is asked for (#3224). A page the cursor does
//!    not name is back, and is read again with the moved ones (step 7). One
//!    still there that the listing lacks is handed when it was edited, since no
//!    walk brings it. A page whose read fails is owed, since the mirror may lack
//!    an edit of it, and handed by the first run that reads it (#3184, #3224).
//!    So are those not asked for because that read ended the reads, one not
//!    asked for that has a new comment, and one whose comments can't be read
//!    when it is to be handed live here or in step 7. Only a page the position
//!    names can be owed. A run asks for no more once ten can't be settled, and
//!    counts the owed and the others apart ([`STOP_ASKING_AFTER`]).
//! 5. Query `lastmodified >= watermark − 2 minutes order by created asc, id
//!    asc`, each result asked from the last page read, until one offers no
//!    `_links.next` ([`crate::walk`], #1976).
//! 6. Drop what the overlap re-delivered, complete the comments the server did
//!    not expand, look up the users their mentions name ([`crate::users`]),
//!    push the rest into the sink. A page whose comments can't be read is
//!    skipped, in every kind of run, and owed where the position names it. The
//!    eleventh fails the run (#3204).
//! 7. **The comment walk** ([`SyncRun::comment_walk`]): one more query,
//!    `type = comment` over the same window, whose results are resolved to
//!    the pages they are on and pushed too (#2073). Then the
//!    pages whose swept place differs from the cursor's record, less those
//!    already pushed, are read again whole and pushed, and so are the owed ones
//!    it lists. One that can't be read, or whose comments can't, is skipped and
//!    owed (#3224). So is a page a comment leads to (#3199, #3204). A run handed no
//!    cursor whose page walk met no page
//!    skips this walk (#3182).
//! 8. If nothing was pushed, hand back the cursor byte-identically, or fail
//!    where a whole walk met pages and could hand none (#3224). Otherwise advance
//!    the watermark to `max(previous, min(newest, ceiling))`, the newest being of
//!    the pages handed and of those the walk met and had to skip.
//!
//! # Why the comment walk is a second query and not a wider first one
//!
//! A comment is separate content in Confluence: posting or editing one does
//! not move the page's `lastmodified` (measured on Data Center 9.2.21, #2073).
//! So the page walk -- bounded by a page's own `lastmodified` -- can never
//! reach a comment posted on a page nobody has edited since, which is most
//! pages. The second query is bounded by the *comment's* timestamp instead,
//! and that is the only bound that reaches it
//! (`crate::cql::build_comment_cql`). It asks for every comment in scope,
//! not only the ones naming the account: until #2073 it was a mention walk,
//! and any other comment waited for the next page edit or full sync.
//!
//! It emits the **page**, never the comment: this adapter declares one entity
//! kind, a comment belongs to its page's payload (`crate::KIND_PAGE`), and the
//! thing a person opens from the inbox is the page the discussion is on.
//!
//! **It does not move the watermark.** The two walks share one cursor, and the
//! records the comment walk sees are newer than the page edits the page walk
//! is bounded by -- advancing on a comment posted today would put every page
//! edited yesterday below the next run's lower bound and lose it for good.
//! What the comment walk does contribute is the pages it handed, which the
//! position names (#3171), and its `seen` entries, which is what
//! makes the *next* run skip the same comment and leaves an idle poll idle
//! (battery clause 2). They are capped apart from the page walk's
//! ([`crate::cursor::COMMENT_SEEN_CAP`]): a comment stays in the window until
//! a page edit moves the watermark past it, so a busy discussion would
//! otherwise push the page walk's entries out of a shared cap.
//!
//! # The ceiling, and what it is for (`CONTEXT.md`, *Watermark*)
//!
//! "Its **ceiling** is the newest position the run *witnessed* at its start,
//! which the watermark may never pass within that run."
//!
//! Concretely: a run is not instantaneous. While the walk is paging, somebody
//! edits a page; an `asc` ordering moves it toward the end, so the walk
//! usually reaches it, and its `version.when` is later than anything the run
//! saw at its start. Advancing the watermark to *that* would put the run's
//! whole duration below the next query's lower bound -- so every other edit
//! made during the run, by anyone, would never be offered again. Clamping to
//! the ceiling means the next run re-walks from just before run start.
//!
//! The ceiling is deliberately **witnessed, not clocked**: the newest
//! `lastmodified` the probe saw, not `now()`. A ceiling too low costs a
//! re-fetch; one too high loses work -- and `now()` is guaranteed too high the
//! moment the instance's clock and knobas' disagree.
//!
//! **A page dated in the future witnesses nothing** (#3227). The `Date` of the
//! probe's answer says which dates are not believed, and the newest page before
//! it is asked for ([`SyncRun::run_start`]). A stored position that stands past
//! that clock already, as an earlier build left it, is not resumed from: the run
//! walks every page. That walk counts once it met a page, and then no other is
//! made for this for a day. One follows a day later where more pages were left
//! unread than a run asks for. And a run that finds the position ahead less than a
//! day after any whole walk stores that one is owed, and the first run after that
//! day makes it, wherever the position stands by then. From a position that records
//! no page or no space list, as one from before #3152, the walk has nothing to be
//! compared with. It retires nothing then, stores the names, and is made again a day
//! later.
//!
//! # Why the walk is ordered by `created`
//!
//! The walk pages by offset, and offset paging over a field being edited can
//! *step over* a row: under `order by lastmodified asc`, a page at the front
//! of the order is edited, moves to the end, every row behind it shifts down
//! by one, and the next offset lands one past where it should. The ceiling
//! does not close that: the stepped-over page keeps its old timestamp, so no
//! incremental query reaches it, and a full sync's sweep tombstoned it
//! (#1976). `created`, then `id`, is an order no edit moves, the one the Jira
//! walk moved to in #1623. A deletion still shifts rows;
//! [`crate::walk`] asks each result from the last page read so it cannot
//! hide one. The time bound stays on `lastmodified`, which is what an edit
//! moves.
//!
//! # The two things the cursor layer is owed
//!
//! [`ConfluenceCursor::since`] documents them and this is where they are
//! honoured; they fail in different places, so neither substitutes for the
//! other.
//!
//! * **The previous watermark in [`Bounds`]**, so a re-delivered *older* page
//!   cannot drag the position backwards.
//! * **`seen_in_window` is every record the run saw**, skipped ones included.
//!   A run that reports only what it emitted forgets, every run, whatever it
//!   recognised that run, and an idle poll never settles. The watermark holds
//!   perfectly while that happens, which is why the sequence that shows it is
//!   *one edited page and then an idle poll*, never a full sync and then one.

use chrono::{DateTime, Utc};
use knobas_http::{NextLink, PageWalk, Walked};
use knobas_source::watermark::{Bounds, Cql, MinuteLiteral};
use knobas_source::{Sink, SourceError};

use crate::ConfluenceConfig;
use crate::api::{
    COMMENT_EXPAND, COMMENT_THIN_EXPAND, ConfluenceApi, EXPAND, POSITIONS_EXPAND, SPACE_EXPAND,
};
use crate::cql::{
    Order, build_comment_cql, build_cql, build_ids_cql, build_newest_before_cql,
    build_positions_cql,
};
use crate::cursor::{ConfluenceCursor, FailingSince, Pages, Positions, Seen, SeenInRun};
use crate::map;
use crate::model::RawContent;
use crate::users::Directory;
use crate::walk::{BisectStep, ContentWalk, OffsetBisectWalk, WalkStep, may_break_a_search_page};

/// A stop so a server that keeps handing out `_links.next` cannot spin a run
/// forever. It counts requests, the page walk's asks from further back
/// included (`crate::walk`); at the default page size it is about a quarter
/// of a million pages.
///
/// Reaching it is a **failure**, never a quiet end to the walk. The one kind
/// this adapter emits claims `full_sync_exhaustive: true`, which is the
/// engine's licence to tombstone every row a `cursor: None` run did not
/// return, and since #2186 every row any walk from no watermark did not
/// return (a changed space list, an unreadable cursor, a page gone without a
/// record), less the pages a read by id still found (#3171) -- so a truncated
/// walk reported as `Ok` authorises deleting whatever fell off the end. The
/// walk is `order by created asc`, so what falls off the end is the *most
/// recently created* work: the pages someone is reading today.
///
/// An incremental run gets the same refusal, and unconditionally: it is the
/// only thing that terminates a loop whose other exit is the server's own
/// "there is more".
const MAX_PAGES: u32 = 5_000;

/// How many comments one completion request asks for.
///
/// Larger than the search page size on purpose: comments are small, they are
/// not body-expanded content, and the cap that forces fifty on a search does
/// not apply. A page with a long discussion then costs one request, not four.
const COMMENT_PAGE_SIZE: u32 = 100;

/// How many rows one request of the positions sweep asks for: Data Center
/// 9.2's own cap on a content search that expands no body (it answers
/// `"limit": 200` to a request for 1000, measured for #1138).
const SWEEP_PAGE_SIZE: u32 = 200;

/// How long after a whole walk the next one may be made for a page gone without
/// a record ([`SyncRun::missing`], #3152), for more missing pages than a run
/// asks for, for rows the position no longer names (#3224), or for a position
/// that is past Confluence's present or was on a run that left it alone (#3227).
/// Where the account can't read the trash, every deletion is such a page, and a
/// busy wiki would otherwise walk whole on most runs.
const WALK_AGAIN_AFTER_HOURS: i64 = 24;

/// How long a page may stay persistently refused (`403`) or have failing
/// comments across runs before a whole walk stops holding the sweep for it
/// (#3252).
///
/// Long enough that a temporary permission or server glitch never retires a
/// live page or strips its discussion on the first day, while ensuring that a
/// space the account lost for good neither keeps deleted rows forever nor
/// forces a full walk every day.
pub(crate) const REFUSED_FOR_GOOD_DAYS: i64 = 7;

/// How many pages gone without a record, refused, or failing, a run asks for
/// while their walk is not due ([`SyncRun::missing`], #3152, #3224, #3260).
/// An account that lost sight of a whole wiki would otherwise ask for every
/// page of it, twice, on every run. The owed pages and the others have one
/// each; owed pages are asked for in id order starting behind `asked_to` so
/// ten pages that fail for good never starve the ones behind them (#3260).
///
/// Also how many listed pages whose comments or search record can't be read a
/// run may meet before it fails (#3204, #3234; pages already owed are not
/// counted toward a whole walk's ten, #3260), how many pages a comment leads
/// to (or broken comment search records) may fail with anything but a 404 or
/// 403 before it does ([`SyncRun::comment_walk`], #3204, #3234), how many
/// searches without an answer or failing threads of one re-read may end it
/// ([`SyncRun::reread`], #3260), and how many broken newest records the
/// ceiling probe may step past (#3234). Each is counted by itself.
const STOP_ASKING_AFTER: usize = 10;

/// How many pages the search index lacks a run asks for by their ids before its
/// page walk, and how many after a whole walk (#3224). An index that is rebuilt
/// lacks thousands of live ones, on every run while it lasts. A judgment, not
/// measured: some minutes of requests, one after another.
///
/// What is not asked for never leaves. An ordinary run leaves the question to a
/// whole walk, at most one a day, and such a walk that has pages left is not
/// swept after.
pub(crate) const ASKS_BY_ID: usize = 500;

/// One search and every page `_links.next` leads on to, with the
/// [`MAX_PAGES`] refusal in the one place it lives.
///
/// Every walk in this module but the page walk (the comment walk, the
/// positions sweep, the re-read of moved pages, the search for the space of
/// unmet ones) is this one: the transport's [`PageWalk`] over the
/// [`NextLink`] protocol, which follows the link, refuses one that is not
/// rooted at the instance, and answers the cap. The caller owns the rows;
/// this names what they are when the cap refuses.
struct Walk<'a> {
    walk: PageWalk<NextLink, Fetch<'a>>,
    limit: u32,
    /// What the rows are, for the refusal message ("positions", "comment
    /// results").
    noun: &'a str,
}

/// The search for the first page, then whichever link the page before offered.
type Fetch<'a> = Box<
    dyn FnMut(
            Option<String>,
        ) -> std::pin::Pin<
            Box<
                dyn std::future::Future<Output = Result<crate::model::ContentPage, SourceError>>
                    + Send
                    + 'a,
            >,
        > + Send
        + 'a,
>;

impl<'a> Walk<'a> {
    fn new(
        api: &'a (dyn ConfluenceApi + 'a),
        cql: &'a str,
        limit: u32,
        expand: &'a str,
        noun: &'a str,
    ) -> Self {
        let fetch: Fetch<'a> = Box::new(move |link| {
            Box::pin(async move {
                match link {
                    None => api.search(cql, 0, limit, expand).await,
                    Some(link) => api.follow(&link).await,
                }
            })
        });
        Self {
            walk: PageWalk::new(
                NextLink {
                    product: "Confluence",
                },
                MAX_PAGES,
                fetch,
            ),
            limit,
            noun,
        }
    }

    /// The next page, or `None` once the last one has been handed out.
    ///
    /// The refusal is raised when the walk is about to *follow* a link past
    /// the stop, never as a quiet `None`: a truncated walk reported as
    /// finished is what [`MAX_PAGES`] exists to prevent. Because it is raised
    /// on the call after a page, the caller has handled that page's rows
    /// first.
    async fn next_page(&mut self) -> Result<Option<crate::model::ContentPage>, SourceError> {
        match self.walk.next().await? {
            Walked::Page(page) => Ok(Some(page)),
            Walked::End => Ok(None),
            Walked::Capped => Err(capped(self.noun, self.limit)),
        }
    }
}

/// The [`MAX_PAGES`] refusal, for the walk over `noun` in requests of `limit`.
fn capped(noun: &str, limit: u32) -> SourceError {
    SourceError::protocol(format!(
        "Confluence kept offering another page of {noun} after {MAX_PAGES} requests of \
         {limit}; refusing to report a partial walk as a completed sync. Narrow this source \
         with a space list."
    ))
}

/// The unit of the walk reading: the UI prints "120 of 300 pages".
const PAGES: &str = "pages";

pub(crate) struct SyncRun<'a> {
    pub api: &'a (dyn ConfluenceApi + 'a),
    pub cfg: &'a ConfluenceConfig,
    /// The instance id -- the `EntityRef` namespace (P10), not the adapter
    /// kind.
    pub source_id: &'a str,
    pub base_url: &'a str,
    /// When the run starts, by this machine's clock. It decides when a whole walk
    /// may be repeated (#3152), and it is the present where Confluence's answer
    /// carries no `Date` (#3227). It never decides what leaves the mirror.
    pub now: DateTime<Utc>,
}

/// What the run-start probe witnessed.
///
/// Named for `CONTEXT.md`'s **Watermark** entry -- "the newest position the
/// run *witnessed* at its start" -- rather than for a synonym of its own: this
/// is the module that most needs the glossary's word for the thing, and a
/// second word for it here is how the next reader comes to believe there are
/// two concepts.
struct RunStart {
    /// The newest `version.when` in this source's corpus when the run started,
    /// or `None` for a corpus with no page in it at all.
    ceiling: Option<DateTime<Utc>>,
    /// The UTC offset the instance renders timestamps in -- the zone every CQL
    /// literal will be read back in.
    offset_secs: i32,
    /// Confluence's own clock when it answered the probe, or this machine's
    /// where it doesn't say (#3227). A page dated after it is not believed.
    present: DateTime<Utc>,
}

/// The band of the corpus a walk reads, and the identity it reads it as.
///
/// One type because the four travel together and always will: the comment
/// walk reads the *same* cursor the page walk is bounded by, in the same zone,
/// as the same account -- and a run that passed three of the four would be a
/// second answer to "where is this source up to".
struct Window<'a> {
    /// The lower bound of the `lastmodified >=` clause, or `None` for a full
    /// sync.
    since: Option<DateTime<Utc>>,
    /// The UTC offset every CQL literal in this run is rendered in.
    offset_secs: i32,
    /// The position the run started from, which is what recognises a record
    /// the overlap re-delivered.
    previous: Option<&'a ConfluenceCursor>,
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
    /// (`Source::sync_anew`): what `run(None)` does, but for the position it
    /// returns (#3142). Where a run from `discarded` would have walked the
    /// pages whole, the engine would have retired what it did not return. A
    /// backfill sweeps nothing, so that walk is still owed: the position
    /// records no space list, which matches none, and the next run walks
    /// whole.
    ///
    /// Nor does it hand a page as gone. The position keeps every page the
    /// discarded one named, whatever list that was taken under, and the next
    /// run reads by id those it doesn't find (#3152, #3171). A page whose comments
    /// can't be read is skipped. Where the discarded position named it, it keeps
    /// that name and is owed, and the next run that can read it hands it (#3204).
    ///
    /// One that met no page read nothing, and returns the position it was handed, so
    /// the next run does what it would have done without it (#3227). Over a position
    /// past Confluence's present that does not name the pages under this list, one
    /// that met some is the first of the two walks such a position needs. It records
    /// the list and the names, and owes the walk that is compared with them a day
    /// later.
    ///
    /// Where the backfill's walk missed named pages of the discarded position
    /// while another page's later edit moved the watermark forward (#3196), the
    /// backfill lowers its own comment walk to the discarded lower bound and
    /// records `lacked_since` so the next run still picks up edits or comments
    /// made before the backfill on pages the index lacked.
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
        // First, and not only for the identity: a content search can be
        // answered anonymously with an empty page, and this call cannot. The
        // identity is now read off it too -- a Confluence mention carries a
        // user **key**, and this is the one call that says which key the
        // credential is. The *server's* answer and not the configured
        // `username`, because it is the server that owns the key/name pairing;
        // `test_connection` fills the configuration in from this same call, so
        // the two agree by construction. The answer is checked, not only
        // asked: an anonymous one, or another account's, fails the run
        // (#2705, `crate::identity`).
        let whoami = crate::identity::confirm(self.api, self.cfg).await?;
        // Who each mention key names, asked once per key for the whole run
        // (`crate::users`, #953).
        let mut users = Directory::new(&whoami);

        let witnessed = self.run_start().await?;
        let offset = witnessed.offset_secs;
        // A cursor taken under another space list is no cursor (#2181): the
        // run syncs this list in full, as it does an unreadable one, and so it
        // does from one without a watermark. A position it can read and
        // doesn't resume from still names the pages the mirror holds, and the
        // whole walk is compared with it (below, #3171).
        let scope = crate::cql::scope_key(self.cfg);
        let resumes = |position: &ConfluenceCursor| {
            position.is_under(&scope)
                && ConfluenceCursor::lower_bound(Some(position), offset).is_some()
        };
        let parsed = cursor.as_deref().and_then(ConfluenceCursor::parse);
        // Another list, none recorded, or a cursor this build cannot read: the
        // walk is owed until a run has made it and may be swept after.
        let unresumed = cursor.is_some() && !parsed.as_ref().is_some_and(|p| p.is_under(&scope));
        let (mut previous, mut dropped) = match parsed {
            Some(position) if resumes(&position) => (Some(position), None),
            other => (None, other),
        };
        // The position a backfill discards. The walk is still owed after it
        // where a run from it would have walked whole.
        let discards = discarded.and_then(ConfluenceCursor::parse);
        let still_owed = discarded.is_some() && !discards.as_ref().is_some_and(resumes);
        // A position some page dated in the future took past Confluence's present
        // (#3227). A run from it finds nothing, and what changed since is unread
        // with no bound known. So this one walks whole, where none was made for a
        // day. Where one was, the position is resumed from and stores that a walk is
        // owed (`unswept`): the clock may pass it before the day is over, and
        // nothing would tell any more.
        let stands_ahead = previous
            .as_ref()
            .is_some_and(|held| held.is_ahead(offset, witnessed.present));
        let mut due = stands_ahead
            && previous
                .as_ref()
                .is_some_and(|held| self.walk_is_due(held.walked_at));
        let left_alone = stands_ahead && !due;
        if left_alone && previous.as_ref().is_some_and(|held| !held.unswept) {
            tracing::warn!(
                "confluence: the stored position is later than Confluence's own clock, and a whole \
                 walk was made within the day; another is owed when the day ends"
            );
        }
        if due {
            tracing::warn!(
                "confluence: the stored position is later than Confluence's own clock, so a run \
                 from it would find nothing; walking every page once"
            );
            dropped = previous.take();
        }
        // The positions sweep goes **before** the walk, so the places the
        // cursor records are never newer than the ones the mirror received.
        // Swept after, a drag made once the walk had delivered a page would be
        // recorded as delivered, and that page is not re-read: the mirror
        // would keep the old place for good. Swept before, the same drag only
        // shows up as a difference on the next run, which re-reads the page.
        let mut swept = match &previous {
            Some(held) => Some(self.positions_sweep(held.positions.as_ref(), sink).await?),
            None => None,
        };
        // The pages that listing no longer names (#3152), but for a run that
        // walks whole anyway. One that is gone without a record to hand makes
        // this run walk whole too, and so do too many to ask for, or rows the
        // position no longer names (#3224): it drops its position, as after a
        // changed space list, and the sweep takes what is gone.
        let looked = match (&previous, &swept) {
            (Some(held), Some(listing)) => self.missing(held, listing, offset).await?,
            _ => Looked::At(Missing::default()),
        };
        // The rows swept so far, on which the walk reading counts on.
        let swept_rows = swept.as_ref().map_or(0, |s| s.len() as u64);
        let missing = match looked {
            Looked::At(missing) => missing,
            Looked::OwesTheWholeWalk => {
                due = true;
                dropped = previous.take();
                swept = None;
                Missing::default()
            }
        };
        // The whole walk keeps that position's names and not its watermark: the
        // next one starts at what this run may believe, and so do its comments.
        let was_ahead = dropped
            .as_ref()
            .is_some_and(|position| position.is_ahead(offset, witnessed.present));
        let discards_was_ahead = discards
            .as_ref()
            .is_some_and(|position| position.is_ahead(offset, witnessed.present));
        let stored_mark = dropped.as_ref().and_then(|position| position.modified_to);
        let dropped = dropped.map(|position| {
            if was_ahead {
                position.held_at(witnessed.ceiling.unwrap_or(witnessed.present))
            } else {
                position
            }
        });
        let normal_since = ConfluenceCursor::lower_bound(previous.as_ref(), offset);
        // When a backfill or >500-lacking outage moved the watermark past
        // `lacked_since`, and the listing is no longer >500 lacking, widen this
        // single run's walk back to `lacked_since` so any page that recovered
        // into the index is not passed over (#3196).
        let since = match (
            normal_since,
            previous
                .as_ref()
                .filter(|_| !missing.too_many)
                .and_then(|c| c.lacked_since),
        ) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        let cql = build_cql(self.cfg, since, offset, Order::Ascending);

        let mut emitted: usize = 0;
        // The entity ids this run has already handed to the sink, so the
        // comment walk does not re-deliver a page the page walk just sent --
        // one wasted request and one wasted upsert per commented page on
        // every full sync, otherwise.
        let mut delivered: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        // The pages found gone, and those that wait, count as handed, so the
        // comment walk asks for none of them: it would hand a page live that
        // was just found out of scope, or ask a second time for one that was
        // refused or gone.
        let mut gone = Pages::new();
        delivered.extend(missing.waiting);
        // The pages the position owes, and the ones an item is handed for.
        let mut owed = [&previous, &dropped, &discards]
            .into_iter()
            .flatten()
            .next()
            .map(|position| position.owed.clone())
            .unwrap_or_default();
        // Pages already owed before this run: in a whole walk they do not
        // count toward the page walk's ten so accumulated failures across
        // ordinary runs never wedge every due whole walk (#3260).
        let previously_owed = owed.clone();
        // When persistently refused or thread-failing pages first failed (#3252).
        let mut failing_since = [&previous, &dropped, &discards]
            .into_iter()
            .flatten()
            .next()
            .map(|position| position.failing_since.clone())
            .unwrap_or_default();
        // The ones whose edit a failed read may hide, or that waited behind
        // ten (#3224, #3260).
        owed.extend(missing.owed);
        for id in missing.refused {
            failing_since.entry(id).or_insert(self.now);
        }
        let mut unasked_by_id = missing.unasked;
        let mut last_asked_owed = missing.last_asked_owed;
        let mut last_asked_waiting = missing.last_asked_waiting;
        let mut handed = Pages::new();
        for mut raw in missing.gone {
            let item = self.tombstone(&mut raw, &mut users).await?;
            delivered.insert(raw.content.id.clone());
            gone.insert(raw.content.id.clone());
            sink.item(item).await?;
            emitted += 1;
        }
        // Every record the page walk *saw* in the window -- see the module docs.
        // Skipped ones belong here as much as emitted ones.
        let mut seen_in_window: Vec<Seen> = Vec::new();
        // Pages read by id because the search index lacked them (#3246), kept
        // apart from `seen_in_window` so 500 recently edited unlisted pages
        // never evict the page walk's watermark entries.
        let mut lacked_seen: Vec<Seen> = missing.seen;
        // The comment walk's share of it, kept apart because it is capped
        // apart (`ConfluenceCursor::advanced`).
        let mut comments_seen: Vec<Seen> = missing.comments_seen;
        // The comments each page the page walk sent carried, so the comment
        // walk can tell a comment that went out with its page from one
        // posted after the walk read that page.
        let mut sent_threads: Threads = Threads::new();
        // Seeded from the previous position, so `None` here means neither
        // the run nor the previous cursor carries a stamp. That the new
        // position never falls below the previous one is `Bounds::previous`'s
        // job in `advanced`, which holds it after the ceiling clamp too.
        let mut watermark: Option<DateTime<Utc>> = previous.as_ref().and_then(|c| c.modified_to);
        // Every walked page's place among its siblings. A full sync walks
        // every page, so this is the whole map and it needs no sweep (#1138).
        let mut walked_positions = Positions::new();
        // And every page it walked. On a whole walk these become the pages the
        // position names, with those handed after it.
        let mut walked_pages = Pages::new();

        // Paged so a page leaving the listing cannot hide another
        // (`crate::walk`, #1976).
        let mut walk = ContentWalk::new(self.api, &cql, EXPAND, self.cfg.page_size, MAX_PAGES);
        // The walk reading (#1381): pages got through, over the result's
        // `totalSize` where the API reports one and over nothing otherwise.
        // The latest page's figure wins, so a total that moved under the run
        // is the one drawn; it never reads below `walked`.
        //
        // On an incremental run the sweep's rows come first (#1389): the walk
        // counts on from them, over both totals, so the bar the sweep filled
        // is the one the walk finishes rather than a second one from zero.
        let reading = |walked: u64, of: Option<u64>| {
            (swept_rows + walked, of.map(|n| swept_rows + n.max(walked)))
        };
        let mut walked: u64 = 0;
        let mut of: Option<u64> = None;
        // The pages whose comments or search record can't be read, and how
        // many of them the walk itself met.
        let mut cut_short = Skipped::default();
        let mut not_handed: usize = 0;
        // Counted toward `STOP_ASKING_AFTER` in the page walk: on a whole walk
        // pages already owed before this run are excluded (#3260).
        let mut walk_failures: usize = 0;
        // Whether a broken search slot could not even be identified via thin
        // expand (#3234): owes a whole walk so nothing stays silently missed.
        let mut skipped_unidentified = false;
        let mut first_not_handed: Option<SourceError> = None;
        // Those of the latter no position names: not the one the run resumed from,
        // dropped or discards.
        let mut nameless = Pages::new();
        let names = [&previous, &dropped, &discards]
            .into_iter()
            .flatten()
            .next()
            .and_then(|position| position.pages.as_ref());
        loop {
            let page = match walk.next().await? {
                WalkStep::Page(page) => page,
                WalkStep::Skipped { thin, error } => {
                    if let Some(raw) = thin {
                        let (done, shown_of) = reading(walked, of);
                        sink.walked(done, shown_of, PAGES).await;
                        walked += 1;
                        let version = raw.content.version.as_ref();
                        let number = version.and_then(|v| v.number);
                        let when = version
                            .and_then(|v| v.when.as_deref())
                            .and_then(crate::time::parse_time);
                        if let Some(u) = when {
                            seen_in_window.push(Seen {
                                i: raw.content.id.clone(),
                                n: number,
                                u,
                            });
                        }
                        walked_pages.insert(raw.content.id.clone());
                        if let Some(position) = map::position_of(&raw.raw) {
                            walked_positions.insert(raw.content.id.clone(), position);
                        }
                        if previous
                            .as_ref()
                            .is_some_and(|c| c.already_delivered(&raw.content.id, number))
                        {
                            continue;
                        }
                        let id = raw.content.id;
                        let already_owed = since.is_none() && previously_owed.contains(&id);
                        if !already_owed && walk_failures >= STOP_ASKING_AFTER {
                            cut_short.count(&error);
                            cut_short.warn("confluence: too many pages could not be read whole");
                            return Err(about_the_pages(
                                &error,
                                "more than ten pages could not be read",
                            ));
                        }
                        not_handed += 1;
                        if !already_owed {
                            walk_failures += 1;
                        }
                        cut_short.count(&error);
                        first_not_handed.get_or_insert(error);
                        if let Some(u) = when {
                            watermark = Some(watermark.map_or(u, |w| w.max(u)));
                        }
                        delivered.insert(id.clone());
                        if names.is_some_and(|names| names.contains(&id)) {
                            owed.insert(id);
                        } else {
                            nameless.insert(id);
                        }
                    } else {
                        if walk_failures >= STOP_ASKING_AFTER {
                            cut_short.count(&error);
                            cut_short.warn("confluence: too many pages could not be read whole");
                            return Err(about_the_pages(
                                &error,
                                "more than ten pages could not be read",
                            ));
                        }
                        not_handed += 1;
                        walk_failures += 1;
                        skipped_unidentified = true;
                        cut_short.count(&error);
                        first_not_handed.get_or_insert(error);
                    }
                    continue;
                }
                WalkStep::End => break,
                WalkStep::Capped => return Err(capped("results", self.cfg.page_size)),
            };
            of = page.total_size.or(of);
            for mut raw in page.results {
                let (done, shown_of) = reading(walked, of);
                sink.walked(done, shown_of, PAGES).await;
                walked += 1;
                let version = raw.content.version.as_ref();
                let number = version.and_then(|v| v.number);
                let when = version
                    .and_then(|v| v.when.as_deref())
                    .and_then(crate::time::parse_time);
                if let Some(u) = when {
                    seen_in_window.push(Seen {
                        i: raw.content.id.clone(),
                        n: number,
                        u,
                    });
                }
                walked_pages.insert(raw.content.id.clone());
                if let Some(position) = map::position_of(&raw.raw) {
                    walked_positions.insert(raw.content.id.clone(), position);
                }
                // The overlap exists so nothing is missed; this is what keeps
                // it from also meaning "everything arrives twice".
                if previous
                    .as_ref()
                    .is_some_and(|c| c.already_delivered(&raw.content.id, number))
                {
                    continue;
                }
                let already_owed = since.is_none() && previously_owed.contains(&raw.content.id);
                let item = match self.mapped(&mut raw, &mut users).await {
                    Ok(item) => item,
                    Err(error) if rejects_the_credential(&error) => return Err(error),
                    // #3252: comments have failed persistently for at least
                    // `REFUSED_FOR_GOOD_DAYS` days. On a whole walk, hand the
                    // live page with whatever comments its record carries so
                    // the mirror keeps the page and the sweep can finish.
                    Err(_)
                        if since.is_none()
                            && self.persisted_for_good(&failing_since, &raw.content.id) =>
                    {
                        tracing::warn!(
                            id = %raw.content.id,
                            days = REFUSED_FOR_GOOD_DAYS,
                            "confluence: page comments failed persistently; handing page without \
                             unfetchable comments so the sweep can finish"
                        );
                        self.mapped_without_comments(&mut raw, &mut users).await
                    }
                    // One page's comments must not stop the source: the next run
                    // would meet the same page (#3224, #3204). The page keeps the
                    // name it has, and is owed where it has one, and a whole walk
                    // is not swept after. One without a name gets none: it is back
                    // for the next run, as one read again is (#3199). After a run
                    // handed no cursor the engine sweeps whatever this says, and
                    // asks the reader first where it would retire a kept page
                    // (#3232). Of more than ten the failure is Confluence's and is
                    // to be seen.
                    Err(error) if already_owed || walk_failures < STOP_ASKING_AFTER => {
                        not_handed += 1;
                        if !already_owed {
                            walk_failures += 1;
                        }
                        cut_short.count(&error);
                        first_not_handed.get_or_insert(error);
                        // As a row handed would: it is in `seen`, and owed or back,
                        // so the window may pass it. Without a watermark the next
                        // run would walk whole again.
                        if let Some(u) = when {
                            watermark = Some(watermark.map_or(u, |w| w.max(u)));
                        }
                        let id = raw.content.id;
                        failing_since.entry(id.clone()).or_insert(self.now);
                        delivered.insert(id.clone());
                        if names.is_some_and(|names| names.contains(&id)) {
                            owed.insert(id);
                        } else {
                            nameless.insert(id);
                        }
                        continue;
                    }
                    Err(error) => {
                        cut_short.count(&error);
                        cut_short.warn("confluence: too many pages could not be read whole");
                        return Err(about_the_pages(
                            &error,
                            "the comments of more than ten pages could not be read",
                        ));
                    }
                };
                // Sink failures are never swallowed (SPI doc on `Source::sync`).
                delivered.insert(raw.content.id.clone());
                handed.insert(raw.content.id.clone());
                sent_threads.insert(raw.content.id.clone(), thread(&raw));
                sink.item(item).await?;
                emitted += 1;
                if let Some(u) = when {
                    watermark = Some(watermark.map_or(u, |w| w.max(u)));
                }
            }
        }

        // Once after the last page, so a run that pushes nothing still ends
        // its bar at the end.
        let (done, shown_of) = reading(walked, of);
        sink.walked(done, shown_of, PAGES).await;

        // The pages the listing lacks that were read by id and have something
        // new (#3184), but for those the walk has met since. None moves the
        // watermark: its ceiling is read off the index, and an index that lists
        // no page gives none. Their versions are in `seen_in_window`, which is
        // what keeps the next run from handing them again.
        for mut raw in missing.news {
            let id = raw.content.id.clone();
            if !delivered.insert(id.clone()) {
                continue;
            }
            let item = match self.mapped(&mut raw, &mut users).await {
                Ok(item) => item,
                Err(error) if rejects_the_credential(&error) => return Err(error),
                // Its comments can't be read (#3199, #3224). `seen` has its
                // version by now, so the debt is what brings it.
                Err(error) => {
                    cut_short.count(&error);
                    failing_since.entry(id.clone()).or_insert(self.now);
                    owed.insert(id);
                    continue;
                }
            };
            sent_threads.insert(id.clone(), thread(&raw));
            handed.insert(id);
            sink.item(item).await?;
            emitted += 1;
        }

        // A whole walk read the search index, and the sweep after it retires
        // every page it did not hand. So each page the dropped position named
        // and the index lacks is read by its id, and one Confluence still
        // answers is handed with the rest (#3152, #3171). Compared with what
        // the walk met, not with the listing the run began on: the index may
        // have dropped a page in between. A page that answers neither way is
        // the sweep's to retire.
        let mut unmet: Vec<String> = dropped
            .iter()
            .flat_map(|position| position.pages.iter().flatten())
            .filter(|id| !walked_pages.contains(*id))
            .cloned()
            .collect();
        // Settled here, read or not: the comment index may still name a page
        // that is gone, and the comment walk would hand one out of scope as
        // live, or ask a second time for one read below.
        delivered.extend(unmet.iter().cloned());
        // A walk that met no page is not followed by a sweep (below), so there
        // is nothing to protect, and reading every page of a wiki the account
        // lost sight of would cost as many requests on every run. Nor is a
        // backfill, which compares nothing: what it discards is not dropped.
        let met_nothing = since.is_none() && walked_pages.is_empty();
        if met_nothing {
            unmet.clear();
        }
        // The pages of a space out of the list are told by a search, in groups.
        // Under another list they are most of the unmet. The position of a walk
        // that was not swept after goes on naming them (#3224).
        if !self.cfg.spaces.is_empty() {
            match self.outside_the_list(&unmet).await {
                Ok(elsewhere) => unmet.retain(|id| !elsewhere.contains(id)),
                Err(error) if rejects_the_credential(&error) => return Err(error),
                // It only saves reads, so its failure settles no page.
                Err(error) => tracing::warn!(
                    %error,
                    "confluence: could not ask which pages are in another space; reading them"
                ),
            }
        }
        // Owed pages first, in id order starting behind `asked_to` so a whole
        // walk does not restart at the front of ten pages that fail for good
        // (#3260). Non-owed unmet pages rotate behind `lacked_to` so pages past
        // `ASKS_BY_ID` are not starved across whole walks (#3196).
        let (mut owed_unmet, mut other_unmet): (Vec<String>, Vec<String>) =
            unmet.into_iter().partition(|id| owed.contains(id));
        rotate_after(
            &mut owed_unmet,
            dropped.as_ref().and_then(|p| p.asked_to.as_deref()),
        );
        rotate_after(
            &mut other_unmet,
            dropped.as_ref().and_then(|p| p.lacked_to.as_deref()),
        );
        let mut unmet = owed_unmet;
        unmet.extend(other_unmet);
        if unmet.len() > ASKS_BY_ID {
            unasked_by_id.extend(unmet.iter().skip(ASKS_BY_ID).cloned());
        }
        // Whether a page is left whose read didn't settle it, or that was not
        // asked for, or one a whole walk met and could not hand (#3224). It may be
        // live, so the run is not swept after. An ordinary run never is.
        let mut unsettled = unmet.len() > ASKS_BY_ID || (since.is_none() && not_handed > 0);
        // The pages a read found gone, or out of scope, or refused for good (#3252).
        // Their rows are the sweep's to retire, and they lose their names also
        // where there is none yet, so that the next walk asks for others.
        let mut not_there = Pages::new();
        let mut last_asked_lacked: Option<String> = None;
        for (at, id) in unmet.iter().take(ASKS_BY_ID).enumerate() {
            if owed.contains(id) {
                last_asked_owed = Some(id.clone());
            } else {
                last_asked_lacked = Some(id.clone());
            }
            let read = match self.live_page(id).await? {
                Answer::NotLive => {
                    not_there.insert(id.clone());
                    continue;
                }
                Answer::Refused => {
                    if self.persisted_for_good(&failing_since, id) {
                        tracing::warn!(
                            id,
                            days = REFUSED_FOR_GOOD_DAYS,
                            "confluence: unlisted page refused (403) persistently; retiring it so \
                             the sweep can finish"
                        );
                        not_there.insert(id.clone());
                        continue;
                    }
                    failing_since.entry(id.clone()).or_insert(self.now);
                    None
                }
                Answer::CannotSay => None,
                Answer::Live(mut raw) => match self.mapped(&mut raw, &mut users).await {
                    Ok(item) => Some((raw, item)),
                    Err(error) if rejects_the_credential(&error) => return Err(error),
                    Err(_) if self.persisted_for_good(&failing_since, id) => {
                        tracing::warn!(
                            id,
                            days = REFUSED_FOR_GOOD_DAYS,
                            "confluence: unlisted page comments failed persistently; handing page \
                             without unfetchable comments so the sweep can finish"
                        );
                        let item = self.mapped_without_comments(&mut raw, &mut users).await;
                        Some((raw, item))
                    }
                    Err(_) => {
                        failing_since.entry(id.clone()).or_insert(self.now);
                        None
                    }
                },
            };
            // With no item to hand, only a run that isn't swept after keeps this
            // page. Then the other reads protect nothing either, so the rest are
            // not asked for. But each may have an edit that the new window is
            // past, so each is owed, this one too.
            let Some((raw, item)) = read else {
                last_asked_waiting = Some(id.clone());
                unsettled = true;
                owed.extend(unmet.iter().take(ASKS_BY_ID).skip(at).cloned());
                unasked_by_id.extend(unmet.iter().take(ASKS_BY_ID).skip(at + 1).cloned());
                break;
            };
            if let Some(position) = map::position_of(&raw.raw) {
                walked_positions.insert(id.clone(), position);
            }
            lacked_seen.extend(seen_of(&raw));
            walked_pages.insert(id.clone());
            handed.insert(id.clone());
            sent_threads.insert(id.clone(), thread(&raw));
            sink.item(item).await?;
            emitted += 1;
        }
        if unsettled {
            tracing::warn!(
                unmet = unmet.len(),
                not_handed,
                "confluence: pages could not all be read, so this whole walk says nothing of the \
                 ones it did not hand; it is made again a day later if it is still owed"
            );
        }

        // A walk a lost page cost may meet only older pages, or none. Its
        // position never falls below the watermark of the one it dropped, or
        // the next run's window would open years back. Any walk that met no
        // page keeps it too, so that the comment walk stays bounded. Under
        // another list the old watermark says nothing of the pages met.
        //
        // A walk that met no page was not made, so it keeps the watermark as it
        // was stored, one past Confluence's present included (#3227): it is what
        // tells the next run that the walk is still owed. A comment may have led
        // this one to a page all the same.
        let floor = if met_nothing {
            stored_mark
        } else {
            dropped
                .as_ref()
                .filter(|_| due)
                .and_then(|position| position.modified_to)
        };
        let watermark = watermark.max(floor);

        // A full sync has just delivered every page with its whole
        // discussion, so the comment walk owes it only the `seen` entries the
        // next run's window will hold: it starts where that window will.
        // Unbounded, it would read every comment the wiki ever had.
        let comments_since = since.or_else(|| {
            watermark.and_then(|w| {
                let held = witnessed
                    .ceiling
                    .map_or(w, |ceiling| w.min(ceiling))
                    .min(witnessed.present);
                knobas_source::watermark::since(Some(held), offset, offset)
            })
        });
        // But not the pages it left unread, whose comments may be older than
        // that (#3184), nor pages a backfill missed (#3196). For them it starts
        // where a run from the position would have.
        let backfill_missed_any = discards.as_ref().is_some_and(|d| {
            d.pages
                .iter()
                .flatten()
                .any(|id| !walked_pages.contains(id))
        });
        let effective_lower_bound = |position: &ConfluenceCursor| {
            let normal = ConfluenceCursor::lower_bound(Some(position), offset);
            match (normal, position.lacked_since) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            }
        };
        let dropped_comments_floor = dropped
            .as_ref()
            .filter(|_| unsettled)
            .and_then(effective_lower_bound);
        let backfill_comments_floor = discards
            .as_ref()
            .filter(|_| backfill_missed_any && !discards_was_ahead)
            .and_then(effective_lower_bound);
        let comments_since = match (dropped_comments_floor, backfill_comments_floor) {
            (Some(a), Some(b)) => comments_since.map(|since| since.min(a).min(b)),
            (Some(a), None) | (None, Some(a)) => comments_since.map(|since| since.min(a)),
            (None, None) => comments_since,
        };
        // But not on a run handed no cursor whose page walk met no page
        // (#3182). The engine sweeps after such a run whatever it says of the
        // walk, and one page a comment led to would have it retire all others.
        // The next run is handed the position this one returns. A backfill is
        // handed no cursor either. It is never swept after, and leaves the
        // comments to that run too.
        let commented = if cursor.is_none() && met_nothing {
            Commented::default()
        } else {
            self.comment_walk(
                &Window {
                    since: comments_since,
                    offset_secs: offset,
                    previous: previous.as_ref(),
                },
                &mut delivered,
                &Settled {
                    position: previous.as_ref().or(dropped.as_ref()),
                    threads: &sent_threads,
                },
                &mut comments_seen,
                &mut users,
                sink,
            )
            .await?
        };
        emitted += commented.handed.len();
        handed.extend(commented.handed.iter().cloned());
        lacked_seen.extend(commented.seen);
        owed.extend(commented.owed);
        // The pages this run asked for and could not read.
        let mut unread = commented.unread;
        // Where the position names no page, nothing tells whether the mirror holds
        // one of those that failed: every row is without a name, and the index may
        // lack the page. So such a walk is not swept after (#3204). One that answered
        // 404 or 403 is left to the sweep, as ever (#3199), and where there are names
        // a page without one is a rare leftover.
        if since.is_none() && commented.failed && names.is_none() {
            unsettled = true;
        }

        // The places among siblings (#1138). A full sync read them off the
        // walk; an incremental run sweeps them, because a reorder makes no
        // new version and no `lastmodified` bound reaches it.
        let mut listed = Pages::new();
        let (positions, reread_to) = match swept {
            None => (
                walked_positions,
                dropped
                    .as_ref()
                    .or(discards.as_ref())
                    .and_then(|position| position.reread_to.clone()),
            ),
            Some(swept) => {
                let known = previous.as_ref().and_then(|c| c.positions.as_ref());
                let named = previous.as_ref().and_then(|c| c.pages.as_ref());
                let start_after = previous.as_ref().and_then(|c| c.reread_to.as_deref());
                let moved = ids_to_reread(known, named, &owed, &swept, &delivered, start_after);
                let reread = self
                    .reread(&moved, &mut delivered, &mut cut_short, &mut users, sink)
                    .await?;
                emitted += reread.pushed.len();
                handed.extend(reread.pushed);
                owed.extend(reread.unread.iter().cloned());
                unread.extend(reread.unread);
                for id in reread.thread_failed {
                    failing_since.entry(id).or_insert(self.now);
                }
                // A page that is back and that the re-read did not find is
                // left out, so the next run asks for it again.
                listed.extend(
                    swept
                        .iter()
                        .map(|(id, _)| id)
                        .filter(|id| named.is_none_or(|named| named.contains(*id)))
                        .cloned(),
                );
                let positions = swept
                    .into_iter()
                    .filter_map(|(id, position)| position.map(|p| (id, p)))
                    .collect();
                (positions, reread.reread_to)
            }
        };
        // The pages the position names, and when they were last walked whole
        // (#3152). After a run that is not swept they are all still in the
        // mirror, so it keeps every name of the position it replaces: a
        // backfill, a walk that met no page, one that left a page unsettled. The
        // last one alone takes out the pages a read found gone, and remembers
        // that their rows still wait for a walk that is swept after (#3224).
        //
        // Nor is one swept after that is made for a position past Confluence's
        // present, where that position does not name the pages to compare it with
        // (#3227): nobody asked for it, and a live page the index lacks now would
        // leave. A backfill over such a position is never swept after. It owes the
        // walk all the same, since no name stands for the rows of pages deleted
        // during the silence. Not under another space list: the reader asked for
        // that walk, and for its sweep.
        let stood = dropped.as_ref().or(discards.as_ref());
        let stood_ahead = was_ahead
            || discards
                .as_ref()
                .is_some_and(|held| held.is_ahead(offset, witnessed.present));
        let names_nothing = stood_ahead
            && stood.is_some_and(|held| {
                held.scope.is_none() || (held.is_under(&scope) && held.pages.is_none())
            });
        if names_nothing && !met_nothing {
            tracing::warn!(
                "confluence: the stored position does not name the pages to compare this whole \
                 walk with, so no page is retired after it; it is made again in a day"
            );
        }
        let unswept = met_nothing || unsettled || names_nothing;
        let replaced = dropped.or(discards);
        let positions = replaced
            .as_ref()
            .filter(|_| met_nothing)
            .and_then(|position| position.positions.clone())
            .unwrap_or(positions);
        // Whether a walk that is swept after is owed: for rows no name stands for,
        // which it takes, or for a position this run left alone past the present.
        // An ordinary run from a position without `pages` that skipped a page may
        // leave the row of one without a name too (#3204). The next position has
        // `pages`, so it says so once.
        let rows_wait = match &replaced {
            _ if since.is_some() => {
                left_alone
                    || skipped_unidentified
                    || previous
                        .as_ref()
                        .is_some_and(|c| c.unswept || (not_handed > 0 && c.pages.is_none()))
            }
            Some(position) if unswept || discarded.is_some() => {
                // A position without a list or without names owes this walk and
                // may lack the name of a row (#3142): none is asked for, so the
                // next walk has to be swept after.
                let may_lack_names = position.scope.is_none() || position.pages.is_none();
                // Nor may the silence of a position past the present end with
                // pages this walk did not ask for (#3227): what changed on them
                // meanwhile is older than the new window.
                let left_unread = was_ahead && unmet.len() > ASKS_BY_ID;
                position.unswept
                    || !not_there.is_empty()
                    || (unsettled && may_lack_names)
                    || left_unread
                    || names_nothing
            }
            // A position this build can't read: the mirror may hold rows that this
            // walk didn't meet, and nothing names them (#3204). Not a run handed
            // no cursor, which the engine swept after or held.
            None => unsettled && cursor.is_some(),
            Some(_) => false,
        };
        let prev_asked_to = replaced.as_ref().and_then(|p| p.asked_to.clone());
        let prev_lacked_to = replaced.as_ref().and_then(|p| p.lacked_to.clone());
        let prev_lacked_since = previous
            .as_ref()
            .or(replaced.as_ref())
            .and_then(|p| p.lacked_since);
        let prev_normal_floor = if was_ahead || discards_was_ahead || stands_ahead {
            None
        } else {
            previous
                .as_ref()
                .or(replaced.as_ref())
                .and_then(|p| ConfluenceCursor::lower_bound(Some(p), offset))
                .map(|at| Cql::floor(at, offset))
        };
        let earliest_prev_floor = match (prev_lacked_since, prev_normal_floor) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        let backfill_still_missed = discarded.is_some()
            && replaced.as_ref().is_some_and(|p| {
                p.pages
                    .iter()
                    .flatten()
                    .any(|id| !walked_pages.contains(id) && !commented.handed.contains(id))
            });
        // Carry forward `seen_lacked` entries for pages that were not asked this
        // run (e.g. missed by a backfill or >500 lacking) so already-delivered
        // versions are not unnecessarily re-handed once checked (#3196, #3246).
        if let Some(prev) = previous.as_ref().or(replaced.as_ref()) {
            for entry in &prev.seen_lacked {
                let carry = if discarded.is_some() {
                    !walked_pages.contains(&entry.i) && !commented.handed.contains(&entry.i)
                } else {
                    unasked_by_id.contains(&entry.i)
                };
                if carry
                    && !gone.contains(&entry.i)
                    && !not_there.contains(&entry.i)
                    && !lacked_seen.iter().any(|s| s.i == entry.i)
                {
                    lacked_seen.push(entry.clone());
                }
            }
        }
        let next_lacked_since = if met_nothing {
            prev_lacked_since
        } else if (discarded.is_some() && backfill_still_missed)
            || (discarded.is_none() && since.is_none() && unmet.len() > ASKS_BY_ID)
            || (since.is_some() && missing.too_many)
        {
            earliest_prev_floor
        } else {
            None
        };
        let prev_failing_since = replaced
            .as_ref()
            .map(|p| p.failing_since.clone())
            .unwrap_or_default();
        let (pages, walked_at) = if since.is_some() {
            // But for the pages that could not be read (#3199). Named, one the
            // mirror never held would be asked for on every run, and could cost a
            // whole walk or stop its sweep, and one that is back would not be
            // read again for it. One the position names keeps its name above.
            listed.extend(delivered.into_iter().filter(|id| !unread.contains(id)));
            listed.extend(missing.kept);
            // Nor for a page the walk skipped that has no name: named, it would
            // not be read again, and `seen` has its version (#3204).
            listed.retain(|id| !gone.contains(id) && !nameless.contains(id));
            (listed, previous.as_ref().and_then(|c| c.walked_at))
        } else {
            let walked_at = match &replaced {
                Some(position) if met_nothing || (discarded.is_some() && !names_nothing) => {
                    position.walked_at
                }
                // Made, though a page was left unsettled: the next one is a day
                // away. So it is after a backfill over a position that named nothing.
                // At once, it would be compared with names off the same index.
                _ => (discarded.is_none() || names_nothing).then_some(self.now),
            };
            walked_pages.retain(|id| !nameless.contains(id));
            if unswept || discarded.is_some() {
                walked_pages.extend(
                    replaced
                        .into_iter()
                        .flat_map(|p| p.pages)
                        .flatten()
                        .filter(|id| !not_there.contains(id)),
                );
            }
            // The page walk didn't meet these, and the next one may not either:
            // unnamed, they would leave with its sweep. Not all of `delivered`,
            // which holds the pages settled above too.
            walked_pages.extend(commented.handed);
            (walked_pages, walked_at)
        };
        owed.retain(|id| !handed.contains(id) && pages.contains(id));
        let asked_to = if discarded.is_some() || met_nothing {
            prev_asked_to
        } else if owed.iter().any(|id| unasked_by_id.contains(id)) {
            last_asked_owed.or(last_asked_waiting)
        } else {
            None
        };
        let lacked_to = if discarded.is_some() || met_nothing {
            prev_lacked_to
        } else if since.is_none() && unmet.len() > ASKS_BY_ID {
            last_asked_lacked.or(prev_lacked_to)
        } else if since.is_some() && missing.too_many {
            previous.as_ref().and_then(|p| p.lacked_to.clone())
        } else {
            None
        };
        if discarded.is_some() || met_nothing {
            for (id, at) in prev_failing_since {
                failing_since.entry(id).or_insert(at);
            }
            failing_since.retain(|id, _| !handed.contains(id) && !gone.contains(id));
        } else {
            failing_since.retain(|id, _| {
                !handed.contains(id)
                    && !gone.contains(id)
                    && !not_there.contains(id)
                    && (owed.contains(id) || nameless.contains(id) || unread.contains(id))
            });
        }
        cut_short.warn("confluence: pages that could not be read whole wait");
        // No list is recorded where the walk is still owed on the next run, which
        // matches none (#3142): after such a backfill, and after a walk that met
        // no page from a position not under this list, or from one unread. One
        // that met a page and is not swept after records it (#3224). Its names
        // may hold pages of a space taken out. An ordinary run reads them by id
        // and hands them gone, and the next whole walk's search tells them. Nor one
        // after a walk that met no page from a position that named nothing: a comment
        // may have led to one, and that would pass for its names (#3227). But a backfill
        // that met pages over such a position records it, though the walk is owed: that
        // has to wait a day, or it would be compared with names off the same index.
        let is_recorded = if met_nothing {
            !(still_owed || unresumed || names_nothing)
        } else {
            !still_owed || names_nothing
        };
        let recorded = is_recorded.then_some(scope);
        let recording = |cursor: ConfluenceCursor| {
            cursor
                .with_positions(positions)
                .with_scope(recorded)
                .with_pages(pages, walked_at)
                .with_owed(owed)
                .with_unswept(rows_wait)
                .with_asked_to(asked_to)
                .with_reread_to(reread_to)
                .with_failing_since(failing_since)
                .with_lacked_to(lacked_to)
                .encode()
        };

        // A walk from no watermark read every page in scope, whatever the
        // engine handed us: say so, so it reconciles the pages this walk did
        // not return (#2186) -- a space taken out of the list among them.
        // Not a walk that met no page: one the comment walk handed would
        // otherwise have the engine sweep all the others. Nor one that left a
        // page unsettled, which may be live.
        if since.is_none() && !unswept {
            sink.walked_whole(crate::KIND_PAGE).await;
        }

        // A whole walk that could hand none of the pages it met stores nothing
        // (below), and would be made again on every run and end well each time: a
        // wiki that syncs nothing and looks healthy (#3224). So it fails. An
        // ordinary run that handed nothing goes on: the rest of the wiki is fine,
        // and failing is what one page must not do (#3204).
        if emitted == 0
            && since.is_none()
            && let Some(error) = first_not_handed
        {
            return Err(about_the_pages(
                &error,
                "the comments of none of the pages could be read",
            ));
        }

        // Nothing happened, but the walk came to be owed (#3227), and the run that
        // sees it is the only one sure to. Nothing else of the position moves.
        if emitted == 0
            && left_alone
            && let Some(held) = previous.as_ref().filter(|held| !held.unswept)
        {
            return Ok(held.clone().with_unswept(true).encode());
        }

        match (emitted, watermark) {
            // Battery clause 2: nothing happened, so the position did not
            // move. Returning the *input string* rather than a re-encoded
            // struct makes that byte-identical by construction. A placed page
            // deleted since stays in the input's `positions` until the next
            // run that delivers something, at the cost of a few bytes. One
            // still waiting in `pages` is read again by each run
            // ([`Self::missing`]). A whole walk hands the pages it meets, or
            // fails above, so one that handed nothing met none, and a cursor it
            // could not resume from, or not read, comes back too. So does the one a
            // backfill discards (#3227): without its watermark the next run would walk
            // whole, and be swept after, sooner than that position allows.
            (0, _) => Ok(cursor
                .or_else(|| discarded.map(str::to_owned))
                .unwrap_or_else(|| recording(ConfluenceCursor::empty(offset)))),
            // Items arrived, but neither they nor the previous cursor carry a
            // readable `version.when`; advancing to anything would be a guess.
            // The places are recorded all the same, or the pages just re-read
            // would be re-read on every run.
            (_, None) => Ok(recording(
                previous.unwrap_or_else(|| ConfluenceCursor::empty(offset)),
            )),
            // The ceiling clamp and the never-backwards floor are the shared
            // watermark's (#1622): an edit made *during* the walk does not
            // carry the position past the run's start, and a ceiling older
            // than the previous watermark (its page deleted, or moved out of
            // the configured spaces) does not drag it back.
            (_, Some(w)) => {
                let bounds = Bounds {
                    previous: previous.as_ref().and_then(|c| c.modified_to).or(floor),
                    ceiling: witnessed.ceiling,
                };
                let dated_ahead = seen_in_window
                    .iter()
                    .chain(&comments_seen)
                    .chain(&lacked_seen)
                    .filter(|s| s.u > witnessed.present)
                    .count();
                if dated_ahead > crate::cursor::TOTAL_AHEAD_CAP {
                    tracing::warn!(
                        dated_ahead,
                        cap = crate::cursor::TOTAL_AHEAD_CAP,
                        "confluence: more pages and comments are dated after Confluence's own \
                         clock than a position remembers, so the rest are read again on every run"
                    );
                }
                Ok(recording(ConfluenceCursor::advanced(
                    bounds,
                    witnessed.present,
                    w,
                    offset,
                    SeenInRun {
                        pages: &seen_in_window,
                        comments: &comments_seen,
                        lacked: &lacked_seen,
                        lacked_since: next_lacked_since,
                    },
                )))
            }
        }
    }

    /// The positions sweep (#1138): every page in scope, with its place among
    /// its siblings (`None` for title order) and nothing else.
    ///
    /// **Why every run reads it.** Moving a page among its siblings changes
    /// `extensions.position` and nothing else on Data Center 9.2: not the
    /// page's version, not its `lastmodified`, not its parent's. No bounded
    /// query reaches it and the instance offers no change feed an ordinary
    /// account may read (`rest/api/audit` is an administrator's). So the
    /// bound on a reorder reaching the Docs tree is one sync interval, and the
    /// price is `ceil(pages / 200)` body-less requests per incremental run.
    ///
    /// **It is the first part of the run's walk reading** (#1389): a reading
    /// of `pages` before each row, over the result's `totalSize` like the
    /// page walk's, so a large space shows the bar moving through the sweep
    /// and not only through the window after it. The page walk counts on
    /// from the rows swept here.
    async fn positions_sweep(
        &self,
        known: Option<&Positions>,
        sink: &mut (dyn Sink + Send),
    ) -> Result<Vec<(String, Option<i64>)>, SourceError> {
        let cql = build_positions_cql(self.cfg);
        let mut swept = Vec::new();
        let mut seen_ids = std::collections::HashSet::new();
        let mut skipped = Skipped::default();
        let mut broken: usize = 0;
        let mut walk = OffsetBisectWalk::new(
            self.api,
            &cql,
            POSITIONS_EXPAND,
            Some(""),
            SWEEP_PAGE_SIZE,
            MAX_PAGES,
        );
        let mut of: Option<u64> = None;
        loop {
            match walk.next().await? {
                BisectStep::Page(page) => {
                    of = page.total_size.or(of);
                    for raw in &page.results {
                        if !seen_ids.insert(raw.content.id.clone()) {
                            continue;
                        }
                        let done = swept.len() as u64;
                        sink.walked(done, of.map(|n| n.max(done)), PAGES).await;
                        swept.push((raw.content.id.clone(), map::position_of(&raw.raw)));
                    }
                }
                BisectStep::Thinned { page, error } => {
                    broken += 1;
                    skipped.count(&error);
                    if broken > STOP_ASKING_AFTER {
                        skipped.warn("confluence: too many pages could not be listed");
                        return Err(about_the_pages(
                            &error,
                            "more than ten pages could not be listed",
                        ));
                    }
                    of = page.total_size.or(of);
                    for raw in &page.results {
                        if !seen_ids.insert(raw.content.id.clone()) {
                            continue;
                        }
                        let done = swept.len() as u64;
                        sink.walked(done, of.map(|n| n.max(done)), PAGES).await;
                        let place = known.and_then(|k| k.get(&raw.content.id).copied());
                        swept.push((raw.content.id.clone(), place));
                    }
                }
                BisectStep::Skipped(error) => {
                    broken += 1;
                    skipped.count(&error);
                    if broken > STOP_ASKING_AFTER {
                        skipped.warn("confluence: too many pages could not be listed");
                        return Err(about_the_pages(
                            &error,
                            "more than ten pages could not be listed",
                        ));
                    }
                }
                BisectStep::End => break,
                BisectStep::Capped => return Err(capped("positions", SWEEP_PAGE_SIZE)),
            }
        }
        skipped.warn("confluence: pages could not be listed with their places");
        Ok(swept)
    }

    /// The pages `held` names and the listing lacks, each read by its id
    /// (#3152).
    ///
    /// **Nothing goes on the listing's word.** It is the search index, which
    /// lags a write and may be rebuilt, and the content endpoint does not lag.
    /// So a page it answers as current is kept, and one it answers out of
    /// scope, or as not current, is gone.
    ///
    /// **A 404** is a page in the trash, one purged, or one out of the
    /// account's sight. The first may still answer its record to a read of
    /// the trash, and the tombstone made from it leaves the row its title and
    /// its text. That second read decides nothing else: whatever it answers
    /// instead, its failure included, leaves the page without a record. One
    /// made from the id alone would blank the row. The sweep after a whole
    /// walk only stamps it, so such a page costs that walk, at most once in
    /// [`WALK_AGAIN_AFTER_HOURS`]. Until then it waits in the position, and
    /// each run asks for it again. A run that has met [`STOP_ASKING_AFTER`] of
    /// them, refused and failed ones included, asks for no more, and the rest wait
    /// too. The owed and the others are counted apart.
    ///
    /// **A page still there** is handed where it has something the mirror lacks
    /// (#3184): the position owes it, or its version is new. No walk brings it,
    /// since the index lacks it.
    ///
    /// **Any other failure** is kept apart from the account, which the run has
    /// just confirmed, and doesn't say the page is gone (#3224). So the page
    /// waits like the ones above, and never makes the whole walk due. Failed,
    /// the run would meet the same page every time. No answer, or one that asks
    /// to wait (429, 502, 503, 504), ends the reads, unless the page was owed
    /// already. A 401 alone fails the run. Such a page is owed, and so are those
    /// behind a read that ended the reads: the mirror may lack an edit of theirs.
    ///
    /// **More than [`ASKS_BY_ID`]** are not asked for, but for the owed. They
    /// wait, and the whole walk is owed for them, at most once a day. So it is
    /// where the position says that one is (`unswept`).
    async fn missing(
        &self,
        held: &ConfluenceCursor,
        listing: &[(String, Option<i64>)],
        offset_secs: i32,
    ) -> Result<Looked, SourceError> {
        // To the minute, as the page walk's query and the next position's window
        // are. Where a previous backfill or >500-lacking outage recorded an
        // earlier `lacked_since`, check back to it so edits/comments made before
        // the watermark moved are not passed over (#3196).
        let normal_since = ConfluenceCursor::lower_bound(Some(held), offset_secs)
            .map(|at| Cql::floor(at, offset_secs));
        let since = match (normal_since, held.lacked_since) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        let mut missing = Missing::default();
        let listed: std::collections::HashSet<&str> =
            listing.iter().map(|(id, _)| id.as_str()).collect();
        let (mut owed_lacking, other_lacking): (Vec<&String>, Vec<&String>) = held
            .pages
            .iter()
            .flatten()
            .filter(|id| !listed.contains(id.as_str()))
            .partition(|id| held.owed.contains(*id));
        let total_lacking = owed_lacking.len() + other_lacking.len();
        let too_many = total_lacking > ASKS_BY_ID;
        missing.too_many = too_many;
        // The whole walk is owed unread: it has reads of its own, and what waits
        // for it has no name to ask for (#3224, #3227).
        if (too_many || held.unswept) && self.walk_is_due(held.walked_at) {
            return Ok(Looked::OwesTheWholeWalk);
        }
        // The owed first (#3184), in id order starting behind `asked_to` so
        // ten pages that fail for good never starve the ones behind them
        // (#3260). The others keep their id order and their own ten.
        rotate_after(&mut owed_lacking, held.asked_to.as_deref());
        let asked = if too_many {
            tracing::warn!(
                lacking = total_lacking,
                "confluence: the search index lacks more pages than a run asks for; keeping them"
            );
            owed_lacking.len().min(ASKS_BY_ID)
        } else {
            total_lacking
        };
        let lacking = owed_lacking.into_iter().chain(other_lacking);
        let mut refused: usize = 0;
        let mut failed: usize = 0;
        let mut ended = false;
        // How many were asked for and wait, of the owed and of the others. Each
        // kind has a ten of its own: failing pages become owed, and ten that fail
        // for good would keep every other missing page from being asked for.
        let mut waits_of = [0_usize; 2];
        for (at, id) in lacking.enumerate() {
            let is_owed = held.owed.contains(id);
            let waits = &mut waits_of[usize::from(!is_owed)];
            // Not asked for: past the limit, behind a read that ended the others'
            // reads, or behind ten of its kind that can't be settled. Up to
            // `ASKS_BY_ID` lacking, any unasked page is owed and `asked_to`
            // advances the next run past what was asked (#3260).
            if at >= asked || (!is_owed && ended) || *waits >= STOP_ASKING_AFTER {
                if at < asked {
                    missing.owed.insert(id.clone());
                }
                missing.unasked.insert(id.clone());
                missing.waiting.insert(id.clone());
                continue;
            }
            if is_owed {
                missing.last_asked_owed = Some(id.clone());
            }
            match self.api.content(id, EXPAND).await {
                Ok(raw) if !is_page(&raw) => {
                    missing.kept.insert(id.clone());
                }
                Ok(raw) if is_current(&raw) && self.in_scope(&raw) => {
                    missing.kept.insert(id.clone());
                    // In the window as a row of the page walk is, skipped or
                    // not, or the next position forgets what this one knows.
                    let seen = seen_of(&raw).filter(|seen| since.is_some_and(|at| seen.u >= at));
                    let edited = seen
                        .as_ref()
                        .is_some_and(|seen| !held.already_delivered(id, seen.n));
                    missing.seen.extend(seen);
                    let mut comment_new = false;
                    if let Some(comments) = raw
                        .content
                        .children
                        .as_ref()
                        .and_then(|c| c.comment.as_ref())
                    {
                        for comment in &comments.results {
                            if let Some(cs) =
                                seen_of(comment).filter(|s| since.is_some_and(|at| s.u >= at))
                            {
                                if !held.already_delivered(&cs.i, cs.n) {
                                    comment_new = true;
                                }
                                missing.comments_seen.push(cs);
                            }
                        }
                    }
                    if edited || comment_new || held.owed.contains(id) {
                        missing.news.push(raw);
                    }
                }
                Ok(raw) => missing.gone.push(raw),
                Err(error) if error.status() == Some(404) => {
                    match self.api.trashed(id, EXPAND).await {
                        Ok(raw) if is_whole_trashed_page(&raw) => missing.gone.push(raw),
                        _ if self.walk_is_due(held.walked_at) => {
                            return Ok(Looked::OwesTheWholeWalk);
                        }
                        _ => {
                            *waits += 1;
                            missing.last_asked_waiting = Some(id.clone());
                            missing.waiting.insert(id.clone());
                            missing.owed.insert(id.clone());
                        }
                    }
                }
                Err(error) if rejects_the_credential(&error) => return Err(error),
                Err(error) => {
                    if error.status() == Some(403) {
                        refused += 1;
                        missing.refused.insert(id.clone());
                    } else {
                        failed += 1;
                    }
                    // A Confluence that doesn't answer, or asks to be left alone,
                    // is not asked for another. If it is gone, the page walk's
                    // search says so. But one page that never answers is owed by
                    // now and asked for first, and must not end the reads of
                    // every run.
                    if got_no_answer(&error) && !is_owed {
                        ended = true;
                    }
                    *waits += 1;
                    missing.last_asked_waiting = Some(id.clone());
                    missing.waiting.insert(id.clone());
                    missing.owed.insert(id.clone());
                }
            }
        }
        if refused + failed > 0 {
            tracing::warn!(
                refused,
                failed,
                "confluence: pages the search index lacks could not be read; keeping them"
            );
        }
        Ok(Looked::At(missing))
    }

    /// Which of `ids` a search says are in a space outside the list (#3171).
    /// Asked after every whole walk under a list that is compared with a
    /// position's names, and not only where the list changed (#3224). Where it
    /// fails, but for a 401, the pages are read by their ids.
    ///
    /// It saves reads and keeps nothing: a page of a space taken out would
    /// otherwise cost a read by id each, body and all. Only a record that
    /// names such a space settles its page. One the search does not answer, as
    /// a page the index lacks, settles nothing and is read.
    async fn outside_the_list(&self, ids: &[String]) -> Result<Pages, SourceError> {
        let mut outside = Pages::new();
        let size = usize::try_from(self.cfg.page_size).unwrap_or(1).max(1);
        for group in ids.chunks(size) {
            let asked: Vec<&str> = group.iter().map(String::as_str).collect();
            let cql = build_ids_cql(&asked);
            let mut walk = Walk::new(
                self.api,
                &cql,
                self.cfg.page_size,
                SPACE_EXPAND,
                "pages asked for by id",
            );
            while let Some(page) = walk.next_page().await? {
                outside.extend(
                    page.results
                        .iter()
                        .filter(|raw| is_page(raw) && raw.raw["space"]["key"].is_string())
                        .filter(|raw| !self.in_scope(raw) && group.contains(&raw.content.id))
                        .map(|raw| raw.content.id.clone()),
                );
            }
        }
        Ok(outside)
    }

    /// Whether Confluence answers the page `id` as current and in scope. A read
    /// that fails says neither, and doesn't fail the run, which would meet the
    /// same page every time (#3224). A 401 does. A 403 is kept distinct so a
    /// page refused for good can eventually retire (#3252).
    async fn live_page(&self, id: &str) -> Result<Answer, SourceError> {
        match self.api.content(id, EXPAND).await {
            Ok(raw) if is_page(&raw) && is_current(&raw) && self.in_scope(&raw) => {
                Ok(Answer::Live(Box::new(raw)))
            }
            Ok(_) => Ok(Answer::NotLive),
            Err(error) if error.status() == Some(404) => Ok(Answer::NotLive),
            Err(error) if rejects_the_credential(&error) => Err(error),
            Err(error) if error.status() == Some(403) => Ok(Answer::Refused),
            Err(_) => Ok(Answer::CannotSay),
        }
    }

    /// Whether `id` has stayed persistently refused or thread-failing for at
    /// least [`REFUSED_FOR_GOOD_DAYS`] days without succeeding (#3252).
    fn persisted_for_good(&self, failing_since: &FailingSince, id: &str) -> bool {
        failing_since.get(id).is_some_and(|&since| {
            since <= self.now && self.now - since >= chrono::Duration::days(REFUSED_FOR_GOOD_DAYS)
        })
    }

    /// Map a live page with whatever comments its record already carries,
    /// without calling `complete()` (#3252). Used only on a whole walk after
    /// comments have failed persistently for [`REFUSED_FOR_GOOD_DAYS`] days so
    /// the live page stays in the mirror and the sweep can finish.
    async fn mapped_without_comments(
        &self,
        raw: &mut RawContent,
        users: &mut Directory,
    ) -> knobas_source::SyncItem {
        users.annotate(self.api, raw).await;
        map::to_sync_item(self.source_id, self.base_url, raw)
    }

    /// Whether what waits for a whole walk may cost one now
    /// ([`WALK_AGAIN_AFTER_HOURS`]). A time later than now is a clock that was
    /// set back, and holds nothing.
    fn walk_is_due(&self, walked_at: Option<DateTime<Utc>>) -> bool {
        walked_at.is_none_or(|at| {
            at > self.now || self.now - at >= chrono::Duration::hours(WALK_AGAIN_AFTER_HOURS)
        })
    }

    /// The tombstone of a page found gone, from the record it last answered.
    /// The comments of one that is not current are the ones that record
    /// carries: they are not asked for. Nor does one that is current wait for
    /// them where they can't be read: it leaves with those it has (#3204).
    async fn tombstone(
        &self,
        raw: &mut RawContent,
        users: &mut Directory,
    ) -> Result<knobas_source::SyncItem, SourceError> {
        if is_current(raw)
            && let Err(error) = self.complete(raw).await
            && rejects_the_credential(&error)
        {
            return Err(error);
        }
        users.annotate(self.api, raw).await;
        let mut item = map::to_sync_item(self.source_id, self.base_url, raw);
        item.deleted = true;
        Ok(item)
    }

    /// Whether the page is in a space this source reads. A space key is
    /// matched without case, so a key typed `eng` that CQL scopes to `ENG` is
    /// not read as gone -- the wrong way, a page wrongly gone is a page
    /// tombstoned.
    fn in_scope(&self, raw: &RawContent) -> bool {
        self.cfg.spaces.is_empty()
            || raw.raw["space"]["key"]
                .as_str()
                .is_some_and(|key| self.cfg.spaces.iter().any(|s| s.eq_ignore_ascii_case(key)))
    }

    /// Read the pages the sweep found moved, back, or owed, again, whole, and
    /// push them. Answers the ones it pushed, and those it or their comments could
    /// not be read (#3199), whatever the failure but a 401 (#3224): an owed page
    /// passes here on every run until it is handed. Such a page is owed where the
    /// position names it. One that is back gets no name, and so is back again for
    /// the next run.
    ///
    /// Through a search by id rather than one request per page: a reorder
    /// renumbers every sibling, so the pages come in groups. They do not move
    /// the watermark -- a reorder is not an edit, and their `version.when` is
    /// as old as it was -- and they are not `seen`, for the same reason.
    ///
    /// **A search that fails fails no run** (#3224): a page whose body doesn't
    /// render is owed, so it would stop the source here. Each page of its group not
    /// read yet is then asked for alone, or the group would fail the same way on
    /// every run and the others never arrive. [`STOP_ASKING_AFTER`] searches
    /// without an answer or failing comment completions end the re-read, and
    /// `reread_to` records where it stopped so the next run starts behind it
    /// (#3260). A page asked for that the search omits is unread (owed where
    /// named, back otherwise).
    async fn reread(
        &self,
        moved: &[&str],
        delivered: &mut std::collections::BTreeSet<String>,
        cut_short: &mut Skipped,
        users: &mut Directory,
        sink: &mut (dyn Sink + Send),
    ) -> Result<Reread, SourceError> {
        let mut reread = Reread::default();
        let mut stops: usize = 0;
        let mut last: Option<String> = None;
        let mut ended_early = false;
        let size = usize::try_from(self.cfg.page_size).unwrap_or(1).max(1);
        let mut queued: std::collections::VecDeque<&[&str]> = moved.chunks(size).collect();
        while let Some(group) = queued.pop_front() {
            if stops >= STOP_ASKING_AFTER {
                let mut any_left = false;
                for id in group.iter().filter(|id| !delivered.contains(**id)) {
                    any_left = true;
                    reread.unread.insert((*id).to_owned());
                }
                if any_left {
                    ended_early = true;
                }
                continue;
            }
            let outcome = self
                .reread_group(
                    group,
                    delivered,
                    cut_short,
                    &mut reread,
                    &mut stops,
                    &mut last,
                    users,
                    sink,
                )
                .await?;
            match outcome {
                GroupOutcome::Finished { stopped_mid_group } => {
                    if stopped_mid_group {
                        ended_early = true;
                    }
                }
                GroupOutcome::Failed(error) => {
                    stops += usize::from(got_no_answer(&error));
                    if let [id] = group {
                        last = Some((*id).to_owned());
                        cut_short.count(&error);
                        reread.unread.insert((*id).to_owned());
                        continue;
                    }
                    // Next, and before the other groups.
                    for alone in group.chunks(1).rev() {
                        if !delivered.contains(alone[0]) {
                            queued.push_front(alone);
                        }
                    }
                }
            }
        }
        if ended_early {
            reread.reread_to = last;
        }
        Ok(reread)
    }

    /// One group of [`Self::reread`]. Answers the failure of its search, if that
    /// failed with anything but a 401.
    #[allow(clippy::too_many_arguments)]
    async fn reread_group(
        &self,
        group: &[&str],
        delivered: &mut std::collections::BTreeSet<String>,
        cut_short: &mut Skipped,
        reread: &mut Reread,
        stops: &mut usize,
        last: &mut Option<String>,
        users: &mut Directory,
        sink: &mut (dyn Sink + Send),
    ) -> Result<GroupOutcome, SourceError> {
        let cql = build_ids_cql(group);
        let mut walk = Walk::new(self.api, &cql, self.cfg.page_size, EXPAND, "re-read pages");
        let mut returned = std::collections::HashSet::new();
        let mut stopped_mid_group = false;
        loop {
            let mut page = match walk.next_page().await {
                Ok(Some(page)) => page,
                Ok(None) => break,
                Err(error) if rejects_the_credential(&error) => return Err(error),
                Err(error) => return Ok(GroupOutcome::Failed(error)),
            };
            // Process rows in `group`'s rotated id order so a comment-failure
            // cap stops deterministically and `reread_to` advances past what
            // was tried (#3260).
            page.results.sort_by_key(|raw| {
                group
                    .iter()
                    .position(|id| *id == raw.content.id)
                    .unwrap_or(usize::MAX)
            });
            for mut raw in page.results {
                if *stops >= STOP_ASKING_AFTER {
                    if !delivered.contains(&raw.content.id) {
                        stopped_mid_group = true;
                        reread.unread.insert(raw.content.id);
                    }
                    continue;
                }
                if !delivered.insert(raw.content.id.clone()) {
                    continue;
                }
                returned.insert(raw.content.id.clone());
                *last = Some(raw.content.id.clone());
                let item = match self.mapped(&mut raw, users).await {
                    Ok(item) => item,
                    Err(error) if rejects_the_credential(&error) => return Err(error),
                    Err(error) => {
                        *stops += 1;
                        cut_short.count(&error);
                        reread.thread_failed.insert(raw.content.id.clone());
                        reread.unread.insert(raw.content.id);
                        continue;
                    }
                };
                sink.item(item).await?;
                reread.pushed.insert(raw.content.id);
            }
            if stopped_mid_group
                || (*stops >= STOP_ASKING_AFTER
                    && group
                        .iter()
                        .any(|id| !returned.contains(*id) && !delivered.contains(*id)))
            {
                stopped_mid_group = true;
                break;
            }
        }
        // Any page asked for that the search did not return (or that wasn't
        // reached before the comment-failure cap) stays unread (#3260).
        for &id in group {
            if !returned.contains(id) && !delivered.contains(id) {
                if !stopped_mid_group && group.len() == 1 {
                    *last = Some(id.to_owned());
                }
                reread.unread.insert(id.to_owned());
            }
        }
        Ok(GroupOutcome::Finished { stopped_mid_group })
    }

    /// The comment walk: every comment created or edited since the cursor,
    /// emitted as the **page** it is on (#2073).
    ///
    /// Answers the pages it pushed, and those with a new comment that counted as
    /// handed already or that it could not read. Where no item was handed for
    /// one, its page is owed. The comment goes into `seen` all the same:
    /// a page edited later can carry the watermark past it, and then no run
    /// would meet it again (#3184).
    ///
    /// The module docs carry why this is a second query and why it must not
    /// move the watermark; the decisions that live here:
    ///
    /// * **`seen` is fed from the comment CQL returned**, and the skip is
    ///   checked against the same identity. That is what makes an idle poll
    ///   idle: the page a comment resolves to keeps its own old
    ///   `version.when` and would fall out of the `seen` window immediately,
    ///   so deduplicating on the *page* would re-emit it on every run for
    ///   ever. Deduplicating on the comment cannot: its timestamp is newer
    ///   than the watermark, so it stays in `seen` exactly as long as the
    ///   query keeps returning it. Those entries go to `comments_seen`, which
    ///   the cursor caps apart from the page walk's, so a run that brought in
    ///   hundreds of comments cannot evict page-walk entries and re-deliver a
    ///   page ([`crate::cursor::COMMENT_SEEN_CAP`]).
    /// * **The page is fetched whole** rather than mapped from the thin
    ///   `COMMENT_EXPAND` record, so a page a comment led to and a page the
    ///   ordinary walk delivered are mapped from the same shape -- and the new
    ///   comment is in the payload where every other comment is.
    /// * **A page the page walk already sent is not sent again**, and a
    ///   comment its copy did not carry -- posted after the walk read the
    ///   page -- is left out of `seen`, so the next run sends the page with
    ///   it. Recorded, the entry would claim a delivery that never happened.
    /// * **A failure of the comment search fails the run**, and is not swallowed
    ///   into a partial success: a source that answered pages and not comments
    ///   would otherwise go quietly deaf to every discussion, and a stuck source
    ///   is the direction a person can see and act on.
    /// * **A failure of one page's read does not**, but for a 401 (#3199, #3204):
    ///   the run would meet the same comment again every time. The page is
    ///   skipped, with its comment in `seen`, and owed where the position names
    ///   it. Where the position doesn't, the listing brings it whole once it
    ///   names it, and the engine asks for one a refresh had brought in. Any
    ///   number may answer 404 or 403, as the pages of a space the account lost
    ///   do. Of other failures ten are skipped ([`STOP_ASKING_AFTER`]), and the
    ///   next fails the run.
    async fn comment_walk(
        &self,
        window: &Window<'_>,
        delivered: &mut std::collections::BTreeSet<String>,
        settled: &Settled<'_>,
        comments_seen: &mut Vec<Seen>,
        users: &mut Directory,
        sink: &mut (dyn Sink + Send),
    ) -> Result<Commented, SourceError> {
        let cql = build_comment_cql(self.cfg, window.since, window.offset_secs);
        let mut commented = Commented::default();
        let mut skipped = Skipped::default();
        // Those of the skipped that did not answer 404 or 403.
        let mut failed: usize = 0;
        let mut walk = OffsetBisectWalk::new(
            self.api,
            &cql,
            COMMENT_EXPAND,
            Some(COMMENT_THIN_EXPAND),
            self.cfg.page_size,
            MAX_PAGES,
        );
        loop {
            let page = match walk.next().await? {
                BisectStep::Page(page) => page,
                BisectStep::Thinned { page, error } => {
                    failed += 1;
                    skipped.count(&error);
                    if failed > STOP_ASKING_AFTER {
                        skipped.warn("confluence: too many pages with a new comment failed");
                        return Err(about_the_pages(
                            &error,
                            "more than ten pages with a new comment could not be read",
                        ));
                    }
                    page
                }
                BisectStep::Skipped(error) => {
                    failed += 1;
                    skipped.count(&error);
                    if failed > STOP_ASKING_AFTER {
                        skipped.warn("confluence: too many pages with a new comment failed");
                        return Err(about_the_pages(
                            &error,
                            "more than ten pages with a new comment could not be read",
                        ));
                    }
                    continue;
                }
                BisectStep::End => break,
                BisectStep::Capped => return Err(capped("comment results", self.cfg.page_size)),
            };
            for raw in &page.results {
                let version = raw.content.version.as_ref();
                let number = version.and_then(|v| v.number);
                let page_id = raw.content.page_it_is_on();
                let missed = page_id
                    .as_ref()
                    .and_then(|p| settled.threads.get(p))
                    .is_some_and(|t| !t.contains(&(raw.content.id.clone(), number)));
                if !missed
                    && let Some(u) = version
                        .and_then(|v| v.when.as_deref())
                        .and_then(crate::time::parse_time)
                {
                    comments_seen.push(Seen {
                        i: raw.content.id.clone(),
                        n: number,
                        u,
                    });
                }
                if window
                    .previous
                    .is_some_and(|c| c.already_delivered(&raw.content.id, number))
                {
                    continue;
                }
                let Some(page_id) = page_id else {
                    continue;
                };
                if !delivered.insert(page_id.clone()) {
                    let known = settled
                        .position
                        .is_some_and(|c| c.already_delivered(&raw.content.id, number));
                    if !known {
                        commented.owed.insert(page_id);
                    }
                    continue;
                }
                let (target, item) = match self.page_and_item(&page_id, users).await {
                    Ok(read) => read,
                    // Whichever of its two requests said it (#3199, #3204).
                    Err(error)
                        if about_one_page(&error)
                            || (!rejects_the_credential(&error) && failed < STOP_ASKING_AFTER) =>
                    {
                        failed += usize::from(!about_one_page(&error));
                        skipped.count(&error);
                        commented.owed.insert(page_id.clone());
                        commented.unread.insert(page_id);
                        continue;
                    }
                    Err(error) if rejects_the_credential(&error) => return Err(error),
                    Err(error) => {
                        skipped.count(&error);
                        skipped.warn("confluence: too many pages with a new comment failed");
                        return Err(about_the_pages(
                            &error,
                            "more than ten pages with a new comment could not be read",
                        ));
                    }
                };
                sink.item(item).await?;
                commented.seen.extend(seen_of(&target));
                commented.handed.insert(page_id);
            }
        }
        skipped.warn("confluence: pages with a new comment could not be read");
        commented.failed = failed > 0;
        Ok(commented)
    }

    /// The page `id` read by its id, with the item it is handed as.
    async fn page_and_item(
        &self,
        id: &str,
        users: &mut Directory,
    ) -> Result<(RawContent, knobas_source::SyncItem), SourceError> {
        let mut page = self.api.content(id, EXPAND).await?;
        let item = self.mapped(&mut page, users).await?;
        Ok((page, item))
    }

    /// **A refresh** (ADR-0031, #2096): the page with content id `id`, read
    /// by id and mapped as a run maps it.
    ///
    /// The same three steps the comment walk takes for the page a comment led
    /// to: `GET /rest/api/content/{id}` with [`EXPAND`], the comments it did
    /// not expand completed, the mentions' users looked up. And the same
    /// identity first, for the reason the run asks it first: a mention is
    /// resolved against the credential's own key, and a read made as nobody
    /// must fail rather than answer a page mapped without one.
    ///
    /// By id and not by CQL, which is what lets it follow a write at once:
    /// the search index lags a write, the content endpoint does not.
    ///
    /// * `404` is [`Gone`](knobas_source::RefreshAnswer::Gone): deleted, in
    ///   the trash, or out of the account's sight, which no run would deliver
    ///   either. The trash is not asked, as a run asks it ([`Self::missing`]):
    ///   the engine only stamps the row, so it needs no record. A page in a
    ///   space this source is not configured for is gone too, and so is a
    ///   record whose status is not `current`, should the endpoint ever
    ///   answer one: a run's `type = page` search answers neither, and a full
    ///   sync would tombstone it.
    /// * A record that is not a page (a blog post, a comment) is
    ///   [`NotOffered`](knobas_source::RefreshAnswer::NotOffered): this
    ///   adapter emits one kind.
    /// * Every other failure is the error, never `Gone`.
    pub(crate) async fn refresh(
        &self,
        id: &str,
    ) -> Result<knobas_source::RefreshAnswer, SourceError> {
        use knobas_source::RefreshAnswer;
        let whoami = crate::identity::confirm(self.api, self.cfg).await?;
        let mut raw = match self.api.content(id, EXPAND).await {
            Ok(raw) => raw,
            Err(error) if error.status() == Some(404) => return Ok(RefreshAnswer::Gone),
            Err(error) => return Err(error),
        };
        if !is_page(&raw) {
            return Ok(RefreshAnswer::NotOffered);
        }
        if !is_current(&raw) || !self.in_scope(&raw) {
            return Ok(RefreshAnswer::Gone);
        }
        let item = self.mapped(&mut raw, &mut Directory::new(&whoami)).await?;
        Ok(RefreshAnswer::Item(item))
    }

    /// One page record as the item every path emits a live page: its comments
    /// completed, its mentions' users looked up, mapped. The page walk, the
    /// re-read of moved pages, the comment walk and the refresh all pass
    /// here, so none can map a page its own way.
    async fn mapped(
        &self,
        raw: &mut RawContent,
        users: &mut Directory,
    ) -> Result<knobas_source::SyncItem, SourceError> {
        self.complete(raw).await?;
        users.annotate(self.api, raw).await;
        Ok(map::to_sync_item(self.source_id, self.base_url, raw))
    }

    /// The run-start probe: the newest page in this source's scope, and the
    /// zone this instance renders timestamps in.
    ///
    /// One row, ordered the other way, over the same scope -- **the same
    /// scope** matters: a ceiling taken from a space this source does not sync
    /// would be a clamp that never binds.
    ///
    /// A corpus with no page in it yields no ceiling and no offset, and the
    /// offset then falls back to [`crate::time::MIN_UTC_OFFSET_SECS`] rather
    /// than to UTC, for the reason that constant gives: guessing the zone high
    /// skips edits permanently, guessing it low only re-reads them. An empty
    /// corpus has nothing to re-read, so the fallback costs nothing at all --
    /// and the moment a page exists, the probe answers.
    ///
    /// **A page dated after Confluence's own clock is no witness** (#3227). Taken
    /// for the ceiling, it would have every later query start there. And its
    /// date may be rendered in another zone than today's, a summer's in winter,
    /// which moves every bound an hour forward and skips edits. So the newest page
    /// before the present is asked for, and gives both. The bound is rendered in
    /// the zone of the last answer, so a second answer in another zone is asked
    /// for once more in its own. With no such page there is no ceiling, the
    /// watermark is held at the present itself
    /// ([`knobas_source::watermark::advanced`]), and the zone is the fallback.
    /// A wiki whose pages are all dated ahead then reads its comments some 12
    /// hours further back than the position remembers them, and hands their
    /// pages on every run. Nothing is lost, and it ends with the first page
    /// dated before the present.
    /// Probe the first readable row of `cql` (`limit = 1`, `expand = version`).
    ///
    /// Starts with `api.probe` at offset `0` to read the server's `Date` header.
    /// If that record breaks the search with a record-level failure (#3234:
    /// parse error, body cap, timeout, or 5xx — never 401/4xx), steps past up
    /// to [`STOP_ASKING_AFTER`] broken slots via `api.search`.
    async fn probe_first(
        &self,
        cql: &str,
    ) -> Result<(crate::model::ContentPage, Option<DateTime<Utc>>), SourceError> {
        match self.api.probe(cql).await {
            Ok(answer) => Ok(answer),
            Err(error) if !may_break_a_search_page(&error) => Err(error),
            Err(first_error) => {
                let mut last_error = first_error;
                for start in 1..=u32::try_from(STOP_ASKING_AFTER).unwrap_or(10) {
                    match self.api.search(cql, start, 1, "version").await {
                        Ok(page) => {
                            tracing::warn!(
                                skipped = start,
                                "confluence: ceiling probe skipped broken newest page(s)"
                            );
                            return Ok((page, None));
                        }
                        Err(error) if !may_break_a_search_page(&error) => return Err(error),
                        Err(error) => last_error = error,
                    }
                }
                Err(about_the_pages(
                    &last_error,
                    "the ceiling probe could not read any of the newest pages",
                ))
            }
        }
    }

    async fn run_start(&self) -> Result<RunStart, SourceError> {
        let newest = build_cql(self.cfg, None, 0, Order::Descending);
        let (page, answered_at) = self.probe_first(&newest).await?;
        let present = answered_at.unwrap_or(self.now);
        let Some((at, zone)) = newest_of(&page) else {
            return Ok(RunStart {
                ceiling: None,
                offset_secs: crate::time::MIN_UTC_OFFSET_SECS,
                present,
            });
        };
        if at <= present {
            return Ok(RunStart {
                ceiling: Some(at),
                offset_secs: zone,
                present,
            });
        }
        let mut believed = None;
        let mut rendered_in = zone;
        for _ in 0..2 {
            let before = build_newest_before_cql(self.cfg, present, rendered_in);
            let (page, _) = self.probe_first(&before).await?;
            let Some((at, zone)) = newest_of(&page) else {
                break;
            };
            if at <= present {
                believed = Some((at, zone));
            }
            if zone == rendered_in {
                break;
            }
            rendered_in = zone;
        }
        if believed.is_none() {
            tracing::warn!(
                "confluence: every page in scope is dated after Confluence's own clock, so pages \
                 with comments of the last day are read again on every run"
            );
        }
        Ok(RunStart {
            ceiling: believed.map(|(at, _)| at),
            offset_secs: believed.map_or(crate::time::MIN_UTC_OFFSET_SECS, |(_, zone)| zone),
            present,
        })
    }

    /// Fill in the comments the search did not expand.
    ///
    /// A container that is **absent** is treated as truncated: a server that
    /// ignored `expand=children.comment.body.storage` must not be read as
    /// "this page has no comments" -- that would silently drop the discussion
    /// out of the search corpus, and Confluence's deep-expand support is
    /// exactly the kind of thing a version bump changes.
    ///
    /// A container that is present and carries a `_links.next` is truncated in
    /// the ordinary sense, and is re-fetched whole rather than continued: the
    /// dedicated endpoint's own paging is simpler than splicing two shapes,
    /// and a page with more than a hundred comments is not the common case.
    async fn complete(&self, raw: &mut RawContent) -> Result<(), SourceError> {
        let truncated = raw
            .content
            .children
            .as_ref()
            .and_then(|c| c.comment.as_ref())
            .is_none_or(crate::model::CommentContainer::truncated);
        if !truncated {
            return Ok(());
        }
        let id = raw.content.id.clone();
        let mut all: Vec<RawContent> = Vec::new();
        let mut start: u32 = 0;
        loop {
            let page = self.api.comments(&id, start, COMMENT_PAGE_SIZE).await?;
            let returned = u32::try_from(page.results.len()).unwrap_or(u32::MAX);
            all.extend(page.results);
            if page.links.next.is_none() || returned == 0 {
                break;
            }
            start += returned;
        }
        raw.set_comments(all);
        Ok(())
    }
}

/// Each page the page walk sent, by id, with the comments its copy carried
/// as `(comment id, version number)`.
type Threads =
    std::collections::BTreeMap<String, std::collections::BTreeSet<(String, Option<u64>)>>;

/// The comments a page's record carries, as [`Threads`] holds them.
fn thread(raw: &RawContent) -> std::collections::BTreeSet<(String, Option<u64>)> {
    raw.content
        .children
        .as_ref()
        .and_then(|c| c.comment.as_ref())
        .map(|c| {
            c.results
                .iter()
                .map(|r| {
                    (
                        r.content.id.clone(),
                        r.content.version.as_ref().and_then(|v| v.number),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// When the one row of a probe was last edited, and the UTC offset that date is
/// rendered in.
fn newest_of(page: &crate::model::ContentPage) -> Option<(DateTime<Utc>, i32)> {
    let version = page.results.first()?.content.version.as_ref()?;
    let when = version.when.as_deref()?;
    Some((
        crate::time::parse_time(when)?,
        crate::time::parse_offset_secs(when)?,
    ))
}

/// What reading the pages the listing lacks came to ([`SyncRun::missing`]).
#[allow(clippy::large_enum_variant)]
enum Looked {
    /// Each of them is settled.
    At(Missing),
    /// One is gone without a record to make a tombstone from, they are more
    /// than a run asks for, or rows wait that no name stands for (#3224). The
    /// whole walk that settles it is due.
    OwesTheWholeWalk,
}

/// What Confluence says of one page read by its id ([`SyncRun::live_page`]).
enum Answer {
    Live(Box<RawContent>),
    /// Gone, or out of scope.
    NotLive,
    /// A 403 refusal (#3252).
    Refused,
    /// Any other failure but a 401, which says neither.
    CannotSay,
}

/// Outcome of one group search in [`SyncRun::reread`].
enum GroupOutcome {
    Finished { stopped_mid_group: bool },
    Failed(SourceError),
}

/// What a run knows of the pages it counts as handed, for the comment walk.
struct Settled<'a> {
    /// The position the run was handed, resumed from or not: a comment it knows
    /// is in the mirror, or its page is owed already.
    position: Option<&'a ConfluenceCursor>,
    /// The comments each page sent so far carried.
    threads: &'a Threads,
}

/// Whether a failed read says the credential is no good, or that there is none.
/// It fails the run at once, where other failed reads by id are skipped or wait
/// (#3224).
fn rejects_the_credential(error: &SourceError) -> bool {
    matches!(
        error,
        SourceError::Unauthorized {
            status: None | Some(401)
        }
    )
}

/// Whether a failed request got no answer, or one that asks to wait (429, 502,
/// 503, 504).
fn got_no_answer(error: &SourceError) -> bool {
    matches!(error, SourceError::Unreachable(_))
        || error
            .status()
            .is_some_and(knobas_http::retry::status_is_transient)
}

/// What a run fails with when too many pages do, one of them with `error`.
///
/// Not `error` itself (#3204). A 403 would have the app ask for the password again
/// and the scheduler stop the source, though the credential is fine, and the words
/// would be about one page. It keeps the status, because a protocol error without
/// one is how the scheduler tells its own limit. No answer stays what it is: the
/// source is tried again later.
fn about_the_pages(error: &SourceError, what: &str) -> SourceError {
    match error {
        SourceError::Unreachable(why) => SourceError::Unreachable(why.clone()),
        _ => SourceError::Protocol {
            status: error.status(),
            message: format!(
                "Confluence answers, but {what}, so this run stores nothing. The log has the \
                 counts."
            ),
        },
    }
}

/// Whether a failed read is about the page it asked for and not about the source
/// (#3199): gone, or refused. The 401 a rejected credential gets is not.
fn about_one_page(error: &SourceError) -> bool {
    matches!(error.status(), Some(403 | 404))
}

/// The pages a run skipped because they or their comments could not be read, for
/// one line in the log.
#[derive(Default)]
struct Skipped {
    gone: usize,
    refused: usize,
    failed: usize,
}

impl Skipped {
    fn count(&mut self, error: &SourceError) {
        match error.status() {
            Some(403) => self.refused += 1,
            Some(404) => self.gone += 1,
            _ => self.failed += 1,
        }
    }

    fn warn(&self, what: &str) {
        if self.gone + self.refused + self.failed > 0 {
            tracing::warn!(
                gone = self.gone,
                refused = self.refused,
                failed = self.failed,
                "{what}"
            );
        }
    }
}

/// What the re-read came to ([`SyncRun::reread`]).
#[derive(Default)]
struct Reread {
    /// The pages it pushed.
    pushed: Pages,
    /// The pages that could not be read, were omitted by the search, or whose
    /// comments could not be read.
    unread: Pages,
    /// Where the re-read stopped before its last page, if it ended early (#3260).
    reread_to: Option<String>,
    /// Pages whose comments failed during the re-read (#3252).
    thread_failed: Pages,
}

/// What the comment walk came to ([`SyncRun::comment_walk`]).
#[derive(Default)]
struct Commented {
    /// The pages it pushed.
    handed: Pages,
    /// Their versions, for a run that reads one by its id while the index lacks
    /// it to know it was handed.
    seen: Vec<Seen>,
    /// The pages with a new comment that counted as handed already, or that
    /// this walk could not read (#3184, #3199). A
    /// page the run did hand is taken out again at its end, and so is one the
    /// new position doesn't name.
    owed: Pages,
    /// The pages whose read failed (#3199, #3204). This read names none of them.
    unread: Pages,
    /// Whether one of them failed with anything but a 404 or 403.
    failed: bool,
}

/// The pages an ordinary run found its listing to lack.
#[derive(Default)]
struct Missing {
    /// Gone, each with the record its tombstone is made from.
    gone: Vec<RawContent>,
    /// Still there.
    kept: Pages,
    /// Those of them with something the mirror lacks, each with its record
    /// (#3184).
    news: Vec<RawContent>,
    /// The versions of those in the run's window.
    seen: Vec<Seen>,
    /// Comment versions witnessed on index-lacked pages read by id (#3196).
    comments_seen: Vec<Seen>,
    /// Whether the listing lacked more than [`ASKS_BY_ID`] pages (#3196).
    too_many: bool,
    /// Gone without a record, until a whole walk is due. Refused, or failing. Or
    /// not asked for: behind ten of these, behind a Confluence that doesn't
    /// answer, or because too many are lacking.
    waiting: Pages,
    /// Those of them whose read failed, waited without a record, or were not
    /// asked for (up to `ASKS_BY_ID` lacking). An edit or deletion on one
    /// would pass unseen, so each is owed (#3224, #3260).
    owed: Pages,
    /// Pages in `lacking` that were not asked for by id (#3260).
    unasked: Pages,
    /// The last owed page asked for by id, if any (#3260).
    last_asked_owed: Option<String>,
    /// The last page asked for by id that waits, if any (#3260).
    last_asked_waiting: Option<String>,
    /// Pages that answered 403 by id (#3252).
    refused: Pages,
}

/// The page's version as the window keeps it. `None` without a readable time.
fn seen_of(raw: &RawContent) -> Option<Seen> {
    let version = raw.content.version.as_ref()?;
    Some(Seen {
        i: raw.content.id.clone(),
        n: version.number,
        u: crate::time::parse_time(version.when.as_deref()?)?,
    })
}

fn is_page(raw: &RawContent) -> bool {
    raw.content.content_type.as_deref() == Some("page")
}

/// A record that names no status is read as current, as the run reads every
/// search row it is handed.
fn is_current(raw: &RawContent) -> bool {
    raw.raw["status"].as_str().is_none_or(|s| s == "current")
}

/// Whether a read of the trash answered what a tombstone can be made from: a
/// page that says it is trashed, with its title and its body. A thinner
/// record would blank the row.
fn is_whole_trashed_page(raw: &RawContent) -> bool {
    is_page(raw)
        && raw.raw["status"] == "trashed"
        && raw
            .content
            .title
            .as_deref()
            .is_some_and(|title| !title.trim().is_empty())
        && raw.raw["body"]["storage"]["value"].is_string()
}

/// Rotate a slice already sorted in id order so it starts strictly behind
/// `after` and wraps round (#3260). An id absent from the slice starts at the
/// next id in order; one at or past the end starts at the front.
fn rotate_after<T: AsRef<str>>(items: &mut [T], after: Option<&str>) {
    if let Some(after) = after {
        let split = items.partition_point(|item| item.as_ref() <= after);
        items.rotate_left(split);
    }
}

/// The swept pages to read again, less the ones this run already delivered
/// fresh: those whose place differs from the one the mirror last received
/// (#1138), and those the position does not name (#3152). One of the latter
/// came back from the trash or into the spaces, perhaps without a new version,
/// so no `lastmodified` bound reaches it. And those the position owes (#3184),
/// whose comment no run meets again. Returned in id order starting behind
/// `after` (#3260).
///
/// With no recorded places at all -- a cursor from before #1138 -- every
/// placed page counts as moved, since nothing says it did not. With no
/// recorded pages (`named`), none counts as back.
fn ids_to_reread<'s>(
    known: Option<&Positions>,
    named: Option<&Pages>,
    owed: &Pages,
    swept: &'s [(String, Option<i64>)],
    delivered: &std::collections::BTreeSet<String>,
    after: Option<&str>,
) -> Vec<&'s str> {
    let mut ids: Vec<&'s str> = swept
        .iter()
        .filter(|(id, position)| {
            let moved = match known {
                Some(known) => known.get(id).copied() != *position,
                None => position.is_some(),
            };
            moved || owed.contains(id) || named.is_some_and(|named| !named.contains(id))
        })
        .map(|(id, _)| id.as_str())
        .filter(|id| !delivered.contains(*id))
        .collect();
    ids.sort_unstable();
    rotate_after(&mut ids, after);
    ids
}

#[cfg(test)]
mod tests {
    use super::*;
    use knobas_source::SyncItem;
    use knobas_source::contract::{VecSink, Walking};
    use serde_json::{Value, json};
    use std::sync::Mutex;

    /// A fake Confluence.
    ///
    /// It answers from a list of pages it holds, honouring the CQL's
    /// `lastmodified >=` bound, its ordering and the limit -- because those
    /// three are what the run's correctness rests on, and a fake that ignored
    /// them would agree with any implementation. It records every call, so the
    /// tests can assert the *order* of them, which is where the anonymous-search
    /// hazard lives.
    ///
    /// It is not a witness for what Confluence does: that is
    /// `tests/live_confluence_seeded.rs` (ADR-0013). It is a witness for what
    /// **this run** does with what a server says.
    struct Fake {
        pages: Mutex<Vec<Value>>,
        /// What `type = comment` answers: comment records carrying the page
        /// they are on in `container`, bounded and ordered by their own
        /// `version.when` the way the page rows are. Empty in every test that
        /// is not about comments, which is how the comment walk stays
        /// invisible to them.
        comment_hits: Mutex<Vec<Value>>,
        /// Comments the search does *not* expand, by content id -- the
        /// completion path's input.
        detached_comments: Mutex<std::collections::BTreeMap<String, Vec<Value>>>,
        calls: Mutex<Vec<String>>,
        /// Set to fail every call, `current_user` included.
        fault: Option<SourceError>,
        /// Set to fail **only** `current_user`, leaving the search answering
        /// normally -- the shape of the server this run's call ordering exists
        /// for: one that reads a content search anonymously and answers it
        /// with an empty page. `fault` cannot express that, because it refuses
        /// the search too, and a run refused by its *search* would end in
        /// `Err` with the identity check deleted.
        identity_fault: Option<SourceError>,
        /// What `user/current` answers when it answers: the account by
        /// default, Confluence's anonymous user object, or another account
        /// (#2705).
        whoami: Value,
        /// Pages whose `version.when` moves forward the moment the walk asks
        /// for its second page -- the mid-run edit the ceiling exists for.
        edit_mid_walk: Mutex<Option<Vec<(&'static str, &'static str)>>>,
        /// Pages deleted the moment the walk asks for its second page.
        delete_mid_walk: Mutex<Option<Vec<&'static str>>>,
        /// Places among siblings that change the moment the comment walk is
        /// asked for: a drag made after the page walk has delivered the page
        /// (#1138).
        reorder_on_comments: Mutex<Option<Vec<(String, i64)>>>,
        /// A comment that lands on a page the moment the comment walk is
        /// asked for: posted after the page walk had read that page.
        comment_on_comments: Mutex<Option<(&'static str, Value)>>,
        /// The users `rest/api/user?key=` knows, by key (#953); any other key
        /// answers `404`.
        users: std::collections::BTreeMap<String, Value>,
        /// Set to fail every user lookup with this instead.
        user_fault: Option<SourceError>,
        /// Answer every search page with the result's `totalSize`, the way a
        /// server that reports one does (#1381).
        reports_total: bool,
        /// Pages the search index leaves out while the content endpoint
        /// answers them: an index that lags, or is being rebuilt.
        unlisted: Mutex<Vec<&'static str>>,
        /// Pages the page walk alone does not meet: the index dropped them
        /// after the positions sweep had listed them.
        lost_by_the_walk: Vec<&'static str>,
        /// The status every read of one page by id fails with.
        content_status: Option<u16>,
        /// Pages whose read by id fails, each with its status.
        content_fails_for: Vec<(&'static str, u16)>,
        /// The page whose read by id gets no answer at all.
        unanswered: Option<&'static str>,
        /// Pages whose thread can't be read, each with its status.
        comments_fail_for: Vec<(&'static str, u16)>,
        /// What the trash answers in place of the page's own record.
        trash: Trash,
        /// The search by ids that asks for spaces alone leaves them out.
        spaces_unsaid: bool,
        /// The status that search fails with.
        id_search_status: Option<u16>,
        /// The status the comment walk's search fails with.
        comment_search_status: Option<u16>,
        /// The `Date` of an answer: after every stamp of these tests but the ones
        /// dated ahead. `None` is a server that sends none.
        answered_at: Option<DateTime<Utc>>,
        /// Pages whose body doesn't render: a search that asks for bodies and would
        /// answer one fails with its status, 0 for no answer, `u16::MAX` for a
        /// protocol error without a status (parse failure / body cap).
        search_breaks_on: Vec<(&'static str, u16)>,
        /// Pages whose expanded comments alone break a search (`children.comment`
        /// in `expand`): thinning to `PAGE_NO_COMMENTS_EXPAND` recovers them (#3234).
        search_breaks_comments_expand_on: Vec<(&'static str, u16)>,
        /// Pages or comments that break ANY search containing them, regardless of
        /// `expand` (#3234).
        search_always_breaks_on: Vec<(&'static str, u16)>,
        /// Records that break a search only when `expand` equals the given string
        /// (e.g. `POSITIONS_EXPAND` or `COMMENT_EXPAND`), so thinning recovers them
        /// (#3234).
        search_breaks_expand_on: Vec<(&'static str, &'static str, u16)>,
        /// Pages the listing names that a search by ids omits (#3260).
        search_omits: Vec<&'static str>,
    }

    /// What a read with `status=trashed` answers (#3152). Which accounts may
    /// read the trash, and how full the record is, no live run has shown.
    enum Trash {
        /// The page's record, if the page is in the trash.
        Reads,
        /// 404, as for an account that may not see the trash.
        Hidden,
        /// The failure with this status.
        Fails(u16),
        /// This record, whatever was asked.
        Answers(Value),
    }

    /// A failure as the client classifies it (`crate::http`).
    /// 0 is no answer; `u16::MAX` is a protocol error without a status
    /// (parse failure or body over the transport cap).
    fn refused_with(status: u16) -> SourceError {
        match status {
            0 => SourceError::Unreachable("connection reset".to_owned()),
            u16::MAX => SourceError::protocol("malformed body or over 32 MiB cap"),
            401 | 403 => SourceError::Unauthorized {
                status: Some(status),
            },
            _ => SourceError::Protocol {
                status: Some(status),
                message: format!("HTTP {status}"),
            },
        }
    }

    fn in_the_trash(page: &Value) -> bool {
        page["status"] == json!("trashed")
    }

    impl Fake {
        fn new(pages: Vec<Value>) -> Self {
            Self {
                pages: Mutex::new(pages),
                comment_hits: Mutex::new(Vec::new()),
                detached_comments: Mutex::new(std::collections::BTreeMap::new()),
                calls: Mutex::new(Vec::new()),
                fault: None,
                identity_fault: None,
                whoami: json!({ "username": "knobas", "userKey": MY_KEY }),
                edit_mid_walk: Mutex::new(None),
                delete_mid_walk: Mutex::new(None),
                reorder_on_comments: Mutex::new(None),
                comment_on_comments: Mutex::new(None),
                users: std::collections::BTreeMap::new(),
                user_fault: None,
                reports_total: false,
                unlisted: Mutex::new(Vec::new()),
                lost_by_the_walk: Vec::new(),
                content_status: None,
                content_fails_for: Vec::new(),
                unanswered: None,
                comments_fail_for: Vec::new(),
                trash: Trash::Reads,
                spaces_unsaid: false,
                id_search_status: None,
                comment_search_status: None,
                answered_at: Some("2026-09-05T00:00:00Z".parse().expect("a time")),
                search_breaks_on: Vec::new(),
                search_breaks_comments_expand_on: Vec::new(),
                search_always_breaks_on: Vec::new(),
                search_breaks_expand_on: Vec::new(),
                search_omits: Vec::new(),
            }
        }

        /// The page envelope, carrying `totalSize` when this fake reports one.
        fn envelope_with_reported_total(
            &self,
            mut page: crate::model::ContentPage,
            cql: &str,
            expand: &str,
        ) -> crate::model::ContentPage {
            if self.reports_total {
                let all = self.matching(cql, expand, 0, usize::MAX).0.len();
                page.total_size = Some(all as u64);
            }
            page
        }

        /// What changes the moment the walk asks for a second page: the
        /// mid-run edit (the page jumps to the end of a `lastmodified` order)
        /// and the mid-run deletion.
        fn between_pages(&self) {
            let mut pages = self.pages.lock().unwrap();
            for (id, when) in self
                .edit_mid_walk
                .lock()
                .unwrap()
                .take()
                .unwrap_or_default()
            {
                for p in pages.iter_mut() {
                    if p["id"] == json!(id) {
                        p["version"]["when"] = json!(when);
                        p["version"]["number"] = json!(99);
                    }
                }
            }
            if let Some(ids) = self.delete_mid_walk.lock().unwrap().take() {
                pages.retain(|p| !ids.iter().any(|id| p["id"] == json!(id)));
            }
        }

        /// The records `type = comment` will answer with.
        fn with_comment_hits(mut self, rows: Vec<Value>) -> Self {
            self.comment_hits = Mutex::new(rows);
            self
        }

        fn calls(&self) -> Vec<String> {
            self.calls.lock().unwrap().clone()
        }

        /// The rows a CQL asks for, ordered and bounded the way the server
        /// would order and bound them.
        ///
        /// `expand` is honoured for the **comment container**, and that is not
        /// decoration: it is the only thing offline that can tell whether the
        /// adapter still asks for the discussion. A fake that answered the
        /// same rows whatever it was asked would agree with an adapter that
        /// had stopped asking, and the cost -- one extra request per page,
        /// every run, for ever -- is invisible in a payload assertion because
        /// the completion path fills the container in either way.
        fn matching(
            &self,
            cql: &str,
            expand: &str,
            start: usize,
            limit: usize,
        ) -> (Vec<Value>, bool) {
            let pages = if is_comment_query(cql) {
                self.comment_hits.lock().unwrap().clone()
            } else {
                self.pages.lock().unwrap().clone()
            };
            let bound = cql
                .split_once("lastmodified >= \"")
                .map(|(_, rest)| rest.split('"').next().unwrap_or_default().to_owned());
            // The probe under a page dated ahead (#3227).
            let before = cql
                .split_once("lastmodified <= \"")
                .map(|(_, rest)| rest.split('"').next().unwrap_or_default().to_owned());
            // The re-read of reordered pages (#1138) names them by id.
            let named: Option<Vec<String>> = cql.split_once("id in (").map(|(_, rest)| {
                rest.split(')')
                    .next()
                    .unwrap_or_default()
                    .split(',')
                    .map(|id| id.trim().to_owned())
                    .collect()
            });
            // A space list, as the server reads it: a row outside it is not
            // answered. A row naming no space (a comment hit) is left in.
            let spaces: Option<Vec<String>> = cql.split_once("space in (").map(|(_, rest)| {
                rest.split(')')
                    .next()
                    .unwrap_or_default()
                    .split(", ")
                    .map(|key| key.trim_matches('"').to_owned())
                    .collect()
            });
            let mut unlisted = self.unlisted.lock().unwrap().clone();
            // The page walk's order, which no other query has.
            if cql.contains("id asc") {
                unlisted.extend(&self.lost_by_the_walk);
            }
            let mut rows: Vec<Value> = pages
                .into_iter()
                // A search answers current content alone.
                .filter(|p| !in_the_trash(p) && !unlisted.iter().any(|id| p["id"] == json!(id)))
                .filter(|p| match (&spaces, p["space"]["key"].as_str()) {
                    (Some(keys), Some(key)) => keys.iter().any(|k| k == key),
                    _ => true,
                })
                .filter(|p| {
                    named
                        .as_ref()
                        .is_none_or(|ids| ids.iter().any(|id| p["id"] == json!(id)))
                })
                .filter(|p| match &bound {
                    // The fake reads the literal as UTC, which is the zone
                    // every timestamp in these tests is written in.
                    Some(literal) => when_of(p) >= format!("{literal}:00Z").replace(' ', "T"),
                    None => true,
                })
                .filter(|p| match &before {
                    Some(literal) => when_of(p) <= format!("{literal}:00Z").replace(' ', "T"),
                    None => true,
                })
                .collect();
            // By what the query orders by, as the server would.
            if cql.contains("order by created") {
                rows.sort_by_key(created_of);
            } else {
                rows.sort_by_key(when_of);
            }
            if cql.contains("desc") {
                rows.reverse();
            }
            let total = rows.len();
            let mut page: Vec<Value> = rows.into_iter().skip(start).take(limit).collect();
            if !expand.contains("children.comment") {
                for row in &mut page {
                    if let Some(object) = row.as_object_mut() {
                        object.remove("children");
                    }
                }
            }
            let more = start + page.len() < total;
            (page, more)
        }
    }

    /// `order by created asc, id asc`: the creation stamp, then the id as
    /// the number it is. A page with no `history` sorts on its id alone.
    fn created_of(page: &Value) -> (String, u64) {
        (
            page["history"]["createdDate"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            page["id"]
                .as_str()
                .and_then(|id| id.parse().ok())
                .unwrap_or_default(),
        )
    }

    fn when_of(page: &Value) -> String {
        page["version"]["when"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    }

    /// One page record, as the server would answer it with the expansions
    /// [`EXPAND`] asks for.
    fn page(id: &str, title: &str, when: &str, number: u64) -> Value {
        json!({
            "id": id,
            "type": "page",
            "title": title,
            "space": { "key": "ENG", "name": "Engineering" },
            "body": { "storage": { "value": format!("<p>{title}</p>"), "representation": "storage" } },
            "version": { "number": number, "when": when, "by": { "username": "knobas" } },
            "ancestors": [{ "id": "1", "title": "Engineering" }],
            "children": { "comment": { "results": [], "size": 0, "_links": {} } },
            "_links": { "webui": format!("/display/ENG/{id}") }
        })
    }

    /// The same, but without the expanded comment container -- what a server
    /// that will not expand that deeply answers.
    fn page_without_comments(id: &str, title: &str, when: &str, number: u64) -> Value {
        let mut p = page(id, title, when, number);
        p.as_object_mut().unwrap().remove("children");
        p
    }

    #[async_trait::async_trait]
    impl ConfluenceApi for Fake {
        async fn current_user(&self) -> Result<crate::model::CurrentUser, SourceError> {
            self.calls.lock().unwrap().push("current_user".to_owned());
            if let Some(fault) = self.identity_fault.as_ref().or(self.fault.as_ref()) {
                return Err(clone_fault(fault));
            }
            Ok(serde_json::from_value(self.whoami.clone()).unwrap())
        }

        async fn search(
            &self,
            cql: &str,
            start: u32,
            limit: u32,
            expand: &str,
        ) -> Result<crate::model::ContentPage, SourceError> {
            // The search that asks where pages are, told apart from the
            // re-read of moved ones, which sends the same CQL for records.
            let places = cql.contains("id in (") && expand == "space";
            let call = if places { "places" } else { "search" };
            self.calls.lock().unwrap().push(format!("{call} {cql}"));
            if places && let Some(status) = self.id_search_status {
                return Err(refused_with(status));
            }
            if start > 0 {
                self.between_pages();
            }
            if let Some(fault) = &self.fault {
                return Err(clone_fault(fault));
            }
            assert!(
                cql.contains("type = page") || is_comment_query(cql),
                "every query this adapter sends is the page walk's or the comment walk's: {cql}"
            );
            if is_comment_query(cql)
                && let Some(status) = self.comment_search_status
            {
                return Err(refused_with(status));
            }
            if is_comment_query(cql)
                && let Some((page_id, comment)) = self.comment_on_comments.lock().unwrap().take()
            {
                a_comment_lands_on(self, page_id, comment);
            }
            if is_comment_query(cql)
                && let Some(places) = self.reorder_on_comments.lock().unwrap().take()
            {
                let mut pages = self.pages.lock().unwrap();
                for (id, position) in places {
                    if let Some(p) = pages.iter_mut().find(|p| p["id"] == json!(id)) {
                        p["extensions"] = json!({ "position": position });
                    }
                }
            }
            let (mut rows, more) = self.matching(cql, expand, start as usize, limit as usize);
            if cql.contains("id in (") && !places && !self.search_omits.is_empty() {
                rows.retain(|p| !self.search_omits.iter().any(|id| p["id"] == json!(id)));
            }
            if let Some((_, status)) = self
                .search_always_breaks_on
                .iter()
                .find(|(id, _)| rows.iter().any(|p| p["id"] == *id))
            {
                return Err(refused_with(*status));
            }
            if let Some((_, _, status)) = self
                .search_breaks_expand_on
                .iter()
                .find(|(id, exp, _)| expand == *exp && rows.iter().any(|p| p["id"] == *id))
            {
                return Err(refused_with(*status));
            }
            if let Some((_, status)) =
                self.search_breaks_comments_expand_on
                    .iter()
                    .find(|(id, _)| {
                        expand.contains("children.comment") && rows.iter().any(|p| p["id"] == *id)
                    })
            {
                return Err(refused_with(*status));
            }
            let breaks = self
                .search_breaks_on
                .iter()
                .find(|(id, _)| expand.contains("body") && rows.iter().any(|p| p["id"] == *id));
            if let Some((_, status)) = breaks {
                return Err(refused_with(*status));
            }
            if places && self.spaces_unsaid {
                for row in &mut rows {
                    row.as_object_mut().unwrap().remove("space");
                }
            }
            let mut page = self.envelope_with_reported_total(
                envelope(
                    rows,
                    more.then(|| next_link(cql, expand, start + limit, limit)),
                ),
                cql,
                expand,
            );
            // Where this result starts and how long it was asked to be, as
            // the server echoes them.
            (page.start, page.limit) = (Some(start), Some(limit));
            Ok(page)
        }

        async fn probe(
            &self,
            cql: &str,
        ) -> Result<(crate::model::ContentPage, Option<DateTime<Utc>>), SourceError> {
            Ok((self.search(cql, 0, 1, "version").await?, self.answered_at))
        }

        async fn follow(
            &self,
            path_and_query: &str,
        ) -> Result<crate::model::ContentPage, SourceError> {
            self.calls
                .lock()
                .unwrap()
                .push(format!("follow {path_and_query}"));
            self.between_pages();
            let (cql, expand, start, limit) = parse_link(path_and_query);
            let (rows, more) = self.matching(&cql, &expand, start, limit);
            let (start, limit) = (
                u32::try_from(start + limit).unwrap_or(u32::MAX),
                u32::try_from(limit).unwrap_or(u32::MAX),
            );
            Ok(self.envelope_with_reported_total(
                envelope(rows, more.then(|| next_link(&cql, &expand, start, limit))),
                &cql,
                &expand,
            ))
        }

        async fn comments(
            &self,
            id: &str,
            _start: u32,
            _limit: u32,
        ) -> Result<crate::model::ContentPage, SourceError> {
            self.calls.lock().unwrap().push(format!("comments {id}"));
            if let Some((_, status)) = self.comments_fail_for.iter().find(|(page, _)| *page == id) {
                return Err(refused_with(*status));
            }
            if self
                .pages
                .lock()
                .unwrap()
                .iter()
                .any(|p| p["id"] == json!(id) && in_the_trash(p))
            {
                return Err(refused_with(404));
            }
            let held = self.detached_comments.lock().unwrap();
            let rows = held.get(id).cloned().unwrap_or_default();
            Ok(envelope(rows, None))
        }

        async fn content(
            &self,
            id: &str,
            expand: &str,
        ) -> Result<crate::model::RawContent, SourceError> {
            self.calls.lock().unwrap().push(format!("content {id}"));
            if let Some(fault) = &self.fault {
                return Err(clone_fault(fault));
            }
            if let Some(status) = self.content_status {
                return Err(refused_with(status));
            }
            if self.unanswered == Some(id) {
                return Err(SourceError::Unreachable("connection reset".to_owned()));
            }
            if let Some((_, status)) = self.content_fails_for.iter().find(|(page, _)| *page == id) {
                return Err(refused_with(*status));
            }
            let pages = self.pages.lock().unwrap().clone();
            let mut row = pages
                .into_iter()
                // The endpoint's `status` defaults to `[current]`.
                .find(|p| p["id"] == json!(id) && !in_the_trash(p))
                .ok_or_else(|| SourceError::Protocol {
                    status: Some(404),
                    message: format!("No content found with id: {id}"),
                })?;
            if !expand.contains("children.comment")
                && let Some(object) = row.as_object_mut()
            {
                object.remove("children");
            }
            Ok(serde_json::from_value(row).expect("the fake holds well-formed records"))
        }

        async fn trashed(
            &self,
            id: &str,
            _expand: &str,
        ) -> Result<crate::model::RawContent, SourceError> {
            self.calls.lock().unwrap().push(format!("trashed {id}"));
            let record = match &self.trash {
                Trash::Hidden => None,
                Trash::Fails(status) => return Err(refused_with(*status)),
                Trash::Answers(record) => Some(record.clone()),
                Trash::Reads => self
                    .pages
                    .lock()
                    .unwrap()
                    .iter()
                    .find(|p| p["id"] == json!(id) && in_the_trash(p))
                    .cloned(),
            };
            let record = record.ok_or_else(|| refused_with(404))?;
            Ok(serde_json::from_value(record).expect("the fake holds well-formed records"))
        }

        async fn user_by_key(&self, key: &str) -> Result<Value, SourceError> {
            self.calls.lock().unwrap().push(format!("user {key}"));
            if let Some(fault) = &self.user_fault {
                return Err(clone_fault(fault));
            }
            self.users.get(key).cloned().ok_or(SourceError::Protocol {
                status: Some(404),
                message: format!("No user found with key: {key}"),
            })
        }
    }

    /// Whether a CQL is the comment walk's, read the way the fake's `search`
    /// has to read it: by the scope only that walk sends.
    fn is_comment_query(cql: &str) -> bool {
        cql.starts_with("type = comment")
    }

    fn clone_fault(fault: &SourceError) -> SourceError {
        match fault {
            SourceError::Unauthorized { status } => SourceError::Unauthorized { status: *status },
            other => SourceError::protocol(other.to_string()),
        }
    }

    fn envelope(rows: Vec<Value>, next: Option<String>) -> crate::model::ContentPage {
        let mut links = serde_json::Map::new();
        if let Some(next) = next {
            links.insert("next".to_owned(), json!(next));
        }
        serde_json::from_value(json!({
            "results": rows,
            "size": 0,
            "_links": Value::Object(links)
        }))
        .expect("the fake builds a well-formed envelope")
    }

    /// The continuation link Confluence builds: its own cql, expand, start and
    /// limit. The expansions ride along, which is what makes the walk's later
    /// pages carry what its first one did.
    fn next_link(cql: &str, expand: &str, start: u32, limit: u32) -> String {
        format!(
            "/rest/api/content/search?cql={}&start={start}&limit={limit}&expand={expand}",
            cql.replace(' ', "%20")
        )
    }

    fn parse_link(link: &str) -> (String, String, usize, usize) {
        let query = link.split_once('?').expect("a link has a query").1;
        let (mut cql, mut expand) = (String::new(), String::new());
        let (mut start, mut limit) = (0usize, 50usize);
        for pair in query.split('&') {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            match key {
                "cql" => cql = value.replace("%20", " "),
                "expand" => expand = value.to_owned(),
                "start" => start = value.parse().unwrap_or(0),
                "limit" => limit = value.parse().unwrap_or(50),
                _ => {}
            }
        }
        (cql, expand, start, limit)
    }

    fn cfg(value: Value) -> ConfluenceConfig {
        ConfluenceConfig::from_json(&value).expect("a valid configuration")
    }

    /// When every run of these tests starts, but for the ones that say.
    fn noon() -> DateTime<Utc> {
        "2026-08-23T12:00:00Z".parse().expect("a time")
    }

    async fn run(
        fake: &Fake,
        cfg: &ConfluenceConfig,
        cursor: Option<String>,
    ) -> Result<(Vec<SyncItem>, String), SourceError> {
        let mut sink = VecSink(Vec::new());
        let next = SyncRun {
            api: fake,
            cfg,
            source_id: "confluence",
            base_url: "http://127.0.0.1:8090",
            now: noon(),
        }
        .run(cursor, &mut sink)
        .await?;
        Ok((sink.0, next))
    }

    fn ids(items: &[SyncItem]) -> Vec<String> {
        items.iter().map(|i| i.entity.key.clone()).collect()
    }

    fn watermark(cursor: &str) -> String {
        serde_json::from_str::<Value>(cursor).unwrap()["modified_to"]
            .as_str()
            .unwrap_or_else(|| panic!("not a cursor this adapter wrote: {cursor}"))
            .to_owned()
    }

    /// The `userKey` this fake's `/rest/api/user/current` reports -- the key
    /// a mention in a body is written with, and the one thing that lets
    /// `body_text` carry a name at all.
    const MY_KEY: &str = "ff8080818f2a1b4c018f2a1c9d0e0001";

    /// A comment in the storage format a Confluence **editor** writes a
    /// mention in: a user link carrying the key and no name anywhere.
    fn mentioning_comment(id: &str, when: &str) -> Value {
        json!({
            "id": id,
            "type": "comment",
            "body": { "storage": { "value": format!(
                "<p><ac:link><ri:user ri:userkey=\"{MY_KEY}\" /></ac:link> can you add the \
                 SLA?</p>"), "representation": "storage" } },
            "version": { "number": 1, "when": when, "by": { "username": "priya" } }
        })
    }

    /// A comment nobody is named in, by `by`, saying `text`.
    fn plain_comment(id: &str, when: &str, number: u64, by: &str, text: &str) -> Value {
        json!({
            "id": id,
            "type": "comment",
            "body": { "storage": { "value": format!("<p>{text}</p>"), "representation": "storage" } },
            "version": { "number": number, "when": when, "by": { "username": by } }
        })
    }

    /// The thin record `type = comment` answers for a comment:
    /// `COMMENT_EXPAND`'s fields and nothing else.
    fn comment_hit(comment: &Value, page_id: &str) -> Value {
        json!({
            "id": comment["id"],
            "type": "comment",
            "container": { "id": page_id, "type": "page" },
            "version": { "number": comment["version"]["number"], "when": comment["version"]["when"] }
        })
    }

    /// Hang `comment` off page `page_id` -- replacing the comment with its id
    /// if the page has one, which is an edit -- and set the comment query's
    /// answer for it. The page's own `version` is left alone: that is what a
    /// comment does to its page on Confluence (#2073).
    fn a_comment_lands_on(fake: &Fake, page_id: &str, comment: Value) {
        let mut pages = fake.pages.lock().unwrap();
        let page = pages
            .iter_mut()
            .find(|p| p["id"] == json!(page_id))
            .expect("the corpus has the page");
        let thread = page["children"]["comment"]["results"]
            .as_array_mut()
            .expect("an expanded thread");
        thread.retain(|c| c["id"] != comment["id"]);
        thread.push(comment.clone());
        let size = thread.len();
        page["children"]["comment"]["size"] = json!(size);
        drop(pages);
        let mut hits = fake.comment_hits.lock().unwrap();
        hits.retain(|h| h["id"] != comment["id"]);
        hits.push(comment_hit(&comment, page_id));
    }

    /// Hang a mentioning comment off the fake's oldest page and register the
    /// comment query's answer for it. Answers the page's id.
    ///
    /// **The oldest page on purpose**: the whole reason the comment walk
    /// exists is that a comment does not move its page's `lastmodified`, so
    /// the page this reaches must be one no incremental page walk would.
    fn a_mention_arrives(fake: &Fake, when: &str) -> String {
        let id = fake.pages.lock().unwrap()[0]["id"]
            .as_str()
            .expect("a page id")
            .to_owned();
        a_comment_lands_on(fake, &id, mentioning_comment("900", when));
        id
    }

    /// The thread of page `id` in an item's payload, as `(author, text)`.
    fn thread_of(items: &[SyncItem], id: &str) -> Vec<(String, String)> {
        let item = items
            .iter()
            .find(|i| i.entity.key == id)
            .unwrap_or_else(|| panic!("page {id} was not delivered: {:?}", ids(items)));
        item.payload["children"]["comment"]["results"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|c| {
                (
                    c["version"]["by"]["username"]
                        .as_str()
                        .unwrap_or_default()
                        .to_owned(),
                    c["body"]["storage"]["value"]
                        .as_str()
                        .unwrap_or_default()
                        .to_owned(),
                )
            })
            .collect()
    }

    fn a_corpus() -> Vec<Value> {
        vec![
            page("100", "On-call handbook", "2026-07-02T00:00:00.000Z", 1),
            page(
                "101",
                "Payments architecture overview",
                "2026-08-11T00:00:00.000Z",
                1,
            ),
            page(
                "102",
                "Ledger reconciliation runbook",
                "2026-08-19T00:00:00.000Z",
                1,
            ),
            page("103", "Standup protocols", "2026-08-21T00:00:00.000Z", 1),
            page(
                "104",
                "SEPA payout retry design",
                "2026-08-22T10:40:00.000Z",
                3,
            ),
        ]
    }

    /// **The anonymous-search hazard.** A content search may be answered
    /// without a credential and answer an empty result set; the `page` kind
    /// claims `full_sync_exhaustive`, so an empty run reported `Ok` is the
    /// engine's licence to tombstone the mirror. The run therefore asks *who
    /// the credential is* first, and that call cannot answer emptily.
    #[tokio::test]
    async fn the_credential_is_checked_before_anything_that_could_answer_emptily() {
        let fake = Fake::new(a_corpus());
        let (_, _) = run(&fake, &cfg(json!({})), None).await.unwrap();
        assert_eq!(
            fake.calls().first().map(String::as_str),
            Some("current_user"),
            "the run's first call must be the one a bad credential cannot pass: {:?}",
            fake.calls()
        );
    }

    /// A server that never stops offering `_links.next` ends every walk in an
    /// error naming what it was walking, after exactly [`MAX_PAGES`] pages --
    /// never in a quiet `None` the engine would read as a finished corpus.
    #[tokio::test]
    async fn a_walk_that_never_ends_is_refused_after_max_pages() {
        struct Endless;
        #[async_trait::async_trait]
        impl ConfluenceApi for Endless {
            async fn current_user(&self) -> Result<crate::model::CurrentUser, SourceError> {
                unimplemented!()
            }
            async fn search(
                &self,
                _cql: &str,
                _start: u32,
                _limit: u32,
                _expand: &str,
            ) -> Result<crate::model::ContentPage, SourceError> {
                Ok(envelope(Vec::new(), Some("/next".to_owned())))
            }
            async fn probe(
                &self,
                _cql: &str,
            ) -> Result<(crate::model::ContentPage, Option<DateTime<Utc>>), SourceError>
            {
                unimplemented!()
            }
            async fn follow(&self, _p: &str) -> Result<crate::model::ContentPage, SourceError> {
                Ok(envelope(Vec::new(), Some("/next".to_owned())))
            }
            async fn comments(
                &self,
                _id: &str,
                _start: u32,
                _limit: u32,
            ) -> Result<crate::model::ContentPage, SourceError> {
                unimplemented!()
            }
            async fn content(
                &self,
                _id: &str,
                _expand: &str,
            ) -> Result<crate::model::RawContent, SourceError> {
                unimplemented!()
            }
            async fn trashed(
                &self,
                _id: &str,
                _expand: &str,
            ) -> Result<crate::model::RawContent, SourceError> {
                unimplemented!()
            }
            async fn user_by_key(&self, _key: &str) -> Result<Value, SourceError> {
                unimplemented!()
            }
        }
        let mut walk = Walk::new(&Endless, "type = page", 50, EXPAND, "positions");
        let mut pages = 0;
        let refusal = loop {
            match walk.next_page().await {
                Ok(Some(_)) => pages += 1,
                Ok(None) => panic!("an endless walk ended quietly after {pages} pages"),
                Err(e) => break e.to_string(),
            }
        };
        assert_eq!(pages, MAX_PAGES);
        assert!(refusal.contains("positions"), "{refusal}");
    }

    /// A full sync walks every page of the configured scope and emits each
    /// once -- which is what the descriptor's `full_sync_exhaustive: true`
    /// claims, and what licenses the engine's sweep.
    #[tokio::test]
    async fn a_full_sync_walks_every_page_to_the_last_result() {
        let fake = Fake::new(a_corpus());
        // Two per page, each after the first asked from the last page read
        // and one longer (`crate::walk`): `@0` 100-101, `@1` 101-103, `@3`
        // 103-104, which offers no next link.
        let (items, cursor) = run(&fake, &cfg(json!({ "page_size": 2 })), None)
            .await
            .unwrap();
        assert_eq!(ids(&items), vec!["100", "101", "102", "103", "104"]);
        let walk = fake
            .calls()
            .iter()
            .filter(|c| c.ends_with("order by created asc, id asc"))
            .count();
        assert_eq!(walk, 3, "{:?}", fake.calls());
        // The watermark is the newest page's own timestamp, never a clock
        // reading -- `CONTEXT.md`'s Watermark rule.
        assert_eq!(watermark(&cursor), "2026-08-22T10:40:00Z");
        assert!(id_searches(&fake).is_empty(), "{:?}", fake.calls());
    }

    /// Battery clause 2, at this seam: an incremental run over an unchanged
    /// corpus emits nothing and hands back the **byte-identical** cursor. The
    /// engine reads a changed cursor as "something happened" and writes an
    /// activity line for it, so a fresh cursor here is 288 lies a day.
    #[tokio::test]
    async fn an_idle_incremental_run_emits_nothing_and_returns_the_same_bytes() {
        let fake = Fake::new(a_corpus());
        let (_, cursor) = run(&fake, &cfg(json!({})), None).await.unwrap();
        let (items, again) = run(&fake, &cfg(json!({})), Some(cursor.clone()))
            .await
            .unwrap();
        assert!(items.is_empty(), "{:?}", ids(&items));
        assert_eq!(again, cursor);
    }

    /// One edited page, then an idle poll -- **the only shape that shows a
    /// `seen` set which forgot what the run skipped.** Full-sync-then-idle is
    /// stable under that bug, because a full sync skips nothing.
    #[tokio::test]
    async fn one_edit_then_an_idle_poll_settles() {
        let fake = Fake::new(a_corpus());
        let (_, first) = run(&fake, &cfg(json!({})), None).await.unwrap();

        fake.pages.lock().unwrap().push(page(
            "105",
            "Retry budget notes",
            "2026-08-22T10:41:30.000Z",
            1,
        ));
        let (items, second) = run(&fake, &cfg(json!({})), Some(first)).await.unwrap();
        assert_eq!(
            ids(&items),
            vec!["105"],
            "the overlap re-delivers 104, and `seen` recognises it"
        );
        assert_eq!(watermark(&second), "2026-08-22T10:41:30Z");

        let (idle, third) = run(&fake, &cfg(json!({})), Some(second.clone()))
            .await
            .unwrap();
        assert!(idle.is_empty(), "{:?}", ids(&idle));
        assert_eq!(third, second, "byte-identical");
    }

    /// A drag in Confluence's page tree, as the server records it: the
    /// siblings gain `extensions.position` and nothing else -- no new version,
    /// no new `lastmodified` (measured on Data Center 9.2, #1138).
    fn reorder(fake: &Fake, positions: &[(&str, i64)]) {
        let mut pages = fake.pages.lock().unwrap();
        for (id, position) in positions {
            let page = pages
                .iter_mut()
                .find(|p| p["id"] == json!(id))
                .expect("a page the corpus holds");
            page["extensions"] = json!({ "position": position });
        }
    }

    fn sorted(mut ids: Vec<String>) -> Vec<String> {
        ids.sort();
        ids
    }

    /// **A reorder alone reaches the next incremental run** (#1138). Moving a
    /// page among its siblings makes no new version, so the page walk's
    /// `lastmodified` bound never returns the siblings; the positions sweep
    /// does, and the siblings whose place changed are delivered again, whole,
    /// with their new `position`. An idle poll after that is idle.
    #[tokio::test]
    async fn a_reorder_alone_reaches_the_next_incremental_run() {
        let fake = Fake::new(a_corpus());
        let (_, first) = run(&fake, &cfg(json!({})), None).await.unwrap();

        reorder(&fake, &[("102", 0), ("101", 1)]);
        let (items, second) = run(&fake, &cfg(json!({})), Some(first.clone()))
            .await
            .unwrap();
        assert_eq!(sorted(ids(&items)), vec!["101", "102"]);
        for item in &items {
            let expected = if item.entity.key == "102" { 0 } else { 1 };
            assert_eq!(
                item.payload["position"],
                json!(expected),
                "{}",
                item.entity.key
            );
            assert!(
                item.payload["body"]["storage"]["value"].is_string(),
                "the page is delivered whole, not as a positions row"
            );
        }
        assert_eq!(
            watermark(&second),
            watermark(&first),
            "a reorder is not an edit, and does not move the watermark"
        );

        let (idle, third) = run(&fake, &cfg(json!({})), Some(second.clone()))
            .await
            .unwrap();
        assert!(idle.is_empty(), "{:?}", ids(&idle));
        assert_eq!(third, second, "byte-identical");

        // A second drag, among siblings that already had places.
        reorder(&fake, &[("101", 0), ("102", 1)]);
        let (items, _) = run(&fake, &cfg(json!({})), Some(second)).await.unwrap();
        assert_eq!(sorted(ids(&items)), vec!["101", "102"]);
    }

    /// A page the walk delivers and that is dragged before the run ends still
    /// reaches its new place on the next run. The cursor has to record the
    /// place the mirror received, never a newer one: a sweep sent after the
    /// walk would record the drag as already delivered, and the delivered
    /// page is not re-read, so the mirror would keep the old place for good.
    #[tokio::test]
    async fn a_drag_after_the_walk_delivered_the_page_reaches_the_next_run() {
        let fake = Fake::new(a_corpus());
        let (_, first) = run(&fake, &cfg(json!({})), None).await.unwrap();

        for p in fake.pages.lock().unwrap().iter_mut() {
            if p["id"] == json!("104") {
                p["version"]["when"] = json!("2026-08-22T10:50:00.000Z");
                p["version"]["number"] = json!(4);
            }
        }
        *fake.reorder_on_comments.lock().unwrap() = Some(vec![("104".to_owned(), 0)]);
        let (edited, second) = run(&fake, &cfg(json!({})), Some(first)).await.unwrap();
        assert_eq!(ids(&edited), vec!["104"]);
        assert_eq!(
            edited[0].payload["position"],
            json!(null),
            "delivered before the drag"
        );

        let (items, _) = run(&fake, &cfg(json!({})), Some(second)).await.unwrap();
        assert_eq!(
            ids(&items),
            vec!["104"],
            "the drag is re-read on the next run"
        );
        assert_eq!(items[0].payload["position"], json!(0));
    }

    /// A full sync reads every page's place off the walk itself, so it sends
    /// no positions sweep and re-reads nothing; the next idle poll's sweep
    /// finds the places it recorded.
    #[tokio::test]
    async fn a_full_sync_records_the_places_without_a_sweep() {
        let fake = Fake::new(a_corpus());
        reorder(&fake, &[("102", 0), ("101", 1)]);
        let (items, first) = run(&fake, &cfg(json!({})), None).await.unwrap();
        assert_eq!(items.len(), 5);
        assert!(
            !fake
                .calls()
                .iter()
                .any(|c| c.ends_with("order by created asc")),
            "{:?}",
            fake.calls()
        );
        let (idle, again) = run(&fake, &cfg(json!({})), Some(first.clone()))
            .await
            .unwrap();
        assert!(idle.is_empty(), "{:?}", ids(&idle));
        assert_eq!(again, first);
        assert!(reads_by_id(&fake).is_empty(), "{:?}", fake.calls());
    }

    /// A cursor written before #1138 carries no places. Its first run cannot
    /// tell a reorder from none, so it re-reads every page that has a place,
    /// once, rather than leaving them as stale as they may already be.
    #[tokio::test]
    async fn a_cursor_without_places_re_reads_the_placed_pages_once() {
        let fake = Fake::new(a_corpus());
        reorder(&fake, &[("102", 0), ("101", 1)]);
        let (_, first) = run(&fake, &cfg(json!({})), None).await.unwrap();
        let mut old: Value = serde_json::from_str(&first).unwrap();
        old.as_object_mut().unwrap().remove("positions");
        let (items, second) = run(&fake, &cfg(json!({})), Some(old.to_string()))
            .await
            .unwrap();
        assert_eq!(sorted(ids(&items)), vec!["101", "102"]);
        let (idle, _) = run(&fake, &cfg(json!({})), Some(second)).await.unwrap();
        assert!(idle.is_empty(), "{:?}", ids(&idle));
    }

    /// **The ceiling.** The watermark may never pass the newest position the
    /// run witnessed at its *start* (`CONTEXT.md`, *Watermark*).
    ///
    /// A run is not instantaneous. While the walk is paging, somebody edits a
    /// page the walk has not reached yet; the walk reads it with a
    /// `version.when` later than anything the run saw at its start.
    /// Advancing the watermark to *that* would put the whole run's own
    /// duration below the next query's lower bound -- so every other edit made
    /// during the run, by anyone, is never offered again. Clamping to the
    /// ceiling means the next run re-walks from just before run start.
    ///
    /// Both halves are asserted: the watermark stops at the ceiling, **and**
    /// an edit made during the run is still delivered afterwards. Without the
    /// second half a clamp that merely returned a smaller number would pass.
    #[tokio::test]
    async fn the_watermark_never_passes_the_ceiling_the_run_witnessed() {
        let fake = Fake::new(a_corpus());
        // 104, the last in the walk's order, is edited the moment the walk
        // asks for its second page, to well past the ceiling -- and the walk,
        // which is still paging, reads it so.
        *fake.edit_mid_walk.lock().unwrap() = Some(vec![("104", "2026-08-22T11:59:00.000Z")]);

        let (items, cursor) = run(&fake, &cfg(json!({ "page_size": 2 })), None)
            .await
            .unwrap();
        assert!(
            items
                .iter()
                .any(|i| i.entity.key == "104" && i.payload["version"]["number"] == json!(99)),
            "the walk reads the edit: {:?}",
            ids(&items)
        );
        assert_eq!(
            watermark(&cursor),
            "2026-08-22T10:40:00Z",
            "the watermark stops at the newest page the run witnessed at its start, not at the \
             edit that happened underneath it"
        );

        // The half that makes the clamp matter: an edit made *during* that run
        // which the walk never saw. Its stamp is after the ceiling and before
        // the mid-run edit -- exactly the band an unclamped watermark would
        // have skipped over.
        for p in fake.pages.lock().unwrap().iter_mut() {
            if p["id"] == json!("101") {
                p["version"]["when"] = json!("2026-08-22T11:30:00.000Z");
                p["version"]["number"] = json!(2);
            }
        }
        let (after, _) = run(&fake, &cfg(json!({})), Some(cursor)).await.unwrap();
        assert_eq!(
            ids(&after),
            vec!["101"],
            "the next run is offered the edit that happened during the previous one; with the \
             watermark at 11:59 its lower bound would have been 11:57 and this would be lost"
        );
    }

    /// **A page edited mid-walk shifts no row past the walk** (#1976). Over
    /// `order by lastmodified asc` with offset pages, page 100 -- on the page
    /// already read -- is edited, moves to the end, every row behind it shifts
    /// down by one, and the next offset lands one past page 102. `page` is
    /// `full_sync_exhaustive`, so the run's `Ok` let the sweep tombstone it.
    /// The walk orders by `created`, then `id`, which an edit cannot move.
    #[tokio::test]
    async fn a_page_edited_mid_walk_shifts_no_row_past_the_walk() {
        let fake = Fake::new(a_corpus());
        *fake.edit_mid_walk.lock().unwrap() = Some(vec![("100", "2026-08-22T11:59:00.000Z")]);
        let (items, _) = run(&fake, &cfg(json!({ "page_size": 2 })), None)
            .await
            .unwrap();
        assert_eq!(ids(&items), vec!["100", "101", "102", "103", "104"]);
    }

    /// **Why the order matters and not only the anchor.** Over three pages,
    /// both pages already read are edited after the first result. Over
    /// `lastmodified` they move to the end, behind 102, and the next request,
    /// asked from the last page read, opens on 100: a page the walk has read,
    /// which is where an anchored result says nothing unread is before it. It
    /// is wrong only because an edit moved the row, which `created` rules out.
    #[tokio::test]
    async fn pages_read_and_edited_mid_walk_hide_no_unread_one() {
        let fake = Fake::new(a_corpus().into_iter().take(3).collect());
        *fake.edit_mid_walk.lock().unwrap() = Some(vec![
            ("100", "2026-08-22T11:58:00.000Z"),
            ("101", "2026-08-22T11:59:00.000Z"),
        ]);
        let (items, _) = run(&fake, &cfg(json!({ "page_size": 2 })), None)
            .await
            .unwrap();
        assert_eq!(ids(&items), vec!["100", "101", "102"]);
    }

    /// **A page deleted mid-walk hides no other** (#1976). Page 100, already
    /// read, is deleted after the first page, so offset 2 of the four left
    /// starts at page 103 and an offset walk steps over 102. The walk asks
    /// from the last page read, finds the answer opens on 102, which it has
    /// not read, and asks again from further back.
    #[tokio::test]
    async fn a_page_deleted_mid_walk_hides_no_other() {
        let fake = Fake::new(a_corpus());
        *fake.delete_mid_walk.lock().unwrap() = Some(vec!["100"]);
        let (items, _) = run(&fake, &cfg(json!({ "page_size": 2 })), None)
            .await
            .unwrap();
        assert_eq!(ids(&items), vec!["100", "101", "102", "103", "104"]);
    }

    /// **The clamp never drags the position backwards.**
    ///
    /// The ceiling is the newest page in the corpus *at run start*, and that
    /// can be **older** than the watermark: the page which set the watermark
    /// was deleted, or moved out of the configured spaces. Clamping to it
    /// unconditionally would then move the position back, and a source whose
    /// newest page was deleted would re-deliver its recent history on every
    /// poll for ever -- battery clause 2 failing in steady state.
    ///
    /// Witnessed as a sequence, because a single run cannot show it: sync,
    /// delete the newest page, sync again. The second run's ceiling is the
    /// *second*-newest page, and the position stays where it was.
    #[tokio::test]
    async fn the_ceiling_clamp_never_moves_the_position_backwards() {
        let fake = Fake::new(a_corpus());
        let (_, first) = run(&fake, &cfg(json!({})), None).await.unwrap();
        assert_eq!(watermark(&first), "2026-08-22T10:40:00Z");

        // The newest page is gone, so the corpus's newest is now 08-21 -- and
        // a page edited into the overlap window arrives to make the run emit
        // something at all.
        fake.pages
            .lock()
            .unwrap()
            .retain(|p| p["id"] != json!("104"));
        fake.pages.lock().unwrap().push(page(
            "105",
            "Retry budget notes",
            "2026-08-22T10:39:30.000Z",
            1,
        ));

        let (items, second) = run(&fake, &cfg(json!({})), Some(first.clone()))
            .await
            .unwrap();
        assert_eq!(ids(&items), vec!["105"]);
        assert_eq!(
            watermark(&second),
            "2026-08-22T10:40:00Z",
            "the ceiling is now older than the watermark, and the position stays put rather \
             than being dragged back to it"
        );
    }

    /// The completion path: a server that did not expand the comments is not
    /// a page with no comments. Reading the second as the first would drop a
    /// page's whole discussion out of the search corpus.
    #[tokio::test]
    async fn comments_the_search_did_not_expand_are_fetched_and_land_in_the_payload() {
        let fake = Fake::new(vec![page_without_comments(
            "104",
            "SEPA payout retry design",
            "2026-08-22T10:40:00.000Z",
            3,
        )]);
        fake.detached_comments.lock().unwrap().insert(
            "104".to_owned(),
            vec![json!({
                "id": "98320",
                "type": "comment",
                "body": { "storage": { "value": "<p>@Mara can you add the SLA?</p>" } }
            })],
        );
        let (items, _) = run(&fake, &cfg(json!({})), None).await.unwrap();
        let it = &items[0];
        assert_eq!(
            it.payload["children"]["comment"]["results"][0]["id"],
            "98320"
        );
        assert!(
            it.body_text.contains("@Mara can you add the SLA?"),
            "the discussion reaches what FTS indexes: {:?}",
            it.body_text
        );
        assert!(
            fake.calls().iter().any(|c| c == "comments 104"),
            "{:?}",
            fake.calls()
        );
    }

    /// **The criterion (#287), end to end at this seam.** A comment naming
    /// the account arrives on a page nobody has edited in months; the run
    /// after it delivers *that page*, and its `body_text` carries the `@name`
    /// `knobas_core::inbox`'s mention rule reads.
    ///
    /// Everything the ticket rests on is in the one assertion: the page walk
    /// cannot reach this page (its `version.when` is two months below the
    /// bound), the comment query can, the comment's user **key** is resolved
    /// to a name, and the entity is the page rather than the comment.
    #[tokio::test]
    async fn a_comment_that_mentions_me_delivers_the_page_it_is_on() {
        let fake = Fake::new(a_corpus());
        let (_, first) = run(&fake, &cfg(json!({})), None).await.unwrap();
        let page_id = a_mention_arrives(&fake, "2026-09-03T09:00:00.000Z");

        let (items, _) = run(&fake, &cfg(json!({})), Some(first)).await.unwrap();
        assert_eq!(
            ids(&items),
            vec![page_id.clone()],
            "the comment walk delivers the page the comment is on: {:?}",
            fake.calls()
        );
        assert!(
            items[0].body_text.contains("@knobas"),
            "the mention has to reach body_text as a name, or no inbox rule can \
             see it: {:?}",
            items[0].body_text
        );
        // The page was fetched whole by id -- the comment record itself
        // carries no body, and mapping from it would mirror an empty page.
        assert!(
            reads_by_id(&fake) == [format!("content {page_id}")],
            "{:?}",
            fake.calls()
        );
        // **And the item is dated by the comment**, which is what puts it
        // inside `knobas_core::inbox::WINDOW_DAYS`. The page's own edit is two
        // months old; an item dated by that would be mirrored, searchable and
        // *absent from the inbox* -- the one failure that would make the whole
        // walk pointless.
        assert_eq!(
            items[0].updated_at.map(|t| t.to_rfc3339()).as_deref(),
            Some("2026-09-03T09:00:00+00:00"),
            "the mention's own date, not the page's last edit"
        );
    }

    /// Battery clause 2 **after a comment**, which is the case the ordinary
    /// idle test cannot reach: the page the comment resolved to keeps its own
    /// old `version.when`, so it falls out of the `seen` window at once. Only
    /// the *comment's* entry keeps the next run from re-delivering the page,
    /// and on every poll for ever.
    #[tokio::test]
    async fn a_delivered_comment_settles_and_the_next_poll_returns_the_same_bytes() {
        let fake = Fake::new(a_corpus());
        let (_, first) = run(&fake, &cfg(json!({})), None).await.unwrap();
        a_mention_arrives(&fake, "2026-09-03T09:00:00.000Z");

        let (items, second) = run(&fake, &cfg(json!({})), Some(first)).await.unwrap();
        assert_eq!(items.len(), 1, "{:?}", ids(&items));
        let (items, third) = run(&fake, &cfg(json!({})), Some(second.clone()))
            .await
            .unwrap();
        assert!(
            items.is_empty(),
            "the comment was delivered once: {:?}",
            ids(&items)
        );
        assert_eq!(third, second, "and the position did not move");
    }

    /// **The comment walk never moves the watermark.** The comment is dated
    /// twelve days after the newest page edit; a run that advanced to it would
    /// put every page edited in between below the next query's lower bound and
    /// lose those edits for good.
    #[tokio::test]
    async fn a_comment_newer_than_every_page_leaves_the_watermark_where_it_was() {
        let fake = Fake::new(a_corpus());
        let (_, first) = run(&fake, &cfg(json!({})), None).await.unwrap();
        assert_eq!(watermark(&first), "2026-08-22T10:40:00Z");
        a_mention_arrives(&fake, "2026-09-03T09:00:00.000Z");

        let (_, second) = run(&fake, &cfg(json!({})), Some(first)).await.unwrap();
        assert_eq!(
            watermark(&second),
            "2026-08-22T10:40:00Z",
            "the page walk's position is the watermark, and a comment is not a page edit"
        );
    }

    /// A page the page walk already delivered this run is not fetched and sent
    /// a second time by the comment walk -- which on a full sync would be one
    /// wasted request and one wasted upsert per commented page.
    #[tokio::test]
    async fn a_commented_page_the_walk_already_sent_is_not_sent_twice() {
        let fake = Fake::new(a_corpus());
        let page_id = a_mention_arrives(&fake, "2026-09-03T09:00:00.000Z");
        let (items, _) = run(&fake, &cfg(json!({})), None).await.unwrap();
        assert_eq!(
            ids(&items).iter().filter(|id| **id == page_id).count(),
            1,
            "{:?}",
            ids(&items)
        );
        assert!(
            !fake.calls().contains(&format!("content {page_id}")),
            "a full sync already has the page: {:?}",
            fake.calls()
        );
    }

    /// A comment posted **after the page walk read its page** in the same
    /// run: the page went out without it, so the comment's `seen` entry would
    /// claim a delivery that never happened and no later run would bring it.
    /// The page is not sent twice in that run; the next one sends it with the
    /// comment, and the one after is idle.
    #[tokio::test]
    async fn a_comment_posted_after_the_page_walk_sent_its_page_reaches_the_next_run() {
        let fake = Fake::new(a_corpus());
        let (_, first) = run(&fake, &cfg(json!({})), None).await.unwrap();
        for p in fake.pages.lock().unwrap().iter_mut() {
            if p["id"] == json!("101") {
                p["version"] = json!({ "number": 2, "when": "2026-09-02T00:00:00.000Z" });
            }
        }
        *fake.comment_on_comments.lock().unwrap() = Some((
            "101",
            plain_comment("960", "2026-09-03T09:00:00.000Z", 1, "mara", "late"),
        ));
        let (edited, second) = run(&fake, &cfg(json!({})), Some(first)).await.unwrap();
        assert_eq!(ids(&edited), vec!["101"], "the page walk's copy, once");
        assert!(
            thread_of(&edited, "101").is_empty(),
            "read before the comment"
        );

        let (items, third) = run(&fake, &cfg(json!({})), Some(second)).await.unwrap();
        assert_eq!(ids(&items), vec!["101"], "{:?}", fake.calls());
        assert_eq!(
            thread_of(&items, "101"),
            vec![("mara".to_owned(), "<p>late</p>".to_owned())]
        );
        let (idle, fourth) = run(&fake, &cfg(json!({})), Some(third.clone()))
            .await
            .unwrap();
        assert!(idle.is_empty(), "{:?}", ids(&idle));
        assert_eq!(fourth, third);
    }

    /// A comment record the walk cannot place produces nothing, and takes the
    /// run down with it in neither direction.
    ///
    /// Three shapes: a comment whose container the server did not expand, a
    /// **page** record -- whose container is its *space*, so a walk reading a
    /// container id blindly would fetch a space id as a page -- and a type
    /// this adapter never asked for.
    #[tokio::test]
    async fn a_comment_record_the_walk_cannot_place_contributes_nothing() {
        let fake = Fake::new(a_corpus()).with_comment_hits(vec![
            json!({ "id": "900", "type": "comment",
                    "version": { "number": 1, "when": "2026-09-03T09:00:00.000Z" } }),
            json!({ "id": "901", "type": "blogpost",
                    "container": { "id": 98305, "key": "ENG", "type": "space" },
                    "version": { "number": 1, "when": "2026-09-03T09:00:00.000Z" } }),
            json!({ "id": "902",
                    "version": { "number": 1, "when": "2026-09-03T09:00:00.000Z" } }),
        ]);
        let (_, first) = run(&fake, &cfg(json!({})), None).await.unwrap();
        let (items, _) = run(&fake, &cfg(json!({})), Some(first)).await.unwrap();
        assert!(items.is_empty(), "{:?}", ids(&items));
    }

    /// **#2073's bug, at this seam.** Somebody else comments on a page nobody
    /// has edited in weeks, naming nobody; the next incremental run delivers
    /// that page with the comment in its thread. The page's own version is
    /// untouched, so the page walk cannot be what found it.
    #[tokio::test]
    async fn a_comment_anybody_posts_reaches_the_next_run_on_a_page_nobody_edited() {
        let fake = Fake::new(a_corpus());
        let (_, first) = run(&fake, &cfg(json!({})), None).await.unwrap();
        let comment = plain_comment("910", "2026-09-03T09:00:00.000Z", 1, "mara", "looks fine");
        a_comment_lands_on(&fake, "101", comment);

        let (items, _) = run(&fake, &cfg(json!({})), Some(first)).await.unwrap();
        assert_eq!(ids(&items), vec!["101"], "{:?}", fake.calls());
        assert_eq!(
            thread_of(&items, "101"),
            vec![("mara".to_owned(), "<p>looks fine</p>".to_owned())]
        );
        assert_eq!(
            items[0].payload["version"]["number"],
            json!(1),
            "the page itself was not edited"
        );
    }

    /// A comment **edited** in Confluence is a new version of the comment and
    /// nothing at all to its page: the next run delivers the page again with
    /// the new text, and the one after is idle.
    #[tokio::test]
    async fn a_comment_edited_in_confluence_reaches_the_next_run_and_then_settles() {
        let fake = Fake::new(a_corpus());
        let (_, first) = run(&fake, &cfg(json!({})), None).await.unwrap();
        a_comment_lands_on(
            &fake,
            "102",
            plain_comment("920", "2026-09-03T09:00:00.000Z", 1, "knobas", "ship it"),
        );
        let (_, second) = run(&fake, &cfg(json!({})), Some(first)).await.unwrap();

        a_comment_lands_on(
            &fake,
            "102",
            plain_comment("920", "2026-09-04T08:13:00.000Z", 2, "knobas", "meh"),
        );
        let (items, third) = run(&fake, &cfg(json!({})), Some(second)).await.unwrap();
        assert_eq!(ids(&items), vec!["102"], "{:?}", fake.calls());
        assert_eq!(
            thread_of(&items, "102"),
            vec![("knobas".to_owned(), "<p>meh</p>".to_owned())]
        );

        let (idle, fourth) = run(&fake, &cfg(json!({})), Some(third.clone()))
            .await
            .unwrap();
        assert!(idle.is_empty(), "{:?}", ids(&idle));
        assert_eq!(
            fourth, third,
            "the idle poll hands the cursor back as it came"
        );
    }

    /// **The sync after a `Comment` write**, at this seam: the comment the
    /// account itself just posted mentions nobody, and the run that follows
    /// the write delivers the page with it in the thread -- before #2073 only
    /// the next page edit did.
    #[tokio::test]
    async fn the_run_after_a_comment_write_delivers_the_page_with_that_comment() {
        let fake = Fake::new(a_corpus());
        let (_, before) = run(&fake, &cfg(json!({})), None).await.unwrap();
        // What `write::comment` leaves on the server: a comment by the
        // credential's own account.
        a_comment_lands_on(
            &fake,
            "100",
            plain_comment(
                "930",
                "2026-09-03T09:00:00.000Z",
                1,
                "knobas",
                "does the SLA hold?",
            ),
        );
        let (items, _) = run(&fake, &cfg(json!({})), Some(before)).await.unwrap();
        assert_eq!(ids(&items), vec!["100"]);
        assert_eq!(
            thread_of(&items, "100"),
            vec![("knobas".to_owned(), "<p>does the SLA hold?</p>".to_owned())]
        );
    }

    /// A configured space list reaches the query. Without this the option
    /// would parse, validate, appear in the form -- and mirror the whole wiki.
    #[tokio::test]
    async fn the_configured_space_list_reaches_every_query_the_run_sends() {
        let fake = Fake::new(a_corpus());
        let scoped = cfg(json!({ "spaces": ["ENG"] }));
        let (_, cursor) = run(&fake, &scoped, None).await.unwrap();
        // An incremental run adds the positions sweep (#1138).
        run(&fake, &scoped, Some(cursor)).await.unwrap();
        let searches: Vec<String> = fake
            .calls()
            .into_iter()
            .filter(|c| c.starts_with("search "))
            .collect();
        assert_eq!(
            searches.len(),
            7,
            "the probe, the page walk and the comment walk, twice, and one positions sweep: \
             {searches:?}"
        );
        for search in &searches {
            assert!(
                search.contains("space in (\"ENG\")"),
                "the ceiling probe is scoped like the walk, or the clamp never binds: {search}"
            );
        }
    }

    /// [`page`] in the space `key`.
    fn page_in(key: &str, id: &str, when: &str) -> Value {
        let mut p = page(id, &format!("{key} {id}"), when, 1);
        p["space"]["key"] = json!(key);
        p
    }

    /// Two old pages, one per space, and a newer one in ENG.
    fn two_spaces() -> Vec<Value> {
        vec![
            page_in("ENG", "101", "2026-08-18T10:00:00.000Z"),
            page_in("OPS", "102", "2026-08-19T10:00:00.000Z"),
            page_in("ENG", "103", "2026-08-22T11:48:00.000Z"),
        ]
    }

    /// #2181: a space added to the scope brings in its pages older than the
    /// watermark. The cursor records the space list it was taken under, and
    /// a run under another one syncs the new scope in full.
    #[tokio::test]
    async fn a_space_added_to_the_scope_brings_its_older_pages() {
        let fake = Fake::new(two_spaces());
        let eng = cfg(json!({ "spaces": ["ENG"] }));
        let (first, cursor) = run(&fake, &eng, None).await.unwrap();
        assert_eq!(ids(&first), ["101", "103"]);
        let (idle, _) = run(&fake, &eng, Some(cursor.clone())).await.unwrap();
        assert!(idle.is_empty(), "{:?}", ids(&idle));

        let both = cfg(json!({ "spaces": ["ENG", "OPS"] }));
        let (widened, after) = run(&fake, &both, Some(cursor)).await.unwrap();
        assert!(
            ids(&widened).contains(&"102".to_owned()),
            "102 is older than the watermark: {:?}",
            ids(&widened)
        );
        let (idle, again) = run(&fake, &both, Some(after.clone())).await.unwrap();
        assert!(idle.is_empty(), "{:?}", ids(&idle));
        assert_eq!(again, after);
    }

    /// #2181: a cursor written before it recorded a space list matches none,
    /// so the first run after the upgrade syncs in full -- which is what
    /// brings in a space added before this build.
    #[tokio::test]
    async fn a_cursor_without_a_recorded_space_list_syncs_in_full() {
        let fake = Fake::new(two_spaces());
        let every = cfg(json!({}));
        let (_, cursor) = run(&fake, &every, None).await.unwrap();
        let mut legacy: Value = serde_json::from_str(&cursor).unwrap();
        assert_eq!(legacy["scope"], json!(""));
        legacy.as_object_mut().unwrap().remove("scope");
        let (again, _) = run(&fake, &every, Some(legacy.to_string())).await.unwrap();
        assert_eq!(ids(&again), ["101", "102", "103"]);
    }

    /// #2181: an edit outside the space list keeps the incremental position.
    #[tokio::test]
    async fn an_edit_outside_the_space_list_keeps_the_position() {
        let fake = Fake::new(two_spaces());
        let (_, cursor) = run(&fake, &cfg(json!({ "spaces": ["ENG"] })), None)
            .await
            .unwrap();
        let edited = cfg(json!({ "spaces": ["ENG"], "rate_per_sec": 2, "page_size": 10 }));
        let (idle, again) = run(&fake, &edited, Some(cursor.clone())).await.unwrap();
        assert!(idle.is_empty(), "{:?}", ids(&idle));
        assert_eq!(again, cursor);
    }

    /// [`run`], keeping what the run said it walked whole.
    async fn run_whole(
        fake: &Fake,
        cfg: &ConfluenceConfig,
        cursor: Option<String>,
    ) -> (Vec<SyncItem>, Vec<String>, String) {
        let mut sink = Walking::default();
        let next = SyncRun {
            api: fake,
            cfg,
            source_id: "confluence",
            base_url: "http://127.0.0.1:8090",
            now: noon(),
        }
        .run(cursor, &mut sink)
        .await
        .expect("run succeeds");
        (sink.items, sink.whole, next)
    }

    /// #2186: a space taken out of the list is not read, and the run walks
    /// the rest in full and says so, so the engine sweeps the pages it did
    /// not return -- the removed space's among them. An incremental run
    /// under the same list says nothing.
    #[tokio::test]
    async fn a_space_taken_out_of_the_list_leaves_the_pages_walked_whole() {
        let fake = Fake::new(two_spaces());
        let (_, cursor) = run(&fake, &cfg(json!({ "spaces": ["ENG", "OPS"] })), None)
            .await
            .unwrap();
        let eng = cfg(json!({ "spaces": ["ENG"] }));
        let (narrowed, whole, after) = run_whole(&fake, &eng, Some(cursor)).await;
        assert_eq!(ids(&narrowed), ["101", "103"], "the rest, in full");
        assert!(narrowed.iter().all(|i| !i.deleted));
        assert_eq!(whole, [crate::KIND_PAGE]);
        let (idle, whole, _) = run_whole(&fake, &eng, Some(after)).await;
        assert!(idle.is_empty(), "{:?}", ids(&idle));
        assert!(whole.is_empty(), "{whole:?}");
        assert!(reads_by_id(&fake).is_empty(), "{:?}", fake.calls());
        assert_eq!(id_searches(&fake), ["type = page AND id in (102)"]);
    }

    /// A backfill that is handed `discarded`: the pages it handed, none of them
    /// as gone, and the position it returned.
    async fn backfill(
        fake: &Fake,
        cfg: &ConfluenceConfig,
        discarded: &str,
    ) -> (Vec<String>, String) {
        let mut sink = VecSink(Vec::new());
        let next = SyncRun {
            api: fake,
            cfg,
            source_id: "confluence",
            base_url: "http://127.0.0.1:8090",
            now: noon(),
        }
        .run_anew(discarded, &mut sink)
        .await
        .expect("the backfill succeeds");
        assert!(sink.0.iter().all(|i| !i.deleted), "{:?}", sink.0);
        (ids(&sink.0), next)
    }

    /// The run from `position` walks the pages whole and hands `every`, and
    /// the one after it is idle: the walk is owed once, not for ever (#3142).
    async fn owes_the_whole_walk(
        fake: &Fake,
        cfg: &ConfluenceConfig,
        position: String,
        every: &[&str],
    ) {
        let (owed, whole, after) = run_whole(fake, cfg, Some(position)).await;
        assert_eq!(ids(&owed), every, "every page in scope");
        assert_eq!(whole, [crate::KIND_PAGE]);
        let (idle, whole, again) = run_whole(fake, cfg, Some(after.clone())).await;
        assert!(idle.is_empty(), "{:?}", ids(&idle));
        assert!(whole.is_empty(), "{whole:?}");
        assert_eq!(again, after);
    }

    /// #3142: a backfill sweeps nothing, so one that comes before the first
    /// run under a narrowed list must leave that run its whole walk, or the
    /// space taken out stays in the mirror.
    #[tokio::test]
    async fn a_backfill_after_a_space_was_taken_out_owes_the_whole_walk() {
        let fake = Fake::new(two_spaces());
        let both = cfg(json!({ "spaces": ["ENG", "OPS"] }));
        let (_, cursor) = run(&fake, &both, None).await.unwrap();
        let eng = cfg(json!({ "spaces": ["ENG"] }));
        let (handed, position) = backfill(&fake, &eng, &cursor).await;
        assert_eq!(handed, ["101", "103"], "the backfill walks from the top");
        assert_eq!(pages_of(&position), ["101", "102", "103"]);
        owes_the_whole_walk(&fake, &eng, position, &["101", "103"]).await;
    }

    /// The debt outlives any number of backfills: only an ordinary run sweeps.
    #[tokio::test]
    async fn a_second_backfill_still_owes_the_walk() {
        let fake = Fake::new(two_spaces());
        let both = cfg(json!({ "spaces": ["ENG", "OPS"] }));
        let (_, cursor) = run(&fake, &both, None).await.unwrap();
        let eng = cfg(json!({ "spaces": ["ENG"] }));
        let (_, first) = backfill(&fake, &eng, &cursor).await;
        let (_, second) = backfill(&fake, &eng, &first).await;
        owes_the_whole_walk(&fake, &eng, second, &["101", "103"]).await;
    }

    /// A position no run can resume from owes a whole walk too: garbage, and
    /// one of another version, as an upgrade leaves it.
    #[tokio::test]
    async fn a_backfill_over_a_position_it_cannot_read_owes_the_whole_walk() {
        let fake = Fake::new(two_spaces());
        let eng = cfg(json!({ "spaces": ["ENG"] }));
        let (_, cursor) = run(&fake, &eng, None).await.unwrap();
        let mut older: Value = serde_json::from_str(&cursor).unwrap();
        older["v"] = json!(1);
        for unreadable in ["tidewater-v1".to_owned(), older.to_string()] {
            let (_, position) = backfill(&fake, &eng, &unreadable).await;
            owes_the_whole_walk(&fake, &eng, position, &["101", "103"]).await;
        }
    }

    /// A source synced while its spaces held no page: its position has the list
    /// and no watermark. Every run from it walks whole until a page comes,
    /// and a backfill that brings the first one must not end that.
    #[tokio::test]
    async fn a_backfill_over_a_position_without_a_watermark_owes_the_whole_walk() {
        let fake = Fake::new(Vec::new());
        let ops = cfg(json!({ "spaces": ["OPS"] }));
        let (none, empty) = run(&fake, &ops, None).await.unwrap();
        assert!(none.is_empty(), "{:?}", ids(&none));
        let held = ConfluenceCursor::parse(&empty).unwrap();
        assert!(
            held.modified_to.is_none() && held.scope.is_some(),
            "{empty}"
        );

        let first = page_in("OPS", "102", "2026-08-19T10:00:00.000Z");
        fake.pages.lock().unwrap().push(first);
        let (handed, position) = backfill(&fake, &ops, &empty).await;
        assert_eq!(handed, ["102"]);
        owes_the_whole_walk(&fake, &ops, position, &["102"]).await;
    }

    /// The battery's clause 40, which this crate runs only against a live
    /// Confluence: under the same list nothing is owed, so the run after a
    /// backfill is idle.
    #[tokio::test]
    async fn a_backfill_under_the_same_space_list_owes_nothing() {
        let fake = Fake::new(two_spaces());
        let eng = cfg(json!({ "spaces": ["ENG"] }));
        let (_, cursor) = run(&fake, &eng, None).await.unwrap();
        let (handed, position) = backfill(&fake, &eng, &cursor).await;
        assert_eq!(handed, ["101", "103"], "handed again, from the top");
        let (idle, whole, again) = run_whole(&fake, &eng, Some(position.clone())).await;
        assert!(idle.is_empty() && whole.is_empty(), "{:?}", ids(&idle));
        assert_eq!(again, position);
    }

    /// Sink failures are the sink's to raise and the adapter's to propagate:
    /// a sink that has lost its database has no use for the remaining pages,
    /// and a fresh cursor after a partial write would skip what it dropped.
    #[tokio::test]
    async fn a_sink_failure_abandons_the_run() {
        struct Failing;
        #[async_trait::async_trait]
        impl Sink for Failing {
            async fn item(&mut self, _item: SyncItem) -> Result<(), SourceError> {
                Err(SourceError::Sink("sink is down".into()))
            }
        }
        let fake = Fake::new(a_corpus());
        let got = SyncRun {
            api: &fake,
            cfg: &cfg(json!({})),
            source_id: "confluence",
            base_url: "http://127.0.0.1:8090",
            now: noon(),
        }
        .run(None, &mut Failing)
        .await;
        assert!(matches!(got, Err(SourceError::Sink(_))), "{got:?}");
    }

    /// **The hazard the call ordering exists for, witnessed rather than
    /// asserted about.**
    ///
    /// A server that reads a content search anonymously answers it `200` with
    /// an empty page when the credential cannot be resolved. The `page` kind
    /// claims `full_sync_exhaustive`, so a run that reported `Ok` there would
    /// be the engine's licence to tombstone the entire mirror. What stops it
    /// is that `current_user` runs first **and its answer is obeyed**.
    ///
    /// Neither of this file's other two tests can see that second half:
    ///
    /// * `the_credential_is_checked_before_anything_that_could_answer_emptily`
    ///   runs against a fake that answers everything, so it pins *which call
    ///   is first* and not *what happens when that call says no*;
    /// * `a_refused_credential_ends_the_run_with_nothing_in_the_sink` sets
    ///   `fault`, which refuses the search as well -- so the run would still
    ///   end in `Err` with the identity check deleted outright.
    ///
    /// Nor can the live suite: this container 401s the search too (the header
    /// of `tests/live_confluence_seeded.rs` records that), so there also the
    /// search is what refuses the run. This test is the only place the
    /// tolerated-failure direction is visible, which is why the fake needs a
    /// fault that stops at the identity call.
    #[tokio::test]
    async fn a_search_that_answers_emptily_to_a_refused_credential_still_ends_in_an_error() {
        let mut fake = Fake::new(Vec::new());
        fake.identity_fault = Some(SourceError::Unauthorized { status: Some(401) });
        let mut sink = VecSink(Vec::new());
        let got = SyncRun {
            api: &fake,
            cfg: &cfg(json!({})),
            source_id: "confluence",
            base_url: "http://127.0.0.1:8090",
            now: noon(),
        }
        .run(None, &mut sink)
        .await;
        assert!(
            matches!(got, Err(SourceError::Unauthorized { .. })),
            "an unresolvable credential over a search that answers emptily must end the run, \
             not hand the sweep an empty exhaustive corpus: {got:?}"
        );
        assert!(sink.0.is_empty(), "{:?}", sink.0.len());
    }

    /// Confluence DC's answer to `user/current` for a request it serves
    /// anonymously (anonymous access on, a dead token).
    fn anonymous() -> Value {
        json!({
            "type": "anonymous",
            "profilePicture": { "path": "/images/icons/profilepics/anonymous.svg" },
            "displayName": "Anonymous",
        })
    }

    /// #2705: with anonymous access on, a dead token is answered as the
    /// anonymous user, and a whole walk would hand the engine anonymous's
    /// corpus to reconcile against. The run and the refresh fail as
    /// unauthorized and ask nothing after who they are.
    #[tokio::test]
    async fn an_anonymous_answer_fails_the_sync_and_the_refresh_before_anything_is_read() {
        let config = cfg(json!({ "username": "knobas" }));
        let (_, cursor) = run(&Fake::new(a_corpus()), &config, None).await.unwrap();
        let mut fake = Fake::new(Vec::new());
        fake.whoami = anonymous();
        for previous in [None, Some(cursor)] {
            let mut sink = Walking::default();
            let got = SyncRun {
                api: &fake,
                cfg: &config,
                source_id: "confluence",
                base_url: "http://127.0.0.1:8090",
                now: noon(),
            }
            .run(previous.clone(), &mut sink)
            .await;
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
        let refreshed = refresh_of(&fake, &config, "1").await;
        assert!(
            matches!(
                refreshed,
                Err(SourceError::Unauthorized { status: Some(401) })
            ),
            "{refreshed:?}"
        );
        assert!(
            fake.calls().iter().all(|c| c == "current_user"),
            "nothing is asked after an anonymous answer: {:?}",
            fake.calls()
        );
    }

    /// #2705: an answer that names another account than the configured one
    /// fails the same way; Confluence's usernames are case-blind, so the
    /// configured name in other letters is still the account. A source with
    /// no username refuses only the anonymous answer.
    #[tokio::test]
    async fn an_answer_naming_another_account_fails_the_sync_and_the_refresh() {
        let mut fake = Fake::new(a_corpus());
        fake.whoami = json!({ "username": "pia.berg", "userKey": "k-pia" });
        let config = cfg(json!({ "username": "knobas" }));
        let got = run(&fake, &config, None).await;
        assert!(
            matches!(got, Err(SourceError::Unauthorized { status: Some(401) })),
            "{got:?}"
        );
        let refreshed = refresh_of(&fake, &config, "1").await;
        assert!(
            matches!(
                refreshed,
                Err(SourceError::Unauthorized { status: Some(401) })
            ),
            "{refreshed:?}"
        );
        assert!(
            fake.calls().iter().all(|c| c == "current_user"),
            "{:?}",
            fake.calls()
        );

        let (items, _) = run(&fake, &cfg(json!({})), None).await.unwrap();
        assert!(
            !items.is_empty(),
            "no username: any signed-in account is taken"
        );
        fake.whoami = json!({ "username": "KNOBAS", "userKey": MY_KEY });
        let (items, _) = run(&fake, &config, None).await.unwrap();
        assert!(
            !items.is_empty(),
            "the configured account, in other letters"
        );
    }

    /// A credential the server refuses is refused **before** anything is
    /// emitted, and the fault keeps its class all the way out.
    #[tokio::test]
    async fn a_refused_credential_ends_the_run_with_nothing_in_the_sink() {
        let mut fake = Fake::new(a_corpus());
        fake.fault = Some(SourceError::Unauthorized { status: Some(401) });
        let mut sink = VecSink(Vec::new());
        let got = SyncRun {
            api: &fake,
            cfg: &cfg(json!({})),
            source_id: "confluence",
            base_url: "http://127.0.0.1:8090",
            now: noon(),
        }
        .run(None, &mut sink)
        .await;
        assert!(
            matches!(got, Err(SourceError::Unauthorized { .. })),
            "{got:?}"
        );
        assert!(sink.0.is_empty());
    }

    // -- the run's walk (#1381) -------------------------------------------------

    async fn walk_of(fake: &Fake, cursor: Option<String>) -> (Walking, String) {
        let mut sink = Walking::default();
        let next = SyncRun {
            api: fake,
            cfg: &cfg(json!({ "page_size": 2 })),
            source_id: "confluence",
            base_url: "http://127.0.0.1:8090",
            now: noon(),
        }
        .run(cursor, &mut sink)
        .await
        .expect("the run succeeds");
        (sink, next)
    }

    /// An incremental run over a space larger than one sweep request (#1389)
    /// reports the positions sweep and the page walk as one walk of `pages`:
    /// the sweep's rows over its `totalSize`, then the window's rows on top,
    /// over both totals. The count never goes back and the unit never
    /// changes, so the bar the sweep fills is the one the walk finishes.
    #[tokio::test]
    async fn the_positions_sweep_moves_the_reading_and_the_walk_carries_on_from_it() {
        // 450 pages an hour apart: three sweep requests of 200, and a window
        // (the watermark less two minutes) that holds only the newest page.
        let space: Vec<Value> = (0..450)
            .map(|i| {
                let when = format!("2026-08-{:02}T{:02}:00:00.000Z", 1 + i / 24, i % 24);
                page(&format!("{}", 1000 + i), "p", &when, 1)
            })
            .collect();
        let mut fake = Fake::new(space);
        fake.reports_total = true;
        let (_, cursor) = walk_of(&fake, None).await;
        let before = fake.calls().len();

        let (idle, _) = walk_of(&fake, Some(cursor)).await;

        // The sweep's query is the only one ordered by creation alone.
        let sweeps = fake.calls()[before..]
            .iter()
            .filter(|c| c.contains("created") && !c.contains("id asc"))
            .count();
        assert_eq!(sweeps, 3, "the sweep reads 450 pages in three requests");
        assert!(idle.items.is_empty());
        let pages = |done, of| (done, Some(of), "pages".to_owned());
        let mut expected: Vec<_> = (0..450).map(|done| pages(done, 450)).collect();
        expected.extend([pages(450, 451), pages(451, 451)]);
        assert_eq!(
            idle.readings, expected,
            "0..450 of 450 through the sweep, then the window's one page on top"
        );
    }

    // -- who a mention names (#953) -------------------------------------------

    /// A page whose body says `body`, edited by `tomasz` (key `k-tw`).
    fn page_saying(id: &str, when: &str, body: &str) -> Value {
        let mut p = page(id, id, when, 1);
        p["body"]["storage"]["value"] = json!(body);
        p["version"]["by"] = json!({ "username": "tomasz", "userKey": "k-tw" });
        p
    }

    fn mention(key: &str) -> String {
        format!("<ac:link><ri:user ri:userkey=\"{key}\" /></ac:link>")
    }

    fn user_calls(fake: &Fake) -> Vec<String> {
        fake.calls()
            .into_iter()
            .filter(|c| c.starts_with("user "))
            .collect()
    }

    fn mention_names(item: &SyncItem) -> Vec<Option<String>> {
        use knobas_source::docs::{DocBlock, Inline};
        let doc = crate::blocks::doc_content("page", &item.payload).expect("a page projects");
        let mut blocks: Vec<DocBlock> = doc.blocks;
        for c in doc.comments {
            blocks.extend(c.blocks);
        }
        knobas_source::docs::inlines_mut(&mut blocks)
            .into_iter()
            .filter_map(|i| match i {
                Inline::Mention { name, .. } => Some(name.clone()),
                _ => None,
            })
            .collect()
    }

    /// A lookup that fails for any other reason does not fail the sync, and
    /// ends the lookups for the run rather than asking again per key.
    #[tokio::test]
    async fn a_failing_lookup_stops_the_lookups_and_the_pages_still_sync() {
        let mut fake = Fake::new(vec![
            page_saying(
                "1",
                "2026-08-01T10:00:00.000Z",
                &format!("<p>{}</p>", mention("k-a")),
            ),
            page_saying(
                "2",
                "2026-08-02T10:00:00.000Z",
                &format!("<p>{}</p>", mention("k-b")),
            ),
        ]);
        fake.user_fault = Some(SourceError::protocol("HTTP 429 after the retry budget"));
        let (items, _) = run(&fake, &cfg(json!({})), None).await.unwrap();
        assert_eq!(ids(&items), vec!["1", "2"]);
        assert_eq!(user_calls(&fake), vec!["user k-a"]);
    }

    // -- the refresh: one page read by id (ADR-0031, #2096) -------------------

    async fn refresh_of(
        fake: &Fake,
        cfg: &ConfluenceConfig,
        id: &str,
    ) -> Result<knobas_source::RefreshAnswer, SourceError> {
        SyncRun {
            api: fake,
            cfg,
            source_id: "confluence",
            base_url: "http://127.0.0.1:8090",
            now: noon(),
        }
        .refresh(id)
        .await
    }

    /// Without its comments it would replace the thread the mirror has, and gone it
    /// would take a live page out (#3204).
    #[tokio::test]
    async fn a_refresh_whose_thread_fails_is_an_error_and_never_gone() {
        for status in [404, 403, 500] {
            let mut fake = Fake::new(a_corpus());
            cut_and_refuse(&mut fake, "104", status);
            let error = refresh_of(&fake, &cfg(json!({})), "104")
                .await
                .expect_err("it fails");
            assert_eq!(error.status(), Some(status));
        }
    }

    fn refreshed(answer: knobas_source::RefreshAnswer) -> SyncItem {
        match answer {
            knobas_source::RefreshAnswer::Item(item) => item,
            other => panic!("expected the page, got {other:?}"),
        }
    }

    fn gone(answer: knobas_source::RefreshAnswer) {
        assert!(
            matches!(answer, knobas_source::RefreshAnswer::Gone),
            "expected gone, got {answer:?}"
        );
    }

    /// **A refreshed page is the item a run emits for it**, field for field:
    /// its comments completed where the read did not expand them, and its
    /// mentions named, by the same mapping.
    #[tokio::test]
    async fn a_refreshed_page_is_the_item_a_run_emits_for_it() {
        let mut p = page_saying(
            "104",
            "2026-08-22T10:40:00.000Z",
            &format!("<p>ask {}</p>", mention("k-mara")),
        );
        p.as_object_mut().unwrap().remove("children");
        let mut fake = Fake::new(vec![p, page("105", "Other", "2026-08-23T00:00:00.000Z", 1)]);
        fake.users.insert(
            "k-mara".to_owned(),
            json!({ "type": "known", "userKey": "k-mara", "username": "mara", "displayName": "Mara Lind" }),
        );
        fake.detached_comments.lock().unwrap().insert(
            "104".to_owned(),
            vec![json!({
                "id": "98320",
                "type": "comment",
                "body": { "storage": { "value": "<p>can you add the SLA?</p>" } },
                "version": { "number": 1, "when": "2026-08-23T09:00:00.000Z", "by": { "username": "mara" } }
            })],
        );
        let cfg = cfg(json!({}));
        let (items, _) = run(&fake, &cfg, None).await.unwrap();
        let synced = items.iter().find(|i| i.entity.key == "104").unwrap();

        let item = refreshed(refresh_of(&fake, &cfg, "104").await.unwrap());
        assert_eq!(reads_by_id(&fake), ["content 104"]);
        assert_eq!(item.entity, synced.entity);
        assert_eq!(item.kind, synced.kind);
        assert_eq!(item.title, synced.title);
        assert_eq!(item.body_text, synced.body_text);
        assert_eq!(item.author, synced.author);
        assert_eq!(item.updated_at, synced.updated_at);
        assert_eq!(item.web_url, synced.web_url);
        assert_eq!(item.payload, synced.payload);
        assert!(!item.deleted);
        assert_eq!(
            item.payload["children"]["comment"]["results"][0]["id"], "98320",
            "the comment the read did not expand is completed"
        );
        assert_eq!(mention_names(&item), vec![Some("Mara Lind".to_owned())]);
    }

    /// **A page Confluence answers `404` for is gone**: deleted, or out of
    /// the account's sight, which a run would not deliver either.
    #[tokio::test]
    async fn a_page_confluence_answers_404_for_is_gone() {
        let fake = Fake::new(a_corpus());
        let answer = refresh_of(&fake, &cfg(json!({})), "999").await.unwrap();
        gone(answer);
    }

    /// **A page in the trash is gone**: no run's `type = page` search answers
    /// one, so the mirror must not hold it either. Confluence answers the
    /// read by id with a 404, and the refresh asks the trash nothing.
    #[tokio::test]
    async fn a_trashed_page_is_gone() {
        let mut p = page(
            "104",
            "SEPA payout retry design",
            "2026-08-22T10:40:00.000Z",
            3,
        );
        p["status"] = json!("trashed");
        let fake = Fake::new(vec![p]);
        let answer = refresh_of(&fake, &cfg(json!({})), "104").await.unwrap();
        gone(answer);
        assert_eq!(reads_by_id(&fake), ["content 104"]);
    }

    /// A record that says it is not current is gone too, should the endpoint
    /// ever answer one.
    #[tokio::test]
    async fn a_page_whose_record_is_not_current_is_gone() {
        let mut p = page("104", "SEPA", "2026-08-22T10:40:00.000Z", 3);
        p["status"] = json!("draft");
        let answer = refresh_of(&Fake::new(vec![p]), &cfg(json!({})), "104")
            .await
            .unwrap();
        gone(answer);
    }

    /// **A page moved out of the configured spaces is gone**, as a full sync
    /// would tombstone it; the same page with no space list is the page.
    #[tokio::test]
    async fn a_page_outside_the_configured_spaces_is_gone() {
        let fake = Fake::new(a_corpus());
        let answer = refresh_of(&fake, &cfg(json!({ "spaces": ["OPS"] })), "104")
            .await
            .unwrap();
        gone(answer);
        refreshed(
            refresh_of(&fake, &cfg(json!({ "spaces": ["OPS", "ENG"] })), "104")
                .await
                .unwrap(),
        );
    }

    /// **A record that is not a page is not offered**: this adapter emits one
    /// kind, and a blog post or a comment is not an item of it.
    #[tokio::test]
    async fn a_record_that_is_not_a_page_is_not_offered() {
        let mut p = page("300", "Release notes", "2026-08-22T10:40:00.000Z", 1);
        p["type"] = json!("blogpost");
        let fake = Fake::new(vec![p]);
        let answer = refresh_of(&fake, &cfg(json!({})), "300").await.unwrap();
        assert!(
            matches!(answer, knobas_source::RefreshAnswer::NotOffered),
            "{answer:?}"
        );
    }

    /// **A failed read is an error, never gone** (SPI doc on
    /// `Source::refresh`): a refused credential tombstones nothing.
    #[tokio::test]
    async fn a_failed_read_is_an_error_and_never_gone() {
        let mut fake = Fake::new(a_corpus());
        fake.fault = Some(SourceError::Unauthorized { status: Some(401) });
        let error = refresh_of(&fake, &cfg(json!({})), "104").await.unwrap_err();
        assert!(
            matches!(error, SourceError::Unauthorized { .. }),
            "{error:?}"
        );

        let mut fake = Fake::new(a_corpus());
        fake.fault = Some(SourceError::Protocol {
            status: Some(500),
            message: "HTTP 500".into(),
        });
        let error = refresh_of(&fake, &cfg(json!({})), "104").await.unwrap_err();
        assert!(matches!(error, SourceError::Protocol { .. }), "{error:?}");
    }

    // -- pages gone from Confluence (#3152) -----------------------------------

    /// The searches that ask for pages by id where they are, as their CQL.
    fn id_searches(fake: &Fake) -> Vec<String> {
        fake.calls()
            .iter()
            .filter_map(|c| c.strip_prefix("places ").map(str::to_owned))
            .collect()
    }

    /// The pages read by id, plainly or in the trash, in order.
    fn reads_by_id(fake: &Fake) -> Vec<String> {
        fake.calls()
            .into_iter()
            .filter(|c| c.starts_with("content ") || c.starts_with("trashed "))
            .collect()
    }

    /// One run from `cursor` at `now`: what it handed and said, and where it
    /// ended.
    async fn run_at(
        fake: &Fake,
        cfg: &ConfluenceConfig,
        cursor: &str,
        now: DateTime<Utc>,
    ) -> (Walking, String) {
        let mut sink = Walking::default();
        let next = SyncRun {
            api: fake,
            cfg,
            source_id: "confluence",
            base_url: "http://127.0.0.1:8090",
            now,
        }
        .run(Some(cursor.to_owned()), &mut sink)
        .await
        .expect("the run succeeds");
        (sink, next)
    }

    fn hours(n: i64) -> chrono::Duration {
        chrono::Duration::hours(n)
    }

    fn trash(fake: &Fake, id: &str) {
        for p in fake.pages.lock().unwrap().iter_mut() {
            if p["id"] == json!(id) {
                p["status"] = json!("trashed");
            }
        }
    }

    /// Purged, or out of the account's sight: no read answers it.
    fn purge(fake: &Fake, id: &str) {
        fake.pages.lock().unwrap().retain(|p| p["id"] != json!(id));
    }

    fn edit(fake: &Fake, id: &str, when: &str) {
        for p in fake.pages.lock().unwrap().iter_mut() {
            if p["id"] == json!(id) {
                p["version"]["when"] = json!(when);
                p["version"]["number"] = json!(7);
            }
        }
    }

    /// The ids `position` keeps of the pages in scope.
    fn pages_of(position: &str) -> Vec<String> {
        let position: Value = serde_json::from_str(position).unwrap();
        sorted(
            position["pages"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|id| id.as_str().expect("an id").to_owned())
                .collect(),
        )
    }

    /// The position without the time of its last whole walk.
    fn unstamped(position: &str) -> String {
        let mut position: Value = serde_json::from_str(position).unwrap();
        position.as_object_mut().unwrap().remove("walked_at");
        position.to_string()
    }

    const EVERY: [&str; 5] = ["100", "101", "102", "103", "104"];

    /// The listing of an ordinary run no longer names a page its position
    /// holds, and the page's own read answers 404. Its record in the trash
    /// makes the tombstone, so the row keeps the title and the text.
    #[tokio::test]
    async fn a_page_in_the_trash_leaves_with_the_next_run_under_its_own_title() {
        let fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        trash(&fake, "101");
        let (found, after) = run_at(&fake, &all, &first, noon()).await;
        assert_eq!(ids(&found.items), ["101"]);
        let gone = &found.items[0];
        assert!(gone.deleted);
        assert_eq!(gone.title, "Payments architecture overview");
        assert!(gone.body_text.contains("Payments architecture overview"));
        assert_eq!(gone.payload["space"]["key"], "ENG");
        assert!(found.whole.is_empty(), "{:?}", found.whole);
        assert_eq!(reads_by_id(&fake), ["content 101", "trashed 101"]);
        assert_eq!(pages_of(&after), ["100", "102", "103", "104"]);
        assert_eq!(watermark(&after), watermark(&first));

        let (idle, again) = run_at(&fake, &all, &after, noon()).await;
        assert!(idle.items.is_empty(), "{:?}", ids(&idle.items));
        assert_eq!(again, after);
    }

    /// The comments of a page that is not current are not asked for: the
    /// tombstone has the ones its record carries.
    #[tokio::test]
    async fn a_trashed_page_is_not_asked_for_its_comments() {
        let mut corpus = a_corpus();
        corpus[1] = page_without_comments("101", "Payments", "2026-08-11T00:00:00.000Z", 1);
        let fake = Fake::new(corpus);
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        trash(&fake, "101");
        let before = fake.calls().len();
        let (found, _) = run_at(&fake, &all, &first, noon()).await;
        assert_eq!(ids(&found.items), ["101"]);
        assert!(found.items[0].deleted);
        assert!(
            !fake.calls()[before..].iter().any(|c| c == "comments 101"),
            "{:?}",
            fake.calls()
        );
    }

    /// Nothing but a trashed page with its title and body makes a tombstone.
    /// Anything else is treated as a page that answers 404 on both reads.
    #[tokio::test]
    async fn a_trash_read_that_answers_no_trashed_page_makes_no_tombstone() {
        let record = || {
            let mut p = page("101", "Payments", "2026-08-11T00:00:00.000Z", 1);
            p["status"] = json!("trashed");
            p
        };
        let mut current = record();
        current["status"] = json!("current");
        let mut untitled = record();
        untitled["title"] = json!("");
        let mut bodiless = record();
        bodiless.as_object_mut().unwrap().remove("body");
        let mut another_kind = record();
        another_kind["type"] = json!("blogpost");
        for answered in [current, untitled, bodiless, another_kind] {
            let mut fake = Fake::new(a_corpus());
            let all = cfg(json!({}));
            let (_, first) = run(&fake, &all, None).await.unwrap();
            purge(&fake, "101");
            fake.trash = Trash::Answers(answered.clone());
            let (waits, again) = run_at(&fake, &all, &first, noon()).await;
            assert!(waits.items.is_empty(), "{answered}: {:?}", waits.items);
            assert_eq!(again, first);
        }
    }

    /// The trash read can only improve a tombstone, so its failure fails
    /// nothing. The page is gone by its own read, and the whole walk takes it.
    #[tokio::test]
    async fn a_failed_trash_read_costs_a_walk_and_not_the_run() {
        for status in [400, 500] {
            let mut fake = Fake::new(a_corpus());
            let all = cfg(json!({}));
            let (_, first) = run(&fake, &all, None).await.unwrap();
            trash(&fake, "101");
            fake.trash = Trash::Fails(status);
            let (walked, _) = run_at(&fake, &all, &unstamped(&first), noon()).await;
            assert_eq!(ids(&walked.items), ["100", "102", "103", "104"]);
            assert!(walked.items.iter().all(|i| !i.deleted));
            assert_eq!(walked.whole, [crate::KIND_PAGE]);
        }
    }

    /// With no record there is nothing to make a tombstone from but an id,
    /// and one made from that would blank the row. So the run walks whole and
    /// says so, and the sweep takes the page with its row as it stands.
    #[tokio::test]
    async fn a_page_confluence_answers_404_for_makes_the_run_walk_whole() {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        purge(&fake, "101");
        fake.trash = Trash::Hidden;
        let (walked, after) = run_at(&fake, &all, &unstamped(&first), noon()).await;
        assert_eq!(ids(&walked.items), ["100", "102", "103", "104"]);
        assert!(walked.items.iter().all(|i| !i.deleted));
        assert_eq!(walked.whole, [crate::KIND_PAGE]);
        assert_eq!(pages_of(&after), ["100", "102", "103", "104"]);
        let (idle, again) = run_at(&fake, &all, &after, noon()).await;
        assert!(idle.items.is_empty() && idle.whole.is_empty());
        assert_eq!(again, after);
    }

    /// That walk reads the search index too, and the sweep after it takes what
    /// the walk did not hand. A page the index lacks and Confluence still
    /// answers is read by its id and handed with the rest.
    #[tokio::test]
    async fn a_due_walk_keeps_a_page_the_index_lacks_and_confluence_answers_current() {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        purge(&fake, "101");
        *fake.unlisted.lock().unwrap() = vec!["102"];
        fake.trash = Trash::Hidden;
        let due = noon() + hours(24);
        let (walked, after) = run_at(&fake, &all, &first, due).await;
        assert_eq!(walked.whole, [crate::KIND_PAGE]);
        assert_eq!(sorted(ids(&walked.items)), ["100", "102", "103", "104"]);
        assert!(walked.items.iter().all(|i| !i.deleted));
        assert_eq!(pages_of(&after), ["100", "102", "103", "104"]);
        assert!(
            !reads_by_id(&fake)
                .iter()
                .any(|read| ["content 100", "content 103", "content 104"].contains(&read.as_str())),
            "a page the walk met is not read again: {:?}",
            reads_by_id(&fake)
        );
        assert!(id_searches(&fake).is_empty(), "{:?}", fake.calls());
        let (idle, again) = run_at(&fake, &all, &after, due).await;
        assert!(idle.items.is_empty(), "{:?}", ids(&idle.items));
        assert_eq!(again, after);
    }

    /// The walk is held to what it met itself. The listing the run began on
    /// may name a page the index has dropped since.
    #[tokio::test]
    async fn a_page_the_listing_named_and_the_walk_lost_is_kept() {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        purge(&fake, "101");
        fake.lost_by_the_walk = vec!["102"];
        fake.trash = Trash::Hidden;
        let (walked, after) = run_at(&fake, &all, &first, noon() + hours(24)).await;
        assert_eq!(walked.whole, [crate::KIND_PAGE]);
        assert_eq!(sorted(ids(&walked.items)), ["100", "102", "103", "104"]);
        assert_eq!(pages_of(&after), ["100", "102", "103", "104"]);
    }

    /// One that answers from a space out of scope is not handed, so the sweep
    /// takes it with its row as it stands.
    #[tokio::test]
    async fn a_page_out_of_scope_after_a_due_walk_is_left_to_the_sweep() {
        let mut fake = Fake::new(vec![
            page_in("ENG", "100", "2026-08-17T10:00:00.000Z"),
            page_in("ENG", "101", "2026-08-18T10:00:00.000Z"),
            page_in("ENG", "103", "2026-08-22T11:48:00.000Z"),
        ]);
        let eng = cfg(json!({ "spaces": ["ENG"] }));
        let (_, first) = run(&fake, &eng, None).await.unwrap();
        purge(&fake, "100");
        fake.pages.lock().unwrap()[0]["space"]["key"] = json!("OPS");
        fake.trash = Trash::Hidden;
        let (walked, after) = run_at(&fake, &eng, &first, noon() + hours(24)).await;
        assert_eq!(walked.whole, [crate::KIND_PAGE]);
        assert_eq!(ids(&walked.items), ["103"]);
        assert_eq!(pages_of(&after), ["103"]);
    }

    /// The comment index can still name a page that is in the trash. The page
    /// is handed gone already, and the comment walk doesn't ask for it again.
    #[tokio::test]
    async fn a_comment_still_listed_on_a_trashed_page_does_not_fail_the_run() {
        let fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        a_comment_lands_on(
            &fake,
            "101",
            plain_comment("900", "2026-08-22T10:45:00.000Z", 1, "mara", "Late."),
        );
        trash(&fake, "101");
        let (found, _) = run_at(&fake, &all, &first, noon()).await;
        assert_eq!(ids(&found.items), ["101"]);
        assert!(found.items[0].deleted);
    }

    /// The comment index can lag the page's own answer. A page the due walk
    /// left to the sweep is not asked for by the comment walk, which would
    /// hand one out of scope as live and fail the run on a 404.
    #[tokio::test]
    async fn a_comment_still_listed_does_not_undo_what_a_due_walk_found() {
        let mut fake = Fake::new(vec![
            page_in("ENG", "100", "2026-08-17T10:00:00.000Z"),
            page_in("ENG", "101", "2026-08-18T10:00:00.000Z"),
            page_in("ENG", "103", "2026-08-22T11:48:00.000Z"),
        ]);
        let eng = cfg(json!({ "spaces": ["ENG"] }));
        let (_, first) = run(&fake, &eng, None).await.unwrap();
        for (comment, page) in [("900", "100"), ("901", "101")] {
            let late = plain_comment(comment, "2026-08-22T11:50:00.000Z", 1, "mara", "Late.");
            a_comment_lands_on(&fake, page, late);
        }
        purge(&fake, "100");
        fake.pages.lock().unwrap()[0]["space"]["key"] = json!("OPS");
        fake.trash = Trash::Hidden;
        let (walked, _) = run_at(&fake, &eng, &first, noon() + hours(24)).await;
        assert_eq!(ids(&walked.items), ["103"]);
    }

    /// Nor is one that waits for its walk.
    #[tokio::test]
    async fn a_comment_still_listed_on_a_waiting_page_does_not_fail_the_run() {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        let late = plain_comment("900", "2026-08-22T10:45:00.000Z", 1, "mara", "Late.");
        a_comment_lands_on(&fake, "101", late);
        purge(&fake, "101");
        fake.trash = Trash::Hidden;
        let (waits, again) = run_at(&fake, &all, &first, noon()).await;
        assert!(waits.items.is_empty(), "{:?}", ids(&waits.items));
        assert_eq!(again, first);
    }

    /// The newest page gone, or an index that answers only old ones: the
    /// watermark stays, or the next window would open as far back as they are.
    #[tokio::test]
    async fn a_due_walk_never_moves_the_watermark_back() {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        purge(&fake, "104");
        fake.trash = Trash::Hidden;
        let due = noon() + hours(24);
        let (walked, after) = run_at(&fake, &all, &first, due).await;
        assert_eq!(walked.whole, [crate::KIND_PAGE]);
        assert_eq!(watermark(&after), watermark(&first));
        let (idle, again) = run_at(&fake, &all, &after, due).await;
        assert!(idle.items.is_empty(), "{:?}", ids(&idle.items));
        assert_eq!(again, after);
    }

    /// Such a walk is made once in 24 hours. Until it is due, a page without
    /// a record waits in the position and every run asks for it again.
    #[tokio::test]
    async fn a_second_page_gone_within_a_day_waits_for_its_walk() {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        purge(&fake, "101");
        fake.trash = Trash::Hidden;
        let nearly = noon() + hours(24) - chrono::Duration::seconds(1);
        for now in [noon(), noon() + hours(1), nearly] {
            let (waits, again) = run_at(&fake, &all, &first, now).await;
            assert!(waits.items.is_empty(), "{:?}", ids(&waits.items));
            assert!(waits.whole.is_empty(), "{:?}", waits.whole);
            assert_eq!(again, first);
        }
        let (walked, after) = run_at(&fake, &all, &first, noon() + hours(24)).await;
        assert_eq!(walked.whole, [crate::KIND_PAGE]);
        assert_eq!(walked.items.len(), 4);

        // The walk starts the day again.
        purge(&fake, "102");
        let (waits, again) = run_at(&fake, &all, &after, noon() + hours(47)).await;
        assert!(waits.items.is_empty() && waits.whole.is_empty());
        assert_eq!(again, after);
    }

    #[tokio::test]
    async fn a_waiting_page_stays_in_the_position_while_another_changes() {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        purge(&fake, "101");
        fake.trash = Trash::Hidden;
        edit(&fake, "103", "2026-08-22T11:00:00.000Z");
        let (handed, after) = run_at(&fake, &all, &first, noon() + hours(1)).await;
        assert_eq!(ids(&handed.items), ["103"]);
        assert_eq!(pages_of(&after), EVERY);
        let (walked, _) = run_at(&fake, &all, &after, noon() + hours(24)).await;
        assert_eq!(walked.whole, [crate::KIND_PAGE], "the stamp is the walk's");
    }

    /// A clock set back leaves a stamp from the future. It must not put the
    /// walk off until that time comes again.
    #[tokio::test]
    async fn a_stamp_later_than_now_does_not_hold_the_walk() {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        purge(&fake, "101");
        fake.trash = Trash::Hidden;
        let (walked, _) = run_at(&fake, &all, &first, noon() - hours(1)).await;
        assert_eq!(walked.whole, [crate::KIND_PAGE]);
    }

    /// The listing is the search index, which lags and is rebuilt. A page it
    /// lacks that Confluence answers as current is kept, and nothing is
    /// handed for it.
    #[tokio::test]
    async fn a_page_the_listing_lacks_and_confluence_answers_current_is_kept() {
        let fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        *fake.unlisted.lock().unwrap() = vec!["101"];
        let (idle, again) = run_at(&fake, &all, &first, noon()).await;
        assert!(idle.items.is_empty(), "{:?}", ids(&idle.items));
        assert_eq!(again, first);
        assert_eq!(reads_by_id(&fake), ["content 101"], "the plain read alone");

        edit(&fake, "103", "2026-08-22T11:00:00.000Z");
        let (_, after) = run_at(&fake, &all, &first, noon()).await;
        assert_eq!(pages_of(&after), EVERY);
    }

    /// A page moved to a space the source does not read answers its record
    /// from there. It is handed gone from that record, as is one whose record
    /// says it is not current.
    #[tokio::test]
    async fn a_page_moved_out_of_the_spaces_leaves_with_the_next_run() {
        let moved = |p: &mut Value| p["space"]["key"] = json!("OPS");
        let archived = |p: &mut Value| p["status"] = json!("archived");
        let changes: [&dyn Fn(&mut Value); 2] = [&moved, &archived];
        for change in changes {
            let fake = Fake::new(two_spaces());
            let eng = cfg(json!({ "spaces": ["ENG"] }));
            let (_, first) = run(&fake, &eng, None).await.unwrap();
            for p in fake.pages.lock().unwrap().iter_mut() {
                if p["id"] == json!("101") {
                    change(p);
                }
            }
            *fake.unlisted.lock().unwrap() = vec!["101"];
            let (found, after) = run_at(&fake, &eng, &first, noon()).await;
            assert_eq!(ids(&found.items), ["101"]);
            assert!(found.items[0].deleted);
            assert_eq!(found.items[0].title, "ENG 101");
            assert_eq!(pages_of(&after), ["103"]);
        }
    }

    /// A position from before the list compares nothing: it names no page, so
    /// it can't say one is missing. It gains the list with the next run that
    /// hands something.
    #[tokio::test]
    async fn a_position_without_its_pages_compares_nothing_and_records_them() {
        let fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        let mut old: Value = serde_json::from_str(&unstamped(&first)).unwrap();
        old.as_object_mut().unwrap().remove("pages");
        let old = old.to_string();
        let (idle, again) = run_at(&fake, &all, &old, noon()).await;
        assert!(idle.items.is_empty(), "{:?}", ids(&idle.items));
        assert_eq!(again, old);
        assert!(reads_by_id(&fake).is_empty(), "{:?}", fake.calls());

        edit(&fake, "103", "2026-08-22T11:00:00.000Z");
        let (handed, after) = run_at(&fake, &all, &old, noon()).await;
        assert_eq!(ids(&handed.items), ["103"], "and no other page");
        assert_eq!(pages_of(&after), EVERY);
        assert!(field(&after, "unswept").is_null(), "{after}");
    }

    /// Restored, a page is listed again and may have made no new version, so
    /// the window does not reach it. The position does not name it, and that
    /// is what brings its row back.
    #[tokio::test]
    async fn a_page_back_from_the_trash_is_handed_again() {
        let fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        trash(&fake, "101");
        let (_, without) = run_at(&fake, &all, &first, noon()).await;
        for p in fake.pages.lock().unwrap().iter_mut() {
            p.as_object_mut().unwrap().remove("status");
        }
        let (back, after) = run_at(&fake, &all, &without, noon()).await;
        assert_eq!(ids(&back.items), ["101"]);
        assert!(!back.items[0].deleted);
        assert_eq!(pages_of(&after), EVERY);
        let (idle, again) = run_at(&fake, &all, &after, noon()).await;
        assert!(idle.items.is_empty(), "{:?}", ids(&idle.items));
        assert_eq!(again, after);
    }

    /// A 401 is about the credential, so it fails the run as on any read.
    #[tokio::test]
    async fn a_401_on_a_missing_page_fails_the_run() {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        *fake.unlisted.lock().unwrap() = vec!["101"];
        fake.content_fails_for = vec![("101", 401)];
        let error = run(&fake, &all, Some(first)).await.unwrap_err();
        assert!(
            matches!(error, SourceError::Unauthorized { status: Some(401) }),
            "{error:?}"
        );
    }

    /// A 403 on one page is an answer about that page. It doesn't say the
    /// page is gone, and the account was confirmed in the same run, so the
    /// page is kept and the run goes on.
    #[tokio::test]
    async fn a_missing_page_confluence_refuses_is_kept_and_the_run_goes_on() {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        *fake.unlisted.lock().unwrap() = vec!["101"];
        fake.content_fails_for = vec![("101", 403)];
        edit(&fake, "103", "2026-08-22T11:00:00.000Z");
        let (handed, after) = run_at(&fake, &all, &first, noon()).await;
        assert_eq!(ids(&handed.items), ["103"]);
        assert!(!handed.items[0].deleted);
        assert_eq!(pages_of(&after), EVERY);
        assert_eq!(owed_by(&after), json!(["101"]));
        let (idle, again) = run_at(&fake, &all, &after, noon()).await;
        assert!(idle.items.is_empty(), "{:?}", ids(&idle.items));
        assert_eq!(again, after);
    }

    /// Nor does it cost a whole walk, however long ago the last one was. The
    /// trash is not asked about a page that may well be live.
    #[tokio::test]
    async fn a_refused_page_never_makes_the_walk_due() {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        *fake.unlisted.lock().unwrap() = vec!["101"];
        fake.content_fails_for = vec![("101", 403)];
        let (idle, again) = run_at(&fake, &all, &unstamped(&first), noon()).await;
        assert!(idle.items.is_empty() && idle.whole.is_empty());
        assert_eq!(again, unstamped(&first));
        assert_eq!(reads_by_id(&fake), ["content 101"]);
    }

    /// A space that turns 403 would otherwise cost a read for each of its
    /// pages on every run.
    #[tokio::test]
    async fn refused_pages_count_toward_the_ten() {
        let (mut fake, first) = a_wiki_out_of_sight(12).await;
        fake.content_status = Some(403);
        let (idle, again) = run_at(&fake, &cfg(json!({})), &first, noon()).await;
        assert!(idle.items.is_empty() && idle.whole.is_empty());
        assert_eq!(again, first);
        assert_eq!(reads_by_id(&fake).len(), 10, "{:?}", reads_by_id(&fake));
    }

    /// The comment walk doesn't ask for it again.
    #[tokio::test]
    async fn a_comment_on_a_refused_page_does_not_fail_the_run() {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        let late = plain_comment("900", "2026-08-22T10:45:00.000Z", 1, "mara", "Late.");
        a_comment_lands_on(&fake, "101", late);
        *fake.unlisted.lock().unwrap() = vec!["101"];
        fake.content_fails_for = vec![("101", 403)];
        let (idle, again) = run_at(&fake, &all, &first, noon()).await;
        assert!(idle.items.is_empty(), "{:?}", ids(&idle.items));
        assert_eq!(again, first);
    }

    /// After a due walk there is no record to hand for a refused page, and
    /// the sweep would take it. So the run doesn't say the pages were walked
    /// whole: nothing is swept, every page stays named, and the next try is a
    /// day away.
    #[tokio::test]
    async fn a_page_refused_after_a_due_walk_stops_the_sweep_and_stays_named() {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        purge(&fake, "101");
        fake.lost_by_the_walk = vec!["102"];
        fake.trash = Trash::Hidden;
        fake.content_fails_for = vec![("102", 403)];
        let due = noon() + hours(24);
        let (walked, after) = run_at(&fake, &all, &first, due).await;
        assert_eq!(ids(&walked.items), ["100", "103", "104"]);
        assert!(walked.whole.is_empty(), "{:?}", walked.whole);
        assert_eq!(pages_of(&after), ["100", "102", "103", "104"]);
        assert_eq!(field(&after, "unswept"), json!(true), "101's row waits");
        let held: Value = serde_json::from_str(&after).unwrap();
        assert_eq!(held["walked_at"], json!("2026-08-24T12:00:00Z"));

        // Owed, it is read again with the moved pages, by a search.
        assert_eq!(owed_by(&after), json!(["102"]));
        let (handed, after) = run_at(&fake, &all, &after, due + hours(1)).await;
        assert_eq!(ids(&handed.items), ["102"]);
        assert!(handed.whole.is_empty(), "{:?}", handed.whole);
        // The refusal over, the next due walk is swept after.
        fake.content_fails_for.clear();
        let (walked, after) = run_at(&fake, &all, &after, due + hours(24)).await;
        assert_eq!(walked.whole, [crate::KIND_PAGE]);
        assert_eq!(pages_of(&after), ["100", "102", "103", "104"]);
    }

    /// A backfill hands nothing as gone. Its position keeps the page its walk
    /// did not list, and the time of the last whole walk that was swept after.
    #[tokio::test]
    async fn a_backfill_keeps_in_its_position_the_page_its_walk_did_not_list() {
        let fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        trash(&fake, "101");
        let (handed, position) = backfill(&fake, &all, &first).await;
        assert_eq!(handed, ["100", "102", "103", "104"]);
        assert_eq!(pages_of(&position), EVERY);
        let stamp =
            |position: &str| serde_json::from_str::<Value>(position).unwrap()["walked_at"].clone();
        assert_eq!(stamp(&first), json!("2026-08-23T12:00:00Z"));
        assert_eq!(stamp(&position), stamp(&first));
        let (_, unswept) = backfill(&fake, &all, &unstamped(&first)).await;
        assert!(stamp(&unswept).is_null(), "{unswept}");

        let mut after = String::new();
        for _ in 0..2 {
            let (found, next) = run_at(&fake, &all, &position, noon()).await;
            assert_eq!(ids(&found.items), ["101"]);
            assert!(found.items[0].deleted);
            after = next;
        }
        let (idle, again) = run_at(&fake, &all, &after, noon()).await;
        assert!(idle.items.is_empty(), "gone once: {:?}", ids(&idle.items));
        assert_eq!(again, after);
    }

    /// The walk may find no page at all. A run that handed nothing returns
    /// the cursor it was given (battery clause 2), and the engine sweeps no
    /// kind a run handed nothing of, so the last page stays named and leaves
    /// once there is another.
    #[tokio::test]
    async fn a_due_walk_that_meets_no_page_returns_its_cursor() {
        let mut fake = Fake::new(vec![page("100", "Alone", "2026-07-02T00:00:00.000Z", 1)]);
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        purge(&fake, "100");
        fake.trash = Trash::Hidden;
        let due = noon() + hours(24);
        let (empty, again) = run_at(&fake, &all, &first, due).await;
        assert!(empty.items.is_empty() && empty.whole.is_empty());
        assert_eq!(again, first);
        let another = page("101", "Another", "2026-08-01T00:00:00.000Z", 1);
        fake.pages.lock().unwrap().push(another);
        let (walked, after) = run_at(&fake, &all, &again, due).await;
        assert_eq!(ids(&walked.items), ["101"]);
        assert_eq!(walked.whole, [crate::KIND_PAGE]);
        assert_eq!(pages_of(&after), ["101"]);
    }

    /// A corpus of `n` pages the account then loses sight of, and the position
    /// a run left while it saw them.
    async fn a_wiki_out_of_sight(n: usize) -> (Fake, String) {
        let (mut fake, first) = a_wiki(n).await;
        fake.pages.lock().unwrap().clear();
        fake.trash = Trash::Hidden;
        (fake, first)
    }

    /// `n` pages, `100` on, and the position a full sync of them left.
    async fn a_wiki(n: usize) -> (Fake, String) {
        let corpus: Vec<Value> = (0..n)
            .map(|i| {
                let when = format!("2026-08-01T{i:02}:00:00.000Z");
                let mut p = page(&(100 + i).to_string(), "Seen once", &when, 1);
                p["extensions"] = json!({ "position": i });
                p
            })
            .collect();
        let fake = Fake::new(corpus);
        let (_, first) = run(&fake, &cfg(json!({})), None).await.unwrap();
        fake.calls.lock().unwrap().clear();
        (fake, first)
    }

    /// Where the walk meets no page the engine sweeps nothing, so there is no
    /// live page to protect from it. Reading every page the position names
    /// would be as many requests, on every run for as long as it lasts.
    #[tokio::test]
    async fn a_due_walk_that_meets_no_page_reads_none_by_id_after_it() {
        let (fake, first) = a_wiki_out_of_sight(20).await;
        let due = noon() + hours(24);
        for _ in 0..2 {
            fake.calls.lock().unwrap().clear();
            let (empty, again) = run_at(&fake, &cfg(json!({})), &first, due).await;
            assert!(empty.items.is_empty() && empty.whole.is_empty());
            assert_eq!(again, first);
            assert_eq!(reads_by_id(&fake), ["content 100", "trashed 100"]);
        }
    }

    /// A page only its comment led to is handed on such a run. Said whole,
    /// that one page would have the engine retire every other.
    #[tokio::test]
    async fn a_comment_cannot_make_an_empty_due_walk_whole() {
        let (fake, first) = a_wiki_out_of_sight(3).await;
        let new = page("200", "Not listed yet", "2026-08-01T03:00:00.000Z", 1);
        fake.pages.lock().unwrap().push(new);
        let note = plain_comment("900", "2026-08-01T04:00:00.000Z", 1, "mara", "New.");
        a_comment_lands_on(&fake, "200", note);
        *fake.unlisted.lock().unwrap() = vec!["200"];
        let due = noon() + hours(24);
        let (handed, after) = run_at(&fake, &cfg(json!({})), &first, due).await;
        assert_eq!(ids(&handed.items), ["200"]);
        assert!(handed.whole.is_empty(), "{:?}", handed.whole);
        assert_eq!(pages_of(&after), ["100", "101", "102", "200"]);
        let (before, after): (Value, Value) = (
            serde_json::from_str(&first).unwrap(),
            serde_json::from_str(&after).unwrap(),
        );
        assert_eq!(after["walked_at"], before["walked_at"]);
        assert_eq!(after["positions"], before["positions"]);
    }

    /// While the walk is not due, a run asks for ten pages that answer no
    /// record and lets the rest wait with them.
    #[tokio::test]
    async fn a_run_stops_asking_after_ten_pages_gone_without_a_record() {
        let (fake, first) = a_wiki_out_of_sight(12).await;
        let (waits, again) = run_at(&fake, &cfg(json!({})), &first, noon()).await;
        assert!(waits.items.is_empty() && waits.whole.is_empty());
        assert_eq!(again, first);
        assert_eq!(reads_by_id(&fake).len(), 20, "{:?}", reads_by_id(&fake));
        assert_eq!(pages_of(&again).len(), 12);
    }

    #[tokio::test]
    async fn a_second_backfill_still_keeps_the_page() {
        let fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        trash(&fake, "101");
        let (_, position) = backfill(&fake, &all, &first).await;
        let (_, position) = backfill(&fake, &all, &position).await;
        let (found, _) = run_at(&fake, &all, &position, noon()).await;
        assert_eq!(ids(&found.items), ["101"]);
        assert!(found.items[0].deleted);
    }

    // -- a whole walk after a changed space list (#3171) ----------------------

    fn spaces(keys: &[&str]) -> ConfluenceConfig {
        cfg(json!({ "spaces": keys }))
    }

    /// `two_spaces` synced under both, and the position that leaves. The calls
    /// of that sync are dropped from the log.
    async fn synced_under_both() -> (Fake, String) {
        let fake = Fake::new(two_spaces());
        let (_, cursor) = run(&fake, &spaces(&["ENG", "OPS"]), None).await.unwrap();
        fake.calls.lock().unwrap().clear();
        (fake, cursor)
    }

    fn field(position: &str, name: &str) -> Value {
        serde_json::from_str::<Value>(position).unwrap()[name].clone()
    }

    /// A new page in `ENG` that the search doesn't list, with a comment at
    /// `when` that it does.
    fn only_a_comment_leads_to(fake: &Fake, id: &'static str, when: &str) {
        let new = page_in("ENG", id, "2026-08-18T09:00:00.000Z");
        fake.pages.lock().unwrap().push(new);
        a_comment_lands_on(fake, id, plain_comment("950", when, 1, "mara", "New."));
        fake.unlisted.lock().unwrap().push(id);
    }

    /// The walk under the new list reads the search index, and the sweep after
    /// it retires what it did not hand. The old position still names every
    /// page, so one the index lacks is read by its id and handed. A page of
    /// the space taken out is settled by a search that says where it is.
    #[tokio::test]
    async fn a_changed_list_keeps_a_page_the_index_lacks_and_confluence_answers_current() {
        let (fake, cursor) = synced_under_both().await;
        *fake.unlisted.lock().unwrap() = vec!["103"];
        let eng = spaces(&["ENG"]);
        let (walked, after) = run_at(&fake, &eng, &cursor, noon()).await;
        assert_eq!(sorted(ids(&walked.items)), ["101", "103"]);
        assert!(walked.items.iter().all(|i| !i.deleted));
        assert_eq!(walked.whole, [crate::KIND_PAGE]);
        assert_eq!(field(&after, "scope"), json!("space in (\"ENG\")"));
        assert_eq!(pages_of(&after), ["101", "103"]);
        assert_eq!(id_searches(&fake), ["type = page AND id in (102, 103)"]);
        assert_eq!(reads_by_id(&fake), ["content 103"]);

        fake.calls.lock().unwrap().clear();
        let (idle, again) = run_at(&fake, &eng, &after, noon()).await;
        assert!(idle.items.is_empty() && idle.whole.is_empty());
        assert_eq!(again, after);
        assert!(id_searches(&fake).is_empty(), "an ordinary run again");
        assert_eq!(reads_by_id(&fake), ["content 103"], "still not listed");
    }

    /// Only a record that names a space outside the list settles its page.
    #[tokio::test]
    async fn a_search_record_that_names_no_space_settles_nothing() {
        let (mut fake, cursor) = synced_under_both().await;
        fake.lost_by_the_walk = vec!["103"];
        fake.spaces_unsaid = true;
        let (walked, after) = run_at(&fake, &spaces(&["ENG"]), &cursor, noon()).await;
        assert_eq!(sorted(ids(&walked.items)), ["101", "103"]);
        assert_eq!(reads_by_id(&fake), ["content 102", "content 103"]);
        assert_eq!(pages_of(&after), ["101", "103"]);
    }

    /// Nor does one that names a space in the list: the walk lost the page,
    /// and the read by id is what hands it.
    #[tokio::test]
    async fn a_page_the_walk_lost_and_the_search_places_in_the_list_is_read_and_handed() {
        let (mut fake, cursor) = synced_under_both().await;
        fake.lost_by_the_walk = vec!["103"];
        let (walked, _) = run_at(&fake, &spaces(&["ENG"]), &cursor, noon()).await;
        assert_eq!(sorted(ids(&walked.items)), ["101", "103"]);
        assert_eq!(walked.whole, [crate::KIND_PAGE]);
        assert_eq!(reads_by_id(&fake), ["content 103"]);
    }

    #[tokio::test]
    async fn a_widened_list_keeps_a_page_the_index_lacks() {
        let fake = Fake::new(two_spaces());
        let (_, cursor) = run(&fake, &spaces(&["ENG"]), None).await.unwrap();
        *fake.unlisted.lock().unwrap() = vec!["101"];
        let both = spaces(&["ENG", "OPS"]);
        let (walked, after) = run_at(&fake, &both, &cursor, noon()).await;
        assert_eq!(sorted(ids(&walked.items)), ["101", "102", "103"]);
        assert_eq!(walked.whole, [crate::KIND_PAGE]);
        assert_eq!(pages_of(&after), ["101", "102", "103"]);
    }

    /// No page is outside an empty list, so there is nothing to search for.
    #[tokio::test]
    async fn a_list_emptied_to_every_space_reads_each_unmet_page_by_id() {
        let fake = Fake::new(two_spaces());
        let (_, cursor) = run(&fake, &spaces(&["ENG"]), None).await.unwrap();
        *fake.unlisted.lock().unwrap() = vec!["101"];
        let (walked, _) = run_at(&fake, &spaces(&[]), &cursor, noon()).await;
        assert_eq!(sorted(ids(&walked.items)), ["101", "102", "103"]);
        assert_eq!(reads_by_id(&fake), ["content 101"]);
        assert!(id_searches(&fake).is_empty(), "{:?}", fake.calls());
    }

    #[tokio::test]
    async fn a_page_gone_under_a_changed_list_is_left_to_the_sweep() {
        let (fake, cursor) = synced_under_both().await;
        purge(&fake, "103");
        only_a_comment_leads_to(&fake, "200", "2026-08-22T11:50:00.000Z");
        let (walked, after) = run_at(&fake, &spaces(&["ENG"]), &cursor, noon()).await;
        assert_eq!(ids(&walked.items), ["101", "200"]);
        assert!(walked.items.iter().all(|i| !i.deleted));
        assert_eq!(walked.whole, [crate::KIND_PAGE]);
        // The pages handed, and not the ones settled.
        assert_eq!(pages_of(&after), ["101", "200"]);
        assert_eq!(
            reads_by_id(&fake),
            ["content 103", "content 200"],
            "the trash is not asked"
        );
    }

    #[tokio::test]
    async fn the_unmet_pages_are_asked_for_in_groups_of_the_page_size() {
        let mut corpus: Vec<Value> = (1..=5)
            .map(|n| {
                page_in(
                    "ENG",
                    &(100 + n).to_string(),
                    &format!("2026-08-0{n}T10:00:00.000Z"),
                )
            })
            .collect();
        corpus.push(page_in("OPS", "200", "2026-08-19T10:00:00.000Z"));
        let fake = Fake::new(corpus);
        let (_, cursor) = run(&fake, &spaces(&["ENG", "OPS"]), None).await.unwrap();
        let ops = cfg(json!({ "spaces": ["OPS"], "page_size": 2 }));
        let (walked, _) = run_at(&fake, &ops, &cursor, noon()).await;
        assert_eq!(ids(&walked.items), ["200"]);
        assert_eq!(walked.whole, [crate::KIND_PAGE]);
        assert_eq!(
            id_searches(&fake),
            [
                "type = page AND id in (101, 102)",
                "type = page AND id in (103, 104)",
                "type = page AND id in (105)",
            ]
        );
        assert!(reads_by_id(&fake).is_empty(), "{:?}", reads_by_id(&fake));
    }

    /// What the run under `eng` from `cursor` fails with. It said nothing
    /// whole, so nothing is swept.
    async fn failure_of(fake: &Fake, cursor: &str) -> SourceError {
        let mut sink = Walking::default();
        let error = SyncRun {
            api: fake,
            cfg: &spaces(&["ENG"]),
            source_id: "confluence",
            base_url: "http://127.0.0.1:8090",
            now: noon(),
        }
        .run(Some(cursor.to_owned()), &mut sink)
        .await
        .unwrap_err();
        assert!(sink.whole.is_empty(), "{:?}", sink.whole);
        error
    }

    /// That search saves reads and nothing else, so each page is read.
    #[tokio::test]
    async fn a_failed_id_search_settles_nothing_and_fails_no_run() {
        let (mut fake, cursor) = synced_under_both().await;
        fake.id_search_status = Some(500);
        let (walked, after) = run_at(&fake, &spaces(&["ENG"]), &cursor, noon()).await;
        assert_eq!(ids(&walked.items), ["101", "103"]);
        assert_eq!(reads_by_id(&fake), ["content 102"]);
        assert_eq!(walked.whole, [crate::KIND_PAGE]);
        assert_eq!(pages_of(&after), ["101", "103"]);
    }

    #[tokio::test]
    async fn a_401_from_the_id_search_fails_the_run() {
        let (mut fake, cursor) = synced_under_both().await;
        fake.id_search_status = Some(401);
        assert_eq!(failure_of(&fake, &cursor).await.status(), Some(401));
    }

    #[tokio::test]
    async fn a_401_under_a_changed_list_fails_the_run() {
        let (mut fake, cursor) = synced_under_both().await;
        *fake.unlisted.lock().unwrap() = vec!["103"];
        fake.content_fails_for = vec![("103", 401)];
        assert_eq!(failure_of(&fake, &cursor).await.status(), Some(401));
    }

    /// A walk that meets no page is not swept after, so it reads nothing more.
    /// The old cursor comes back as it was: one under the new list would have
    /// lost the names before a walk could use them.
    #[tokio::test]
    async fn a_changed_list_whose_walk_meets_no_page_returns_its_cursor() {
        let (fake, cursor) = synced_under_both().await;
        *fake.unlisted.lock().unwrap() = vec!["102"];
        let ops = spaces(&["OPS"]);
        for _ in 0..2 {
            let (empty, again) = run_at(&fake, &ops, &cursor, noon()).await;
            assert!(empty.items.is_empty() && empty.whole.is_empty());
            assert_eq!(again, cursor);
        }
        assert!(reads_by_id(&fake).is_empty(), "{:?}", reads_by_id(&fake));
        assert!(id_searches(&fake).is_empty(), "{:?}", id_searches(&fake));
        fake.unlisted.lock().unwrap().clear();
        let (walked, after) = run_at(&fake, &ops, &cursor, noon()).await;
        assert_eq!(ids(&walked.items), ["102"]);
        assert_eq!(walked.whole, [crate::KIND_PAGE]);
        assert_eq!(pages_of(&after), ["102"]);
        // That of the pages met, not the other space's newer one.
        assert_eq!(watermark(&after), "2026-08-19T10:00:00Z");
    }

    /// A page only its comment led to is handed on such a run. Said whole, it
    /// would have the engine retire every other page.
    #[tokio::test]
    async fn a_comment_cannot_make_an_empty_walk_under_a_changed_list_whole() {
        let (fake, cursor) = synced_under_both().await;
        let new = page_in("OPS", "200", "2026-08-22T11:50:00.000Z");
        fake.pages.lock().unwrap().push(new);
        let note = plain_comment("900", "2026-08-22T11:55:00.000Z", 1, "mara", "New.");
        a_comment_lands_on(&fake, "200", note);
        *fake.unlisted.lock().unwrap() = vec!["102", "200"];
        let (handed, after) = run_at(&fake, &spaces(&["OPS"]), &cursor, noon() + hours(1)).await;
        assert_eq!(ids(&handed.items), ["200"]);
        assert!(handed.whole.is_empty(), "{:?}", handed.whole);
        assert!(field(&after, "scope").is_null(), "{after}");
        assert_eq!(pages_of(&after), ["101", "102", "103", "200"]);
        assert_eq!(field(&after, "walked_at"), field(&cursor, "walked_at"));
    }

    /// The comment index may still name a page that is gone, or one in the
    /// space taken out. Neither is asked for, though one was never read.
    #[tokio::test]
    async fn a_comment_still_listed_on_a_page_gone_under_a_changed_list_does_not_fail_the_run() {
        let (fake, cursor) = synced_under_both().await;
        for (comment, page) in [("900", "102"), ("901", "103")] {
            let late = plain_comment(comment, "2026-08-22T11:50:00.000Z", 1, "mara", "Late.");
            a_comment_lands_on(&fake, page, late);
        }
        purge(&fake, "103");
        let (walked, _) = run_at(&fake, &spaces(&["ENG"]), &cursor, noon()).await;
        assert_eq!(ids(&walked.items), ["101"]);
        assert_eq!(walked.whole, [crate::KIND_PAGE]);
    }

    /// A backfill sweeps nothing, so it has nothing to protect. It keeps the
    /// names for the run that walks whole and is swept after.
    #[tokio::test]
    async fn a_backfill_under_a_changed_list_keeps_the_names_of_the_position_it_discards() {
        let (fake, cursor) = synced_under_both().await;
        *fake.unlisted.lock().unwrap() = vec!["103"];
        let eng = spaces(&["ENG"]);
        let (handed, position) = backfill(&fake, &eng, &cursor).await;
        assert_eq!(handed, ["101"]);
        assert!(reads_by_id(&fake).is_empty() && id_searches(&fake).is_empty());
        assert!(field(&position, "scope").is_null(), "{position}");
        assert_eq!(pages_of(&position), ["101", "102", "103"]);
        assert_eq!(field(&position, "walked_at"), field(&cursor, "walked_at"));
        let (walked, after) = run_at(&fake, &eng, &position, noon()).await;
        assert_eq!(sorted(ids(&walked.items)), ["101", "103"]);
        assert_eq!(walked.whole, [crate::KIND_PAGE]);
        assert_eq!(pages_of(&after), ["101", "103"]);
    }

    #[tokio::test]
    async fn a_second_backfill_under_a_changed_list_still_keeps_them() {
        let (fake, cursor) = synced_under_both().await;
        *fake.unlisted.lock().unwrap() = vec!["103"];
        let eng = spaces(&["ENG"]);
        let (_, first) = backfill(&fake, &eng, &cursor).await;
        let (_, second) = backfill(&fake, &eng, &first).await;
        let (walked, _) = run_at(&fake, &eng, &second, noon()).await;
        assert_eq!(sorted(ids(&walked.items)), ["101", "103"]);
    }

    /// Garbage names nothing, and the fields of another version are not read:
    /// a bump says they may mean something else. The walk is whole, as before.
    /// One that meets no page gives even such a cursor back as it was.
    #[tokio::test]
    async fn a_position_this_build_cannot_read_names_nothing() {
        let eng = spaces(&["ENG"]);
        let older = json!({ "v": 4, "pages": ["101", "103"], "seen": [] }).to_string();
        for unreadable in ["tidewater-v1", older.as_str()] {
            let fake = Fake::new(two_spaces());
            *fake.unlisted.lock().unwrap() = vec!["103"];
            let (walked, _) = run_at(&fake, &eng, unreadable, noon()).await;
            assert_eq!(ids(&walked.items), ["101"]);
            assert_eq!(walked.whole, [crate::KIND_PAGE]);
            assert!(reads_by_id(&fake).is_empty() && id_searches(&fake).is_empty());

            let (empty, again) = run_at(&Fake::new(Vec::new()), &eng, unreadable, noon()).await;
            assert!(empty.items.is_empty() && empty.whole.is_empty());
            assert_eq!(again, unreadable);
        }
    }

    #[tokio::test]
    async fn a_position_without_its_pages_under_a_changed_list_compares_nothing() {
        let (fake, cursor) = synced_under_both().await;
        let mut old: Value = serde_json::from_str(&cursor).unwrap();
        old.as_object_mut().unwrap().remove("pages");
        let (walked, after) = run_at(&fake, &spaces(&["ENG"]), &old.to_string(), noon()).await;
        assert_eq!(ids(&walked.items), ["101", "103"]);
        assert_eq!(walked.whole, [crate::KIND_PAGE]);
        assert!(reads_by_id(&fake).is_empty() && id_searches(&fake).is_empty());
        assert_eq!(pages_of(&after), ["101", "103"]);
    }

    /// A held run rolls back to the position it was handed, so the accept's
    /// run starts from the same one. It must find the same removal (#3137).
    #[tokio::test]
    async fn two_runs_from_one_position_under_a_changed_list_find_the_same_removal() {
        let (fake, cursor) = synced_under_both().await;
        *fake.unlisted.lock().unwrap() = vec!["103"];
        let mut found = Vec::new();
        for _ in 0..2 {
            fake.calls.lock().unwrap().clear();
            let (walked, after) = run_at(&fake, &spaces(&["ENG"]), &cursor, noon()).await;
            found.push((ids(&walked.items), walked.whole, after, fake.calls()));
        }
        assert_eq!(found[0].0, ["101", "103"]);
        assert_eq!(found[0], found[1]);
    }

    /// A position under the same list may name a page and have no watermark:
    /// the first sync met no page, nor did the next, whose comment walk handed
    /// one. The run from it walks whole too, and compares like the others.
    #[tokio::test]
    async fn a_position_without_a_watermark_keeps_the_page_it_names() {
        let fake = Fake::new(two_spaces());
        let note = plain_comment("900", "2026-08-22T11:50:00.000Z", 1, "mara", "First.");
        a_comment_lands_on(&fake, "101", note);
        *fake.unlisted.lock().unwrap() = vec!["101", "103"];
        let eng = spaces(&["ENG"]);
        let (none, empty) = run(&fake, &eng, None).await.unwrap();
        assert!(none.is_empty(), "{:?}", ids(&none));
        let (first, position) = run(&fake, &eng, Some(empty)).await.unwrap();
        assert_eq!(ids(&first), ["101"]);
        assert!(field(&position, "modified_to").is_null(), "{position}");
        *fake.unlisted.lock().unwrap() = vec!["101"];
        let (walked, after) = run_at(&fake, &eng, &position, noon()).await;
        assert_eq!(sorted(ids(&walked.items)), ["101", "103"]);
        assert_eq!(walked.whole, [crate::KIND_PAGE]);
        assert_eq!(pages_of(&after), ["101", "103"]);
        assert_eq!(
            id_searches(&fake),
            ["type = page AND id in (101)"],
            "asked for its space, though the list is the same"
        );
    }

    // -- a page only the comment walk handed (#3171) --------------------------

    /// The next whole walk's comments may start after the one that led to the
    /// page, and the index may still lack it. Left unnamed, the page would
    /// leave with that walk's sweep.
    #[tokio::test]
    async fn a_page_only_a_comment_led_to_outlives_the_next_whole_walk() {
        let (mut fake, cursor) = synced_under_both().await;
        *fake.unlisted.lock().unwrap() = vec!["103"];
        only_a_comment_leads_to(&fake, "200", "2026-08-22T11:50:00.000Z");
        fake.content_fails_for = vec![("103", 403)];
        let eng = spaces(&["ENG"]);
        let (refused, position) = run_at(&fake, &eng, &cursor, noon()).await;
        assert_eq!(ids(&refused.items), ["101", "200"]);
        assert!(refused.whole.is_empty(), "{:?}", refused.whole);
        assert_eq!(pages_of(&position), ["101", "102", "103", "200"]);

        fake.content_fails_for.clear();
        edit(&fake, "101", "2026-08-22T12:30:00.000Z");
        fake.calls.lock().unwrap().clear();
        // Another list again, so this walk is whole too.
        let more = spaces(&["ENG", "DOCS"]);
        let (walked, after) = run_at(&fake, &more, &position, noon() + hours(1)).await;
        assert_eq!(sorted(ids(&walked.items)), ["101", "103", "200"]);
        assert!(walked.items.iter().all(|i| !i.deleted));
        assert_eq!(walked.whole, [crate::KIND_PAGE]);
        assert_eq!(reads_by_id(&fake), ["content 103", "content 200"]);
        assert_eq!(pages_of(&after), ["101", "103", "200"]);
    }

    /// Named, it is a page like the others: an ordinary run reads it by id
    /// while the listing lacks it, and finds it gone once it is.
    #[tokio::test]
    async fn a_first_sync_names_a_page_only_a_comment_led_to() {
        let fake = Fake::new(two_spaces());
        only_a_comment_leads_to(&fake, "200", "2026-08-22T11:50:00.000Z");
        let eng = spaces(&["ENG"]);
        let (handed, first) = run(&fake, &eng, None).await.unwrap();
        assert_eq!(ids(&handed), ["101", "103", "200"]);
        assert_eq!(pages_of(&first), ["101", "103", "200"]);

        fake.calls.lock().unwrap().clear();
        let (idle, again) = run_at(&fake, &eng, &first, noon()).await;
        assert!(idle.items.is_empty(), "{:?}", ids(&idle.items));
        assert_eq!(again, first);
        assert_eq!(reads_by_id(&fake), ["content 200"]);

        trash(&fake, "200");
        let (found, after) = run_at(&fake, &eng, &first, noon()).await;
        assert_eq!(ids(&found.items), ["200"]);
        assert!(found.items[0].deleted);
        assert_eq!(pages_of(&after), ["101", "103"]);
    }

    #[tokio::test]
    async fn a_due_walk_and_a_backfill_name_a_page_only_a_comment_led_to() {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        purge(&fake, "101");
        fake.trash = Trash::Hidden;
        only_a_comment_leads_to(&fake, "200", "2026-08-22T11:50:00.000Z");
        let met = ["100", "102", "103", "104", "200"];
        let (walked, after) = run_at(&fake, &all, &first, noon() + hours(24)).await;
        assert_eq!(sorted(ids(&walked.items)), met);
        assert_eq!(walked.whole, [crate::KIND_PAGE]);
        assert_eq!(pages_of(&after), met);

        let (handed, position) = backfill(&fake, &all, &first).await;
        assert_eq!(sorted(handed), met);
        assert_eq!(
            pages_of(&position),
            ["100", "101", "102", "103", "104", "200"]
        );
    }

    /// The comment index may still place a comment in a space its page has
    /// left. The mirror holds the page then, so it is named whatever its
    /// record says, and the next run finds it out of scope.
    #[tokio::test]
    async fn a_page_outside_the_list_a_comment_led_to_leaves_on_the_next_run() {
        let fake = Fake::new(two_spaces());
        let note = plain_comment("900", "2026-08-22T11:50:00.000Z", 1, "mara", "Moved.");
        a_comment_lands_on(&fake, "102", note);
        let eng = spaces(&["ENG"]);
        let (handed, first) = run(&fake, &eng, None).await.unwrap();
        assert_eq!(ids(&handed), ["101", "103", "102"]);
        assert_eq!(pages_of(&first), ["101", "102", "103"]);
        let (found, after) = run_at(&fake, &eng, &first, noon()).await;
        assert_eq!(ids(&found.items), ["102"]);
        assert!(found.items[0].deleted);
        assert_eq!(pages_of(&after), ["101", "103"]);
    }

    /// Such a position names no page of a space taken out, so the list is
    /// recorded although a page was refused, and the next run is an ordinary
    /// one.
    #[tokio::test]
    async fn a_page_refused_after_a_first_sync_that_met_no_page_keeps_the_list() {
        let mut fake = Fake::new(two_spaces());
        let note = plain_comment("900", "2026-08-22T11:50:00.000Z", 1, "mara", "First.");
        a_comment_lands_on(&fake, "101", note);
        *fake.unlisted.lock().unwrap() = vec!["101", "103"];
        let eng = spaces(&["ENG"]);
        let (_, empty) = run(&fake, &eng, None).await.unwrap();
        let (_, position) = run(&fake, &eng, Some(empty)).await.unwrap();
        assert_eq!(pages_of(&position), ["101"]);
        assert!(field(&position, "modified_to").is_null(), "{position}");

        *fake.unlisted.lock().unwrap() = vec!["101"];
        only_a_comment_leads_to(&fake, "200", "2026-08-22T11:52:00.000Z");
        fake.content_fails_for = vec![("101", 403)];
        let (walked, after) = run_at(&fake, &eng, &position, noon()).await;
        assert_eq!(ids(&walked.items), ["103", "200"]);
        assert!(walked.whole.is_empty(), "{:?}", walked.whole);
        assert_eq!(field(&after, "scope"), json!("space in (\"ENG\")"));
        assert_eq!(pages_of(&after), ["101", "103", "200"]);
        let (idle, again) = run_at(&fake, &eng, &after, noon()).await;
        assert!(idle.items.is_empty() && idle.whole.is_empty());
        assert_eq!(again, after);
    }

    // -- a run handed no cursor whose page walk met no page (#3182) -----------

    /// The engine sweeps a kind such a run handed one item of, whatever the run
    /// says. So a page that only its comment leads to is not handed, and the
    /// comment walk isn't made.
    #[tokio::test]
    async fn a_run_without_a_cursor_whose_walk_met_no_page_hands_nothing() {
        let fake = Fake::new(Vec::new());
        only_a_comment_leads_to(&fake, "200", "2026-08-22T11:50:00.000Z");
        let mut sink = Walking::default();
        let position = SyncRun {
            api: &fake,
            cfg: &spaces(&["ENG"]),
            source_id: "confluence",
            base_url: "http://127.0.0.1:8090",
            now: noon(),
        }
        .run(None, &mut sink)
        .await
        .unwrap();
        assert!(sink.items.is_empty() && sink.whole.is_empty());
        assert!(
            !fake.calls().iter().any(|c| c.contains("type = comment")),
            "{:?}",
            fake.calls()
        );
        assert!(field(&position, "modified_to").is_null(), "{position}");
        assert!(pages_of(&position).is_empty(), "{position}");
        assert_eq!(field(&position, "scope"), json!("space in (\"ENG\")"));
    }

    /// The next run is handed a position, so the engine goes by what it says.
    #[tokio::test]
    async fn the_run_after_it_hands_what_the_comment_walk_finds_and_says_nothing_whole() {
        let fake = Fake::new(Vec::new());
        only_a_comment_leads_to(&fake, "200", "2026-08-22T11:50:00.000Z");
        let eng = spaces(&["ENG"]);
        let (_, empty) = run(&fake, &eng, None).await.unwrap();
        let (handed, after) = run_at(&fake, &eng, &empty, noon()).await;
        assert_eq!(ids(&handed.items), ["200"]);
        assert!(handed.whole.is_empty(), "{:?}", handed.whole);
        assert_eq!(pages_of(&after), ["200"]);
    }

    // -- a comment on a page a run could not read (#3184) ---------------------

    /// The pages `position` owes.
    fn owed_by(position: &str) -> Value {
        field(position, "owed")
    }

    /// 101 is out of the index and refused, with a comment the index does
    /// list, and another page's edit has carried the watermark past that
    /// comment. The position these runs left.
    async fn a_comment_passed_on_a_refused_page() -> (Fake, String) {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        let late = plain_comment("900", "2026-08-22T10:45:00.000Z", 1, "mara", "Late.");
        a_comment_lands_on(&fake, "101", late);
        *fake.unlisted.lock().unwrap() = vec!["101"];
        fake.content_fails_for = vec![("101", 403)];
        let mut position = first;
        for (id, when) in [
            ("103", "2026-08-22T11:00:00.000Z"),
            ("104", "2026-08-22T11:30:00.000Z"),
        ] {
            edit(&fake, id, when);
            let (handed, after) = run_at(&fake, &all, &position, noon()).await;
            assert_eq!(ids(&handed.items), [id]);
            assert_eq!(owed_by(&after), json!(["101"]));
            position = after;
        }
        assert_eq!(watermark(&position), "2026-08-22T11:30:00Z");
        fake.calls.lock().unwrap().clear();
        (fake, position)
    }

    fn comments_in(item: &SyncItem) -> String {
        item.payload["children"]["comment"].to_string()
    }

    /// The comment is in `seen`, and out of the window besides, so nothing
    /// but the debt brings it.
    #[tokio::test]
    async fn a_comment_on_a_refused_page_arrives_once_the_page_answers() {
        let (mut fake, position) = a_comment_passed_on_a_refused_page().await;
        let all = cfg(json!({}));
        fake.content_fails_for.clear();
        let (handed, after) = run_at(&fake, &all, &position, noon()).await;
        assert_eq!(ids(&handed.items), ["101"]);
        assert!(!handed.items[0].deleted);
        assert!(comments_in(&handed.items[0]).contains("Late."));
        assert!(owed_by(&after).is_null(), "{after}");
        assert_eq!(watermark(&after), watermark(&position));
        assert_eq!(pages_of(&after), EVERY);
        let (idle, again) = run_at(&fake, &all, &after, noon()).await;
        assert!(idle.items.is_empty(), "handed once: {:?}", ids(&idle.items));
        assert_eq!(again, after);
    }

    #[tokio::test]
    async fn an_owed_page_still_refused_leaves_an_idle_run_idle() {
        let (fake, position) = a_comment_passed_on_a_refused_page().await;
        let (idle, again) = run_at(&fake, &cfg(json!({})), &position, noon()).await;
        assert!(idle.items.is_empty(), "{:?}", ids(&idle.items));
        assert_eq!(again, position);
        assert_eq!(reads_by_id(&fake), ["content 101"]);
    }

    /// Listed again, it is read with the moved pages, and by no read of its
    /// own.
    #[tokio::test]
    async fn an_owed_page_the_listing_names_again_is_read_again() {
        let (mut fake, position) = a_comment_passed_on_a_refused_page().await;
        fake.content_fails_for.clear();
        fake.unlisted.lock().unwrap().clear();
        let all = cfg(json!({}));
        let (handed, after) = run_at(&fake, &all, &position, noon()).await;
        assert_eq!(ids(&handed.items), ["101"]);
        assert!(comments_in(&handed.items[0]).contains("Late."));
        assert!(reads_by_id(&fake).is_empty(), "{:?}", reads_by_id(&fake));
        assert!(owed_by(&after).is_null(), "{after}");
        let (idle, again) = run_at(&fake, &all, &after, noon()).await;
        assert!(idle.items.is_empty());
        assert_eq!(again, after);
    }

    /// Handed for another reason, here by its own edit, it brought the comment
    /// with it.
    #[tokio::test]
    async fn an_owed_page_handed_owes_nothing() {
        let (mut fake, position) = a_comment_passed_on_a_refused_page().await;
        fake.content_fails_for.clear();
        fake.unlisted.lock().unwrap().clear();
        edit(&fake, "101", "2026-08-22T11:40:00.000Z");
        let all = cfg(json!({}));
        let (handed, after) = run_at(&fake, &all, &position, noon()).await;
        assert_eq!(ids(&handed.items), ["101"], "once");
        assert!(owed_by(&after).is_null(), "{after}");
    }

    #[tokio::test]
    async fn an_owed_page_found_gone_owes_nothing() {
        let (mut fake, position) = a_comment_passed_on_a_refused_page().await;
        fake.content_fails_for.clear();
        trash(&fake, "101");
        let (found, after) = run_at(&fake, &cfg(json!({})), &position, noon()).await;
        assert_eq!(ids(&found.items), ["101"]);
        assert!(found.items[0].deleted);
        assert!(owed_by(&after).is_null(), "{after}");
    }

    /// A backfill reads nothing by id, so the debt outlives it.
    #[tokio::test]
    async fn a_backfill_carries_what_is_owed() {
        let (mut fake, position) = a_comment_passed_on_a_refused_page().await;
        let all = cfg(json!({}));
        let (handed, after) = backfill(&fake, &all, &position).await;
        assert_eq!(handed, ["100", "102", "103", "104"]);
        assert_eq!(owed_by(&after), json!(["101"]));
        fake.content_fails_for.clear();
        let (handed, _) = run_at(&fake, &all, &after, noon()).await;
        assert_eq!(ids(&handed.items), ["101"]);
    }

    /// A run that hands nothing stores nothing: not the comment it met, and not
    /// the debt. So the next run meets the comment again.
    #[tokio::test]
    async fn a_run_that_hands_nothing_returns_its_cursor_and_meets_the_comment_again() {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        let late = plain_comment("900", "2026-08-22T10:45:00.000Z", 1, "mara", "Late.");
        a_comment_lands_on(&fake, "101", late);
        *fake.unlisted.lock().unwrap() = vec!["101"];
        fake.content_fails_for = vec![("101", 403)];
        let (idle, again) = run_at(&fake, &all, &first, noon()).await;
        assert!(idle.items.is_empty());
        assert_eq!(again, first);
        fake.content_fails_for.clear();
        let (handed, _) = run_at(&fake, &all, &again, noon()).await;
        assert_eq!(ids(&handed.items), ["101"]);
        assert!(comments_in(&handed.items[0]).contains("Late."));
    }

    /// Ten refused pages use up what a run asks for, and the eleventh was not
    /// refused at all. With `asked_to` (#3260), the next run starts behind the
    /// tenth refused page and delivers the eleventh immediately without waiting
    /// for one of the ten to answer.
    #[tokio::test]
    async fn a_comment_on_a_page_not_asked_after_ten_arrives_once_one_of_them_answers() {
        const LOST: [&str; 11] = [
            "100", "101", "102", "103", "104", "105", "106", "107", "108", "109", "110",
        ];
        let (mut fake, first) = a_wiki(12).await;
        let all = cfg(json!({}));
        *fake.unlisted.lock().unwrap() = LOST.to_vec();
        fake.content_fails_for = LOST[..10].iter().map(|id| (*id, 403)).collect();
        let note = plain_comment("900", "2026-08-01T12:00:00.000Z", 1, "mara", "New.");
        a_comment_lands_on(&fake, "110", note);
        edit(&fake, "111", "2026-08-02T00:00:00.000Z");
        let (handed, after) = run_at(&fake, &all, &first, noon()).await;
        assert_eq!(ids(&handed.items), ["111"]);
        assert!(!reads_by_id(&fake).contains(&"content 110".to_owned()));
        assert_eq!(owed_by(&after), json!(LOST));
        assert_eq!(field(&after, "asked_to"), json!("109"));

        let (handed, after) = run_at(&fake, &all, &after, noon()).await;
        assert_eq!(ids(&handed.items), ["110"]);
        assert!(comments_in(&handed.items[0]).contains("New."));
        assert_eq!(owed_by(&after), json!(LOST[..10]));
        assert!(field(&after, "asked_to").is_null(), "{after}");
    }

    /// The refused page, and the one not asked for after it.
    #[tokio::test]
    async fn a_comment_on_a_page_refused_after_a_whole_walk_arrives() {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        purge(&fake, "101");
        fake.trash = Trash::Hidden;
        fake.lost_by_the_walk = vec!["102", "103"];
        fake.content_fails_for = vec![("102", 403)];
        for (comment, page) in [("900", "102"), ("901", "103")] {
            let late = plain_comment(comment, "2026-08-22T10:45:00.000Z", 1, "mara", "Late.");
            a_comment_lands_on(&fake, page, late);
        }
        // A later edit, which the walk meets: its watermark passes the comments.
        edit(&fake, "104", "2026-08-22T11:30:00.000Z");
        let due = noon() + hours(24);
        let (walked, after) = run_at(&fake, &all, &first, due).await;
        assert_eq!(ids(&walked.items), ["100", "104"]);
        assert!(walked.whole.is_empty(), "{:?}", walked.whole);
        assert_eq!(watermark(&after), "2026-08-22T11:30:00Z");
        assert_eq!(owed_by(&after), json!(["102", "103"]));
        fake.content_fails_for.clear();
        let (handed, after) = run_at(&fake, &all, &after, due + hours(1)).await;
        assert_eq!(sorted(ids(&handed.items)), ["102", "103"]);
        assert!(
            handed
                .items
                .iter()
                .all(|i| comments_in(i).contains("Late."))
        );
        assert!(owed_by(&after).is_null(), "{after}");
    }

    /// A due walk that met no page reads none by id, while its comment walk
    /// hands one and so stores a position.
    #[tokio::test]
    async fn a_comment_on_a_page_a_walk_that_met_none_left_unread_arrives() {
        let (mut fake, first) = a_wiki(3).await;
        let all = cfg(json!({}));
        fake.trash = Trash::Hidden;
        fake.content_fails_for = vec![("100", 404)];
        *fake.unlisted.lock().unwrap() = vec!["100", "101", "102"];
        let note = plain_comment("900", "2026-08-01T04:00:00.000Z", 1, "mara", "Unread.");
        a_comment_lands_on(&fake, "101", note);
        only_a_comment_leads_to(&fake, "200", "2026-08-01T05:00:00.000Z");
        let due = noon() + hours(24);
        let (handed, after) = run_at(&fake, &all, &first, due).await;
        assert_eq!(ids(&handed.items), ["200"]);
        assert!(handed.whole.is_empty(), "{:?}", handed.whole);
        assert_eq!(owed_by(&after), json!(["101"]));
        fake.content_fails_for = vec![("100", 403)];
        let (handed, after) = run_at(&fake, &all, &after, due).await;
        // 102 is on the watermark, and the walk that met none left no version of
        // it in the window, so it comes once more.
        assert_eq!(ids(&handed.items), ["101", "102"]);
        assert_eq!(watermark(&after), watermark(&first));
        assert!(comments_in(&handed.items[0]).contains("Unread."));
        assert_eq!(owed_by(&after), json!(["100"]), "refused, so it is owed");
        let (idle, again) = run_at(&fake, &all, &after, due).await;
        assert!(idle.items.is_empty(), "{:?}", ids(&idle.items));
        assert_eq!(again, after);
    }

    /// No walk brings an edit of a page the index lacks, though the run reads
    /// the page. It is handed once: the window keeps its version also on a run
    /// that skips it and hands another page.
    #[tokio::test]
    async fn an_edit_made_while_the_index_lacked_the_page_arrives_with_the_run_that_reads_it() {
        let fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        *fake.unlisted.lock().unwrap() = vec!["101"];
        edit(&fake, "101", "2026-08-22T11:00:00.000Z");
        let (handed, after) = run_at(&fake, &all, &first, noon()).await;
        assert_eq!(ids(&handed.items), ["101"]);
        assert!(!handed.items[0].deleted);
        assert_eq!(pages_of(&after), EVERY);
        let (idle, again) = run_at(&fake, &all, &after, noon()).await;
        assert!(idle.items.is_empty(), "{:?}", ids(&idle.items));
        assert_eq!(again, after);

        edit(&fake, "103", "2026-08-22T11:01:00.000Z");
        let (handed, after) = run_at(&fake, &all, &after, noon()).await;
        assert_eq!(ids(&handed.items), ["103"]);
        let (idle, again) = run_at(&fake, &all, &after, noon()).await;
        assert!(idle.items.is_empty(), "{:?}", ids(&idle.items));
        assert_eq!(again, after);
    }

    /// An index that lists no page gives the run no ceiling, so a page read by
    /// id could carry the watermark past an edit of one that was refused.
    #[tokio::test]
    async fn a_page_read_by_id_never_moves_the_watermark() {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        *fake.unlisted.lock().unwrap() = EVERY.to_vec();
        edit(&fake, "102", "2026-08-22T10:50:00.000Z");
        fake.content_fails_for = vec![("102", 403)];
        edit(&fake, "101", "2026-08-22T13:00:00.000Z");
        let (handed, after) = run_at(&fake, &all, &first, noon()).await;
        assert_eq!(ids(&handed.items), ["101"]);
        assert_eq!(watermark(&after), watermark(&first));

        fake.content_fails_for.clear();
        fake.unlisted.lock().unwrap().clear();
        let (handed, _) = run_at(&fake, &all, &after, noon()).await;
        assert_eq!(
            ids(&handed.items),
            ["102"],
            "its edit is still in the window"
        );
    }

    /// A comment the position already knows is no new one, also on a walk that
    /// doesn't resume from it. 600 is the one page that walk doesn't ask for.
    #[tokio::test]
    async fn a_delivered_comment_on_a_page_not_asked_for_owes_nothing() {
        let (fake, first) = a_large_wiki(600).await;
        let all = cfg(json!({}));
        let note = plain_comment("900", "2026-08-01T10:05:00.000Z", 1, "mara", "Known.");
        a_comment_lands_on(&fake, "600", note);
        let (handed, position) = run_at(&fake, &all, &first, noon() + hours(1)).await;
        assert_eq!(ids(&handed.items), ["600"]);
        *fake.unlisted.lock().unwrap() = first_of(501);
        let due = noon() + hours(24);
        let (walked, after) = run_at(&fake, &all, &position, due).await;
        assert!(!ids(&walked.items).contains(&"600".to_owned()));
        assert!(walked.whole.is_empty(), "{:?}", walked.whole);
        assert!(owed_by(&after).is_null(), "{after}");
    }

    /// A whole walk handed the newest page from a read by its id, and a comment
    /// led to another. The next run reads both by id again and knows them.
    #[tokio::test]
    async fn a_page_handed_from_a_read_by_id_is_not_handed_again() {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        purge(&fake, "101");
        fake.trash = Trash::Hidden;
        let new = page("200", "Not listed yet", "2026-08-22T10:44:00.000Z", 1);
        fake.pages.lock().unwrap().push(new);
        let note = plain_comment("900", "2026-08-22T10:45:00.000Z", 1, "mara", "New.");
        a_comment_lands_on(&fake, "200", note);
        *fake.unlisted.lock().unwrap() = vec!["104", "200"];
        let due = noon() + hours(24);
        let (walked, after) = run_at(&fake, &all, &first, due).await;
        assert_eq!(ids(&walked.items), ["100", "102", "103", "104", "200"]);
        let (idle, again) = run_at(&fake, &all, &after, due).await;
        assert!(idle.items.is_empty(), "{:?}", ids(&idle.items));
        assert_eq!(again, after);
    }

    /// The query starts at the full minute, so the window a kept page is held
    /// in does too. A tighter one would forget the version of 101, and hand it
    /// again once it is listed.
    #[tokio::test]
    async fn a_kept_page_in_the_first_minute_of_the_window_is_not_forgotten() {
        let fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        edit(&fake, "101", "2026-08-22T10:38:30.000Z");
        edit(&fake, "104", "2026-08-22T10:40:59.000Z");
        let (_, first) = run(&fake, &all, None).await.unwrap();
        *fake.unlisted.lock().unwrap() = vec!["101"];
        edit(&fake, "103", "2026-08-22T10:40:59.000Z");
        let (handed, after) = run_at(&fake, &all, &first, noon()).await;
        assert_eq!(ids(&handed.items), ["103"]);
        fake.unlisted.lock().unwrap().clear();
        let (idle, again) = run_at(&fake, &all, &after, noon()).await;
        assert!(idle.items.is_empty(), "{:?}", ids(&idle.items));
        assert_eq!(again, after);
    }

    // -- a comment on a page that can't be read (#3199) -----------------------

    const NEW_COMMENT: &str = "2026-08-22T10:45:00.000Z";

    /// [`a_corpus`] synced, and then page 200, which no position names and the
    /// index doesn't list, with a comment that it does. The calls so far are
    /// dropped from the log.
    async fn a_comment_on_an_unnamed_page() -> (Fake, String) {
        let fake = Fake::new(a_corpus());
        let (_, first) = run(&fake, &cfg(json!({})), None).await.unwrap();
        only_a_comment_leads_to(&fake, "200", NEW_COMMENT);
        fake.calls.lock().unwrap().clear();
        (fake, first)
    }

    /// Deleted in Confluence before any run met it, while the index still lists
    /// its comment. Nobody knows here whether the mirror holds it.
    #[tokio::test]
    async fn a_comment_on_a_page_that_answers_404_fails_no_run() {
        let (fake, first) = a_comment_on_an_unnamed_page().await;
        trash(&fake, "200");
        let (idle, again) = run_at(&fake, &cfg(json!({})), &first, noon()).await;
        assert!(idle.items.is_empty() && idle.whole.is_empty());
        assert_eq!(again, first);
        assert_eq!(
            reads_by_id(&fake),
            ["content 200"],
            "nor is the trash asked"
        );
    }

    #[tokio::test]
    async fn a_comment_on_a_page_that_answers_403_fails_no_run() {
        let (mut fake, first) = a_comment_on_an_unnamed_page().await;
        fake.content_fails_for = vec![("200", 403)];
        let (idle, again) = run_at(&fake, &cfg(json!({})), &first, noon()).await;
        assert!(idle.items.is_empty() && idle.whole.is_empty());
        assert_eq!(again, first);
        assert_eq!(reads_by_id(&fake), ["content 200"]);
    }

    /// The page's thread is a request of its own, and the page may go between
    /// the two.
    #[tokio::test]
    async fn a_thread_that_answers_404_in_the_comment_walk_fails_no_run() {
        for status in [404, 403] {
            let (mut fake, first) = a_comment_on_an_unnamed_page().await;
            for p in fake.pages.lock().unwrap().iter_mut() {
                if p["id"] == json!("200") {
                    p.as_object_mut().unwrap().remove("children");
                }
            }
            fake.comments_fail_for = vec![("200", status)];
            let (idle, again) = run_at(&fake, &cfg(json!({})), &first, noon()).await;
            assert!(idle.items.is_empty(), "{:?}", ids(&idle.items));
            assert_eq!(again, first);
            assert!(fake.calls().contains(&"comments 200".to_owned()));
        }
    }

    async fn failure_of_the_comment_walk(fake: &Fake, first: &str) -> SourceError {
        run(fake, &cfg(json!({})), Some(first.to_owned()))
            .await
            .expect_err("the run fails")
    }

    #[tokio::test]
    async fn a_401_in_the_comment_walk_fails_the_run() {
        let (mut fake, first) = a_comment_on_an_unnamed_page().await;
        fake.content_fails_for = vec![("200", 401)];
        let error = failure_of_the_comment_walk(&fake, &first).await;
        assert_eq!(error.status(), Some(401));
    }

    /// The mirror may hold 200, and the index lacks it. No name says so after a
    /// position this build can't read, nor after one without `pages`. Where there are
    /// names, a page without one is a rare leftover, and the walk is swept.
    #[tokio::test]
    async fn a_page_a_comment_leads_to_that_fails_after_a_position_without_names_stops_the_sweep() {
        let all = cfg(json!({}));
        for from in ["unreadable", "without pages", "with names"] {
            for (status, is_swept) in [(500, false), (0, false), (403, true)] {
                let is_swept = is_swept || from == "with names";
                let (mut fake, first) = a_comment_on_an_unnamed_page().await;
                fake.content_fails_for = vec![("200", status)];
                let mut position: Value = serde_json::from_str(&due(&first)).unwrap();
                match from {
                    "unreadable" => position["v"] = json!(4),
                    "without pages" => {
                        let position = position.as_object_mut().unwrap();
                        for field in ["pages", "scope", "unswept"] {
                            position.remove(field);
                        }
                    }
                    _ => {}
                }
                let (walked, after) = run_at(&fake, &all, &position.to_string(), noon()).await;
                assert_eq!(ids(&walked.items), EVERY);
                assert_eq!(reads_by_id(&fake), ["content 200"]);
                assert_eq!(!walked.whole.is_empty(), is_swept, "{from}, {status}");
                assert_eq!(field(&after, "unswept") == json!(true), !is_swept);
                assert_eq!(pages_of(&after), EVERY);
            }
        }
    }

    /// The next run would meet the same comment (#3204).
    #[tokio::test]
    async fn a_page_a_comment_leads_to_that_fails_stops_no_run() {
        for (of_the_page, status) in [(true, 500), (true, 0), (false, 500), (false, 0)] {
            let (mut fake, first) = a_comment_on_an_unnamed_page().await;
            if of_the_page {
                fake.content_fails_for = vec![("200", status)];
            } else {
                cut_and_refuse(&mut fake, "200", status);
            }
            let (idle, again) = run_at(&fake, &cfg(json!({})), &first, noon()).await;
            assert!(idle.items.is_empty(), "{:?}", ids(&idle.items));
            assert_eq!(again, first, "{of_the_page} {status}");
            assert_eq!(reads_by_id(&fake), ["content 200"]);
        }
    }

    /// `seen` has the comment, so the debt is what brings it.
    #[tokio::test]
    async fn a_comment_on_a_named_page_whose_read_fails_arrives_with_the_next_run() {
        for status in [500, 0] {
            let mut fake = Fake::new(a_corpus());
            let all = cfg(json!({}));
            let (_, first) = run(&fake, &all, None).await.unwrap();
            let comment = plain_comment("951", NEW_COMMENT, 1, "mara", "Late.");
            a_comment_lands_on(&fake, "101", comment);
            fake.content_fails_for = vec![("101", status)];
            edit(&fake, "103", "2026-08-22T10:41:00.000Z");
            let (handed, after) = run_at(&fake, &all, &first, noon()).await;
            assert_eq!(ids(&handed.items), ["103"], "{status}");
            assert_eq!(owed_by(&after), json!(["101"]));

            fake.content_fails_for.clear();
            let (handed, after) = run_at(&fake, &all, &after, noon()).await;
            assert_eq!(ids(&handed.items), ["101"]);
            assert!(comments_in(&handed.items[0]).contains("Late."));
            assert!(owed_by(&after).is_null(), "{after}");
        }
    }

    /// A wiki of twelve, synced, with a new comment on each of the first `n`.
    async fn commented_pages(n: usize) -> (Fake, String) {
        let (fake, first) = a_wiki(12).await;
        for id in first_of(n) {
            let comment = plain_comment(
                &format!("9{id}"),
                "2026-08-02T00:00:00.000Z",
                1,
                "mara",
                "New.",
            );
            a_comment_lands_on(&fake, id, comment);
        }
        (fake, first)
    }

    #[tokio::test]
    async fn eleven_pages_a_comment_leads_to_that_fail_fail_the_run() {
        let all = cfg(json!({}));
        let (mut fake, first) = commented_pages(10).await;
        fake.content_fails_for = first_of(10).into_iter().map(|id| (id, 500)).collect();
        let (idle, again) = run_at(&fake, &all, &first, noon()).await;
        assert!(idle.items.is_empty(), "{:?}", ids(&idle.items));
        assert_eq!(again, first);
        assert_eq!(reads_by_id(&fake).len(), 10, "{:?}", reads_by_id(&fake));

        let (mut fake, first) = commented_pages(11).await;
        fake.content_fails_for = first_of(11).into_iter().map(|id| (id, 500)).collect();
        let error = failure_of_the_comment_walk(&fake, &first).await;
        assert_eq!(error.status(), Some(500));
    }

    /// The account may have lost sight of a space, with any number of them.
    #[tokio::test]
    async fn refused_pages_do_not_count_toward_the_comment_walks_ten() {
        let (mut fake, first) = commented_pages(12).await;
        fake.content_fails_for = first_of(11).into_iter().map(|id| (id, 403)).collect();
        fake.content_fails_for.push(("111", 500));
        let (idle, again) = run_at(&fake, &cfg(json!({})), &first, noon()).await;
        assert!(idle.items.is_empty(), "{:?}", ids(&idle.items));
        assert_eq!(again, first);
        assert_eq!(reads_by_id(&fake).len(), 12, "{:?}", reads_by_id(&fake));
    }

    /// Open in #3234.
    #[tokio::test]
    async fn a_comment_search_that_fails_fails_the_run() {
        let (mut fake, first) = a_comment_on_an_unnamed_page().await;
        fake.comment_search_status = Some(500);
        let error = failure_of_the_comment_walk(&fake, &first).await;
        assert_eq!(error.status(), Some(500));
    }

    /// The mirror may never have held it. Named, it would be asked for on every
    /// run, and gone without a record it would make a whole walk due.
    #[tokio::test]
    async fn a_page_the_comment_walk_could_not_read_is_not_named() {
        let (mut fake, first) = a_comment_on_an_unnamed_page().await;
        purge(&fake, "200");
        fake.trash = Trash::Hidden;
        edit(&fake, "103", "2026-08-22T10:41:00.000Z");
        let all = cfg(json!({}));
        let (handed, after) = run_at(&fake, &all, &first, noon()).await;
        assert_eq!(ids(&handed.items), ["103"]);
        assert_eq!(pages_of(&after), EVERY);
        assert!(owed_by(&after).is_null(), "{after}");

        fake.calls.lock().unwrap().clear();
        let (idle, again) = run_at(&fake, &all, &unstamped(&after), noon()).await;
        assert!(idle.items.is_empty() && idle.whole.is_empty());
        assert_eq!(again, unstamped(&after));
        assert!(reads_by_id(&fake).is_empty(), "{:?}", reads_by_id(&fake));
    }

    /// Not named, it is a page that is back once the listing has it, and comes
    /// with every comment.
    #[tokio::test]
    async fn a_page_the_comment_walk_could_not_read_arrives_whole_once_the_listing_names_it() {
        let (mut fake, first) = a_comment_on_an_unnamed_page().await;
        fake.content_fails_for = vec![("200", 403)];
        edit(&fake, "103", "2026-08-22T10:41:00.000Z");
        let all = cfg(json!({}));
        let (_, after) = run_at(&fake, &all, &first, noon()).await;
        fake.content_fails_for.clear();
        fake.unlisted.lock().unwrap().clear();
        let (handed, after) = run_at(&fake, &all, &after, noon()).await;
        assert_eq!(ids(&handed.items), ["200"]);
        assert!(comments_in(&handed.items[0]).contains("New."));
        assert!(pages_of(&after).contains(&"200".to_owned()));
    }

    /// Such a run stores nothing, so the next one meets the comment again.
    #[tokio::test]
    async fn a_run_that_hands_nothing_reads_the_page_again_and_hands_it_once_it_answers() {
        let (mut fake, first) = a_comment_on_an_unnamed_page().await;
        let all = cfg(json!({}));
        fake.content_fails_for = vec![("200", 403)];
        for _ in 0..2 {
            let (idle, again) = run_at(&fake, &all, &first, noon()).await;
            assert!(idle.items.is_empty());
            assert_eq!(again, first);
        }
        assert_eq!(reads_by_id(&fake), ["content 200", "content 200"]);
        fake.content_fails_for.clear();
        let (handed, _) = run_at(&fake, &all, &first, noon()).await;
        assert_eq!(ids(&handed.items), ["200"]);
        assert!(comments_in(&handed.items[0]).contains("New."));
    }

    /// The position names it, so it can be owed. The listing has it, and the
    /// next run reads it from there though its read by id is refused still.
    #[tokio::test]
    async fn a_comment_on_a_listed_page_refused_by_id_arrives_with_the_next_run() {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        let late = plain_comment("900", NEW_COMMENT, 1, "mara", "Late.");
        a_comment_lands_on(&fake, "101", late);
        fake.content_fails_for = vec![("101", 403)];
        edit(&fake, "103", "2026-08-22T10:41:00.000Z");
        let (handed, after) = run_at(&fake, &all, &first, noon()).await;
        assert_eq!(ids(&handed.items), ["103"]);
        assert_eq!(owed_by(&after), json!(["101"]));
        assert_eq!(pages_of(&after), EVERY);
        let (handed, after) = run_at(&fake, &all, &after, noon()).await;
        assert_eq!(ids(&handed.items), ["101"]);
        assert!(comments_in(&handed.items[0]).contains("Late."));
        assert!(owed_by(&after).is_null(), "{after}");
        let (idle, again) = run_at(&fake, &all, &after, noon()).await;
        assert!(idle.items.is_empty(), "{:?}", ids(&idle.items));
        assert_eq!(again, after);
    }

    #[tokio::test]
    async fn a_page_that_cannot_be_read_is_asked_for_once_a_run() {
        let (mut fake, first) = a_comment_on_an_unnamed_page().await;
        let second = plain_comment("951", "2026-08-22T10:46:00.000Z", 1, "mara", "More.");
        a_comment_lands_on(&fake, "200", second);
        fake.content_fails_for = vec![("200", 403)];
        run_at(&fake, &cfg(json!({})), &first, noon()).await;
        assert_eq!(reads_by_id(&fake), ["content 200"]);
    }

    /// Nobody says it is live, and the other pages' sweep is not its price.
    #[tokio::test]
    async fn a_page_the_comment_walk_could_not_read_stops_no_sweep() {
        let (mut fake, first) = a_comment_on_an_unnamed_page().await;
        purge(&fake, "101");
        fake.trash = Trash::Hidden;
        fake.content_fails_for = vec![("200", 403)];
        let due = noon() + hours(24);
        let (walked, after) = run_at(&fake, &cfg(json!({})), &first, due).await;
        assert_eq!(walked.whole, [crate::KIND_PAGE]);
        assert_eq!(ids(&walked.items), ["100", "102", "103", "104"]);
        assert_eq!(pages_of(&after), ["100", "102", "103", "104"]);
        assert!(reads_by_id(&fake).contains(&"content 200".to_owned()));
        assert!(owed_by(&after).is_null(), "{after}");
    }

    /// A backfill settles none of the named pages before its comment walk, so
    /// it meets the comment on one that is gone.
    #[tokio::test]
    async fn a_backfill_meets_a_comment_on_a_trashed_page() {
        let fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        let late = plain_comment("900", NEW_COMMENT, 1, "mara", "Late.");
        a_comment_lands_on(&fake, "101", late);
        trash(&fake, "101");
        let (handed, position) = backfill(&fake, &all, &first).await;
        assert_eq!(handed, ["100", "102", "103", "104"]);
        assert_eq!(pages_of(&position), EVERY);
        assert_eq!(owed_by(&position), json!(["101"]));
        let (found, after) = run_at(&fake, &all, &position, noon()).await;
        assert_eq!(ids(&found.items), ["101"]);
        assert!(found.items[0].deleted);
        assert!(owed_by(&after).is_null(), "{after}");
    }

    // -- an owed page whose comments can't be read (#3199) --------------------

    /// From here on no read of the page `id` carries its comments, and the
    /// request for them answers `status`.
    fn cut_and_refuse(fake: &mut Fake, id: &'static str, status: u16) {
        let mut pages = fake.pages.lock().unwrap();
        let page = pages
            .iter_mut()
            .find(|p| p["id"] == json!(id))
            .expect("the corpus has the page");
        let children = page.as_object_mut().unwrap().remove("children");
        let thread = children.expect("an expanded thread")["comment"]["results"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        drop(pages);
        fake.detached_comments
            .lock()
            .unwrap()
            .insert(id.to_owned(), thread);
        fake.comments_fail_for = vec![(id, status)];
    }

    /// 101 is owed: it has a new comment, and its comments answer `status`. The
    /// index lists it or not. The calls so far are dropped from the log.
    async fn owed_for_its_thread(listed: bool, status: u16) -> (Fake, String) {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        let late = plain_comment("900", NEW_COMMENT, 1, "mara", "Late.");
        a_comment_lands_on(&fake, "101", late);
        cut_and_refuse(&mut fake, "101", status);
        if !listed {
            *fake.unlisted.lock().unwrap() = vec!["101"];
        }
        edit(&fake, "103", "2026-08-22T10:41:00.000Z");
        let (handed, after) = run_at(&fake, &all, &first, noon()).await;
        assert_eq!(ids(&handed.items), ["103"]);
        assert_eq!(owed_by(&after), json!(["101"]));
        fake.calls.lock().unwrap().clear();
        (fake, after)
    }

    fn asked_for_comments(fake: &Fake) -> usize {
        fake.calls()
            .iter()
            .filter(|c| c.starts_with("comments "))
            .count()
    }

    async fn stays_owed_and_fails_no_run(listed: bool) {
        for status in [404, 403] {
            let (fake, position) = owed_for_its_thread(listed, status).await;
            for _ in 0..2 {
                fake.calls.lock().unwrap().clear();
                let (idle, again) = run_at(&fake, &cfg(json!({})), &position, noon()).await;
                assert!(idle.items.is_empty() && idle.whole.is_empty());
                assert_eq!(again, position);
                assert_eq!(asked_for_comments(&fake), 1, "{:?}", fake.calls());
            }
        }
    }

    /// The debt sends every run back to the page, so its refusal must not fail
    /// them all.
    #[tokio::test]
    async fn an_owed_page_the_index_lacks_whose_thread_is_refused_fails_no_run() {
        stays_owed_and_fails_no_run(false).await;
    }

    #[tokio::test]
    async fn an_owed_page_the_listing_names_whose_thread_is_refused_fails_no_run() {
        stays_owed_and_fails_no_run(true).await;
    }

    async fn a_thread_that_fails_the_run_with(status: u16) {
        for listed in [true, false] {
            let (mut fake, position) = owed_for_its_thread(listed, 403).await;
            fake.comments_fail_for = vec![("101", status)];
            let error = failure_of_the_comment_walk(&fake, &position).await;
            assert_eq!(error.status(), Some(status));
        }
    }

    /// A debt sends the page here on every run. Before, nothing did.
    #[tokio::test]
    async fn a_500_from_the_thread_of_an_owed_page_fails_no_run() {
        for listed in [true, false] {
            let (mut fake, position) = owed_for_its_thread(listed, 403).await;
            fake.comments_fail_for = vec![("101", 500)];
            let (idle, again) = run_at(&fake, &cfg(json!({})), &position, noon()).await;
            assert!(idle.items.is_empty() && idle.whole.is_empty());
            assert_eq!(again, position);
            assert_eq!(asked_for_comments(&fake), 1, "{:?}", fake.calls());
        }
    }

    #[tokio::test]
    async fn a_401_from_the_thread_of_an_owed_page_fails_the_run() {
        a_thread_that_fails_the_run_with(401).await;
    }

    /// A run that hands another page in between carries the debt on.
    #[tokio::test]
    async fn an_owed_page_whose_thread_was_refused_arrives_once_it_answers() {
        let all = cfg(json!({}));
        for listed in [true, false] {
            let (mut fake, position) = owed_for_its_thread(listed, 403).await;
            edit(&fake, "104", "2026-08-22T11:30:00.000Z");
            let (handed, after) = run_at(&fake, &all, &position, noon()).await;
            assert_eq!(ids(&handed.items), ["104"]);
            assert_eq!(owed_by(&after), json!(["101"]));
            fake.comments_fail_for.clear();
            let (handed, after) = run_at(&fake, &all, &after, noon()).await;
            assert_eq!(ids(&handed.items), ["101"]);
            assert!(comments_in(&handed.items[0]).contains("Late."));
            assert!(owed_by(&after).is_null(), "{after}");
            let (idle, again) = run_at(&fake, &all, &after, noon()).await;
            assert!(idle.items.is_empty(), "{:?}", ids(&idle.items));
            assert_eq!(again, after);
        }
    }

    /// Its version is in `seen` by the time its comments are refused, so only
    /// the debt brings the edit.
    #[tokio::test]
    async fn an_edit_of_a_page_the_index_lacks_arrives_once_its_thread_answers() {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        *fake.unlisted.lock().unwrap() = vec!["101"];
        edit(&fake, "101", "2026-08-22T10:41:00.000Z");
        cut_and_refuse(&mut fake, "101", 403);
        edit(&fake, "103", "2026-08-22T10:42:00.000Z");
        let (handed, after) = run_at(&fake, &all, &first, noon()).await;
        assert_eq!(ids(&handed.items), ["103"]);
        assert_eq!(owed_by(&after), json!(["101"]));
        fake.comments_fail_for.clear();
        let (handed, after) = run_at(&fake, &all, &after, noon()).await;
        assert_eq!(ids(&handed.items), ["101"]);
        assert_eq!(handed.items[0].payload["version"]["number"], 7);
        let (idle, again) = run_at(&fake, &all, &after, noon()).await;
        assert!(idle.items.is_empty(), "{:?}", ids(&idle.items));
        assert_eq!(again, after);
    }

    /// The position records the new place though the page was not handed.
    #[tokio::test]
    async fn a_moved_page_whose_thread_is_refused_is_read_again_once_it_answers() {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        for p in fake.pages.lock().unwrap().iter_mut() {
            if p["id"] == json!("101") {
                p["extensions"] = json!({ "position": 5 });
            }
        }
        cut_and_refuse(&mut fake, "101", 403);
        edit(&fake, "103", "2026-08-22T10:41:00.000Z");
        let (handed, after) = run_at(&fake, &all, &first, noon()).await;
        assert_eq!(ids(&handed.items), ["103"]);
        assert_eq!(owed_by(&after), json!(["101"]));
        fake.comments_fail_for.clear();
        let (handed, after) = run_at(&fake, &all, &after, noon()).await;
        assert_eq!(ids(&handed.items), ["101"]);
        assert!(owed_by(&after).is_null(), "{after}");
        let (idle, _) = run_at(&fake, &all, &after, noon()).await;
        assert!(idle.items.is_empty(), "{:?}", ids(&idle.items));
    }

    /// Named, it would no longer be back for the next run, and nothing would
    /// read it.
    #[tokio::test]
    async fn a_page_that_is_back_whose_thread_is_refused_gets_no_name() {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        let back = page_in("ENG", "200", "2026-08-18T09:00:00.000Z");
        fake.pages.lock().unwrap().push(back);
        cut_and_refuse(&mut fake, "200", 403);
        edit(&fake, "103", "2026-08-22T10:41:00.000Z");
        let (handed, after) = run_at(&fake, &all, &first, noon()).await;
        assert_eq!(ids(&handed.items), ["103"]);
        assert_eq!(pages_of(&after), EVERY);
        assert!(owed_by(&after).is_null(), "{after}");
        fake.comments_fail_for.clear();
        let (handed, after) = run_at(&fake, &all, &after, noon()).await;
        assert_eq!(ids(&handed.items), ["200"]);
        assert!(pages_of(&after).contains(&"200".to_owned()));
    }

    #[tokio::test]
    async fn a_page_whose_thread_is_refused_is_asked_for_once_a_run() {
        let (fake, position) = owed_for_its_thread(false, 403).await;
        let second = plain_comment("901", "2026-08-22T10:46:00.000Z", 1, "mara", "More.");
        fake.comment_hits
            .lock()
            .unwrap()
            .push(comment_hit(&second, "101"));
        let (idle, again) = run_at(&fake, &cfg(json!({})), &position, noon()).await;
        assert!(idle.items.is_empty());
        assert_eq!(again, position);
        assert_eq!(asked_for_comments(&fake), 1, "{:?}", fake.calls());
    }

    // -- a page dated in the future (#3227) -----------------------------------

    /// The newest page of [`a_corpus`].
    const NEWEST_REAL: &str = "2026-08-22T10:40:00Z";

    /// [`a_corpus`] and one page dated in 2099, synced in full at noon.
    async fn synced_with_one_ahead() -> (Fake, String) {
        let mut corpus = a_corpus();
        corpus.push(page("300", "Imported", "2099-01-01T00:00:00.000Z", 1));
        let fake = Fake::new(corpus);
        let (handed, first) = run(&fake, &cfg(json!({})), None).await.unwrap();
        assert_eq!(handed.len(), 6, "the page dated ahead arrives too");
        (fake, first)
    }

    /// The position `cursor` with the watermark an earlier build took off a page
    /// dated in 2099.
    fn taken_to_2099(cursor: &str) -> String {
        let mut position: Value = serde_json::from_str(cursor).unwrap();
        position["modified_to"] = json!("2099-01-01T00:00:00Z");
        position["seen"] = json!([]);
        position.to_string()
    }

    fn second_probes(fake: &Fake) -> Vec<String> {
        let calls = fake.calls().into_iter();
        calls.filter(|c| c.contains("lastmodified <=")).collect()
    }

    /// The fault: the watermark went to 2099, and no later edit was asked for.
    #[tokio::test]
    async fn a_page_dated_ahead_does_not_silence_the_source() {
        let (fake, first) = synced_with_one_ahead().await;
        edit(&fake, "101", "2026-08-23T11:00:00.000Z");
        let all = cfg(json!({}));
        let (handed, after) = run_at(&fake, &all, &first, noon()).await;
        assert_eq!(ids(&handed.items), ["101"]);
        let (idle, again) = run_at(&fake, &all, &after, noon()).await;
        assert!(idle.items.is_empty(), "{:?}", ids(&idle.items));
        assert_eq!(again, after, "and it settles");
    }

    /// Not the clock: a page the index lists late is older than that.
    #[tokio::test]
    async fn the_ceiling_under_an_item_dated_ahead_is_the_newest_before_the_present() {
        let (fake, first) = synced_with_one_ahead().await;
        assert_eq!(watermark(&first), NEWEST_REAL);
        assert_eq!(second_probes(&fake).len(), 1, "{:?}", fake.calls());

        let fake = Fake::new(a_corpus());
        run(&fake, &cfg(json!({})), None).await.unwrap();
        assert!(second_probes(&fake).is_empty(), "nothing is dated ahead");
    }

    #[tokio::test]
    async fn a_wiki_with_nothing_before_the_present_ends_at_the_present() {
        let ahead = page("300", "Imported", "2099-01-01T00:00:00.000Z", 1);
        let mut fake = Fake::new(vec![ahead]);
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        assert_eq!(watermark(&first), "2026-09-05T00:00:00Z");
        assert_eq!(
            field(&first, "tz_offset_secs"),
            json!(crate::time::MIN_UTC_OFFSET_SECS),
            "a date ahead says nothing of today's zone"
        );

        // The first page written since.
        fake.answered_at = Some("2026-09-06T00:00:00Z".parse().expect("a time"));
        let written = page("301", "Written", "2026-09-05T12:00:00.000Z", 1);
        fake.pages.lock().unwrap().push(written);
        let (handed, after) = run_at(&fake, &all, &first, noon() + hours(1)).await;
        assert_eq!(ids(&handed.items), ["301"]);
        assert_eq!(watermark(&after), "2026-09-05T12:00:00Z");
    }

    #[tokio::test]
    async fn an_item_dated_ahead_is_handed_again_when_it_changes() {
        let (fake, first) = synced_with_one_ahead().await;
        let all = cfg(json!({}));
        edit(&fake, "300", "2099-01-02T00:00:00.000Z");
        let (handed, after) = run_at(&fake, &all, &first, noon()).await;
        assert_eq!(ids(&handed.items), ["300"], "still dated ahead");
        assert_eq!(watermark(&after), NEWEST_REAL);

        let corrected = page("300", "Imported", "2026-08-23T11:00:00.000Z", 9);
        fake.pages
            .lock()
            .unwrap()
            .retain(|p| p["id"] != json!("300"));
        fake.pages.lock().unwrap().push(corrected);
        let (handed, after) = run_at(&fake, &all, &after, noon()).await;
        assert_eq!(ids(&handed.items), ["300"], "its date is corrected");
        let (idle, again) = run_at(&fake, &all, &after, noon()).await;
        assert!(idle.items.is_empty());
        assert_eq!(again, after);
    }

    /// A position an earlier build left in 2099. The page that took it there is
    /// gone, and everything that changed since is unread.
    #[tokio::test]
    async fn a_position_past_the_present_walks_whole_once() {
        let fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        let a_day_on = noon() + hours(24);
        let (handed, after) = run_at(&fake, &all, &taken_to_2099(&first), a_day_on).await;
        assert_eq!(handed.items.len(), 5);
        assert_eq!(handed.whole, [crate::KIND_PAGE]);
        assert_eq!(watermark(&after), NEWEST_REAL);
        let (idle, again) = run_at(&fake, &all, &after, a_day_on + hours(1)).await;
        assert!(idle.items.is_empty() && idle.whole.is_empty());
        assert_eq!(again, after);
    }

    #[tokio::test]
    async fn the_walk_from_a_position_past_the_present_is_compared_with_its_names() {
        let fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        *fake.unlisted.lock().unwrap() = vec!["102"];
        let a_day_on = noon() + hours(24);
        let (handed, _) = run_at(&fake, &all, &taken_to_2099(&first), a_day_on).await;
        assert!(ids(&handed.items).contains(&"102".to_owned()));
        assert_eq!(reads_by_id(&fake), ["content 102"]);
        assert_eq!(handed.whole, [crate::KIND_PAGE]);
    }

    /// Neither as the floor of the new one nor as the bound of the comments.
    #[tokio::test]
    async fn the_watermark_of_a_position_past_the_present_is_not_carried_on() {
        let fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        forget_calls(&fake);
        let a_day_on = noon() + hours(24);
        let (_, after) = run_at(&fake, &all, &taken_to_2099(&first), a_day_on).await;
        assert_eq!(watermark(&after), NEWEST_REAL);
        let calls = fake.calls().into_iter();
        let comments: Vec<String> = calls.filter(|c| c.contains("type = comment")).collect();
        assert_eq!(comments.len(), 1, "{comments:?}");
        assert!(
            comments[0].contains(r#"lastmodified >= "2026-08-22 10:38""#),
            "{comments:?}"
        );
    }

    /// The index is empty, and a comment leads to a page all the same. Held at the
    /// present, that run's position would hide what changed in the silence.
    #[tokio::test]
    async fn a_walk_from_a_position_past_the_present_that_met_no_page_is_still_owed() {
        let fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        *fake.unlisted.lock().unwrap() = EVERY.to_vec();
        // Within the two minutes before the answer's `Date`, read in UTC-12.
        only_a_comment_leads_to(&fake, "200", "2026-09-04T12:30:00.000Z");
        edit(&fake, "101", "2026-08-21T00:00:00.000Z");
        let due = noon() + hours(48);
        let ahead = taken_to_2099(&first);
        let (handed, after) = run_at(&fake, &all, &ahead, due).await;
        assert_eq!(ids(&handed.items), ["200"]);
        assert!(handed.whole.is_empty(), "{:?}", handed.whole);
        assert_eq!(watermark(&after), "2099-01-01T00:00:00Z");
        assert_eq!(field(&after, "walked_at"), field(&first, "walked_at"));
        assert_eq!(field(&after, "scope"), field(&first, "scope"));

        let (idle, again) = run_at(&fake, &all, &after, due + hours(1)).await;
        assert!(idle.items.is_empty(), "{:?}", ids(&idle.items));
        assert_eq!(again, after);
        *fake.unlisted.lock().unwrap() = Vec::new();
        let (walked, after) = run_at(&fake, &all, &after, due + hours(2)).await;
        assert_eq!(walked.whole, [crate::KIND_PAGE]);
        assert!(ids(&walked.items).contains(&"101".to_owned()));
        assert_eq!(watermark(&after), NEWEST_REAL);
    }

    #[tokio::test]
    async fn a_walk_from_a_position_past_the_present_that_hands_nothing_returns_its_cursor() {
        let fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        *fake.unlisted.lock().unwrap() = EVERY.to_vec();
        let ahead = taken_to_2099(&first);
        for hour in [48, 49] {
            forget_calls(&fake);
            let (idle, again) = run_at(&fake, &all, &ahead, noon() + hours(hour)).await;
            assert!(idle.items.is_empty() && idle.whole.is_empty());
            assert_eq!(again, ahead);
            let calls = fake.calls();
            let walks: Vec<&String> = calls.iter().filter(|c| c.contains("id asc")).collect();
            assert!(!walks.is_empty(), "{calls:?}");
            assert!(
                walks.iter().all(|c| !c.contains("lastmodified")),
                "each run asks for every page: {walks:?}"
            );
        }
    }

    /// 1,100 pages are unlisted and 500 are read. 800 and 900 are among the rest,
    /// and changed in the silence. The index is back within the day, and both
    /// changes are older than any window.
    #[tokio::test]
    async fn pages_a_walk_from_a_position_past_the_present_did_not_ask_for_are_read_a_day_later() {
        let (fake, first) = a_large_wiki(1200).await;
        let all = cfg(json!({}));
        *fake.unlisted.lock().unwrap() = first_of(1100);
        edit(&fake, "900", "2026-08-01T15:00:00.000Z");
        let note = plain_comment("9000", "2026-08-01T15:10:00.000Z", 1, "mara", "Meanwhile.");
        a_comment_lands_on(&fake, "800", note);
        let due = noon() + hours(24);
        let (walked, after) = run_at(&fake, &all, &taken_to_2099(&first), due).await;
        assert_eq!(walked.items.len(), 100 + 500);
        assert!(walked.whole.is_empty(), "{:?}", walked.whole);
        assert_eq!(field(&after, "unswept"), json!(true));
        assert!(owed_by(&after).is_null(), "no debt stands for them");

        fake.unlisted.lock().unwrap().clear();
        let (idle, again) = run_at(&fake, &all, &after, due + hours(1)).await;
        assert!(idle.items.is_empty() && idle.whole.is_empty());
        assert_eq!(again, after);
        let (walked, after) = run_at(&fake, &all, &after, due + hours(24)).await;
        assert_eq!(walked.whole, [crate::KIND_PAGE]);
        let of = |id: &str| walked.items.iter().find(|i| i.entity.key == id).unwrap();
        assert_eq!(of("900").payload["version"]["number"], 7);
        assert!(comments_in(of("800")).contains("Meanwhile."));
        assert!(field(&after, "unswept").is_null(), "{after}");
    }

    /// Its debt brings it, so no second walk is owed.
    #[tokio::test]
    async fn a_failed_read_after_a_walk_from_a_position_past_the_present_owes_the_page_and_no_walk()
    {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        *fake.unlisted.lock().unwrap() = vec!["101", "102", "103"];
        fake.content_fails_for = vec![("102", 500)];
        let due = noon() + hours(24);
        let (walked, after) = run_at(&fake, &all, &taken_to_2099(&first), due).await;
        assert!(walked.whole.is_empty(), "{:?}", walked.whole);
        assert_eq!(owed_by(&after), json!(["102", "103"]));
        assert_eq!(field(&after, "asked_to"), json!("102"));
        assert!(field(&after, "unswept").is_null(), "{after}");
        fake.content_fails_for.clear();
        let (handed, _) = run_at(&fake, &all, &after, due + hours(24)).await;
        assert_eq!(ids(&handed.items), ["103", "102"]);
        assert!(handed.whole.is_empty(), "an ordinary run");
    }

    /// What #3224 does with a page it can't hand, in a walk from such a position.
    /// 300 is named and dated ahead, and 200 is new. Neither can be read whole.
    #[tokio::test]
    async fn pages_skipped_by_a_walk_from_a_position_past_the_present_hold_no_position() {
        let (mut fake, first) = synced_with_one_ahead().await;
        let all = cfg(json!({}));
        let new = page_in("ENG", "200", "2026-08-20T09:00:00.000Z");
        fake.pages.lock().unwrap().push(new);
        cut_and_refuse(&mut fake, "200", 500);
        cut_and_refuse(&mut fake, "300", 500);
        fake.comments_fail_for = vec![("200", 500), ("300", 500)];
        let due = noon() + hours(24);
        let (walked, after) = run_at(&fake, &all, &taken_to_2099(&first), due).await;
        assert_eq!(ids(&walked.items), EVERY);
        assert!(walked.whole.is_empty(), "{:?}", walked.whole);
        assert_eq!(watermark(&after), NEWEST_REAL);
        assert_eq!(owed_by(&after), json!(["300"]));
        assert_eq!(pages_of(&after), ["100", "101", "102", "103", "104", "300"]);
        assert_eq!(field(&after, "walked_at"), json!("2026-08-24T12:00:00Z"));
        let (idle, again) = run_at(&fake, &all, &after, due + hours(1)).await;
        assert!(idle.items.is_empty() && idle.whole.is_empty());
        assert_eq!(again, after);
    }

    /// Confluence renders a date in the zone of that date. The summer's in winter
    /// would move each bound an hour forward and skip what was edited in it.
    #[tokio::test]
    async fn the_zone_is_read_off_the_newest_page_before_the_present() {
        let mut fake = Fake::new(vec![
            page("101", "Winter", "2026-01-10T12:00:00.000+01:00", 1),
            page("300", "Imported", "2099-07-01T00:00:00.000+02:00", 1),
        ]);
        fake.answered_at = Some("2026-01-12T00:00:00Z".parse().expect("a time"));
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        assert_eq!(field(&first, "tz_offset_secs"), json!(3600));
        assert_eq!(watermark(&first), "2026-01-10T11:00:00Z");
        let probes = second_probes(&fake);
        assert_eq!(
            probes.len(),
            2,
            "the second in the zone of the first's answer"
        );
        assert!(probes[0].contains(r#"<= "2026-01-12 01:59""#), "{probes:?}");
        assert!(probes[1].contains(r#"<= "2026-01-12 00:59""#), "{probes:?}");

        forget_calls(&fake);
        run_at(&fake, &all, &first, noon()).await;
        let asked = r#"lastmodified >= "2026-01-10 11:58""#;
        assert!(
            fake.calls().iter().any(|c| c.contains(asked)),
            "{:?}",
            fake.calls()
        );
    }

    /// The bound rendered in another zone may let a page dated ahead through, and
    /// the next answer may be in a third. Neither takes the ceiling or the zone.
    #[tokio::test]
    async fn a_second_answer_dated_ahead_is_asked_past_once_more() {
        let mut fake = Fake::new(vec![
            page("101", "Winter", "2026-01-10T12:00:00.000+01:00", 1),
            // An hour ahead, and before the bound as it reads in +02:00.
            page("200", "Soon", "2026-01-12T01:30:00.000+00:00", 1),
            page("300", "Imported", "2099-07-01T00:00:00.000+02:00", 1),
        ]);
        fake.answered_at = Some("2026-01-12T00:00:00Z".parse().expect("a time"));
        let (_, first) = run(&fake, &cfg(json!({})), None).await.unwrap();
        let probes = second_probes(&fake);
        assert_eq!(probes.len(), 2, "{probes:?}");
        assert!(probes[1].contains(r#"<= "2026-01-11 23:59""#), "{probes:?}");
        assert_eq!(watermark(&first), "2026-01-10T11:00:00Z");
        assert_eq!(field(&first, "tz_offset_secs"), json!(3600));
    }

    /// The page is dated after this machine's noon and before the answer's
    /// `Date`.
    #[tokio::test]
    async fn the_present_is_the_answers_date_and_this_machines_clock_without_one() {
        for (dated, ends_at) in [(true, "2026-08-24T00:00:00Z"), (false, NEWEST_REAL)] {
            let mut corpus = a_corpus();
            corpus.push(page("105", "Tomorrow", "2026-08-24T00:00:00.000Z", 1));
            let mut fake = Fake::new(corpus);
            if !dated {
                fake.answered_at = None;
            }
            let (_, first) = run(&fake, &cfg(json!({})), None).await.unwrap();
            assert_eq!(watermark(&first), ends_at, "a Date: {dated}");
        }
    }

    /// The reader's way out: before, the walk landed on that date again.
    #[tokio::test]
    async fn a_backfill_over_an_item_dated_ahead_ends_before_the_present() {
        let (fake, first) = synced_with_one_ahead().await;
        let (handed, position) = backfill(&fake, &cfg(json!({})), &taken_to_2099(&first)).await;
        assert_eq!(handed.len(), 6);
        assert_eq!(watermark(&position), NEWEST_REAL);
    }

    // -- a position past the present that names no page (#3227) ---------------

    /// `cursor` as a build from before #3152 left it once a page dated in 2099 came
    /// by.
    fn nameless_in_2099(cursor: &str) -> String {
        let mut position: Value = serde_json::from_str(&unstamped(&taken_to_2099(cursor))).unwrap();
        assert!(position.as_object_mut().unwrap().remove("pages").is_some());
        position.to_string()
    }

    /// An update starts this walk by itself, for a source nobody has touched. The
    /// index lacks 102 at that moment, and Confluence still has it.
    #[tokio::test]
    async fn a_walk_from_a_position_past_the_present_without_its_pages_retires_nothing() {
        let fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        *fake.unlisted.lock().unwrap() = vec!["102"];
        fake.calls.lock().unwrap().clear();
        let four = ["100", "101", "103", "104"];
        let (walked, after) = run_at(&fake, &all, &nameless_in_2099(&first), noon()).await;
        assert_eq!(ids(&walked.items), four);
        assert!(walked.whole.is_empty(), "a live page would leave");
        assert!(reads_by_id(&fake).is_empty(), "{:?}", reads_by_id(&fake));
        assert_eq!(pages_of(&after), four);
        assert_eq!(field(&after, "unswept"), json!(true));
        let (idle, again) = run_at(&fake, &all, &after, noon() + hours(1)).await;
        assert!(idle.items.is_empty() && idle.whole.is_empty());
        assert_eq!(again, after);

        fake.unlisted.lock().unwrap().clear();
        let (walked, after) = run_at(&fake, &all, &after, noon() + hours(24)).await;
        assert_eq!(ids(&walked.items), EVERY);
        assert_eq!(walked.whole, [crate::KIND_PAGE]);
        assert!(field(&after, "unswept").is_null(), "{after}");
    }

    #[tokio::test]
    async fn the_walk_a_day_after_one_without_its_pages_is_compared_with_them() {
        let fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        let (walked, after) = run_at(&fake, &all, &nameless_in_2099(&first), noon()).await;
        assert!(walked.whole.is_empty(), "{:?}", walked.whole);
        assert_eq!(pages_of(&after), EVERY);
        *fake.unlisted.lock().unwrap() = vec!["103"];
        fake.calls.lock().unwrap().clear();
        let (walked, _) = run_at(&fake, &all, &after, noon() + hours(24)).await;
        assert_eq!(reads_by_id(&fake), ["content 103"]);
        assert_eq!(sorted(ids(&walked.items)), EVERY);
        assert_eq!(walked.whole, [crate::KIND_PAGE]);
    }

    /// The index is empty when the reader presses it. Without the watermark, or under a
    /// list, the next walk would be compared with nothing, or with page 200 alone, and
    /// swept after.
    #[tokio::test]
    async fn a_backfill_that_met_no_page_returns_a_position_that_names_nothing() {
        let all = cfg(json!({}));
        for without_a_list in [false, true] {
            let fake = Fake::new(a_corpus());
            let (_, first) = run(&fake, &all, None).await.unwrap();
            let mut past = nameless_in_2099(&first);
            if without_a_list {
                let mut position: Value = serde_json::from_str(&past).unwrap();
                position.as_object_mut().unwrap().remove("scope");
                position["pages"] = json!(["200"]);
                position["unswept"] = json!(true);
                past = position.to_string();
            }
            *fake.unlisted.lock().unwrap() = EVERY.to_vec();
            let (handed, position) = backfill(&fake, &all, &past).await;
            assert!(handed.is_empty(), "{handed:?}");
            assert_eq!(position, past);

            *fake.unlisted.lock().unwrap() = vec!["102"];
            let (walked, after) = run_at(&fake, &all, &position, noon() + hours(1)).await;
            assert_eq!(ids(&walked.items), BUT_102);
            assert!(walked.whole.is_empty(), "a live page would leave");
            assert_eq!(field(&after, "unswept"), json!(true));
        }
    }

    /// Within the day of the first walk, or over a healthy position. Without its
    /// watermark the next run would walk whole at once.
    #[tokio::test]
    async fn a_backfill_that_met_no_page_returns_the_position_it_discards() {
        let all = cfg(json!({}));
        for healthy in [false, true] {
            let fake = Fake::new(a_corpus());
            let (_, first) = run(&fake, &all, None).await.unwrap();
            let stood = if healthy {
                first
            } else {
                *fake.unlisted.lock().unwrap() = vec!["102"];
                let past = nameless_in_2099(&first);
                run_at(&fake, &all, &past, noon()).await.1
            };
            *fake.unlisted.lock().unwrap() = EVERY.to_vec();
            let (handed, position) = backfill(&fake, &all, &stood).await;
            assert!(handed.is_empty(), "{handed:?}");
            assert_eq!(position, stood);

            *fake.unlisted.lock().unwrap() = vec!["102"];
            let (idle, again) = run_at(&fake, &all, &position, noon() + hours(1)).await;
            assert!(idle.items.is_empty() && idle.whole.is_empty(), "{healthy}");
            assert_eq!(again, position);
        }
    }

    /// The position holds one page a comment led to. Without a list in the next one the
    /// walk after would be made at once, and 102 has no name.
    #[tokio::test]
    async fn a_backfill_over_a_position_past_the_present_without_a_list_records_the_list() {
        let fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        let mut past: Value = serde_json::from_str(&nameless_in_2099(&first)).unwrap();
        past.as_object_mut().unwrap().remove("scope");
        past["pages"] = json!(["200"]);
        past["unswept"] = json!(true);
        *fake.unlisted.lock().unwrap() = vec!["102"];
        let (handed, after) = backfill(&fake, &all, &past.to_string()).await;
        assert_eq!(handed, BUT_102);
        assert_eq!(field(&after, "scope"), field(&first, "scope"));
        assert_eq!(field(&after, "unswept"), json!(true));
        assert_eq!(field(&after, "walked_at"), json!("2026-08-23T12:00:00Z"));
        let (idle, again) = run_at(&fake, &all, &after, noon() + hours(1)).await;
        assert!(idle.items.is_empty() && idle.whole.is_empty());
        assert_eq!(again, after);

        fake.unlisted.lock().unwrap().clear();
        let (walked, after) = run_at(&fake, &all, &after, noon() + hours(24)).await;
        assert_eq!(ids(&walked.items), EVERY);
        assert_eq!(walked.whole, [crate::KIND_PAGE]);
        assert!(field(&after, "unswept").is_null(), "{after}");
    }

    /// A page deleted during the silence has a row and no name, so only a walk that is
    /// swept after takes it. Made at once, that walk would have its names off the index
    /// the backfill has just read.
    #[tokio::test]
    async fn a_backfill_from_a_position_past_the_present_without_its_pages_owes_the_sweep() {
        let fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        *fake.unlisted.lock().unwrap() = vec!["102"];
        let (handed, after) = backfill(&fake, &all, &nameless_in_2099(&first)).await;
        assert_eq!(handed, BUT_102);
        assert_eq!(field(&after, "unswept"), json!(true));
        assert_eq!(field(&after, "walked_at"), json!("2026-08-23T12:00:00Z"));
        let (idle, again) = run_at(&fake, &all, &after, noon() + hours(1)).await;
        assert!(idle.items.is_empty() && idle.whole.is_empty());
        assert_eq!(again, after);

        fake.unlisted.lock().unwrap().clear();
        let (walked, after) = run_at(&fake, &all, &after, noon() + hours(24)).await;
        assert_eq!(ids(&walked.items), EVERY);
        assert_eq!(walked.whole, [crate::KIND_PAGE]);
        assert!(field(&after, "unswept").is_null(), "{after}");
    }

    /// The reader asked for this walk, and its sweep is what they asked for.
    #[tokio::test]
    async fn a_changed_space_list_from_a_position_past_the_present_is_swept_at_once() {
        let (fake, cursor) = synced_under_both().await;
        let past = nameless_in_2099(&cursor);
        let (walked, after) = run_at(&fake, &spaces(&["ENG"]), &past, noon()).await;
        assert_eq!(ids(&walked.items), ["101", "103"]);
        assert_eq!(walked.whole, [crate::KIND_PAGE]);
        assert!(field(&after, "unswept").is_null(), "{after}");
    }

    /// The page the comment led to is the one name the position has then. Taken for
    /// its names, the next walk would be swept after.
    #[tokio::test]
    async fn a_walk_without_its_pages_that_met_no_page_records_no_list() {
        let fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        // With no page listed the comments are read from the present on.
        only_a_comment_leads_to(&fake, "200", "2026-09-04T12:30:00.000Z");
        fake.unlisted.lock().unwrap().extend(EVERY);
        let (walked, after) = run_at(&fake, &all, &nameless_in_2099(&first), noon()).await;
        assert_eq!(ids(&walked.items), ["200"]);
        assert!(walked.whole.is_empty(), "{:?}", walked.whole);
        assert_eq!(watermark(&after), "2099-01-01T00:00:00Z");
        assert!(field(&after, "scope").is_null(), "{after}");

        *fake.unlisted.lock().unwrap() = vec!["102"];
        let (walked, after) = run_at(&fake, &all, &after, noon() + hours(1)).await;
        assert!(walked.whole.is_empty(), "a live page would leave");
        assert_eq!(field(&after, "unswept"), json!(true));
    }

    // -- a position a few hours ahead, within the day of a whole walk (#3227) --

    /// One run `hours_on` after noon, by both clocks.
    async fn run_by_the_clock(fake: &mut Fake, hours_on: i64, cursor: &str) -> (Walking, String) {
        let now = noon() + hours(hours_on);
        fake.answered_at = Some(now);
        run_at(fake, &cfg(json!({})), cursor, now).await
    }

    /// Synced in full at noon, and the position stands at `at` o'clock after it, as
    /// a fast server clock that was set back leaves it.
    async fn synced_and_ahead(at: i64) -> (Fake, String) {
        let fake = Fake::new(a_corpus());
        let (_, first) = run(&fake, &cfg(json!({})), None).await.unwrap();
        let mut position: Value = serde_json::from_str(&first).unwrap();
        position["modified_to"] = json!(noon() + hours(at));
        position["seen"] = json!([]);
        (fake, position.to_string())
    }

    /// 101 is edited and 102 gets a comment at half past one. The clock passes four
    /// o'clock before the day is over, and then nothing but the debt tells of it.
    #[tokio::test]
    async fn a_position_left_alone_within_the_day_owes_the_walk_when_the_day_ends() {
        let (mut fake, ahead) = synced_and_ahead(4).await;
        let (idle, left) = run_by_the_clock(&mut fake, 1, &ahead).await;
        assert!(idle.items.is_empty() && idle.whole.is_empty());
        assert_eq!(field(&left, "unswept"), json!(true));
        assert_eq!(watermark(&left), watermark(&ahead));
        edit(&fake, "101", "2026-08-23T13:30:00.000Z");
        let late = plain_comment("900", "2026-08-23T13:30:00.000Z", 1, "mara", "Meanwhile.");
        a_comment_lands_on(&fake, "102", late);
        let (idle, same) = run_by_the_clock(&mut fake, 5, &left).await;
        assert!(idle.items.is_empty() && idle.whole.is_empty());
        assert_eq!(same, left);
        let (walked, after) = run_by_the_clock(&mut fake, 24, &left).await;
        assert_eq!(walked.whole, [crate::KIND_PAGE]);
        assert_eq!(ids(&walked.items), EVERY);
        assert_eq!(walked.items[1].payload["version"]["number"], 7);
        assert!(comments_in(&walked.items[2]).contains("Meanwhile."));
        assert!(field(&after, "unswept").is_null(), "{after}");
    }

    #[tokio::test]
    async fn a_second_run_that_leaves_the_position_alone_returns_its_cursor() {
        let (mut fake, ahead) = synced_and_ahead(4).await;
        let (_, left) = run_by_the_clock(&mut fake, 1, &ahead).await;
        let (idle, same) = run_by_the_clock(&mut fake, 2, &left).await;
        assert!(idle.items.is_empty() && idle.whole.is_empty());
        assert_eq!(same, left);
    }

    /// It would stop being ahead before the day is over, and walks no sooner for
    /// that: a clock that goes back and forth stands like this on every other run.
    #[tokio::test]
    async fn a_position_a_little_past_the_present_within_the_day_is_not_walked() {
        let (mut fake, ahead) = synced_and_ahead(3).await;
        let (idle, left) = run_by_the_clock(&mut fake, 1, &ahead).await;
        assert!(idle.items.is_empty() && idle.whole.is_empty());
        assert_eq!(watermark(&left), "2026-08-23T15:00:00Z");
        assert_eq!(field(&left, "walked_at"), field(&ahead, "walked_at"));
    }

    #[tokio::test]
    async fn a_run_that_hands_a_record_keeps_the_walk_owed() {
        let (mut fake, ahead) = synced_and_ahead(4).await;
        let (_, left) = run_by_the_clock(&mut fake, 1, &ahead).await;
        edit(&fake, "103", "2026-08-23T16:30:00.000Z");
        let (handed, after) = run_by_the_clock(&mut fake, 2, &left).await;
        assert_eq!(ids(&handed.items), ["103"]);
        assert_eq!(field(&after, "unswept"), json!(true));
        let (walked, _) = run_by_the_clock(&mut fake, 24, &after).await;
        assert_eq!(walked.whole, [crate::KIND_PAGE]);
    }

    /// The debt is stored by the run that hands something, too.
    #[tokio::test]
    async fn a_run_that_hands_a_record_and_leaves_the_position_alone_stores_the_debt() {
        let (mut fake, ahead) = synced_and_ahead(4).await;
        edit(&fake, "103", "2026-08-23T16:30:00.000Z");
        let (handed, after) = run_by_the_clock(&mut fake, 1, &ahead).await;
        assert_eq!(ids(&handed.items), ["103"]);
        assert_eq!(field(&after, "unswept"), json!(true));
    }

    // -- how many pages a run asks for by id (#3224) --------------------------

    /// The id of the page `i` of [`a_large_wiki`], as the fake's lists take it.
    fn nth(i: usize) -> &'static str {
        Box::leak((100 + i).to_string().into_boxed_str())
    }

    /// The first `n` pages of it.
    fn first_of(n: usize) -> Vec<&'static str> {
        (0..n).map(nth).collect()
    }

    /// `n` pages a minute apart, the newest last, and the position a full sync
    /// of them left at noon. The calls of that sync are dropped from the log.
    async fn a_large_wiki(n: usize) -> (Fake, String) {
        let start: DateTime<Utc> = "2026-08-01T00:00:00Z".parse().expect("a time");
        let corpus: Vec<Value> = (0..n)
            .map(|i| {
                let at = start + chrono::Duration::minutes(i64::try_from(i).unwrap());
                let when = at.format("%Y-%m-%dT%H:%M:%S.000Z").to_string();
                page(nth(i), "One of many", &when, 1)
            })
            .collect();
        let fake = Fake::new(corpus);
        let (_, first) = run(&fake, &cfg(json!({})), None).await.unwrap();
        fake.calls.lock().unwrap().clear();
        (fake, first)
    }

    fn purge_all(fake: &Fake, ids: &[&'static str]) {
        let gone: std::collections::BTreeSet<&str> = ids.iter().copied().collect();
        fake.pages
            .lock()
            .unwrap()
            .retain(|p| !gone.contains(p["id"].as_str().unwrap()));
    }

    fn forget_calls(fake: &Fake) {
        fake.calls.lock().unwrap().clear();
    }

    /// The index is being rebuilt. An ordinary run leaves the pages alone, and
    /// each keeps its name.
    #[tokio::test]
    async fn more_pages_than_a_run_asks_for_cost_no_read_by_id() {
        let (fake, first) = a_large_wiki(600).await;
        *fake.unlisted.lock().unwrap() = first_of(501);
        for hour in [1, 2] {
            let (idle, again) = run_at(&fake, &cfg(json!({})), &first, noon() + hours(hour)).await;
            assert!(idle.items.is_empty() && idle.whole.is_empty());
            assert_eq!(again, first);
        }
        assert!(reads_by_id(&fake).is_empty());
    }

    #[tokio::test]
    async fn as_many_pages_as_a_run_asks_for_are_read() {
        let (fake, first) = a_large_wiki(600).await;
        *fake.unlisted.lock().unwrap() = first_of(500);
        let (idle, again) = run_at(&fake, &cfg(json!({})), &first, noon() + hours(1)).await;
        assert!(idle.items.is_empty() && idle.whole.is_empty());
        assert_eq!(again, first);
        assert_eq!(reads_by_id(&fake).len(), 500);
    }

    /// An owed page is asked for at any count, and alone.
    #[tokio::test]
    async fn an_owed_page_is_asked_for_though_the_listing_lacks_too_many() {
        let (fake, first) = a_large_wiki(600).await;
        let all = cfg(json!({}));
        *fake.unlisted.lock().unwrap() = first_of(501);
        let note = plain_comment("900", "2026-08-01T10:05:00.000Z", 1, "mara", "New.");
        a_comment_lands_on(&fake, "300", note);
        edit(&fake, "699", "2026-08-01T10:10:00.000Z");
        let (handed, after) = run_at(&fake, &all, &first, noon() + hours(1)).await;
        assert_eq!(ids(&handed.items), ["699"]);
        assert!(reads_by_id(&fake).is_empty());
        assert_eq!(owed_by(&after), json!(["300"]));
        let (handed, after) = run_at(&fake, &all, &after, noon() + hours(2)).await;
        assert_eq!(ids(&handed.items), ["300"]);
        assert!(comments_in(&handed.items[0]).contains("New."));
        assert_eq!(reads_by_id(&fake), ["content 300"]);
        assert!(owed_by(&after).is_null(), "{after}");
    }

    /// The day over, the whole walk is owed without a read before it, and has
    /// 500 of its own. One page is left, so nothing is swept.
    #[tokio::test]
    async fn a_whole_walk_asks_for_as_many_pages_as_a_run_may() {
        let (fake, first) = a_large_wiki(600).await;
        let all = cfg(json!({}));
        *fake.unlisted.lock().unwrap() = first_of(501);
        let due = noon() + hours(24);
        let (walked, after) = run_at(&fake, &all, &first, due).await;
        assert_eq!(walked.items.len(), 99 + 500, "listed, and read by id");
        assert!(walked.items.iter().all(|i| !i.deleted));
        assert!(walked.whole.is_empty(), "{:?}", walked.whole);
        let reads = reads_by_id(&fake);
        assert_eq!(reads.len(), 500);
        assert!(reads.iter().all(|c| c.starts_with("content ")));
        assert_eq!(pages_of(&after).len(), 600, "each is named still");
        assert!(field(&after, "unswept").is_null(), "no row waits unnamed");

        forget_calls(&fake);
        fake.unlisted.lock().unwrap().clear();
        let (idle, again) = run_at(&fake, &all, &after, due + hours(24)).await;
        assert!(idle.items.is_empty() && idle.whole.is_empty());
        assert_eq!(again, after, "the index is back, and no walk is owed");
        assert!(reads_by_id(&fake).is_empty());
    }

    /// One fewer, and each of them is settled: the walk is swept after.
    #[tokio::test]
    async fn a_whole_walk_that_missed_as_many_pages_as_a_run_asks_for_is_whole() {
        let (fake, first) = a_large_wiki(600).await;
        *fake.unlisted.lock().unwrap() = first_of(500);
        let mut waiting: Value = serde_json::from_str(&first).unwrap();
        waiting["unswept"] = json!(true);
        let due = noon() + hours(24);
        let (walked, after) = run_at(&fake, &cfg(json!({})), &waiting.to_string(), due).await;
        assert_eq!(walked.items.len(), 600);
        assert_eq!(walked.whole, [crate::KIND_PAGE]);
        assert_eq!(reads_by_id(&fake).len(), 500);
        assert!(field(&after, "unswept").is_null(), "{after}");
    }

    /// The one page the walk did not ask for has a comment older than the page
    /// edited last. The comment walk starts where a run from the old position
    /// would have, or no run would meet it again.
    #[tokio::test]
    async fn a_comment_on_a_page_a_whole_walk_did_not_ask_for_arrives() {
        let (fake, first) = a_large_wiki(600).await;
        let all = cfg(json!({}));
        *fake.unlisted.lock().unwrap() = first_of(501);
        let note = plain_comment("900", "2026-08-01T10:05:00.000Z", 1, "mara", "New.");
        a_comment_lands_on(&fake, "600", note);
        edit(&fake, "699", "2026-08-01T10:10:00.000Z");
        let due = noon() + hours(24);
        let (walked, after) = run_at(&fake, &all, &first, due).await;
        assert!(walked.whole.is_empty(), "{:?}", walked.whole);
        assert!(!ids(&walked.items).contains(&"600".to_owned()));
        assert_eq!(owed_by(&after), json!(["600"]));
        let (handed, _) = run_at(&fake, &all, &after, due + hours(1)).await;
        assert_eq!(ids(&handed.items), ["600"]);
        assert!(comments_in(&handed.items[0]).contains("New."));
    }

    /// 501 pages were deleted and the index is right. The first walk settles
    /// 500 of them and takes their names out, and the next one the last. Then
    /// the rows leave together, in one sweep the hold can judge.
    #[tokio::test]
    async fn more_pages_gone_than_a_run_asks_for_leave_with_a_later_whole_walk() {
        let (mut fake, first) = a_large_wiki(600).await;
        let all = cfg(json!({}));
        purge_all(&fake, &first_of(501));
        fake.trash = Trash::Hidden;
        let due = noon() + hours(24);
        let (walked, after) = run_at(&fake, &all, &first, due).await;
        assert!(walked.whole.is_empty(), "{:?}", walked.whole);
        assert!(walked.items.iter().all(|i| !i.deleted));
        assert_eq!(pages_of(&after).len(), 100);
        assert_eq!(field(&after, "unswept"), json!(true));

        forget_calls(&fake);
        let (idle, again) = run_at(&fake, &all, &after, due + hours(1)).await;
        assert!(
            idle.items.is_empty() && idle.whole.is_empty(),
            "within the day"
        );
        assert_eq!(again, after);

        forget_calls(&fake);
        let (walked, last) = run_at(&fake, &all, &after, due + hours(24)).await;
        assert_eq!(walked.whole, [crate::KIND_PAGE]);
        assert_eq!(reads_by_id(&fake), ["content 600"]);
        assert_eq!(pages_of(&last).len(), 99);
        assert!(field(&last, "unswept").is_null(), "{last}");
    }

    /// No name is lacking any more, and rows wait all the same.
    #[tokio::test]
    async fn rows_a_walk_no_longer_names_are_swept_a_day_later() {
        let (mut fake, first) = a_large_wiki(600).await;
        let all = cfg(json!({}));
        purge_all(&fake, &first_of(500));
        fake.trash = Trash::Hidden;
        *fake.unlisted.lock().unwrap() = vec![nth(500)];
        let due = noon() + hours(24);
        let (walked, after) = run_at(&fake, &all, &first, due).await;
        assert!(walked.whole.is_empty(), "{:?}", walked.whole);
        assert_eq!(field(&after, "unswept"), json!(true));

        fake.unlisted.lock().unwrap().clear();
        forget_calls(&fake);
        let (walked, last) = run_at(&fake, &all, &after, due + hours(24)).await;
        assert_eq!(walked.whole, [crate::KIND_PAGE]);
        assert_eq!(walked.items.len(), 100);
        assert!(reads_by_id(&fake).is_empty());
        assert!(field(&last, "unswept").is_null(), "{last}");
    }

    /// 600 pages in ENG and three in OPS, which is taken out of the list while
    /// the index lacks most of ENG, where one page is gone. The walk can't be
    /// swept after. It records the list, so the runs after it are ordinary, and
    /// the one a day later tells the pages of OPS by a search again.
    #[tokio::test]
    async fn a_changed_list_over_the_limit_records_the_list_and_walks_again_a_day_later() {
        let (mut fake, _) = a_large_wiki(600).await;
        for id in ["901", "902", "903"] {
            let other = page_in("OPS", id, "2026-08-01T05:00:00.000Z");
            fake.pages.lock().unwrap().push(other);
        }
        let both = spaces(&["ENG", "OPS"]);
        let (_, first) = run(&fake, &both, None).await.unwrap();
        purge(&fake, "100");
        fake.trash = Trash::Hidden;
        *fake.unlisted.lock().unwrap() = first_of(502);
        let eng = spaces(&["ENG"]);
        let (walked, after) = run_at(&fake, &eng, &first, noon() + hours(1)).await;
        assert!(walked.whole.is_empty(), "{:?}", walked.whole);
        assert_eq!(field(&after, "scope"), json!("space in (\"ENG\")"));
        assert_eq!(field(&after, "unswept"), json!(true));
        assert!(pages_of(&after).contains(&"901".to_owned()));

        forget_calls(&fake);
        let (idle, again) = run_at(&fake, &eng, &after, noon() + hours(2)).await;
        assert!(idle.items.is_empty() && idle.whole.is_empty());
        assert_eq!(again, after);
        assert!(reads_by_id(&fake).is_empty());

        fake.unlisted.lock().unwrap().clear();
        let (walked, last) = run_at(&fake, &eng, &after, noon() + hours(25)).await;
        assert_eq!(walked.whole, [crate::KIND_PAGE]);
        assert!(reads_by_id(&fake).is_empty(), "{:?}", reads_by_id(&fake));
        assert_eq!(pages_of(&last).len(), 599);
    }

    /// A held run rolls back, and the accept's run starts from the same
    /// position. It must ask the same and find the same.
    #[tokio::test]
    async fn two_runs_from_one_position_over_the_limit_ask_for_the_same_pages() {
        let (mut fake, first) = a_large_wiki(600).await;
        purge_all(&fake, &first_of(501));
        fake.trash = Trash::Hidden;
        let mut found = Vec::new();
        for _ in 0..2 {
            forget_calls(&fake);
            let due = noon() + hours(24);
            let (walked, after) = run_at(&fake, &cfg(json!({})), &first, due).await;
            found.push((ids(&walked.items), walked.whole, after, fake.calls()));
        }
        assert_eq!(found[0], found[1]);
    }

    /// One page Confluence always fails on must not stop the source: the others
    /// are asked for, and it waits under its name.
    #[tokio::test]
    async fn a_missing_page_that_answers_500_is_kept_and_the_run_goes_on() {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        *fake.unlisted.lock().unwrap() = vec!["101"];
        fake.content_fails_for = vec![("101", 500)];
        trash(&fake, "102");
        edit(&fake, "103", "2026-08-22T11:00:00.000Z");
        let (handed, after) = run_at(&fake, &all, &first, noon()).await;
        let found: Vec<(&str, bool)> = handed
            .items
            .iter()
            .map(|i| (i.entity.key.as_str(), i.deleted))
            .collect();
        assert_eq!(found, [("102", true), ("103", false)]);
        assert_eq!(pages_of(&after), ["100", "101", "103", "104"]);
        assert_eq!(owed_by(&after), json!(["101"]));
    }

    /// A Confluence that doesn't answer, or asks to wait, is not asked on.
    #[tokio::test]
    async fn a_missing_page_that_never_answers_ends_the_reads_and_not_the_run() {
        for status in [None, Some(503), Some(429)] {
            let mut fake = Fake::new(a_corpus());
            let all = cfg(json!({}));
            let (_, first) = run(&fake, &all, None).await.unwrap();
            *fake.unlisted.lock().unwrap() = vec!["101", "102"];
            match status {
                None => fake.unanswered = Some("101"),
                Some(status) => fake.content_fails_for = vec![("101", status)],
            }
            forget_calls(&fake);
            let (idle, again) = run_at(&fake, &all, &first, noon()).await;
            assert!(idle.items.is_empty() && idle.whole.is_empty());
            assert_eq!(again, first);
            assert_eq!(reads_by_id(&fake), ["content 101"], "{status:?}");
        }
    }

    #[tokio::test]
    async fn failed_reads_count_toward_the_ten() {
        let (mut fake, first) = a_wiki_out_of_sight(12).await;
        fake.content_status = Some(500);
        let (idle, again) = run_at(&fake, &cfg(json!({})), &first, noon()).await;
        assert!(idle.items.is_empty() && idle.whole.is_empty());
        assert_eq!(again, first);
        assert_eq!(reads_by_id(&fake).len(), 10, "{:?}", reads_by_id(&fake));
    }

    /// The comment walk's own read of it would fail the run.
    #[tokio::test]
    async fn a_comment_on_a_page_whose_read_fails_does_not_fail_the_run() {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        let late = plain_comment("900", NEW_COMMENT, 1, "mara", "Late.");
        a_comment_lands_on(&fake, "101", late);
        *fake.unlisted.lock().unwrap() = vec!["101"];
        fake.content_fails_for = vec![("101", 500)];
        edit(&fake, "103", "2026-08-22T11:00:00.000Z");
        let (handed, after) = run_at(&fake, &all, &first, noon()).await;
        assert_eq!(ids(&handed.items), ["103"]);
        assert_eq!(owed_by(&after), json!(["101"]));
    }

    /// After a whole walk such a page may be live, so nothing is swept.
    #[tokio::test]
    async fn a_failed_read_after_a_whole_walk_stops_the_sweep_and_not_the_run() {
        for fails in [true, false] {
            let refuse = |fake: &mut Fake, id: &'static str| {
                if fails {
                    fake.content_fails_for = vec![(id, 500)];
                } else {
                    fake.unanswered = Some(id);
                }
            };
            let mut fake = Fake::new(a_corpus());
            let all = cfg(json!({}));
            let (_, first) = run(&fake, &all, None).await.unwrap();
            purge(&fake, "101");
            fake.trash = Trash::Hidden;
            fake.lost_by_the_walk = vec!["102"];
            refuse(&mut fake, "102");
            let (walked, after) = run_at(&fake, &all, &first, noon() + hours(24)).await;
            assert_eq!(ids(&walked.items), ["100", "103", "104"]);
            assert!(walked.whole.is_empty(), "{:?}", walked.whole);
            assert_eq!(pages_of(&after), ["100", "102", "103", "104"]);
            assert_eq!(owed_by(&after), json!(["102"]));

            let (mut fake, cursor) = synced_under_both().await;
            *fake.unlisted.lock().unwrap() = vec!["103"];
            refuse(&mut fake, "103");
            let eng = spaces(&["ENG"]);
            let (walked, after) = run_at(&fake, &eng, &cursor, noon() + hours(1)).await;
            assert_eq!(ids(&walked.items), ["101"]);
            assert!(walked.whole.is_empty(), "{:?}", walked.whole);
            assert_eq!(field(&after, "scope"), json!("space in (\"ENG\")"));
            assert_eq!(pages_of(&after), ["101", "102", "103"]);
        }
    }

    /// Refused under a changed list, 103 may be live, so nothing is swept. The
    /// list is recorded, and the next run is an ordinary one. It reads what its
    /// listing lacks, and hands the page of the space taken out gone from its
    /// own record.
    #[tokio::test]
    async fn a_page_refused_under_a_changed_list_stops_the_sweep_and_not_the_next_runs() {
        let (mut fake, cursor) = synced_under_both().await;
        *fake.unlisted.lock().unwrap() = vec!["103"];
        fake.content_fails_for = vec![("103", 403)];
        let eng = spaces(&["ENG"]);
        let (walked, position) = run_at(&fake, &eng, &cursor, noon() + hours(1)).await;
        assert_eq!(ids(&walked.items), ["101"]);
        assert!(walked.whole.is_empty(), "{:?}", walked.whole);
        assert_eq!(field(&position, "scope"), json!("space in (\"ENG\")"));
        assert_eq!(pages_of(&position), ["101", "102", "103"]);
        assert!(field(&position, "unswept").is_null(), "each row has a name");
        assert_eq!(field(&position, "walked_at"), json!("2026-08-23T13:00:00Z"));

        let (found, after) = run_at(&fake, &eng, &position, noon() + hours(2)).await;
        assert_eq!(ids(&found.items), ["102"]);
        assert!(found.items[0].deleted && found.whole.is_empty());
        assert_eq!(pages_of(&after), ["101", "103"]);
        let (idle, again) = run_at(&fake, &eng, &after, noon() + hours(3)).await;
        assert!(idle.items.is_empty() && idle.whole.is_empty());
        assert_eq!(again, after);
    }

    /// A backfill is not swept after, so the rows go on waiting.
    #[tokio::test]
    async fn a_backfill_keeps_that_a_walk_is_owed() {
        let fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        let mut position: Value = serde_json::from_str(&first).unwrap();
        position["unswept"] = json!(true);
        let position = position.to_string();
        let (_, after) = backfill(&fake, &all, &position).await;
        assert_eq!(field(&after, "unswept"), json!(true));
        edit(&fake, "103", "2026-08-22T11:00:00.000Z");
        let (_, after) = run_at(&fake, &all, &after, noon() + hours(1)).await;
        assert_eq!(field(&after, "unswept"), json!(true), "nor an ordinary run");
        let (walked, after) = run_at(&fake, &all, &after, noon() + hours(24)).await;
        assert_eq!(walked.whole, [crate::KIND_PAGE]);
        assert!(field(&after, "unswept").is_null(), "{after}");
    }

    // -- what a failed read hides (the supplement on #3224) ------------------

    /// The read of 101 fails once, and the run that met it hands 103, so its
    /// window passes the edit of 102, which was not asked for.
    #[tokio::test]
    async fn an_edit_behind_a_read_that_got_no_answer_arrives_with_the_next_run() {
        for status in [None, Some(503)] {
            let mut fake = Fake::new(a_corpus());
            let all = cfg(json!({}));
            let (_, first) = run(&fake, &all, None).await.unwrap();
            *fake.unlisted.lock().unwrap() = vec!["101", "102"];
            edit(&fake, "102", "2026-08-22T10:41:00.000Z");
            edit(&fake, "103", "2026-08-22T11:00:00.000Z");
            match status {
                None => fake.unanswered = Some("101"),
                Some(status) => fake.content_fails_for = vec![("101", status)],
            }
            let (handed, after) = run_at(&fake, &all, &first, noon()).await;
            assert_eq!(ids(&handed.items), ["103"], "{status:?}");
            assert_eq!(owed_by(&after), json!(["101", "102"]));
            assert_eq!(field(&after, "asked_to"), json!("101"));

            fake.unanswered = None;
            fake.content_fails_for.clear();
            let (handed, after) = run_at(&fake, &all, &after, noon()).await;
            assert_eq!(ids(&handed.items), ["102", "101"]);
            assert_eq!(handed.items[0].payload["version"]["number"], 7);
            assert!(owed_by(&after).is_null(), "{after}");
            assert!(field(&after, "asked_to").is_null(), "{after}");
            let (idle, again) = run_at(&fake, &all, &after, noon()).await;
            assert!(idle.items.is_empty(), "{:?}", ids(&idle.items));
            assert_eq!(again, after);
        }
    }

    #[tokio::test]
    async fn an_edit_of_a_page_whose_read_failed_arrives_once_it_answers() {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        *fake.unlisted.lock().unwrap() = vec!["101"];
        edit(&fake, "101", "2026-08-22T10:41:00.000Z");
        edit(&fake, "103", "2026-08-22T11:00:00.000Z");
        fake.content_fails_for = vec![("101", 500)];
        let (handed, after) = run_at(&fake, &all, &first, noon()).await;
        assert_eq!(ids(&handed.items), ["103"]);
        fake.content_fails_for.clear();
        let (handed, _) = run_at(&fake, &all, &after, noon()).await;
        assert_eq!(ids(&handed.items), ["101"]);
        assert_eq!(handed.items[0].payload["version"]["number"], 7);
    }

    /// Its window did not move either, so the edit is still in it.
    #[tokio::test]
    async fn a_failed_read_in_a_run_that_hands_nothing_moves_no_byte_and_loses_no_edit() {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        *fake.unlisted.lock().unwrap() = vec!["101"];
        edit(&fake, "101", "2026-08-22T10:41:00.000Z");
        fake.content_fails_for = vec![("101", 500)];
        let (idle, again) = run_at(&fake, &all, &first, noon()).await;
        assert!(idle.items.is_empty());
        assert_eq!(again, first);
        fake.content_fails_for.clear();
        let (handed, _) = run_at(&fake, &all, &again, noon()).await;
        assert_eq!(ids(&handed.items), ["101"]);
    }

    /// Pages behind ten failing ones are owed too, and `asked_to` makes the
    /// next run ask for them first so an edit on one arrives (#3260).
    #[tokio::test]
    async fn an_edit_behind_ten_pages_that_fail_arrives_with_the_next_run() {
        let (mut fake, first) = a_wiki(13).await;
        let all = cfg(json!({}));
        let lost = first_of(12);
        fake.content_fails_for = lost[..10].iter().map(|id| (*id, 500)).collect();
        *fake.unlisted.lock().unwrap() = lost;
        edit(&fake, "110", "2026-08-01T14:00:00.000Z");
        edit(&fake, "112", "2026-08-02T00:00:00.000Z");
        let (handed, after) = run_at(&fake, &all, &first, noon()).await;
        assert_eq!(ids(&handed.items), ["112"]);
        assert_eq!(owed_by(&after), json!(first_of(12)));
        assert_eq!(field(&after, "asked_to"), json!("109"));

        let (handed, after) = run_at(&fake, &all, &after, noon()).await;
        assert_eq!(ids(&handed.items), ["110", "111"]);
        assert_eq!(handed.items[0].payload["version"]["number"], 7);
        assert_eq!(owed_by(&after), json!(first_of(10)));
        assert!(field(&after, "asked_to").is_null(), "{after}");
    }

    /// It is owed after that, and `asked_to` lets the next run start behind it
    /// so 102 is read first and handed.
    #[tokio::test]
    async fn a_page_that_never_answers_ends_the_reads_once() {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        *fake.unlisted.lock().unwrap() = vec!["101", "102"];
        fake.unanswered = Some("101");
        edit(&fake, "103", "2026-08-22T11:00:00.000Z");
        forget_calls(&fake);
        let (handed, after) = run_at(&fake, &all, &first, noon()).await;
        assert_eq!(ids(&handed.items), ["103"]);
        assert_eq!(reads_by_id(&fake), ["content 101"]);
        assert_eq!(field(&after, "asked_to"), json!("101"));

        forget_calls(&fake);
        let (handed, after) = run_at(&fake, &all, &after, noon()).await;
        assert_eq!(ids(&handed.items), ["102"]);
        assert_eq!(reads_by_id(&fake), ["content 102", "content 101"]);
        assert_eq!(owed_by(&after), json!(["101"]));
        assert!(field(&after, "asked_to").is_null(), "{after}");

        forget_calls(&fake);
        let (idle, again) = run_at(&fake, &all, &after, noon()).await;
        assert!(idle.items.is_empty(), "{:?}", ids(&idle.items));
        assert_eq!(again, after);
        assert_eq!(reads_by_id(&fake), ["content 101", "content 102"]);
    }

    #[tokio::test]
    async fn owed_pages_that_fail_count_toward_a_ten_of_their_own() {
        for status in [500, 503] {
            let (mut fake, first) = a_wiki_out_of_sight(12).await;
            fake.content_status = Some(status);
            let mut owing: Value = serde_json::from_str(&first).unwrap();
            owing["owed"] = json!(first_of(12));
            let (idle, _) = run_at(&fake, &cfg(json!({})), &owing.to_string(), noon()).await;
            assert!(idle.items.is_empty());
            assert_eq!(reads_by_id(&fake).len(), 10, "{:?}", reads_by_id(&fake));
        }
    }

    /// 102 ends the reads after the walk, and the edit of 103 is behind it.
    #[tokio::test]
    async fn an_edit_behind_a_failed_read_after_a_whole_walk_arrives_with_the_next_run() {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        purge(&fake, "101");
        fake.trash = Trash::Hidden;
        *fake.unlisted.lock().unwrap() = vec!["102", "103"];
        fake.content_fails_for = vec![("102", 500)];
        edit(&fake, "103", "2026-08-22T10:45:00.000Z");
        edit(&fake, "104", "2026-08-22T11:30:00.000Z");
        let due = noon() + hours(24);
        let (walked, after) = run_at(&fake, &all, &first, due).await;
        assert_eq!(ids(&walked.items), ["100", "104"]);
        assert_eq!(owed_by(&after), json!(["102", "103"]));
        assert_eq!(field(&after, "asked_to"), json!("102"));
        fake.content_fails_for.clear();
        let (handed, after) = run_at(&fake, &all, &after, due + hours(1)).await;
        assert_eq!(ids(&handed.items), ["103", "102"]);
        assert_eq!(handed.items[0].payload["version"]["number"], 7);
        assert!(owed_by(&after).is_null(), "{after}");
        assert!(field(&after, "asked_to").is_null(), "{after}");
    }

    /// 600 is above the limit. It was not asked for whatever the reads came to.
    #[tokio::test]
    async fn a_failed_read_after_a_whole_walk_owes_no_page_above_the_limit() {
        let (mut fake, first) = a_large_wiki(600).await;
        *fake.unlisted.lock().unwrap() = first_of(501);
        fake.content_fails_for = vec![("100", 500)];
        let due = noon() + hours(24);
        let (walked, after) = run_at(&fake, &cfg(json!({})), &first, due).await;
        assert_eq!(walked.items.len(), 99, "the listed ones");
        assert_eq!(owed_by(&after), json!(first_of(500)));
    }

    /// The comment of a page not asked for makes it owed only where the run
    /// stores a position.
    #[tokio::test]
    async fn a_comment_on_a_page_not_asked_for_is_met_again_by_a_run_that_handed_nothing() {
        let (fake, first) = a_large_wiki(600).await;
        let all = cfg(json!({}));
        *fake.unlisted.lock().unwrap() = first_of(501);
        let note = plain_comment("900", "2026-08-01T10:05:00.000Z", 1, "mara", "New.");
        a_comment_lands_on(&fake, "300", note);
        let (idle, again) = run_at(&fake, &all, &first, noon() + hours(1)).await;
        assert!(idle.items.is_empty());
        assert_eq!(again, first);
        edit(&fake, "699", "2026-08-01T10:10:00.000Z");
        let (handed, after) = run_at(&fake, &all, &again, noon() + hours(2)).await;
        assert_eq!(ids(&handed.items), ["699"]);
        assert_eq!(owed_by(&after), json!(["300"]));
    }

    // -- a walk that is owed and not swept after (the supplement on #3224) ----

    /// OPS is taken out, and the backfill before the next sync starts from a
    /// position this build can't read. Its own names ENG alone, and no list: the
    /// walk is owed for 102's row. One page that can't be read must not cancel it.
    #[tokio::test]
    async fn a_walk_still_owed_after_a_backfill_is_owed_a_day_later() {
        let (mut fake, cursor) = synced_under_both().await;
        let eng = spaces(&["ENG"]);
        let mut unreadable: Value = serde_json::from_str(&cursor).unwrap();
        unreadable["v"] = json!(4);
        let (_, position) = backfill(&fake, &eng, &unreadable.to_string()).await;
        assert_eq!(pages_of(&position), ["101", "103"]);
        *fake.unlisted.lock().unwrap() = vec!["103"];
        fake.content_fails_for = vec![("103", 500)];
        let (walked, after) = run_at(&fake, &eng, &position, noon()).await;
        assert_eq!(ids(&walked.items), ["101"]);
        assert!(walked.whole.is_empty(), "{:?}", walked.whole);
        assert_eq!(field(&after, "scope"), json!("space in (\"ENG\")"));
        assert_eq!(field(&after, "unswept"), json!(true));

        let (idle, again) = run_at(&fake, &eng, &after, noon() + hours(1)).await;
        assert!(idle.items.is_empty() && idle.whole.is_empty());
        assert_eq!(again, after);
        fake.content_fails_for.clear();
        let (walked, after) = run_at(&fake, &eng, &after, noon() + hours(24)).await;
        assert_eq!(walked.whole, [crate::KIND_PAGE]);
        assert!(field(&after, "unswept").is_null(), "{after}");
    }

    /// Nothing is unmet without names, but the walk itself may meet a page it
    /// can't hand.
    #[tokio::test]
    async fn a_walk_from_a_position_without_its_pages_that_keeps_a_row_owes_the_sweep() {
        let (mut fake, cursor) = synced_under_both().await;
        let mut nameless: Value = serde_json::from_str(&cursor).unwrap();
        nameless.as_object_mut().unwrap().remove("pages");
        cut_and_refuse(&mut fake, "101", 500);
        let eng = spaces(&["ENG"]);
        let (walked, after) = run_at(&fake, &eng, &nameless.to_string(), noon()).await;
        assert_eq!(ids(&walked.items), ["103"]);
        assert!(walked.whole.is_empty(), "{:?}", walked.whole);
        assert_eq!(field(&after, "unswept"), json!(true));
        // It had no name, so it gets none, and is back for the next run.
        assert_eq!(pages_of(&after), ["103"]);
        assert!(owed_by(&after).is_null(), "{after}");
        fake.comments_fail_for.clear();
        let (handed, after) = run_at(&fake, &eng, &after, noon() + hours(1)).await;
        assert_eq!(ids(&handed.items), ["101"]);
        assert_eq!(pages_of(&after), ["101", "103"]);
    }

    /// A whole walk meets pages no ordinary run does, and it is due on every run
    /// until it is made.
    #[tokio::test]
    async fn a_listed_page_whose_thread_fails_does_not_stop_a_whole_walk() {
        for status in [403, 500] {
            let mut fake = Fake::new(a_corpus());
            let all = cfg(json!({}));
            let (_, first) = run(&fake, &all, None).await.unwrap();
            purge(&fake, "101");
            fake.trash = Trash::Hidden;
            cut_and_refuse(&mut fake, "104", status);
            let due = noon() + hours(24);
            let (walked, after) = run_at(&fake, &all, &first, due).await;
            assert_eq!(ids(&walked.items), ["100", "102", "103"], "{status}");
            assert!(walked.whole.is_empty(), "{:?}", walked.whole);
            assert_eq!(pages_of(&after), ["100", "102", "103", "104"]);
            assert_eq!(owed_by(&after), json!(["104"]));
            assert_eq!(watermark(&after), watermark(&first));

            let (idle, again) = run_at(&fake, &all, &after, due + hours(1)).await;
            assert!(idle.items.is_empty() && idle.whole.is_empty());
            assert_eq!(again, after);
            fake.comments_fail_for.clear();
            let (handed, after) = run_at(&fake, &all, &after, due + hours(2)).await;
            assert_eq!(ids(&handed.items), ["104"]);
            assert!(owed_by(&after).is_null(), "{after}");
        }
    }

    /// `n` listed pages whose threads answer 500, and a position whose walk is
    /// due.
    async fn a_due_walk_over(n: usize) -> (Fake, String) {
        let (mut fake, first) = a_wiki(12).await;
        for id in first_of(n) {
            cut_and_refuse(&mut fake, id, 500);
        }
        fake.comments_fail_for = first_of(n).into_iter().map(|id| (id, 500)).collect();
        let mut owing: Value = serde_json::from_str(&unstamped(&first)).unwrap();
        owing["unswept"] = json!(true);
        (fake, owing.to_string())
    }

    /// That many are no fault of a page, and the reader is to see it.
    #[tokio::test]
    async fn eleven_threads_that_fail_fail_a_whole_walk() {
        let all = cfg(json!({}));
        let (fake, position) = a_due_walk_over(10).await;
        let (walked, after) = run_at(&fake, &all, &position, noon()).await;
        assert_eq!(ids(&walked.items), ["110", "111"]);
        assert!(walked.whole.is_empty(), "{:?}", walked.whole);
        assert_eq!(owed_by(&after), json!(first_of(10)));

        let (fake, position) = a_due_walk_over(11).await;
        let error = run(&fake, &all, Some(position))
            .await
            .expect_err("it fails");
        assert_eq!(error.status(), Some(500));
    }

    // -- a listed page whose thread fails, in the other runs (#3204) ----------

    /// Every page of [`a_corpus`] but 102.
    const BUT_102: [&str; 4] = ["100", "101", "103", "104"];

    /// [`a_corpus`] synced, then 102 edited, whose thread fails with `status`, and
    /// 103.
    async fn an_edit_whose_thread_fails(status: u16) -> (Fake, String) {
        let mut fake = Fake::new(a_corpus());
        let (_, first) = run(&fake, &cfg(json!({})), None).await.unwrap();
        cut_and_refuse(&mut fake, "102", status);
        edit(&fake, "102", "2026-08-22T11:00:00.000Z");
        edit(&fake, "103", "2026-08-22T10:41:00.000Z");
        forget_calls(&fake);
        (fake, first)
    }

    #[tokio::test]
    async fn an_edited_page_whose_thread_fails_stops_no_ordinary_run() {
        let all = cfg(json!({}));
        for status in [404, 403, 500, 0] {
            let (mut fake, first) = an_edit_whose_thread_fails(status).await;
            let (handed, after) = run_at(&fake, &all, &first, noon()).await;
            assert_eq!(ids(&handed.items), ["103"], "{status}");
            assert!(handed.whole.is_empty(), "{:?}", handed.whole);
            assert_eq!(watermark(&after), "2026-08-22T11:00:00Z", "102's date");
            assert_eq!(pages_of(&after), EVERY);
            assert_eq!(owed_by(&after), json!(["102"]));
            assert!(field(&after, "unswept").is_null(), "{after}");
            assert_eq!(asked_for_comments(&fake), 1, "{:?}", fake.calls());

            let (idle, again) = run_at(&fake, &all, &after, noon() + hours(1)).await;
            assert!(idle.items.is_empty(), "{:?}", ids(&idle.items));
            assert_eq!(again, after);
            fake.comments_fail_for.clear();
            let (handed, after) = run_at(&fake, &all, &after, noon() + hours(2)).await;
            assert_eq!(ids(&handed.items), ["102"]);
            assert!(owed_by(&after).is_null(), "{after}");
            let (idle, again) = run_at(&fake, &all, &after, noon() + hours(3)).await;
            assert!(idle.items.is_empty(), "{:?}", ids(&idle.items));
            assert_eq!(again, after);
        }
    }

    #[tokio::test]
    async fn a_skipped_edit_in_a_run_that_hands_nothing_moves_no_byte() {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        cut_and_refuse(&mut fake, "102", 500);
        edit(&fake, "102", "2026-08-22T11:00:00.000Z");
        for _ in 0..2 {
            forget_calls(&fake);
            let (idle, again) = run_at(&fake, &all, &first, noon()).await;
            assert!(idle.items.is_empty() && idle.whole.is_empty());
            assert_eq!(again, first);
            assert_eq!(asked_for_comments(&fake), 1, "{:?}", fake.calls());
        }
        fake.comments_fail_for.clear();
        let (handed, _) = run_at(&fake, &all, &first, noon()).await;
        assert_eq!(ids(&handed.items), ["102"]);
    }

    #[tokio::test]
    async fn a_new_page_whose_thread_fails_on_an_ordinary_run_gets_no_name() {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        let new = page_in("ENG", "200", "2026-08-22T11:00:00.000Z");
        fake.pages.lock().unwrap().push(new);
        cut_and_refuse(&mut fake, "200", 500);
        edit(&fake, "103", "2026-08-22T10:41:00.000Z");
        let (handed, after) = run_at(&fake, &all, &first, noon()).await;
        assert_eq!(ids(&handed.items), ["103"]);
        assert_eq!(pages_of(&after), EVERY);
        assert!(owed_by(&after).is_null(), "{after}");

        forget_calls(&fake);
        let (idle, again) = run_at(&fake, &all, &after, noon() + hours(1)).await;
        assert!(idle.items.is_empty(), "{:?}", ids(&idle.items));
        assert_eq!(again, after);
        assert_eq!(asked_for_comments(&fake), 1, "{:?}", fake.calls());
        fake.comments_fail_for.clear();
        let (handed, after) = run_at(&fake, &all, &after, noon() + hours(2)).await;
        assert_eq!(ids(&handed.items), ["200"]);
        assert!(pages_of(&after).contains(&"200".to_owned()));
    }

    /// Such a run names every page its listing has. Named, in `seen` and not owed,
    /// 102 would keep its old text.
    #[tokio::test]
    async fn a_skipped_page_gets_no_name_from_a_position_without_its_pages() {
        let (mut fake, first) = an_edit_whose_thread_fails(500).await;
        let all = cfg(json!({}));
        let mut unnamed: Value = serde_json::from_str(&first).unwrap();
        unnamed.as_object_mut().unwrap().remove("pages");
        let (handed, after) = run_at(&fake, &all, &unnamed.to_string(), noon()).await;
        assert_eq!(ids(&handed.items), ["103"]);
        assert_eq!(pages_of(&after), BUT_102);
        assert!(owed_by(&after).is_null(), "{after}");
        assert_eq!(field(&after, "unswept"), json!(true));
        fake.comments_fail_for.clear();
        let (handed, after) = run_at(&fake, &all, &after, noon()).await;
        assert_eq!(ids(&handed.items), ["102"]);
        assert_eq!(pages_of(&after), EVERY);
    }

    /// The mirror most likely holds 102, and no name says so. Trashed before its
    /// thread answers, it leaves with the whole walk that is owed for it. While it
    /// stays and fails, that walk is made once a day.
    #[tokio::test]
    async fn a_page_skipped_from_a_position_without_its_pages_and_trashed_leaves_with_a_whole_walk()
    {
        let all = cfg(json!({}));
        for trashed in [true, false] {
            let (fake, first) = an_edit_whose_thread_fails(500).await;
            let mut unnamed: Value = serde_json::from_str(&unstamped(&first)).unwrap();
            unnamed.as_object_mut().unwrap().remove("pages");
            let (handed, after) = run_at(&fake, &all, &unnamed.to_string(), noon()).await;
            assert_eq!(ids(&handed.items), ["103"]);
            assert!(handed.whole.is_empty(), "{:?}", handed.whole);
            assert_eq!(pages_of(&after), BUT_102);
            assert_eq!(field(&after, "unswept"), json!(true));

            if trashed {
                trash(&fake, "102");
            }
            let (walked, after) = run_at(&fake, &all, &after, noon() + hours(1)).await;
            assert_eq!(ids(&walked.items), BUT_102, "trashed: {trashed}");
            if trashed {
                assert_eq!(walked.whole, [crate::KIND_PAGE]);
                assert!(field(&after, "unswept").is_null(), "{after}");
            } else {
                assert!(walked.whole.is_empty(), "{:?}", walked.whole);
                assert_eq!(field(&after, "unswept"), json!(true));
            }

            forget_calls(&fake);
            let (idle, again) = run_at(&fake, &all, &after, noon() + hours(2)).await;
            assert!(idle.items.is_empty() && idle.whole.is_empty());
            assert_eq!(again, after);
            let resumed = |c: &String| c.contains("type = page") && c.contains("lastmodified >=");
            assert!(fake.calls().iter().any(resumed), "{:?}", fake.calls());
        }
    }

    /// That many are no fault of a page, on an ordinary run or a first sync.
    #[tokio::test]
    async fn eleven_threads_that_fail_fail_any_run() {
        let all = cfg(json!({}));
        for failing in [10, 11] {
            let (mut fake, first) = a_wiki(12).await;
            for id in first_of(11) {
                cut_and_refuse(&mut fake, id, 500);
                edit(&fake, id, "2026-08-02T00:00:00.000Z");
            }
            let threads = first_of(failing).into_iter().map(|id| (id, 500));
            fake.comments_fail_for = threads.collect();
            if failing == 11 {
                for cursor in [Some(first), None] {
                    let error = run(&fake, &all, cursor).await.expect_err("it fails");
                    assert_eq!(error.status(), Some(500));
                }
                continue;
            }
            let (handed, after) = run_at(&fake, &all, &first, noon()).await;
            assert_eq!(ids(&handed.items), ["110"]);
            assert_eq!(owed_by(&after), json!(first_of(10)));
            let (handed, whole, _) = run_whole(&fake, &all, None).await;
            assert_eq!(ids(&handed), ["110", "111"]);
            assert!(whole.is_empty(), "{whole:?}");
        }
    }

    /// The credential is fine, so the reader isn't to be asked for it again. One
    /// more page than a run skips, in the page walk, in the comment walk, and in a
    /// walk that could hand none.
    #[tokio::test]
    async fn too_many_pages_that_fail_are_no_fault_of_the_credential() {
        let all = cfg(json!({}));
        for (status, unreachable) in [(403, false), (500, false), (0, true)] {
            let (mut listed, first) = a_wiki(12).await;
            for id in first_of(11) {
                cut_and_refuse(&mut listed, id, status);
                edit(&listed, id, "2026-08-02T00:00:00.000Z");
            }
            listed.comments_fail_for = first_of(11).into_iter().map(|id| (id, status)).collect();
            let of_the_walk = run(&listed, &all, Some(first)).await.expect_err("it fails");
            let mut whole = Fake::new(a_corpus());
            for id in EVERY {
                cut_and_refuse(&mut whole, id, status);
            }
            whole.comments_fail_for = EVERY.into_iter().map(|id| (id, status)).collect();
            let of_none = run(&whole, &all, None).await.expect_err("it fails");
            let mut errors = vec![of_the_walk, of_none];
            // Any number of refused pages is skipped there.
            if status != 403 {
                let (mut commented, first) = commented_pages(11).await;
                let failing = first_of(11).into_iter().map(|id| (id, status));
                commented.content_fails_for = failing.collect();
                errors.push(failure_of_the_comment_walk(&commented, &first).await);
            }
            for error in errors {
                match &error {
                    SourceError::Unreachable(_) => assert!(unreachable, "{error:?}"),
                    SourceError::Protocol {
                        status: said,
                        message,
                    } => {
                        assert!(!unreachable, "{error:?}");
                        assert_eq!(*said, Some(status));
                        assert!(message.contains("pages"), "{message}");
                    }
                    _ => panic!("{status}: {error:?}"),
                }
            }
        }
    }

    #[tokio::test]
    async fn a_401_from_a_thread_fails_any_run() {
        let (fake, first) = an_edit_whose_thread_fails(401).await;
        for cursor in [Some(first), None] {
            let error = run(&fake, &cfg(json!({})), cursor)
                .await
                .expect_err("it fails");
            assert_eq!(error.status(), Some(401));
        }
    }

    #[tokio::test]
    async fn a_comment_on_a_page_the_walk_skipped_is_not_asked_for_again() {
        let (fake, first) = an_edit_whose_thread_fails(500).await;
        let comment = plain_comment("952", "2026-08-22T11:05:00.000Z", 1, "mara", "And.");
        let hit = comment_hit(&comment, "102");
        fake.comment_hits.lock().unwrap().push(hit);
        let (handed, after) = run_at(&fake, &cfg(json!({})), &first, noon()).await;
        assert_eq!(ids(&handed.items), ["103"]);
        assert_eq!(owed_by(&after), json!(["102"]));
        assert_eq!(asked_for_comments(&fake), 1, "{:?}", fake.calls());
        assert!(reads_by_id(&fake).is_empty(), "{:?}", reads_by_id(&fake));
    }

    #[tokio::test]
    async fn a_skipped_page_that_is_trashed_leaves() {
        let (fake, first) = an_edit_whose_thread_fails(500).await;
        let all = cfg(json!({}));
        let (_, after) = run_at(&fake, &all, &first, noon()).await;
        assert_eq!(owed_by(&after), json!(["102"]));
        trash(&fake, "102");
        let (found, after) = run_at(&fake, &all, &after, noon()).await;
        assert_eq!(ids(&found.items), ["102"]);
        assert!(found.items[0].deleted);
        assert!(owed_by(&after).is_null(), "{after}");
    }

    /// A first sync of a large wiki would otherwise start over on every run. Into
    /// an empty mirror nothing can leave.
    #[tokio::test]
    async fn a_thread_that_fails_in_a_first_sync_stops_no_run() {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, healthy) = run(&fake, &all, None).await.unwrap();
        cut_and_refuse(&mut fake, "102", 500);
        let (handed, whole, after) = run_whole(&fake, &all, None).await;
        assert_eq!(ids(&handed), BUT_102);
        assert!(whole.is_empty(), "{whole:?}");
        assert_eq!(pages_of(&after), BUT_102);
        assert!(owed_by(&after).is_null(), "{after}");
        assert!(field(&after, "unswept").is_null(), "{after}");
        assert_eq!(field(&after, "scope"), field(&healthy, "scope"));

        forget_calls(&fake);
        let (idle, again) = run_at(&fake, &all, &after, noon() + hours(1)).await;
        assert!(idle.items.is_empty() && idle.whole.is_empty());
        assert_eq!(again, after);
        let resumed = |c: &String| c.contains("type = page") && c.contains("lastmodified >=");
        assert!(fake.calls().iter().any(resumed), "{:?}", fake.calls());
        fake.comments_fail_for.clear();
        let (handed, after) = run_at(&fake, &all, &after, noon() + hours(2)).await;
        assert_eq!(ids(&handed.items), ["102"]);
        assert_eq!(pages_of(&after), EVERY);
    }

    #[tokio::test]
    async fn a_first_sync_that_could_hand_no_page_fails() {
        let mut fake = Fake::new(a_corpus());
        for id in EVERY {
            cut_and_refuse(&mut fake, id, 500);
        }
        fake.comments_fail_for = EVERY.into_iter().map(|id| (id, 500)).collect();
        let error = run(&fake, &cfg(json!({})), None)
            .await
            .expect_err("it fails");
        assert_eq!(error.status(), Some(500));
    }

    #[tokio::test]
    async fn a_thread_that_fails_in_a_backfill_stops_no_run() {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        cut_and_refuse(&mut fake, "102", 500);
        let (handed, after) = backfill(&fake, &all, &first).await;
        assert_eq!(handed, BUT_102);
        assert_eq!(pages_of(&after), EVERY);
        assert_eq!(owed_by(&after), json!(["102"]));
        assert!(field(&after, "unswept").is_null(), "{after}");
        fake.comments_fail_for.clear();
        let (handed, _) = run_at(&fake, &all, &after, noon()).await;
        assert_eq!(ids(&handed.items), ["102"]);
    }

    /// The mirror may hold rows this walk did not meet, and no name stands for
    /// them. So it is made again a day later, and swept after then.
    #[tokio::test]
    async fn a_thread_that_fails_from_a_position_this_build_cannot_read_stops_the_sweep_and_not_the_run()
     {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        cut_and_refuse(&mut fake, "102", 500);
        let mut unreadable: Value = serde_json::from_str(&first).unwrap();
        unreadable["v"] = json!(4);
        let (handed, after) = run_at(&fake, &all, &unreadable.to_string(), noon()).await;
        assert_eq!(ids(&handed.items), BUT_102);
        assert!(handed.whole.is_empty(), "{:?}", handed.whole);
        assert_eq!(field(&after, "scope"), field(&first, "scope"));
        assert_eq!(field(&after, "unswept"), json!(true));
        assert_eq!(pages_of(&after), BUT_102);

        let (idle, again) = run_at(&fake, &all, &after, noon() + hours(1)).await;
        assert!(idle.items.is_empty() && idle.whole.is_empty());
        assert_eq!(again, after);
        fake.comments_fail_for.clear();
        let (handed, after) = run_at(&fake, &all, &after, noon() + hours(2)).await;
        assert_eq!(ids(&handed.items), ["102"]);
        assert!(handed.whole.is_empty(), "{:?}", handed.whole);
        let (walked, after) = run_at(&fake, &all, &after, noon() + hours(24)).await;
        assert_eq!(walked.whole, [crate::KIND_PAGE]);
        assert_eq!(ids(&walked.items), EVERY);
        assert!(field(&after, "unswept").is_null(), "{after}");
    }

    #[tokio::test]
    async fn a_401_from_a_thread_in_a_whole_walk_fails_the_run() {
        let (mut fake, position) = a_due_walk_over(1).await;
        fake.comments_fail_for = vec![("100", 401)];
        let error = run(&fake, &cfg(json!({})), Some(position))
            .await
            .expect_err("it fails");
        assert_eq!(error.status(), Some(401));
    }

    // -- the second supplement on #3224 ---------------------------------------

    /// The searches of the re-read, which asks for pages by their ids whole.
    fn re_reads(fake: &Fake) -> usize {
        let calls = fake.calls();
        let by_id = |c: &&String| c.starts_with("search ") && c.contains("id in (");
        calls.iter().filter(by_id).count()
    }

    /// `position` owing `owed`.
    fn owing(position: &str, owed: &[&str]) -> String {
        let mut position: Value = serde_json::from_str(position).unwrap();
        position["owed"] = json!(owed);
        position.to_string()
    }

    /// `position` whose whole walk is due.
    fn due(position: &str) -> String {
        let mut position: Value = serde_json::from_str(&unstamped(position)).unwrap();
        position["unswept"] = json!(true);
        position.to_string()
    }

    fn move_to(fake: &Fake, id: &str, place: usize) {
        for p in fake.pages.lock().unwrap().iter_mut() {
            if p["id"] == json!(id) {
                p["extensions"] = json!({ "position": place });
            }
        }
    }

    /// The body of 101 doesn't render. Read by its id while the index lacked it,
    /// it became owed, and its debt leads every run to its search.
    #[tokio::test]
    async fn an_owed_page_that_breaks_its_search_fails_no_run() {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        *fake.unlisted.lock().unwrap() = vec!["101"];
        fake.content_fails_for = vec![("101", 500)];
        edit(&fake, "103", "2026-08-22T11:00:00.000Z");
        let (_, after) = run_at(&fake, &all, &first, noon()).await;
        assert_eq!(owed_by(&after), json!(["101"]));

        fake.unlisted.lock().unwrap().clear();
        fake.search_breaks_on = vec![("101", 500)];
        forget_calls(&fake);
        let (idle, again) = run_at(&fake, &all, &after, noon()).await;
        assert!(idle.items.is_empty() && idle.whole.is_empty());
        assert_eq!(again, after);
        assert_eq!(re_reads(&fake), 1, "a group of one is not asked for twice");
        assert!(reads_by_id(&fake).is_empty());
    }

    /// 101 breaks the search of the three. Asked for together each time, the other
    /// two would never arrive.
    #[tokio::test]
    async fn pages_asked_for_with_one_that_breaks_the_search_are_handed() {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        move_to(&fake, "102", 5);
        let back = page_in("ENG", "200", "2026-08-18T09:00:00.000Z");
        fake.pages.lock().unwrap().push(back);
        fake.search_breaks_on = vec![("101", 500)];
        let (handed, after) = run_at(&fake, &all, &owing(&first, &["101"]), noon()).await;
        assert_eq!(sorted(ids(&handed.items)), ["102", "200"]);
        assert_eq!(owed_by(&after), json!(["101"]));

        forget_calls(&fake);
        let (idle, again) = run_at(&fake, &all, &after, noon()).await;
        assert!(idle.items.is_empty(), "{:?}", ids(&idle.items));
        assert_eq!(again, after);
        assert_eq!(re_reads(&fake), 1, "it is alone in its group now");
    }

    #[tokio::test]
    async fn a_page_that_is_back_and_breaks_its_search_gets_no_name() {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        let back = page_in("ENG", "200", "2026-08-18T09:00:00.000Z");
        fake.pages.lock().unwrap().push(back);
        fake.search_breaks_on = vec![("200", 500)];
        edit(&fake, "103", "2026-08-22T11:00:00.000Z");
        let (handed, after) = run_at(&fake, &all, &first, noon()).await;
        assert_eq!(ids(&handed.items), ["103"]);
        assert_eq!(pages_of(&after), EVERY);
        assert!(owed_by(&after).is_null(), "{after}");
        fake.search_breaks_on.clear();
        let (handed, after) = run_at(&fake, &all, &after, noon()).await;
        assert_eq!(ids(&handed.items), ["200"]);
        assert!(pages_of(&after).contains(&"200".to_owned()));
    }

    /// Its new place is recorded, so nothing but the debt asks for it again.
    #[tokio::test]
    async fn a_moved_page_that_breaks_its_search_is_owed() {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        move_to(&fake, "101", 5);
        fake.search_breaks_on = vec![("101", 500)];
        edit(&fake, "103", "2026-08-22T11:00:00.000Z");
        let (handed, after) = run_at(&fake, &all, &first, noon()).await;
        assert_eq!(ids(&handed.items), ["103"]);
        assert_eq!(owed_by(&after), json!(["101"]));
        assert_eq!(field(&after, "positions")["101"], json!(5));
        fake.search_breaks_on.clear();
        let (handed, after) = run_at(&fake, &all, &after, noon()).await;
        assert_eq!(ids(&handed.items), ["101"]);
        assert!(owed_by(&after).is_null(), "{after}");
    }

    /// Each may take the transport's 45 seconds.
    #[tokio::test]
    async fn ten_searches_without_an_answer_end_the_re_read() {
        let (mut fake, first) = a_wiki(13).await;
        for (n, id) in first_of(12).into_iter().enumerate() {
            move_to(&fake, id, 50 + n);
        }
        fake.search_breaks_on = first_of(12).into_iter().map(|id| (id, 0)).collect();
        edit(&fake, "112", "2026-08-02T00:00:00.000Z");
        let (handed, after) = run_at(&fake, &cfg(json!({})), &first, noon()).await;
        assert_eq!(ids(&handed.items), ["112"]);
        assert_eq!(re_reads(&fake), 10);
        assert_eq!(owed_by(&after), json!(first_of(12)), "none is forgotten");
        assert_eq!(field(&after, "reread_to"), json!("108"));
    }

    /// A failure that answers costs no waiting, so it ends nothing.
    #[tokio::test]
    async fn twelve_searches_that_answer_500_hide_no_page_behind_them() {
        let (mut fake, first) = a_wiki(13).await;
        for (n, id) in first_of(13).into_iter().enumerate() {
            move_to(&fake, id, 50 + n);
        }
        fake.search_breaks_on = first_of(12).into_iter().map(|id| (id, 500)).collect();
        let (handed, after) = run_at(&fake, &cfg(json!({})), &first, noon()).await;
        assert_eq!(ids(&handed.items), ["112"]);
        assert_eq!(owed_by(&after), json!(first_of(12)));
    }

    #[tokio::test]
    async fn a_401_from_the_search_of_the_re_read_fails_the_run() {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        fake.search_breaks_on = vec![("101", 401)];
        let error = run(&fake, &all, Some(owing(&first, &["101"])))
            .await
            .expect_err("it fails");
        assert_eq!(error.status(), Some(401));
    }

    /// It stores nothing, so it would be made again on every run and end well each
    /// time.
    #[tokio::test]
    async fn a_whole_walk_that_could_hand_no_page_fails() {
        let (mut fake, first) = a_wiki(3).await;
        for id in first_of(3) {
            cut_and_refuse(&mut fake, id, 500);
        }
        fake.comments_fail_for = first_of(3).into_iter().map(|id| (id, 500)).collect();
        let error = run(&fake, &cfg(json!({})), Some(due(&first)))
            .await
            .expect_err("it fails");
        assert_eq!(error.status(), Some(500));

        let (mut fake, cursor) = synced_under_both().await;
        cut_and_refuse(&mut fake, "101", 500);
        cut_and_refuse(&mut fake, "103", 500);
        fake.comments_fail_for = vec![("101", 500), ("103", 500)];
        assert_eq!(failure_of(&fake, &cursor).await.status(), Some(500));
    }

    /// The index lists 103, whose comments fail, and lacks 101. A page read by its
    /// id moves no watermark, and without one each run would walk whole.
    #[tokio::test]
    async fn a_whole_walk_that_handed_only_pages_read_by_id_takes_a_watermark() {
        let (mut fake, cursor) = synced_under_both().await;
        *fake.unlisted.lock().unwrap() = vec!["101"];
        cut_and_refuse(&mut fake, "103", 500);
        let eng = spaces(&["ENG"]);
        let (walked, after) = run_at(&fake, &eng, &cursor, noon()).await;
        assert_eq!(ids(&walked.items), ["101"]);
        assert!(walked.whole.is_empty(), "{:?}", walked.whole);
        assert_eq!(watermark(&after), "2026-08-22T11:48:00Z");

        // 102 is out of the list, and leaves with the next run.
        let (found, after) = run_at(&fake, &eng, &after, noon() + hours(1)).await;
        assert_eq!(ids(&found.items), ["102"]);
        assert!(found.items[0].deleted);
        forget_calls(&fake);
        let (idle, again) = run_at(&fake, &eng, &after, noon() + hours(2)).await;
        assert!(idle.items.is_empty() && idle.whole.is_empty());
        assert_eq!(again, after);
        let unbounded: Vec<String> = fake
            .calls()
            .into_iter()
            .filter(|c| c.contains("type = comment") && !c.contains("lastmodified >="))
            .collect();
        assert!(unbounded.is_empty(), "{unbounded:?}");
    }

    #[tokio::test]
    async fn a_skipped_row_edited_during_the_walk_holds_the_watermark_at_the_ceiling() {
        let mut fake = Fake::new(a_corpus());
        let two = cfg(json!({ "page_size": 2 }));
        let (_, first) = run(&fake, &two, None).await.unwrap();
        cut_and_refuse(&mut fake, "104", 500);
        *fake.edit_mid_walk.lock().unwrap() = Some(vec![("104", "2026-08-22T11:59:00.000Z")]);
        let (walked, after) = run_at(&fake, &two, &due(&first), noon()).await;
        assert_eq!(ids(&walked.items), ["100", "101", "102", "103"]);
        assert_eq!(watermark(&after), "2026-08-22T10:40:00Z");
    }

    /// Eleven pages the index lacks: ten owed ones that answer 403, as a space the
    /// account lost, and 110.
    async fn ten_owed_that_fail() -> (Fake, String) {
        let (mut fake, first) = a_wiki(12).await;
        *fake.unlisted.lock().unwrap() = first_of(11);
        fake.content_fails_for = first_of(10).into_iter().map(|id| (id, 403)).collect();
        (fake, owing(&first, &first_of(10)))
    }

    #[tokio::test]
    async fn ten_owed_pages_that_fail_keep_no_trashed_page_from_leaving() {
        let (fake, position) = ten_owed_that_fail().await;
        trash(&fake, "110");
        let (found, after) = run_at(&fake, &cfg(json!({})), &position, noon()).await;
        assert_eq!(ids(&found.items), ["110"]);
        assert!(found.items[0].deleted);
        assert_eq!(owed_by(&after), json!(first_of(10)));
    }

    #[tokio::test]
    async fn ten_owed_pages_that_fail_hide_no_edit_of_another_page() {
        let (fake, position) = ten_owed_that_fail().await;
        edit(&fake, "110", "2026-08-01T11:30:00.000Z");
        let (handed, _) = run_at(&fake, &cfg(json!({})), &position, noon()).await;
        assert_eq!(ids(&handed.items), ["110"]);
    }

    #[tokio::test]
    async fn each_kind_of_missing_page_has_a_ten_of_its_own() {
        let (mut fake, first) = a_wiki_out_of_sight(24).await;
        fake.content_status = Some(500);
        let position = owing(&first, &first_of(12));
        let (idle, _) = run_at(&fake, &cfg(json!({})), &position, noon()).await;
        assert!(idle.items.is_empty());
        assert_eq!(reads_by_id(&fake).len(), 20, "{:?}", reads_by_id(&fake));
    }

    /// Named, a page the mirror never held would be read by its id whenever the
    /// index lacks it, and could cost a whole walk (#3199).
    #[tokio::test]
    async fn a_new_page_whose_thread_fails_in_a_whole_walk_gets_no_name() {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        let new = page_in("ENG", "200", "2026-08-20T09:00:00.000Z");
        fake.pages.lock().unwrap().push(new);
        cut_and_refuse(&mut fake, "200", 500);
        let (walked, after) = run_at(&fake, &all, &due(&first), noon()).await;
        assert_eq!(ids(&walked.items), EVERY);
        assert!(walked.whole.is_empty(), "{:?}", walked.whole);
        assert_eq!(pages_of(&after), EVERY);
        assert!(owed_by(&after).is_null(), "{after}");

        forget_calls(&fake);
        let (idle, again) = run_at(&fake, &all, &after, noon() + hours(1)).await;
        assert!(idle.items.is_empty(), "{:?}", ids(&idle.items));
        assert_eq!(again, after);
        assert_eq!(asked_for_comments(&fake), 1, "{:?}", fake.calls());
        fake.comments_fail_for.clear();
        let (handed, after) = run_at(&fake, &all, &after, noon() + hours(2)).await;
        assert_eq!(ids(&handed.items), ["200"]);
        assert!(pages_of(&after).contains(&"200".to_owned()));
    }

    #[tokio::test]
    async fn a_page_never_handed_that_is_purged_costs_no_whole_walk() {
        let (mut fake, cursor) = synced_under_both().await;
        fake.trash = Trash::Hidden;
        let new = page_in("ENG", "200", "2026-08-20T09:00:00.000Z");
        fake.pages.lock().unwrap().push(new);
        cut_and_refuse(&mut fake, "200", 500);
        let eng = spaces(&["ENG"]);
        let (_, after) = run_at(&fake, &eng, &cursor, noon()).await;
        // 102 is out of the list, and leaves with the next run.
        let (found, after) = run_at(&fake, &eng, &after, noon() + hours(1)).await;
        assert_eq!(ids(&found.items), ["102"]);
        purge(&fake, "200");
        forget_calls(&fake);
        let (idle, again) = run_at(&fake, &eng, &after, noon() + hours(25)).await;
        assert!(idle.items.is_empty() && idle.whole.is_empty());
        assert_eq!(again, after);
        assert!(reads_by_id(&fake).is_empty(), "{:?}", reads_by_id(&fake));
    }

    // -- a page whose comments can't be read, beside a sweep (#3204) ----------

    /// 102 answers and its comments don't, so it can't be handed, and the sweep
    /// would take it.
    #[tokio::test]
    async fn a_page_whose_comments_fail_after_a_whole_walk_stops_the_sweep_and_not_the_run() {
        for status in [404, 403, 500] {
            let mut fake = Fake::new(a_corpus());
            let all = cfg(json!({}));
            let (_, first) = run(&fake, &all, None).await.unwrap();
            purge(&fake, "101");
            fake.trash = Trash::Hidden;
            fake.lost_by_the_walk = vec!["102"];
            cut_and_refuse(&mut fake, "102", status);
            let due = noon() + hours(24);
            let (walked, after) = run_at(&fake, &all, &first, due).await;
            assert_eq!(ids(&walked.items), ["100", "103", "104"], "{status}");
            assert!(walked.whole.is_empty(), "{:?}", walked.whole);
            assert_eq!(pages_of(&after), ["100", "102", "103", "104"]);

            fake.comments_fail_for.clear();
            let (walked, after) = run_at(&fake, &all, &after, due + hours(24)).await;
            assert!(ids(&walked.items).contains(&"102".to_owned()));
            assert_eq!(walked.whole, [crate::KIND_PAGE]);
            assert_eq!(pages_of(&after), ["100", "102", "103", "104"]);
        }
    }

    #[tokio::test]
    async fn a_401_from_the_comments_after_a_whole_walk_fails_the_run() {
        let mut fake = Fake::new(a_corpus());
        let (_, first) = run(&fake, &cfg(json!({})), None).await.unwrap();
        fake.lost_by_the_walk = vec!["102"];
        cut_and_refuse(&mut fake, "102", 401);
        let mut owed: Value = serde_json::from_str(&first).unwrap();
        owed["unswept"] = json!(true);
        owed.as_object_mut().unwrap().remove("walked_at");
        let error = failure_of_the_comment_walk(&fake, &owed.to_string()).await;
        assert_eq!(error.status(), Some(401));
    }

    #[tokio::test]
    async fn a_401_from_the_comments_of_a_page_that_leaves_fails_the_run() {
        let (mut fake, cursor) = synced_under_both().await;
        for p in fake.pages.lock().unwrap().iter_mut() {
            if p["id"] == json!("102") {
                p["space"]["key"] = json!("ATTIC");
            }
        }
        cut_and_refuse(&mut fake, "102", 401);
        let error = run(&fake, &spaces(&["ENG", "OPS"]), Some(cursor))
            .await
            .expect_err("the run fails");
        assert_eq!(error.status(), Some(401));
    }

    /// It leaves with the comments its record carries.
    #[tokio::test]
    async fn a_page_moved_out_of_the_spaces_whose_comments_are_refused_still_leaves() {
        for status in [404, 403, 500] {
            let (mut fake, cursor) = synced_under_both().await;
            for p in fake.pages.lock().unwrap().iter_mut() {
                if p["id"] == json!("102") {
                    p["space"]["key"] = json!("ATTIC");
                }
            }
            cut_and_refuse(&mut fake, "102", status);
            let both = spaces(&["ENG", "OPS"]);
            let (found, after) = run_at(&fake, &both, &cursor, noon()).await;
            assert_eq!(ids(&found.items), ["102"], "{status}");
            assert!(found.items[0].deleted);
            assert_eq!(pages_of(&after), ["101", "103"]);
        }
    }

    // -- rotating owed pages & re-read (#3260) --------------------------------

    fn bump_edit(fake: &Fake, id: &str, when: &str, version: u64) {
        for p in fake.pages.lock().unwrap().iter_mut() {
            if p["id"] == json!(id) {
                p["version"]["when"] = json!(when);
                p["version"]["number"] = json!(version);
            }
        }
    }

    /// Finding 1 of the third supplement: ten owed pages fail 403, 110 hits a
    /// brief 503 so 110 and 111 become owed behind them, and 111 is trashed.
    /// `asked_to` lets the next run ask 110 and 111 first so the deletion lands.
    #[tokio::test]
    async fn a_trashed_page_owed_behind_ten_refused_pages_leaves_on_the_next_run() {
        let (mut fake, first) = a_wiki(13).await;
        let all = cfg(json!({}));
        let ten = first_of(10);
        *fake.unlisted.lock().unwrap() = first_of(12);
        fake.content_fails_for = ten.iter().map(|id| (*id, 403)).collect();
        fake.content_fails_for.push(("110", 503));
        edit(&fake, "112", "2026-08-02T00:00:00.000Z");

        let (handed, after) = run_at(&fake, &all, &owing(&first, &ten), noon()).await;
        assert_eq!(ids(&handed.items), ["112"]);
        assert_eq!(owed_by(&after), json!(first_of(12)));
        assert_eq!(field(&after, "asked_to"), json!("109"));

        // 110 recovers and 111 is trashed while still unlisted.
        fake.content_fails_for.retain(|(id, _)| *id != "110");
        trash(&fake, "111");
        let (handed, after) = run_at(&fake, &all, &after, noon()).await;
        let found: Vec<(&str, bool)> = handed
            .items
            .iter()
            .map(|i| (i.entity.key.as_str(), i.deleted))
            .collect();
        assert_eq!(found, [("111", true), ("110", false)]);
        assert_eq!(owed_by(&after), json!(ten));
        assert!(field(&after, "asked_to").is_null(), "{after}");
        assert!(!pages_of(&after).contains(&"111".to_owned()));

        let (idle, again) = run_at(&fake, &all, &after, noon()).await;
        assert!(idle.items.is_empty());
        assert_eq!(again, after);
    }

    /// A whole walk that stops at 100 stores `asked_to` 100, so the next run
    /// asks for 101..=111 first before coming back to 100.
    #[tokio::test]
    async fn pages_owed_after_a_whole_walk_are_asked_behind_asked_to() {
        let (mut fake, first) = a_wiki(13).await;
        let all = cfg(json!({}));
        *fake.unlisted.lock().unwrap() = first_of(12);
        fake.content_fails_for = first_of(10).into_iter().map(|id| (id, 403)).collect();
        let (walked, after) = run_at(&fake, &all, &due(&first), noon()).await;
        assert_eq!(ids(&walked.items), ["112"]);
        assert!(walked.whole.is_empty(), "{:?}", walked.whole);
        assert_eq!(owed_by(&after), json!(first_of(12)));
        assert_eq!(field(&after, "asked_to"), json!("100"));

        forget_calls(&fake);
        let (handed, after) = run_at(&fake, &all, &after, noon() + hours(1)).await;
        assert_eq!(ids(&handed.items), ["110", "111"]);
        assert_eq!(reads_by_id(&fake)[0], "content 101");
        assert_eq!(owed_by(&after), json!(first_of(10)));
        assert!(field(&after, "asked_to").is_null(), "{after}");
    }

    /// 25 owed pages answer 403: across three runs that hand an edit each,
    /// `asked_to` rotates through all 25 ten at a time (`109` -> `119` -> `104`).
    #[tokio::test]
    async fn more_owed_pages_than_ten_rotate_across_runs() {
        let (mut fake, first) = a_large_wiki(26).await;
        let all = cfg(json!({}));
        let twenty_five = first_of(25);
        *fake.unlisted.lock().unwrap() = twenty_five.clone();
        fake.content_fails_for = twenty_five.iter().map(|id| (*id, 403)).collect();

        let mut position = owing(&first, &twenty_five);
        let expected_stops = [
            ("2026-08-02T01:00:00.000Z", 2, "109", "content 100"),
            ("2026-08-02T02:00:00.000Z", 3, "119", "content 110"),
            ("2026-08-02T03:00:00.000Z", 4, "104", "content 120"),
        ];
        for (when, version, stop, first_read) in expected_stops {
            bump_edit(&fake, "125", when, version);
            forget_calls(&fake);
            let (handed, next) = run_at(&fake, &all, &position, noon()).await;
            assert_eq!(ids(&handed.items), ["125"]);
            let reads = reads_by_id(&fake);
            assert_eq!(reads.len(), 10, "{reads:?}");
            assert_eq!(reads[0], first_read, "{reads:?}");
            assert_eq!(field(&next, "asked_to"), json!(stop));
            position = next;
        }
    }

    /// A due whole walk starts its unmet owed reads behind `asked_to` rather
    /// than restarting at the front of the line.
    #[tokio::test]
    async fn a_whole_walk_goes_on_from_asked_to() {
        let (mut fake, first) = a_large_wiki(26).await;
        let all = cfg(json!({}));
        let twenty_five = first_of(25);
        *fake.unlisted.lock().unwrap() = twenty_five.clone();
        fake.content_fails_for = twenty_five.iter().map(|id| (*id, 403)).collect();
        let mut position: Value = serde_json::from_str(&due(&owing(&first, &twenty_five))).unwrap();
        position["asked_to"] = json!("119");

        forget_calls(&fake);
        let (walked, after) = run_at(&fake, &all, &position.to_string(), noon()).await;
        assert_eq!(ids(&walked.items), ["125"]);
        assert_eq!(reads_by_id(&fake), ["content 120"]);
        assert_eq!(field(&after, "asked_to"), json!("120"));
    }

    /// Two runs from the exact same position ask for the exact same pages
    /// (required for hold/accept determinism).
    #[tokio::test]
    async fn two_runs_from_one_position_with_asked_to_ask_for_the_same_pages() {
        let (mut fake, first) = a_wiki(13).await;
        let all = cfg(json!({}));
        let twelve = first_of(12);
        *fake.unlisted.lock().unwrap() = twelve.clone();
        fake.content_fails_for = twelve.iter().map(|id| (*id, 403)).collect();
        let mut position: Value = serde_json::from_str(&owing(&first, &twelve)).unwrap();
        position["asked_to"] = json!("105");
        let position = position.to_string();

        let mut runs = Vec::new();
        for _ in 0..2 {
            forget_calls(&fake);
            let (idle, next) = run_at(&fake, &all, &position, noon()).await;
            assert!(idle.items.is_empty());
            assert_eq!(next, position);
            runs.push(reads_by_id(&fake));
        }
        assert_eq!(runs[0], runs[1]);
        assert_eq!(runs[0][0], "content 106");
    }

    /// An `asked_to` or `reread_to` naming an id no longer in the line starts
    /// cleanly at the next id in order.
    #[tokio::test]
    async fn a_place_that_names_no_page_starts_at_the_next_id() {
        let (mut fake, first) = a_wiki(13).await;
        let all = cfg(json!({}));
        let twelve = first_of(12);
        *fake.unlisted.lock().unwrap() = twelve.clone();
        fake.content_fails_for = twelve.iter().map(|id| (*id, 403)).collect();
        let mut position: Value = serde_json::from_str(&owing(&first, &twelve)).unwrap();
        // "1035" sorts between "103" and "104" and names no page.
        position["asked_to"] = json!("1035");
        forget_calls(&fake);
        let (idle, _) = run_at(&fake, &all, &position.to_string(), noon()).await;
        assert!(idle.items.is_empty());
        assert_eq!(reads_by_id(&fake)[0], "content 104");
    }

    /// Pages gone without a record while the walk is not due are owed too, and
    /// a live page behind ten of them is owed and handed on the next run.
    #[tokio::test]
    async fn a_live_page_behind_ten_gone_without_a_record_is_owed_and_arrives() {
        let (mut fake, first) = a_wiki(13).await;
        let all = cfg(json!({}));
        purge_all(&fake, &first_of(10));
        fake.trash = Trash::Hidden;
        *fake.unlisted.lock().unwrap() = vec!["110"];
        edit(&fake, "110", "2026-08-01T14:00:00.000Z");
        edit(&fake, "112", "2026-08-02T00:00:00.000Z");
        let (handed, after) = run_at(&fake, &all, &first, noon()).await;
        assert_eq!(ids(&handed.items), ["112"]);
        assert_eq!(owed_by(&after), json!(first_of(11)));
        assert_eq!(field(&after, "asked_to"), json!("109"));

        let (handed, after) = run_at(&fake, &all, &after, noon()).await;
        assert_eq!(ids(&handed.items), ["110"]);
        assert_eq!(handed.items[0].payload["version"]["number"], 7);
        assert_eq!(owed_by(&after), json!(first_of(10)));
        assert!(field(&after, "asked_to").is_null(), "{after}");
    }

    /// A moved page omitted by the re-read's search by ids is owed, so the
    /// mirror receives its new place once the search returns it.
    #[tokio::test]
    async fn a_moved_page_the_search_by_ids_omits_is_owed_and_arrives() {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        move_to(&fake, "102", 9);
        fake.search_omits = vec!["102"];
        edit(&fake, "103", "2026-08-22T11:00:00.000Z");
        let (handed, after) = run_at(&fake, &all, &first, noon()).await;
        assert_eq!(ids(&handed.items), ["103"]);
        assert_eq!(field(&after, "positions")["102"], json!(9));
        assert_eq!(owed_by(&after), json!(["102"]));

        fake.search_omits.clear();
        let (handed, after) = run_at(&fake, &all, &after, noon()).await;
        assert_eq!(ids(&handed.items), ["102"]);
        assert_eq!(handed.items[0].payload["position"], json!(9));
        assert!(owed_by(&after).is_null(), "{after}");
    }

    /// Finding 2 of the third supplement: a returned page behind unanswered
    /// re-read searches arrives on the next run via `reread_to`.
    #[tokio::test]
    async fn a_page_that_is_back_behind_unanswered_searches_arrives_on_the_next_run() {
        let (mut fake, first) = a_wiki(12).await;
        let all = cfg(json!({}));
        let nine = first_of(9);
        fake.search_breaks_on = nine.iter().map(|id| (*id, 0)).collect();
        let back = page_in("ENG", "200", "2026-08-01T05:00:00.000Z");
        fake.pages.lock().unwrap().push(back);
        edit(&fake, "111", "2026-08-02T00:00:00.000Z");

        let (handed, after) = run_at(&fake, &all, &owing(&first, &nine), noon()).await;
        assert_eq!(ids(&handed.items), ["111"]);
        assert_eq!(field(&after, "reread_to"), json!("108"));
        assert!(!pages_of(&after).contains(&"200".to_owned()));

        let (handed, after) = run_at(&fake, &all, &after, noon()).await;
        assert_eq!(ids(&handed.items), ["200"]);
        assert!(pages_of(&after).contains(&"200".to_owned()));
        assert!(field(&after, "reread_to").is_null(), "{after}");
    }

    /// #3260 point 3: owed pages whose comments fail are bounded to ten per
    /// re-read (for any failure status), and `reread_to` rotates past them so
    /// healthy moved pages behind them arrive on the next run.
    #[tokio::test]
    async fn owed_pages_whose_comments_fail_are_bounded_in_the_reread_and_rotate() {
        let all = cfg(json!({}));
        for status in [403, 500, 0] {
            let (mut fake, first) = a_wiki(14).await;
            let twelve = first_of(12);
            for id in &twelve {
                cut_and_refuse(&mut fake, id, status);
            }
            fake.comments_fail_for = twelve.iter().map(|id| (*id, status)).collect();
            move_to(&fake, "112", 99);
            edit(&fake, "113", "2026-08-02T00:00:00.000Z");

            forget_calls(&fake);
            let (handed, after) = run_at(&fake, &all, &owing(&first, &twelve), noon()).await;
            assert_eq!(ids(&handed.items), ["113"], "{status}");
            assert_eq!(asked_for_comments(&fake), 10, "{status}");
            assert_eq!(field(&after, "reread_to"), json!("109"), "{status}");

            forget_calls(&fake);
            let (handed, after) = run_at(&fake, &all, &after, noon()).await;
            assert_eq!(ids(&handed.items), ["112"], "{status}");
            assert_eq!(asked_for_comments(&fake), 10, "{status}");
            assert_eq!(field(&after, "reread_to"), json!("107"), "{status}");
        }
    }

    /// #3260 point 2: eleven pages already owed (accumulated across ordinary
    /// runs) whose comments fail do not wedge a due whole walk.
    #[tokio::test]
    async fn already_owed_pages_whose_comments_fail_do_not_fail_a_whole_walk() {
        let (mut fake, first) = a_wiki(12).await;
        let all = cfg(json!({}));
        let eleven = first_of(11);
        for id in &eleven {
            cut_and_refuse(&mut fake, id, 500);
        }
        fake.comments_fail_for = eleven.iter().map(|id| (*id, 500)).collect();
        let position = due(&owing(&first, &eleven));
        let (walked, after) = run_at(&fake, &all, &position, noon()).await;
        assert_eq!(ids(&walked.items), ["111"]);
        assert!(walked.whole.is_empty(), "{:?}", walked.whole);
        assert_eq!(owed_by(&after), json!(eleven));
    }

    // -- bisecting broken search pages (#3234) --------------------------------

    /// One page that breaks its body-expanded page-walk search (500, timeout,
    /// or parse/body-cap) is isolated by halving, identified via thin expand,
    /// skipped via the #3204 arm (owed when named), and stops any whole-walk
    /// sweep without failing the sync.
    #[tokio::test]
    async fn a_page_that_breaks_the_page_walk_is_bisected_and_skipped() {
        let all = cfg(json!({}));
        for status in [500, 0, u16::MAX] {
            let mut fake = Fake::new(a_corpus());
            let (_, first) = run(&fake, &all, None).await.unwrap();
            edit(&fake, "102", "2026-08-22T11:00:00.000Z");
            edit(&fake, "103", "2026-08-22T10:45:00.000Z");
            fake.search_breaks_on = vec![("102", status)];

            // Ordinary run: 103 arrives, 102 is skipped and owed.
            let (handed, after) = run_at(&fake, &all, &first, noon()).await;
            assert_eq!(ids(&handed.items), ["103"], "{status}");
            assert_eq!(owed_by(&after), json!(["102"]), "{status}");
            assert_eq!(watermark(&after), "2026-08-22T11:00:00Z", "{status}");

            // Whole walk: all other 4 pages arrive, 102 is skipped, no sweep.
            let (walked, after_walk) = run_at(&fake, &all, &due(&first), noon()).await;
            assert_eq!(ids(&walked.items), BUT_102, "{status}");
            assert!(walked.whole.is_empty(), "{status}: {:?}", walked.whole);
            assert_eq!(pages_of(&after_walk), EVERY, "{status}");
            assert_eq!(owed_by(&after_walk), json!(["102"]), "{status}");
        }
    }

    /// When a single page breaks ONLY deep comment expansion in the page walk,
    /// halving and thinning to `PAGE_NO_COMMENTS_EXPAND` recovers the page
    /// whole (with comments fetched via `comments()`), so the whole walk sweeps.
    #[tokio::test]
    async fn a_page_whose_comments_expand_breaks_the_page_walk_is_recovered_thinner() {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let note = plain_comment("900", "2026-08-22T09:00:00.000Z", 1, "mara", "Recovered.");
        fake.detached_comments
            .lock()
            .unwrap()
            .insert("102".to_owned(), vec![note]);
        fake.search_breaks_comments_expand_on = vec![("102", 500)];

        let (handed, whole, after) = run_whole(&fake, &all, None).await;
        assert_eq!(ids(&handed), EVERY);
        assert_eq!(whole, [crate::KIND_PAGE]);
        let item_102 = handed.iter().find(|i| i.entity.key == "102").unwrap();
        assert!(comments_in(item_102).contains("Recovered."));
        assert!(owed_by(&after).is_null(), "{after}");
    }

    /// When a broken page fails even the thinnest expand in the page walk, it
    /// is still skipped without failing the run, marks the whole walk unswept,
    /// and fails the run once more than ten records break.
    #[tokio::test]
    async fn a_page_that_breaks_even_thin_page_walk_is_skipped_without_sweeping() {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        fake.search_always_breaks_on = vec![("102", 500)];
        fake.content_fails_for = vec![("102", 500)];

        let (walked, after) = run_at(&fake, &all, &due(&first), noon()).await;
        assert_eq!(ids(&walked.items), BUT_102);
        assert!(walked.whole.is_empty(), "{:?}", walked.whole);
        assert_eq!(pages_of(&after), EVERY);

        // Eleven pages breaking the search fail the run.
        let (mut big, _) = a_wiki(12).await;
        big.search_always_breaks_on = first_of(11).into_iter().map(|id| (id, 500)).collect();
        let error = run(&big, &all, None).await.expect_err("11 broken fail");
        assert_eq!(error.status(), Some(500));
    }

    /// A 401 on a search page is NEVER bisected or swallowed.
    #[tokio::test]
    async fn a_401_during_page_walk_bisection_fails_immediately() {
        let mut fake = Fake::new(a_corpus());
        fake.search_breaks_on = vec![("102", 401)];
        let error = run(&fake, &cfg(json!({})), None)
            .await
            .expect_err("401 must fail");
        assert_eq!(error.status(), Some(401));
    }

    /// If the newest page breaks the ceiling probe (500, timeout, or
    /// parse/body-cap), `run_start` steps to the next newest page rather than
    /// failing every sync; 401 still fails immediately.
    #[tokio::test]
    async fn a_broken_newest_page_does_not_fail_the_ceiling_probe() {
        let all = cfg(json!({}));
        for status in [500, 0, u16::MAX] {
            let mut fake = Fake::new(a_corpus());
            fake.search_always_breaks_on = vec![("104", status)];
            let (handed, whole, after) = run_whole(&fake, &all, None).await;
            assert_eq!(ids(&handed), ["100", "101", "102", "103"], "{status}");
            assert!(whole.is_empty(), "{status}: {whole:?}");
            assert_eq!(watermark(&after), "2026-08-21T00:00:00Z", "{status}");
        }

        let mut fake = Fake::new(a_corpus());
        fake.search_always_breaks_on = vec![("104", 401)];
        let error = run(&fake, &all, None).await.expect_err("401 fails probe");
        assert_eq!(error.status(), Some(401));
    }

    /// One page breaking the positions sweep is bisected: thinning to empty
    /// expand keeps its previously recorded place, and if even empty expand
    /// breaks it is skipped safely (with `missing` keeping it live).
    #[tokio::test]
    async fn a_broken_record_in_the_positions_sweep_is_bisected_and_handled() {
        let all = cfg(json!({}));
        // Thinned recovery: `extensions.position` breaks, bare `""` succeeds.
        let mut fake = Fake::new(a_corpus());
        move_to(&fake, "102", 4);
        let (_, first) = run(&fake, &all, None).await.unwrap();
        fake.search_breaks_expand_on = vec![("102", POSITIONS_EXPAND, 500)];
        forget_calls(&fake);
        let (idle, again) = run_at(&fake, &all, &first, noon()).await;
        assert!(idle.items.is_empty(), "{:?}", ids(&idle.items));
        assert_eq!(again, first);
        assert!(
            reads_by_id(&fake).is_empty(),
            "thinned sweep kept 102 listed"
        );

        // Even bare `""` breaks: sweep skips 102, `missing` checks 102 by id and
        // hands 103's edit while keeping 102 named.
        let mut fake = Fake::new(a_corpus());
        let (_, first) = run(&fake, &all, None).await.unwrap();
        fake.search_breaks_expand_on = vec![("102", POSITIONS_EXPAND, 500), ("102", "", 500)];
        edit(&fake, "103", "2026-08-22T11:00:00.000Z");
        let (handed, after) = run_at(&fake, &all, &first, noon()).await;
        assert_eq!(ids(&handed.items), ["103"]);
        assert_eq!(pages_of(&after), EVERY);

        // 401 in positions sweep fails immediately.
        let mut fake = Fake::new(a_corpus());
        let (_, first) = run(&fake, &all, None).await.unwrap();
        fake.search_breaks_expand_on = vec![("102", POSITIONS_EXPAND, 401)];
        let error = run(&fake, &all, Some(first))
            .await
            .expect_err("401 fails positions sweep");
        assert_eq!(error.status(), Some(401));
    }

    /// One comment breaking the comment walk is bisected: thinning to
    /// `"container"` still delivers the commented page, and an unreadable
    /// comment slot is skipped while healthy comments still arrive.
    #[tokio::test]
    async fn a_broken_record_in_the_comment_walk_is_bisected_and_handled() {
        let all = cfg(json!({}));
        // Thinned recovery: `version,container` breaks on comment 900, `"container"` succeeds.
        let mut fake = Fake::new(a_corpus());
        let (_, first) = run(&fake, &all, None).await.unwrap();
        let c1 = plain_comment("900", "2026-08-22T10:45:00.000Z", 1, "mara", "Thin.");
        let c2 = plain_comment("901", "2026-08-22T10:46:00.000Z", 1, "mara", "Healthy.");
        a_comment_lands_on(&fake, "100", c1);
        a_comment_lands_on(&fake, "101", c2);
        fake.search_breaks_expand_on = vec![("900", COMMENT_EXPAND, 500)];
        let (handed, _) = run_at(&fake, &all, &first, noon()).await;
        assert_eq!(sorted(ids(&handed.items)), ["100", "101"]);

        // Even `"container"` breaks: comment 900 is skipped, comment 901 still arrives.
        let mut fake = Fake::new(a_corpus());
        let (_, first) = run(&fake, &all, None).await.unwrap();
        let c1 = plain_comment("900", "2026-08-22T10:45:00.000Z", 1, "mara", "Broken.");
        let c2 = plain_comment("901", "2026-08-22T10:46:00.000Z", 1, "mara", "Healthy.");
        a_comment_lands_on(&fake, "100", c1);
        a_comment_lands_on(&fake, "101", c2);
        fake.search_always_breaks_on = vec![("900", 500)];
        let (handed, _) = run_at(&fake, &all, &first, noon()).await;
        assert_eq!(ids(&handed.items), ["101"]);

        // 401 in comment walk fails immediately.
        fake.search_always_breaks_on = vec![("900", 401)];
        let error = run(&fake, &all, Some(first))
            .await
            .expect_err("401 fails comment walk");
        assert_eq!(error.status(), Some(401));
    }

    // -- persistently refused or thread-failing pages (#3252) -----------------

    /// An unlisted page answering 403 holds the sweep on the first days so a
    /// brief permission glitch never retires it, then retires after
    /// `REFUSED_FOR_GOOD_DAYS` so deleted rows behind it leave and daily whole
    /// walks stop. If access returns later, the listing brings it back whole.
    #[tokio::test]
    async fn a_page_refused_for_good_retires_after_seven_days_and_unblocks_the_sweep() {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        purge(&fake, "101");
        fake.trash = Trash::Hidden;
        *fake.unlisted.lock().unwrap() = vec!["102"];
        fake.content_fails_for = vec![("102", 403)];

        // Day 1: stops sweep, keeps 102 named, stamps failing_since.
        let day1 = noon() + hours(24);
        let (walked, after_d1) = run_at(&fake, &all, &first, day1).await;
        assert_eq!(ids(&walked.items), ["100", "103", "104"]);
        assert!(walked.whole.is_empty(), "{:?}", walked.whole);
        assert_eq!(pages_of(&after_d1), ["100", "102", "103", "104"]);
        assert_eq!(field(&after_d1, "unswept"), json!(true));
        assert!(field(&after_d1, "failing_since")["102"].is_string());

        // Day 6: still within the grace window, still holds the sweep.
        let day6 = day1 + hours(5 * 24);
        let (walked, after_d6) = run_at(&fake, &all, &after_d1, day6).await;
        assert!(walked.whole.is_empty(), "{:?}", walked.whole);
        assert_eq!(pages_of(&after_d6), ["100", "102", "103", "104"]);
        assert_eq!(field(&after_d6, "unswept"), json!(true));

        // Day 8 (>= 7 days since Day 1): 102 retires, sweep finishes for 101 & 102.
        let day8 = day1 + hours(REFUSED_FOR_GOOD_DAYS * 24);
        let (walked, after_d8) = run_at(&fake, &all, &after_d6, day8).await;
        assert_eq!(ids(&walked.items), ["100", "103", "104"]);
        assert_eq!(walked.whole, [crate::KIND_PAGE]);
        assert_eq!(pages_of(&after_d8), ["100", "103", "104"]);
        assert!(field(&after_d8, "unswept").is_null(), "{after_d8}");
        assert!(owed_by(&after_d8).is_null(), "{after_d8}");
        assert!(field(&after_d8, "failing_since").is_null(), "{after_d8}");

        // Day 9: no more daily whole walk; ordinary incremental run is idle.
        forget_calls(&fake);
        let (idle, again) = run_at(&fake, &all, &after_d8, day8 + hours(24)).await;
        assert!(idle.items.is_empty() && idle.whole.is_empty());
        assert_eq!(again, after_d8);

        // If access to 102 is ever restored, the listing finds it back whole.
        fake.content_fails_for.clear();
        fake.unlisted.lock().unwrap().clear();
        let (handed, restored) = run_at(&fake, &all, &after_d8, day8 + hours(25)).await;
        assert_eq!(ids(&handed.items), ["102"]);
        assert_eq!(pages_of(&restored), ["100", "102", "103", "104"]);
    }

    /// A live listed page whose comments fail for good holds the sweep at
    /// first, then after `REFUSED_FOR_GOOD_DAYS` is handed without unfetchable
    /// comments on the whole walk so the live page stays in the mirror, deleted
    /// rows leave, and daily whole walks stop.
    #[tokio::test]
    async fn a_page_whose_comments_fail_for_good_hands_without_comments_after_seven_days() {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        purge(&fake, "101");
        fake.trash = Trash::Hidden;
        cut_and_refuse(&mut fake, "104", 500);

        let day1 = noon() + hours(24);
        let (walked, after_d1) = run_at(&fake, &all, &first, day1).await;
        assert_eq!(ids(&walked.items), ["100", "102", "103"]);
        assert!(walked.whole.is_empty(), "{:?}", walked.whole);
        assert_eq!(field(&after_d1, "unswept"), json!(true));
        assert!(field(&after_d1, "failing_since")["104"].is_string());

        // Still held before 7 days.
        let day6 = day1 + hours(5 * 24);
        let (walked, after_d6) = run_at(&fake, &all, &after_d1, day6).await;
        assert!(walked.whole.is_empty(), "{:?}", walked.whole);

        // After 7 days: 104 is handed live (without unfetchable comments),
        // the whole walk sweeps 101, and daily whole walks stop.
        let day8 = day1 + hours(REFUSED_FOR_GOOD_DAYS * 24);
        let (walked, after_d8) = run_at(&fake, &all, &after_d6, day8).await;
        assert_eq!(ids(&walked.items), ["100", "102", "103", "104"]);
        assert_eq!(walked.whole, [crate::KIND_PAGE]);
        assert_eq!(pages_of(&after_d8), ["100", "102", "103", "104"]);
        assert!(field(&after_d8, "unswept").is_null(), "{after_d8}");
        assert!(owed_by(&after_d8).is_null(), "{after_d8}");
        assert!(field(&after_d8, "failing_since").is_null(), "{after_d8}");

        // Next day: ordinary idle run, no whole walk.
        let (idle, again) = run_at(&fake, &all, &after_d8, day8 + hours(24)).await;
        assert!(idle.items.is_empty() && idle.whole.is_empty());
        assert_eq!(again, after_d8);
    }

    /// A page skipped from an unreadable cursor (`v: 4`) whose comments fail
    /// for good stops costing a whole walk every day after `REFUSED_FOR_GOOD_DAYS`.
    #[tokio::test]
    async fn a_nameless_page_whose_comments_fail_for_good_from_an_unreadable_cursor_stops_daily_walks()
     {
        let mut fake = Fake::new(a_corpus());
        let all = cfg(json!({}));
        let (_, first) = run(&fake, &all, None).await.unwrap();
        cut_and_refuse(&mut fake, "102", 500);
        let mut unreadable: Value = serde_json::from_str(&first).unwrap();
        unreadable["v"] = json!(4);

        // Day 0: unreadable cursor -> 102 skipped (nameless), unswept = true.
        let (handed, after_d0) = run_at(&fake, &all, &unreadable.to_string(), noon()).await;
        assert_eq!(ids(&handed.items), BUT_102);
        assert!(handed.whole.is_empty(), "{:?}", handed.whole);
        assert_eq!(pages_of(&after_d0), BUT_102);
        assert_eq!(field(&after_d0, "unswept"), json!(true));
        assert!(field(&after_d0, "failing_since")["102"].is_string());

        // Day 1: still within grace window.
        let day1 = noon() + hours(24);
        let (walked, after_d1) = run_at(&fake, &all, &after_d0, day1).await;
        assert!(walked.whole.is_empty(), "{:?}", walked.whole);
        assert_eq!(field(&after_d1, "unswept"), json!(true));

        // Day 7: 102 is handed live without unfetchable comments, named in
        // `pages`, sweep finishes, and daily whole walks stop.
        let day7 = noon() + hours(REFUSED_FOR_GOOD_DAYS * 24);
        let (walked, after_d7) = run_at(&fake, &all, &after_d1, day7).await;
        assert_eq!(ids(&walked.items), EVERY);
        assert_eq!(walked.whole, [crate::KIND_PAGE]);
        assert_eq!(pages_of(&after_d7), EVERY);
        assert!(field(&after_d7, "unswept").is_null(), "{after_d7}");
        assert!(field(&after_d7, "failing_since").is_null(), "{after_d7}");

        let (idle, again) = run_at(&fake, &all, &after_d7, day7 + hours(24)).await;
        assert!(idle.items.is_empty() && idle.whole.is_empty());
        assert_eq!(again, after_d7);
    }

    // -- index-lacked seen cap (#3246) ----------------------------------------

    /// #3246: 500 recently edited pages the search index lacks are read by id
    /// and never move the watermark. Kept in `seen_lacked` under their own cap,
    /// they never evict the page standing at the watermark from `seen`, so the
    /// next run settles cleanly with zero items handed.
    #[tokio::test]
    async fn five_hundred_recently_edited_unlisted_pages_do_not_evict_the_watermark_page() {
        let (fake, first) = a_large_wiki(505).await;
        let all = cfg(json!({}));
        let unlisted = first_of(500);
        *fake.unlisted.lock().unwrap() = unlisted.clone();
        for id in &unlisted {
            edit(&fake, id, "2026-08-01T08:30:00.000Z");
        }

        // Run 1: all 500 unlisted edits arrive; the watermark page ("604") is
        // skipped and stays in `seen`.
        let (handed, after) = run_at(&fake, &all, &first, noon() + hours(1)).await;
        assert_eq!(handed.items.len(), 500);
        assert!(!ids(&handed.items).contains(&"604".to_owned()));
        assert_eq!(watermark(&after), "2026-08-01T08:24:00Z");
        assert_eq!(field(&after, "seen_lacked").as_array().unwrap().len(), 500);

        // Run 2: settles cleanly — neither the watermark page nor any of the
        // 500 unlisted pages is re-handed.
        let (idle, again) = run_at(&fake, &all, &after, noon() + hours(2)).await;
        assert!(idle.items.is_empty(), "{:?}", ids(&idle.items));
        assert_eq!(again, after);

        // A further edit on one unlisted page still arrives by itself, and the
        // following run settles again.
        for p in fake.pages.lock().unwrap().iter_mut() {
            if p["id"] == json!("100") {
                p["version"]["when"] = json!("2026-08-01T08:35:00.000Z");
                p["version"]["number"] = json!(8);
            }
        }
        let (handed, after) = run_at(&fake, &all, &after, noon() + hours(3)).await;
        assert_eq!(ids(&handed.items), ["100"]);
        assert_eq!(handed.items[0].payload["version"]["number"], 8);
        let (idle, again) = run_at(&fake, &all, &after, noon() + hours(4)).await;
        assert!(idle.items.is_empty(), "{:?}", ids(&idle.items));
        assert_eq!(again, after);
    }

    // -- backfill / >500 lacking staleness (#3196) ----------------------------

    /// #3196: an edit or comment made before a backfill on a page the search
    /// index lacked arrives instead of being passed over by the backfill's
    /// newer watermark — whether the page stays unlisted or recovers in the
    /// index, and whether the comment is indexed or only on the page record.
    #[tokio::test]
    async fn a_change_made_before_a_backfill_on_a_page_the_index_lacked_arrives() {
        let all = cfg(json!({}));

        // (1) Edit on an unlisted page before backfill; page stays unlisted.
        let fake = Fake::new(a_corpus());
        let (_, first) = run(&fake, &all, None).await.unwrap();
        *fake.unlisted.lock().unwrap() = vec!["101"];
        edit(&fake, "101", "2026-08-22T10:45:00.000Z");
        edit(&fake, "104", "2026-08-22T11:30:00.000Z");
        let (handed, after_backfill) = backfill(&fake, &all, &first).await;
        assert_eq!(handed, ["100", "102", "103", "104"]);
        assert_eq!(watermark(&after_backfill), "2026-08-22T11:30:00Z");
        assert!(field(&after_backfill, "lacked_since").is_string());

        let (handed, after) = run_at(&fake, &all, &after_backfill, noon()).await;
        assert_eq!(ids(&handed.items), ["101"]);
        assert_eq!(handed.items[0].payload["version"]["number"], 7);
        assert!(field(&after, "lacked_since").is_null(), "{after}");
        let (idle, again) = run_at(&fake, &all, &after, noon()).await;
        assert!(idle.items.is_empty(), "{:?}", ids(&idle.items));
        assert_eq!(again, after);

        // (2) Edit on an unlisted page before backfill; index recovers before
        // the next run.
        let fake = Fake::new(a_corpus());
        let (_, first) = run(&fake, &all, None).await.unwrap();
        *fake.unlisted.lock().unwrap() = vec!["101"];
        edit(&fake, "101", "2026-08-22T10:45:00.000Z");
        edit(&fake, "104", "2026-08-22T11:30:00.000Z");
        let (_, after_backfill) = backfill(&fake, &all, &first).await;
        fake.unlisted.lock().unwrap().clear();
        let (handed, after) = run_at(&fake, &all, &after_backfill, noon()).await;
        assert_eq!(ids(&handed.items), ["101"]);
        assert_eq!(handed.items[0].payload["version"]["number"], 7);
        assert!(field(&after, "lacked_since").is_null(), "{after}");
        let (idle, again) = run_at(&fake, &all, &after, noon()).await;
        assert!(idle.items.is_empty(), "{:?}", ids(&idle.items));
        assert_eq!(again, after);

        // (3) Comment on an unlisted page before backfill (indexed comment).
        let fake = Fake::new(a_corpus());
        let (_, first) = run(&fake, &all, None).await.unwrap();
        *fake.unlisted.lock().unwrap() = vec!["101"];
        let note = plain_comment(
            "900",
            "2026-08-22T10:45:00.000Z",
            1,
            "mara",
            "Before backfill.",
        );
        a_comment_lands_on(&fake, "101", note);
        edit(&fake, "104", "2026-08-22T11:30:00.000Z");
        let (handed, after_backfill) = backfill(&fake, &all, &first).await;
        assert_eq!(sorted(handed), EVERY);
        assert!(field(&after_backfill, "lacked_since").is_null());
        let (idle, again) = run_at(&fake, &all, &after_backfill, noon()).await;
        assert!(idle.items.is_empty(), "{:?}", ids(&idle.items));
        assert_eq!(again, after_backfill);

        // (4) Comment on an unlisted page before backfill that the comment
        // search index also lacked (present only on the page's content read).
        let fake = Fake::new(a_corpus());
        let (_, first) = run(&fake, &all, None).await.unwrap();
        *fake.unlisted.lock().unwrap() = vec!["101"];
        let note = plain_comment(
            "901",
            "2026-08-22T10:45:00.000Z",
            1,
            "mara",
            "Unindexed comment.",
        );
        a_comment_lands_on(&fake, "101", note);
        fake.comment_hits.lock().unwrap().clear();
        edit(&fake, "104", "2026-08-22T11:30:00.000Z");
        let (handed, after_backfill) = backfill(&fake, &all, &first).await;
        assert_eq!(handed, ["100", "102", "103", "104"]);
        let (handed, after) = run_at(&fake, &all, &after_backfill, noon()).await;
        assert_eq!(ids(&handed.items), ["101"]);
        assert!(comments_in(&handed.items[0]).contains("Unindexed comment."));
        let (idle, again) = run_at(&fake, &all, &after, noon()).await;
        assert!(idle.items.is_empty(), "{:?}", ids(&idle.items));
        assert_eq!(again, after);
    }

    /// #3196 comment: when the search index lacks >500 pages and another page's
    /// edit advances the watermark past an edit on page #501 ("600"), page #501
    /// is still caught — both by rotating `lacked_to` across whole walks when
    /// the outage continues and immediately via `lacked_since` when the index
    /// recovers.
    #[tokio::test]
    async fn more_than_500_unlisted_pages_rotate_and_catch_an_edit_after_watermark_moves() {
        let all = cfg(json!({}));

        // Path 1: index stays >500 lacking; whole walks rotate behind `lacked_to`
        // so page #501 ("600") is read first on the next whole walk.
        let (fake, first) = a_large_wiki(600).await;
        *fake.unlisted.lock().unwrap() = first_of(501);
        edit(&fake, "600", "2026-08-01T10:05:00.000Z");
        edit(&fake, "699", "2026-08-01T10:10:00.000Z");

        let (handed, after_ord) = run_at(&fake, &all, &first, noon() + hours(1)).await;
        assert_eq!(ids(&handed.items), ["699"]);
        assert_eq!(watermark(&after_ord), "2026-08-01T10:10:00Z");
        assert!(field(&after_ord, "lacked_since").is_string());

        // Whole walk 1 (day 1): asks for 100..=599, stores `lacked_to = "599"`.
        forget_calls(&fake);
        let day1 = noon() + hours(24);
        let (walked1, after_day1) = run_at(&fake, &all, &after_ord, day1).await;
        assert!(!ids(&walked1.items).contains(&"600".to_owned()));
        assert_eq!(field(&after_day1, "lacked_to"), json!("599"));
        assert!(field(&after_day1, "lacked_since").is_string());

        // Whole walk 2 (day 2): starts strictly behind "599", so "600" is read
        // first and its edit arrives.
        forget_calls(&fake);
        let day2 = day1 + hours(24);
        let (walked2, after_day2) = run_at(&fake, &all, &after_day1, day2).await;
        let reads = reads_by_id(&fake);
        assert_eq!(reads.first().map(String::as_str), Some("content 600"));
        let item_600 = walked2
            .items
            .iter()
            .find(|i| i.entity.key == "600")
            .expect("page #501 arrived on rotated whole walk");
        assert_eq!(item_600.payload["version"]["number"], 7);
        assert_eq!(field(&after_day2, "lacked_to"), json!("598"));

        // Path 2: index recovers right after ordinary run 1; `lacked_since`
        // catches page #501 immediately on the next ordinary run and settles.
        let (fake, first) = a_large_wiki(600).await;
        *fake.unlisted.lock().unwrap() = first_of(501);
        edit(&fake, "600", "2026-08-01T10:05:00.000Z");
        edit(&fake, "699", "2026-08-01T10:10:00.000Z");
        let (_, after_ord) = run_at(&fake, &all, &first, noon() + hours(1)).await;
        fake.unlisted.lock().unwrap().clear();

        let (handed, after_rec) = run_at(&fake, &all, &after_ord, noon() + hours(2)).await;
        let item_600 = handed
            .items
            .iter()
            .find(|i| i.entity.key == "600")
            .expect("page #501 arrived once index recovered");
        assert_eq!(item_600.payload["version"]["number"], 7);
        assert!(field(&after_rec, "lacked_since").is_null(), "{after_rec}");

        let (idle, again) = run_at(&fake, &all, &after_rec, noon() + hours(3)).await;
        assert!(idle.items.is_empty(), "{:?}", ids(&idle.items));
        assert_eq!(again, after_rec);
    }

    // -- >2,000 future-dated pages (#3238) ------------------------------------

    /// #3238: more than 2,000 pages dated in the future (as after a wrong
    /// server clock) settle cleanly on the second run via `seen_ahead`, while a
    /// real version bump on one of the overflow pages is still handed.
    #[tokio::test]
    async fn more_than_2000_future_dated_pages_settle_and_still_deliver_a_version_bump() {
        let mut corpus = a_corpus();
        let future_start: DateTime<Utc> = "2099-01-01T00:00:00Z".parse().expect("a time");
        for i in 0..2_050_i64 {
            let when = (future_start + chrono::Duration::seconds(i))
                .format("%Y-%m-%dT%H:%M:%S.000Z")
                .to_string();
            corpus.push(page(&(1_000 + i).to_string(), "Future page", &when, 1));
        }
        let fake = Fake::new(corpus);
        let all = cfg(json!({}));

        // Run 1: all 2,055 pages arrive; watermark holds at NEWEST_REAL; the 50
        // oldest future-dated pages spill compactly into `seen_ahead`.
        let (handed, first) = run(&fake, &all, None).await.unwrap();
        assert_eq!(handed.len(), 2_055);
        assert_eq!(watermark(&first), NEWEST_REAL);
        assert_eq!(
            field(&first, "seen_ahead").as_object().unwrap().len(),
            50,
            "{first}"
        );
        assert_eq!(field(&first, "seen_ahead")["1000"], json!(1));

        // Run 2: settles cleanly with 0 items handed.
        let (idle, again) = run_at(&fake, &all, &first, noon() + hours(1)).await;
        assert!(idle.items.is_empty(), "{}", idle.items.len());
        assert_eq!(again, first);

        // Run 3: bumping the version of an overflow future-dated page ("1000")
        // still delivers that single page, and Run 4 settles again.
        edit(&fake, "1000", "2099-01-01T00:00:00.000Z");
        let (handed, after) = run_at(&fake, &all, &first, noon() + hours(2)).await;
        assert_eq!(ids(&handed.items), ["1000"]);
        assert_eq!(handed.items[0].payload["version"]["number"], 7);
        assert_eq!(field(&after, "seen_ahead")["1000"], json!(7));

        let (idle, again) = run_at(&fake, &all, &after, noon() + hours(3)).await;
        assert!(idle.items.is_empty(), "{}", idle.items.len());
        assert_eq!(again, after);
    }
}
