//! The page walk and offset-bisecting search walks (#1976, #3234).
//!
//! The page walk is ordered by `created`, then `id` ([`crate::cql::Order`]), so
//! an edit cannot move a row. A row can still leave: a page deleted, or moved
//! to a space outside the source. When it leaves from a result page already
//! read, every row behind it shifts up by one, and following `_links.next`
//! (an offset, `start=N`) steps over the first unread page. `page` is
//! `full_sync_exhaustive`, so a full sync that returned `Ok` over that hole
//! would license the sweep to tombstone a live page.
//!
//! **Why not a keyset.** Data Center's CQL refuses a range on `id`
//! (`Operator '>' is not supported for field 'id'. Supported operators are :
//! =, !=, IN, NOT IN`, measured on the seeded 9.2 for #1976), and its time
//! literals are minute-resolution, which a keyset on `created` would need a
//! tiebreak for that CQL cannot express.
//!
//! **What this does instead** is the Jira walk's (`knobas-source-jira`'s
//! `walk` module), over Confluence's paging: every request after the first
//! starts one row early, at the last page read, and is accepted only when its
//! first row is a page the walk has already read. Over an order no edit can
//! move, a page the walk has read sorts before every page it has not, so a
//! result that opens on one has nothing unread before it. Otherwise rows have
//! left behind the cursor, and the walk asks again from twice as far back
//! (the start of the listing at worst). Rows met twice are handed out once.
//!
//! **Bisecting a broken search page (#3234).** One record can break an entire
//! search page -- a shape the adapter cannot parse, a body over the
//! transport's 32 MiB cap, a timeout, or a 5xx from Confluence. Rather than
//! failing every sync on the same page forever, both [`ContentWalk`] and
//! [`OffsetBisectWalk`] halve the requested `limit` down to `1`, try thinner
//! expansions on that single record, and yield a skipped-record step when it
//! still fails. Credential rejections (`401`) and client errors (`4xx`) are
//! never swallowed or bisected.
//!
//! Where the listing ends is still the server's word: the walk ends on a
//! result with no `_links.next`, as [`knobas_http::NextLink`] does, and an
//! empty result *with* one is followed. The next offset is the one the server
//! reports (`start` plus its own `limit`, which a request past
//! [`crate::config::MAX_PAGE_SIZE`] is clamped to), not one counted from the
//! rows that arrived.

use std::collections::HashSet;

use knobas_source::SourceError;

use crate::api::{ConfluenceApi, EXPAND, PAGE_NO_COMMENTS_EXPAND, PAGE_THIN_EXPAND};
use crate::config::MAX_PAGE_SIZE;
use crate::model::{ContentPage, RawContent};

/// Whether a failed search request may be caused by a single broken or
/// oversized record in the requested slice (#3234): a parse failure or body
/// over the transport cap (`Protocol` with no HTTP status), a timeout or
/// transport break (`Unreachable`), or a server error (`5xx`).
///
/// Never `401`, `403`, `4xx` (invalid CQL, rate limit, not found), sink
/// errors, or write conflicts.
pub(crate) fn may_break_a_search_page(error: &SourceError) -> bool {
    match error {
        SourceError::Unreachable(_) | SourceError::Protocol { status: None, .. } => true,
        SourceError::Protocol {
            status: Some(status),
            ..
        } => (500..=599).contains(status),
        SourceError::Unauthorized { .. }
        | SourceError::Unconfirmed { .. }
        | SourceError::Sink(_)
        | SourceError::Moved { .. } => false,
    }
}

/// One step produced by [`ContentWalk::next`].
pub(crate) enum WalkStep {
    /// Healthy rows not handed out before.
    Page(ContentPage),
    /// One record that broke even a single-record search and could not be
    /// recovered without comments (#3234). When a thin identity read
    /// (`version,extensions.position`) succeeded, `thin` carries that thin
    /// record so the caller can advance the watermark, record `seen`, and owe
    /// the page where named.
    Skipped {
        thin: Option<Box<RawContent>>,
        error: SourceError,
    },
    End,
    Capped,
}

