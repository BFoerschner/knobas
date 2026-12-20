//! The exit criterion, as a gate anyone can re-run.
//!
//! Spec §14: *"Local search < 100 ms for ~100 k items"*, and M1's exit
//! criterion (interfaces §6.3): *"< 100 ms measured over a ≥ 100 k-item seeded
//! corpus (a bench, not a claim)"*.
//!
//! The tests here are `#[ignore]`d. Seeding 100 k rows costs tens of seconds,
//! and a timing assertion on a shared CI runner is a coin flip rather than a
//! signal -- so they are run deliberately:
//!
//! ```text
//! cargo test -p knobas-search --test perf -- --ignored --nocapture
//! ```
//!
//! # Read the method before the numbers
//!
//! **`ANALYZE` is not enough for a GIN benchmark; the index must be
//! `VACUUM`ed** -- [`knobas_search::testing::seed_corpus`] owns that, and its
//! module docs carry the measured reason. The severity of skipping it is
//! **not** a trend: fresh single loads in this stream's record inflated 182×
//! at 12,800 rows and 86.5× at 300,000, with 58.8× and 24.2× in between. There
//! is no size exemption; a large fixture that looks sane is the trap.
//!
//! [`the_artifact_this_harness_is_built_to_avoid`] measures that directly on
//! *this* fixture rather than citing the record, so the harness's own
//! preparation step is a thing with evidence behind it and not a comment.
//!
//! # Take it on a machine that is doing nothing else
//!
//! Every budget in this file is wall-clock. Load changes none of what
//! [`the_match_set_is_not_joined_row_by_row`],
//! [`the_saved_lists_are_read_and_not_counted`],
//! [`a_word_with_an_author_reads_what_a_word_in_a_source_reads`],
//! [`a_rare_author_reads_their_own_items`],
//! [`a_date_that_moves_writes_no_index_of_the_copy`],
//! [`a_word_with_a_key_is_matched_in_the_search_copy`],
//! [`an_undeclared_key_opens_no_row`] and
//! [`a_browse_looks_none_of_its_items_up`] count, buffers and rows, and all of the
//! rest. On a machine carrying another agent's
//! `just check` this file fails on cases that have never been near the budget:
//! `browse, no text` was measured at 27 ms and at **429 ms** on the same tree
//! within an hour of each other on 2026-09-08.
//! `the_plan_does_not_decay_after_the_fifth_execution`'s doc comment
//! records the same lesson from the other direction, where load made a real
//! regression pass. Check the load average before quoting a number from here.
//!
//! # A curve, not a point
//!
//! [`search_is_under_a_hundred_milliseconds_over_a_hundred_thousand_items`]
//! seeds three sizes and prints all three, because flat-per-unit against
//! growing is what distinguishes a real cost from an artifact -- and because
//! every claim this stream has had to retract was a single point. The
//! assertion is on the 100 k reading, which is what the exit criterion names.
//!
//! # Fixture, stated
//!
//! Deterministic, no RNG. Five kinds, three sources, three authors, a
//! two-word title and a **20-word body** per row drawn from a **512-word**
//! filler space, with the domain markers placed on top at declared
//! frequencies. Text richness is the variable that decides the headline (this
//! stream measured 57 ms and 174 ms for one statement on two fixtures
//! differing only in richness), so it is stated here rather than left to be
//! inferred -- and [`knobas_search::testing`] is where the frequencies live,
//! measured by `match_count` rather than asserted from this comment.
//!
//! This paragraph described a **25-word body from a 20-word vocabulary** until
//! the rebase that opened the PR. That was the *rejected* generator -- the one
//! on which `tombstone` ("rare word") matched 60,000 rows of 100,000. The
//! fixture had been replaced and its description had not, in the one file
//! whose stated purpose is to say what the fixture is.
//!
//! ## Which fixture each test builds, and why they differ (#541)
//!
//! The two budget gates measure the **mirror**: they seed
//! [`knobas_search::testing::seed_corpus`] and nothing else, because what they
//! are held to is spec §14's *"~100 k items"* and a curve over corpus size.
//! [`the_estate_is_under_the_same_budget_beside_a_hundred_thousand_items`] adds
//! [`testing::seed_estate`] beside it, because #436's claim is about the estate.
//!
//! [`the_match_set_is_not_joined_row_by_row`] needs a third thing again: it
//! pins what a search **reads**, and a plan is only a plan over relations the
//! planner has rows in. So it seeds every corpus the launcher unions, and
//! [`assert_every_branch_has_rows`] refuses to measure anything until each of
//! them answers. It has twice measured a statement the app had stopped running
//! (#541, #3062), so it now counts what the app's own searches touch.
//!
//! **One database, so what a test seeds the later ones inherit.**
//! `knobas_db::test_util` gives this *binary* one database (five tests take one
//! of their own) and libtest runs the
//! tests in name order, which puts the two budget gates and the estate test
//! before the plan pin and
//! [`the_plan_does_not_decay_after_the_fifth_execution`] after it. So the
//! budget readings are taken on the mirror alone as they always were, and the
//! decay test now runs over the notes as well -- which costs it nothing it
//! measures, because what it asserts is a *ratio* between halves of one run and
//! not an absolute time. Anything added here that a budget gate must not see
//! has to seed later in the alphabet than that gate, and this paragraph is
//! where that fact lives.
//!
//! ## The saved lists are not timed (#3110)
//!
//! `smart_lists` counted every list over every corpus until #3110, for a number
//! nothing drew, and this file timed it and read `saved::MAX_SAVED_LISTS` off
//! the curve. It reads the table now, whatever the mirror holds, and
//! [`the_saved_lists_are_read_and_not_counted`] holds that by its buffers.

use std::time::Instant;

use knobas_search::corpus;
use knobas_search::query::EffectiveFilters;
use knobas_search::{
    KindCatalog, RawHit, SearchFilters, SearchQuery, Searcher, group, saved, sql, testing,
};

/// The budget, from spec §14.
const BUDGET_MS: u128 = 100;

/// The exit criterion's corpus size, and the two smaller points of the curve.
const SIZES: [i64; 3] = [25_000, 50_000, 100_000];

/// How many notes the plan pin's fixture carries.
///
/// An **upper bound**, which is what `ESTATE_SHAPE` is chosen to be and for the
/// same reason: the number a branch is measured against has to be one no
/// installation will exceed, not a plausible one. Ten thousand notes is
/// twenty-seven years of writing one a day, and a person who reaches it has a
/// larger note corpus than knobas was designed for rather than a typical one.
const NOTE_ROWS: i64 = 10_000;

/// How many runs make one reading of the board.
///
/// Ten, as for a launcher case: `⌘K` runs the board on every opening, so it is
/// a keystroke like any other and gets a keystroke's percentiles. Ten is also
/// the smallest count at which nearest-rank p90 is the **second**-worst sample
/// rather than the worst -- below it, `rank` collapses p90 onto `max` and the
/// two printed columns stop being two readings.
const BOARD_RUNS: usize = 10;

/// The launcher's shapes of query, each named for what it exercises.
///
/// **Every name here is a claim about selectivity, and the test prints the
/// measured match count next to it** -- because the plan's original case list
/// was written against a 20-word fixture on which "rare word" (`tombstone`)
/// matched 60,000 of 100,000 rows and "common word" (`payout`) matched 40,000.
/// The rare case was the commonest one on the list and nothing said so.
const CASES: &[(&str, &str)] = &[
    ("common word", "payout"),
    ("two words", "sepa retry"),
    ("phrase", "\"sepa retry\""),
    ("still typing", "pay"),
    ("rare word", "tombstone"),
    ("filtered", "in:ji payout"),
    ("kind + text", "kind:pr backoff"),
    ("browse, no text", "in:tc"),
    ("mine", "@me settlement"),
    ("no match", "zzzznothing"),
];

/// The case the budget cannot cover, measured and printed and **not gated**.
///
/// `ledger` is in every row of the fixture, so this is a "search" that matches
/// the whole corpus. It is here so that changing the fixture to one whose
/// queries are realistic cannot be mistaken for -- or quietly become -- tuning
/// a fixture until it passes: the pathological number is still taken, still
/// printed, and the per-match cost derived from it is what the report quotes.
const PATHOLOGICAL: (&str, &str) = ("matches everything", "ledger");

fn q(raw: &str) -> SearchQuery {
    SearchQuery {
        titles: false,
        raw: raw.to_owned(),
        limit: 40,
        filters: SearchFilters::default(),
    }
}

async fn pool() -> sqlx::PgPool {
    let pool = knobas_db::test_util::test_pool().await;
    knobas_db::migrate::run(&pool).await.unwrap();
    pool
}

/// What one case measured.
#[derive(Debug, Clone, Copy)]
struct Timing {
    p50: u128,
    p90: u128,
    max: u128,
}

