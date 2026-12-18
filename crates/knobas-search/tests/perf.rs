//! The exit criterion, as a gate anyone can re-run.
//!
//! Spec §14: *"Local search < 100 ms for ~100 k items"*, and M1's exit
//! criterion (interfaces §6.3): *"< 100 ms measured over a ≥ 100 k-item seeded
//! corpus (a bench, not a claim)"*.
//!
//! Both tests here are `#[ignore]`d. Seeding 100 k rows costs tens of seconds,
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
//! Every assertion in this file is wall-clock against a fixed budget, which is
//! why all of them are `#[ignore]`d. On a machine carrying another agent's
//! `just check` this file fails on cases that have never been near the budget:
//! `browse, no text` was measured at 27 ms and at **429 ms** on the same tree
//! within an hour of each other on 2026-09-08, and the rail curve came back
//! non-monotonic, which is a curve saying *measure again* rather than a
//! reading. `the_plan_does_not_decay_after_the_fifth_execution`'s doc comment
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
//! pins a **plan**, and a plan is only a plan over relations the planner has
//! rows in. So it seeds all four branches the launcher unions -- the mirror,
//! [`testing::seed_notes`], and the estate's assets and routes -- and
//! [`assert_every_branch_has_rows`] refuses to measure anything until each of
//! them answers. It has twice measured a statement the app had stopped running
//! (#541, #3062), so it now checks the launcher's against the server.
//!
//! **One database, so what a test seeds the later ones inherit.**
//! `knobas_db::test_util` gives this *binary* one database and libtest runs the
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
//! ## The rail carries the saved-list cap (#533)
//!
//! **Since #2423 (spec #2419) there is no rail on ⌘K**: the built-in lists are
//! gone, `launcher_board` reads the recent items alone, and `smart_lists`
//! (saved lists only) is read by Settings and after a save. The readings
//! below are kept as the ceiling they were; the history is #533's.
//!
//! `knobas.smart_list` was **empty in this fixture** when #506 added it: with
//! nothing saved, `saved::summaries` returns on its first read, so the
//! `smart_lists` assertion below covered the **built-in half of the rail and
//! nothing else**. That is not the budget the feature is held to -- spec #491
//! story 57 says a saved list shows its count *"like the built-ins"*, on the
//! same ⌘K, so the saved half is inside the same 100 ms.
//!
//! That gap was of its own kind and is kept named as one: not a criterion that
//! cannot pass and not a witness blind in one direction, but **a budget whose
//! fixture stopped covering what the budget names** -- the same failure the
//! paragraph above records about the corpus, in a different place.
//!
//! #533 closes it, and the fixture now says so. [`fill_the_rail`] saves
//! [`saved::MAX_SAVED_LISTS`] lists through `saved::create`, cycling [`CASES`]'
//! shapes, so every branch of the `union all` that
//! `knobas_search::sql::saved_summary_sql` builds is a query the launcher
//! actually runs. Both of the board's reads are taken in both of the rail's
//! states at every corpus size, so four readings are printed and not three:
//!
//! * `smart_lists` over an **empty** rail -- the built-in half on its own, and
//!   exactly the reading this file took before #533;
//! * `smart_lists` over a rail carrying **the cap** -- what ⌘K pays, and
//!   what [`BUDGET_MS`] gates;
//! * `launcher_board` over each of the same two rails. It *calls*
//!   `smart_lists` and then reads the recent items, so it pays for the rail
//!   too and its assertion tightened with them; its empty-rail reading is what
//!   says how much of the budget is gone before a saved list exists.
//!
//! The two `smart_lists` readings are printed side by side on the curve rather
//! than one number for the pair, because a rail that has grown expensive and a
//! board that has is the same number until they are told apart.
//!
//! ## The cap is a measured number, not a generous one
//!
//! `saved::MAX_SAVED_LISTS` was added beyond #506's ticket and ratified by the
//! deputy's ruling of 2026-09-08 as **a bound rather than a feature** -- the
//! constant's own doc comment and `CONTEXT.md`'s **Smart list** carry the
//! reason. So the cap is not asserted about here; it is *read off* a curve.
//! [`rail_steps`] walks the rail from empty to the cap at 100 k items,
//! prints `smart_lists` at each step and the marginal cost of one saved list,
//! and the gate then holds the cap's own reading to [`BUDGET_MS`]. A cap this
//! fixture cannot carry inside the budget is a cap that comes down; the budget
//! does not move.
//!
//! It has come down twice: from 64 to sixteen when this curve was first
//! taken (#533), and from sixteen to eight when held re-runs read sixteen's
//! clearance below the measurement's own spread (#653).

