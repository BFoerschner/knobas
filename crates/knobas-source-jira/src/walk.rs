//! The issue walk: `startAt` paging that an issue leaving the listing cannot
//! make step over another (#1979), and that one broken or oversized ticket
//! cannot wedge (#3229).
//!
//! The walk is ordered by `created`, then `id` (ruling A1, #1720), so an edit
//! cannot move a row. A row can still leave: an issue deleted, moved to a
//! project outside the scope, or edited out of a `jql_filter`. When it leaves
//! from a page already read, every row behind it shifts up by one, and plain
//! offset paging steps over the first unread issue. `ticket` is
//! `full_sync_exhaustive`, so a full sync that returned `Ok` over that hole
//! would license the sweep to tombstone a live ticket.
//!
//! **Why not a keyset.** JQL's `id > N` reads like one and is not, measured
//! on the seeded Jira 10.3 for #1979: `id` is an alias of `issuekey`, so the
//! range means "later in the same project as issue N" (`id > <OPS-77>` answers
//! none of the PAY issues filed after it), and an `N` that no longer exists is
//! refused outright (`A value with ID '0' does not exist for the field 'id'`).
//! A walk keyed on the last issue it read would then fail whenever that issue
//! was deleted, which is the very case it is for.
//!
//! **What this does instead.** Every request after the first starts one row
//! early, at the last issue read, and the page is accepted only when its
//! first row is an issue the walk has already read. Over an order no edit can
//! move, an issue the walk has read sorts before every issue it has not, so a
//! page that opens on one has nothing unread before it. When the first row is
//! one the walk has not read, rows have left behind the cursor; the walk asks
//! again from twice as far back (the start of the listing at worst, where
//! there is nothing before the first row) and goes on from there. Rows it
//! meets twice are handed out once. An answer from further back that holds
//! only rows already read stopped at its limit or the server's clamp, not at
//! the listing's end, so the walk goes on from its last row. So a deletion under the walk costs a
//! request or two and never fails the run, which is the false failure ruling
//! A5's shrinking-`total` check paid (A5 as amended by #1979).
//!
//! An issue that *enters* the scope behind the cursor shifts rows the other
//! way: the walk meets one it has read again and hands it out once. The issue
//! that entered is delivered when it lands on a page, and missed otherwise,
//! which is the class the ceiling clamp already covers: its `updated` is
//! newer than the run's ceiling, so the next incremental run reads it.
//!
//! **One broken or oversized ticket (#3229).** When a search page fails with a
//! parse error, a transport body-cap refusal, a timeout, or a 5xx response, the
//! walk halves its page size down to a single ticket, then retries that ticket
//! without `comment` and `worklog`. If even the thin read fails, the walk skips
//! the ticket (up to [`MAX_SKIPPED_TICKETS`]), yields [`WalkStep::Skipped`] so
//! the caller records it in `left_out` and withholds the sweep, and advances
//! past it. Credential refusals (401, 403) and client errors (400, 404) are
//! never swallowed.

use std::collections::HashSet;

use knobas_source::SourceError;

use crate::api::JiraApi;
use crate::config::MAX_PAGE_SIZE;
use crate::model::{RawIssue, SearchPage};

/// How many unrecoverable tickets one walk may skip before failing the run
/// (#3229). Matches Confluence's `STOP_ASKING_AFTER` (#3204) and Jira's
/// `views::STOP_READING_AFTER` (#3226): if Jira is failing across the board,
/// the run fails rather than skipping the whole corpus.
pub(crate) const MAX_SKIPPED_TICKETS: usize = 10;

/// One unrecoverable ticket skipped by [`IssueWalk`] (#3229).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SkippedTicket {
    /// Issue key if a best-effort `fields=key` lookup answered, otherwise `None`.
    pub key: Option<String>,
    /// Whether the failure was [`SourceError::Unreachable`], so the caller can
    /// confirm Jira is still reachable.
    pub unreachable: bool,
}

/// What one step of [`IssueWalk::next`] yields.
pub(crate) enum WalkStep {
    Page(SearchPage),
    Skipped(SkippedTicket),
    End,
    Capped,
}