/// One walk over a content search with deletion-safe anchoring (#1976) and
/// search-page bisection (#3234).
pub(crate) struct ContentWalk<'a> {
    api: &'a (dyn ConfluenceApi + 'a),
    cql: &'a str,
    expand: &'a str,
    page_size: u32,
    /// The most requests the walk sends ([`WalkStep::Capped`] past it).
    cap: u32,
    /// Requests sent, asks from further back and bisection probes included.
    requests: u32,
    /// Where the next unread page sits in the listing, as of the last result.
    at: u32,
    /// Current target page size: halves when a search page fails and doubles
    /// back toward `page_size` on healthy results.
    window: u32,
    /// When `true`, the next request starts directly at `self.at` without an
    /// anchor row behind it: either because the row at `self.at - 1` was just
    /// confirmed anchored right before a failing slot at `self.at`, or because
    /// the row at `self.at - 1` was itself broken and skipped.
    skip_anchor: bool,
    /// Every page handed out (or identified and skipped), by content id.
    read: HashSet<String>,
    ended: bool,
}

impl<'a> ContentWalk<'a> {
    pub(crate) fn new(
        api: &'a (dyn ConfluenceApi + 'a),
        cql: &'a str,
        expand: &'a str,
        page_size: u32,
        cap: u32,
    ) -> Self {
        Self {
            api,
            cql,
            expand,
            page_size,
            cap,
            requests: 0,
            at: 0,
            window: page_size.max(1),
            skip_anchor: false,
            read: HashSet::new(),
            ended: false,
        }
    }

    fn is_anchored(&self, start: u32, page: &ContentPage) -> bool {
        start == 0
            || self.skip_anchor
            || page
                .results
                .first()
                .is_some_and(|first| self.read.contains(&first.content.id))
    }

    fn advance_offset(&mut self, start: u32, page: &ContentPage, min_step: u32) {
        let arrived = u32::try_from(page.results.len()).unwrap_or(u32::MAX);
        match page.links.next {
            Some(_) => {
                let at = page.start.unwrap_or(start);
                let step = page.limit.unwrap_or(arrived).max(min_step);
                self.at = at.saturating_add(step);
            }
            None => self.ended = true,
        }
    }

    /// The next result of pages not handed out before, a skipped broken record,
    /// the end, or the cap.
    ///
    /// # Errors
    ///
    /// Any search error that cannot be about a single record (such as `401`,
    /// `403`, or `400`).
    pub(crate) async fn next(&mut self) -> Result<WalkStep, SourceError> {
        // How far behind `at` the request starts: the one row that anchors
        // it, or nothing on the first request or right after a confirmed anchor
        // / skipped slot.
        let mut back = u32::from(self.at > 0 && !self.skip_anchor);
        let mut span = self.window.saturating_add(back).min(MAX_PAGE_SIZE).max(1);
        let mut bisected = false;
        while !self.ended {
            if self.requests >= self.cap {
                return Ok(WalkStep::Capped);
            }
            self.requests += 1;
            let start = self.at - back;
            match self.api.search(self.cql, start, span, self.expand).await {
                Ok(mut page) => {
                    if !self.is_anchored(start, &page) {
                        back = back.saturating_mul(2).min(self.at);
                        span = self.window.saturating_add(back).min(MAX_PAGE_SIZE).max(1);
                        bisected = false;
                        continue;
                    }
                    self.advance_offset(start, &page, 0);
                    page.results
                        .retain(|row| self.read.insert(row.content.id.clone()));
                    if !page.results.is_empty() {
                        self.skip_anchor = false;
                        self.window = if bisected {
                            span.saturating_sub(back).clamp(1, self.page_size.max(1))
                        } else {
                            self.window
                                .saturating_mul(2)
                                .min(self.page_size.max(1))
                                .max(1)
                        };
                        return Ok(WalkStep::Page(page));
                    }
                    if self.ended {
                        break;
                    }
                    // When bisection narrowed an anchored slice down to already-read
                    // anchor rows up to `self.at`, the failing slot begins right at
                    // `self.at`: probe `self.at` directly with `limit = 1`.
                    if bisected {
                        self.skip_anchor = true;
                        self.window = 1;
                        back = 0;
                        span = 1;
                        bisected = false;
                        continue;
                    }
                    // Only rows met again, or an empty result the server says is not
                    // the last: anchor on the new position and ask on.
                    self.skip_anchor = false;
                    back = u32::from(self.at > 0);
                    span = self.window.saturating_add(back).min(MAX_PAGE_SIZE).max(1);
                }
                Err(error) if !may_break_a_search_page(&error) => return Err(error),
                Err(error) => {
                    if span > 1 {
                        span = (span / 2).max(1);
                        bisected = true;
                        continue;
                    }
                    // `span == 1`: we isolated a single failing slot at `start`.
                    // First try thinning out expanded comments so `complete()` can
                    // fetch the thread separately and still deliver the page whole.
                    if self.expand == EXPAND {
                        if self.requests >= self.cap {
                            return Ok(WalkStep::Capped);
                        }
                        self.requests += 1;
                        match self
                            .api
                            .search(self.cql, start, 1, PAGE_NO_COMMENTS_EXPAND)
                            .await
                        {
                            Ok(mut page) => {
                                if !self.is_anchored(start, &page) {
                                    back = back.saturating_mul(2).min(self.at);
                                    span =
                                        self.window.saturating_add(back).min(MAX_PAGE_SIZE).max(1);
                                    bisected = false;
                                    continue;
                                }
                                self.advance_offset(start, &page, 1);
                                page.results
                                    .retain(|row| self.read.insert(row.content.id.clone()));
                                if !page.results.is_empty() {
                                    self.skip_anchor = false;
                                    self.window = 1;
                                    return Ok(WalkStep::Page(page));
                                }
                                if self.ended {
                                    break;
                                }
                                self.skip_anchor = true;
                                self.window = 1;
                                back = 0;
                                span = 1;
                                bisected = false;
                                continue;
                            }
                            Err(thin_err) if !may_break_a_search_page(&thin_err) => {
                                return Err(thin_err);
                            }
                            Err(_) => {}
                        }
                    }
                    // Next try a minimal identity read (no body, no comments) so we
                    // still learn the page's id, version, and position before skipping.
                    if self.requests >= self.cap {
                        return Ok(WalkStep::Capped);
                    }
                    self.requests += 1;
                    match self.api.search(self.cql, start, 1, PAGE_THIN_EXPAND).await {
                        Ok(page) => {
                            if !self.is_anchored(start, &page) {
                                back = back.saturating_mul(2).min(self.at);
                                span = self.window.saturating_add(back).min(MAX_PAGE_SIZE).max(1);
                                bisected = false;
                                continue;
                            }
                            self.advance_offset(start, &page, 1);
                            let Some(row) = page.results.into_iter().next() else {
                                if self.ended {
                                    break;
                                }
                                self.skip_anchor = true;
                                self.window = 1;
                                back = 0;
                                span = 1;
                                bisected = false;
                                continue;
                            };
                            if !self.read.insert(row.content.id.clone()) {
                                // Already-read anchor row broke on full expand: step
                                // directly onto `self.at` without counting a skip.
                                if self.ended {
                                    break;
                                }
                                self.skip_anchor = true;
                                self.window = 1;
                                back = 0;
                                span = 1;
                                bisected = false;
                                continue;
                            }
                            self.skip_anchor = true;
                            self.window = 1;
                            return Ok(WalkStep::Skipped {
                                thin: Some(Box::new(row)),
                                error,
                            });
                        }
                        Err(thin_err) if !may_break_a_search_page(&thin_err) => {
                            return Err(thin_err);
                        }
                        Err(_) => {
                            // Even the thinnest read failed at `start`: step past
                            // this one slot and let the caller count the skip.
                            self.at = start.saturating_add(1);
                            self.skip_anchor = true;
                            self.window = 1;
                            return Ok(WalkStep::Skipped { thin: None, error });
                        }
                    }
                }
            }
        }
        Ok(WalkStep::End)
    }
}

