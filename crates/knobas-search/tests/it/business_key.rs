//! A business key's value is one value in the first-letter index (#3052,
//! reworked on Björn's ruling of 2026-12-17, spec #3047).
//!
//! An Orchestra process is titled by its model and its business keys,
//! `itokeb frame · trace_id: <uuid>, extOrderId: ORD-2024-0001`, its kept
//! messages and trace by that title after a word of their own. A trace id is
//! not special: every value of a title's keys, whatever its shape, is
//! written once whole and by its first characters, and is found pasted,
//! typed whole or by its start, and never by a piece inside it. The keys
//! are the `name: value` pairs after a title's last ` · ` (migration
//! `0114`).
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

/// `id`'s rows in the first-letter index, but for `·`, a lexeme of its own
/// under the C locale only.
async fn initials(pool: &sqlx::PgPool, id: &str) -> BTreeSet<String> {
    sqlx::query_scalar("select initial from sync.item_initial where entity_id = $1")
        .bind(id)
        .fetch_all(pool)
        .await
        .unwrap()
        .into_iter()
        .filter(|initial: &String| initial != "·")
        .collect()
}

fn set(rows: &[&str]) -> BTreeSet<String> {
    rows.iter().map(|row| (*row).to_owned()).collect()
}

/// **A business key is found pasted, typed whole or by its start**, a trace
/// id as an order number: the process whose title holds it first in its
/// kind, in either case.
#[tokio::test]
async fn a_business_key_is_found_pasted_typed_whole_or_by_its_start() {
    let pool = pool().await;
    let s = source("keys");
    let process = item(
        &pool,
        &s,
        "process",
        "P-1",
        &format!("itokeb frame · trace_id: {TRACE}, extOrderId: ORD-2024-0001"),
        &format!("trace_id: {TRACE}\nITOKEB_FRAME\ncompleted"),
        at(5),
    )
    .await;
    let message = item(
        &pool,
        &s,
        "message",
        "M-1",
        &format!("risobi_body · itokeb frame · trace_id: {TRACE}, extOrderId: ORD-2024-0001"),
        "risobi_body\nkept",
        at(6),
    )
    .await;
    // A newer process of the same model under other keys.
    let other = item(
        &pool,
        &s,
        "process",
        "P-2",
        &format!("itokeb frame · trace_id: {OTHER}, extOrderId: ORD-2025-0007"),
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
    for raw in ["ORD-2024-0001", "ord-2024-0001", "ORD-2024-0001 "] {
        for titles in [false, true] {
            let answer = searcher.search(query(&s, raw, titles)).await.unwrap();
            assert_eq!(
                hits(&answer, "process"),
                std::slice::from_ref(&process),
                "{raw:?}, titles: {titles}"
            );
        }
    }
    // By its start, one to three characters answered by names alone under
    // *Titles*: a trace id's as an order number's.
    for raw in ["4", "4e", "4EB"] {
        let answer = searcher.search(query(&s, raw, true)).await.unwrap();
        assert_eq!(
            hits(&answer, "process"),
            std::slice::from_ref(&process),
            "{raw:?}"
        );
    }
    for raw in ["5fc", "5F"] {
        let answer = searcher.search(query(&s, raw, true)).await.unwrap();
        assert_eq!(
            hits(&answer, "process"),
            std::slice::from_ref(&other),
            "{raw:?}"
        );
    }
    // Not by a piece inside it, Björn's example: `2024` does not find
    // `ORD-2024-0001`, by its name or its words.
    for raw in ["2024", "0001", "202"] {
        for titles in [false, true] {
            let answer = searcher.search(query(&s, raw, titles)).await.unwrap();
            assert!(
                hits(&answer, "process").is_empty(),
                "{raw:?}, titles: {titles}"
            );
        }
    }
    // Both orders begin so, the newer first.
    for raw in ["o", "or", "ORD", "ORD-202"] {
        let answer = searcher.search(query(&s, raw, true)).await.unwrap();
        assert_eq!(
            hits(&answer, "process"),
            [other.clone(), process.clone()],
            "{raw:?}"
        );
    }
}

/// **A title's business key value is one row whole and its first
/// characters, never a piece inside it.** Its other words' first characters
/// are written as before, the keys' names included. A last part after ` · `
/// that is not `name: value` pairs, every piece of it, holds no keys, and is
/// words.
#[tokio::test]
async fn a_business_key_is_one_value_of_the_first_letter_index() {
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
    assert_eq!(
        initials(&pool, &trace).await,
        set(&["", "t", "tr", "tra", "i", "id", "4", "4e", "4eb", TRACE])
    );

    let keyed = item(
        &pool,
        &s,
        "process",
        "P-1",
        "settle payout · extOrderId: ORD_2024_0001, customer: ACME Corp, retries: , ok: 0",
        "",
        at(2),
    )
    .await;
    assert_eq!(
        initials(&pool, &keyed).await,
        set(&[
            "",
            "s",
            "se",
            "set",
            "p",
            "pa",
            "pay",
            "e",
            "ex",
            "ext",
            "c",
            "cu",
            "cus",
            "r",
            "re",
            "ret",
            "o",
            "ok",
            "or",
            "ord",
            "ord_2024_0001",
            "a",
            "ac",
            "acm",
            "acme corp",
            "0",
        ])
    );

    let plain = item(
        &pool,
        &s,
        "scenario",
        "S-1",
        "Payout · new scheduler, owner: annabel",
        "",
        at(3),
    )
    .await;
    // One piece is no pair, so none of the part is keys: its words are words.
    let plain = initials(&pool, &plain).await;
    assert!(plain.contains("sch"), "{plain:?}");
    assert!(!plain.contains("annabel"), "{plain:?}");
    assert_eq!(out_of_step(&pool, &s).await, 0);

    // Not by a piece inside a value: under *Titles*, which a word's first
    // characters are answered by names alone in.
    let searcher = Searcher::new(pool.clone());
    for (raw, kind) in [
        ("c89", "trace"),
        ("253", "trace"),
        ("57", "trace"),
        ("b6a", "trace"),
        ("202", "process"),
        ("000", "process"),
        ("cor", "process"),
    ] {
        let answer = searcher.search(query(&s, raw, true)).await.unwrap();
        assert!(hits(&answer, kind).is_empty(), "{raw:?}");
    }
    for (raw, kind, found) in [("4eb", "trace", &trace), ("acm", "process", &keyed)] {
        let answer = searcher.search(query(&s, raw, true)).await.unwrap();
        assert_eq!(hits(&answer, kind), std::slice::from_ref(found), "{raw:?}");
    }
}

/// **The rows written before are rewritten**, behind the app's bring-up
/// (`knobas_core::item_initial::fill`), and the table stays whole while
/// they are: the launcher reads the stored rows throughout. An item whose
/// rows were written with its values cut into pieces gets one row for each
/// value and its first characters, and every other item is left as it is.
#[tokio::test]
async fn the_rows_written_before_are_rewritten() {
    let pool = knobas_db::test_util::scratch_database("business_key_rewrite")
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

    // As a mirror written before the change holds them: every value cut
    // into its lexemes, each under its first characters, and no row whole.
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
    sqlx::query("delete from sync.item_initial_keys_whole")
        .execute(&pool)
        .await
        .unwrap();
    assert!(initials(&pool, &traced[0]).await.contains("c89"));
    assert!(out_of_step(&pool, &s).await > 0);

    // Until the rewrite has passed, the table is whole and the rows not yet
    // rewritten answer as they did: the pasted id finds its item first, and
    // a piece inside it still finds it by its name.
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