/// Whether a `/search` error may be caused by one bad or oversized ticket on
/// the page (#3229): a parse error or body-cap refusal (`Protocol` with no
/// HTTP status), a timeout or transport error (`Unreachable`), or a 5xx server
/// error.
///
/// Credential refusals (401, 403) and client errors (400, 404) are never
/// bisected or skipped.
pub(crate) fn is_page_failure(error: &SourceError) -> bool {
    match error {
        SourceError::Unreachable(_) | SourceError::Protocol { status: None, .. } => true,
        SourceError::Protocol {
            status: Some(status),
            ..
        } => *status >= 500,
        SourceError::Unauthorized { .. }
        | SourceError::Unconfirmed { .. }
        | SourceError::Sink(_)
        | SourceError::Moved { .. } => false,
    }
}

/// One walk over a `/search` listing. See the module docs.
pub(crate) struct IssueWalk<'a> {
    api: &'a (dyn JiraApi + 'a),
    jql: &'a str,
    fields: &'a str,
    thin_fields: &'a str,
    page_size: u32,
    /// The most requests the walk sends ([`WalkStep::Capped`] past it).
    cap: u32,
    /// Requests sent, the asks from further back and bisection retries included.
    requests: u32,
    /// Where the next unread issue sits in the listing, as of the last page.
    at: u32,
    /// Whether `at - 1` is a full-readable issue in `read` that can anchor the
    /// next page. `false` at `at == 0` and immediately after a thin-recovered
    /// or skipped ticket so the next page does not re-query that slot with full
    /// fields.
    can_anchor: bool,
    /// The latest `total` reported by a successful search response, if any.
    known_total: Option<u32>,
    /// How many unrecoverable tickets this walk has skipped so far.
    skipped: usize,
    /// Every issue handed out, by id.
    read: HashSet<String>,
    ended: bool,
}

