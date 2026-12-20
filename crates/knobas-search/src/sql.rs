//! The one module in knobas that assembles a SQL statement at runtime.
//!
//! Roadmap §4 gotcha 2, verbatim: *"sqlx 0.9: dynamic SQL needs
//! `AssertSqlSafe`; keep it in one reviewed query-builder module. Never bind
//! `tsquery` -- bind text into `websearch_to_tsquery('english', $1)`, compute
//! the tsquery once as a FROM item. Never map `tsvector` to `String`."* This is
//! that module, and `tests/it/sql_containment.rs` fails the build if anything else
//! in the crate so much as names the type.
//!
//! # Why the confinement holds
//!
//! Three things, in order of how much they are worth:
//!
//! 1. **Types.** [`SearchSql`]'s fields are private and the builders in this
//!    module are its only constructors, so no caller anywhere can hand
//!    [`query_as_with`] a string it made up. The escape hatch is not merely
//!    discouraged, it is unreachable.
//! 2. **The `Corpus` invariant.** Every fragment spliced into the statement is
//!    a `&'static str` from [`crate::corpus`]; every value -- every word the
//!    user typed, every source id, every kind, every limit -- travels as a
//!    bind, and the *only* way to add one is [`Builder::param`], which returns
//!    the placeholder that reads it. A placeholder therefore cannot drift from
//!    its argument. The one piece of runtime-formatted text a search reaches is
//!    the corpus index, a loop counter over the caller's own slice. Test support
//!    formats more (`explain_prepared`'s arrays), and no search reaches it.
//! 3. **A test**, for the day someone in a hurry adds a fourth thing.
//!
//! # The shape of the statement, and why
//!
//! ```sql
//! with q as (...),                 -- the tsquery, computed once
//!      m as materialized (...),    -- one narrow row per *match*
//!      totals as (...),            -- per-kind counts, over every match
//!      top as (...),               -- each kind's best rows
//!      picked as (...),            -- the page
//!      detail as (...)             -- titles and excerpts, page only
//! select ... from totals left join detail ...
//! ```
//!
//! Four properties are load-bearing:
//!
//! * **`m` is deliberately narrow** -- entity id, kind, rank, whether the row
//!   is named what was typed, updated-at and nothing else. It holds one row
//!   per match, which for a common word is thousands; carrying titles and
//!   bodies through it is what turns a 20 ms search into a 200 ms one.
//! * **Exactly one match scan.** `m` is `materialized` because both `totals`
//!   and `top` read it, and the alternative is scanning the index twice.
//! * **No sort of every match.** `top` reads each kind's matches through a
//!   bounded heap (`order by ... limit`, once a kind `totals` counted), where
//!   a `row_number()` over the whole set sorted it all to keep ten a kind
//!   (`KindCut`).
//! * **`totals` LEFT JOIN `detail`**, so every matching kind comes back even
//!   when the global `limit` left it no row: `ResultGroup.total` is then a true
//!   count and not a page size. A kind with `total > 0` and no hit is a
//!   legitimate row, and the columns of such a row are **null** -- the caller's
//!   `FromRow` must read them as `Option`.
//! * **`ts_headline` runs after the limit.** It re-parses the document text per
//!   row, and running it over the match set instead of over the page is the
//!   single most expensive mistake available here.
//!
//! This replaces the contract seed's two statements, whose per-kind total was a
//! `count(*) over (partition by kind)` -- a second window partition, and
//! therefore a second full sort of every matching row, on the launcher's hot
//! path (M0 carry-over). `totals` is one grouped aggregate over the same
//! materialized scan.

use std::fmt::Write as _;

use sqlx::postgres::{PgArguments, PgRow};
use sqlx::query::QueryAs;
use sqlx::{FromRow, Postgres};

use crate::corpus::Corpus;
use crate::query::{EffectiveFilters, WordAlternative};

/// One value bound into a generated statement.
///
/// Deliberately closed and deliberately small: every variant here is something
/// the builder actually binds, so a variant nobody constructs is a variant
/// nobody has to review.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Bind {
    /// The raw search text, and the `ts_headline` options.
    Text(String),
    /// A `text[]` for an `= any(...)` predicate.
    Texts(Vec<String>),
    /// A `real[]`: the ranks the picker gave its names ([`picked_sql`]).
    Reals(Vec<f32>),
    /// `make_interval(days => ...)`, which takes an `int4`.
    I32(i32),
    /// The instant a window counts back from ([`EffectiveFilters::now`]),
    /// a `timestamptz`.
    Time(chrono::DateTime<chrono::Utc>),
    /// Row counts: `row_number()` yields `bigint`, and so does `limit`.
    I64(i64),
    /// The declarations `under:` reads the parent through, bound as one
    /// `jsonb` through `Declarations::as_param`, the one place that wraps
    /// them, as every path-driven read does.
    Json(sqlx::types::Json<serde_json::Value>),
    /// A board's own binds ([`board_sql`]), each null where the board asks
    /// for no such narrowing: a `text`, a `text[]` and a `bigint`.
    MaybeText(Option<String>),
    MaybeTexts(Option<Vec<String>>),
    MaybeI64(Option<i64>),
    /// A board's page (`$8`, ux18): a `jsonb`, bound only to a paged
    /// statement.
    MaybeJson(Option<sqlx::types::Json<serde_json::Value>>),
}

/// A generated statement and the arguments that go with it.
///
/// The fields are private and the builders in this module are its only
/// constructors. That is not tidiness: it is what makes "runtime SQL is confined
/// to this module" a property of the type system rather than of a convention,
/// and adding a builder does not weaken it, because a caller still cannot hand
/// [`query_as_with`] a string of its own.
#[derive(Debug, Clone)]
pub struct SearchSql {
    sql: String,
    binds: Vec<Bind>,
    /// Whether every mirror row the statement matches is read off a narrower
    /// relation (`Corpus::matched`), and none off `sync.item`:
    /// [`Self::matches_narrowly`].
    narrowly: bool,
}

impl SearchSql {
    /// The generated statement, for tests and for tracing.
    #[must_use]
    pub fn sql(&self) -> &str {
        &self.sql
    }

    /// How many arguments the statement expects.
    #[must_use]
    pub fn bind_count(&self) -> usize {
        self.binds.len()
    }

    /// Whether the statement's match stage reads a corpus through its
    /// narrower relation (`Corpus::matched`): the mirror off
    /// `sync.item_search` alone, where a scan of the whole relation reads no
    /// row of `sync.item` ([`fetch_matched_by_a_letter`]).
    #[must_use]
    pub fn matches_narrowly(&self) -> bool {
        self.narrowly
    }
}

/// Assemble the launcher's query.
///
/// * `corpora` -- the relations to search. M1 passes `&[&LIVE_ITEM]`; more than
///   one becomes a `union all` inside the match CTE.
/// * `text` -- the search terms, or `None` for **browse mode**: no ranking, no
///   excerpts, ordered by recency. A browse with no filters at all is refused
///   upstream rather than counting the whole corpus.
/// * `prefix_last` -- whether the last word is still being typed and should
///   match as a prefix.
/// * `per_group` -- how many rows one kind may contribute, so a flood of
///   tickets cannot push every build off the page.
/// * `limit` -- the total number of rows returned.
#[must_use]
pub fn search_sql(
    corpora: &[&Corpus],
    text: Option<&str>,
    prefix_last: bool,
    filters: &EffectiveFilters,
    per_group: u32,
    limit: u32,
) -> SearchSql {
    build_search_sql(
        corpora,
        text,
        prefix_last,
        filters,
        per_group,
        limit,
        KindCut::Limit,
        Matching::Words,
    )
}

/// Whether a query asks only what the mirror's narrow relations hold
/// (`sync.item_search`, `sync.item_initial`): the words, the scope, and the
/// authors, sources, kinds and dates. A parent, a reach or a name glob reads the
/// mirror's own row. A ticket key is matched in the copy ([`matched_narrowly`])
/// and ranked whole all the same, planned for the query. Such a query is built
/// by [`search_sql`] alone. An author is asked of a mirror whose copies all hold
/// theirs (`crate::corpus::Stored::authors`), which is the caller's to know.
fn asks_narrowly(filters: &EffectiveFilters) -> bool {
    !(filters.filters_by_under()
        || filters.filters_by_reach()
        || !filters.names.is_empty()
        || !filters.fields.is_empty())
}

/// [`search_sql`] for a query the launcher has counted and found few rows
/// hold ([`probe_sql`]; the long-words pass, 2026-11-16,
/// `docs/decisions/2026-11-16-a-word-many-rows-hold.md`): the same stages
/// and the same answer, built to run under **one plan a connection**
/// ([`fetch_kept`]).
///
/// [`search_sql`] is planned for each key, because its match stage is as
/// large as the word is common and only the typed word says how common: 8 ms
/// of planning and 2 of parsing a key on Björn's scale. A statement the
/// probe let through ranks 2,000 rows at most whatever was typed, so one
/// plan serves every word. What differs in the text is `q`: **materialized**,
/// so the typed words are parsed once a statement. Inlined under a plan
/// that does not know them they were parsed again for every row and every
/// use, 6 µs a row where a rank takes 2.
///
/// `None` for a query that asks what the narrow relations do not hold
/// ([`asks_narrowly`]): [`search_sql`] answers it, planned for the key.
#[must_use]
pub fn kept_search_sql(
    corpora: &[&Corpus],
    text: &str,
    prefix_last: bool,
    filters: &EffectiveFilters,
    per_group: u32,
    limit: u32,
) -> Option<SearchSql> {
    asks_narrowly(filters).then(|| {
        build_search_sql(
            corpora,
            Some(text),
            prefix_last,
            filters,
            per_group,
            limit,
            KindCut::Limit,
            Matching::Kept,
        )
    })
}

/// How [`broad_sql`] reads the names of a word many rows hold.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Names {
    /// Every row the word names, ranked as *Titles* ranks them: they are
    /// few ([`probe_sql`] counted them).
    Ranked,
    /// Each kind's newest rows the word names: it names many rows too, and
    /// none is ranked. Each kind is walked newest first for them, as far as
    /// its ten (#3049).
    Newest,
}

/// How many of a kind's newest rows [`broad_sql`] looks through for the
/// rows whose text holds a word, or that a word naming many rows names,
/// before it asks the index for that kind instead: 1.3 µs a row on Björn's
/// scale, so 0.7 ms a kind at most. A kind that holds the word in one row
/// of fifty fills its ten within it. A kind of no more than
/// [`RANKED_WHOLE`] rows is walked to its end instead (#3049).
pub const WALK: u32 = 500;

/// How many rows may hold a query for it to be ranked whole, as
/// [`search_sql`] ranks: past this, [`broad_sql`] answers. Ranking a match
/// takes 1.8 µs on Björn's scale and 3 on his PC, so 2,000 are 4 to 6 ms,
/// which is what the bounded answer takes.
pub const RANKED_WHOLE: u32 = 2_000;

/// How many live mirror rows hold a query, **counted no further than one
/// past `cap`**: one row, `(matched, named)`.
///
/// * `matched`: the rows the query's scope matches, the names under
///   *Titles* and the text under *Everything*.
/// * `named`: the rows it names, under *Everything* counted first.
///
/// The index gives every match's place whatever the cap (2.6 ms for the
/// 19,146 places of `payout` on Björn's scale); the cap bounds the rows
/// then fetched to be counted, 0.4 µs each. The mirror alone: knobas' own
/// corpora hold tens of rows and are ranked whatever the count says.
///
/// **The names first** (#3049). Where the query leaves no word out
/// (`q.plain`), every row it names is a row it matches, so names past the
/// cap are matches past it: `matched` is then `cap + 1`, not counted, and
/// the word's every place is read once, off the names' index, not twice.
/// On an Orchestra mirror of 302,000 rows `trace` names 300,490, and each
/// index read of its places took 20 to 25 ms of the probe's 50. Where the
/// names are few the matches are counted as before.
///
/// `None` for a query that asks what the narrow relation does not hold
/// ([`asks_narrowly`]).
#[must_use]
pub fn probe_sql(
    text: &str,
    prefix_last: bool,
    filters: &EffectiveFilters,
    cap: u32,
) -> Option<SearchSql> {
    if !asks_narrowly(filters) {
        return None;
    }
    let mut builder = Builder::default();
    let tsquery = builder.param(Bind::Text(text.to_owned()));
    // A count reads no kind as another, so the kinds answered as pipelines
    // are bound as the kinds a `pipeline` filter admits and nothing else: a
    // bind no fragment reads is one the server cannot type.
    let counted_under = EffectiveFilters {
        kinds: filters.kind_scope(),
        pipeline_kinds: Vec::new(),
        ..filters.clone()
    };
    let mut bound = bind_filters(&mut builder, &counted_under);
    let cap = builder.param(Bind::I64(i64::from(cap)));
    let mirror = &crate::corpus::LIVE_ITEM_MATCH;
    let counted = |predicates: Vec<String>| {
        format!(
            "(select count(*) from (select 1 from {} cross join q\n          where {}\n          limit {cap} + 1) c)",
            mirror.relation,
            predicates.join("\n            and "),
        )
    };
    let matched = counted(corpus_predicates(mirror, Some("q.tsq"), &bound));
    let named = if filters.titles {
        // Under *Titles* the names are the matches.
        String::new()
    } else {
        // By the names' own index alone: the whole vector's agreement
        // (`corpus_predicates`) reads each row's vector, 0.6 µs a row, to
        // drop a name whose body holds a word the query leaves out. Such a
        // name is counted here and never answered; the count only chooses
        // how the names are read.
        bound.titles = true;
        let agreement = format!("coalesce({} @@ q.tsq, false)", mirror.fts);
        counted(
            corpus_predicates(mirror, Some("q.tsq"), &bound)
                .into_iter()
                .filter(|predicate| *predicate != agreement)
                .collect(),
        )
    };
    let mut sql = String::from("with\n");
    sql.push_str(&typed_words(&tsquery, prefix_last, true));
    // One row. Under *Titles* the names are the matches; under *Everything*
    // the names first, and the matches only where the names alone do not
    // say they are many. Materialized: read twice below, and inlined it was
    // counted twice.
    if filters.titles {
        let _ = write!(
            sql,
            "counted as materialized (select {matched} as matched)\nselect c.matched as matched, c.matched as named\n  from counted c"
        );
    } else {
        let _ = write!(
            sql,
            "counted as materialized (select {named} as named)\nselect case when q.plain and c.named > {cap} then {cap} + 1 else {matched} end as matched,\n       c.named as named\n  from counted c cross join q"
        );
    }
    Some(SearchSql {
        sql,
        binds: builder.binds,
        narrowly: true,
    })
}

/// The launcher's statement for **a word many rows hold** (the long-words
/// pass, 2026-11-16;
/// `docs/decisions/2026-11-16-a-word-many-rows-hold.md`): the rows it
/// names, and under *Everything*, where they leave a kind room, that
/// kind's newest rows whose text holds it.
///
/// # Why it is its own statement
///
/// [`search_sql`] ranks every match to keep ten a kind: 1.8 µs a match, 34
/// ms of `payout`'s 54 on Björn's scale, where it holds 18,553 of 39,770
/// rows, and it ranks them by how often they say the word. Past
/// [`RANKED_WHOLE`] matches nothing is read that grows with the match:
///
/// * **The names** are the rows *Titles* matches the word by. [`Names::Ranked`]
///   where they are few: each one ranked as [`search_sql`] ranks, off the
///   index of the names (`fts_a`). [`Names::Newest`] where the word names
///   more than [`RANKED_WHOLE`] rows too (a project's key, the `trace` of
///   every Orchestra title): each kind's newest ten of them, none ranked,
///   read as the text is (below), each kind walked newest first and asked of
///   the names' index only where the walk ran out of rows (#3049). It read
///   every name of the word for its kind and date, 300,490 of them for
///   `trace` on a mirror of 302,000, and kept thirty.
/// * **The text** (not under *Titles*): for each kind the names do not
///   fill, its rows newest first off the empty start's index
///   (`sync.item_initial`, migration `0095`), each tested for the word,
///   until ten are found. The match is spelled so that no index answers
///   it: the walk is the read. A kind the word is rare in is not walked to
///   its end: after `walk` rows the kind is asked of the index instead,
///   which lists the word's every row once and keeps that kind's newest
///   (`late`). So the text's rows are each kind's newest, whichever way
///   they were found. **A kind of no more than `whole` rows is walked to
///   its end** (#3049): the index lists every row of the word, whatever its
///   kind, so asking it for an Orchestra mirror's 600 channels read 300,490
///   rows to find none. Walking 2,000 rows costs what ranking 2,000 matches
///   does, the line a query is ranked whole under. What still grows with
///   the word is the index read for a kind of more rows than that which the
///   word is rare in.
///
/// # What differs from [`search_sql`]
///
/// * **The rank** of a row the text found is 0: it was not ranked. A name's
///   is its rank ([`Names::Ranked`]) or 1 ([`Names::Newest`]). So the
///   stages after `m` order a kind names first, as ranked or newest, then
///   the text's rows by date.
/// * **A kind's total** is the rows the answer holds of it, `per_group` at
///   most: the matches are not counted, which is the read this statement
///   exists to leave out.
/// * **`q` is materialized** and the statement runs under one plan a
///   connection ([`fetch_kept`], [`kept_search_sql`]).
///
/// Knobas' own corpora are matched and ranked as [`search_sql`] does: tens
/// of rows each. A pipeline found by its run log is a row the text found.
///
/// `None` for a query that asks what the narrow relations do not hold
/// ([`asks_narrowly`]).
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn broad_sql(
    corpora: &[&Corpus],
    text: &str,
    prefix_last: bool,
    filters: &EffectiveFilters,
    per_group: u32,
    limit: u32,
    names: Names,
    walk: u32,
    whole: u32,
) -> Option<SearchSql> {
    asks_narrowly(filters).then(|| {
        build_search_sql(
            corpora,
            Some(text),
            prefix_last,
            filters,
            per_group,
            limit,
            KindCut::Limit,
            Matching::Broad { names, walk, whole },
        )
    })
}

/// The launcher's statement for **one, two or three typed characters**
/// (the one-letter pass, 2026-11-15, and the two-letters pass, 2026-11-16;
/// `docs/decisions/2026-11-15-one-letter-is-answered-by-names.md`,
/// `docs/decisions/2026-11-16-two-letters-by-names-and-keys-wait-for-their-answer.md`):
/// the rows a word of whose name begins with them, those whose name begins
/// with them first, then the newest.
///
/// # Why it is its own statement
///
/// One character matches every row holding a word that begins with it,
/// 35,232 of 39,770 on Björn's scale, and [`search_sql`] ranks each match by
/// how many such words it holds: 52 ms on four processes on the Mac, 121 ms
/// on his PC, for a number that says nothing a person meant by one key. Two
/// characters are the same read (`pa` 25,886 rows and 75 ms, `re` 28,778
/// and 106), and three nearly (`con` 25,498 and 71). The first characters
/// of a word are answered by **names** instead: what *Titles* matches (a
/// word of the title or the key begins with them), whatever the scope, in
/// an order that depends on nothing typed. So the order is an index
/// (`sync.item_initial`, migrations `0093` and `0094`), and the mirror's
/// branch of `m` holds each kind's first `per_group` rows of it and no
/// more: a hundred index entries read where there were 35,000 vectors
/// ranked.
///
/// # What differs from [`search_sql`]
///
/// * **`q`**: the word the characters lex to (`q.c`), and that word as a
///   prefix (`q.tsq`), which the corpora with no stored characters match
///   their weight-A lexemes by. The word is the `english` lexeme, the one
///   [`search_sql`] matches by, so `ops` asks for `op` as it always did
///   and the names matched are the ones *Titles* matched; where `english`
///   reads a stop word (`s`, `a`, `in`, `the`), the word as `simple` lexes
///   it, lower-cased and kept, so those answer as `p` and `pa` do. A
///   character the parser reads as no word (`-`, `"`) gives no row, and
///   the statement answers nothing.
/// * **The mirror's branch of `m`**: for each kind that holds the word
///   (`letter_kinds`, one probe of the index a kind), the first `per_group`
///   live rows in the index's order, [`crate::corpus::LIVE_ITEM_INITIAL`].
/// * **The rank** is whether a name of the row begins with the word, 1 or
///   0, so the stages after `m` order a kind as the index does: those
///   first, then the newest, then the id.
/// * **The page is dealt a row a kind at a time** (`picked`): every kind's
///   first row, then every kind's second, up to `limit`. A word's first
///   characters say nothing of which kind is meant, and the rows that lead
///   and are newest of all would be the kinds that change most.
/// * **A kind's total** is the rows `m` holds of it, `per_group` at most:
///   the matches are not counted, which is the read this statement exists
///   to leave out, and nothing draws the count.
///
/// `letter` is what was typed, of any length: the caller asks only what the
/// stored characters hold, one character or two or three letters and digits
/// (`Searcher::rows_by_name`). A longer word would find no stored row.
///
/// `None` for a query that asks what the stored characters do not hold (an
/// author, a parent, a reach, a name glob, a ticket key): [`search_sql`]
/// answers it.
#[must_use]
pub fn letter_sql(
    corpora: &[&Corpus],
    letter: &str,
    filters: &EffectiveFilters,
    per_group: u32,
    limit: u32,
) -> Option<SearchSql> {
    if filters.filters_by_author()
        || filters.filters_by_under()
        || filters.filters_by_reach()
        || !filters.names.is_empty()
        || !filters.fields.is_empty()
    {
        return None;
    }
    // Names, whatever the scope: each corpus matches its weight-A lexemes.
    let named = EffectiveFilters {
        titles: true,
        ..filters.clone()
    };
    Some(build_search_sql(
        corpora,
        Some(letter),
        true,
        &named,
        per_group,
        limit,
        KindCut::Limit,
        Matching::Letter,
    ))
}

