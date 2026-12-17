//! The launcher's 100 ms over an Orchestra-shaped mirror of 300,000 items
//! (spec #3047, #3049): a gate anyone can re-run, beside `tests/perf.rs`.
//!
//! ```text
//! cargo test --release -p knobas-search --test orchestra_perf -- --ignored --nocapture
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
//! It is measured twice: with every kind searchable, and after the
//! Orchestra adapter declares its kept messages and traces not searchable
//! (#3050), which the test stores and works off as the boot screen does,
//! timed.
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

/// What the picker's reload after a run of 100 changed items may take
/// (#3053): under 10 ms.
const RELOAD_BUDGET_MS: u128 = 10;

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

/// Print the first-letter index's size, reload `picker` whole, and time
/// every case of [`CASES`] with it, each line headed by `label`; a case
/// over its budget goes into `over`.
async fn measure(pool: &sqlx::PgPool, picker: &Picker, label: &str, over: &mut Vec<String>) {
    // The first-letter index's size, which a trace id cut into pieces made
    // about 29 rows an item (#3052).
    let (rows, size): (i64, String) = sqlx::query_as(
        "select (select count(*) from sync.item_initial),
                pg_size_pretty(pg_total_relation_size('sync.item_initial'))",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    println!("orchestra: {label}the first-letter index holds {rows} rows, {size} with its indexes");

    let loaded = picker.reload(pool).await.unwrap().expect("one reload");
    println!(
        "orchestra: {label}the picker read {} names and {} words in {} ms",
        loaded.names, loaded.words, loaded.millis
    );
    let searcher = Searcher::new(pool.clone()).with_picker(picker.clone());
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
            "orchestra: {label}{name:<32} {raw:<14} {rows:>3} rows  p50 {p50:>4} ms  p90 {p90:>4} ms{mark}"
        );
        if owed.is_none() && p90 > BUDGET_MS {
            over.push(format!("{label}{name} ({raw}): p90 {p90} ms"));
        }
    }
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

    let picker = Picker::default();
    let mut over = Vec::new();
    measure(&pool, &picker, "", &mut over).await;

    // The Orchestra adapter's kept messages and traces declared not
    // searchable (#3050), stored and worked off a batch at a time as
    // `Searcher::declaring_with` does on the boot screen.
    let started = Instant::now();
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("set local knobas.owe_declared = 'on'")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query(
        r#"insert into sync.parent_declaration (adapter_kind, payload_paths)
           values ('orchestra', '[{"kind": "message", "searchable": false},
                                  {"kind": "trace", "searchable": false}]')
           on conflict (adapter_kind) do update set payload_paths = excluded.payload_paths"#,
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let stored = started.elapsed().as_millis();
    let mut resolved = 0;
    loop {
        let read: i32 = sqlx::query_scalar("select sync.resolve_owed($1)")
            .bind(i32::try_from(knobas_search::REREAD_BATCH).unwrap())
            .fetch_one(&pool)
            .await
            .unwrap();
        if read == 0 {
            break;
        }
        resolved += read;
    }
    println!(
        "orchestra: messages and traces taken out of search: {resolved} items in {} s \
         (the declaration stored in {stored} ms)",
        started.elapsed().as_secs()
    );
    let started = Instant::now();
    knobas_core::word_list::fill(&pool).await.unwrap();
    println!(
        "orchestra: the word list read again in {} s",
        started.elapsed().as_secs()
    );
    sqlx::query("vacuum (analyze) sync.item_search")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("vacuum (analyze) sync.item_initial")
        .execute(&pool)
        .await
        .unwrap();
    measure(&pool, &picker, "processes only: ", &mut over).await;

    // The picker's reload after a run of 100 changed items reads those
    // items alone (#3053): a run renames 100 processes, and the picker
    // reads them again, ten runs after a first.
    let mut samples = Vec::with_capacity(RUNS);
    for run in 0..=RUNS {
        sqlx::query(
            "update sync.item set title = title || ' r' || $1
              where entity_id in (select entity_id from sync.item where kind = 'process'
                                   order by entity_id limit 100)",
        )
        .bind(i32::try_from(run).unwrap())
        .execute(&pool)
        .await
        .unwrap();
        let started = Instant::now();
        let loaded = picker.reload(&pool).await.unwrap().expect("one reload");
        let took = started.elapsed().as_millis();
        assert_eq!(loaded.read, 100, "the run's items alone");
        if run > 0 {
            samples.push(took);
        }
    }
    let (p50, p90) = percentiles(&mut samples);
    println!(
        "orchestra: {:<32} {:<14} {:>3} rows  p50 {p50:>4} ms  p90 {p90:>4} ms",
        "the picker after a run of 100", "", 100
    );
    if p90 >= RELOAD_BUDGET_MS {
        over.push(format!("the picker's reload: p90 {p90} ms"));
    }
    assert!(
        over.is_empty(),
        "over the launcher's {BUDGET_MS} ms at {ITEMS} Orchestra items: {over:?}"
    );
}