/// One corpus size's whole reading.
struct Point {
    size: i64,
    cases: Vec<(&'static str, Timing)>,
    /// `launcher_board`: what ⌘K pays on an empty box.
    board: Timing,
}

/// p50, p90 and max of `runs` timings of one query, in milliseconds.
///
/// Nearest-rank percentiles: with ten samples p90 is the ninth, which is the
/// second-worst. A mean would hide exactly the case the budget is about -- one
/// keystroke in ten taking half a second is a launcher that feels broken,
/// however good the average is.
async fn timings(searcher: &Searcher, raw: &str, runs: usize) -> Timing {
    let mut samples: Vec<u128> = Vec::with_capacity(runs);
    for _ in 0..runs {
        let started = Instant::now();
        searcher.search(q(raw)).await.expect("the query answers");
        samples.push(started.elapsed().as_millis());
    }
    summarize(&mut samples)
}

/// The same percentiles over any read of the box, after one warm call.
///
/// The warm call is discarded and is not the budget: the launcher is open for a
/// whole session, and the first call is the one that assembles the statement.
async fn timings_of<F, Fut, T, E>(runs: usize, mut once: F) -> Timing
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<T, E>>,
    E: std::fmt::Debug,
{
    once().await.expect("the read answers");
    let mut samples: Vec<u128> = Vec::with_capacity(runs);
    for _ in 0..runs {
        let started = Instant::now();
        once().await.expect("the read answers");
        samples.push(started.elapsed().as_millis());
    }
    summarize(&mut samples)
}

/// Nearest-rank p50, p90 and max of a set of samples, which this sorts.
fn summarize(samples: &mut [u128]) -> Timing {
    samples.sort_unstable();
    Timing {
        p50: samples[rank(samples.len(), 50)],
        p90: samples[rank(samples.len(), 90)],
        max: samples[samples.len() - 1],
    }
}

/// The index of the nearest-rank `p`th percentile of `n` sorted samples.
fn rank(n: usize, p: usize) -> usize {
    ((n * p).div_ceil(100)).clamp(1, n) - 1
}

/// The search text a case's raw query reduces to, for the match count.
///
/// The grammar markers are the parser's business, and `match_count` takes plain
/// text -- so a case whose whole query is a filter (`in:tc`) has no text and
/// matches nothing by this measure, which is reported as `0` rather than
/// guessed at.
fn text_of(raw: &str) -> String {
    raw.split_whitespace()
        .filter(|token| !token.starts_with(['/', '@', '#']) && !token.contains(':'))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The gate: every launcher query under 100 ms at 100 k items, and the board an
/// empty box draws.
///
/// # The harness shape, recorded because it is load-bearing
///
/// **Cumulative**: 25 k, then +25 k, then +50 k, with a `vacuum (analyze)`
/// between every step (`seed_corpus` does it). That shape is stated because
/// this stream has one measurement that disagreed with another by 2.8× for no
/// reason but harness shape, and a table without the column could not say so.
///
/// Cumulative is the *right* shape for a budget check: every step is vacuumed,
/// so every reading is of the merged index rather than of a pending list, and
/// the three points are directly comparable to each other. A fresh single load
/// per size would be more honest about a cold start and is what
/// [`the_artifact_this_harness_is_built_to_avoid`] measures instead.
#[tokio::test]
#[ignore = "seeds 100k rows and asserts on wall-clock time; run it deliberately"]
async fn search_is_under_a_hundred_milliseconds_over_a_hundred_thousand_items() {
    let pool = pool().await;
    testing::seed_sources(&pool).await.unwrap();
    let searcher = Searcher::new(pool.clone());

    let mut curve: Vec<Point> = Vec::new();

    for size in SIZES {
        testing::seed_corpus(&pool, size).await.unwrap();

        // Warm the caches. Not part of the measurement: the launcher is open
        // for a whole session and the first keystroke is not the budget.
        for _ in 0..3 {
            searcher.search(q("payout")).await.unwrap();
        }

        let mut cases = Vec::new();
        for (name, raw) in CASES {
            let timing = timings(&searcher, raw, 10).await;
            let matches = testing::match_count(&pool, &text_of(raw)).await.unwrap();
            println!(
                "{size:>7} {name:<18} {matches:>7} matched  p50 {:>4} ms  p90 {:>4} ms  max {:>4} ms",
                timing.p50, timing.p90, timing.max
            );
            cases.push((*name, timing));
        }
        let board = timings_of(BOARD_RUNS, || searcher.launcher_board()).await;
        println!(
            "{size:>7} {:<28} p50 {:>4} ms  p90 {:>4} ms  max {:>4} ms",
            "launcher_board", board.p50, board.p90, board.max
        );
        curve.push(Point { size, cases, board });
        println!();
    }

    println!("--- the curve, p90 in ms (harness: cumulative, vacuumed per step) ---");
    print!("{:<16}", "case");
    for point in &curve {
        print!("{:>9}", point.size);
    }
    println!();
    for (index, (name, _)) in curve[0].cases.iter().enumerate() {
        print!("{name:<16}");
        for point in &curve {
            print!("{:>9}", point.cases[index].1.p90);
        }
        println!();
    }
    print!("{:<16}", "board");
    for point in &curve {
        print!("{:>9}", point.board.p90);
    }
    println!("\n");

    // The pathological case, printed and not gated. See `PATHOLOGICAL`.
    {
        let (name, raw) = PATHOLOGICAL;
        let timing = timings(&searcher, raw, 10).await;
        let matches = testing::match_count(&pool, raw).await.unwrap();
        let per_match = (timing.p90 as f64 * 1000.0) / matches.max(1) as f64;
        println!(
            "\n{name}: {matches} of 100000 rows matched, p90 {} ms ({per_match:.1} us per match)",
            timing.p90
        );
        println!(
            "  => the {BUDGET_MS} ms budget buys about {:.0} matching rows on this fixture",
            BUDGET_MS as f64 * 1000.0 / per_match.max(0.001)
        );
    }

    // The assertion is on the size the exit criterion names. The smaller
    // points are printed for the shape, not gated -- a budget that a 25 k
    // corpus had to meet would be a different, stricter claim than §14 makes.
    let last = curve.last().expect("at least one size");
    assert_eq!(
        last.size, 100_000,
        "the gate must end at the criterion's size"
    );
    let mut worst = 0_u128;
    for (name, timing) in &last.cases {
        assert!(
            timing.p90 < BUDGET_MS,
            "{name} took {} ms at p90 over {} items (budget {BUDGET_MS} ms)",
            timing.p90,
            last.size
        );
        worst = worst.max(timing.p90);
    }
    // ⌘K on an empty box draws the board, so a slow board is a slow launcher.
    assert!(
        last.board.p90 < BUDGET_MS,
        "launcher_board took {} ms at p90 over {} items (budget {BUDGET_MS} ms)",
        last.board.p90,
        last.size
    );
    println!("worst p90: {worst} ms at {} items", last.size);
}

/// The harness's own preparation step, shown to do something.
///
/// **This test is the mutation of the detector.** `seed_corpus` vacuums, and a
/// benchmark whose fixture preparation is only a comment is one that will one
/// day be run without it. So this creates the state the vacuum exists to
/// clear, proves the state exists, clears it, and proves it is gone.
///
/// # What is asserted, and what is only reported
///
/// **Asserted: the pending list.** Before the vacuum it is non-empty (a
/// positive control -- without it, "clean afterwards" would be equally
/// consistent with a probe that never saw anything); afterwards it is empty.
/// That is the mechanism, read straight out of `pgstatginindex`, and it is
/// stable.
///
/// **Reported, never asserted: the ratio.** Its severity is governed by the
/// increment since the last merge rather than by corpus size, so it is
/// unstable by nature -- this stream measured 182x, 58.8x, 24.2x and 86.5x on
/// fresh loads across four sizes, which is not a trend and cannot be a
/// threshold. An earlier draft of this test asserted `dirty > clean` on the
/// *timing* and passed at 1.5x with the pending list already auto-merged: it
/// would have reported "the vacuum matters" on a run where the vacuum had
/// nothing to do. Asserting the pending list instead removes that whole class
/// of false pass.
#[tokio::test]
#[ignore = "seeds a 100k corpus and dirties its index; run it deliberately"]
async fn the_artifact_this_harness_is_built_to_avoid() {
    // The pending list is the whole index's: on the file's shared database
    // another test's seed fills it between the reads, and the 20,000 rows
    // dirtied here would land under that test's timings (#1907).
    let pool = knobas_db::test_util::scratch_database("perf_gin_pending")
        .await
        .pool(5)
        .await
        .expect("a pool on the scratch database");
    testing::seed_sources(&pool).await.unwrap();
    testing::seed_corpus(&pool, 100_000).await.unwrap();
    let searcher = Searcher::new(pool.clone());

    // `seed_corpus` ends with the vacuum, so this is the clean baseline the
    // gate above measures against.
    let (clean_pages, clean_tuples) = testing::pending_list(&pool).await.unwrap();
    assert_eq!(
        (clean_pages, clean_tuples),
        (0, 0),
        "seed_corpus is supposed to leave the index merged"
    );

    // Now the state the plan's original `analyze`-only preparation would have
    // measured in.
    testing::dirty_the_pending_list(&pool, 20_000)
        .await
        .unwrap();
    let (dirty_pages, dirty_tuples) = testing::pending_list(&pool).await.unwrap();
    assert!(
        dirty_pages > 0,
        "nothing landed in the pending list, so this test proves nothing about \
         the vacuum: {dirty_pages} pages, {dirty_tuples} tuples"
    );

    for _ in 0..2 {
        searcher.search(q("payout")).await.unwrap();
    }
    let dirty = timings(&searcher, "payout", 5).await.p90;

    testing::prepare(&pool).await.unwrap();
    let (merged_pages, merged_tuples) = testing::pending_list(&pool).await.unwrap();
    for _ in 0..2 {
        searcher.search(q("payout")).await.unwrap();
    }
    let clean = timings(&searcher, "payout", 5).await.p90;

    println!("pending before vacuum : {dirty_pages} pages, {dirty_tuples} tuples -> {dirty} ms");
    println!("pending after  vacuum : {merged_pages} pages, {merged_tuples} tuples -> {clean} ms");
    println!(
        "ratio (reported, never asserted -- see the doc comment): {:.1}x",
        dirty as f64 / clean.max(1) as f64
    );

    assert_eq!(
        (merged_pages, merged_tuples),
        (0, 0),
        "the vacuum did not merge the pending list, so `prepare` is not doing \
         the one thing the whole fixture rests on"
    );
    assert!(
        clean < BUDGET_MS,
        "even vacuumed, a common word took {clean} ms over 100k items"
    );
}

/// What each branch of [`corpus::ALL`] is called in the report below, in the
/// launcher's own order.
///
/// Positional, and checked against the corpora it is zipped with. A further
/// corpus added to the launcher with no fixture behind it should stop the
/// plan pin rather than arrive silently as a branch nobody named. The *order* is
/// the report's and nothing else's: a reordered `corpus::ALL` would print the
/// wrong names beside the right numbers, and every assertion below is per branch
/// either way.
const BRANCHES: [&str; 8] = [
    "mirror", "notes", "assets", "routes", "views", "sets", "lists", "logs",
];

/// Every branch the launcher unions holds rows, read through the crate's own
/// builder -- and how many of them the pinned query matches, printed.
///
/// The pin below counts what a search over all of them reads, and over an empty
/// relation the planner has nothing to choose: a fixture that seeded only the
/// mirror would measure a one-corpus search under a wider name (#541).
///
/// Browse mode through `sql::search_sql`, one corpus at a time, and **not** a
/// `select count(*)` per table: a count written here would be a second spelling
/// of what a branch holds, and it would go on answering after the day a
/// corpus's `relation`, `scope` or join stopped reaching its own rows. The
/// `totals` CTE counts every row the branch can reach rather than the page's
/// worth, so the limit below bounds what comes back and not what is counted.
///
/// # Rows are what is asserted; matches are what is printed
///
/// The two are not the same question and this reports both, because the
/// difference between them is the one thing about this fixture a reader has to
/// know. The estate's assets and routes hold rows and match **nothing** of
/// `text`: `testing::seed_estate` carries none of the mirror's markers, so what
/// those two branches add to the pin below is a scan the planner has to cost and
/// statistics it has to read, and no rows in the answer.
///
/// That is the honest state of the fixture rather than a thing to infer from
/// its absence, so the number is printed beside the row count and a zero is
/// visible. It is not *asserted*, because making it non-zero means putting a
/// marker into `seed_estate`, which moves the fixture underneath
/// [`the_estate_is_under_the_same_budget_beside_a_hundred_thousand_items`] and
/// the reading recorded on it -- a different ticket's call.
async fn assert_every_branch_has_rows(
    pool: &sqlx::PgPool,
    corpora: &[&corpus::Corpus],
    text: &str,
) {
    assert_eq!(
        corpora.len(),
        BRANCHES.len(),
        "the launcher unions {} corpora and this fixture names {}: a corpus was \
         added without a seed behind it, and the pin below would search an \
         empty relation",
        corpora.len(),
        BRANCHES.len()
    );
    for (name, branch) in BRANCHES.iter().zip(corpora) {
        let rows = branch_total(pool, branch, None).await;
        let matching = branch_total(pool, branch, Some(text)).await;
        println!("branch {name:<7} {rows:>7} rows, {matching:>7} matching {text:?}");
        assert!(
            rows > 0,
            "the {name} branch reached no rows, so the pin below would search a \
             relation the planner has nothing to choose in"
        );
    }
}

/// How many rows one corpus answers with, over every kind it holds.
///
/// `text` is `None` for browse -- every row the branch can reach -- and
/// `Some(q)` for the rows that query matches. Either way it is
/// `sql::search_sql` over that one corpus, and the count is the `totals` CTE's,
/// which is taken over the whole match and not over the page.
async fn branch_total(pool: &sqlx::PgPool, branch: &corpus::Corpus, text: Option<&str>) -> u64 {
    let built = sql::search_sql(&[branch], text, false, &EffectiveFilters::default(), 10, 40);
    let rows: Vec<RawHit> = sql::query_as_with(built).fetch_all(pool).await.unwrap();
    group::group(rows, &KindCatalog::default())
        .iter()
        .map(|found| u64::from(found.total))
        .sum()
}

/// A plain word's matches are found without reading the mirror row by row.
///
/// Pinned here and not in `tests/it/`, because a few thousand rows show
/// nothing: PostgreSQL picks a hash join there whatever it believes about
/// selectivity. What is read is **buffers**, not a plan node. A probe a match
/// cannot touch fewer than about four a row, and a pin on the node would fail
/// on a later PostgreSQL that found a better plan.
///
/// # What is measured is the app's own search (#3062)
///
/// [`Searcher::search`] and [`Searcher::page_search`] run on a connection of
/// their own, and the server says how many buffers that connection touched
/// ([`touched`]). No statement is spelled here, so none can go stale: this
/// built its own until #3062, and twice went on measuring one the app had left
/// (#541, #3062). Nor is a plan asked for with `explain`, which folds the typed
/// word into a statement the launcher runs under one plan for every word.
///
/// * **The launcher** counts the rows that hold the word, no further than
///   [`sql::RANKED_WHOLE`], and answers a broader word from its names and each
///   kind's newest rows: 6,513 buffers here, for 80,000 rows. With the
///   withdrawn entities asked by key it was 18,517, six for each of the 2,001
///   rows it counted. The bound stands between the two, so a probe of three
///   buffers for each of them fails.
/// * **The Docs search** ranks every match, off `sync.item_search` alone, its
///   withdrawn entities read once as a set: 8,082 buffers for 20,000 pages,
///   most of them the table's own 7,139. By key it was 128,080, and joined to
///   `sync.item` 177,699, six and nine a match.
///
/// **Buffers do not show the launcher ranking every match**: 10,702, since the
/// table is small to read whole, and what that costs is time. Its answer shows
/// it. A bounded one counts no kind past the ten rows it holds
/// (`docs/decisions/2026-11-16-a-word-many-rows-hold.md`, ruling 7), and a
/// ranked one counts all 20,000.
///
/// A search with an author and one with a ticket key or a space are held beside
/// this ([`a_word_with_an_author_reads_what_a_word_in_a_source_reads`],
/// [`a_word_with_a_key_is_matched_in_the_search_copy`]). One with a parent, a
/// reach or a name glob is not: it still reads the mirror's own row of every
/// match.
///
/// # The fixture
///
/// Every corpus the launcher unions holds rows, because a plan over an empty
/// relation is not one the planner had to choose (#541).
#[tokio::test]
#[ignore = "needs a corpus large enough for the planner's choice to be real"]
async fn the_match_set_is_not_joined_row_by_row() {
    let pool = pool().await;
    testing::seed_sources(&pool).await.unwrap();
    testing::seed_corpus(&pool, 100_000).await.unwrap();
    testing::seed_notes(&pool, NOTE_ROWS).await.unwrap();
    // The tag `the_estate_is_under_the_same_budget_beside_a_hundred_thousand_items`
    // uses, and deliberately: `seed_estate` is idempotent per tag, so whichever
    // of the two runs first pays for the estate and the other gets it free. A
    // tag of its own would put a second estate beside the first and make the
    // other test's report a reading of two.
    testing::seed_estate(&pool, "bench").await.unwrap();
    testing::seed_views_and_sets(&pool, 30).await.unwrap();
    // Run logs, so the logs' branch (#2431) has rows.
    testing::seed_pipeline_logs(&pool, 300).await.unwrap();
    // A saved list, so the lists' branch (#2423) is a relation with a row in it.
    sqlx::query(
        "insert into knobas.smart_list (id, label, query)
         values ('bench-ledger', 'Ledger', 'ledger') on conflict (id) do nothing",
    )
    .execute(&pool)
    .await
    .unwrap();

    // The triggers fill each stored copy as they write it, so a seeded mirror
    // is filled like one bring-up has finished with.
    let stored = corpus::stored(&pool).await.unwrap();
    assert!(
        stored.whole(),
        "the seeded mirror is not filled, and the app reads an unfilled one \
         another way"
    );
    let corpora = corpus::with_mirror(corpus::ALL.to_vec(), stored.mirror);
    assert_every_branch_has_rows(&pool, &corpora, "ledger").await;

    let one = one_connection(&pool).await;
    let searcher = Searcher::new(one.clone());
    // Once to warm the connection: its first search reads the catalog too.
    searcher.search(q("ledger")).await.unwrap();
    searcher.page_search("ledger", None, 50).await.unwrap();

    let before = touched(&one).await;
    let found = searcher.search(q("ledger")).await.unwrap();
    let launcher = touched(&one).await - before;

    let before = touched(&one).await;
    let pages = searcher.page_search("ledger", None, 50).await.unwrap();
    let docs = touched(&one).await - before;
    let matches = i64::from(pages.expect("a query with a word").total);
    assert_eq!(matches, 20_000, "one seeded row in five is a page");

    // Of the mirror's kinds, not the notes: they alone would fill a group.
    let tickets = found.groups.iter().find(|group| group.kind == "ticket");
    let counted = tickets.map(|group| group.total);
    println!("buffers: the launcher {launcher}, the Docs search {docs}");
    println!("the launcher counted {counted:?} tickets");
    assert_eq!(
        counted,
        Some(10),
        "20,000 tickets hold the word and the launcher draws ten: to count more \
         is to have ranked every row that holds it"
    );
    assert!(
        launcher < 12_000,
        "the launcher touched {launcher} buffers for a word 80,000 of its rows \
         hold: it looks each row it counts up by its key again"
    );
    assert!(
        docs < matches,
        "the Docs search touched {docs} buffers for {matches} matches: each is \
         looked up by its key again, in `sync.item` or among the withdrawn \
         entities"
    );
}

/// A browse, a filter and no word, finds its items without looking any of them up
/// in another table (#3150).
///
/// Until then its match stage joined the search copy and the entity to every item
/// the filter admits, and the planner chose each join by the size of its files.
/// On a mirror that had held expired items, `in:tc` probed an index of each for
/// every item: about 190,000 buffers for 26,668 rows, 2,600 on one that never
/// held any. A probe touches three buffers at least, so one for each item is past
/// the bound of the three cases of many items.
///
/// **The fourth, an author of a hundred items, holds the other side**: what is read
/// once a statement, whatever the filter admits, the withdrawn entities among it.
/// Probes of so few items would stay within its bound.
///
/// **The fixture is the state that chose the probes**: 100,000 live items with as
/// many expired ones among them, most of those deleted since, 10,000 left
/// withdrawn, and every table vacuumed. The files keep the size they had. It is a
/// database of its own, because every later test would read those files too.
#[tokio::test]
#[ignore = "needs a mirror large enough for a probe an item to show"]
async fn a_browse_looks_none_of_its_items_up() {
    let pool = knobas_db::test_util::scratch_database("perf_browse")
        .await
        .pool(5)
        .await
        .expect("a pool on the scratch database");
    testing::seed_sources(&pool).await.unwrap();
    testing::seed_corpus(&pool, 200_000).await.unwrap();
    // First an author of a hundred items, all of which stay live. Then every other
    // fifteen rows expire, so each kind of each source does alike.
    for statement in [
        "update sync.item set author = 'rare.person'
          where entity_id in (select 'bench:' || g * 1980 from generate_series(1, 100) g)",
        "update knobas.entity set deleted_at = timestamptz '2026-12-02 00:00:00+00', expired = true
          where id in (select 'bench:' || g from generate_series(1, 200000) g where (g / 15) % 2 = 1)",
        "vacuum (analyze) sync.item_search, sync.item_initial, sync.item, sync.item_field, knobas.entity",
        "delete from knobas.entity
          where id in (select 'bench:' || g from generate_series(1, 200000) g
                        where (g / 15) % 2 = 1 and (g / 15) % 20 <> 1)",
        "vacuum (analyze) sync.item_search, sync.item_initial, sync.item, sync.item_field, knobas.entity",
    ] {
        sqlx::query(statement).execute(&pool).await.unwrap();
    }
    // Run logs, which a browse does not count (#3166).
    testing::seed_pipeline_logs(&pool, 300).await.unwrap();
    let withdrawn: i64 =
        sqlx::query_scalar("select count(*) from knobas.entity where deleted_at is not null")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(
        (9_000..11_000).contains(&withdrawn),
        "{withdrawn} withdrawn"
    );

    let one = one_connection(&pool).await;
    let searcher = Searcher::new(one.clone());
    let mut over = Vec::new();
    for (raw, source, kind, author, least, most) in [
        ("in:tc", Some("teamcity"), None, None, 5_000, 10_000),
        ("kind:ticket", None, Some("ticket"), None, 5_000, 10_000),
        // Its authors are no part of the index the others are read off, so it
        // reads the items' own rows, a page for nearly each.
        (
            "kind:build by:jonas.becker",
            None,
            Some("build"),
            Some("jonas.becker"),
            5_000,
            15_000,
        ),
        // Few items: most of what it reads is read once a statement.
        ("by:rare.person", None, None, Some("rare.person"), 50, 2_000),
    ] {
        searcher.search(q(raw)).await.unwrap();
        let before = touched(&one).await;
        let found = searcher.search(q(raw)).await.unwrap();
        let buffers = touched(&one).await - before;
        // The launcher leaves every commit out.
        let live: i64 = sqlx::query_scalar(
            "select count(*) from sync.live_item
              where kind <> 'commit' and source_id = coalesce($1, source_id)
                and kind = coalesce($2, kind) and author = coalesce($3, author)",
        )
        .bind(source)
        .bind(kind)
        .bind(author)
        .fetch_one(&pool)
        .await
        .unwrap();
        println!("{raw:<28} {buffers:>7} buffers of {most}, {live} rows");
        assert!(live >= least, "{raw} is of {live} rows: the fixture moved");
        assert_eq!(i64::from(found.total), live, "{raw}");
        if buffers > most {
            over.push(format!("{raw}: {buffers} buffers, {most} allowed"));
        }
    }
    assert!(
        over.is_empty(),
        "a browse reads past its bound: one of many items looks each up again, or \
         one of few reads more than its rows and the sets: {over:#?}"
    );
}

/// A pool of one connection to `pool`'s database, so what it touched is what
/// was asked through it ([`touched`]).
///
/// No worker starts for it: a worker counts its buffers under its own process,
/// and the plan is the same with the leader doing their share.
async fn one_connection(pool: &sqlx::PgPool) -> sqlx::PgPool {
    let one = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .connect_with(
            (*pool.connect_options())
                .clone()
                .options([("max_parallel_workers", "0")]),
        )
        .await
        .unwrap();
    // The first reading pays for planning itself, and it would be counted against
    // whatever is measured first: about 156 buffers.
    touched(&one).await;
    one
}

/// How many buffers `one`'s connection has touched so far, found in the cache
/// or read from disk. A sort's temp files are not among them.
async fn touched(one: &sqlx::PgPool) -> i64 {
    // The counts reach the view when a statement ends, at most once a second
    // unless the next flush is forced.
    sqlx::query("select pg_stat_force_next_flush()")
        .execute(one)
        .await
        .unwrap();
    sqlx::query_scalar(
        "select (sum(hits) + sum(read_bytes) / current_setting('block_size')::int)::bigint
           from pg_stat_get_backend_io(pg_backend_pid())
          where object = 'relation'",
    )
    .fetch_one(one)
    .await
    .unwrap()
}

/// The plan does not decay once PostgreSQL stops custom-planning.
///
/// **Since the long-words pass (2026-11-16) the launcher keeps one generic plan
/// for a plain word** (`sql::fetch_kept`), so `ledger` has no sixth execution to
/// switch at. What is below is how the switch was found and why
/// `sql::query_as_with`, which still runs the statements planned for the word,
/// sends them unnamed. The ratio now says that a search does not slow down over
/// a session, whatever the cause.
///
/// A named prepared statement is custom-planned for five executions and then
/// may go generic -- and a generic plan cannot know the tsquery, so it
/// mis-estimates and looked each match's entity up by its key, 40,000 probes.
/// This is the shape of bug that a test running a query three times cannot see:
/// it appears on the **sixth** keystroke of a session.
///
/// Measured before the fix, twenty consecutive searches for one word:
/// 125, 123, 124, 123, 128, **185**, 187, 185, 196, 191, 230, 284, 257, 347,
/// 502, 621, ... The step at the sixth is the switch.
///
/// The assertion is a *ratio between halves of one run*, not an absolute
/// time -- what matters is that the tenth search is not slower than the first,
/// whatever the machine.
///
/// # This test is the reading, not the pin -- and it failed green once
///
/// Mutating `.persistent(false)` away before the PR, on a machine carrying
/// another heavy build, produced 550, 493, 563, 499, 492, **725**, 691, 677,
/// 684, ... : the step at the sixth execution, exactly as documented. **And
/// this test passed.** Every timing had quadrupled against the original
/// reading, so the fixed costs dominated and the ratio came out at 1.32x
/// against the 2x threshold below. The threshold is not wrong; a wall-clock
/// ratio is simply a *representation* of which plan ran, and the two diverge
/// with load in the direction that fails green.
///
/// The deterministic pin, which read `pg_prepared_statements`, went with the
/// purge of #2781. This test keeps its threshold at 2x, where it is a coarse
/// backstop for a gross regression and the source of the numbers the record
/// quotes. Tightening it to 1.2x would only calibrate it to one loaded machine,
/// which is the same mistake in the other direction.
#[tokio::test]
#[ignore = "seeds 100k rows and compares wall-clock halves; run it deliberately"]
async fn the_plan_does_not_decay_after_the_fifth_execution() {
    let pool = pool().await;
    testing::seed_sources(&pool).await.unwrap();
    testing::seed_corpus(&pool, 100_000).await.unwrap();
    let searcher = Searcher::new(pool.clone());

    let mut runs: Vec<u128> = Vec::new();
    for _ in 0..20 {
        let started = Instant::now();
        searcher.search(q("ledger")).await.unwrap();
        runs.push(started.elapsed().as_millis());
    }
    println!("twenty consecutive searches (ms): {runs:?}");

    let early: u128 = runs[..5].iter().sum::<u128>() / 5;
    let late: u128 = runs[15..].iter().sum::<u128>() / 5;
    assert!(
        late < early * 2,
        "the last five searches averaged {late} ms against the first five's \
         {early} ms. The launcher keeps one plan for a plain word \
         (`sql::fetch_kept`) and sends every other statement unnamed \
         (`sql::query_as_with`), so neither should slow down as it repeats.\nruns: {runs:?}"
    );
}

/// The launcher's estate queries, over an estate beside the 100 k mirror
/// (#436).
///
/// # Why this is a second test rather than four more cases above
///
/// The gate above measures the mirror's queries with `corpus::ASSET` and
/// `corpus::ROUTE` in the union and **nothing in either table** -- which is
/// three of the four branches measured at zero rows, and no measurement at all
/// of the thing #436 ships. The two fixtures are also different jobs: that one
/// is a curve over corpus size against spec §14's *"~100 k items"*, this one is
/// one point over the estate at a size no installation will exceed.
///
/// # What is measured, and what the criterion is
///
/// #436's acceptance criterion is *"the sub-100 ms budget still holds on the
/// **demo** corpus"*, and the demo carries no assets until #440 loads the
/// estate file into it. So this measures the thing the demo will be: a seeded
/// estate ([`testing::seed_estate`], whose shape and reasons are on that
/// function) **on top of** the 100 k mirror, because what a keystroke costs is
/// the union of the four corpora and not the estate on its own.
///
/// The cases are the ones this ticket adds a reader:
///
/// * a container **by name**, the ticket's own sentence;
/// * a **hostname property**, which is `0019`'s weight-C rung;
/// * a **port**, which on the estate's own URL shape is a lexeme of its own;
/// * a **site name**, the spec §4 case -- one query whose weight-B path match
///   is every machine under it, so it is the widest of the four by construction;
/// * `asset:`, the prefix this ticket turns on, which pins the union to the
///   estate;
/// * and the same mirror query the gate above runs, unfiltered, so the two
///   numbers are comparable and a regression can be attributed.
///
/// # The reading, 2026-09-06 (#436)
///
/// Recorded here rather than only in the PR that took it, for the reason
/// `coverage.rs`' own table is: an `#[ignore]`d benchmark whose result lives
/// in a review thread is a claim the next reader has to re-earn before they can
/// tell a regression from a slow machine.
///
/// ```text
/// estate: 3303 assets, 1500 routes, beside 100000 mirror items
/// container by name       2 drawn  p50    1 ms  p90    2 ms  max    2 ms
/// hostname property       1 drawn  p50    1 ms  p90    1 ms  max    1 ms
/// route port              1 drawn  p50    1 ms  p90    1 ms  max    1 ms
/// site name, wide        10 drawn  p50    8 ms  p90    9 ms  max    9 ms
/// asset: prefix           1 drawn  p50    1 ms  p90    1 ms  max    1 ms
/// mirror, for scale      10 drawn  p50   47 ms  p90   49 ms  max   49 ms
/// ```
///
/// The estate costs **single-digit milliseconds** and the mirror is the whole
/// budget: `site name, wide` at 9 ms is the widest of the four estate cases by
/// construction (its weight-B path match is every machine under the site), and
/// it is still five times inside the budget. The same run's mirror gate,
/// unchanged by the union growing to four corpora, was worst p90 **77 ms at
/// 100,000 items**.
#[tokio::test]
#[ignore = "seeds a 100k corpus and an estate and asserts on wall-clock time; run it deliberately"]
async fn the_estate_is_under_the_same_budget_beside_a_hundred_thousand_items() {
    let pool = pool().await;
    testing::seed_sources(&pool).await.unwrap();
    testing::seed_corpus(&pool, 100_000).await.unwrap();
    testing::seed_estate(&pool, "bench").await.unwrap();
    let searcher = Searcher::new(pool.clone());

    let (assets, routes) = testing::estate_size();
    println!("estate: {assets} assets, {routes} routes, beside 100000 mirror items");

    for _ in 0..3 {
        searcher.search(q("payout")).await.unwrap();
    }

    let cases: &[(&str, &str)] = &[
        ("container by name", "container-3300"),
        ("hostname property", "host-3300"),
        ("route port", "33300"),
        ("site name, wide", "site-1"),
        ("asset: prefix", "asset: container-3300"),
        ("mirror, for scale", "payout"),
    ];

    let mut worst = 0_u128;
    for (name, raw) in cases {
        let timing = timings(&searcher, raw, 10).await;
        let hits: usize = searcher
            .search(q(raw))
            .await
            .unwrap()
            .groups
            .iter()
            .map(|group| group.hits.len())
            .sum();
        println!(
            "{name:<20} {hits:>4} drawn  p50 {:>4} ms  p90 {:>4} ms  max {:>4} ms",
            timing.p50, timing.p90, timing.max
        );
        // **Asserted, not merely printed.** Every case above names a row of
        // `seed_estate`'s fixture by arithmetic on `ESTATE_SHAPE`, so a change
        // to that shape turns each of them into a query that matches nothing
        // -- and a query that matches nothing is comfortably inside any
        // budget. This is the line that stops the report reading "under 100 ms"
        // about six searches for a row that is not there.
        assert!(
            hits > 0,
            "{name} ({raw}) matched nothing: the fixture moved"
        );
        assert!(
            timing.p90 < BUDGET_MS,
            "{name} took {} ms at p90 (budget {BUDGET_MS} ms)",
            timing.p90
        );
        worst = worst.max(timing.p90);
    }
    println!("worst p90 over the estate: {worst} ms");
}

/// Reading the saved lists and saving one costs what the table costs, whatever
/// the mirror holds and whatever the lists ask (#3110).
///
/// Until #3110 each list was counted over every corpus, and eight read 189,198
/// buffers. The bound is a round number far under any read of the
/// mirror, whose narrowest table alone is 7,139 pages here, and the second one
/// holds that a list more is a row more.
#[tokio::test]
#[ignore = "needs a mirror large enough for a count of it to show"]
async fn the_saved_lists_are_read_and_not_counted() {
    let pool = pool().await;
    testing::seed_sources(&pool).await.unwrap();
    testing::seed_corpus(&pool, 100_000).await.unwrap();
    for list in saved::all(&pool).await.unwrap() {
        saved::delete(&pool, &list.id).await.unwrap();
    }
    let one = one_connection(&pool).await;
    let searcher = Searcher::new(one.clone());
    // The launcher's own shapes, a word every row holds first.
    let asked: Vec<&str> = std::iter::once(&PATHOLOGICAL)
        .chain(CASES)
        .map(|(_, raw)| *raw)
        .collect();
    let (asked, spare) = asked.split_at(usize::try_from(saved::MAX_SAVED_LISTS).unwrap());

    // Once each to warm the connection: its first calls read the catalog too.
    let warm = searcher.save_list("Warm", spare[0]).await.unwrap();
    searcher.smart_lists().await.unwrap();
    searcher.delete_list(&warm.id).await.unwrap();

    let mut reads = Vec::new();
    let mut saves = Vec::new();
    for (n, raw) in asked.iter().enumerate() {
        let before = touched(&one).await;
        let made = searcher.save_list(&format!("List {n}"), raw).await.unwrap();
        saves.push(touched(&one).await - before);
        assert_eq!(made.description, *raw);

        let before = touched(&one).await;
        let lists = searcher.smart_lists().await.unwrap();
        reads.push(touched(&one).await - before);
        assert_eq!(lists.len(), n + 1);
        assert!(lists.iter().all(|list| !list.needs_attention), "{lists:?}");
    }
    println!("buffers: reading one to eight lists {reads:?}, saving each {saves:?}");
    let (one_list, every) = (reads[0], *reads.last().expect("a list was saved"));

    assert!(
        every < 500,
        "reading eight saved lists touched {} buffers: it reads more than the \
         table of them",
        every
    );
    assert!(
        every - one_list <= 20,
        "eight saved lists touched {} buffers and one {}: each list is asked of \
         something",
        every,
        one_list
    );
    assert!(
        saves.iter().all(|touched| *touched < 500),
        "saving a list touched {saves:?} buffers: it reads more than the table \
         of them"
    );
}

/// A word with an author reads what the word in one source reads (#3110, the bound
/// as Fable ruled it on 2026-12-19).
///
/// Both are answered from the search copy alone. Until migration `0122` the copy
/// had no author, so each row that held the word cost its row of `sync.item` and
/// of `knobas.entity` before the author was asked: 47,529 buffers for `@me payout`
/// against 10,240 for `in:jira payout`, and 233,146 for `@me ledger`.
///
/// **An author's search also asks which sources name anybody**
/// (`knobas_search::coverage`, about 2,050 buffers for three sources), and how much
/// the author wrote ([`corpus::written`]). Neither hangs on the word, so both are
/// measured beside a word no row holds and taken off.
#[tokio::test]
#[ignore = "needs a mirror large enough for a probe a match to show"]
async fn a_word_with_an_author_reads_what_a_word_in_a_source_reads() {
    let pool = pool().await;
    testing::seed_sources(&pool).await.unwrap();
    testing::seed_corpus(&pool, 100_000).await.unwrap();
    let one = one_connection(&pool).await;
    let searcher = Searcher::new(one.clone());
    let read = async |raw: String, finds: bool| {
        searcher.search(q(&raw)).await.unwrap();
        let before = touched(&one).await;
        let found = searcher.search(q(&raw)).await.unwrap();
        let buffers = touched(&one).await - before;
        assert_eq!(found.total > 0, finds, "{raw}: the fixture moved");
        println!("{raw:<28} {buffers:>7} buffers, {} rows", found.total);
        buffers
    };
    let beside = read("@me zzzznothing".to_owned(), false).await
        - read("in:jira zzzznothing".to_owned(), false).await;
    let mut over = Vec::new();
    if beside >= 2_500 {
        over.push(format!("{beside} buffers beside any word, 2,500 allowed"));
    }
    for word in ["ledger", "payout", "settlement", "tombstone"] {
        let source = read(format!("in:jira {word}"), true).await;
        for author in ["@me", "by:jonas.becker"] {
            let buffers = read(format!("{author} {word}"), true).await;
            let most = beside + source + source / 10;
            if buffers > most {
                over.push(format!(
                    "{author} {word}: {buffers} buffers, {most} allowed"
                ));
            }
            if word == "ledger" && buffers >= 12_000 {
                over.push(format!(
                    "{author} ledger: {buffers} buffers, 12,000 allowed"
                ));
            }
        }
    }
    assert!(
        over.is_empty(),
        "an author costs more than a source: {over:#?}"
    );
}

/// An author who wrote little, and a name nobody has, cost their own items and not
/// the word's rows (#3110, Fable's rulings of 2026-12-19).
///
/// Matched in the copy, a mistyped name read every row of the word to find none:
/// 16,410 buffers for `by:nobody ledger`, where the mirror's read, which starts
/// from the author's items, took 2,234. So the author's items are counted first.
///
/// * **A name nobody has** reads no more than it did then, 2,215 for the cheapest
///   of the words. No search is sent for it.
/// * **An author of a hundred items** reads what the mirror's own rows take, and 8
///   buffers for the count. That reading is made here, with the authors' mark taken
///   away: no copy is then asked for an author, and nothing counted.
/// * **And their items once more, on pages not known to be all visible.** The count
///   reads the index alone only where a vacuum has marked an item's page, and a
///   write takes the mark away. A vacuum does not always give it back: with dead
///   rows on fewer than 2 % of a table's pages it leaves the indexes, and so those
///   pages, for a later one. That is the first state here, as `prepare` leaves a
///   hundred changed items. `index_cleanup on` makes the second.
///
/// * **The count alone** stops at its bound, stamped and vacuumed, under a plan made
///   for the name and one made for any, and a search counts no further than that.
///
/// The Docs search is held to the same in both states. It makes no coverage read, so
/// a name nobody has is the count and what every Docs search reads beside its words.
#[tokio::test]
#[ignore = "needs a mirror large enough for a probe a match to show"]
async fn a_rare_author_reads_their_own_items() {
    // One of its own: it gives items another author, which no other test expects.
    let pool = knobas_db::test_util::scratch_database("perf_rare_author")
        .await
        .pool(5)
        .await
        .expect("a pool on the scratch database");
    testing::seed_sources(&pool).await.unwrap();
    testing::seed_corpus(&pool, 100_000).await.unwrap();
    // A hundred tickets of one person's, spread over the mirror, every one holding
    // `payout` and some each of the other words, and two pages.
    sqlx::query(
        "update sync.item set author = 'rare.person'
          where entity_id in (select 'bench:' || g * 200 from generate_series(1, 100) g)
             or entity_id in ('bench:3', 'bench:8')",
    )
    .execute(&pool)
    .await
    .unwrap();
    testing::prepare(&pool).await.unwrap();
    let one = one_connection(&pool).await;
    let searcher = Searcher::new(one.clone());
    let words = ["ledger", "payout", "settlement", "tombstone", "b"];
    // Past the coverage read's sixth execution on the connection, which makes the
    // plan it keeps and reads the catalog for it.
    for _ in 0..6 {
        searcher.search(q("by:nobody settlement")).await.unwrap();
    }
    let read = async |author: &str, word: &str| {
        let raw = format!("by:{author} {word}");
        searcher.search(q(&raw)).await.unwrap();
        let before = touched(&one).await;
        let found = searcher.search(q(&raw)).await.unwrap();
        let buffers = touched(&one).await - before;
        assert_eq!(found.total > 0, author != "nobody", "{raw}");
        buffers
    };
    let docs = async |author: &str| {
        let raw = format!("by:{author} ledger");
        searcher.page_search(&raw, None, 50).await.unwrap();
        let before = touched(&one).await;
        let found = searcher.page_search(&raw, None, 50).await.unwrap().unwrap();
        let buffers = touched(&one).await - before;
        assert_eq!(found.total, if author == "nobody" { 0 } else { 2 }, "{raw}");
        buffers
    };
    let mut over = Vec::new();
    for (state, count) in [("changed", 8 + 102), ("all visible", 8)] {
        if state == "all visible" {
            sqlx::query("vacuum (index_cleanup on) sync.item")
                .execute(&pool)
                .await
                .unwrap();
        }
        let mut nobody = Vec::new();
        let mut rare = Vec::new();
        for word in words {
            nobody.push(read("nobody", word).await);
            rare.push(read("rare.person", word).await);
        }
        let (no_pages, her_pages) = (docs("nobody").await, docs("rare.person").await);
        sqlx::query("delete from sync.item_search_author_whole")
            .execute(&pool)
            .await
            .unwrap();
        let mut held = vec![
            ("docs by:nobody".to_owned(), no_pages, 100),
            (
                "docs by:rare.person".to_owned(),
                her_pages,
                docs("rare.person").await + count,
            ),
        ];
        for (n, word) in words.into_iter().enumerate() {
            let mirror = read("rare.person", word).await;
            held.push((format!("by:nobody {word}"), nobody[n], 2_215));
            held.push((format!("by:rare.person {word}"), rare[n], mirror + count));
        }
        sqlx::query("insert into sync.item_search_author_whole default values")
            .execute(&pool)
            .await
            .unwrap();
        for (raw, buffers, most) in held {
            println!("{state:<12} {raw:<28} {buffers:>7} buffers of {most}");
            if buffers > most {
                over.push(format!("{state}, {raw}: {buffers} buffers, {most} allowed"));
            }
        }
    }
    assert!(
        over.is_empty(),
        "read past what the author wrote: {over:#?}"
    );

    // The count itself, for authors of none, of a hundred, of one less than the
    // bound and of a third of the rows. On pages a sync has just stamped it reads
    // each counted item once, and never more items than the bound and one.
    let few = i64::from(corpus::WRITTEN_FEW);
    sqlx::query(
        "update sync.item set author = 'busy.person'
          where entity_id in (select 'bench:' || g * 100 + 1 from generate_series(1, $1) g)",
    )
    .bind(few - 1)
    .execute(&pool)
    .await
    .unwrap();
    for statement in [
        "alter table sync.item set (autovacuum_enabled = false)",
        "update sync.item set synced_at = now()",
        "analyze sync.item",
    ] {
        sqlx::query(statement).execute(&pool).await.unwrap();
    }
    for state in ["stamped", "vacuumed"] {
        if state == "vacuumed" {
            sqlx::query("vacuum (index_cleanup on) sync.item")
                .execute(&pool)
                .await
                .unwrap();
        }
        for mode in ["force_custom_plan", "force_generic_plan"] {
            sqlx::query("select set_config('plan_cache_mode', $1, false)")
                .bind(mode)
                .execute(&one)
                .await
                .unwrap();
            for (author, wrote, items) in [
                ("nobody", corpus::Written::Nothing, 0),
                ("rare.person", corpus::Written::Few, 102),
                ("busy.person", corpus::Written::Few, few - 1),
                ("mara.lindqvist", corpus::Written::Many, few + 1),
            ] {
                let names = [author.to_owned()];
                let count = || corpus::written(&one, &names, corpus::WRITTEN_FEW);
                count().await.unwrap();
                let before = touched(&one).await;
                assert_eq!(count().await.unwrap(), wrote, "{state} {author}");
                let buffers = touched(&one).await - before;
                let most = 8 + if state == "stamped" { items } else { 0 };
                println!("count {state:<9} {mode:<18} {author:<15} {buffers:>6} buffers of {most}");
                if buffers > most {
                    over.push(format!(
                        "count, {state}, {mode}, {author}: {buffers} of {most}"
                    ));
                }
            }
        }
    }
    // And a search counts no further: beside a word no row holds, an author of a
    // third of the rows costs the count and a search of the copy that finds nothing,
    // about 27. The count is measured here, since her items share pages.
    sqlx::query("update sync.item set synced_at = now()")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("set plan_cache_mode = auto")
        .execute(&one)
        .await
        .unwrap();
    let hers = ["mara.lindqvist".to_owned()];
    corpus::written(&one, &hers, corpus::WRITTEN_FEW)
        .await
        .unwrap();
    let before = touched(&one).await;
    corpus::written(&one, &hers, corpus::WRITTEN_FEW)
        .await
        .unwrap();
    let most = touched(&one).await - before + 50;
    let mut beside = Vec::new();
    for raw in ["by:nobody zzzznothing", "by:mara.lindqvist zzzznothing"] {
        searcher.search(q(raw)).await.unwrap();
        let before = touched(&one).await;
        searcher.search(q(raw)).await.unwrap();
        beside.push(touched(&one).await - before);
    }
    let counted = beside[1] - beside[0];
    println!("count of a search, stamped {counted:>6} buffers of {most}");
    if counted > most {
        over.push(format!("a search counts {counted} of {most}"));
    }
    assert!(over.is_empty(), "the count reads past its bound: {over:#?}");
}

/// A date that moves is a heap-only update of the search copy, where its page has
/// room (`0084`'s `fillfactor`): no index of the copy holds the date (#3110).
///
/// A thousand items, no two of which share a page of the copy: rows beside each
/// other fill the page's free space between them, and then the count measures how
/// wide a row is.
#[tokio::test]
#[ignore = "needs a copy of many pages"]
async fn a_date_that_moves_writes_no_index_of_the_copy() {
    let pool = knobas_db::test_util::scratch_database("perf_heap_only")
        .await
        .pool(2)
        .await
        .expect("a pool on the scratch database");
    testing::seed_sources(&pool).await.unwrap();
    testing::seed_corpus(&pool, 100_000).await.unwrap();
    let one = one_connection(&pool).await;
    let updates = async || -> (i64, i64) {
        touched(&one).await;
        sqlx::query_as(
            "select n_tup_upd, n_tup_hot_upd from pg_stat_user_tables
              where schemaname = 'sync' and relname = 'item_search'",
        )
        .fetch_one(&one)
        .await
        .unwrap()
    };
    let before = updates().await;
    sqlx::query(
        "update sync.item set item_updated_at = item_updated_at + interval '1 minute'
          where entity_id in (select 'bench:' || g * 100 from generate_series(1, 1000) g)",
    )
    .execute(&one)
    .await
    .unwrap();
    let after = updates().await;
    assert_eq!(
        (after.0 - before.0, after.1 - before.1),
        (1_000, 1_000),
        "updates of the copy, and the heap-only ones among them"
    );
}

/// The paths Jira declares a ticket's fields at and Confluence a page's space,
/// for each of the seed's three sources, which spread both kinds.
fn declared() -> Vec<knobas_source::SourceDescriptor> {
    let jira = knobas_source_jira::descriptor_template();
    let mut paths = jira.payload_paths.clone();
    paths.extend(knobas_source_confluence::descriptor_template().payload_paths);
    ["jira", "gitea", "teamcity"]
        .map(|adapter| knobas_source::SourceDescriptor {
            adapter_kind: adapter.to_owned(),
            payload_paths: paths.clone(),
            ..jira.clone()
        })
        .to_vec()
}

/// A word with a ticket key, and a Docs search in one space, are matched in the
/// search copy (#3110).
///
/// Until then each row that held the word cost its row of `sync.item` and of
/// `knobas.entity`, and a rare word read the whole copy through its key: 67,182
/// buffers for `status:open payout`, 353,954 with a word every row holds and
/// 27,982 with one a hundred do. Two buffers a row of the word and 3,000 beside
/// them leave room for the word's own rows and for the stored values of the
/// key, read once; past 20,000 something is read for each row again.
///
/// The fixture is one of its own: these declarations would change what every
/// other test of this file reads.
#[tokio::test]
#[ignore = "needs a mirror large enough for a probe a match to show"]
async fn a_word_with_a_key_is_matched_in_the_search_copy() {
    let pool = knobas_db::test_util::scratch_database("perf_keys")
        .await
        .pool(5)
        .await
        .expect("a pool on the scratch database");
    testing::seed_sources(&pool).await.unwrap();
    // Declared first, so each row is written with its stored values, as a sync
    // writes it.
    Searcher::declaring(pool.clone(), declared()).await.unwrap();
    testing::seed_corpus(&pool, 100_000).await.unwrap();
    let one = one_connection(&pool).await;
    let searcher = Searcher::new(one.clone()).with_payload_paths(declared());
    let mut over = Vec::new();

    for word in ["ledger", "payout", "settlement", "tombstone"] {
        let matches = testing::match_count(&pool, word).await.unwrap();
        let most = (2 * matches + 3_000).min(20_000);
        for key in ["status:open", "project:PAY", "-status:done"] {
            let raw = format!("{key} {word}");
            searcher.search(q(&raw)).await.unwrap();
            let before = touched(&one).await;
            let found = searcher.search(q(&raw)).await.unwrap();
            let buffers = touched(&one).await - before;
            println!(
                "{raw:<28} {buffers:>7} buffers of {most:>6}, {} rows",
                found.total
            );
            assert!(found.total > 0, "{raw} found nothing: the fixture moved");
            if buffers > most {
                over.push(format!("{raw}: {buffers} buffers, {most} allowed"));
            }
        }
    }
    // `payout`, `settlement` and `tombstone` are in tickets alone; `w101` is a
    // filler word pages hold.
    for word in ["ledger", "w101", "payout", "settlement", "tombstone"] {
        let mut read = Vec::new();
        for space in [None, Some(("jira", "PAY"))] {
            searcher.page_search(word, space, 50).await.unwrap();
            let before = touched(&one).await;
            let found = searcher
                .page_search(word, space, 50)
                .await
                .unwrap()
                .unwrap();
            read.push(touched(&one).await - before);
            assert_eq!(
                found.total > 0,
                matches!(word, "ledger" | "w101"),
                "{word} in {space:?}: the fixture moved"
            );
        }
        println!(
            "docs {word:<23} {:>7} in one space, {} in all",
            read[1], read[0]
        );
        if read[1] > read[0] + 3_000 {
            over.push(format!(
                "docs {word}: {} in one space, {} in all",
                read[1], read[0]
            ));
        }
    }
    assert!(over.is_empty(), "read past what the copy holds: {over:#?}");
}

/// A key no source declares opens no row (#3110): reading the word's 5,000 rows
/// in the copy is about 10,000 buffers, as `in:jira payout` is, and a probe of
/// `sync.item` for each would be 20,000 more: `status:` over a mirror whose
/// declarations were never stored read every row of the word in `sync.item`, to
/// find no path to read there.
#[tokio::test]
#[ignore = "needs a mirror large enough for a probe a match to show"]
async fn an_undeclared_key_opens_no_row() {
    let pool = pool().await;
    testing::seed_sources(&pool).await.unwrap();
    testing::seed_corpus(&pool, 100_000).await.unwrap();
    let one = one_connection(&pool).await;
    let searcher = Searcher::new(one.clone());
    searcher.search(q("status:open payout")).await.unwrap();
    let before = touched(&one).await;
    let found = searcher.search(q("status:open payout")).await.unwrap();
    let buffers = touched(&one).await - before;
    println!("status:open payout, undeclared: {buffers} buffers");
    assert_eq!(found.total, 0, "nothing declares where a status is");
    assert!(
        buffers < 13_000,
        "{buffers} buffers for a key nobody declares"
    );
}

/// How many repositories [`under_is_under_the_same_budget_beside_a_hundred_thousand_items`]
/// spreads the Gitea pull requests across.
///
/// Prime, and so coprime to the fifteen `seed_corpus` cycles source and kind
/// over: every repo gets pull requests. Forty would leave `repo-7` empty, since
/// a Gitea pull request's number is 1 mod 5 and so never 7 mod 40.
const REPOS: i64 = 41;

/// What one `under:` case has to answer, so that its timing is a reading of
/// that shape. An answer of the wrong shape is a fixture that moved, and it
/// could well be inside the budget.
enum UnderAnswer {
    /// Rows, and no token to explain them.
    Draws,
    /// No rows: the name is known and only what the launcher leaves out sits
    /// beneath it. The token comes back as left out, for the chip (#2488).
    LeftOut,
    /// No rows: the name is known with kept rows beneath it, and the word
    /// missed. Nothing to explain, and the left-out check still ran to say so.
    WordMisses,
    /// No rows: no parent answers to the name, so the token comes back unknown.
    Unknown,
}

/// `under:` over the 100 k mirror with parents declared and present (#627).
///
/// # Why it is its own test, and why it sorts last
///
/// `under:` pays twice on every keystroke: `under::report_unknown` asks the
/// mirror which values name a parent at all, and the scoped statement then
/// filters by the parent each row declares. Neither was measured until #627,
/// and the gate above could not have measured them: `seed_corpus` writes no
/// parent into a payload, so a declared-parent read over it has nothing to
/// walk, and nothing above binds a declaration.
///
/// So this gives parents to two of the corpus's Gitea kinds, 6,667 rows of the
/// 100,000 each, and binds the real Gitea descriptor. **Pull requests**, which
/// the launcher keeps, get the `base.repo` Gitea's record carries, spread over
/// [`REPOS`] repositories: they are what the repo cases draw. **Commits**, which
/// it leaves out (#2422), get the `repository` object the adapter's `map` writes:
/// a quarter of them across the same repositories, and the other 5,000 under
/// `bench/commits-only`, a name with only commits beneath it. The estate is
/// seeded beside them, because `under:` also answers to an asset's name. It
/// **rewrites payloads**, which every test that runs after it would inherit,
/// so its name sorts after every other test in this file (the module docs'
/// "one database" paragraph).
///
/// The timing is the **whole** `search` call: the unknown-token lookup, the
/// scoped statement and the `under:` coverage probe together, which is what
/// the launcher waits for. The lookup also says which known names have
/// nothing the launcher admits beneath them (`sql::parent_positions`, #2495):
/// a query scoped to such names alone skips the statement, which would read
/// the whole mirror to say nothing, and names them as left out
/// (`under::left_out_tokens`, #2488). The three empty shapes are here to gate
/// that path, `only commits beneath` at its costly end, a name 5,000 commits
/// carry. A second, empty Gitea source is configured so the probe pays its
/// worst case, two sources on one adapter (#642). Four rows after the six add a
/// shape the corpus cannot hold and take it away again: parents at density (#2500),
/// a Gitea under its commits, `under:` and `author:` (#2503), and withdrawn child rows
/// ahead of live ones (#2504).
#[tokio::test]
#[ignore = "seeds a 100k corpus with declared parents and asserts on wall-clock time; run it deliberately"]
async fn under_is_under_the_same_budget_beside_a_hundred_thousand_items() {
    let pool = pool().await;
    testing::seed_sources(&pool).await.unwrap();
    // Declared before anything is written, as the app declares at bring-up
    // before its first sync: so the seed below pays the trigger's walk for
    // every Gitea row, which is what a sync pays.
    let searcher = Searcher::declaring(pool.clone(), [knobas_source_gitea::descriptor_template()])
        .await
        .unwrap();
    // Timed because `0028`'s item trigger runs inside it: the cost the
    // stored resolution adds to every write of the mirror (#627). Only a
    // reading when this test runs alone -- after the tests above it in this
    // file, the corpus is already there and the insert does nothing.
    let seeding = Instant::now();
    testing::seed_corpus(&pool, 100_000).await.unwrap();
    println!(
        "under: seed_corpus(100000) took {} ms",
        seeding.elapsed().as_millis()
    );
    testing::seed_estate(&pool, "bench").await.unwrap();
    // Timed too, and the larger part of the write cost: the seed's rows carry
    // no parent, so its trigger walk finds nothing, while this update gives
    // 13,334 rows one and the trigger resolves each of them.
    let parenting = Instant::now();
    let parented = sqlx::query(
        "update sync.item i
            set payload = i.payload || case i.kind
                  when 'commit' then jsonb_build_object('repository', r.repo)
                  else jsonb_build_object('base', jsonb_build_object('repo', r.repo))
                end
           from (select entity_id,
                        jsonb_build_object('id', hashtext(name), 'name', name,
                                           'full_name', 'bench/' || name) as repo
                   from (select entity_id,
                                case when kind = 'commit' and (payload->>'n')::int % 4 <> 0
                                     then 'commits-only'
                                     else 'repo-' || (payload->>'n')::int % $1
                                end as name
                           from sync.item
                          where source_id = 'gitea' and kind in ('commit', 'pr')) named) r
          where i.entity_id = r.entity_id",
    )
    .bind(REPOS)
    .execute(&pool)
    .await
    .unwrap()
    .rows_affected();
    println!(
        "under: giving {parented} commits and pull requests a repository took {} ms",
        parenting.elapsed().as_millis()
    );
    // A second Gitea source that has synced nothing: the coverage probe's old
    // residual (#642). Every `under:` keystroke below asks whether it names a
    // parent, and before `sync.item_parent.source_id` proving that it does not
    // read every Gitea child row the first source has -- 13,334, about
    // 150 ms -- because the only way from a child row to its source was
    // through `sync.item`.
    sqlx::query(
        "insert into knobas.source_config (id, kind, display_name, base_url, auth_kind)
         values ('gitea-quiet', 'gitea', 'Quiet Gitea', 'http://x', 'Pat')
         on conflict (id) do nothing",
    )
    .execute(&pool)
    .await
    .unwrap();
    testing::prepare(&pool).await.unwrap();
    println!(
        "under: {parented} commits and pull requests across {REPOS} repos and commits-only, \
         beside 100000 mirror items"
    );
    assert!(
        parented > 0,
        "no Gitea commit or pull request in the corpus: the fixture moved"
    );

    for _ in 0..3 {
        searcher.search(q("under:bench/repo-7")).await.unwrap();
    }

    let cases: &[(&str, &str, UnderAnswer)] = &[
        ("repo, full name", "under:bench/repo-7", UnderAnswer::Draws),
        ("repo, bare name", "under:repo-7", UnderAnswer::Draws),
        // `w219` is one of `seed_corpus`'s 512 body words, in about 4,000
        // rows of the corpus and 7 of `repo-7`'s 162 pull requests. Not
        // `payout`: that word is in rows whose number is 0 mod 20, and a Gitea
        // pull request's number is 1 mod 5, so no pull request carries it.
        ("repo + word", "under:bench/repo-7 w219", UnderAnswer::Draws),
        (
            "only commits beneath",
            "under:bench/commits-only",
            UnderAnswer::LeftOut,
        ),
        (
            "repo + word missing",
            "under:bench/repo-7 zzzznothing",
            UnderAnswer::WordMisses,
        ),
        (
            "name nothing has",
            "under:zzzznothing",
            UnderAnswer::Unknown,
        ),
    ];

    let mut worst = ("", 0_u128);
    for (name, raw, answer) in cases {
        let timing = timings(&searcher, raw, 10).await;
        let response = searcher.search(q(raw)).await.unwrap();
        let hits: usize = response.groups.iter().map(|group| group.hits.len()).sum();
        println!(
            "{name:<20} {hits:>4} drawn  p50 {:>4} ms  p90 {:>4} ms  max {:>4} ms",
            timing.p50, timing.p90, timing.max
        );
        // Each token is the query itself where one is owed. A case whose answer
        // is any other shape is a fixture that stopped being the one this
        // measures.
        let (unknown, left_out) = match answer {
            UnderAnswer::Draws | UnderAnswer::WordMisses => (vec![], vec![]),
            UnderAnswer::LeftOut => (vec![], vec![*raw]),
            UnderAnswer::Unknown => (vec![*raw], vec![]),
        };
        assert_eq!(
            hits > 0,
            matches!(answer, UnderAnswer::Draws),
            "{name} ({raw}) drew {hits}: the fixture moved"
        );
        assert_eq!(
            response.interpreted.unknown_tokens, unknown,
            "{name} ({raw}) unknown tokens: the fixture moved"
        );
        assert_eq!(
            response.interpreted.left_out_tokens, left_out,
            "{name} ({raw}) left-out tokens: the fixture moved"
        );
        if timing.p90 > worst.1 {
            worst = (name, timing.p90);
        }
    }
    // #2500's row, so the budget sees the parent density a real corpus has: every
    // kept row declares a parent, so two child rows an item, nearly all under one
    // source, against the 13,334 above. Answered with `source_id = s.id`, the
    // coverage probe read every item's parents here, 915 ms on every keystroke.
    // Last, and cleared after, because it changes what later reads plan over.
    let dense = sqlx::query(
        "insert into sync.item_parent (entity_id, adapter_kind, name, kind, arm, source_id)
         select i.entity_id, 'gitea', 'dense-' || k || '-' || i.entity_id, 'repo', 'child', 'gitea'
           from sync.item i cross join generate_series(1, 6) k
          where i.source_id = 'gitea'",
    )
    .execute(&pool)
    .await
    .unwrap()
    .rows_affected();
    sqlx::query("vacuum (analyze) sync.item_parent")
        .execute(&pool)
        .await
        .unwrap();
    let name = "repo, dense parents";
    let timing = timings(&searcher, "under:bench/repo-7", 10).await;
    println!(
        "{name:<20} {dense} more child rows  p50 {:>4} ms  p90 {:>4} ms  max {:>4} ms",
        timing.p50, timing.p90, timing.max
    );
    if timing.p90 > worst.1 {
        worst = (name, timing.p90);
    }
    sqlx::query("delete from sync.item_parent where name like 'dense-%'")
        .execute(&pool)
        .await
        .unwrap();

    // #2503's row. A Gitea whose newest rows are commits, which the launcher leaves
    // out, with what it keeps beneath them. The six rows above cannot see this: the
    // fixture cycles five kinds through every source, so each has a kept kind's item
    // among its newest. Read whole, this source costs the grouped read on every
    // keystroke, `under:` and `author:` alike.
    let under_its_commits = "gitea-under-its-commits";
    add_gitea(&pool, under_its_commits).await;
    add_rows(
        &pool,
        under_its_commits,
        "commit",
        "c",
        20_000,
        "-30 days",
        false,
    )
    .await;
    add_rows(
        &pool,
        under_its_commits,
        "branch",
        "b",
        300,
        "100 days",
        false,
    )
    .await;
    add_rows(&pool, under_its_commits, "repo", "r", 30, "200 days", false).await;
    testing::prepare(&pool).await.unwrap();
    // So the first sample does not write out what the lines above left dirty, as the
    // author probe's fixture does for the same reason (`tests/coverage.rs`).
    sqlx::query("checkpoint").execute(&pool).await.unwrap();
    for (name, raw) in [
        ("under its commits", "under:bench/repo-7"),
        ("author, its commits", "@mara.lindqvist payout"),
    ] {
        let timing = timings(&searcher, raw, 10).await;
        println!(
            "{name:<20} 20000 commits on top  p50 {:>4} ms  p90 {:>4} ms  max {:>4} ms",
            timing.p50, timing.p90, timing.max
        );
        if timing.p90 > worst.1 {
            worst = (name, timing.p90);
        }
    }
    remove_gitea(&pool, under_its_commits).await;

    // #2504's row. A source with a corpus and a long run of withdrawn child rows
    // ahead of its live ones in the child index, which the sweep leaves there for
    // good. Read from the head of the range, that is an item and an entity lookup
    // for each of 46,668 rows on every `under:` keystroke.
    //
    // The rows above left free pages behind, and rows written into those can land
    // ahead of the withdrawn run, which then costs nothing: 157 ms in one run and 49
    // in the next. Compacted first, the rows go where they are written.
    sqlx::query("vacuum full sync.item_parent")
        .execute(&pool)
        .await
        .unwrap();
    let swept = "gitea-swept";
    add_gitea(&pool, swept).await;
    add_rows(&pool, swept, "commit", "gone", 23_334, "40 days", true).await;
    add_rows(&pool, swept, "branch", "live", 200, "-30 days", false).await;
    testing::prepare(&pool).await.unwrap();
    sqlx::query("vacuum (analyze) sync.item_parent")
        .execute(&pool)
        .await
        .unwrap();
    let (ahead,): (bool,) = sqlx::query_as(
        "select max(ip.ctid) filter (where e.deleted_at is not null)
                  < min(ip.ctid) filter (where e.deleted_at is null)
           from sync.item_parent ip
           join knobas.entity e on e.id = ip.entity_id
          where ip.arm = 'child' and ip.source_id = $1",
    )
    .bind(swept)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        ahead,
        "no run of withdrawn child rows ahead: the fixture moved"
    );
    sqlx::query("checkpoint").execute(&pool).await.unwrap();
    let name = "withdrawn ahead";
    let timing = timings(&searcher, "under:bench/repo-7", 10).await;
    println!(
        "{name:<20} 46668 child rows  p50 {:>4} ms  p90 {:>4} ms  max {:>4} ms",
        timing.p50, timing.p90, timing.max
    );
    if timing.p90 > worst.1 {
        worst = (name, timing.p90);
    }
    remove_gitea(&pool, swept).await;

    println!("worst p90 under under: {} ms ({})", worst.1, worst.0);
    // After the loop, so one case over the budget does not hide the other
    // cases' figures or leave their shapes unchecked.
    assert!(
        worst.1 < BUDGET_MS,
        "{} took {} ms at p90 (budget {BUDGET_MS} ms)",
        worst.0,
        worst.1
    );
}

async fn add_gitea(pool: &sqlx::PgPool, id: &str) {
    sqlx::query(
        "insert into knobas.source_config (id, kind, display_name, base_url, auth_kind)
         values ($1, 'gitea', $1, 'http://x', 'Pat')",
    )
    .bind(id)
    .execute(pool)
    .await
    .unwrap();
}

/// `count` rows of one kind under a source, written in one go and so together in
/// the child index, each naming a repository. `age` says how old the newest is; a
/// negative one sorts ahead of everything `seed_corpus` wrote.
async fn add_rows(
    pool: &sqlx::PgPool,
    source: &str,
    kind: &str,
    tag: &str,
    count: i64,
    age: &str,
    withdrawn: bool,
) {
    sqlx::query(
        "insert into knobas.entity (id, kind, title, deleted_at)
         select $1 || ':' || $3 || '-' || g, $2, 't', case when $5 then now() end
           from generate_series(1, $4::bigint) g",
    )
    .bind(source)
    .bind(kind)
    .bind(tag)
    .bind(count)
    .bind(withdrawn)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "insert into sync.item
           (entity_id, source_id, kind, title, body_text, author, item_updated_at, synced_at, payload)
         select $1 || ':' || $3 || '-' || g, $1, $2, 't', 't', 'mara.lindqvist',
                now() - $5::interval - make_interval(mins => g::int), now(),
                jsonb_build_object('repository', jsonb_build_object(
                  'name', $1 || '-repo', 'full_name', 'bench/' || $1 || '-repo'))
           from generate_series(1, $4::bigint) g",
    )
    .bind(source)
    .bind(kind)
    .bind(tag)
    .bind(count)
    .bind(age)
    .execute(pool)
    .await
    .unwrap();
}

/// Everything [`add_gitea`] and [`add_rows`] wrote, so nothing later plans over it.
async fn remove_gitea(pool: &sqlx::PgPool, id: &str) {
    for statement in [
        "delete from sync.item where source_id = $1",
        "delete from knobas.entity where id like $1 || ':%'",
        "delete from knobas.source_config where id = $1",
    ] {
        sqlx::query(statement).bind(id).execute(pool).await.unwrap();
    }
}