/// The Docs search's statement for **one typed character** (the workers
/// pass, 2026-11-16; Fable's ruling,
/// `docs/decisions/2026-11-16-no-read-a-person-waits-on-starts-a-worker-on-windows.md`):
/// [`letter_sql`]'s answer, the pages a name of which holds a word beginning
/// with it, those whose name begins with it first, then the newest, with two
/// differences.
///
/// * **Every such page is kept**, so the kind's total is how many there are
///   ([`Matching::Pages`]): the page prints *N pages*, and a count of the
///   rows the answer holds would say 50 for a letter thousands of names
///   hold. A count of index entries, under the kept plan, never a rank.
/// * **A field is asked**, the space a search is scoped to (`project:`), of
///   each name's item, where [`letter_sql`] refuses one.
///
/// Before this the character was ranked over every page that holds a word
/// beginning with it, which on Björn's PC took 50 ms on four processes and
/// 67 on one for `r`, for an order by how many such words a page holds. Off
/// the names it is about 2 ms, and starts no worker anywhere.
///
/// `None` for a query that asks what the stored characters cannot answer
/// (an author, a parent, a reach, a name glob): [`search_sql`] answers it.
#[must_use]
pub fn page_letter_sql(
    corpora: &[&Corpus],
    letter: &str,
    filters: &EffectiveFilters,
    per_group: u32,
    limit: u32,
) -> Option<SearchSql> {
    if filters.filters_by_author()
        || filters.filters_by_under()
        || filters.filters_by_reach()
        || !filters.names.is_empty()
    {
        return None;
    }
    let named = EffectiveFilters {
        titles: true,
        ..filters.clone()
    };
    Some(build_search_sql(
        corpora,
        Some(letter),
        true,
        &named,
        per_group,
        limit,
        KindCut::Limit,
        Matching::Pages,
    ))
}

/// [`letter_sql`]'s answer read with no stored character: every name match
/// of the mirror, each one's lead worked out from its row
/// (`sync.name_prefixes`, the function the stored rows are written by), cut
/// by the stages [`search_sql`] cuts with. What `tests/it/one_letter.rs`
/// and `tests/it/short_words.rs` hold [`letter_sql`]'s rows and order to.
#[cfg(any(test, feature = "test-util"))]
#[must_use]
pub fn letter_sql_unstored(
    corpora: &[&Corpus],
    letter: &str,
    filters: &EffectiveFilters,
    per_group: u32,
    limit: u32,
) -> SearchSql {
    let named = EffectiveFilters {
        titles: true,
        ..filters.clone()
    };
    build_search_sql(
        corpora,
        Some(letter),
        true,
        &named,
        per_group,
        limit,
        KindCut::Limit,
        Matching::LetterUnstored,
    )
}

/// [`search_sql`] with each kind cut to its best rows by a window over every
/// match, as the statement cut them before the stored-reads pass of
/// 2026-11-12 ([`KindCut::Window`]): the reference
/// `tests/it/item_search.rs` holds [`search_sql`]'s answers to.
#[cfg(any(test, feature = "test-util"))]
#[must_use]
pub fn search_sql_windowed(
    corpora: &[&Corpus],
    text: Option<&str>,
    prefix_last: bool,
    filters: &EffectiveFilters,
    per_group: u32,
    limit: u32,
) -> SearchSql {
    build_search_sql(
        corpora,
        text,
        prefix_last,
        filters,
        per_group,
        limit,
        KindCut::Window,
        Matching::Words,
    )
}

/// The statement that reads **the rows the picker chose** (the fuzzy-search
/// decisions, 2026-11-19, D8): each of `ids` by its key in `sync.item`, with
/// its `ranks` beside it, live and within every filter the query asks
/// ([`corpus_predicates`] over [`crate::corpus::LIVE_ITEM_PICKED`]), then the
/// builder's own stages: each kind's best `per_group` by rank, the page dealt
/// a row a kind at a time up to `limit`, and its titles, paths and states.
///
/// Over the mirror alone, with no `q`, no headline and no excerpt: the names
/// are the match. The ids and ranks are two array binds, so the text is one
/// text whatever was typed, and it runs under one plan a connection
/// ([`fetch_kept`]). Each row is read by `item_pkey` and its liveness by two
/// probes (`knobas_core::live_by_key!`), not through `sync.live_item`, whose
/// view scanned all 39,770 entities for 300 rows (6.6 ms, against 1.1).
#[must_use]
pub fn picked_sql(
    ids: &[String],
    ranks: &[f32],
    filters: &EffectiveFilters,
    per_group: u32,
    limit: u32,
) -> SearchSql {
    build_with(
        &[&crate::corpus::LIVE_ITEM],
        None,
        false,
        filters,
        per_group,
        limit,
        KindCut::Limit,
        Matching::Picked,
        Some((ids, ranks)),
    )
}

/// How a statement's words are matched and ranked.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Matching {
    /// As typed: every word, the last as a prefix while it is being typed,
    /// ranked by cover density ([`search_sql`]).
    Words,
    /// [`Matching::Words`] under one plan a connection: `q` materialized
    /// ([`kept_search_sql`]).
    Kept,
    /// A word many rows hold: its names, and each kind's newest rows whose
    /// text holds it, `walk` rows of a kind looked through at most, or every
    /// row of a kind that holds no more than `whole` ([`broad_sql`]).
    Broad { names: Names, walk: u32, whole: u32 },
    /// A word's first characters, one to three, by the names that hold a
    /// word beginning with them, the mirror's read off `sync.item_initial`
    /// ([`letter_sql`]).
    Letter,
    /// [`Matching::Letter`] for the Docs search's one character
    /// ([`page_letter_sql`]): every name of the mirror that holds a word
    /// beginning with it is kept, so a kind's total is counted, and the
    /// query's fields (a space) are asked of each name's item.
    Pages,
    /// [`Matching::Letter`] with the mirror's names matched and their leads
    /// worked out row by row ([`letter_sql_unstored`]).
    #[cfg_attr(not(any(test, feature = "test-util")), allow(dead_code))]
    LetterUnstored,
    /// The rows the picker chose, each by its key with the rank it gave
    /// ([`picked_sql`]): no words, ranked by those ranks.
    Picked,
}

/// How the statement keeps each kind's best `per_group` rows (`top`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum KindCut {
    /// An ordered read of each kind's matches that stops at its last row:
    /// for each kind `totals` counted, `order by ... limit per_group`, which
    /// the server answers with a bounded heap over that kind's matches.
    ///
    /// The same rows as [`KindCut::Window`] keeps: a kind's first
    /// `per_group` under one total order, which ends in the row's id.
    Limit,
    /// `row_number() over (partition by kind order by ...)` over every match
    /// and `rn <= per_group`: one sort of the whole match set by kind and
    /// rank to keep ten rows a kind. 34 ms of a common word's 106 on a
    /// mirror of 39,770 items, where the word matched 22,394 (2026-11-12);
    /// the bounded heaps take 5.
    #[cfg_attr(not(any(test, feature = "test-util")), allow(dead_code))]
    Window,
}

/// The typed words as the statement reads them, the CTE `q` ending in `,\n`:
/// the query (`tsq`), with `whole` and `words` beside it for the rank and
/// the names. `raw` is the placeholder of what was typed.
///
/// Computed ONCE, as a FROM item, and never bound as a tsquery (roadmap §4
/// gotcha 2): the match, the rank and the headline all read this one value.
///
/// `kept` says the statement runs under a plan made without the typed words
/// ([`fetch_kept`]): `q` is then **materialized**, one row read by every
/// stage. Not materialized, the planner inlines it, which under a plan made
/// for the words folds it to a constant ([`search_sql`]'s way, and what its
/// estimates are read from) and under a kept plan parses the words again
/// for every row.
fn typed_words(raw: &str, prefix_last: bool, kept: bool) -> String {
    let mut sql = String::from(if kept {
        "q as materialized (\n  select "
    } else {
        "q as not materialized (\n  select "
    });
    if prefix_last {
        // What makes the box answer while the word is still being typed:
        // the last word a prefix (`sync.typed_query`, migration `0117`,
        // which appends ':*' to the text of `websearch_to_tsquery`'s
        // output, as this builder did before). Two guards. A query of
        // nothing but stopwords is null, where ':*' on its own is a syntax
        // error. And ':*' binds only to a quoted lexeme: a negated phrase
        // followed by a word Postgres drops (a stopword, `or`, a lone `-`)
        // ends its text in `)` whatever the parser saw typed last (#1971),
        // so such text is matched whole. That makes `tsq` and `whole` the
        // same tsquery, which `RANK_WHOLE` ranks by.
        let _ = writeln!(sql, "sync.typed_query({raw}, true) as tsq,");
        // The same words with none of them a prefix: what a row is ranked
        // by when it holds the last word whole (`RANK_WHOLE`).
        sql.push_str("         t.tsq as whole,\n");
    } else {
        sql.push_str("t.tsq as tsq,\n");
    }
    if kept {
        // Whether the query leaves no word out: its text holds no `!`, the
        // one way a tsquery writes a word left out. A row its names match
        // is then matched by its whole vector too, which holds every name's
        // lexemes and places, so a read of the names need not ask
        // (`broad_sql`'s newest names).
        sql.push_str("         position('!' in t.tsq::text) = 0 as plain,\n");
    }
    // The typed words as `to_tsvector` lexes a name, sorted and distinct,
    // for `NAMED`: one array per search, compared against each match. It
    // must lex exactly as `NAMED` does, or no row is ever named.
    let _ = writeln!(
        sql,
        "         tsvector_to_array(to_tsvector('english', {raw})) as words"
    );
    let _ = writeln!(
        sql,
        "    from (select sync.typed_query({raw}, false) as tsq) t\n),"
    );
    sql
}

/// [`search_sql`], cutting each kind as `cut` says and matching as
/// `matching` does: the one builder behind the launcher's statements.
#[allow(clippy::too_many_arguments)]
fn build_search_sql(
    corpora: &[&Corpus],
    text: Option<&str>,
    prefix_last: bool,
    filters: &EffectiveFilters,
    per_group: u32,
    limit: u32,
    cut: KindCut,
    matching: Matching,
) -> SearchSql {
    build_with(
        corpora,
        text,
        prefix_last,
        filters,
        per_group,
        limit,
        cut,
        matching,
        None,
    )
}

