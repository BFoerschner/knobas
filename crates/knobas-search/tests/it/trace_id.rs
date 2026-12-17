//! A trace id is one value in the first-letter index (#3052, spec #3047).
//!
//! Every Orchestra process, message and trace title holds
//! `trace_id: <uuid>`, and the parser cuts a UUID into up to eight lexemes,
//! each written to `sync.item_initial` under its first one, two and three
//! characters: about 29 rows an item, 9 M rows and 1.45 GB on a mirror of
//! 300,000. A UUID-shaped token (8-4-4-4-12 hex digits) in a title or a key
//! is written there once, whole. Pasting it finds its item as before;
//! typing its first characters no longer finds it by its name (Björn,
//! 2026-12-17). Business keys are indexed as before.
//!
//! This module has a database of its own (`knobas_db::test_util` keys it by
//! file); the test of the rewrite takes a scratch database, since it unmarks
//! the rewrite for every reader.

use std::collections::BTreeSet;

use knobas_search::{SearchResponse, Searcher};

use super::item_search::source;
use super::one_letter::{at, item, out_of_step, pool, query};

const TRACE: &str = "4eb1a580-253e-5727-8b6a-c890815b70e6";
const OTHER: &str = "5fc2b691-364f-6838-9c7b-d901926c81f7";

/// The ids of `kind`'s hits, in order.
fn hits(response: &SearchResponse, kind: &str) -> Vec<String> {
    response
        .groups
        .iter()
        .filter(|group| group.kind == kind)
        .flat_map(|group| group.hits.iter().map(|hit| hit.row.entity_id.clone()))
        .collect()
}

/// `id`'s rows in the first-letter index.
async fn initials(pool: &sqlx::PgPool, id: &str) -> BTreeSet<String> {
    sqlx::query_scalar("select initial from sync.item_initial where entity_id = $1")
        .bind(id)
        .fetch_all(pool)
        .await
        .unwrap()
        .into_iter()
        .collect()
}

/// **A pasted trace id finds the process whose title holds it, first in its
/// kind**, typed whole or pasted, in either case. A business key typed whole
/// or by its start finds its process, as before.
#[tokio::test]
async fn a_pasted_trace_id_finds_its_process() {
    let pool = pool().await;
    let s = source("trace");
    let process = item(
        &pool,
        &s,
        "process",
        "P-1",
        &format!("itokeb frame BK-77812 · trace_id: {TRACE}"),
        &format!("trace_id: {TRACE}\nITOKEB_FRAME\ncompleted"),
        at(5),
    )
    .await;
    let message = item(
        &pool,
        &s,
        "message",
        "M-1",
        &format!("risobi_body · itokeb frame BK-77812 · trace_id: {TRACE}"),
        "risobi_body\nkept",
        at(6),
    )
    .await;
    // A newer process of the same model under another trace id.
    let other = item(
        &pool,
        &s,
        "process",
        "P-2",
        &format!("itokeb frame BK-77950 · trace_id: {OTHER}"),
        &format!("trace_id: {OTHER}\nITOKEB_FRAME\ncompleted"),
        at(8),
    )
    .await;
    let searcher = Searcher::new(pool.clone());

    for raw in [TRACE.to_owned(), TRACE.to_uppercase(), format!("{TRACE} ")] {
        for titles in [false, true] {
            let answer = searcher.search(query(&s, &raw, titles)).await.unwrap();
            assert_eq!(
                hits(&answer, "process"),
                std::slice::from_ref(&process),
                "{raw:?}, titles: {titles}"
            );
            assert_eq!(
                hits(&answer, "message"),
                std::slice::from_ref(&message),
                "{raw:?}"
            );
        }
    }
    for raw in ["BK-77812", "bk-77812", "BK-77812 "] {
        let answer = searcher.search(query(&s, raw, false)).await.unwrap();
        assert_eq!(
            hits(&answer, "process"),
            std::slice::from_ref(&process),
            "{raw:?}"
        );
    }
    // By its start: both keys begin so, the newer first.
    for raw in ["BK-77", "bk-7"] {
        let answer = searcher.search(query(&s, raw, true)).await.unwrap();
        assert_eq!(
            hits(&answer, "process"),
            [other.clone(), process.clone()],
            "{raw:?}"
        );
    }
}

