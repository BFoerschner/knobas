//! One walk over a page-sequence listing: the built-ins' `knobas_http::walk`
//! (#1315), for a component, whose fetch blocks.
//!
//! The adapter hands [`PageWalk`] a fetch (how to ask for one page) and the
//! [`Protocol`] its source speaks:
//!
//! * [`PageNumber`]: `page` plus `limit` (Gitea).
//! * [`Offset`]: `startAt` plus `total` (Jira).
//! * [`NextLink`]: the server's own continuation link (Confluence).
//!
//! **Empty, not short.** Where the client builds the next request itself
//! (page number, offset), a page shorter than the limit asked for is not the
//! end: a server may cap a page below the limit, and reading a short page as
//! the end is a run that reports success while its cursor moves past records
//! it never saw. An empty page ends the walk, or, where the page reports a
//! total, reaching it does. A [`NextLink`] walk ends where the server stops
//! offering a link.
//!
//! **The cap counts requests**, in pages handed out. When the walk would ask
//! for a page past it, [`PageWalk::next`] answers [`Walked::Capped`], never a
//! quiet [`Walked::End`], so a walk that promises a whole corpus can refuse a
//! partial one, and a walk that promises only a budget can stop.
//!
//! ```
//! use knobas_adapter_sdk::http::walk::{PageNumber, PageWalk, Walked};
//! use knobas_adapter_sdk::SourceError;
//!
//! let pages = vec![vec![1, 2], vec![3], vec![]];
//! let mut walk = PageWalk::new(PageNumber, 50, |page: u32| -> Result<Vec<i32>, SourceError> {
//!     // client.get_json(&format!("/memos?page={page}&limit=2"))
//!     Ok(pages[page as usize - 1].clone())
//! });
//! let mut seen = Vec::new();
//! loop {
//!     match walk.next()? {
//!         Walked::Page(page) => seen.extend(page),
//!         Walked::End => break,
//!         Walked::Capped => return Err(SourceError::protocol("more than 50 pages")),
//!     }
//! }
//! assert_eq!(seen, [1, 2, 3]);
//! # Ok::<(), SourceError>(())
//! ```

use knobas_source::SourceError;

/// What a page says about itself and the rest of its listing, as the walk
/// reads it. An adapter implements it on the page type its fetch answers.
pub trait Paged {
    /// How many records are on this page.
    fn rows(&self) -> usize;
    /// The size of the whole listing, where the page reports one (Jira's
    /// `total`, Gitea's `X-Total-Count`).
    fn total(&self) -> Option<usize> {
        None
    }
    /// The page's continuation link, where the protocol has one
    /// (Confluence's `_links.next`).
    fn next_link(&self) -> Option<&str> {
        None
    }
}

/// A plain page of records.
impl<T> Paged for Vec<T> {
    fn rows(&self) -> usize {
        self.len()
    }
}

/// A page of records and the listing's size, as a header like
/// `X-Total-Count` reports it.
impl<T> Paged for (Vec<T>, Option<usize>) {
    fn rows(&self) -> usize {
        self.0.len()
    }
    fn total(&self) -> Option<usize> {
        self.1
    }
}

/// How a page-sequence protocol asks for the page after the last.
pub trait Protocol {
    /// What one request is asked with: a page number, an offset, a link.
    type At;
    /// Whether an empty page ends the walk: true where the client builds the
    /// next request itself, so nothing but an empty page can say "no more".
    const EMPTY_ENDS: bool;
    /// What the first request is asked with.
    fn first(&self) -> Self::At;
    /// What the next request is asked with, after `pages` pages holding
    /// `rows` records in all, the last of them `page`; `None` where the
    /// protocol says the listing ended.
    ///
    /// # Errors
    ///
    /// A continuation the walk refuses to follow ([`NextLink`]).
    fn after(
        &self,
        pages: u32,
        rows: usize,
        page: &impl Paged,
    ) -> Result<Option<Self::At>, SourceError>;
}

/// `page=1, 2, 3, …` plus a `limit`. Ends on an empty page, or where the
/// pages so far hold the total the last one reported.
#[derive(Debug, Clone, Copy)]
pub struct PageNumber;

impl Protocol for PageNumber {
    type At = u32;
    const EMPTY_ENDS: bool = true;
    fn first(&self) -> u32 {
        1
    }
    fn after(
        &self,
        pages: u32,
        rows: usize,
        page: &impl Paged,
    ) -> Result<Option<u32>, SourceError> {
        Ok((!reached(rows, page)).then_some(pages.saturating_add(1)))
    }
}

/// `startAt=0` and on by the records read, plus a `total`. Ends on an empty
/// page, or where the records read reach the total the last page reported.
#[derive(Debug, Clone, Copy)]
pub struct Offset;

impl Protocol for Offset {
    type At = u32;
    const EMPTY_ENDS: bool = true;
    fn first(&self) -> u32 {
        0
    }
    fn after(
        &self,
        _pages: u32,
        rows: usize,
        page: &impl Paged,
    ) -> Result<Option<u32>, SourceError> {
        Ok((!reached(rows, page)).then(|| u32::try_from(rows).unwrap_or(u32::MAX)))
    }
}