/// [`build_search_sql`], reading `picks` (ids and ranks) where `matching` is
/// [`Matching::Picked`].
#[allow(clippy::too_many_arguments)]
fn build_with(
    corpora: &[&Corpus],
    text: Option<&str>,
    prefix_last: bool,
    filters: &EffectiveFilters,
    per_group: u32,
    limit: u32,
    cut: KindCut,
    matching: Matching,
    picks: Option<(&[String], &[f32])>,
) -> SearchSql {
    let mut builder = Builder::default();
    // The picker's rows, bound first: the `picks` stage is the statement's
    // first to read anything.
    let picks = picks
        .filter(|_| matching == Matching::Picked)
        .map(|(ids, ranks)| {
            (
                builder.param(Bind::Texts(ids.to_vec())),
                builder.param(Bind::Reals(ranks.to_vec())),
            )
        });
    let by_letter = matches!(
        matching,
        Matching::Letter | Matching::Pages | Matching::LetterUnstored
    );
    let off_the_names = matches!(matching, Matching::Letter | Matching::Pages);
    let broad = match matching {
        Matching::Broad { names, walk, whole } => Some((names, walk, whole)),
        _ => None,
    };

    // Binds are allocated in the order their placeholders first appear in the
    // statement below. That is not cosmetic: it is what keeps `$1..$n` dense
    // and in order, which `placeholders_are_numbered_in_bind_order` pins.
    let tsquery = text.map(|raw| builder.param(Bind::Text(raw.to_owned())));
    // How far a word many rows hold walks a kind (`broad_sql`): every row of
    // a kind that holds no more than `whole`, else `walk` of its newest.
    // Read first of all, by `walk_bound`. A walk reads the names where they
    // are many, and under *Everything* the text.
    let walking = broad.filter(|(names, _, _)| !filters.titles || *names == Names::Newest);
    let whole = walking.map(|(_, _, whole)| builder.param(Bind::I64(i64::from(whole.max(1)))));
    let walk = walking.map(|(_, walk, _)| builder.param(Bind::I64(i64::from(walk.max(1)))));
    // The text is walked under *Everything* alone.
    let text_walks = broad.is_some() && !filters.titles;
    let mut bound = bind_filters(&mut builder, filters);
    // The kinds matched by their names alone (D13), where words are matched
    // and the statement reads more than names: last of the filters, as
    // [`corpus_predicates`] reads it last. The names' walk reads a limit
    // before them, and a statement without it the filters first.
    let names_only = |builder: &mut Builder| {
        (text.is_some() && !by_letter && !filters.names_only_kinds.is_empty())
            .then(|| builder.param(Bind::Texts(filters.names_only_kinds.clone())))
    };
    let per_group = if matches!(broad, Some((Names::Newest, _, _))) {
        let per_group = builder.param(Bind::I64(i64::from(per_group)));
        bound.names_only = names_only(&mut builder);
        per_group
    } else {
        bound.names_only = names_only(&mut builder);
        builder.param(Bind::I64(i64::from(per_group)))
    };
    let limit = builder.param(Bind::I64(i64::from(limit)));
    let headline_opts = (text.is_some() && filters.headline)
        .then(|| builder.param(Bind::Text(crate::snippet::headline_options())));
    // Every row's path line reads the parent its kind declares (#596), so the
    // declarations are bound for every search -- once: an `under:` query has
    // already bound them, and the detail stage reads that same placeholder.
    let path_declarations = match &bound.declarations {
        Some(declarations) => declarations.clone(),
        None => builder.param(Bind::Json(filters.declarations.as_param())),
    };

    // `letter_kinds` walks the stored characters' index a kind at a time,
    // and so does a broad word's `kinds`.
    let mut sql = String::from(if off_the_names || walk.is_some() {
        "with recursive\n"
    } else {
        "with\n"
    });
    if let Some((ids, ranks)) = &picks {
        let _ = writeln!(
            sql,
            "picks as (\n  select x.entity_id, x.rank from unnest({ids}::text[], {ranks}::real[]) x(entity_id, rank)\n),"
        );
    }

    // The word the typed characters lex to (`letter_sql`): the `english`
    // lexeme, as the words' statement reads them, and the `simple` one where
    // `english` drops a stop word. One expression of the bind, so the index
    // reads below compare against a value and join nothing.
    let letter = match &tsquery {
        Some(raw) if by_letter => format!(
            "coalesce((tsvector_to_array(to_tsvector('english', {raw})))[1], \
             (tsvector_to_array(to_tsvector('simple', {raw})))[1])"
        ),
        _ => String::new(),
    };

    if by_letter {
        let _ = writeln!(
            sql,
            "q as not materialized (\n  select t.c as c, (quote_literal(t.c) || ':*')::tsquery as tsq, array[t.c] as words\n    from (select {letter} as c) t\n   where t.c is not null\n),"
        );
    } else if let Some(tsquery) = &tsquery {
        sql.push_str(&typed_words(
            tsquery,
            prefix_last,
            matches!(matching, Matching::Kept | Matching::Broad { .. }),
        ));
    }

    // A ticket key's declared paths, resolved once for the statement (#811),
    // and what `reach:` reaches, walked once for every corpus (#1653).
    sql.push_str(&field_paths(&bound));
    sql.push_str(&reaches(&bound));

    // One narrow row per match. MATERIALIZED because `totals` and `top` both
    // read it and the scan must happen once.
    // Where the mirror's detail branch is, for a corpus whose matches are
    // mirror rows (`Corpus::drawn_as_mirror`, #2431).
    let mirror = corpora
        .iter()
        // By relation: a `const` has no one address, so `ptr::eq` misses.
        .position(|corpus| corpus.relation == crate::corpus::LIVE_ITEM.relation);
    let drawn_by = |index: usize, corpus: &Corpus| match mirror {
        Some(mirror) if corpus.drawn_as_mirror => mirror,
        _ => index,
    };

    // The kinds that hold the typed characters, in the stored characters'
    // index: its first entry, then the first past each kind found (a loose
    // scan: one probe a kind, where a `distinct` reads every entry).
    if off_the_names && mirror.is_some() {
        let _ = writeln!(
            sql,
            "letter_kinds as (\n  (select sx.kind from sync.item_initial sx\n    where sx.initial = {letter}\n    order by sx.kind limit 1)\n  union all\n  select (select sx.kind from sync.item_initial sx\n           where sx.initial = {letter} and sx.kind > lk.kind\n           order by sx.kind limit 1)\n    from letter_kinds lk\n   where lk.kind is not null\n),"
        );
    }

    // A word many rows hold (`broad_sql`): the mirror's rows are read before
    // `m`, the names off the names' index where they are few and off each
    // kind's newest rows where they are many, and the text's off each kind's
    // newest rows.
    if let (Some((names, _, _)), Some(_)) = (broad, mirror) {
        let matched = &crate::corpus::LIVE_ITEM_MATCH;
        let walked = &crate::corpus::LIVE_ITEM_WALKED;
        let rank = if prefix_last {
            RANK_WHOLE.replace("{fts}", matched.fts)
        } else {
            format!("ts_rank_cd({}, q.tsq)", matched.fts)
        };
        let named = matched.named.unwrap_or("false");
        let answered = answered_kind(matched, &bound);
        // What *Titles* matches, whatever the scope: the names.
        let scope = bound.titles;
        bound.titles = true;
        let named_by = corpus_predicates(matched, Some("q.tsq"), &bound).join("\n     and ");
        bound.titles = scope;
        // The kinds a walk looks through: those the query does not leave out.
        let mut walked_kinds = vec!["k.kind is not null".to_owned()];
        if let Some(hidden) = &bound.hidden {
            walked_kinds.push(format!("k.kind <> all({hidden})"));
        }
        if let Some(asked) = &bound.kinds {
            walked_kinds.push(format!("k.kind = any({asked})"));
        }
        if let (Some(walk), Some(whole)) = (&walk, &whole) {
            // The kinds the mirror holds, off the empty start's index: its
            // first entry, then the first past each kind found (a loose
            // scan, as `letter_kinds` is).
            sql.push_str(concat!(
                "kinds as (\n",
                "  (select ii.kind from sync.item_initial ii\n",
                "    where ii.initial = ''\n",
                "    order by ii.kind limit 1)\n",
                "  union all\n",
                "  select (select ii.kind from sync.item_initial ii\n",
                "           where ii.initial = '' and ii.kind > k.kind\n",
                "           order by ii.kind limit 1)\n",
                "    from kinds k\n",
                "   where k.kind is not null\n",
                "),\n",
            ));
            // How far a kind is walked: `walk` rows, or to its end where it
            // holds no more than `whole` (`broad_sql`), so a small kind the
            // word is rare in is never asked of the word's index.
            let _ = writeln!(
                sql,
                "{WALK_BOUND} as (\n  select k.kind, case when (select ii.entity_id from sync.item_initial ii\n                               where ii.initial = '' and ii.kind = k.kind and ii.leads\n                               order by ii.item_updated_at desc nulls last, ii.entity_id\n                              offset {whole} limit 1) is null\n                         then {whole} + 1 else {walk} end as bound\n    from kinds k\n   where k.kind is not null\n),"
            );
        }
        match names {
            // Every row the word names, ranked.
            Names::Ranked => {
                let _ = writeln!(
                    sql,
                    "names as materialized (\n  select {} as entity_id, {answered} as kind, {} as raw, {rank} as rank, {named} as named,\n         {} as item_updated_at\n    from {} cross join q\n   where {named_by}\n),",
                    matched.entity_id, matched.kind, matched.updated_at, matched.relation,
                );
            }
            // Each kind's newest rows the word names, with no rank: each
            // kind walked newest first until it holds `per_group` of them
            // (`name_walk`), and a kind the walk ran out of rows in asked of
            // the names' index instead (`names_late`). Where the query
            // leaves no word out (`q.plain`) the whole vector is not read.
            Names::Newest => {
                let agreement = format!("coalesce({} @@ q.tsq, false)", walked.fts);
                let mut tested = vec![
                    format!("{} = x.entity_id", walked.entity_id),
                    format!(
                        "coalesce({} @@ q.tsq, false)",
                        walked.title_fts.unwrap_or(walked.fts)
                    ),
                    format!("(q.plain or {agreement})"),
                ];
                tested.extend(corpus_predicates(walked, None, &bound));
                sql.push_str(&walk_cte(
                    "name_walk",
                    walked,
                    &answered_as("k.kind", &bound),
                    &tested,
                    &walked_kinds,
                    &per_group,
                ));
                let late_agreement = format!("coalesce({} @@ q.tsq, false)", matched.fts);
                let late =
                    named_by.replace(&late_agreement, &format!("(q.plain or {late_agreement})"));
                let _ = writeln!(
                    sql,
                    "{}\nnames as materialized (\n  select t.entity_id as entity_id, {} as kind, t.raw as raw, 1::real as rank, false as named,\n         t.item_updated_at as item_updated_at\n    from (select w.entity_id, w.raw, w.item_updated_at from name_walk w\n           where w.hit and w.raw not in (select sp.kind from name_walk_sparse sp)\n          union all\n          select l.entity_id, l.raw, l.item_updated_at from name_walk_late l) t\n),",
                    late_cte("name_walk", matched, &late, &per_group),
                    answered_as("t.raw", &bound),
                );
            }
        }
        if text_walks {
            // A row the walk tests: live, within the query's sources and
            // dates, its text holding the word and no name of it doing so
            // (a name is in `names`). Each half of the match is wrapped, so
            // no index answers it: the walk is the read.
            let mut tested = vec![
                format!("{} = x.entity_id", walked.entity_id),
                format!("coalesce({} @@ q.tsq, false)", walked.fts),
                format!(
                    "not coalesce({} @@ q.tsq, false)",
                    walked.title_fts.unwrap_or(walked.fts)
                ),
            ];
            tested.extend(corpus_predicates(walked, None, &bound));
            let mut kinds = walked_kinds.clone();
            // No walk of a kind matched by its names alone (D13): its text
            // finds nothing.
            if let Some(names_only) = &bound.names_only {
                kinds.push(format!("k.kind <> all({names_only})"));
            }
            // No walk of a kind the names fill.
            sql.push_str(
                "named_kinds as materialized (select n.raw, count(*) as held from names n group by n.raw),\n",
            );
            kinds.push(format!(
                "coalesce((select nk.held from named_kinds nk where nk.raw = k.kind), 0) < {per_group}"
            ));
            sql.push_str(&walk_cte(
                "walk",
                walked,
                &answered_as("k.kind", &bound),
                &tested,
                &kinds,
                &per_group,
            ));
            // The kinds the walk ran out of rows to look through before it
            // found their ten: asked of the index instead, which lists the
            // word's every row once, whatever its kind. No such kind, no
            // read.
            let mut late = corpus_predicates(matched, Some("q.tsq"), &bound);
            late.push(format!(
                "not coalesce({} @@ q.tsq, false)",
                matched.title_fts.unwrap_or(matched.fts)
            ));
            sql.push_str(&late_cte(
                "walk",
                matched,
                &late.join("\n        and "),
                &per_group,
            ));
            sql.push('\n');
        }
    }

    let mut narrowly = false;
    sql.push_str("m as materialized (\n");
    let mut first = true;
    for (index, corpus) in corpora.iter().enumerate() {
        // With no word every row of such a corpus is one the mirror's branch
        // gives too (`Corpus::drawn_as_mirror`, #3166).
        if text.is_none() && mirror.is_some() && corpus.drawn_as_mirror {
            continue;
        }
        if !first {
            sql.push_str("  union all\n");
        }
        first = false;
        if broad.is_some() && Some(index) == mirror {
            narrowly = true;
            let _ = writeln!(
                sql,
                "  select n.entity_id as entity_id, n.kind as kind, n.rank as rank, n.named as named,\n         n.item_updated_at as item_updated_at, {} as corpus\n    from names n",
                drawn_by(index, corpus),
            );
            if text_walks {
                // The text's rows, not ranked: the walk's for a kind it
                // filled or read to its end, the index's for the others.
                let _ = writeln!(
                    sql,
                    "  union all\n  select t.entity_id as entity_id, {} as kind, 0::real as rank, false as named,\n         t.item_updated_at as item_updated_at, {} as corpus\n    from (select w.entity_id, w.raw, w.item_updated_at from walk w\n           where w.hit and w.raw not in (select sp.kind from walk_sparse sp)\n          union all\n          select l.entity_id, l.raw, l.item_updated_at from walk_late l) t",
                    answered_as("t.raw", &bound),
                    drawn_by(index, corpus),
                );
            }
            continue;
        }
        if picks.is_some() {
            // The picker's rows, each read by its key: live, and within the
            // query's filters, every one of which this corpus's own row
            // answers.
            if Some(index) == mirror {
                let picked = &crate::corpus::LIVE_ITEM_PICKED;
                let predicates = corpus_predicates(picked, None, &bound);
                let _ = writeln!(
                    sql,
                    "  select {} as entity_id, {} as kind, x.rank as rank, false as named,\n         {} as item_updated_at, {} as corpus\n    from picks x\n    join {} on {} = x.entity_id{}\n   where {}",
                    picked.entity_id,
                    answered_kind(picked, &bound),
                    picked.updated_at,
                    drawn_by(index, corpus),
                    picked.relation,
                    picked.entity_id,
                    walk_probe(picked, &bound),
                    predicates.join("\n     and "),
                );
            }
            continue;
        }
        if off_the_names && Some(index) == mirror {
            // Each kind's first rows in the index's order, and no more: the
            // read stops at a kind's `per_group`th live row. A kind the query
            // leaves out is not walked at all. The Docs search's every name
            // (`Matching::Pages`), so its kind's total is theirs.
            let stored = &crate::corpus::LIVE_ITEM_INITIAL;
            let mut predicates = vec![
                format!("sx.initial = {letter}"),
                "sx.kind = lk.kind".to_owned(),
            ];
            // A field (the Docs search's space, `project:`) is the item's,
            // which the stored characters do not hold: asked of the name's
            // own row, with the fragments every other read of the mirror's
            // fields asks, and not of the stored row, which would answer
            // every field with *no such field*.
            let asked = std::mem::take(&mut bound.fields);
            predicates.extend(corpus_predicates(stored, None, &bound));
            bound.fields = asked;
            let fields = field_predicates(&crate::corpus::LIVE_ITEM, &bound);
            if !fields.is_empty() {
                predicates.push(format!(
                    "exists (select 1 from sync.item i{WALK_PROBE_OF_I}\n                                  where i.entity_id = sx.entity_id\n                                    and {})",
                    fields.join("\n                                    and ")
                ));
            }
            let kept = if matching == Matching::Pages {
                String::new()
            } else {
                format!("\n                        limit {per_group}")
            };
            let mut kinds = vec!["lk.kind is not null".to_owned()];
            if let Some(hidden) = &bound.hidden {
                kinds.push(format!("lk.kind <> all({hidden})"));
            }
            if let Some(asked) = &bound.kinds {
                kinds.push(format!("lk.kind = any({asked})"));
            }
            let _ = writeln!(
                sql,
                "  select t.entity_id as entity_id, {} as kind, t.rank as rank, false as named,\n         t.item_updated_at as item_updated_at, {} as corpus\n    from letter_kinds lk\n   cross join lateral (select sx.entity_id as entity_id, sx.kind as kind,\n                              sx.leads::int::real as rank, sx.item_updated_at as item_updated_at\n                         from {}\n                        where {}\n                        order by sx.leads desc, sx.item_updated_at desc nulls last, sx.entity_id{kept}) t\n   where {}",
                answered_as("t.kind", &bound),
                drawn_by(index, corpus),
                stored.relation,
                predicates.join("\n                          and "),
                kinds.join(" and "),
            );
            continue;
        }
        // The rows of this corpus, matched through its narrower relation
        // where the query asks nothing that relation does not hold
        // (`Corpus::matched`), and the mirror's off its own rows where there
        // is no word; the page's rows are drawn from `corpus` below.
        let corpus: &Corpus = match corpus.matched {
            _ if text.is_none() && Some(index) == mirror => &crate::corpus::LIVE_ITEM_BROWSED,
            Some(narrower)
                if text.is_some() && !by_letter && matched_narrowly(&bound, narrower) =>
            {
                narrowly = true;
                narrower
            }
            _ => corpus,
        };
        let rank = match (text.is_some(), prefix_last) {
            // A word's first characters: whether a name of the row begins
            // with them. The mirror's rows as the stored characters are
            // written (`sync.name_prefixes`), another corpus's by its first
            // lexeme.
            _ if by_letter && Some(index) == mirror => LEADS_UNSTORED.to_owned(),
            _ if by_letter => LEADS.replace("{fts}", corpus.fts),
            // A pipeline a broad word's run log found is a row the text
            // found: not ranked, after the names.
            _ if broad.is_some() && corpus.drawn_as_mirror => "0::real".to_owned(),
            (true, true) => RANK_WHOLE.replace("{fts}", corpus.fts),
            (true, false) => format!("ts_rank_cd({}, q.tsq)", corpus.fts),
            (false, _) => "0::real".to_owned(),
        };
        // What a corpus stores (#1650) it is not lexed for, per match.
        let named = match (text, corpus.named) {
            // A word's first characters order by their leads and the date
            // alone.
            _ if by_letter => "false".to_owned(),
            (None, _) => "false".to_owned(),
            (Some(_), Some(stored)) => stored.to_owned(),
            (Some(_), None) => NAMED.replace("{title}", corpus.title),
        };
        let _ = writeln!(
            sql,
            "  select {} as entity_id, {} as kind, {rank} as rank, {named} as named,\n         {} as item_updated_at, {} as corpus",
            corpus.entity_id,
            answered_kind(corpus, &bound),
            corpus.updated_at,
            drawn_by(index, corpus)
        );
        let _ = write!(sql, "    from {}", corpus.relation);
        if text.is_some() {
            sql.push_str(" cross join q");
        }
        sql.push_str(&walk_probe(corpus, &bound));
        sql.push('\n');

        let predicates = corpus_predicates(corpus, text.is_some().then_some("q.tsq"), &bound);
        if !predicates.is_empty() {
            let _ = writeln!(sql, "   where {}", predicates.join("\n     and "));
        }
    }
    sql.push_str("),\n");

    // The true per-kind count, over every match rather than over the page;
    // for a word many rows hold, the rows the answer holds of the kind,
    // since its matches are not read to be counted.
    if broad.is_some() {
        let _ = writeln!(
            sql,
            "totals as (select kind, least(count(*), {per_group}) as kind_total from m group by kind),"
        );
    } else {
        sql.push_str("totals as (select kind, count(*) as kind_total from m group by kind),\n");
    }

    // One ordering, spelled three times with different qualifiers: within the
    // kind (window), across the page, and across the joined result. They must
    // agree, or the row a group header counts is not the row it shows.
    let ranked = text.is_some() || picks.is_some();
    let ordering = order_by("", ranked, false);

    // One kind cannot flood the box (`top`), and the whole answer is bounded
    // (limit) before anything expensive touches it.
    match cut {
        KindCut::Limit => {
            let within = order_by("m.", ranked, false);
            let _ = writeln!(
                sql,
                "top as (\n  select t.* from totals k\n   cross join lateral (select m.* from m where m.kind = k.kind\n                        order by {within}\n                        limit {per_group}) t\n),"
            );
            // The page is dealt a row a kind at a time: every kind's first
            // row, then every kind's second, up to `limit`. What was typed
            // says nothing of which kind is meant, and a rank says nothing
            // across kinds: a page's body is long and a repository's
            // description short, so the best forty of all were tickets and
            // pages, and a repository named what was typed was not drawn
            // (`payout`, `ledger`; the long-words pass, 2026-11-16). For a
            // word's first characters since the one-letter pass, where the
            // newest of all were the kinds that change most.
            let _ = writeln!(
                sql,
                "picked as (\n  select * from (select top.*, row_number() over (partition by top.kind order by {ordering}) as nth\n                   from top) dealt\n   order by dealt.nth, {ordering}\n   limit {limit}\n),"
            );
        }
        KindCut::Window => {
            let _ = writeln!(
                sql,
                "top as (\n  select m.*, row_number() over (partition by m.kind order by {}) as rn\n    from m\n),",
                order_by("m.", ranked, false)
            );
            // Dealt as `KindCut::Limit` deals: `rn` is the row's place in
            // its kind.
            let _ = writeln!(
                sql,
                "picked as (\n  select * from top where rn <= {per_group}\n   order by rn, {ordering}\n   limit {limit}\n),"
            );
        }
    }

    // Titles and excerpts, on the rows that survived and no others.
    sql.push_str("detail as (\n");
    let mut first = true;
    for (index, corpus) in corpora.iter().enumerate() {
        if drawn_by(index, corpus) != index {
            continue;
        }
        if !first {
            sql.push_str("  union all\n");
        }
        first = false;
        let snippet = match &headline_opts {
            Some(opts) => format!(
                "ts_headline('english', {}, q.tsq, {opts})",
                corpus.headline_text
            ),
            None => "null::text".to_owned(),
        };
        // The text excerpts are read from (#2431): only under *Everything*
        // with words, and only for the page, as the headline.
        let (excerpt, excerpt_line) = if filters.excerpts && text.is_some() {
            // *Build logs* cleared (D13): a pipeline quotes its body, and no
            // run log is read.
            if filters.no_logs && corpus.excerpt == crate::corpus::LIVE_ITEM.excerpt {
                (crate::corpus::LIVE_ITEM_BODY, "null::bigint")
            } else {
                (corpus.excerpt, corpus.excerpt_line)
            }
        } else {
            ("null::text", "null::bigint")
        };
        let _ = writeln!(
            sql,
            "  select p.kind as kind, p.entity_id as entity_id, p.rank as rank, p.named as named,\n         p.item_updated_at as item_updated_at,\n         {} as source_id, {} as title, {} as synced_at,\n         {} as path, {} as state, {} as cell,\n         {snippet} as snippet,\n         {excerpt} as excerpt_text, {excerpt_line} as excerpt_line",
            corpus.source_id,
            corpus.title,
            corpus.synced_at,
            corpus.path,
            corpus.state,
            corpus.cell
        );
        let _ = write!(sql, "    from picked p\n    join {}", corpus.relation);
        let _ = write!(sql, " on {} = p.entity_id", corpus.entity_id);
        if let Some(scope) = corpus.scope {
            let _ = write!(sql, " and {scope}");
        }
        sql.push('\n');
        // `pd` is the one row a corpus's `path` reads the declarations from,
        // as `ud` is for `under:` -- so the expression stays a `&'static str`
        // and the declarations stay a bind.
        let _ = writeln!(
            sql,
            "    cross join (select {path_declarations}::jsonb as d) pd"
        );
        // `q` is read here by the headline and by nothing else.
        if headline_opts.is_some() {
            sql.push_str("    cross join q\n");
        }
        // The discriminator, so two corpora that happen to share an entity id
        // cannot cross-join into each other's detail rows.
        let _ = writeln!(sql, "   where p.corpus = {index}");
    }
    sql.push_str(")\n");

    // A kind the limit cut has no detail row, so every `d.` column here is
    // null for it -- `nulls last` keeps those group headers at the end of
    // their kind rather than at the front of it.
    let _ = write!(
        sql,
        "select t.kind as group_kind, t.kind_total as kind_total,\n       d.entity_id as entity_id, d.source_id as source_id, d.title as title,\n       d.item_updated_at as updated_at, d.synced_at as synced_at,\n       d.path as path, d.state as state, d.cell as cell,\n       d.rank as rank, d.snippet as snippet,\n       d.excerpt_text as excerpt_text, d.excerpt_line as excerpt_line\n  from totals t\n  left join detail d on d.kind = t.kind\n order by t.kind, {}",
        order_by("d.", ranked, true)
    );

    SearchSql {
        sql,
        binds: builder.binds,
        narrowly,
    }
}

/// Every live mirror id a query admits, uncapped and unranked (#810): the
/// Tickets view's server-side filter, which narrows a board rather than
/// filling a launcher page.
///
/// The grammar's keys match through [`corpus_predicates`], the predicates
/// [`search_sql`] uses, so a key means the same in the view and the launcher.
/// **The words do not**: the launcher ranks full-text matches over the title
/// and the body, and this keeps a row when every word appears, as a
/// substring ignoring case, in its key (the entity id past its namespace, so
/// `jira` is not a word of every Jira ticket), title, declared assignee or the names
/// of its declared parents (a Jira ticket's epic) -- R-2.3's rule and
/// prototype-6's *Filter by key, summary, epic or person*, which the view
/// marks. `alternatives` are [`query::word_alternatives`](crate::query::word_alternatives):
/// a row is kept when it holds every word of one alternative and none it
/// leaves out (#1889); none is no word filter.
#[must_use]
pub fn ids_sql(alternatives: &[WordAlternative], filters: &EffectiveFilters) -> SearchSql {
    let mut builder = Builder::default();
    let sql = ids_body(
        &mut builder,
        &crate::corpus::LIVE_ITEM,
        alternatives,
        filters,
    );
    SearchSql {
        sql,
        binds: builder.binds,
        narrowly: false,
    }
}

/// [`ids_sql`] with each ticket key read row by row, as the keys read before
/// they were asked as sets (`corpus::LIVE_ITEM_PROBED`): the reference
/// `tests/it/ticket_key_sets.rs` compares [`ids_sql`]'s answers to.
#[cfg(any(test, feature = "test-util"))]
#[must_use]
pub fn ids_sql_probed(alternatives: &[WordAlternative], filters: &EffectiveFilters) -> SearchSql {
    let mut builder = Builder::default();
    let sql = ids_body(
        &mut builder,
        &crate::corpus::LIVE_ITEM_PROBED,
        alternatives,
        filters,
    );
    SearchSql {
        sql,
        binds: builder.binds,
        narrowly: false,
    }
}

/// What a query narrows a scan of the mirror's rows by: the pieces
/// [`ids_sql`] reads the ids with and [`board_sql`] puts in a board's own
/// scan. The row is `i`, a `sync.item` row, and with words `crd`, its stored
/// card under the declarations `cards` binds.
struct Narrow {
    /// The CTEs the predicates read, each ending in `,\n`: a ticket key's
    /// ([`field_paths`]) and `reach:`'s ([`reaches`]).
    ctes: String,
    /// What the predicates read beside `i`: `pd`, the declarations, with
    /// words, and `o`, the row's id for a walk's probe ([`WALK_PROBE_OF_I`]),
    /// with words or a ticket key.
    joins: String,
    /// The predicates, every one of which the row must meet.
    predicates: Vec<String>,
    /// With words or a key a card answers (`Corpus::fields_carded`), the
    /// placeholder of the declarations whose stored card they read as `crd`
    /// (`knobas_core::card_join!`).
    cards: Option<String>,
}

/// [`Narrow`] of a query over `corpus`, its placeholders allocated on
/// `builder` in the order [`ids_sql`]'s statement reads them: the keys and
/// dimensions ([`bind_filters`]), the words' declarations, then each word.
fn narrow(
    builder: &mut Builder,
    corpus: &Corpus,
    alternatives: &[WordAlternative],
    filters: &EffectiveFilters,
) -> Narrow {
    let mut bound = bind_filters(builder, filters);
    // The row's card is joined for the words, and for a key it answers.
    let card_key = bound.fields.iter().any(|field| {
        corpus
            .fields_carded
            .iter()
            .any(|(key, _)| *key == field.key)
    });
    let words = !alternatives.is_empty();
    let cards = (words || card_key).then(|| match &bound.declarations {
        Some(declarations) => declarations.clone(),
        None => builder.declarations(filters),
    });
    bound.carded = cards.is_some();
    let mut ctes = field_paths(&bound);
    ctes.push_str(&reaches(&bound));
    let mut predicates = corpus_predicates(corpus, None, &bound);
    let mut joins = String::new();
    if let (true, Some(declarations)) = (words, &cards) {
        let _ = write!(joins, " cross join (select {declarations}::jsonb as d) pd");
        predicates.push(words_predicate(builder, alternatives));
    }
    // `o.eid`: the row's id, for the walks' primary-key probes
    // (`WALKED_ASSIGNEE`, a ticket key's `corpus::walked!`), which rebind `i`.
    if words || !bound.fields.is_empty() {
        joins.push_str(WALK_PROBE_OF_I);
    }
    Narrow {
        ctes,
        joins,
        predicates,
        cards,
    }
}