impl<'a> IssueWalk<'a> {
    pub(crate) fn new(
        api: &'a (dyn JiraApi + 'a),
        jql: &'a str,
        fields: &'a str,
        thin_fields: &'a str,
        page_size: u32,
        cap: u32,
    ) -> Self {
        Self {
            api,
            jql,
            fields,
            thin_fields,
            page_size,
            cap,
            requests: 0,
            at: 0,
            can_anchor: false,
            known_total: None,
            skipped: 0,
            read: HashSet::new(),
            ended: false,
        }
    }

    /// The next page of issues not handed out before, a skipped unrecoverable
    /// ticket, the end, or the cap.
    ///
    /// # Errors
    ///
    /// Non-bisectable errors (401, 403, 400, 404, etc.), or the failure of the
    /// ticket past [`MAX_SKIPPED_TICKETS`].
    pub(crate) async fn next(&mut self) -> Result<WalkStep, SourceError> {
        if self.ended {
            return Ok(WalkStep::End);
        }
        // How far behind `at` the request starts: the one row that anchors it,
        // or nothing on the first page or right after a thin/skipped ticket.
        let mut back = u32::from(self.at > 0 && self.can_anchor);
        let mut limit = self.page_size.saturating_add(back).min(MAX_PAGE_SIZE);
        loop {
            if self.requests >= self.cap {
                return Ok(WalkStep::Capped);
            }
            self.requests += 1;
            let start = self.at - back;
            match self.api.search(self.jql, start, limit, self.fields).await {
                Ok(page) => {
                    if let Some(step) = self.accept_page(page, start, &mut back, &mut limit, false)
                    {
                        return Ok(step);
                    }
                }
                Err(error) if is_page_failure(&error) => {
                    if limit > 1 {
                        limit = (limit / 2).max(1);
                        continue;
                    }
                    // Isolated to a single ticket (`limit == 1`): try reading
                    // it without `comment` and `worklog`.
                    if self.requests >= self.cap {
                        return Ok(WalkStep::Capped);
                    }
                    self.requests += 1;
                    match self.api.search(self.jql, start, 1, self.thin_fields).await {
                        Ok(page) => {
                            if let Some(step) =
                                self.accept_page(page, start, &mut back, &mut limit, true)
                            {
                                return Ok(step);
                            }
                        }
                        Err(thin_err) if !is_page_failure(&thin_err) => return Err(thin_err),
                        Err(thin_err) => {
                            if self.skipped >= MAX_SKIPPED_TICKETS {
                                return Err(thin_err);
                            }
                            let key = if self.requests < self.cap {
                                self.requests += 1;
                                match self.api.search_keys(self.jql, start, 1).await {
                                    Ok(keys_page) => {
                                        self.known_total = Some(keys_page.total);
                                        if keys_page.issues.is_empty() {
                                            self.ended = true;
                                            return Ok(WalkStep::End);
                                        }
                                        keys_page.issues.into_iter().next().map(|k| k.key)
                                    }
                                    Err(key_err) if !is_page_failure(&key_err) => {
                                        return Err(key_err);
                                    }
                                    Err(_) => None,
                                }
                            } else {
                                None
                            };
                            self.skipped += 1;
                            let unreachable = matches!(thin_err, SourceError::Unreachable(_));
                            tracing::warn!(
                                start_at = start,
                                key = key.as_deref().unwrap_or("<unknown>"),
                                %thin_err,
                                "jira: single ticket could not be read even without comments and \
                                 worklogs; skipping it"
                            );
                            self.at = start.saturating_add(1);
                            self.can_anchor = false;
                            if self.known_total.is_some_and(|total| self.at >= total) {
                                self.ended = true;
                            }
                            return Ok(WalkStep::Skipped(SkippedTicket { key, unreachable }));
                        }
                    }
                }
                Err(error) => return Err(error),
            }
        }
    }

    /// Process a successful search page, returning `Some(step)` when `next`
    /// should yield immediately or `None` to keep looping with updated
    /// `back`/`limit`.
    fn accept_page(
        &mut self,
        mut page: SearchPage,
        start: u32,
        back: &mut u32,
        limit: &mut u32,
        was_thin: bool,
    ) -> Option<WalkStep> {
        self.known_total = Some(page.total);
        let anchored = start == 0
            || *back == 0
            || page
                .issues
                .first()
                .is_some_and(|first| self.read.contains(identity(first)));
        if !anchored {
            *back = back.saturating_mul(2).min(self.at);
            *limit = self.page_size.saturating_add(*back).min(MAX_PAGE_SIZE);
            return None;
        }
        let raw_len = u32::try_from(page.issues.len()).unwrap_or(u32::MAX);
        let reached = start.saturating_add(raw_len);
        page.issues
            .retain(|issue| self.read.insert(identity(issue).to_owned()));
        if page.issues.is_empty() && reached <= self.at {
            if reached == start {
                // Empty page from the server: the listing ended here.
                self.ended = true;
                return Some(WalkStep::End);
            }
            if *back == 1 && *limit == 1 {
                // Halving narrowed to `(at - 1, 1)` and verified the anchor is
                // still in place. Probe the single ticket at `at` directly.
                if self.at >= page.total {
                    self.ended = true;
                    return Some(WalkStep::End);
                }
                *back = 0;
                *limit = 1;
                return None;
            }
            if *back <= 1 {
                // Asked from the one row that anchors it with `limit > 1`, and
                // nothing past where the walk stood: the listing ended there,
                // whatever its `total` claims.
                self.ended = true;
                return Some(WalkStep::End);
            }
            // Asked from further back, and every row the answer held was read:
            // it stopped short of where the walk stood, at `limit` or at the
            // server's own clamp, not at the listing's end. Go on from its last
            // row, which the walk has read.
            self.at = reached;
            self.can_anchor = !was_thin;
            *back = 1;
            *limit = self.page_size.saturating_add(*back).min(MAX_PAGE_SIZE);
            return None;
        }
        self.at = reached;
        self.can_anchor = !was_thin;
        self.ended = self.at >= page.total;
        if !page.issues.is_empty() {
            return Some(WalkStep::Page(page));
        }
        if self.ended {
            return Some(WalkStep::End);
        }
        // Only rows met again, after an issue entered behind the cursor:
        // anchor on the new position and ask on.
        *back = 1;
        *limit = self.page_size.saturating_add(*back).min(MAX_PAGE_SIZE);
        None
    }
}

