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
//! It is seeded as a mirror written before migration `0117` holds it, its
//! vectors cut into the parser's pieces, and measured before the rewrite of
//! the vectors behind the app (#3063), which is timed, and after. A write
//! of 10,000 processes' titles is timed under `0117`'s vector and under the
//! one before, alternated. Its word list is written as before migration
//! `0118`, a value cut into the `simple` parser's pieces, and read again
//! (`knobas_core::word_list::fill`) right after the vectors' rewrite.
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

/// `0117`'s trigger function written as the generated column before it
/// wrote the vector (`0072`): a mirror written before the change, for the
/// seed and the write's comparison.
const VECTOR_BEFORE_0117: &str = r"create or replace function sync.item_vector_written() returns trigger
language plpgsql as $fn$
begin
  new.fts := setweight(to_tsvector('english', coalesce(new.title, '')), 'A') ||
    setweight(case when strpos(coalesce(new.title, ''), '/') > 0
                   then to_tsvector('english', translate(new.title, '/', ' '))
                   else ''::tsvector end, 'A') ||
    setweight(case when new.kind = 'ticket'
                   then to_tsvector('english', substr(new.entity_id, strpos(new.entity_id, ':') + 1))
                   else ''::tsvector end, 'A') ||
    setweight(case when new.kind = 'pr'
                   then to_tsvector('english', coalesce(substring(new.entity_id from '#([0-9]+)$'), ''))
                   else ''::tsvector end, 'A') ||
    setweight(to_tsvector('english', coalesce(new.key_cell, '')), 'A') ||
    setweight(to_tsvector('english', coalesce(new.body_text, '')), 'B');
  return new;
end
$fn$";

/// `0117`'s trigger function as the migration writes it.
const VECTOR_0117: &str = r"create or replace function sync.item_vector_written() returns trigger
language plpgsql as $fn$
begin
  new.fts := sync.item_vector(new.title, new.kind, new.entity_id, new.key_cell, new.body_text);
  return new;
end
$fn$";

/// `0100`'s `sync.words_of`, as every list before `0118` was written: a
/// business key's value cut into the `simple` parser's pieces.
const WORDS_BEFORE_0118: &str = r"create or replace function sync.words_of(title text, body text)
returns setof text
language sql immutable parallel safe as $fn$
  select w
    from unnest(tsvector_to_array(to_tsvector('simple', coalesce(title, '') || ' ' || coalesce(body, '')))) w
   where w ~ '^[[:alpha:]][[:alnum:]]{2,39}$'
