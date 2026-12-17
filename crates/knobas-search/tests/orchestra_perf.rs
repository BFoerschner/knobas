//! The launcher's 100 ms over an Orchestra-shaped mirror of 300,000 items
//! (spec #3047, #3049): a gate anyone can re-run, beside `tests/perf.rs`.
//!
//! ```text
//! cargo test -p knobas-search --test orchestra_perf -- --ignored --nocapture
//! ```
//!
//! `just search-perf` runs it with the others. `#[ignore]`d for `perf.rs`'s
//! reasons: it seeds for minutes and asserts on wall-clock time, and a
//! reading taken on a busy machine is not one (#533's re-run standard,
//! `docs/archive/2026-09-v1-5-unattended-rulings.md`).
//!
//! # The fixture
//!
//! [`testing::seed_orchestra`]: 302,000 rows, 41 % kept messages, 37 %
//! processes, 21.5 % kept traces and the small kinds under 0.5 % each, the
//! adapter's mirror sample (`counts.json`) scaled to four instances. Every
//! process, message and trace title holds `trace_id: <uuid>`, so `trace`
//! names nearly every row; each model's name is shared by some 2,800
//! processes and by their messages and traces.
//!
//! Its own file, so its own database (`knobas_db::test_util` keys one on the
//! calling file): `perf.rs`'s budgets are taken on its own fixture alone.
//!
//! # Owed
//!
//! A case another ticket of spec #3047 owes is measured and printed, and
//! marked with that ticket, but not held: the budget holds it once that
//! ticket lands and takes its mark away.

use std::time::Instant;

use knobas_search::picker::Picker;
use knobas_search::{SearchFilters, SearchQuery, Searcher, testing};

/// The launcher's budget, from spec §14.
const BUDGET_MS: u128 = 100;

/// The mirror's size: the sample's 67,712 items times four instances, and
/// some.
const ITEMS: i64 = 302_000;

/// How many timed runs make one reading, after one warm run.
const RUNS: usize = 10;

/// The launcher's shapes of query over an Orchestra mirror, each with the
/// ticket that still owes its budget, if one does.
const CASES: &[(&str, &str, Option<&str>)] = &[
    ("one letter", "f", None),
    ("two letters", "fr", None),
    ("three letters", "fra", None),
    ("a word nearly every title holds", "trace", None),
    ("a model name", "itokeb", None),
    ("two words", "itokeb frame", None),
    ("a typo", "itokep", None),
    ("no match", "zqxwvj", None),
];

fn q(raw: &str) -> SearchQuery {
    SearchQuery {
        titles: false,
        raw: raw.to_owned(),
        limit: 40,
        filters: SearchFilters::default(),
    }
}

/// Nearest-rank p50 and p90 of `samples`, which this sorts.
fn percentiles(samples: &mut [u128]) -> (u128, u128) {
    samples.sort_unstable();
    let at = |p: usize| samples[(samples.len() * p).div_ceil(100).clamp(1, samples.len()) - 1];
    (at(50), at(90))
}

#[tokio::test]
#[ignore = "seeds a 300k Orchestra-shaped mirror and asserts on wall-clock time; run it deliberately"]
async fn the_launcher_is_under_a_hundred_milliseconds_over_three_hundred_thousand_orchestra_items()
{
    let pool = knobas_db::test_util::test_pool().await;
    knobas_db::migrate::run(&pool).await.unwrap();
    let started = Instant::now();
    testing::seed_orchestra(&pool, ITEMS).await.unwrap();
    println!(
        "orchestra: {ITEMS} items seeded in {} s",
        started.elapsed().as_secs()
    );

    // The first-letter index's size, which a UUID cut into chunks made
    // about 29 rows an item (#3052).
    let (rows, size): (i64, String) = sqlx::query_as(
        "select (select count(*) from sync.item_initial),
                pg_size_pretty(pg_total_relation_size('sync.item_initial'))",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    println!("orchestra: the first-letter index holds {rows} rows, {size} with its indexes");

    let picker = Picker::default();
    let loaded = picker.reload(&pool).await.unwrap().expect("one reload");
    println!(
        "orchestra: the picker read {} names and {} words in {} ms",
        loaded.names, loaded.words, loaded.millis
    );
    let searcher = Searcher::new(pool.clone()).with_picker(picker);

    let mut over = Vec::new();
    for (name, raw, owed) in CASES {
        searcher.search(q(raw)).await.expect("the query answers");
        let mut samples = Vec::with_capacity(RUNS);
        let mut rows = 0;
        for _ in 0..RUNS {
            let started = Instant::now();
            let answer = searcher.search(q(raw)).await.expect("the query answers");
            samples.push(started.elapsed().as_millis());
            rows = answer
                .groups
                .iter()
                .map(|group| group.hits.len())
                .sum::<usize>();
        }
        let (p50, p90) = percentiles(&mut samples);
        let mark = owed.map_or(String::new(), |ticket| format!("  owed to {ticket}"));
        println!(
            "orchestra: {name:<32} {raw:<14} {rows:>3} rows  p50 {p50:>4} ms  p90 {p90:>4} ms{mark}"
        );
        if owed.is_none() && p90 > BUDGET_MS {
            over.push(format!("{name} ({raw}): p90 {p90} ms"));
        }
    }
    assert!(
        over.is_empty(),
        "over the launcher's {BUDGET_MS} ms at {ITEMS} Orchestra items: {over:?}"
    );
}