/// What the walk tells two issues apart by: the numeric id, which a move to
/// another project leaves alone (the key changes), or the key on a record
/// without one.
fn identity(issue: &RawIssue) -> &str {
    issue.issue.id.as_deref().unwrap_or(&issue.issue.key)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Mutex;

    use super::*;
    use crate::model::{CommentPage, FieldMeta, Myself, ServerInfo, WorklogPage};

    const FULL: &str = "summary,updated,comment,worklog";
    const THIN: &str = "summary,updated";

    #[derive(Clone, Copy)]
    enum Fault {
        /// Fails only when full fields (`comment`/`worklog`) are requested.
        FullOnly(u16),
        /// Fails full and thin fields, but `fields=key` still answers.
        FullAndThin(u16),
        /// Fails every search including `fields=key`.
        All(u16),
    }

    fn make_error(code: u16) -> SourceError {
        match code {
            0 => SourceError::Unreachable("request timed out".to_owned()),
            1 => SourceError::protocol("response body exceeded 32 MiB"),
            401 | 403 => SourceError::Unauthorized { status: Some(code) },
            status => SourceError::Protocol {
                status: Some(status),
                message: format!("HTTP {status}"),
            },
        }
    }

    struct StubApi {
        keys: Vec<String>,
        faults: HashMap<String, Fault>,
        requests: Mutex<Vec<(u32, u32, String)>>,
    }

    impl StubApi {
        fn new(n: usize) -> Self {
            Self {
                keys: (1..=n).map(|i| format!("PAY-{i}")).collect(),
                faults: HashMap::new(),
                requests: Mutex::new(Vec::new()),
            }
        }
    }

    #[async_trait::async_trait]
    impl JiraApi for StubApi {
        async fn server_info(&self) -> Result<ServerInfo, SourceError> {
            unreachable!()
        }
        async fn myself(&self) -> Result<Myself, SourceError> {
            unreachable!()
        }
        async fn fields(&self) -> Result<Vec<FieldMeta>, SourceError> {
            unreachable!()
        }
        async fn search(
            &self,
            _jql: &str,
            start_at: u32,
            max_results: u32,
            fields: &str,
        ) -> Result<SearchPage, SourceError> {
            self.requests
                .lock()
                .unwrap()
                .push((start_at, max_results, fields.to_owned()));
            let slice: Vec<&String> = self
                .keys
                .iter()
                .skip(start_at as usize)
                .take(max_results as usize)
                .collect();
            let is_full = fields.contains("comment");
            let is_key_only = fields == "key";
            for key in &slice {
                if let Some(fault) = self.faults.get(*key) {
                    match *fault {
                        Fault::FullOnly(code) if is_full => return Err(make_error(code)),
                        Fault::FullAndThin(code) if !is_key_only => return Err(make_error(code)),
                        Fault::All(code) => return Err(make_error(code)),
                        _ => {}
                    }
                }
            }
            let issues: Vec<serde_json::Value> = slice
                .iter()
                .map(|key| {
                    serde_json::json!({
                        "id": key,
                        "key": key,
                        "fields": { "summary": format!("{key} summary") }
                    })
                })
                .collect();
            Ok(serde_json::from_value(serde_json::json!({
                "startAt": start_at,
                "maxResults": max_results,
                "total": self.keys.len(),
                "issues": issues
            }))
            .unwrap())
        }
        async fn comments(
            &self,
            _key: &str,
            _start_at: u32,
            _max_results: u32,
        ) -> Result<CommentPage, SourceError> {
            unreachable!()
        }
        async fn worklogs(&self, _key: &str) -> Result<WorklogPage, SourceError> {
            unreachable!()
        }
    }

    async fn collect_walk(
        api: &StubApi,
        page_size: u32,
    ) -> Result<(Vec<String>, Vec<SkippedTicket>), SourceError> {
        let mut walk = IssueWalk::new(
            api,
            "ORDER BY created ASC, id ASC",
            FULL,
            THIN,
            page_size,
            500,
        );
        let mut got = Vec::new();
        let mut skipped = Vec::new();
        loop {
            match walk.next().await? {
                WalkStep::Page(page) => {
                    got.extend(page.issues.into_iter().map(|i| i.issue.key));
                }
                WalkStep::Skipped(s) => skipped.push(s),
                WalkStep::End => break,
                WalkStep::Capped => panic!("walk unexpectedly hit cap"),
            }
        }
        Ok((got, skipped))
    }

    #[tokio::test]
    async fn page_halving_and_thin_retry_recovers_a_ticket_that_breaks_full_search() {
        for code in [0, 1, 500] {
            let mut api = StubApi::new(6);
            api.faults.insert("PAY-4".to_owned(), Fault::FullOnly(code));
            let (got, skipped) = collect_walk(&api, 4).await.unwrap();
            assert_eq!(
                got,
                ["PAY-1", "PAY-2", "PAY-3", "PAY-4", "PAY-5", "PAY-6"],
                "code {code}"
            );
            assert!(skipped.is_empty(), "code {code}: {skipped:?}");
            assert!(
                api.requests
                    .lock()
                    .unwrap()
                    .iter()
                    .any(|(start, limit, fields)| *start == 3 && *limit == 1 && fields == THIN),
                "code {code}: expected thin single-ticket retry at offset 3"
            );
        }
    }

    #[tokio::test]
    async fn an_unrecoverable_ticket_is_skipped_and_the_walk_continues() {
        let mut api = StubApi::new(6);
        api.faults
            .insert("PAY-4".to_owned(), Fault::FullAndThin(500));
        let (got, skipped) = collect_walk(&api, 4).await.unwrap();
        assert_eq!(got, ["PAY-1", "PAY-2", "PAY-3", "PAY-5", "PAY-6"]);
        assert_eq!(
            skipped,
            [SkippedTicket {
                key: Some("PAY-4".to_owned()),
                unreachable: false,
            }]
        );
    }

    #[tokio::test]
    async fn an_unrecoverable_first_or_last_ticket_terminates_cleanly() {
        let mut first_bad = StubApi::new(3);
        first_bad.faults.insert("PAY-1".to_owned(), Fault::All(1));
        let (got, skipped) = collect_walk(&first_bad, 2).await.unwrap();
        assert_eq!(got, ["PAY-2", "PAY-3"]);
        assert_eq!(
            skipped,
            [SkippedTicket {
                key: None,
                unreachable: false,
            }]
        );

        let mut last_bad = StubApi::new(3);
        last_bad.faults.insert("PAY-3".to_owned(), Fault::All(0));
        let (got, skipped) = collect_walk(&last_bad, 2).await.unwrap();
        assert_eq!(got, ["PAY-1", "PAY-2"]);
        assert_eq!(
            skipped,
            [SkippedTicket {
                key: None,
                unreachable: true,
            }]
        );
    }

    #[tokio::test]
    async fn auth_and_client_errors_are_never_bisected_or_swallowed() {
        for code in [400, 401, 403, 404] {
            let mut api = StubApi::new(4);
            api.faults.insert("PAY-2".to_owned(), Fault::All(code));
            let err = collect_walk(&api, 4).await.unwrap_err();
            assert_eq!(err.status(), Some(code), "{err:?}");
            assert_eq!(
                api.requests.lock().unwrap().len(),
                1,
                "code {code}: must fail on first request without bisecting"
            );
        }
    }

    #[tokio::test]
    async fn more_unrecoverable_tickets_than_the_cap_fail_the_walk() {
        let mut api = StubApi::new(MAX_SKIPPED_TICKETS + 2);
        for i in 1..=(MAX_SKIPPED_TICKETS + 1) {
            api.faults
                .insert(format!("PAY-{i}"), Fault::FullAndThin(500));
        }
        let err = collect_walk(&api, 4).await.unwrap_err();
        assert_eq!(err.status(), Some(500), "{err:?}");
    }
}