/// [`narrow`] over a statement that reads the cards alone
/// (`knobas_core::mini_board::CardsStatement::carded`): the row `i` is a
/// ticket's card's (`corpus::LIVE_ITEM_CARD`) and `crd` its card, so the keys
/// read the card ([`crate::corpus::LIVE_ITEM_FIELDS_CARD_ONLY`]) and the words
/// its stored words ([`row_holds_word_carded`]), and nothing walks a payload:
/// no join beside `i`, and of a ticket key's CTEs only `fdecl`, which `has:`
/// reads. Placeholders in [`narrow`]'s order, less the words' declarations,
/// which nothing reads here.
fn narrow_carded(
    builder: &mut Builder,
    alternatives: &[WordAlternative],
    filters: &EffectiveFilters,
) -> Narrow {
    let mut bound = bind_filters(builder, filters);
    bound.carded = true;
    let mut ctes = match (&bound.declarations, bound.fields.is_empty()) {
        (Some(declarations), false) => format!("fdecl as (select {declarations}::jsonb as d),\n"),
        _ => String::new(),
    };
    ctes.push_str(&reaches(&bound));
    let mut predicates = corpus_predicates(&crate::corpus::LIVE_ITEM_CARD, None, &bound);
    if !alternatives.is_empty() {
        predicates.push(words_predicate_with(
            builder,
            alternatives,
            row_holds_word_carded,
            row_holds_word_carded,
        ));
    }
    Narrow {
        ctes,
        joins: String::new(),
        predicates,
        cards: None,
    }
}

/// [`ids_sql`]'s statement, its placeholders allocated on `builder`, so that
/// several can share one statement ([`ids_counts_sql`]).
fn ids_body(
    builder: &mut Builder,
    corpus: &Corpus,
    alternatives: &[WordAlternative],
    filters: &EffectiveFilters,
) -> String {
    let narrow = narrow(builder, corpus, alternatives, filters);

    let mut sql = String::from("with\n");
    sql.push_str(&narrow.ctes);
    if let Some(declarations) = &narrow.cards {
        // The key each source's stored cards are read under (migration
        // `0075`, `knobas_core::card_keys!`), for the words' and the keys'
        // `crd`.
        let _ = writeln!(
            sql,
            "card_keys as materialized (select d.source_id, sync.card_key({declarations}::jsonb -> d.source_id) as k \
               from jsonb_object_keys(case when jsonb_typeof({declarations}::jsonb) = 'object' \
                                           then {declarations}::jsonb else '{{}}'::jsonb end) as d(source_id)),"
        );
    }
    // `with` needs at least one CTE; this one is free.
    sql.push_str("nothing as (select 1)\n");
    // The live mirror as the base table and two hashed exclusion sets, not
    // `sync.live_item`: this reads a whole kind, and on tables never analyzed
    // the view's join to `knobas.entity` was planned by how costly the
    // predicates looked. With `has:`'s walk estimated under about 44,000 the
    // planner rescanned every live entity once per match, 1.3 s for
    // `has:blocker`'s 5,000 tickets at 22,000 items (#1163, and #1161 before
    // it). The exclusion sets are the view's two filters (`0002`, `0012`).
    let _ = write!(
        sql,
        "select {} as entity_id from sync.item i{}",
        corpus.entity_id, narrow.joins
    );
    if narrow.cards.is_some() {
        // `crd`: the row's stored card under those declarations, null where
        // it has none.
        sql.push_str(knobas_core::card_join!("crd", "i"));
    }
    sql.push('\n');
    let mut predicates = vec![knobas_core::live_by_exclusion!("i").to_owned()];
    predicates.extend(narrow.predicates);
    let _ = write!(sql, " where {}", predicates.join("\n   and "));
    sql
}

/// A ticket board's cards statement with a query's narrowing in its own scan
/// (the broad-keys pass, 2026-11-13): `statement`'s pieces
/// (`knobas_core::mini_board::CardsStatement`) with [`ids_sql`]'s CTEs, joins
/// and predicates between them, so the board ranks the rows the query keeps
/// in the scan that reads them. `binds` are the statement's own `$1` to
/// `$7`; the query's follow.
///
/// **The rows [`ids_sql`]'s ids would give the statement as `$1`.** Both
/// read `sync.item i` and test liveness the same way
/// (`knobas_core::live_by_exclusion!`), so a row kept here meets the board's
/// `where` and every predicate [`ids_sql`] keeps a row by: the same
/// predicates, from the same function ([`narrow`]), true where a `where`
/// would have kept the row.
///
/// **Only under the declarations the query was parsed with.** The words read
/// the row's stored card as `crd`, which in the statement is the card under
/// its own declarations (`$4`), and the keys read `$4` where they bound the
/// query's: the caller asks for this statement when the two are the same
/// declarations and for the ids when they are not
/// (`Narrowing`'s `CardsNarrowing`).
#[must_use]
pub(crate) fn board_sql(
    statement: knobas_core::mini_board::CardsStatement,
    binds: knobas_core::mini_board::CardsBinds<'_>,
    alternatives: &[WordAlternative],
    filters: &EffectiveFilters,
) -> SearchSql {
    let texts = |ids: Option<&[String]>| Bind::MaybeTexts(ids.map(<[String]>::to_vec));
    let text = |value: Option<&str>| Bind::MaybeText(value.map(str::to_owned));
    let mut builder = Builder {
        binds: vec![
            texts(binds.members),
            texts(binds.sources),
            text(binds.project),
            Bind::Json(binds.declared.clone()),
            Bind::MaybeI64(binds.per_column),
            text(binds.lanes),
            Bind::MaybeI64(binds.lanes_first),
        ],
        declarations: Some("$4".to_owned()),
    };
    // The page is `$8` only where the statement reads one: a first read's
    // statement is ux17's, and the narrowing's own binds follow from `$8`.
    if statement.paged {
        builder.binds.push(Bind::MaybeJson(binds.page.cloned()));
    }
    let narrow = if statement.carded {
        narrow_carded(&mut builder, alternatives, filters)
    } else {
        narrow(
            &mut builder,
            &crate::corpus::LIVE_ITEM,
            alternatives,
            filters,
        )
    };
    let mut sql = String::with_capacity(statement.whole.len() + narrow.ctes.len() + 4096);
    sql.push_str(statement.with);
    sql.push_str(&narrow.ctes);
    sql.push_str(statement.ctes);
    // The predicate as a column of the board's scan, and the rows it keeps
    // cut above it, behind `offset 0`: `CardsStatement` says why.
    sql.push_str("select x.entity_id, x.source_id, x.at, x.status, x.lane from (\n       ");
    sql.push_str(statement.select);
    let _ = write!(
        sql,
        ",\n              (({})) as keep",
        narrow.predicates.join(")\n               and (")
    );
    sql.push_str(statement.from);
    sql.push_str(&narrow.joins);
    sql.push_str(statement.filter);
    sql.push_str("\n       offset 0) x where x.keep");
    sql.push_str(statement.cut);
    SearchSql {
        sql,
        binds: builder.binds,
        narrowly: false,
    }
}

/// [`ids_sql`]'s word filter: the row meets one of `alternatives`, holding
/// every word it asks for and none it leaves out (#1889). An alternative's
/// first word binds on its own ([`row_holds_first_word`]), its other words
/// as one array and those it leaves out as another, each word as typed and
/// folded by the server's `lower()` ([`bind_lowered`], #1988). One with
/// neither admits every row, though `query::word_alternatives` never
/// returns one.
fn words_predicate(builder: &mut Builder, alternatives: &[WordAlternative]) -> String {
    words_predicate_with(builder, alternatives, row_holds_first_word, row_holds_word)
}

/// [`words_predicate`] with the tests of a row's first word and of each
/// other word it is handed: [`row_holds_first_word`] and [`row_holds_word`]
/// over the mirror's row, [`row_holds_word_carded`] for both over a card.
fn words_predicate_with(
    builder: &mut Builder,
    alternatives: &[WordAlternative],
    row_holds_first_word: fn(&str) -> String,
    row_holds_word: fn(&str) -> String,
) -> String {
    debug_assert!(!alternatives.is_empty(), "no alternative is no word filter");
    let predicates: Vec<String> = alternatives
        .iter()
        .map(|alternative| {
            let mut parts = Vec::new();
            if let Some((first, rest)) = alternative.holds.split_first() {
                let first = format!("lower({}::text)", builder.param(Bind::Text(first.clone())));
                parts.push(row_holds_first_word(&first));
                if !rest.is_empty() {
                    let holds_rest = bind_lowered(builder, rest);
                    parts.push(format!(
                        "not exists (select 1 from unnest({holds_rest}::text[]) w(word) where not ({}))",
                        row_holds_word("w.word")
                    ));
                }
            }
            if !alternative.lacks.is_empty() {
                let lacks_all = bind_lowered(builder, &alternative.lacks);
                parts.push(format!(
                    "not exists (select 1 from unnest({lacks_all}::text[]) w(word) where {})",
                    row_holds_word("w.word")
                ));
            }
            if parts.is_empty() {
                "true".to_owned()
            } else {
                parts.join(" and ")
            }
        })
        .collect();
    match predicates.as_slice() {
        [one] => one.clone(),
        many => format!("(({}))", many.join(")\n    or (")),
    }
}

/// The declared assignee of the row, walked: [`knobas_core::declared_string!`]
/// over the row's payload, read through its primary key (the scale pass,
/// 2026-11-10). In a probe, so the statement's own scan of the tickets reads
/// no payload and can be an index-only scan (`item_ticket_brief_idx`,
/// migration `0074`); it rebinds `i` to the same row, which is what the
/// payload macros read, and `o.eid` is the row's id from [`ids_body`].
const WALKED_ASSIGNEE: &str = concat!(
    "(select ",
    knobas_core::declared_string!("pd.d", "assignee"),
    " from sync.item i where i.entity_id = o.eid)"
);

/// The row's declared names of its parents hold `word` (`sync.item_parent`).
fn parents_hold(word: &str) -> String {
    format!(
        "exists (select 1 from sync.item_parent ip \
                 where ip.entity_id = i.entity_id and strpos(lower(ip.name), {word}) > 0)"
    )
}

/// Whether the row's stored card (`crd`, migration `0075`) holds `word`, a
/// lowered text expression: in its assignee, or in the names
/// `sync.item_parent` holds for the row, which the card keeps lowered and
/// joined by U+001F (`parent_text`). A word without that character matches
/// the joined names exactly where it matches one of them; one with it is
/// held to the names one by one ([`parents_hold`]). So the answer is
/// [`row_holds_word`]'s for the assignee and the parents, read once a row
/// from the card rather than from two tables (the scale pass, 2026-11-11).
fn card_holds(word: &str) -> String {
    format!(
        "(strpos(lower(coalesce(crd.assignee, '')), {word}) > 0 \
          or (coalesce(strpos(crd.parent_text, {word}), 0) > 0 \
              and (strpos({word}, chr(31)) = 0 or {})))",
        parents_hold(word)
    )
}

/// Whether the row holds `word`, a lowered text expression: in its key, its
/// title, its declared assignee or the names of its declared parents. The key
/// and the title first, each on its own, so a word either holds reads nothing
/// more (#897); the assignee, then the parents, only for a word they both
/// miss. No word holds a space, so this matches what the three joined by
/// spaces matched. The assignee is the stored one (`sync.item_field`,
/// #2184) where the database holds it for these declarations, one index
/// probe a row, and the payload's walk where it does not: walked, it was 400
/// of a typed word's 445 ms on 20,000 live Jira tickets (2026-11-10).
fn row_holds_word(word: &str) -> String {
    format!(
        "case when strpos(lower(substr(i.entity_id, strpos(i.entity_id, ':') + 1)), {word}) > 0 then true \
              when strpos(lower(i.title), {word}) > 0 then true \
              when crd.entity_id is not null then {} \
              when strpos(lower(coalesce({}, '')), {word}) > 0 then true \
              else {} end",
        card_holds(word),
        knobas_core::stored_string!(
            "pd.d",
            "assignee",
            "(select ",
            knobas_core::declared_string!("pd.d", "assignee"),
            " from sync.item i where i.entity_id = o.eid)"
        ),
        parents_hold(word)
    )
}

/// [`row_holds_word`] over a ticket's card (`crd`, read alone, migration
/// `0089`): the same answer, every row having its card. The key and the title
/// are one stored, lowered text (`crd.words`, the key, U+001F, the title), in
/// which a word without U+001F is found exactly where it is in one of them; a
/// word with one is tested against the two as [`row_holds_word`] tests them.
/// Then the card's assignee and parents ([`card_holds`]). On 23,176 tickets
/// the two `lower()`s a row were 4 to 5 ms of a letter's board.
fn row_holds_word_carded(word: &str) -> String {
    format!(
        "((case when strpos({word}, chr(31)) = 0 then strpos(crd.words, {word}) > 0 \
               else strpos(lower(substr(i.entity_id, strpos(i.entity_id, ':') + 1)), {word}) > 0 \
                    or strpos(lower(i.title), {word}) > 0 end) \
          or {})",
        card_holds(word)
    )
}

/// [`row_holds_word`] for an alternative's first word, `word` a bound
/// parameter: the same answer, with the stored assignee tested against the
/// set of stored assignees that hold the word, built once and hashed, rather
/// than probed row by row (the scale pass, 2026-11-10). Where the stored
/// declarations say no row is stored for the row's paths
/// ([`knobas_core::stored_under!`]) it walks, as the probe would have. On
/// 20,000 live Jira tickets the probe was 16,500 index lookups, about 40 of
/// a word's 90 ms. Only the first word: each word's set is a scan of the
/// stored assignees, and every row the first word misses is done with.
fn row_holds_first_word(word: &str) -> String {
    let paths = "(pd.d::jsonb #> array[i.source_id, i.kind, 'assignee'])";
    format!(
        "case when strpos(lower(substr(i.entity_id, strpos(i.entity_id, ':') + 1)), {word}) > 0 then true \
              when strpos(lower(i.title), {word}) > 0 then true \
              when crd.entity_id is not null then {card} \
              when {} then ((i.entity_id, {paths}) in (select f.entity_id, f.paths from sync.item_field f \
                    where f.field = 'assignee' and strpos(lower(coalesce(f.value, '')), {word}) > 0) \
                or {parents}) \
              when strpos(lower(coalesce({WALKED_ASSIGNEE}, '')), {word}) > 0 then true \
              else {parents} end",
        knobas_core::stored_under!(
            "assignee",
            "(pd.d::jsonb #> array[i.source_id, i.kind, 'assignee'])"
        ),
        parents = parents_hold(word),
        card = card_holds(word)
    )
}

/// How many rows [`ids_sql`] would answer with, as one `bigint` (#812): a
/// ticket view's count in the views pane, the same rows its board draws.
#[must_use]
pub fn ids_count_sql(alternatives: &[WordAlternative], filters: &EffectiveFilters) -> SearchSql {
    let ids = ids_sql(alternatives, filters);
    SearchSql {
        sql: format!("select count(*)::bigint from (\n{}\n) matched", ids.sql),
        binds: ids.binds,
        narrowly: false,
    }
}

/// [`ids_count_sql`] for several queries in one statement (#1654): one row
/// per query, `(position, count)`, `position` being its index in `queries`.
/// `None` for none. One round trip however many ticket views are saved.
#[must_use]
pub fn ids_counts_sql(queries: &[(&[WordAlternative], &EffectiveFilters)]) -> Option<SearchSql> {
    if queries.is_empty() {
        return None;
    }
    let mut builder = Builder::default();
    let mut sql = String::new();
    for (position, (alternatives, filters)) in queries.iter().enumerate() {
        if position > 0 {
            sql.push_str("union all\n");
        }
        let body = ids_body(
            &mut builder,
            &crate::corpus::LIVE_ITEM,
            alternatives,
            filters,
        );
        let position = builder.param(Bind::I64(i64::try_from(position).unwrap_or(i64::MAX)));
        let _ = writeln!(
            sql,
            "select {position}::bigint as position, count(*)::bigint as total from (\n{body}\n) matched"
        );
    }
    Some(SearchSql {
        sql,
        binds: builder.binds,
        narrowly: false,
    })
}

/// The filter placeholders one statement has allocated, ready to splice.
///
/// A struct rather than four locals so that [`corpus_predicates`] can be one
/// function for every statement: the placeholders are per **statement**, the
/// predicates are per **corpus**.
struct BoundFilters {
    sources: Option<String>,
    kinds: Option<String>,
    /// The `updated:` window: the instant it counts back from
    /// ([`window_end`]) and its days.
    days: Option<(String, String)>,
    authors: Option<String>,
    /// The declarations and the values, in that order: `under:` needs both.
    under: Option<(String, String)>,
    /// The `reach:` values' placeholder (#817).
    reach: Option<String>,
    /// The `name:` globs' placeholder (#868).
    names: Option<String>,
    /// The ticket-key conditions (#811), each with the placeholders it reads.
    fields: Vec<BoundField>,
    /// The declarations' placeholder, once a filter has bound it: `under:`
    /// and the ticket keys share it, and so does the detail stage's path.
    declarations: Option<String>,
    /// [`EffectiveFilters::titles`]: no bind, a fixed weight filter.
    titles: bool,
    /// [`EffectiveFilters::pipeline_kinds`]' placeholder: the mirror's
    /// pipeline-framed kinds, which the match stage answers as `pipeline`.
    pipelines: Option<String>,
    /// [`EffectiveFilters::hidden_kinds`]' placeholder (#2422).
    hidden: Option<String>,
    /// [`EffectiveFilters::names_only_kinds`]' placeholder (D13): bound by
    /// [`build_with`] alone, and only where words are matched, so no
    /// statement binds what it never reads. Read last of a corpus's
    /// predicates, which keeps the placeholders in bind order.
    names_only: Option<String>,
    /// Whether the statement joins each row's stored card as `crd`
    /// ([`narrow`]): a key the card answers is then read off it
    /// (`Corpus::fields_carded`).
    carded: bool,
}

/// One ticket-key condition's placeholders.
struct BoundField {
    key: crate::query::FieldKey,
    negated: bool,
    values: String,
    /// `assigned:`'s window, or `null`.
    days: String,
    /// The instant that window counts back from ([`window_end`]), or
    /// `now()` with no window.
    now: String,
    /// `has:`'s user (#815), or `null`.
    me: String,
}

/// The CTE that says how far [`broad_sql`] walks each kind the mirror
/// holds: `(kind, bound)`, `bound` the rows of its newest it looks through.
const WALK_BOUND: &str = "walk_bound";

/// A walk of each kind's newest rows ([`broad_sql`]), the CTE `name`: for
/// each kind `kinds` admits, its rows newest first off the empty start's
/// index (`sync.item_initial`, migration `0095`), each tested by `tested`
/// against the row of `walked` read by its key, until `per_group` pass or
/// the kind's bound ([`WALK_BOUND`]) is reached. One row a row that passed
/// (`hit`), and the row at the bound where the walk got that far, so a kind
/// it ran out of rows in is known by `nth = bound`. Each row's kind as
/// `raw`, and as the page answers it (`answered`, of `k.kind`) as `kind`.
fn walk_cte(
    name: &str,
    walked: &Corpus,
    answered: &str,
    tested: &[String],
    kinds: &[String],
    per_group: &str,
) -> String {
    format!(
        "{name} as materialized (\n  select k.kind as raw, {answered} as kind, b.bound, w.entity_id, w.item_updated_at, w.hit, w.nth\n    from kinds k\n    join {WALK_BOUND} b on b.kind = k.kind\n   cross join q\n   cross join lateral (\n     select x.entity_id, x.item_updated_at, x.nth, hit.entity_id is not null as hit\n       from (select ii.entity_id, ii.item_updated_at,\n                    row_number() over (order by ii.item_updated_at desc nulls last, ii.entity_id) as nth\n               from sync.item_initial ii\n              where ii.initial = '' and ii.kind = k.kind and ii.leads\n              order by ii.item_updated_at desc nulls last, ii.entity_id\n              limit b.bound) x\n       left join lateral (select {} as entity_id\n                            from {}\n                           where {}) hit on true\n      where hit.entity_id is not null or x.nth = b.bound\n      order by x.item_updated_at desc nulls last, x.entity_id\n      limit {per_group} + 1) w\n   where {}\n),\n",
        walked.entity_id,
        walked.relation,
        tested.join("\n                             and "),
        kinds.join("\n     and "),
    )
}

/// What a walk ([`walk_cte`]) leaves to the index: `{walk}_sparse`, the
/// kinds it ran out of rows in before `per_group` passed, and
/// `{walk}_late`, each such kind's newest `per_group` rows of `matched`
/// that `predicates` hold, read off the index they name. No such kind, no
/// read.
fn late_cte(walk: &str, matched: &Corpus, predicates: &str, per_group: &str) -> String {
    format!(
        "{walk}_sparse as (\n  select w.raw as kind from {walk} w\n   group by w.raw\n  having count(*) filter (where w.hit) < {per_group} and bool_or(w.nth = w.bound)\n),\n{walk}_late as materialized (\n  select f.entity_id, f.raw, f.item_updated_at\n    from (select array_agg(sp.kind) as kinds from {walk}_sparse sp having count(*) > 0) s\n   cross join q\n   cross join lateral (\n     select {} as entity_id, {} as raw, {} as item_updated_at,\n            row_number() over (partition by {} order by {} desc nulls last, {}) as nth\n       from {}\n      where {}\n        and {} = any(s.kinds)) f\n   where f.nth <= {per_group}\n),",
        matched.entity_id,
        matched.kind,
        matched.updated_at,
        matched.kind,
        matched.updated_at,
        matched.entity_id,
        matched.relation,
        predicates,
        matched.kind,
    )
}