use std::time::Instant;

use knobas_search::corpus;
use knobas_search::query::EffectiveFilters;
use knobas_search::{
    KindCatalog, RawHit, SearchFilters, SearchQuery, Searcher, SmartListSummary, Vocabulary, group,
    saved, sql, testing,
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

/// How many runs make one reading of the board's reads, and one rail step.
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

/// One row of the printed curve: what to call it, and which reading it draws.
type BoardRow = (String, fn(&Point) -> Timing);

/// What the board cost over a rail of a stated size.
#[derive(Debug, Clone, Copy)]
struct RailPoint {
    /// How many saved lists were on the rail.
    lists: i64,
    /// How many rows those lists counted between them, so that a reading over
    /// a rail that matched nothing cannot be quoted as a reading over a rail
    /// that worked.
    counted: i64,
    /// `smart_lists`: the rail read on its own.
    read: Timing,
    /// `launcher_board`, which calls `smart_lists` and then reads the recent
    /// items. **The number that binds**, because it is the whole of what ⌘K
    /// pays on an empty query.
    board: Timing,
}

/// One corpus size's whole reading.
struct Point {
    size: i64,
    cases: Vec<(&'static str, Timing)>,
    /// The board with nothing saved: the built-in half of the rail alone, and
    /// the only reading this file took before #533.
    empty: RailPoint,
    /// The board with [`saved::MAX_SAVED_LISTS`] lists on the rail.
    at_cap: RailPoint,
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
/// The board's two reads are timed through this rather than taken once each,
/// which is what this file did until #533. A single sample was defensible
/// while `smart_lists` answered in a millisecond or two off an empty
/// `knobas.smart_list`; it is not once the rail carries the cap, and the
/// argument on [`timings`] -- that a mean, or a lone sample, hides exactly the
/// keystroke the budget is about -- applies to the board unchanged.
///
/// **The warm call is discarded and is not the budget.** The launcher is open
/// for a whole session, and the first call after the rail changes shape is the
/// one that assembles a statement of a size this process has not seen.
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

/// The saved-list counts the rail is measured at, ending at the cap.
///
/// Doubling from an empty rail, and the last step is always the cap itself.
///
/// What the curve has to show is whether the rail's cost is **linear in the
/// number of lists** -- the shape that makes a cap the right instrument at all
/// -- and what one more list costs near the cap. Doubling gives both: a wide
/// base for the slope and its densest points where the constant is decided.
/// The cap is the last step because it is the point the gate asserts on.
fn rail_steps(cap: i64) -> Vec<i64> {
    let mut steps = vec![0];
    let mut count = 1;
    while count < cap {
        steps.push(count);
        count *= 2;
    }
    steps.push(cap);
    steps.dedup();
    steps
}

/// Empty `knobas.smart_list`, one list at a time through `saved::delete`.
async fn clear_the_rail(pool: &sqlx::PgPool) {
    for list in saved::all(pool).await.expect("the rail reads") {
        saved::delete(pool, &list.id)
            .await
            .expect("a saved list deletes");
    }
}

/// Save `count` lists, cycling [`CASES`]' shapes.
///
/// **Through `saved::create` and not an insert**, which is what the ticket asks
/// for and is load-bearing twice over. `create` runs `saved::plan` and refuses
/// a query today's grammar cannot answer, so a rail built this way cannot hold
/// a row that the counting statement leaves out; and the ids it generates are
/// the ones `list:` names, so the fixture is a rail a reader could have built.
///
/// Cycling [`CASES`] rather than repeating one query is what puts every branch
/// of the `union all` under the clock: a rail of nothing but copies of
/// `zzzznothing` is a stack of aggregates over an empty match set, and would
/// measure the statement's shape rather than its work.
async fn fill_the_rail(pool: &sqlx::PgPool, count: i64) {
    let vocab = Vocabulary::load(pool, KindCatalog::default())
        .await
        .expect("the vocabulary loads");
    for index in 0..count {
        let position = usize::try_from(index).expect("a rail smaller than a machine word");
        let (name, raw) = CASES[position % CASES.len()];
        saved::create(pool, &vocab, &format!("{name} {index}"), raw)
            .await
            .unwrap_or_else(|error| {
                panic!("saving {raw:?} as a list, which the fixture needs to run: {error}")
            });
    }
}

/// Read the rail back and prove it is the rail the timings are about.
///
/// This is the guard against the one way this measurement could report a
/// number about nothing. `saved::summaries` leaves a **refused** list out of
/// `saved_summary_sql` entirely -- that is what makes one broken row cheap
/// rather than fatal -- so a rail of rows today's grammar will not run costs
/// the board a single small select and times exactly like the empty rail this
/// ticket exists to stop measuring. `create` cannot produce such a row, and
/// this says so out of the summaries rather than trusting it.
///
/// Answers how many rows the rail counted between them, which the caller
/// prints: a rail whose every list matched nothing is a second way to time an
/// aggregate over nothing.
async fn assert_the_rail_is_counted(searcher: &Searcher, expected: i64) -> i64 {
    let rail = searcher.smart_lists().await.expect("the rail reads");
    let saved: Vec<&SmartListSummary> = rail.iter().collect();
    assert_eq!(
        i64::try_from(saved.len()).expect("a rail smaller than a machine word"),
        expected,
        "the fixture saved {expected} lists and the rail draws {}",
        saved.len()
    );
    if expected == 0 {
        return 0;
    }
    let refused: Vec<&str> = saved
        .iter()
        .filter(|list| list.needs_attention)
        .map(|list| list.description.as_str())
        .collect();
    assert!(
        refused.is_empty(),
        "{} of the fixture's {} saved lists are refused, so they are not in the \
         counting statement at all and this times an emptier rail than it \
         claims. The first: {:?}",
        refused.len(),
        saved.len(),
        refused.first()
    );
    let counted: i64 = saved.iter().map(|list| list.count).sum();
    assert!(
        counted > 0,
        "every saved list on the rail counted zero rows, so the union \
         aggregated over nothing and the reading is not of the rail"
    );
    counted
}

/// Put `lists` saved lists on the rail and time both of the board's reads.
///
/// The **one** place the rail is set up and read. The size loop and the rail
/// curve both go through it, so the two cannot drift into measuring two
/// different things and then be printed in one table as though they had not.
async fn rail_at(pool: &sqlx::PgPool, searcher: &Searcher, lists: i64) -> RailPoint {
    clear_the_rail(pool).await;
    fill_the_rail(pool, lists).await;
    let counted = assert_the_rail_is_counted(searcher, lists).await;
    let read = timings_of(BOARD_RUNS, || searcher.smart_lists()).await;
    let board = timings_of(BOARD_RUNS, || searcher.launcher_board()).await;
    RailPoint {
        lists,
        counted,
        read,
        board,
    }
}

/// The gate: every launcher query under 100 ms at 100 k items, and the board
/// with the saved-list cap on its rail.
///
/// # What the rail contributes (#533)
///
/// The board is measured in both of the rail's states at every size -- empty,
/// which is the built-in half alone, and carrying [`saved::MAX_SAVED_LISTS`]
/// lists -- and the second is what the budget is about, because story 57 puts
/// a saved list's count on the same ⌘K as a built-in's. After the size loop
/// the rail is walked from empty to the cap at the criterion's size, which is
/// the reading the constant in `saved.rs` is chosen from. The module docs
/// carry the reasons and the record.
///
/// # The reading, 2026-09-08 (#533)
///
/// Recorded here for the reason the estate test's own table is: an
/// `#[ignore]`d benchmark whose result lives in a review thread is a claim the
/// next reader has to re-earn before they can tell a regression from a busy
/// machine. p90 in milliseconds:
///
/// ```text
/// case                25000    50000   100000
/// browse, no text        14       29       60   <- worst of the ten at 100 k
/// lists, empty rail      21       24       39
/// lists, 16 saved        37       51       86
/// board, empty rail      21       24       41
/// board, 16 saved        37       51       86
///
/// the rail at 100000 items:
/// saved lists       0    1    2    4    8   16
/// smart_lists      39   53   57   64   86   89
/// launcher_board   42   56   59   66   88   90
/// ```
///
/// Taken with a one-minute load average of 21 falling to 13 -- another agent's
/// frontend suite on this Mac -- and **the gate passed there**, which is worth
/// knowing beside the section above.
///
/// Four runs of this fixture the same morning put `launcher_board` at the cap
/// between **84 and 90 ms**. The two lowest were of earlier commits on this
/// branch and at quieter moments; both runs of the code as it stands read 90,
/// at load averages of 21 and of 12. So take the spread as this measurement's
/// own noise and not as a trend -- a busy machine costs this file a few
/// milliseconds a step until it costs it everything, and the 50 k row of a
/// fifth run, taken while a sibling suite started, had `mine` at 201 ms.
///
/// **An empty board is already 41 ms of the hundred** at 100 k items -- the
/// rail's own read is 39 of it and the recent items the rest -- so a saved
/// list is charged against the fifty-nine that are left, at 3 ms each: room
/// for about twenty, which is where `saved::MAX_SAVED_LISTS = 16` came from.
///
/// **The margin is thin on purpose, and no smaller cap buys much of it.** The
/// gate passed at 84 to 90 against a budget of 100 at sixteen, because the
/// built-ins own most of the budget before a saved list exists. Eight lists
/// read 81 to 88 across three runs against sixteen's 84 to 90 -- never six
/// milliseconds apart -- so halving the allowance would buy almost nothing,
/// and the first cap with real slack is **four**, at 66. Sixteen was the
/// largest number the budget afforded with the gate still able to notice a
/// regression.
///
/// **A second run**, earlier the same morning and with the cap still at its
/// original 64 -- the only way to reach a step past the cap, since
/// `saved::create` refuses the row -- read `launcher_board` at **212 ms** and
/// `smart_lists` at 210 with 64 lists, and 132 and 131 with 32. Twice the
/// budget, and nothing had measured it: that is the whole of what #533 was
/// for. Its steps 0 to 16 read 41 53 55 60 81 84, against the 42 56 59 66 88
/// 90 above.
///
/// What the rail costs depends on the **shapes** on it and not only on how
/// many: the eighth of [`CASES`]' shapes is `browse, no text`, one saved
/// browse over a whole source, and it outweighs several saved searches for a
/// word. That is why the step from 4 to 8 costs more than the step from 8
/// to 16.
///
/// # The reading, 2026-10-12 (#653): the cap steps to eight
///
/// The argument above for sixteen -- "the largest number the budget afforded
/// with the gate still able to notice a regression" -- is overtaken. Held
/// re-runs of #533's standard on `d6673e60` read `board, 16 saved` at 87 to
/// 98 ms and failed the gate in two of five (the rail's `launcher_board` at
/// sixteen at 102, its `smart_lists` at 100), and `1f1de04b` read 105 in one
/// held run of five: the margin was thinner than this measurement's own
/// spread, so #533's rule stepped `saved::MAX_SAVED_LISTS` to eight. Five
/// held runs at eight, p90 at 100 k:
///
/// ```text
/// lists, 8 saved    81 to 85
/// board, 8 saved    84 to 85
///
/// the rail at 100000 items, lowest to highest over the five:
/// saved lists          0       1       2       4       8
/// smart_lists      40-41   52-54   55-56   61-64   82-84
/// launcher_board   42-43   53-55   57-58   62-66   84-90
/// ```
///
/// `saved.rs`'s doc comment on the constant carries every run and the
/// arithmetic.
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
        // The board's reads, in both of the rail's states. Empty first, which
        // is the built-in half on its own and the only reading this file took
        // before #533; then the cap, which is what ⌘K pays. Both readings of
        // both reads, because `launcher_board` contains `smart_lists` and the
        // difference between them is the other half of where the budget goes.
        let empty = rail_at(&pool, &searcher, 0).await;
        let at_cap = rail_at(&pool, &searcher, saved::MAX_SAVED_LISTS).await;
        for (label, timing) in [
            ("smart_lists, empty rail", empty.read),
            ("smart_lists, rail at cap", at_cap.read),
            ("launcher_board, empty rail", empty.board),
            ("launcher_board, rail at cap", at_cap.board),
        ] {
            println!(
                "{size:>7} {label:<28} p50 {:>4} ms  p90 {:>4} ms  max {:>4} ms",
                timing.p50, timing.p90, timing.max
            );
        }
        println!(
            "{size:>7} {:<28} {} lists, {} rows counted",
            "  the rail, as filled", at_cap.lists, at_cap.counted
        );
        curve.push(Point {
            size,
            cases,
            empty,
            at_cap,
        });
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
    let board_rows: [BoardRow; 4] = [
        ("lists, empty rail".to_owned(), |point| point.empty.read),
        (
            format!("lists, {} saved", saved::MAX_SAVED_LISTS),
            |point| point.at_cap.read,
        ),
        ("board, empty rail".to_owned(), |point| point.empty.board),
        (
            format!("board, {} saved", saved::MAX_SAVED_LISTS),
            |point| point.at_cap.board,
        ),
    ];
    for (label, pick) in board_rows {
        print!("{label:<16}");
        for point in &curve {
            print!("{:>9}", pick(point).p90);
        }
        println!();
    }

    // --- what the cap is worth ---
    //
    // `saved::MAX_SAVED_LISTS` is a **bound**, ratified as one: the board's
    // cost grows with the number of lists on the rail, and a number nobody
    // bounds is what the budget exists to refuse. This is the reading behind
    // it -- the same `smart_lists` the gate takes, at the size the criterion
    // names, over rails from empty to the cap -- so that the constant is read
    // off a curve rather than chosen for being generous.
    //
    // **Both** reads at every step, because `launcher_board` is the one that
    // binds: it calls `smart_lists` and then reads the recent items, so the
    // rail's share of the budget is what is left of it after the built-ins and
    // that second read. A cap chosen off the `smart_lists` column alone would
    // be a cap the board cannot afford.
    let at_size = curve.last().expect("at least one size").size;
    println!("--- the rail at {at_size} items: the board by saved-list count, p90 ms ---");
    println!(
        "{:>4}  {:>10}  {:>12}  {:>15}",
        "saved", "rows", "smart_lists", "launcher_board"
    );
    let mut rail: Vec<RailPoint> = Vec::new();
    for step in rail_steps(saved::MAX_SAVED_LISTS) {
        let point = rail_at(&pool, &searcher, step).await;
        println!(
            "{:>4}  {:>10}  {:>12}  {:>15}",
            point.lists, point.counted, point.read.p90, point.board.p90
        );
        rail.push(point);
    }
    let bare = rail.first().expect("a rail curve").board.p90;
    let at_cap = *rail.last().expect("a rail curve");
    let over_bare = at_cap.board.p90.saturating_sub(bare);
    let each = over_bare as f64 / f64::from(u32::try_from(at_cap.lists.max(1)).unwrap_or(u32::MAX));
    println!(
        "  => {} saved lists cost the board {over_bare} ms over the empty rail's \
         {bare} ms, about {each:.2} ms each",
        at_cap.lists
    );
    if each < 0.5 {
        println!(
            "  => one more list costs less than this clock can read; the cap is not what \
             the budget is spent on at this size"
        );
    } else {
        println!(
            "  => at that marginal cost the {BUDGET_MS} ms budget has room for about {:.0} \
             saved lists beside the built-ins and the recent read",
            (BUDGET_MS as f64 - bare as f64).max(0.0) / each
        );
    }
    println!();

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
    // The other two hot paths of the box, held to the same budget: `⌘K` on an
    // empty query runs both, so a slow board is a slow launcher.
    //
    // Three assertions rather than two, because the rail has two states and a
    // single number cannot say which of them went wrong. The empty-rail
    // reading is the claim this file has always made about the built-ins; the
    // rail-at-cap reading is the one #533 adds and is the one story 57 asks
    // for; and `launcher_board` contains the second, so it tightened with it.
    assert!(
        last.empty.read.p90 < BUDGET_MS,
        "smart_lists took {} ms at p90 over an empty rail and {} items",
        last.empty.read.p90,
        last.size
    );
    assert!(
        last.at_cap.read.p90 < BUDGET_MS,
        "smart_lists took {} ms at p90 with {} saved lists on the rail ({} rows \
         counted) over {} items. The budget does not move: the fix is a lower \
         `saved::MAX_SAVED_LISTS`, and the rail curve above says to what.",
        last.at_cap.read.p90,
        last.at_cap.lists,
        last.at_cap.counted,
        last.size
    );
    assert!(
        last.at_cap.board.p90 < BUDGET_MS,
        "launcher_board took {} ms at p90 with {} saved lists on the rail over \
         {} items",
        last.at_cap.board.p90,
        last.at_cap.lists,
        last.size
    );
    // And the curve's own last point, taken after the size loop against a rail
    // built up from empty: the same claim as the one above, over the fixture
    // the cap was read off, so a cap that survives only the loop's fixture
    // cannot be quoted as measured.
    assert_eq!(
        at_cap.lists,
        saved::MAX_SAVED_LISTS,
        "the rail curve must end at the cap"
    );
    assert!(
        at_cap.read.p90 < BUDGET_MS,
        "smart_lists took {} ms at p90 at the cap of {} saved lists over \
         {at_size} items (budget {BUDGET_MS} ms)",
        at_cap.read.p90,
        at_cap.lists
    );
    assert!(
        at_cap.board.p90 < BUDGET_MS,
        "launcher_board took {} ms at p90 at the cap of {} saved lists over \
         {at_size} items (budget {BUDGET_MS} ms)",
        at_cap.board.p90,
        at_cap.lists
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
/// Positional, and checked against `corpus::ALL.len()` before it is used. A
/// fifth corpus added to the launcher with no fixture behind it should stop the
/// plan pin rather than arrive silently as a branch nobody named. The *order* is
/// the report's and nothing else's: a reordered `corpus::ALL` would print the
/// wrong names beside the right numbers, and every assertion below is per branch
/// either way.
const BRANCHES: [&str; 8] = [
    "mirror", "notes", "assets", "routes", "views", "sets", "lists", "logs",
];

/// Every branch the launcher unions holds rows, read through the launcher's own
/// statement -- and how many of them the pinned query matches, printed.
///
/// **The line between widening a plan pin and appearing to.** The pin below is
/// on a plan, and a plan over an empty relation is not a plan the planner had
/// to choose: passing `corpus::ALL` over a fixture that seeds only the mirror
/// would be the same one-corpus statement under a wider name, which is the
/// outcome #541 was filed to prevent rather than to produce.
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
/// those two branches contribute to the plan below is a scan the planner has to
/// cost and statistics it has to read, and no rows in the match set.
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
         added without a seed behind it, and the pin below would take its plan \
         over an empty relation",
        corpora.len(),
        BRANCHES.len()
    );
    for (name, branch) in BRANCHES.iter().zip(corpora) {
        let rows = branch_total(pool, branch, None).await;
        let matching = branch_total(pool, branch, Some(text)).await;
        println!("branch {name:<7} {rows:>7} rows, {matching:>7} matching {text:?}");
        assert!(
            rows > 0,
            "the {name} branch reached no rows, so the plan below would be taken \
             over a relation the planner has nothing to do in -- `corpus::ALL` \
             over an empty corpus is the one-corpus pin this test stopped being"
        );
    }
}

/// How many rows one corpus answers with, over every kind it holds.
///
/// `text` is `None` for browse -- every row the branch can reach -- and
/// `Some(q)` for the rows that query matches. Either way it is the launcher's
/// own statement over that one corpus, and the count is the `totals` CTE's,
/// which is taken over the whole match and not over the page.
async fn branch_total(pool: &sqlx::PgPool, branch: &corpus::Corpus, text: Option<&str>) -> u64 {
    let built = sql::search_sql(&[branch], text, false, &EffectiveFilters::default(), 10, 40);
    let rows: Vec<RawHit> = sql::query_as_with(built).fetch_all(pool).await.unwrap();
    group::group(rows, &KindCatalog::default())
        .iter()
        .map(|found| u64::from(found.total))
        .sum()
}

/// The app does not read the mirror row by row to find what matches a word.
///
/// Pinned here and not in `tests/it/`, because a few thousand rows show
/// nothing: PostgreSQL picks a hash join there whatever it believes about
/// selectivity. The observable is **buffers**, not the plan node. A probe a
/// match cannot touch fewer than about four buffers a row, and a pin on the
/// node would fail on a later PostgreSQL that found a better plan.
///
/// # What the app runs, and so what is measured (#3062)
///
/// Over a mirror whose stored copies are filled ([`corpus::Stored::whole`]),
/// a plain word is answered by one of two callers:
///
/// * **The launcher** counts the word's rows no further than
///   [`sql::RANKED_WHOLE`] and answers a broader one from its names and each
///   kind's newest rows ([`sql::probe_sql`], [`sql::broad_sql`]). It ranks no
///   match set at all ([`the_launcher_reads_a_bounded_answer`]).
/// * **The Docs search** ranks every match, off `sync.item_search` alone, its
///   withdrawn entities read once as a set
///   ([`the_docs_search_joins_its_matches_as_a_set`]).
///
/// Until #3062 this built [`sql::search_sql`] over [`corpus::ALL`], whose
/// mirror is the join to `sync.item` that only an unfilled database reads.
/// That is four buffers a match by construction, and a plan nobody waits on.
/// A query with an author, a parent, a reach, a name glob or a ticket key
/// still takes that join on a filled mirror, since only the mirror's own row
/// answers it, and is not pinned
/// (`docs/decisions/2026-11-16-a-word-many-rows-hold.md`, ruling 11).
///
/// # The fixture
///
/// Every corpus the launcher unions holds rows, because a plan over an empty
/// relation is not one the planner had to choose (#541):
/// [`assert_every_branch_has_rows`] refuses to measure until each answers.
///
/// That the statement is not left to a cached plan is the other half of the
/// same defect, and no plan shows it:
/// [`the_plan_does_not_decay_after_the_fifth_execution`].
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
        "the seeded mirror is not filled, so the app would not run over it \
         what is measured below"
    );
    let corpora = corpus::with_mirror(corpus::searched(corpus::ALL, false, true), stored.mirror);
    assert_every_branch_has_rows(&pool, &corpora, "ledger").await;
    assert_eq!(
        testing::match_count(&pool, "ledger").await.unwrap(),
        100_000,
        "`ledger` is in every row of the mirror"
    );

    the_launcher_reads_a_bounded_answer(&pool, &corpora).await;
    the_docs_search_joins_its_matches_as_a_set(&pool, stored.mirror).await;
}