$fn$";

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
/// every case of [`CASES`] and of `values` (a trace id's, unowed) with it,
/// each line headed by `label`; a case over its budget goes into `over`.
async fn measure(
    pool: &sqlx::PgPool,
    picker: &Picker,
    values: &[(String, String)],
    label: &str,
    over: &mut Vec<String>,
) {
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
    // The word list's size, which a value's pieces swelled (`0118`).
    let (words, size): (i64, String) = sqlx::query_as(
        "select (select count(*) from sync.word),
                pg_size_pretty(pg_total_relation_size('sync.word'))",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    println!("orchestra: {label}the word list holds {words} words, {size} with its index");

    let loaded = picker.reload(pool).await.unwrap().expect("one reload");
    println!(
        "orchestra: {label}the picker read {} names and {} words in {} ms",
        loaded.names, loaded.words, loaded.millis
    );
    let searcher = Searcher::new(pool.clone()).with_picker(picker.clone());
    let cases = CASES
        .iter()
        .map(|(name, raw, owed)| ((*name).to_owned(), (*raw).to_owned(), *owed))
        .chain(
            values
                .iter()
                .map(|(name, raw)| (name.clone(), raw.clone(), None)),
        );
    for (name, raw, owed) in cases {
        let raw = raw.as_str();
        searcher.search(q(raw)).await.expect("the query answers");
        let mut samples = Vec::with_capacity(RUNS);
        let mut rows = 0;
        let mut few = Vec::new();
        for _ in 0..RUNS {
            let started = Instant::now();
            let answer = searcher.search(q(raw)).await.expect("the query answers");
            samples.push(started.elapsed().as_millis());
            rows = answer
                .groups
                .iter()
                .map(|group| group.hits.len())
                .sum::<usize>();
            few = answer
                .groups
                .iter()
                .flat_map(|group| group.hits.iter().map(|hit| hit.row.entity_id.clone()))
                .collect();
        }
        let (p50, p90) = percentiles(&mut samples);
        let mark = owed.map_or(String::new(), |ticket| format!("  owed to {ticket}"));
        println!(
            "orchestra: {label}{name:<32} {raw:<14} {rows:>3} rows  p50 {p50:>4} ms  p90 {p90:>4} ms{mark}"
        );
        // What a trace id's piece still finds, by name.
        if name.starts_with("a piece") && rows <= 3 {
            println!("orchestra: {label}  found {few:?}");
        }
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
    // Seeded as a mirror written before `0117` holds it (#3063).
    sqlx::query(VECTOR_BEFORE_0117)
        .execute(&pool)
        .await
        .unwrap();
    // And its word list as written before `0118`.
    let words_0118: String =
        sqlx::query_scalar("select pg_get_functiondef('sync.words_of(text, text)'::regprocedure)")
            .fetch_one(&pool)
            .await
            .unwrap();
    sqlx::query(WORDS_BEFORE_0118).execute(&pool).await.unwrap();
    let started = Instant::now();
    testing::seed_orchestra(&pool, ITEMS).await.unwrap();
    println!(
        "orchestra: {ITEMS} items seeded in {} s",
        started.elapsed().as_secs()
    );
    sqlx::query(VECTOR_0117).execute(&pool).await.unwrap();
    sqlx::query("delete from sync.item_vector_keys_whole")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(sqlx::AssertSqlSafe(words_0118))
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("delete from sync.word_keys_whole")
        .execute(&pool)
        .await
        .unwrap();

    // A trace id pasted, begun past the parser's first piece, and a piece
    // inside it, which finds nothing once the vectors are rewritten.
    let trace: String = sqlx::query_scalar(
        "select substring(title from 'trace_id: (.*)$') from sync.item
          where kind = 'process' order by entity_id limit 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let values = [
        ("a trace id pasted".to_owned(), trace.clone()),
        ("a trace id's start".to_owned(), trace[..11].to_owned()),
        (
            "a piece inside a trace id".to_owned(),
            trace[24..28].to_owned(),
        ),
    ];

    let picker = Picker::default();
    let mut over = Vec::new();
    // Not held to the budget: a mirror on its way.
    measure(
        &pool,
        &picker,
        &values,
        "before the rewrite: ",
        &mut Vec::new(),
    )
    .await;

    // The rewrite of the vectors behind the app (#3063, `0117`).
    let started = Instant::now();
    let batches = knobas_core::item_search::fill(&pool).await.unwrap();
    println!(
        "orchestra: the vectors rewritten in {} s, {batches} batches",
        started.elapsed().as_secs()
    );
    let (items, search): (String, String) = sqlx::query_as(
        "select pg_size_pretty(pg_total_relation_size('sync.item')),
                pg_size_pretty(pg_total_relation_size('sync.item_search'))",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    println!("orchestra: sync.item {items}, sync.item_search {search}, after the rewrite");
    // The word list read again without a value's pieces (`0118`), as the
    // fill after the vectors' does at bring-up.
    let started = Instant::now();
    let batches = knobas_core::word_list::fill(&pool).await.unwrap();
    println!(
        "orchestra: the word list read again without a value's pieces in {} s, {batches} batches",
        started.elapsed().as_secs()
    );
    measure(&pool, &picker, &values, "", &mut over).await;

    // A write of 10,000 processes' titles under `0117`'s vector and under
    // the one before it, alternated.
    let write = |function: &'static str| {
        let pool = pool.clone();
        async move {
            sqlx::query(function).execute(&pool).await.unwrap();
            let started = Instant::now();
            sqlx::query(
                "update sync.item set title = title || ' w'
                  where entity_id in (select entity_id from sync.item where kind = 'process'
                                       order by entity_id limit 10000)",
            )
            .execute(&pool)
            .await
            .unwrap();
            started.elapsed().as_millis()
        }
    };
    let mut before = Vec::new();
    let mut after = Vec::new();
    for round in 0..4 {
        if round % 2 == 0 {
            after.push(write(VECTOR_0117).await);
            before.push(write(VECTOR_BEFORE_0117).await);
        } else {
            before.push(write(VECTOR_BEFORE_0117).await);
            after.push(write(VECTOR_0117).await);
        }
    }
    sqlx::query(VECTOR_0117).execute(&pool).await.unwrap();
    println!(
        "orchestra: 10,000 processes' titles written: {after:?} ms under 0117, \
         {before:?} ms under the vector before"
    );
    sqlx::query(
        "update sync.item set title = regexp_replace(title, '( w)+$', '')
          where kind = 'process' and title ~ ' w$'",
    )
    .execute(&pool)
    .await
    .unwrap();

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
    measure(&pool, &picker, &values, "processes only: ", &mut over).await;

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