/// `o (eid)`, the id of the mirror row `i`, joined beside it: what a walk
/// made through the row's primary key reads the id from, since the probe
/// rebinds `i` (`corpus::walked!`, [`WALKED_ASSIGNEE`]). One row a row and no
/// plan node: the planner pulls it up.
const WALK_PROBE_OF_I: &str = " cross join lateral (select i.entity_id as eid) o";

/// [`WALK_PROBE_OF_I`]'s join for a corpus branch whose predicates hold a
/// ticket key's fragment, and nothing for any other: a corpus with no such
/// fragment answers each key with `false`, and a statement without a key
/// reads no `o`.
///
/// A key's fragment reads the row as `i`. The search copy names its own `sx`
/// (`crate::corpus::LIVE_ITEM_MATCH`), so its four columns are joined beside it
/// under that name too, pulled up like `o`.
fn walk_probe(corpus: &Corpus, bound: &BoundFilters) -> String {
    if bound.fields.is_empty() || corpus.fields.is_empty() {
        String::new()
    } else {
        // Every other relation a key is asked of names its mirror row `i`.
        let row = if corpus.entity_id == "i.entity_id" {
            String::new()
        } else {
            format!(
                " cross join lateral (select {} as entity_id, {} as source_id, {} as kind, \
                 {} as item_updated_at) i",
                corpus.entity_id, corpus.source_id, corpus.kind, corpus.updated_at
            )
        };
        format!(
            "{row} cross join lateral (select {} as eid) o",
            corpus.entity_id
        )
    }
}

/// Whether a query asks only what a corpus's narrower match relation holds
/// (`Corpus::matched`): the words, the scope, the sources, kinds and dates, and
/// an author or a ticket key where `narrower` answers one. A parent, a reach or
/// a name glob reads the corpus's own row.
fn matched_narrowly(bound: &BoundFilters, narrower: &Corpus) -> bool {
    (bound.authors.is_none() || narrower.author.is_some())
        && bound.under.is_none()
        && bound.reach.is_none()
        && bound.names.is_none()
        && (bound.fields.is_empty() || !narrower.fields.is_empty())
}

/// Allocate one statement's filter binds, in the order they are read.
///
/// With a ticket key the declarations come first: the statement's
/// `fdecl` CTE reads them before any predicate does (`crate::corpus::FIELD_PATHS`).
fn bind_filters(builder: &mut Builder, filters: &EffectiveFilters) -> BoundFilters {
    let declarations = (!filters.fields.is_empty()).then(|| builder.declarations(filters));
    let mut bound = bind_dimensions(builder, filters, declarations.as_ref());
    bound.declarations = declarations.or_else(|| bound.under.as_ref().map(|(d, _)| d.clone()));
    for filter in &filters.fields {
        // `has:`'s kinds before its user: its fragment reads them first,
        // to pick the links it walks (#939).
        // The six name keys and `assigned:`'s usernames bind as typed and
        // are folded by the server (#1843, #1975); `has:` reads a spelling
        // the parse already folded, which names a signal. `sprint:` binds
        // nothing: its one value, `current`, is the fragment's own test,
        // and a bind no fragment reads is one the server cannot type.
        use crate::query::FieldKey;
        let values = match filter.key {
            FieldKey::Project
            | FieldKey::Status
            | FieldKey::IssueType
            | FieldKey::Priority
            | FieldKey::Assignee
            | FieldKey::Label
            | FieldKey::Assigned => bind_lowered(builder, &filter.values),
            FieldKey::Has => builder.param(Bind::Texts(filter.values.clone())),
            FieldKey::Sprint => "null::text[]".to_owned(),
        };
        // `has:`'s usernames as configured, folded by the server as the
        // reviewers they meet are.
        let me = if filter.key == FieldKey::Has {
            bind_lowered(builder, &filter.me)
        } else {
            "null".to_owned()
        };
        // With no window the statement reads as before #2924: `now()`
        // beside a `null` day count, binding no instant nothing reads.
        let (now, days) = filter.within_days.map_or_else(
            || ("now()".to_owned(), "null".to_owned()),
            |days| {
                (
                    window_end(builder, filters),
                    builder.param(Bind::I32(clamp_days(days))),
                )
            },
        );
        bound.fields.push(BoundField {
            key: filter.key,
            negated: filter.negated,
            values,
            days,
            now,
            me,
        });
    }
    bound
}

/// [`bind_filters`]' first half: every dimension but the ticket keys,
/// `under:` reading `declarations` when they are bound already.
fn bind_dimensions(
    builder: &mut Builder,
    filters: &EffectiveFilters,
    declarations: Option<&String>,
) -> BoundFilters {
    // First of the dimensions because the statement reads it first: the
    // `reaches` CTE (#1653) comes before every corpus branch.
    let reach = filters
        .filters_by_reach()
        .then(|| bind_lowered(builder, &filters.reach));
    // Read by the match stage's select list, before any `where` (#2422).
    let pipelines = (!filters.pipeline_kinds.is_empty())
        .then(|| builder.param(Bind::Texts(filters.pipeline_kinds.clone())));
    let hidden = (!filters.hidden_kinds.is_empty())
        .then(|| builder.param(Bind::Texts(filters.hidden_kinds.clone())));
    // A `pipeline` filter takes in every kind that is answered as one.
    let kinds = filters.kind_scope();
    BoundFilters {
        sources: (!filters.sources.is_empty())
            .then(|| builder.param(Bind::Texts(filters.sources.clone()))),
        kinds: (!kinds.is_empty()).then(|| builder.param(Bind::Texts(kinds))),
        days: filters.updated_within_days.map(|days| {
            (
                window_end(builder, filters),
                builder.param(Bind::I32(clamp_days(days))),
            )
        }),
        // `mine` with an empty author list is not "no filter": it is knobas not
        // knowing who the user is. Binding the empty array matches nothing,
        // which is the honest answer; dropping the predicate would return
        // everything.
        //
        // Which is why the *decision* reads `mine` and the named people rather
        // than the resolved list: the list is empty in exactly the state the
        // predicate has to survive.
        authors: filters
            .filters_by_author()
            .then(|| builder.param(Bind::Texts(filters.authors()))),
        under: filters.filters_by_under().then(|| {
            (
                declarations
                    .cloned()
                    .unwrap_or_else(|| builder.declarations(filters)),
                bind_lowered(builder, &filters.under),
            )
        }),
        reach,
        names: (!filters.names.is_empty())
            .then(|| builder.param(Bind::Texts(filters.names.clone()))),
        fields: Vec::new(),
        declarations: None,
        titles: filters.titles,
        pipelines,
        hidden,
        names_only: None,
        carded: false,
    }
}

/// The kind a corpus's row is answered as (#2422): its own, except that a
/// mirrored kind declaring the Builds frame's `pipeline` is `pipeline`. A
/// corpus whose kind is a quoted constant is knobas' own and never renamed.
fn answered_kind(corpus: &Corpus, bound: &BoundFilters) -> String {
    answered_as(corpus.kind, bound)
}

/// [`answered_kind`] of a row whose kind is the expression `kind`.
fn answered_as(kind: &str, bound: &BoundFilters) -> String {
    match &bound.pipelines {
        Some(pipelines) if !kind.starts_with('\'') => format!(
            "case when {kind} = any({pipelines}) then '{word}' else {kind} end",
            word = crate::frames::PIPELINE
        ),
        _ => kind.to_owned(),
    }
}

/// What one corpus contributes to a `where` clause for a given query.
///
/// **One function for every statement**, so a count and the rows it counts
/// cannot come from two readings of one query.
///
/// `fts` is the expression the corpus's `tsvector` is matched against, or
/// `None` for a browse. The statements compute the tsquery once as a `q` CTE
/// and pass `q.tsq`, so the raw text travels as a bind and never as SQL.
fn corpus_predicates(corpus: &Corpus, fts: Option<&str>, bound: &BoundFilters) -> Vec<String> {
    let mut predicates: Vec<String> = Vec::new();
    if let Some(fts) = fts {
        // *Titles* (#2430): every corpus indexes what a row shows -- its
        // title, a ticket's key -- at weight A and its body below, so the
        // words must match the A lexemes alone. Beside the match of the whole
        // vector, never in its place: a word the query leaves out must be
        // absent from the body too.
        match (bound.titles, corpus.title_fts) {
            // A stored, indexed title vector (`Corpus::title_fts`): its index
            // finds the rows the words name, and the whole vector only has to
            // agree. That half is wrapped so that it is a filter and nothing
            // an index can answer: as a bare `@@` the planner was free to
            // read every body match from the whole vector's index and filter
            // for the titles, which is the cost the stored vector removes.
            (true, Some(stored)) => {
                predicates.push(format!("{stored} @@ {fts}"));
                predicates.push(format!("coalesce({} @@ {fts}, false)", corpus.fts));
            }
            // No stored title vector: the GIN index answers the plain match
            // and the weight filter keeps the rows it found.
            (true, None) => {
                predicates.push(format!("{} @@ {fts}", corpus.fts));
                predicates.push(format!("ts_filter({}, '{{a}}') @@ {fts}", corpus.fts));
            }
            (false, _) => predicates.push(format!("{} @@ {fts}", corpus.fts)),
        }
        if let Some(unless) = corpus.unless {
            // The row another corpus answers for when it matches (#2431).
            predicates.push(format!("not ({unless} @@ {fts})"));
        }
    }
    if let Some(scope) = corpus.scope {
        predicates.push(scope.to_owned());
    }
    if let Some(hidden) = &bound.hidden {
        predicates.push(format!("{} <> all({hidden})", corpus.kind));
    }
    if let Some(sources) = &bound.sources {
        predicates.push(format!("{} = any({sources})", corpus.source_id));
    }
    if let Some(kinds) = &bound.kinds {
        predicates.push(format!("{} = any({kinds})", corpus.kind));
    }
    if let Some((now, days)) = &bound.days {
        predicates.push(format!(
            "{} >= {now} - make_interval(days => {days})",
            corpus.updated_at
        ));
    }
    if let Some(authors) = &bound.authors {
        predicates.push(match corpus.author {
            Some(author) => format!("{author} = any({authors})"),
            // A corpus with no author column holds nothing of anybody's.
            None => "false".to_owned(),
        });
    }
    if let Some((declarations, values)) = &bound.under {
        predicates.push(match corpus.under {
            // `ud` is the one row the corpus's fragment reads the values
            // (`ud.v`) from, so the fragment stays a `&'static str` and the
            // binds stay binds. `ud.d`, the declarations, is still bound and
            // no corpus reads it since #627 moved the mirror's arm onto
            // `sync.item_parent`; it is kept so a corpus that walks a payload
            // again needs no change here.
            Some(under) => format!(
                "exists (select 1 from (select {declarations}::jsonb as d, \
                 {values}::text[] as v) ud where {under})"
            ),
            // A corpus whose rows declare no parent sits beneath nothing.
            None => "false".to_owned(),
        });
    }
    if bound.reach.is_some() {
        // The statement's one walk ([`reaches`]), never a walk per corpus.
        predicates.push(format!(
            "{} in (select rx.id from reaches rx)",
            corpus.entity_id
        ));
    }
    if let Some(names) = &bound.names {
        // `knobas_core::name_glob_matches!`, the text a link-set pattern
        // matches with (#868), over this corpus's id and title.
        predicates.push(format!(
            "exists (select 1 from unnest({names}::text[]) ng(g) where {})",
            knobas_core::name_glob_matches!("{id}", "{title}", "ng.g")
                .replace("{id}", corpus.entity_id)
                .replace("{title}", corpus.title)
        ));
    }
    predicates.extend(field_predicates(corpus, bound));
    // A kind *Everything* matches by its names alone (D13, Settings ›
    // Search): beside the whole vector's match, its title's, as *Titles*
    // reads it. Under *Titles* it holds of every row the words matched, and
    // it is read there all the same, so it is numbered where it is bound.
    if let (Some(fts), Some(names_only)) = (fts, &bound.names_only) {
        let title = match corpus.title_fts {
            Some(stored) => format!("{stored} @@ {fts}"),
            None => format!("ts_filter({}, '{{a}}') @@ {fts}", corpus.fts),
        };
        predicates.push(format!(
            "({} <> all({names_only}) or coalesce({title}, false))",
            corpus.kind
        ));
    }
    predicates
}

/// What `bound`'s fields ask of a row of `corpus`, one predicate a field:
/// [`corpus_predicates`]' last, and [`page_letter_sql`]'s of the item a name
/// belongs to.
fn field_predicates(corpus: &Corpus, bound: &BoundFilters) -> Vec<String> {
    let mut predicates: Vec<String> = Vec::new();
    for field in &bound.fields {
        // `fd` is the one row a fragment reads its binds from, as `ud` is for
        // `under:`. A fragment that misses yields null, and null is "does not
        // match": `coalesce` makes it false before a `not` can see it.
        // Off the row's own card where the statement joins it, as the set
        // beside it where it does not (`Corpus::fields_carded`).
        let carded = bound
            .carded
            .then(|| {
                corpus
                    .fields_carded
                    .iter()
                    .find(|(key, _)| *key == field.key)
            })
            .flatten();
        let asked = carded.or_else(|| corpus.fields.iter().find(|(key, _)| *key == field.key));
        let matches = match asked {
            // Every key reads its binds in place (`has:` since #815, the
            // rest since the query audit of 2026-11-12): a fragment asks
            // its values as a set (`in (select ...)`) that must be read once
            // per statement, and a reference to a relation `fd` carrying the
            // binds made it a subplan run once per row. A fragment's only
            // `fd.` references are these four, by construction
            // (`crate::corpus::LIVE_ITEM_FIELDS`); `fd.n` is a key's window
            // in days where it has one, `null` where it has none, and `fd.t`
            // the instant it counts back from (#2924).
            Some((_, fragment)) => format!(
                "coalesce({}, false)",
                fragment
                    .replace("fd.v", &field.values)
                    .replace("fd.u", &field.me)
                    .replace("fd.t", &field.now)
                    .replace("fd.n", &format!("{}::int", field.days))
            ),
            // A corpus whose rows have no such field matches no value of it.
            None => "false".to_owned(),
        };
        predicates.push(if field.negated {
            format!("not {matches}")
        } else {
            matches
        });
    }
    predicates
}

/// A text array of the typed values, each lower-cased **by the server**
/// (#1652): `array[lower($1::text), lower($2::text)]`, one bind per value.
///
/// The value is bound as typed and folded by the same `lower()` as the stored
/// side it is compared to, not by Rust's `to_lowercase`, which differs from
/// libc on `İ` and a final sigma. One bind per value rather than
/// `lower(<array bind>::text)` or an `unnest`: both of those are stable or
/// subplan expressions the planner cannot fold, and an `under:` over 100,000
/// items went from 64 ms to 102 ms at p90 on the estimates they lose. `lower`
/// of a bound text is immutable, so the array folds to a constant, as the
/// array bind it replaces was.
fn bind_lowered(builder: &mut Builder, values: &[String]) -> String {
    let each: Vec<String> = values
        .iter()
        .map(|value| format!("lower({}::text)", builder.param(Bind::Text(value.clone()))))
        .collect();
    format!("array[{}]::text[]", each.join(", "))
}

/// What the tickets a `reach:` names reach (#817), as the CTE `reaches(id)`
/// ending in `,\n`, or nothing for a query without `reach:`:
/// `knobas_core::reach_walk!`, the walk the job-reach read makes, started from
/// every ticket whose id or key is one of the values. Every corpus reads the
/// same ids, so an asset, a note or a route is kept exactly when the read
/// would list it.
///
/// **One CTE, materialized, that every corpus branch reads** (#1653). The
/// start set compares `lower(e.id)` and the key past its namespace; spliced
/// into each branch, as it was, that was four starts and four walks a search
/// over [`crate::corpus::ALL`].
/// `materialized` so the planner cannot inline it back into each branch.
///
/// **Both halves are spelled as migration `0058` indexes them** (#1850):
/// `entity_id_lower_idx` and `entity_key_lower_idx`, which the planner
/// answers with a `BitmapOr` of the two, `kind = 'ticket'` a filter on the
/// rows they found.
/// Spelled any other way, the start set is a scan of every entity again
/// (`reach.rs`' `the_start_set_is_found_through_an_index`).
///
/// Resolved by equality, value by value: the id as typed or the key, both
/// lowercased, and never a pattern.
fn reaches(bound: &BoundFilters) -> String {
    let Some(values) = &bound.reach else {
        return String::new();
    };
    format!(
        "reaches as materialized (
    with recursive start(t) as (
        select e.id from knobas.entity e
         where e.kind = 'ticket'
           and (lower(e.id) = any({values}::text[])
                or lower(substr(e.id, strpos(e.id, ':') + 1)) = any({values}::text[]))
    ),
    {}
    select r.id from reached r
),
",
        knobas_core::reach_walk!()
    )
}

/// The CTEs a statement with a ticket key needs, each ending in `,\n`, or
/// nothing: `fdecl` holding the declarations, then
/// [`crate::corpus::FIELD_PATHS`]. Nothing for a statement without one, so
/// every other query's text is what it was before #811.
fn field_paths(bound: &BoundFilters) -> String {
    match (&bound.declarations, bound.fields.is_empty()) {
        (Some(declarations), false) => format!(
            "fdecl as (select {declarations}::jsonb as d),\n{},\n",
            crate::corpus::FIELD_PATHS
        ),
        _ => String::new(),
    }
}

/// Bind a generated statement and hand back a runnable query.
///
/// The one place in knobas where a runtime-built SQL string is executed. Sound
/// because of the invariants in this module's docs: `built.sql` came out of
/// [`search_sql`], which can only concatenate `&'static str` fragments and
/// placeholders produced by [`Builder::param`].
pub fn query_as_with<O>(built: SearchSql) -> QueryAs<'static, Postgres, O, PgArguments>
where
    O: for<'r> FromRow<'r, PgRow> + Send + Unpin,
{
    bound(built, false)
}

/// [`query_as_with`], the statement prepared by name where `kept` says so
/// ([`fetch_kept`]) and sent unnamed where not.
fn bound<O>(built: SearchSql, kept: bool) -> QueryAs<'static, Postgres, O, PgArguments>
where
    O: for<'r> FromRow<'r, PgRow> + Send + Unpin,
{
    let SearchSql { sql, binds, .. } = built;
    let mut query = sqlx::query_as::<Postgres, O>(sqlx::AssertSqlSafe(sql))
        // **Not a cached prepared statement, and this is a measured decision.**
        //
        // PostgreSQL plans a *named* prepared statement with the actual
        // parameter values for its first five executions and then considers a
        // **generic** plan, which by definition cannot know the tsquery. It
        // therefore falls back to a default selectivity guess for `fts @@ $1`,
        // decides the match set is tiny, and joins `knobas.entity` with a
        // nested loop -- one `entity_pkey` probe per matching row.
        //
        // Measured on a 100k-row corpus, twenty consecutive searches for one
        // word: 125, 123, 124, 123, 128, **185**, 187, 185, 196, 191, 230, 284,
        // 257, 347, 502, 621, ... The step at the sixth execution is the switch.
        // The plan behind the slow one does 40,000 index probes and touches
        // 167,554 buffers where the custom plan's hash join touches 8,386.
        //
        // `persistent(false)` uses the unnamed statement, which PostgreSQL
        // plans at Bind time with the values in hand -- so every execution is a
        // custom plan. The cost is re-planning: 1.5 ms of a 100 ms budget,
        // against a 5x regression that only appears after the sixth keystroke
        // of a session and would therefore never be seen in a test that ran a
        // query five times.
        //
        // **A statement whose work its own limits bound is kept**
        // ([`fetch_kept`], the long-words pass, 2026-11-16): its plan does
        // not depend on the typed words, and it runs with `plan_cache_mode`
        // `force_generic_plan`, so there is no sixth execution to switch at.
        .persistent(kept);
    for bind in binds {
        query = match bind {
            Bind::Text(value) => query.bind(value),
            Bind::Texts(value) => query.bind(value),
            Bind::Reals(value) => query.bind(value),
            Bind::I32(value) => query.bind(value),
            Bind::Time(value) => query.bind(value),
            Bind::I64(value) => query.bind(value),
            Bind::Json(value) => query.bind(value),
            Bind::MaybeText(value) => query.bind(value),
            Bind::MaybeTexts(value) => query.bind(value),
            Bind::MaybeI64(value) => query.bind(value),
            Bind::MaybeJson(value) => query.bind(value),
        };
    }
    query
}