/// The launcher's half: the two statements `Searcher::search` runs for a word
/// many rows hold, the count and then the bounded answer.
async fn the_launcher_reads_a_bounded_answer(pool: &sqlx::PgPool, corpora: &[&corpus::Corpus]) {
    let filters = EffectiveFilters {
        excerpts: true,
        hidden_kinds: vec!["commit".to_owned()],
        ..EffectiveFilters::default()
    };
    let count = sql::probe_sql("ledger", true, &filters, sql::RANKED_WHOLE).unwrap();
    let answer = sql::broad_sql(
        corpora,
        "ledger",
        true,
        &filters,
        10,
        40,
        sql::Names::Ranked,
        sql::WALK,
        sql::RANKED_WHOLE,
    )
    .unwrap();

    // That these are the searcher's own statements is read off a connection it
    // just searched on: it prepares both by name, so the server holds the text.
    let one = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .connect_with((*pool.connect_options()).clone())
        .await
        .unwrap();
    Searcher::new(one.clone())
        .search(q("ledger"))
        .await
        .unwrap();
    let ran: Vec<String> = sqlx::query_scalar("select statement from pg_prepared_statements")
        .fetch_all(&one)
        .await
        .unwrap();
    one.close().await;
    for (name, built) in [("count", &count), ("answer", &answer)] {
        assert!(
            ran.iter().any(|text| text == built.sql()),
            "the launcher no longer runs the {name} this pin measures: build \
             here what `Searcher::search` runs for `ledger` on a filled mirror"
        );
    }

    let mut buffers = 0;
    for (name, built) in [("count", count), ("answer", answer)] {
        let plan = sql::explain_kept(pool, built, false).await.unwrap();
        println!("--- the launcher's {name}\n{plan}");
        buffers += total_buffers(&plan);
    }
    println!("the launcher touched {buffers} buffers");
    assert!(
        buffers < 80_000,
        "the launcher touched {buffers} buffers for a word 80,000 of its rows hold"
    );
}