/// Whether the records read reach the total the page reported.
fn reached(rows: usize, page: &impl Paged) -> bool {
    page.total().is_some_and(|total| rows >= total)
}

/// The server's own continuation link. The first request is asked with
/// `None`, every later one with the link the page before offered. Ends where
/// a page offers none; an empty page with a link is followed.
///
/// A link that is not a path rooted at the instance is refused: an absolute
/// URL names a host the client was not built for.
#[derive(Debug, Clone, Copy)]
pub struct NextLink {
    /// Who offered the link, for the refusal: `"Confluence"`.
    pub product: &'static str,
}

impl Protocol for NextLink {
    type At = Option<String>;
    const EMPTY_ENDS: bool = false;
    fn first(&self) -> Option<String> {
        None
    }
    fn after(
        &self,
        _pages: u32,
        _rows: usize,
        page: &impl Paged,
    ) -> Result<Option<Option<String>>, SourceError> {
        let Some(link) = page.next_link() else {
            return Ok(None);
        };
        if !link.starts_with('/') {
            return Err(SourceError::protocol(format!(
                "{} answered with a continuation link this adapter cannot follow: {link:?} is \
                 not a path rooted at the instance. Refusing rather than reporting a walk that \
                 stopped early as a completed one.",
                self.product
            )));
        }
        Ok(Some(Some(link.to_owned())))
    }
}

/// What [`PageWalk::next`] answers.
#[derive(Debug)]
pub enum Walked<T> {
    /// The next page, never an empty one where the protocol ends on empty.
    Page(T),
    /// The listing ended where the protocol says it does.
    End,
    /// The walk would ask for a page past its cap. The pages handed out are
    /// not the whole listing; whether that fails the run is the caller's.
    Capped,
}

/// Where the walk stands between two pages.
enum State<At> {
    Ask(At),
    /// The last page offered a continuation the walk will not follow.
    /// Raised on the call after that page, so the caller has handled its
    /// records.
    Refused(SourceError),
    Ended,
}

/// One walk over a page-sequence listing: the loop, the cap and the end
/// rule, for a fetch the adapter supplies. See the module docs.
pub struct PageWalk<P: Protocol, F> {
    protocol: P,
    fetch: F,
    state: State<P::At>,
    cap: u32,
    pages: u32,
    rows: usize,
}

impl<P: Protocol, F> std::fmt::Debug for PageWalk<P, F> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PageWalk")
            .field("cap", &self.cap)
            .field("pages", &self.pages)
            .field("rows", &self.rows)
            .finish_non_exhaustive()
    }
}