/// Run a statement [`search_sql`] built **with words** and collect its rows:
/// [`query_as_with`], in a transaction that plans it with sequential scans
/// off (`set local enable_seqscan = off`), as the similarity ranking is
/// planned (`knobas_core::suggest`, #771).
///
/// The planner prices `fts @@ q` as one cheap operator a row and does not see
/// that a stored vector is fetched and decompressed to evaluate it. For a
/// word half the mirror holds it therefore chose to scan every row, 78 ms
/// for `retry` over 39,770 items where the index answers in 10 (the query
/// audit of 2026-11-12). Nothing a search with words reads is better scanned
/// whole: each corpus matches through its index, and the corpora that have
/// none (a reader's views, sets and saved lists, tens of rows) are scanned
/// under either setting.
///
/// Not for a browse: with no words there is no match to index, and the
/// planner's own choice is the one that was measured.
///
/// # Errors
///
/// [`sqlx::Error`] if the transaction or the statement fails.
pub async fn fetch_matched<O>(pool: &sqlx::PgPool, built: SearchSql) -> Result<Vec<O>, sqlx::Error>
where
    O: for<'r> FromRow<'r, PgRow> + Send + Unpin,
{
    fetch_matched_as(pool, built, cfg!(windows)).await
}

/// [`fetch_matched`] planned as on Windows where `windows` says so, whatever
/// this build runs on ([`matched_planning`]): what `Searcher` asks with its
/// own flag, so a test plans the Windows statement anywhere.
///
/// # Errors
///
/// [`sqlx::Error`] if the transaction or the statement fails.
pub async fn fetch_matched_as<O>(
    pool: &sqlx::PgPool,
    built: SearchSql,
    windows: bool,
) -> Result<Vec<O>, sqlx::Error>
where
    O: for<'r> FromRow<'r, PgRow> + Send + Unpin,
{
    fetch_planned(pool, built, matched_planning(windows)).await
}

/// [`fetch_matched`] for a statement whose words are **one character**, still
/// being typed (the broad-keys pass, 2026-11-13): planned with sequential
/// scans left on.
///
/// One letter matches every row that holds a word beginning with it, 35,232
/// of 39,770 on Björn's scale. Through the index that is a list of nearly
/// every row, built by one process while the others wait for it, 6 ms, and
/// then every page of the table read anyway; read whole, every process
/// starts at once: `p` 54 ms to 47. Since migration `0084` the narrow table
/// holds its vectors in its rows, so the reason [`fetch_matched`] turns the
/// scan off (a vector fetched from beside the table to be tested) is gone
/// for it. Only for one character: a longer word the planner misjudged
/// would read the whole table to find a few rows.
///
/// # Errors
///
/// [`sqlx::Error`] if the transaction or the statement fails.
pub async fn fetch_matched_by_a_letter<O>(
    pool: &sqlx::PgPool,
    built: SearchSql,
) -> Result<Vec<O>, sqlx::Error>
where
    O: for<'r> FromRow<'r, PgRow> + Send + Unpin,
{
    fetch_matched_by_a_letter_as(pool, built, cfg!(windows)).await
}

/// [`fetch_matched_by_a_letter`] planned as on Windows where `windows` says
/// so ([`letter_planning`]).
///
/// # Errors
///
/// [`sqlx::Error`] if the transaction or the statement fails.
pub async fn fetch_matched_by_a_letter_as<O>(
    pool: &sqlx::PgPool,
    built: SearchSql,
    windows: bool,
) -> Result<Vec<O>, sqlx::Error>
where
    O: for<'r> FromRow<'r, PgRow> + Send + Unpin,
{
    fetch_planned(pool, built, letter_planning(windows)).await
}

/// Run a statement [`letter_sql`] built and collect its rows.
///
/// # Errors
///
/// [`sqlx::Error`] if the transaction or the statement fails.
pub async fn fetch_named<O>(pool: &sqlx::PgPool, built: SearchSql) -> Result<Vec<O>, sqlx::Error>
where
    O: for<'r> FromRow<'r, PgRow> + Send + Unpin,
{
    // Prepared by name, so the plan `NAMED_PLANNING` asks for is kept: sent
    // unnamed, as it was until the long-words pass (2026-11-16), the
    // statement was parsed and planned again for every key, 6 to 9 ms of a
    // read that runs in 2.
    let mut tx = pool.begin().await?;
    sqlx::query(NAMED_PLANNING).execute(&mut *tx).await?;
    let rows = bound::<O>(built, true).fetch_all(&mut *tx).await?;
    tx.commit().await?;
    Ok(rows)
}

/// Run a statement [`kept_search_sql`], [`probe_sql`] or [`broad_sql`]
/// built and collect its rows, under **one plan a connection**
/// ([`KEPT_PLANNING`]): the statement is prepared by name, where
/// [`query_as_with`] sends it unnamed, so the server parses it and plans it
/// once on each of the pool's connections and binds the typed words after.
///
/// # Errors
///
/// [`sqlx::Error`] if the transaction or the statement fails.
pub async fn fetch_kept<O>(pool: &sqlx::PgPool, built: SearchSql) -> Result<Vec<O>, sqlx::Error>
where
    O: for<'r> FromRow<'r, PgRow> + Send + Unpin,
{
    let mut kept = Kept::begin(pool).await?;
    let rows = kept.fetch(built).await?;
    kept.end().await?;
    Ok(rows)
}

/// A transaction that runs its statements as [`fetch_kept`] runs one: what
/// the launcher counts a query in and then answers it in
/// (`Searcher::rows_by_words`), on one connection and one snapshot's
/// settings, so the count and the answer are four round trips fewer than
/// two transactions.
pub struct Kept {
    tx: sqlx::Transaction<'static, Postgres>,
}

impl Kept {
    /// A transaction on one of `pool`'s connections, planning as
    /// [`KEPT_PLANNING`] says until it ends.
    ///
    /// # Errors
    ///
    /// [`sqlx::Error`] if the transaction cannot begin.
    pub async fn begin(pool: &sqlx::PgPool) -> Result<Self, sqlx::Error> {
        let mut tx = pool.begin().await?;
        sqlx::query(KEPT_PLANNING).execute(&mut *tx).await?;
        Ok(Self { tx })
    }

    /// `built`'s rows, the statement prepared by name on this connection.
    ///
    /// # Errors
    ///
    /// [`sqlx::Error`] if the statement fails.
    pub async fn fetch<O>(&mut self, built: SearchSql) -> Result<Vec<O>, sqlx::Error>
    where
        O: for<'r> FromRow<'r, PgRow> + Send + Unpin,
    {
        bound::<O>(built, true).fetch_all(&mut *self.tx).await
    }

    /// End the transaction: nothing was written in it.
    ///
    /// # Errors
    ///
    /// [`sqlx::Error`] if the commit fails.
    pub async fn end(self) -> Result<(), sqlx::Error> {
        self.tx.commit().await
    }
}

/// `built`'s rows, planned under `planning` in a transaction of its own.
async fn fetch_planned<O>(
    pool: &sqlx::PgPool,
    built: SearchSql,
    planning: &'static str,
) -> Result<Vec<O>, sqlx::Error>
where
    O: for<'r> FromRow<'r, PgRow> + Send + Unpin,
{
    let mut tx = pool.begin().await?;
    sqlx::query(planning).execute(&mut *tx).await?;
    let rows = query_as_with::<O>(built).fetch_all(&mut *tx).await?;
    tx.commit().await?;
    Ok(rows)
}

/// What a statement with words is planned under, set for its transaction
/// alone (`set_config(..., true)` is `set local`), in one round trip.
///
/// * **`enable_seqscan` off**: [`fetch_matched`] says why.
/// * **`parallel_tuple_cost` 0, `parallel_setup_cost` 850 and three
///   workers** (the broad-keys pass, 2026-11-13). The planner prices
///   `ts_rank_cd` as one cheap operator a row, where it is most of a broad
///   word's work: 2 µs a match, 60 ms for the 35,000 rows one letter
///   matches. So it saw nothing for more processes to share, and since the
///   match stage reads the narrow table alone (migration `0084`) the
///   statement looked cheap enough to run on one: `p` 97 ms. With no charge
///   a row passed up, a start-up charge of 850 where the default is 1,000,
///   and the three workers the server's own rule gives a table of this size
///   where the default caps a statement at two, a word half the mirror
///   holds is ranked on four processes (`p` 97 ms to 54, `pa` 73 to 44,
///   `retry` 56 to 35, `deploy`, 19,273 rows, 50 to 33) and a rare one
///   still on one, where starting workers costs more than they save
///   (`iban`, 553 rows: 10 ms alone, 13 with workers). The charge is set
///   between the two on Björn's scale: at 700 `iban` starts workers, at
///   1,000 `deploy` no longer does. Where the line falls between them, and
///   on another mirror, was not measured.
const MATCHED_PLANNING: &str = "select set_config('enable_seqscan', 'off', true), \
     set_config('parallel_tuple_cost', '0', true), \
     set_config('parallel_setup_cost', '850', true), \
     set_config('max_parallel_workers_per_gather', '3', true)";

/// [`MATCHED_PLANNING`] on Windows: sequential scans off, and **no worker**
/// (the workers pass, 2026-11-16;
/// `docs/decisions/2026-11-16-no-read-a-person-waits-on-starts-a-worker-on-windows.md`).
/// A worker is a process PostgreSQL starts for the one query, and on Windows
/// a start is a process start. Measured on Björn's PC against the scale
/// data: the words that planned workers there were a launcher query with an
/// author, 62 ms with two against 53 with none (`payout`), 60 against 56
/// (`retry`); the Docs search's words planned none (`payout` 29 ms).
const MATCHED_PLANNING_WINDOWS: &str = "select set_config('enable_seqscan', 'off', true), \
     set_config('max_parallel_workers_per_gather', '0', true)";

/// What [`fetch_matched`] plans under: [`MATCHED_PLANNING_WINDOWS`] where
/// `windows`, [`MATCHED_PLANNING`] elsewhere, where a worker is about 2 ms to
/// start.
#[must_use]
pub const fn matched_planning(windows: bool) -> &'static str {
    if windows {
        MATCHED_PLANNING_WINDOWS
    } else {
        MATCHED_PLANNING
    }
}

/// [`fetch_matched_by_a_letter`]'s: sequential scans left on, and **no
/// start-up charge for workers**, so one letter is always ranked on four
/// processes.
///
/// One letter matches broadly by its nature (a prefix), but the planner reads
/// a prefix's share of the table from its word statistics and guesses low:
/// `r` was estimated at 7,858 rows of Björn's 39,770 and matched 29,139. At
/// [`MATCHED_PLANNING`]'s charge of 850 the choice between one process and
/// four then hung on a few points of cost: the Mac's planner split `r` (41
/// ms) and the Windows PC's, on the same table and settings, did not (157 ms;
/// the Windows pass, 2026-11-14). On that PC a worker costs 31 to 37 ms to
/// start (2 on the Mac), and split anyway the letters measured, as executed
/// on its PostgreSQL: `r` 157 to 94 ms, `p` 129 to 86, `q` 80 to 71, `g` 42
/// to 55, `x` 7 to 46. The broad letters were the ones over 100 ms a key; a
/// rare one pays a worker's start and stays far under it.
const LETTER_PLANNING: &str = "select set_config('parallel_tuple_cost', '0', true), \
     set_config('parallel_setup_cost', '0', true), \
     set_config('max_parallel_workers_per_gather', '3', true)";

/// [`LETTER_PLANNING`] on Windows: **no worker** (the workers pass,
/// 2026-11-16). The one character read whole reaches this only where the
/// names do not answer it: the launcher while bring-up's fill of the names
/// runs, once after an upgrade, or beside an author or a ticket key (#3110), and
/// a character no page's name holds in the Docs search. On Björn's PC the fill-time `r` is 169 ms with none
/// against 95 with three, and `x` 14 against 38: Fable's ruling took the
/// longer wait for the seconds of the fill over a process start on every
/// key, as the fill already answers *the same answers, a longer wait*.
const LETTER_PLANNING_WINDOWS: &str =
    "select set_config('max_parallel_workers_per_gather', '0', true)";

/// What [`fetch_matched_by_a_letter`] plans under: [`LETTER_PLANNING_WINDOWS`]
/// where `windows`, [`LETTER_PLANNING`] elsewhere.
#[must_use]
pub const fn letter_planning(windows: bool) -> &'static str {
    if windows {
        LETTER_PLANNING_WINDOWS
    } else {
        LETTER_PLANNING
    }
}

/// [`fetch_kept`]'s: **one plan whatever was typed**, made once a
/// connection and kept.
///
/// * **`plan_cache_mode` `force_generic_plan`**: the plan is made without
///   the typed words, and each statement run under it spells its reads so
///   that no estimate of them chooses: an index's own predicate where the
///   index is the read, a wrapped one where a walk is.
/// * **`enable_seqscan` off**, as [`MATCHED_PLANNING`]: a match is read
///   through its index.
/// * **No worker**, as [`NAMED_PLANNING`], and **no JIT**: the work is a few
///   thousand rows at most, and compiling a statement of this size takes
///   longer than running it.
const KEPT_PLANNING: &str = "select set_config('plan_cache_mode', 'force_generic_plan', true), \
     set_config('enable_seqscan', 'off', true), \
     set_config('max_parallel_workers_per_gather', '0', true), \
     set_config('jit', 'off', true)";

/// [`fetch_named`]'s: **one plan for every character, and for two and
/// three**, made once a connection and kept (`plan_cache_mode`
/// `force_generic_plan`).
///
/// The statement's work is bounded by its limits whatever was typed: a
/// probe of the index a kind, and each kind's first rows in the index's
/// order. So the plan that is right for one character is right for all of
/// them, and planning it again for each key cost more than running it: 4.5
/// to 16 ms to plan on Björn's scale, 4 to 5 ms to run, and 0.4 ms to find
/// the kept plan.
///
/// **No worker.** Nothing here is worth another process, and on Windows
/// one costs 31 to 37 ms to start (the Windows pass, 2026-11-14).
const NAMED_PLANNING: &str = "select set_config('plan_cache_mode', 'force_generic_plan', true), \
     set_config('max_parallel_workers_per_gather', '0', true)";

/// The plan [`fetch_kept`] runs a statement under, with every other way to
/// read a table switched off where `at_any_size` says so, so a test's small
/// mirror is planned as a large one is ([`explain_named_at_any_size`]).
///
/// # Errors
///
/// [`sqlx::Error`] if the statement cannot be planned.
#[cfg(any(test, feature = "test-util"))]
pub async fn explain_kept(
    pool: &sqlx::PgPool,
    built: SearchSql,
    at_any_size: bool,
) -> Result<String, sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query(KEPT_PLANNING).execute(&mut *tx).await?;
    if at_any_size {
        sqlx::query(
            "select set_config('enable_bitmapscan', 'off', true), \
                    set_config('enable_sort', 'off', true)",
        )
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query(WORKERS_LOOK_FREE).execute(&mut *tx).await?;
    let plan = explain_on(&mut tx, built).await?;
    tx.commit().await?;
    Ok(plan)
}

/// A parallel worker made to look worth starting for any scan at all, of a
/// table of any size: what [`explain_kept`] and
/// [`explain_named_at_any_size`] plan under, after the settings the
/// statement runs under. A statement that asks for no worker
/// ([`KEPT_PLANNING`], [`NAMED_PLANNING`]) still plans none, and one that
/// forgot to ask shows a `Gather` on a test's small mirror: a worker is a
/// process started for the one query, 31 to 37 ms each on Windows, and the
/// launcher's keys are held to lines its statements meet without any.
#[cfg(any(test, feature = "test-util"))]
const WORKERS_LOOK_FREE: &str = "select set_config('parallel_setup_cost', '0', true), \
     set_config('parallel_tuple_cost', '0', true), \
     set_config('min_parallel_table_scan_size', '0', true), \
     set_config('min_parallel_index_scan_size', '0', true)";

/// How a statement of the search is planned before it runs, for
/// [`explain_with_workers_free`]: the settings its transaction sets first.
#[cfg(any(test, feature = "test-util"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Planned {
    /// [`fetch_matched_as`]'s.
    Matched,
    /// [`fetch_matched_by_a_letter_as`]'s.
    ByALetter,
    /// [`fetch_named`]'s.
    Named,
    /// [`fetch_kept`]'s.
    Kept,
    /// None of its own: a statement run as built ([`query_as_with`]), on
    /// the pool's session settings alone, as `Searcher::readings` runs
    /// [`ids_counts_sql`]'s.
    AsBuilt,
}

/// The plan of `built` under `planned`'s settings as on Windows where
/// `windows` says so, and **then a worker made to look worth starting for
/// any scan of any table** ([`WORKERS_LOOK_FREE`]), set after the
/// statement's own settings, since those set the costs of a worker
/// themselves. A statement that plans a `Gather` here would start a worker
/// on a mirror large enough for one; on Windows that is a process start
/// for the one query (the workers pass, 2026-11-16).
///
/// # Errors
///
/// [`sqlx::Error`] if the statement cannot be planned.
#[cfg(any(test, feature = "test-util"))]
pub async fn explain_with_workers_free(
    pool: &sqlx::PgPool,
    built: SearchSql,
    planned: Planned,
    windows: bool,
) -> Result<String, sqlx::Error> {
    let planning = match planned {
        Planned::Matched => Some(matched_planning(windows)),
        Planned::ByALetter => Some(letter_planning(windows)),
        Planned::Named => Some(NAMED_PLANNING),
        Planned::Kept => Some(KEPT_PLANNING),
        Planned::AsBuilt => None,
    };
    let mut tx = pool.begin().await?;
    if let Some(planning) = planning {
        sqlx::query(planning).execute(&mut *tx).await?;
    }
    sqlx::query(WORKERS_LOOK_FREE).execute(&mut *tx).await?;
    let plan = explain_on(&mut tx, built).await?;
    tx.commit().await?;
    Ok(plan)
}

/// The plan [`fetch_named`] runs a statement under.
///
/// # Errors
///
/// [`sqlx::Error`] if the statement cannot be planned.
#[cfg(any(test, feature = "test-util"))]
pub async fn explain_named(pool: &sqlx::PgPool, built: SearchSql) -> Result<String, sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query(NAMED_PLANNING).execute(&mut *tx).await?;
    let plan = explain_on(&mut tx, built).await?;
    tx.commit().await?;
    Ok(plan)
}

/// [`explain_named`] with every other way to read a table switched off, so a
/// test's small mirror is planned as a large one is: where the statement's
/// order is an index's the rows are read through it, and where it is not
/// they are sorted, which the plan then shows.
///
/// # Errors
///
/// [`sqlx::Error`] if the statement cannot be planned.
#[cfg(any(test, feature = "test-util"))]
pub async fn explain_named_at_any_size(
    pool: &sqlx::PgPool,
    built: SearchSql,
) -> Result<String, sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query(NAMED_PLANNING).execute(&mut *tx).await?;
    sqlx::query(
        "select set_config('enable_seqscan', 'off', true), \
                set_config('enable_bitmapscan', 'off', true), \
                set_config('enable_sort', 'off', true)",
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query(WORKERS_LOOK_FREE).execute(&mut *tx).await?;
    let plan = explain_on(&mut tx, built).await?;
    tx.commit().await?;
    Ok(plan)
}

/// What the mirror and the estate say of each typed `under:` value, by its
/// 1-based position among `values`, for `crate::under::report_unknown`
/// (#1652, #2495): whether a parent answers to it, and whether the launcher
/// admits a row beneath it with the `hidden` kinds left out.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ParentPositions {
    /// The positions a parent answers to, as `crate::under::parent_names!`
    /// defines a parent.
    pub known: Vec<i64>,
    /// The positions beneath which the launcher's statement, asked with the
    /// value alone and the hidden kinds, admits a row. A subset of `known`.
    pub admitting: Vec<i64>,
}