/// The Docs search's half (`Searcher::page_search`), where words still rank
/// every match.
async fn the_docs_search_joins_its_matches_as_a_set(
    pool: &sqlx::PgPool,
    mirror: &'static corpus::Corpus,
) {
    let pages = EffectiveFilters {
        kinds: vec!["page".to_owned()],
        ..EffectiveFilters::default()
    };
    let built = sql::search_sql(&[mirror], Some("ledger"), true, &pages, 50, 50);
    let plan = sql::explain_matched(pool, built, cfg!(windows))
        .await
        .unwrap();
    println!("--- the Docs search\n{plan}");
    let buffers = total_buffers(&plan);
    let found = Searcher::new(pool.clone())
        .page_search("ledger", None, 50)
        .await
        .unwrap()
        .unwrap();
    let matches = i64::from(found.total);
    assert_eq!(matches, 20_000, "one seeded row in five is a page");
    assert!(
        buffers < matches,
        "the Docs search touched {buffers} buffers for {matches} matches"
    );
}

/// The plan does not decay once PostgreSQL stops custom-planning.
///
/// A named prepared statement is custom-planned for five executions and then
/// may go generic -- and a generic plan cannot know the tsquery, so it
/// mis-estimates and reverts to the per-row join above. This is the shape of
/// bug that a test running a query three times cannot see: it appears on the
/// **sixth** keystroke of a session.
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
         {early} ms. PostgreSQL switches a named prepared statement to a \
         generic plan after the fifth execution, and a generic plan cannot know \
         the tsquery -- see `sql::query_as_with`, which asks for the unnamed \
         statement precisely to stop this.\nruns: {runs:?}"
    );
}