/// **A title holding one UUID adds one first-letter row for it, not one per
/// chunk.** Its other words' first characters are written as before, and
/// so is a key's. Under *Titles*, which a word's first characters are
/// answered by names alone in, the trace id's first characters find it no
/// longer.
#[tokio::test]
async fn a_uuid_is_one_row_of_the_first_letter_index() {
    let pool = pool().await;
    let s = source("whole");
    let trace = item(
        &pool,
        &s,
        "trace",
        "T-1",
        &format!("Trace · trace_id: {TRACE}"),
        "",
        at(1),
    )
    .await;
    let expected: BTreeSet<String> = ["", "t", "tr", "tra", "i", "id", TRACE]
        .into_iter()
        .map(str::to_owned)
        .collect();
    assert_eq!(initials(&pool, &trace).await, expected);

    // In capitals, at the start of a title, and twice: once each, lower
    // case, the one it starts with leading.
    let keyed = item(
        &pool,
        &s,
        "scenario",
        "S-1",
        &format!("{} settle {OTHER} payout {OTHER}", TRACE.to_uppercase()),
        "",
        at(2),
    )
    .await;
    let rows: Vec<(String, bool)> = sqlx::query_as(
        "select initial, leads from sync.item_initial
          where entity_id = $1 and length(initial) > 3 order by initial",
    )
    .bind(&keyed)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows, [(TRACE.to_owned(), true), (OTHER.to_owned(), false)]);
    let short: BTreeSet<String> = initials(&pool, &keyed)
        .await
        .into_iter()
        .filter(|initial| initial.len() <= 3)
        .collect();
    let words: BTreeSet<String> = ["", "s", "se", "set", "p", "pa", "pay"]
        .into_iter()
        .map(str::to_owned)
        .collect();
    assert_eq!(short, words);
    assert_eq!(out_of_step(&pool, &s).await, 0);

    for raw in ["4", "4e", "4eb", "c89"] {
        let answer = Searcher::new(pool.clone())
            .search(query(&s, raw, true))
            .await
            .unwrap();
        assert!(hits(&answer, "trace").is_empty(), "{raw:?}");
    }
}

/// **The rows written before are rewritten**, behind the app's bring-up
/// (`knobas_core::item_initial::fill`), and the table stays whole while
/// they are: the launcher reads the stored rows throughout. An item whose
/// rows were written cut into chunks gets one row for its UUID, and every
/// other item is left as it is.
#[tokio::test]
async fn the_rows_written_before_are_rewritten() {
    let pool = knobas_db::test_util::scratch_database("trace_id_rewrite")
        .await
        .pool(4)
        .await
        .expect("a pool on the scratch database");
    let s = source("rewrite");
    let mut traced = Vec::new();
    for n in 0..400 {
        let uuid = format!("{n:08x}-253e-5727-8b6a-c890815b70e6");
        let title = format!("Trace · itokeb frame · trace_id: {uuid}");
        traced.push(item(&pool, &s, "trace", &format!("T-{n}"), &title, "", at(n)).await);
    }
    let plain = item(&pool, &s, "ticket", "OPS-1", "Payout scheduler", "", at(1)).await;
    let rewritten = initials(&pool, &traced[0]).await;
    let untouched = initials(&pool, &plain).await;

    // As a mirror written before the change holds them: every UUID cut into
    // its lexemes, each under its first characters, and no row whole.
    sqlx::query(
        "delete from sync.item_initial x using sync.item i
          where x.entity_id = i.entity_id and i.entity_id like $1 || ':T-%'",
    )
    .bind(&s)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "insert into sync.item_initial (entity_id, initial, leads, kind, source_id, item_updated_at)
         select i.entity_id, p.initial, p.initial in ('t', 'tr', 'tra', ''), i.kind, i.source_id,
                i.item_updated_at
           from sync.item i
          cross join lateral (select distinct left(x, n) as initial
                                from unnest(tsvector_to_array(ts_filter(i.fts, '{a}'))) x,
                                     generate_series(1, 3) n
                               where length(x) >= n
                              union select '') p
          where i.entity_id like $1 || ':T-%'",
    )
    .bind(&s)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("delete from sync.item_initial_uuid_whole")
        .execute(&pool)
        .await
        .unwrap();
    assert!(initials(&pool, &traced[0]).await.contains("c89"));
    assert!(out_of_step(&pool, &s).await > 0);

    // Until the rewrite has passed, the table is whole and the rows not yet
    // rewritten answer as they did: the pasted id finds its item first, and
    // its first characters still find it by its name.
    assert!(knobas_core::item_initial::whole(&pool).await.unwrap());
    let pasted = "00000000-253e-5727-8b6a-c890815b70e6";
    let searcher = Searcher::new(pool.clone());
    for titles in [false, true] {
        let answer = searcher.search(query(&s, pasted, titles)).await.unwrap();
        assert_eq!(
            hits(&answer, "trace").first(),
            Some(&traced[0]),
            "before the rewrite, titles: {titles}"
        );
    }
    let answer = searcher.search(query(&s, "c89", true)).await.unwrap();
    assert!(!hits(&answer, "trace").is_empty(), "before the rewrite");

    let batches = knobas_core::item_initial::fill(&pool).await.unwrap();
    assert!(batches > 0, "every item looked at");
    assert_eq!(out_of_step(&pool, &s).await, 0);
    assert_eq!(initials(&pool, &traced[0]).await, rewritten);
    assert_eq!(initials(&pool, &plain).await, untouched);
    assert!(knobas_core::item_initial::whole(&pool).await.unwrap());
    for titles in [false, true] {
        let answer = searcher.search(query(&s, pasted, titles)).await.unwrap();
        assert_eq!(
            hits(&answer, "trace").first(),
            Some(&traced[0]),
            "after the rewrite, titles: {titles}"
        );
    }
    let answer = searcher.search(query(&s, "c89", true)).await.unwrap();
    assert!(hits(&answer, "trace").is_empty(), "after the rewrite");
    assert_eq!(
        knobas_core::item_initial::fill(&pool).await.unwrap(),
        0,
        "nothing left to rewrite"
    );
}