/// One step produced by [`OffsetBisectWalk::next`].
pub(crate) enum BisectStep {
    Page(ContentPage),
    /// A single record that broke the requested expand, recovered with
    /// `thin_expand` (#3234).
    Thinned {
        page: ContentPage,
        error: SourceError,
    },
    /// A single record that broke even `thin_expand` and was skipped (#3234).
    Skipped(SourceError),
    End,
    Capped,
}

/// Offset-paged search walk that halves its page size down to `1` on a
/// record-level search failure, tries an optional thinner expand, and skips
/// unreadable slots (#3234). Used by the positions sweep and the comment walk.
pub(crate) struct OffsetBisectWalk<'a> {
    api: &'a (dyn ConfluenceApi + 'a),
    cql: &'a str,
    expand: &'a str,
    thin_expand: Option<&'a str>,
    page_size: u32,
    cap: u32,
    requests: u32,
    at: u32,
    window: u32,
    ended: bool,
}

impl<'a> OffsetBisectWalk<'a> {
    pub(crate) fn new(
        api: &'a (dyn ConfluenceApi + 'a),
        cql: &'a str,
        expand: &'a str,
        thin_expand: Option<&'a str>,
        page_size: u32,
        cap: u32,
    ) -> Self {
        Self {
            api,
            cql,
            expand,
            thin_expand,
            page_size,
            cap,
            requests: 0,
            at: 0,
            window: page_size.max(1),
            ended: false,
        }
    }

    fn advance_offset(&mut self, page: &ContentPage, min_step: u32) {
        let arrived = u32::try_from(page.results.len()).unwrap_or(u32::MAX);
        match page.links.next {
            Some(_) => {
                let at = page.start.unwrap_or(self.at);
                let step = page.limit.unwrap_or(arrived).max(min_step);
                self.at = at.saturating_add(step);
            }
            None => self.ended = true,
        }
    }

    /// The next result page, thinned single record, skipped slot, end, or cap.
    ///
    /// # Errors
    ///
    /// Any search error that cannot be about a single record (`401`, `403`,
    /// `4xx`).
    pub(crate) async fn next(&mut self) -> Result<BisectStep, SourceError> {
        while !self.ended {
            if self.requests >= self.cap {
                return Ok(BisectStep::Capped);
            }
            self.requests += 1;
            match self
                .api
                .search(self.cql, self.at, self.window, self.expand)
                .await
            {
                Ok(page) => {
                    self.advance_offset(&page, 0);
                    self.window = self
                        .window
                        .saturating_mul(2)
                        .min(self.page_size.max(1))
                        .max(1);
                    return Ok(BisectStep::Page(page));
                }
                Err(error) if !may_break_a_search_page(&error) => return Err(error),
                Err(error) => {
                    if self.window > 1 {
                        self.window = (self.window / 2).max(1);
                        continue;
                    }
                    if let Some(thin) = self.thin_expand {
                        if self.requests >= self.cap {
                            return Ok(BisectStep::Capped);
                        }
                        self.requests += 1;
                        match self.api.search(self.cql, self.at, 1, thin).await {
                            Ok(page) => {
                                self.advance_offset(&page, 1);
                                return Ok(BisectStep::Thinned { page, error });
                            }
                            Err(thin_err) if !may_break_a_search_page(&thin_err) => {
                                return Err(thin_err);
                            }
                            Err(_) => {}
                        }
                    }
                    self.at = self.at.saturating_add(1);
                    return Ok(BisectStep::Skipped(error));
                }
            }
        }
        Ok(BisectStep::End)
    }
}