/// The most shared buffers any node of an `explain (buffers)` output touched,
/// found in the cache or read from disk.
///
/// A node's count already includes its children's, so the largest is the whole
/// statement's. The read ones count too: a page evicted before the plan ran was
/// still touched. The `temp` ones, a sort's or a hash's own files, do not.
///
/// # Panics
///
/// If the plan carries no buffer count: a zero would satisfy every bound above
/// on a run that measured nothing.
fn total_buffers(plan: &str) -> i64 {
    let counted = |shared: &str, word: &str| {
        shared
            .split_whitespace()
            .find_map(|part| part.strip_prefix(word))
            .and_then(|n| n.parse::<i64>().ok())
            .unwrap_or(0)
    };
    let most = plan
        .lines()
        .filter_map(|line| line.split("Buffers: shared ").nth(1))
        .filter_map(|rest| rest.split(',').next())
        .map(|shared| counted(shared, "hit=") + counted(shared, "read="))
        .max()
        .unwrap_or(0);
    assert!(
        most > 0,
        "no buffer counts in the plan, so this test measured nothing:\n{plan}"
    );
    most
}

/// Lines of the plans read for #3062. Adding the second's `temp read` made its
/// 412,688 buffers 424,584.
#[test]
fn a_plans_buffers_are_the_shared_ones_hit_or_read() {
    let before = "  Buffers: shared hit=13408 read=8344, temp read=1411 written=1413\n\
                  \x20   Buffers: shared hit=13195 read=8344";
    let base = "  Buffers: shared hit=412688, temp read=11896 written=6264\n\
                \x20   Buffers: temp read=1411 written=710";
    assert_eq!(total_buffers(before), 21_752);
    assert_eq!(total_buffers(base), 412_688);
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
    // fixture cycles five kinds through every source, so the walk down each source's
    // newest rows settles it. Read whole, this source costs the grouped read on every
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