/// [`ParentPositions`] of the typed `under:` `values`, in one bounded read.
///
/// Both questions are `exists`, so the server stops at the first row that
/// answers one, where the `in (select ...)` this replaced listed every row a
/// name has first -- 26 ms for a name 5,000 commits carry -- and where the
/// launcher's statement, asked whether it admits a row, read the whole
/// mirror to say nothing (#2495). A name with nothing admitted beneath it has
/// no such row, so it is bounded by the rows that name has, not by the mirror:
/// 6 ms for those 5,000. The values are compared in SQL on both sides, as
/// `PARENTS_SQL` is, so a value Rust and the server lower-case differently
/// (`İ`) is still known; each reaches its `exists` as `o.v`, a parameter, which
/// keeps the read on an index over `lower(ip.name)`. The statement is built
/// here because `AssertSqlSafe` is confined to this module; every value is a
/// bind.
///
/// **Admitting is the launcher's `under:` predicate, arm for arm**, and the
/// launcher skips its statement on this answer, so an arm missing here loses
/// rows. Two tests hold them together: `tests/it/under_admits.rs` compares this
/// read with the statement on the shapes it seeds, and
/// `corpus::tests::the_bounded_read_asks_every_under_fragment` fails on a
/// fragment no seeded shape could show. The mirror's arm
/// (`corpus::LIVE_ITEM.under`, which `PIPELINE_LOG` shares, and whose rows are
/// the mirror's) is restated from the parent's side -- the index on
/// `lower(ip.name)` first, the live row and its adapter's configuration per
/// name found, the kind read off that row -- because the launcher's spelling,
/// a semi-join the planner hashes, reads every live item to find none. The
/// estate's two arms are built from `corpus::ASSET` and `corpus::ROUTE`, as
/// `corpus_predicates` builds them, over a `ud` row holding the one value. A
/// corpus with no `under` fragment admits nothing beneath any name, as in the
/// statement.
///
/// # Errors
///
/// [`sqlx::Error`] if the lookup fails.
pub async fn parent_positions(
    pool: &sqlx::PgPool,
    values: &[String],
    hidden: &[String],
) -> Result<ParentPositions, sqlx::Error> {
    let lowered = format!(
        "array[{}]::text[]",
        (1..=values.len())
            .map(|n| format!("lower(${n}::text)"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    let hidden_bind = format!("${}::text[]", values.len() + 1);
    let estate = |corpus: &Corpus| {
        format!(
            "({kind} <> all({hidden_bind}) and exists (select 1 from {relation} \
               cross join (select array[o.v]::text[] as v) ud where {under}))",
            kind = corpus.kind,
            relation = corpus.relation,
            under = corpus.under.unwrap_or("false"),
        )
    };
    let mut query = sqlx::query_as::<Postgres, (i64, bool, bool)>(sqlx::AssertSqlSafe(format!(
        "select o.i, \
                exists (select 1 from {} p where lower(p.name) = o.v) as known, \
                (exists (select 1 from sync.item_parent ip \
                           join sync.live_item i on i.entity_id = ip.entity_id \
                           join knobas.source_config s on s.id = i.source_id and s.kind = ip.adapter_kind \
                          where lower(ip.name) = o.v and i.kind <> all({hidden_bind})) \
                 or {} or {}) as admits \
           from unnest({lowered}) with ordinality o(v, i)",
        crate::under::parent_names!(),
        estate(&crate::corpus::ASSET),
        estate(&crate::corpus::ROUTE),
    )));
    for value in values {
        query = query.bind(value.clone());
    }
    query = query.bind(hidden.to_vec());
    let rows = query.fetch_all(pool).await?;
    let mut positions = ParentPositions::default();
    for (position, known, admits) in rows {
        if known {
            positions.known.push(position);
        }
        if admits {
            positions.admitting.push(position);
        }
    }
    Ok(positions)
}

/// The plan [`fetch_matched_as`] runs a statement under, as on Windows
/// where `windows` says so: [`explain`] with sequential scans off, in a
/// transaction of its own.
///
/// # Errors
///
/// [`sqlx::Error`] if the statement cannot be planned.
#[cfg(any(test, feature = "test-util"))]
pub async fn explain_matched(
    pool: &sqlx::PgPool,
    built: SearchSql,
    windows: bool,
) -> Result<String, sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query(matched_planning(windows))
        .execute(&mut *tx)
        .await?;
    let plan = explain_on(&mut tx, built).await?;
    tx.commit().await?;
    Ok(plan)
}

/// The plan [`fetch_matched_by_a_letter_as`] runs a statement under, as on
/// Windows where `windows` says so, with the
/// server's own size rule for workers left out (`min_parallel_table_scan_size`
/// 0), so a test's small mirror is planned as Björn's 74 MB table is: no
/// table under 8 MB is ever given a worker.
///
/// # Errors
///
/// [`sqlx::Error`] if the statement cannot be planned.
#[cfg(any(test, feature = "test-util"))]
pub async fn explain_by_a_letter_at_any_size(
    pool: &sqlx::PgPool,
    built: SearchSql,
    windows: bool,
) -> Result<String, sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query(letter_planning(windows))
        .execute(&mut *tx)
        .await?;
    sqlx::query("select set_config('min_parallel_table_scan_size', '0', true)")
        .execute(&mut *tx)
        .await?;
    let plan = explain_on(&mut tx, built).await?;
    tx.commit().await?;
    Ok(plan)
}

/// The plan the launcher's own statement runs under.
///
/// Behind `test-util` and living **here** because this is the module
/// `AssertSqlSafe` is confined to (`tests/it/sql_containment.rs` fails the build
/// if it is named anywhere else). Prepending `explain` to a statement built by
/// [`search_sql`] is exactly as sound as running it: the text still came out of
/// the builder and every value still travels as a bind.
///
/// `analyze` and `buffers` on, `costs` off -- the estimate is not the question,
/// what the executor actually did is.
///
/// # Errors
///
/// [`sqlx::Error`] if the statement cannot be planned.
#[cfg(any(test, feature = "test-util"))]
pub async fn explain(pool: &sqlx::PgPool, built: SearchSql) -> Result<String, sqlx::Error> {
    let mut conn = pool.acquire().await?;
    explain_on(&mut conn, built).await
}

/// [`explain`], on a connection the caller holds.
#[cfg(any(test, feature = "test-util"))]
async fn explain_on(
    conn: &mut sqlx::PgConnection,
    built: SearchSql,
) -> Result<String, sqlx::Error> {
    let SearchSql { sql, binds, .. } = built;
    let mut query = sqlx::query_as::<Postgres, (String,)>(sqlx::AssertSqlSafe(format!(
        "explain (analyze, buffers, costs off)
{sql}"
    )));
    for bind in binds {
        query = match bind {
            Bind::Text(value) => query.bind(value),
            Bind::Texts(value) => query.bind(value),
            Bind::Reals(value) => query.bind(value),
            Bind::I32(value) => query.bind(value),
            Bind::Time(value) => query.bind(value),
            Bind::I64(value) => query.bind(value),
            Bind::Json(value) => query.bind(value),
            Bind::MaybeText(value) => query.bind(value),
            Bind::MaybeTexts(value) => query.bind(value),
            Bind::MaybeI64(value) => query.bind(value),
            Bind::MaybeJson(value) => query.bind(value),
        };
    }
    Ok(query
        .fetch_all(conn)
        .await?
        .into_iter()
        .map(|(line,)| line)
        .collect::<Vec<_>>()
        .join("\n"))
}

/// The plan a statement runs under when it comes through the plan cache.
///
/// [`explain`] binds its values, and the planner folds a bound value like a
/// constant, so it can only ever show a custom plan. A statement sqlx has run
/// five times may switch to a generic one, which sees none of the values, so a
/// test of what the planner chooses has to look at both. `prepare` and `explain
/// execute` are the way to reach it, and `execute` takes no bind, so each array
/// is written out as a `text[]` literal.
///
/// `planning` is the settings the statement runs under, if it has any.
///
/// Here for the reason [`explain`] is: `AssertSqlSafe` is confined to this
/// module. The statement and the mode are `&'static str` and nothing outside the
/// crate can call it, so the arrays are all it formats, and only `testing`'s plan
/// readers hand it any.
///
/// # Errors
///
/// [`sqlx::Error`] if the statement cannot be planned.
#[cfg(any(test, feature = "test-util"))]
pub(crate) async fn explain_prepared(
    pool: &sqlx::PgPool,
    statement: &'static str,
    arrays: &[&[String]],
    plan_cache_mode: &'static str,
    planning: Option<&'static str>,
) -> Result<String, sqlx::Error> {
    let types = vec!["text[]"; arrays.len()].join(", ");
    let args = arrays
        .iter()
        .map(|values| format!("'{{{}}}'::text[]", values.join(",")))
        .collect::<Vec<_>>()
        .join(", ");
    let mut tx = pool.begin().await?;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "set local plan_cache_mode = {plan_cache_mode}"
    )))
    .execute(&mut *tx)
    .await?;
    if let Some(planning) = planning {
        sqlx::query(planning).execute(&mut *tx).await?;
    }
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "prepare explained ({types}) as {statement}"
    )))
    .execute(&mut *tx)
    .await?;
    let plan = sqlx::query_as::<Postgres, (String,)>(sqlx::AssertSqlSafe(format!(
        "explain (analyze, buffers, costs off) execute explained({args})"
    )))
    .fetch_all(&mut *tx)
    .await?;
    sqlx::query("deallocate explained")
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(plan
        .into_iter()
        .map(|(line,)| line)
        .collect::<Vec<_>>()
        .join("\n"))
}

/// The instant a window counts back from: [`EffectiveFilters::now`] bound
/// where a test handed one (#2924), the database's `now()` where the app
/// asks. Bound once a window, just before its days, so the placeholders stay
/// in the order the statement reads them.
fn window_end(builder: &mut Builder, filters: &EffectiveFilters) -> String {
    filters.now.map_or_else(
        || "now()".to_owned(),
        |now| format!("{}::timestamptz", builder.param(Bind::Time(now))),
    )
}

/// The largest `updated:` window the statement may ask Postgres for.
///
/// `now() - make_interval(days => $n)` has to land inside `timestamptz`, which
/// bottoms out at 4713 BC -- about 2.4 million days back. Past that the server
/// raises `timestamp out of range`, and the launcher turns a typo into an
/// `IpcErrorCode::Internal` on its hot path.
///
/// Roughly 2,700 years, which is longer than any corpus and comfortably inside
/// the range. The exact number does not matter; that it is a **clamp** and not
/// a saturation does. Saturating at `i32::MAX` is the worst possible choice --
/// that value is itself guaranteed to throw.
const MAX_UPDATED_WITHIN_DAYS: i32 = 1_000_000;

/// A day count Postgres can subtract from `now()`.
///
/// Clamped here rather than in the parser, and deliberately so: `SearchFilters`
/// arrives from the frontend, so a **chip** carrying `updated_within_days:
/// 4_294_967_295` never passes through `query::duration_days` at all. The
/// engine's limit belongs at the engine's edge, which is the only place every
/// caller goes through.
fn clamp_days(days: u32) -> i32 {
    i32::try_from(days)
        .unwrap_or(MAX_UPDATED_WITHIN_DAYS)
        .min(MAX_UPDATED_WITHIN_DAYS)
}

/// A match's rank while the last word may still be a prefix, for a corpus
/// whose index is `{fts}`.
///
/// `to_tsvector` gives a hyphenated compound a lexeme for the whole and one
/// for each part (`payout-service` is `payout-servic`, `payout` and
/// `servic`), so the prefix `payout:*` matches the name twice. Before #611 a
/// row named `payout-service` scored 2 where a row named `payout` scored 1.
/// The first part is a lexeme of its own, so a row that holds the typed
/// words *whole* (`q.whole`, the same query with no prefix) is ranked by
/// them, and the compound adds nothing.
///
/// A row that matches only as a prefix is ranked as before: the word is not
/// finished yet, or the row holds only longer words. Two costs follow, both
/// the price of keeping this a query and not a migration of every `fts`
/// column. While a word is unfinished, a compound still counts it twice. And
/// a row that holds the word whole is ranked without the longer words it
/// also holds, so typing `pay` ranks `pay payment` by `pay` alone.
///
/// Matching is untouched: `{fts} @@ q.tsq` decides which rows come back,
/// this only decides their order.
const RANK_WHOLE: &str = "case when {fts} @@ q.whole then ts_rank_cd({fts}, q.whole)\n              else ts_rank_cd({fts}, q.tsq) end";

/// Whether a name of a match begins with the typed characters (`q.c`), as a
/// rank of 1 or 0, for a corpus whose index is `{fts}` and that stores no
/// characters of its own ([`letter_sql`]): the first lexeme of its weight-A
/// half, the one at the lowest position, which is its title's first word.
/// The notes, the assets, the routes, the views, the sets and the saved
/// lists: tens of rows each, lexed when they were written.
const LEADS: &str = "coalesce((select left(u.lexeme, length(q.c)) from unnest(ts_filter({fts}, '{a}')) u\n                          order by u.positions[1], u.lexeme limit 1) = q.c, false)::int::real";

/// [`LEADS`] for the mirror read with no stored character
/// ([`letter_sql_unstored`]): the lead `sync.name_prefixes` gives the row,
/// the function `sync.item_initial`'s rows are written by (migration `0094`).
#[cfg_attr(not(any(test, feature = "test-util")), allow(dead_code))]
const LEADS_UNSTORED: &str = "coalesce((select n.leads from sync.name_prefixes(sx.fts_a, i.title, i.kind, i.entity_id, i.key_cell) n\n                          where n.initial = q.c), false)::int::real";

/// Whether a match is *named* exactly what was typed, for a corpus whose
/// title is `{title}`: the title, lexed as the index lexes it, is the typed
/// words and nothing else.
///
/// Once a compound no longer counts twice, `payout` and `payout-service` tie
/// for `payout` and recency would decide; story 25 asks for *"the thing
/// named what I typed"* first. So this is the ordering's second key, read
/// only between equal ranks: a body that says the word four times still
/// beats a name that is the word (story 26 rules out a title tier). Lexemes
/// and not text, so `Payouts` is named `payout`, and both sides are sorted
/// and distinct arrays (`tsvector_to_array`), so word order does not matter.
///
/// The title and not the index's weight-A lexemes: the title is short, where
/// reading a slice of `fts` would detoast a whole body's vector once more per
/// match, and it is the name a reader sees whatever else a migration adds to
/// weight A.
///
/// A title that holds a `/` is also named by the text after its last `/`
/// (#621): the parser reads `tidewater/payout` as one file-path lexeme, so
/// the whole title names nothing a bare word can type, and `payout` would
/// leave `tidewater/payout` and `tidewater/payout-service` to recency. The
/// last segment and not every segment, so `tidewater` names none of the
/// owner's repos; and no kind is named, so a branch `feature/payout` is named
/// `payout` by the same rule. The guard is for cost, not meaning: with no `/`,
/// `split_part` returns the whole title and the second half can only repeat
/// the first, so a planner that skips the guard changes no answer.
///
/// **Lexed per match**, and so only for a corpus that stores no lexemes of
/// its own (`Corpus::named`, #1650): the notes, the assets and the routes. The
/// mirror stores this expression's two halves, and a ticket's key lexed the
/// same way, as columns (migration `0056`), and compares those, because a
/// word in every row of the mirror made this a fifth of the statement.
const NAMED: &str = "(tsvector_to_array(to_tsvector('english', {title})) = q.words\n              or (strpos({title}, '/') > 0\n                  and tsvector_to_array(to_tsvector('english', split_part({title}, '/', -1))) = q.words))";

/// The result ordering, qualified with `prefix` (`""`, `"m."` or `"d."`).
///
/// `entity_id` is the last key on purpose: rank ties and identical timestamps
/// are common in a mirror written by one transaction, and without a total order
/// the page a user pages through is not stable between two identical queries.
fn order_by(prefix: &str, ranked: bool, nullable: bool) -> String {
    let nulls = if nullable { " nulls last" } else { "" };
    let mut keys = Vec::new();
    if ranked {
        keys.push(format!("{prefix}rank desc{nulls}"));
        // Only between equal ranks, so a name is never a tier of its own
        // (story 26): see `NAMED`.
        keys.push(format!("{prefix}named desc{nulls}"));
    }
    keys.push(format!("{prefix}item_updated_at desc nulls last"));
    keys.push(format!("{prefix}entity_id"));
    keys.join(", ")
}

/// Accumulates the arguments a generated statement reads.
#[derive(Default)]
struct Builder {
    binds: Vec<Bind>,
    /// The placeholder the statement already binds the declarations at, for
    /// one built around a statement that binds them itself ([`board_sql`]);
    /// `None` and a filter that reads them binds its own.
    declarations: Option<String>,
}

impl Builder {
    /// The placeholder a filter reads the declarations from: the one the
    /// statement already has, or a new bind of `filters`' own.
    fn declarations(&mut self, filters: &EffectiveFilters) -> String {
        match &self.declarations {
            Some(placeholder) => placeholder.clone(),
            None => self.param(Bind::Json(filters.declarations.as_param())),
        }
    }