impl<P, F, T> PageWalk<P, F>
where
    P: Protocol,
    F: FnMut(P::At) -> Result<T, SourceError>,
    T: Paged,
{
    /// A walk of at most `cap` pages, asking `fetch` for each.
    pub fn new(protocol: P, cap: u32, fetch: F) -> Self {
        let first = protocol.first();
        Self {
            protocol,
            fetch,
            state: State::Ask(first),
            cap,
            pages: 0,
            rows: 0,
        }
    }

    /// The next page, the end of the listing, or the cap.
    ///
    /// The cap is answered when the walk would ask for a page past it, so
    /// the caller has handled the last page's records first; the same holds
    /// for a refused continuation. After an error the walk is over.
    ///
    /// # Errors
    ///
    /// The fetch's, or a continuation [`NextLink`] refuses.
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> Result<Walked<T>, SourceError> {
        let at = match std::mem::replace(&mut self.state, State::Ended) {
            State::Ended => return Ok(Walked::End),
            state if self.pages >= self.cap => {
                self.state = state;
                return Ok(Walked::Capped);
            }
            State::Refused(error) => return Err(error),
            State::Ask(at) => at,
        };
        let page = (self.fetch)(at)?;
        if P::EMPTY_ENDS && page.rows() == 0 {
            return Ok(Walked::End);
        }
        self.pages += 1;
        self.rows += page.rows();
        self.state = match self.protocol.after(self.pages, self.rows, &page) {
            Ok(Some(at)) => State::Ask(at),
            Ok(None) => State::Ended,
            Err(error) => State::Refused(error),
        };
        Ok(Walked::Page(page))
    }

    /// The records on every page handed out so far.
    pub fn rows(&self) -> usize {
        self.rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page for both walks: records, a total, a link.
    #[derive(Debug, Clone)]
    struct Page(Vec<u32>, Option<usize>, Option<String>);

    impl Paged for Page {
        fn rows(&self) -> usize {
            self.0.len()
        }
        fn total(&self) -> Option<usize> {
            self.1
        }
        fn next_link(&self) -> Option<&str> {
            self.2.as_deref()
        }
    }

    impl knobas_http::Paged for Page {
        fn rows(&self) -> usize {
            self.0.len()
        }
        fn total(&self) -> Option<usize> {
            self.1
        }
        fn next_link(&self) -> Option<&str> {
            self.2.as_deref()
        }
    }

    /// What one walk did: each answer of `next`, as text, and what each
    /// request was asked with, until it ended, capped or failed.
    type Trace = (Vec<String>, Vec<String>);

    /// Our walk over `pages`, the `n`th request answered with the `n`th
    /// page (an error past the last).
    fn ours<P>(protocol: P, cap: u32, pages: &[Page]) -> Trace
    where
        P: Protocol,
        P::At: std::fmt::Debug,
    {
        let mut asked = Vec::new();
        let mut answers = Vec::new();
        let mut walk = PageWalk::new(protocol, cap, |at: P::At| {
            asked.push(format!("{at:?}"));
            pages
                .get(asked.len() - 1)
                .cloned()
                .ok_or_else(|| SourceError::protocol("no such page"))
        });
        for _ in 0..pages.len() + 2 {
            let next = walk.next();
            let done = !matches!(next, Ok(Walked::Page(_)));
            answers.push(format!("{next:?}"));
            if done {
                break;
            }
        }
        drop(walk);
        (answers, asked)
    }

    /// `knobas_http`'s walk over the same pages.
    fn theirs<P>(protocol: P, cap: u32, pages: &[Page]) -> Trace
    where
        P: knobas_http::Protocol,
        P::At: std::fmt::Debug,
    {
        let asked = std::cell::RefCell::new(Vec::new());
        let mut answers = Vec::new();
        let mut walk = knobas_http::PageWalk::new(protocol, cap, |at: P::At| {
            asked.borrow_mut().push(format!("{at:?}"));
            let page = pages
                .get(asked.borrow().len() - 1)
                .cloned()
                .ok_or_else(|| SourceError::protocol("no such page"));
            std::future::ready(page)
        });
        for _ in 0..pages.len() + 2 {
            let next = ready(walk.next());
            let done = !matches!(next, Ok(knobas_http::Walked::Page(_)));
            answers.push(format!("{next:?}"));
            if done {
                break;
            }
        }
        drop(walk);
        (answers, asked.into_inner())
    }

    /// A future that is ready on its first poll, polled once.
    fn ready<F: std::future::Future>(future: F) -> F::Output {
        let mut future = std::pin::pin!(future);
        match future
            .as_mut()
            .poll(&mut std::task::Context::from_waker(std::task::Waker::noop()))
        {
            std::task::Poll::Ready(output) => output,
            std::task::Poll::Pending => panic!("the walk's fetch is always ready"),
        }
    }

    fn page(rows: &[u32]) -> Page {
        Page(rows.to_vec(), None, None)
    }

    /// The listings both walks are held to: short pages, an empty end, a
    /// total, a cap, a refused link, a fetch that fails.
    fn listings() -> Vec<Vec<Page>> {
        vec![
            vec![page(&[1, 2]), page(&[3]), page(&[4, 5]), page(&[])],
            vec![page(&[])],
            vec![
                Page(vec![1, 2], Some(3), None),
                Page(vec![3], Some(3), None),
            ],
            vec![page(&[1]), page(&[2]), page(&[3]), page(&[4]), page(&[5])],
            vec![
                Page(vec![1], None, Some("/next?2".into())),
                Page(vec![], None, Some("/next?3".into())),
                Page(vec![2], None, Some("https://elsewhere.test/next".into())),
                Page(vec![3], None, None),
            ],
            vec![page(&[1, 2])],
        ]
    }

    /// **A walk reads a listing as the built-ins' walk does**: the same
    /// requests asked with, and the same pages, end, cap or error, for each
    /// protocol, against `knobas_http`'s walk.
    #[test]
    fn a_walk_reads_a_listing_as_the_built_ins_walk_does() {
        for pages in listings() {
            for cap in [1, 3, 50] {
                assert_eq!(
                    ours(PageNumber, cap, &pages),
                    theirs(knobas_http::PageNumber, cap, &pages),
                    "page number, cap {cap}: {pages:?}"
                );
                assert_eq!(
                    ours(Offset, cap, &pages),
                    theirs(knobas_http::Offset, cap, &pages),
                    "offset, cap {cap}: {pages:?}"
                );
                assert_eq!(
                    ours(NextLink { product: "Wiki" }, cap, &pages),
                    theirs(knobas_http::NextLink { product: "Wiki" }, cap, &pages),
                    "next link, cap {cap}: {pages:?}"
                );
            }
        }
    }

    /// A short page is not the end; an empty one is (the literal case, not
    /// only the parity).
    #[test]
    fn a_page_number_walk_reads_every_page_up_to_the_empty_one() {
        let (answers, asked) = ours(
            PageNumber,
            50,
            &[page(&[1, 2]), page(&[3]), page(&[4, 5]), page(&[])],
        );
        assert_eq!(asked, ["1", "2", "3", "4"]);
        assert_eq!(answers.last().map(String::as_str), Some("Ok(End)"));
        assert_eq!(answers.len(), 4);
    }
}