    /// Push a value and get back the placeholder that reads it.
    ///
    /// The only way to add a bind, which is what makes it impossible for a
    /// placeholder to drift from its argument.
    fn param(&mut self, bind: Bind) -> String {
        self.binds.push(bind);
        format!("${}", self.binds.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::corpus::LIVE_ITEM;

    /// Every single-quoted literal the builder is allowed to emit.
    ///
    /// The point of the list is that it is *closed*: a generated statement that
    /// contains a quoted string not named here is either a new static fragment
    /// nobody reviewed, or -- the case that matters -- user text that reached
    /// the SQL instead of the bind list.
    /// The four after the first four are the path line's (#284, #596): the
    /// three `jsonb_typeof` comparands its declared reads guard on, and the
    /// separator it joins a path with. They are `concat!`ed `&'static str`s
    /// inside `knobas_core`'s macros, so no value can reach them -- and naming
    /// them here is what keeps this list closed rather than widened. (#284's
    /// `ancestor_path_read!` also emitted `'ancestors'` and `'title'`; #646
    /// retired it, and the list lost the two keys with it.)
    const ALLOWED_LITERALS: &[&str] = &[
        "english",
        ":*",
        "",
        " — ",
        "array",
        "object",
        "string",
        " \u{203a} ",
        // `path_line_read!`'s declaration keys (#596): the keys a parent
        // declaration is read by, and the empty array its guards fall back to.
        "parent",
        "kind",
        "at",
        "names",
        "[]",
        // `declared_state!`'s (#666): the declaration keys a state is read
        // by, the two value types it matches, the chip's two keys, and the
        // empty path `#>>` reads a jsonb scalar's text through.
        "state",
        "values",
        "value",
        "boolean",
        "text",
        "tone",
        "{}",
        // and the type an absent tone reads as (spec #2463): a value its map
        // declares without a tone matches.
        "null",
        // and the key of the path a candidate's chip text is read at instead
        // of its value (#2468: Jira's category, drawn as the status name).
        "text_at",
        // `NAMED`'s last-segment half (#621): the separator a slashed title
        // is split on.
        "/",
        // `body_text_shown!` (#860): the Docs-search marks' pattern and the
        // flag that drops every one.
        "[\\x1d\\x1f][^\\n]*\\n?|\\x1e",
        "g",
        // The ticket keys' declared reads (#811): the declaration field each
        // key reads, a list path's `entry`, and the one sprint state
        // `sprint:current` asks for.
        "project_key",
        "project_name",
        // `project:`'s stored chain (#1019): each project's key in
        // `sync.item_project.path`, by key and by name.
        "key",
        "name",
        "status_name",
        "issue_type",
        "priority",
        "assignee",
        "labels",
        "sprint_state",
        "entry",
        "active",
        // `has:`'s reader (#815), `knobas_core::ticket_signals!`: the kinds
        // it reads, the relation it walks, the reviewers field, the four
        // signals' kinds, words and tones, and the pull request's number.
        // Its builds are the kinds a source frames a run
        // (`knobas_core::run_kinds!`, #2706), read by the frame word.
        "ticket",
        "ctx",
        "run",
        "pr",
        "blocks",
        "reviewers",
        "#([0-9]+)$",
        "failing-build",
        "build failed",
        "err",
        "blocker",
        "blocked by ",
        ":",
        "open-pr",
        "PR #",
        " open",
        "PR open",
        "info",
        "review-for-me",
        "review asked of you",
        "warn",
        // A pipeline's path line and state (#2422, `corpus::mirror_path!` and
        // `mirror_state!`): the frame key and word, its chain of groups, and the
        // declaration key its runs name it by.
        "frame",
        "pipeline",
        "group_path",
        // The key a drawn row's stored list row is read under
        // (`knobas_core::row_key_of!`, `corpus::stored_row_or!`): the parts
        // of a kind's declaration `sync.row_paths` names that no fragment
        // above does.
        "head",
        "head_repo",
        "default_branch",
    ];

    fn filters(
        sources: &[&str],
        kinds: &[&str],
        days: Option<u32>,
        authors: &[&str],
    ) -> EffectiveFilters {
        EffectiveFilters {
            sources: sources.iter().map(|s| (*s).to_owned()).collect(),
            kinds: kinds.iter().map(|s| (*s).to_owned()).collect(),
            updated_within_days: days,
            mine: !authors.is_empty(),
            identity_authors: authors.iter().map(|s| (*s).to_owned()).collect(),
            named_authors: Vec::new(),
            ..EffectiveFilters::default()
        }
    }

    /// Every `'...'` run in a statement, in order.
    fn literals(sql: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut rest = sql;
        while let Some(start) = rest.find('\'') {
            rest = &rest[start + 1..];
            let end = rest.find('\'').expect("an unterminated literal");
            out.push(rest[..end].to_owned());
            rest = &rest[end + 1..];
        }
        out
    }

    /// Every `$n`, in order of first appearance.
    fn placeholders(sql: &str) -> Vec<usize> {
        let mut seen: Vec<usize> = Vec::new();
        let bytes = sql.as_bytes();
        for (index, byte) in bytes.iter().enumerate() {
            if *byte != b'$' {
                continue;
            }
            let digits: String = sql[index + 1..]
                .chars()
                .take_while(char::is_ascii_digit)
                .collect();
            if digits.is_empty() {
                continue;
            }
            let n: usize = digits.parse().expect("a number");
            if !seen.contains(&n) {
                seen.push(n);
            }
        }
        seen
    }

    /// A browse reads no run log beside the mirror, whose rows its pipelines
    /// already are (#3166), and reads them where they are all it is asked of.
    #[test]
    fn a_browse_reads_the_run_logs_only_without_the_mirror() {
        let browse = |corpora: &[&Corpus]| {
            let built = search_sql(corpora, None, false, &filters(&[], &[], None, &[]), 10, 40);
            // The match stage alone: a drawn row reads its pipeline's log.
            let (matched, _) = built.sql().split_once("totals as").expect("a match stage");
            matched.contains("sync.pipeline_log")
        };
        assert!(!browse(crate::corpus::ALL));
        assert!(browse(&[&crate::corpus::PIPELINE_LOG]));
    }

    #[test]
    fn user_text_never_enters_the_sql_string() {
        let evil = "'; drop schema knobas cascade; --";
        let built = search_sql(
            &[&LIVE_ITEM],
            Some(evil),
            false,
            &filters(&[evil], &[evil], None, &[evil]),
            10,
            50,
        );
        assert!(!built.sql.contains("drop schema"), "{}", built.sql);
        assert!(!built.sql.contains(evil), "{}", built.sql);
        // Stronger than "does not contain that string": the set of literals in
        // the statement is closed, so *no* user text can be hiding in it.
        for literal in literals(&built.sql) {
            assert!(
                ALLOWED_LITERALS.contains(&literal.as_str()),
                "unexpected literal {literal:?} in\n{}",
                built.sql
            );
        }
        // Everything the user typed arrived as a bind instead.
        assert!(
            built
                .binds
                .iter()
                .any(|bind| matches!(bind, Bind::Text(text) if text == evil))
        );
        assert!(
            built
                .binds
                .iter()
                .any(|bind| matches!(bind, Bind::Texts(values) if values == &[evil.to_owned()]))
        );
    }

    /// The ticket keys (#811) hold the same line: whatever was typed as a
    /// value travels as a bind, in every key and either sign, and the
    /// statement's literals stay the closed list.
    #[test]
    fn a_ticket_key_value_never_enters_the_sql_string() {
        use crate::query::{FieldFilter, FieldKey};
        let evil = "'; drop schema knobas cascade; --";
        let fields = FieldKey::ALL
            .into_iter()
            .enumerate()
            .map(|(n, key)| FieldFilter {
                key,
                negated: n % 2 == 1,
                values: vec![evil.to_owned()],
                within_days: (key == FieldKey::Assigned).then_some(7),
                me: vec![evil.to_owned()],
            })
            .collect();
        let built = search_sql(
            &[&LIVE_ITEM],
            None,
            false,
            &EffectiveFilters {
                fields,
                // `under:` beside them reads the same declarations bind.
                under: vec![evil.to_owned()],
                // A window of each sort, counted back from a handed instant
                // (#2924): each binds it beside its days, in order.
                updated_within_days: Some(7),
                now: Some("2026-03-02T12:00:00Z".parse().unwrap()),
                ..EffectiveFilters::default()
            },
            10,
            50,
        );
        assert!(!built.sql.contains("drop schema"), "{}", built.sql);
        for literal in literals(&built.sql) {
            assert!(
                ALLOWED_LITERALS.contains(&literal.as_str()),
                "unexpected literal {literal:?} in\n{}",
                built.sql
            );
        }
        // One declarations bind, shared by every key, `under:` and the path line.
        assert_eq!(
            built
                .binds
                .iter()
                .filter(|b| matches!(b, Bind::Json(_)))
                .count(),
            1
        );
        // The handed instant, once for `updated:` and once for `assigned:`.
        assert_eq!(
            built
                .binds
                .iter()
                .filter(|b| matches!(b, Bind::Time(_)))
                .count(),
            2
        );
        assert!(!built.sql.contains("now()"), "{}", built.sql);
        assert_eq!(
            placeholders(&built.sql),
            (1..=built.bind_count()).collect::<Vec<_>>()
        );
    }

    /// The app hands no instant (#2924): its windows count back from the
    /// database's `now()` as they did before the seam, no instant is bound,
    /// and an `assigned:` key with no window still reads `now()`, not a
    /// `null` the server cannot subtract an interval from.
    #[test]
    fn the_app_s_windows_count_back_from_the_database_s_now() {
        use crate::query::{FieldFilter, FieldKey};
        let assigned = |within_days| FieldFilter {
            key: FieldKey::Assigned,
            negated: false,
            values: vec!["mara".to_owned()],
            within_days,
            me: Vec::new(),
        };
        for (within_days, updated, window) in [
            (Some(7), Some(7), "now() - make_interval(days => $"),
            (None, None, "now() - make_interval(days => null::int)"),
        ] {
            let built = search_sql(
                &[&LIVE_ITEM],
                None,
                false,
                &EffectiveFilters {
                    fields: vec![assigned(within_days)],
                    updated_within_days: updated,
                    ..EffectiveFilters::default()
                },
                10,
                50,
            );
            assert!(
                !built.binds.iter().any(|b| matches!(b, Bind::Time(_))),
                "the app bound an instant: {}",
                built.sql
            );
            assert!(built.sql.contains(window), "{}", built.sql);
            assert!(!built.sql.contains("null - make_interval"), "{}", built.sql);
            assert_eq!(
                placeholders(&built.sql),
                (1..=built.bind_count()).collect::<Vec<_>>()
            );
        }
    }

    /// The statement of a word's first characters ([`letter_sql`]) is held
    /// to the same two rules: what was typed is a bind, the literals are the
    /// closed list and the one its own fragment adds, and the placeholders
    /// are dense and in order. And what the stored characters do not hold is
    /// not asked of them.
    #[test]
    fn a_typed_character_never_enters_the_sql_string() {
        // One character, and the one that would end a literal.
        let evil = "'";
        let hostile = EffectiveFilters {
            pipeline_kinds: vec![evil.to_owned()],
            hidden_kinds: vec![evil.to_owned()],
            // Names alone: a letter's statement reads no text to leave out.
            names_only_kinds: vec![evil.to_owned()],
            ..filters(&[evil], &[evil], Some(7), &[])
        };
        let built = letter_sql(&[&LIVE_ITEM], evil, &hostile, 10, 40).expect("names answer it");
        let allowed: Vec<&str> = ALLOWED_LITERALS.iter().copied().chain(["simple"]).collect();
        for literal in literals(&built.sql) {
            assert!(
                allowed.contains(&literal.as_str()),
                "unexpected literal {literal:?} in\n{}",
                built.sql
            );
        }
        assert_eq!(
            placeholders(&built.sql),
            (1..=built.bind_count()).collect::<Vec<_>>(),
            "{}",
            built.sql
        );
        assert!(
            built
                .binds
                .iter()
                .any(|bind| matches!(bind, Bind::Text(text) if text == evil))
        );
        // The mirror's rows come off the stored characters and no vector.
        assert!(
            built.sql.contains("from sync.item_initial sx"),
            "{}",
            built.sql
        );
        assert!(!built.sql.contains("ts_rank_cd"), "{}", built.sql);
        assert!(!built.matches_narrowly());
        // A kind the query hides or does not ask for is left out before a
        // row of it is read: its rows would each be read to be refused.
        assert!(
            built
                .sql
                .contains("where lk.kind is not null and lk.kind <> all($3) and lk.kind = any($5)"),
            "{}",
            built.sql
        );

        // An author, a parent, a reach, a name glob or a ticket key asks what
        // the stored characters do not hold.
        use crate::query::{FieldFilter, FieldKey};
        let plain = EffectiveFilters::default();
        for asked in [
            filters(&[], &[], None, &["me"]),
            EffectiveFilters {
                under: vec!["payout".to_owned()],
                ..plain.clone()
            },
            EffectiveFilters {
                reach: vec!["jira:PAY-1".to_owned()],
                ..plain.clone()
            },
            EffectiveFilters {
                names: vec!["pay*".to_owned()],
                ..plain.clone()
            },
            EffectiveFilters {
                fields: vec![FieldFilter {
                    key: FieldKey::Status,
                    negated: false,
                    values: vec!["Done".to_owned()],
                    within_days: None,
                    me: Vec::new(),
                }],
                ..plain.clone()
            },
        ] {
            assert!(
                letter_sql(&[&LIVE_ITEM], "p", &asked, 10, 40).is_none(),
                "{asked:?}"
            );
        }
        assert!(letter_sql(&[&LIVE_ITEM], "p", &plain, 10, 40).is_some());
    }

    /// The statements of the long-words pass ([`probe_sql`],
    /// [`kept_search_sql`], [`broad_sql`]) are held to the same two rules:
    /// what was typed is a bind, the literals are the closed list, and the
    /// placeholders are dense and in order. Each is one text whatever was
    /// typed, which is what lets its plan be kept, and reads the typed words
    /// off a materialized `q`. And what the narrow relations do not hold is
    /// not asked of them.
    #[test]
    fn a_word_many_rows_hold_never_enters_the_sql_string() {
        let evil = "'; drop table sync.item; --";
        let hostile = |titles: bool| EffectiveFilters {
            titles,
            pipeline_kinds: vec![evil.to_owned()],
            hidden_kinds: vec![evil.to_owned()],
            // Settings › Search's cleared boxes (D13): bound, never spelled.
            names_only_kinds: vec![evil.to_owned()],
            no_logs: true,
            ..filters(&[evil], &[evil], Some(7), &[])
        };
        let corpora = [&crate::corpus::LIVE_ITEM_FILLED];
        let every = |word: &str| -> Vec<(&'static str, SearchSql)> {
            let mut built = Vec::new();
            for titles in [false, true] {
                let asked = hostile(titles);
                built.push((
                    "probe",
                    probe_sql(word, true, &asked, 2_000).expect("narrow"),
                ));
                built.push((
                    "kept",
                    kept_search_sql(&corpora, word, true, &asked, 10, 40).expect("narrow"),
                ));
                for names in [Names::Ranked, Names::Newest] {
                    built.push((
                        "broad",
                        broad_sql(&corpora, word, true, &asked, 10, 40, names, 500, 2_000)
                            .expect("narrow"),
                    ));
                }
            }
            built
        };
        let other = every("payout");
        // The closed list, and the one mark a kept `q` looks for: a word
        // left out.
        let allowed: Vec<&str> = ALLOWED_LITERALS.iter().copied().chain(["!"]).collect();
        for ((what, built), (_, same)) in every(evil).into_iter().zip(other) {
            for literal in literals(&built.sql) {
                assert!(
                    allowed.contains(&literal.as_str()),
                    "{what}: unexpected literal {literal:?} in\n{}",
                    built.sql
                );
            }
            assert_eq!(
                placeholders(&built.sql),
                (1..=built.bind_count()).collect::<Vec<_>>(),
                "{what}:\n{}",
                built.sql
            );
            assert!(
                built
                    .binds
                    .iter()
                    .any(|bind| matches!(bind, Bind::Text(text) if text == evil)),
                "{what}"
            );
            // One text whatever was typed, the words read once.
            assert_eq!(built.sql, same.sql, "{what}");
            assert!(
                built.sql.contains("q as materialized ("),
                "{what}:\n{}",
                built.sql
            );
            assert!(built.matches_narrowly(), "{what}");
        }

        // The broad statement's reads, each spelled for the way it is made.
        let everything = hostile(false);
        let ranked = broad_sql(
            &corpora,
            "payout",
            true,
            &everything,
            10,
            40,
            Names::Ranked,
            500,
            2_000,
        )
        .expect("narrow");
        // The names off their own index, ranked; the walk off the empty
        // start's, its match wrapped so that no index answers it.
        let names = &ranked.sql[ranked.sql.find("names as materialized").unwrap()
            ..ranked.sql.find("named_kinds as").unwrap()];
        assert!(names.contains("where sx.fts_a @@ q.tsq"), "{names}");
        assert!(names.contains("ts_rank_cd(sx.fts, q.whole)"), "{names}");
        let walk = &ranked.sql[ranked.sql.find("\nwalk as materialized").unwrap()
            ..ranked.sql.find("walk_sparse as (").unwrap()];
        assert!(
            walk.contains("where ii.initial = '' and ii.kind = k.kind and ii.leads"),
            "{walk}"
        );
        assert!(walk.contains("coalesce(sx.fts @@ q.tsq, false)"), "{walk}");
        assert!(
            walk.contains("not coalesce(sx.fts_a @@ q.tsq, false)"),
            "{walk}"
        );
        assert!(!walk.contains("and sx.fts @@ q.tsq"), "{walk}");
        assert!(!walk.contains("ts_rank"), "{walk}");
        // A kind the query hides, leaves to its names (D13) or does not ask
        // for is not walked, and nor is one the names fill: its rows would be
        // read to be cut.
        assert!(
            walk.contains(
                "where k.kind is not null\n     and k.kind <> all($5)\n     and k.kind = any($7)\n     \
                 and k.kind <> all($9)\n     \
                 and coalesce((select nk.held from named_kinds nk where nk.raw = k.kind), 0) < $10"
            ),
            "{walk}"
        );
        // Newest names: no rank read.
        let newest = broad_sql(
            &corpora,
            "payout",
            true,
            &everything,
            10,
            40,
            Names::Newest,
            500,
            2_000,
        )
        .expect("narrow");
        let names = &newest.sql[newest.sql.find("name_walk as materialized").unwrap()
            ..newest.sql.find("named_kinds as").unwrap()];
        assert!(!names.contains("ts_rank"), "{names}");
        assert!(names.contains("1::real as rank"), "{names}");
        // Each kind walked newest first for its names, a match no index
        // answers, and the names' index read for a kind the walk ran out of
        // rows in.
        assert!(
            names.contains("where ii.initial = '' and ii.kind = k.kind and ii.leads"),
            "{names}"
        );
        assert!(
            names.contains("and coalesce(sx.fts_a @@ q.tsq, false)"),
            "{names}"
        );
        assert!(names.contains("where sx.fts_a @@ q.tsq"), "{names}");
        // Nor the whole vector, where the query leaves no word out.
        assert!(
            names.contains("and (q.plain or coalesce(sx.fts @@ q.tsq, false))"),
            "{names}"
        );
        // Under *Titles* the names are the question: no walk at all.
        let titled = broad_sql(
            &corpora,
            "payout",
            true,
            &hostile(true),
            10,
            40,
            Names::Ranked,
            500,
            2_000,
        )
        .expect("narrow");
        assert!(!titled.sql.contains("sync.item_initial"), "{}", titled.sql);
        assert!(titled.sql.starts_with("with\n"), "{}", titled.sql);
        assert!(ranked.sql.starts_with("with recursive\n"), "{}", ranked.sql);
        // A kind's total is the rows the answer holds of it.
        assert!(
            ranked
                .sql
                .contains("select kind, least(count(*), $10) as kind_total from m group by kind"),
            "{}",
            ranked.sql
        );

        // An author is a filter of the copy (`0122`): bound, in every read.
        let hers = filters(&[], &[], None, &[evil]);
        for built in [
            probe_sql("payout", true, &hers, 2_000),
            kept_search_sql(&corpora, "payout", true, &hers, 10, 40),
            broad_sql(
                &corpora,
                "payout",
                true,
                &hers,
                10,
                40,
                Names::Ranked,
                500,
                2_000,
            ),
            broad_sql(
                &corpora,
                "payout",
                true,
                &hers,
                10,
                40,
                Names::Newest,
                500,
                2_000,
            ),
        ] {
            let built = built.expect("narrow");
            assert!(built.matches_narrowly());
            assert!(built.sql.contains("sx.author = any("), "{}", built.sql);
            assert!(!built.sql.contains("drop table"), "{}", built.sql);
        }
        // Of copies that do not all hold theirs it reads the mirror's own row.
        let unfilled = [&crate::corpus::LIVE_ITEM_FILLED_UNAUTHORED];
        let joined = search_sql(&unfilled, Some("payout"), true, &hers, 10, 40);
        assert!(!joined.matches_narrowly());
        assert!(joined.sql.contains("i.author = any("), "{}", joined.sql);

        // A parent, a reach and a name glob read the mirror's own row, and a
        // ticket key is ranked whole: none is counted and bounded.
        use crate::query::{FieldFilter, FieldKey};
        let plain = EffectiveFilters::default();
        for asked in [
            EffectiveFilters {
                under: vec!["payout".to_owned()],
                ..plain.clone()
            },
            EffectiveFilters {
                reach: vec!["jira:PAY-1".to_owned()],
                ..plain.clone()
            },
            EffectiveFilters {
                names: vec!["pay*".to_owned()],
                ..plain.clone()
            },
            EffectiveFilters {
                fields: vec![FieldFilter {
                    key: FieldKey::Status,
                    negated: false,
                    values: vec!["Done".to_owned()],
                    within_days: None,
                    me: Vec::new(),
                }],
                ..plain.clone()
            },
        ] {
            assert!(
                probe_sql("payout", true, &asked, 2_000).is_none(),
                "{asked:?}"
            );
            assert!(
                kept_search_sql(&corpora, "payout", true, &asked, 10, 40).is_none(),
                "{asked:?}"
            );
            assert!(
                broad_sql(
                    &corpora,
                    "payout",
                    true,
                    &asked,
                    10,
                    40,
                    Names::Ranked,
                    500,
                    2_000
                )
                .is_none(),
                "{asked:?}"
            );
        }
    }

    /// **D8: the picker's statement holds the builder's two rules**: every
    /// value a bind (the ids, the ranks, every filter) and the literals the
    /// closed list, placeholders in order, and one text whatever was picked.
    #[test]
    fn the_picked_rows_statement_keeps_every_value_in_the_bind_list() {
        let evil = "'; drop schema knobas cascade; --";
        let asked = filters(&[evil], &[evil], Some(7), &[evil]);
        let built = picked_sql(
            &[evil.to_owned(), "gt:2".to_owned()],
            &[0.9, -0.2],
            &asked,
            10,
            80,
        );
        assert!(!built.sql.contains("drop schema"), "{}", built.sql);
        for literal in literals(&built.sql) {
            assert!(
                ALLOWED_LITERALS.contains(&literal.as_str()),
                "unexpected literal {literal:?} in\n{}",
                built.sql
            );
        }
        assert_eq!(
            placeholders(&built.sql),
            (1..=built.binds.len()).collect::<Vec<_>>(),
            "{}",
            built.sql
        );
        assert_eq!(
            built.binds[0],
            Bind::Texts(vec![evil.to_owned(), "gt:2".to_owned()])
        );
        assert_eq!(built.binds[1], Bind::Reals(vec![0.9, -0.2]));
        // One text for any ids: a plan a connection.
        let other = picked_sql(&["x:1".to_owned()], &[0.1], &asked, 10, 80);
        assert_eq!(other.sql, built.sql);
        // Ranked, read by key, live by the two probes, and no `q`.
        assert!(built.sql.contains("rank desc"), "{}", built.sql);
        assert!(
            built
                .sql
                .contains("join sync.item i on i.entity_id = x.entity_id")
        );
        assert!(
            built
                .sql
                .contains("knobas.entity e where e.id = i.entity_id")
        );
        assert!(!built.sql.contains("typed_query"));
    }

    /// An `updated:` window Postgres cannot subtract must be clamped, never
    /// saturated.
    ///
    /// `updated:99999999d` is one paste away and parses to exactly that. The
    /// old code bound `i32::MAX`, which is *guaranteed* to raise `timestamp out
    /// of range` -- so the saturation turned a harmless over-wide filter into
    /// an error on the launcher's hot path.
    #[test]
    fn an_over_wide_updated_window_is_clamped_rather_than_saturated() {
        assert_eq!(clamp_days(7), 7);
        assert_eq!(
            clamp_days(MAX_UPDATED_WITHIN_DAYS.cast_unsigned()),
            MAX_UPDATED_WITHIN_DAYS
        );
        for days in [99_999_999_u32, u32::MAX, i32::MAX.cast_unsigned()] {
            assert_eq!(clamp_days(days), MAX_UPDATED_WITHIN_DAYS, "{days}");
        }
        let built = search_sql(
            &[&LIVE_ITEM],
            Some("x"),
            false,
            &EffectiveFilters {
                updated_within_days: Some(u32::MAX),
                ..EffectiveFilters::default()
            },
            10,
            50,
        );
        assert!(built.binds.contains(&Bind::I32(MAX_UPDATED_WITHIN_DAYS)));
        assert!(!built.binds.contains(&Bind::I32(i32::MAX)));
    }
}
