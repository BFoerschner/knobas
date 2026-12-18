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

/// **A business key's value is one word of the text and of the picker too**
/// (#3063, Björn's ruling of 2026-12-18): found by every start of it, at
/// every length, and by no piece inside it, under *Titles* and
/// *Everything*, with the picker's names read beside the statements and
/// without. The body says the trace id too, as an Orchestra process's does:
/// it is the same value there.
#[tokio::test]
async fn a_business_key_is_one_word_of_the_text_and_the_picker() {
    let pool = pool().await;
    let s = source("one-word");
    let title = format!(
        "itokeb frame · trace_id: {TRACE}, extOrderId: ORD-2024-0001, alt: ORD_2024_0001, \
         cust: K-10482"
    );
    let process = item(
        &pool,
        &s,
        "process",
        "P-1",
        &title,
        &format!("trace_id: {TRACE}\nITOKEB_FRAME\ncompleted ORD_2024_0001"),
        at(5),
    )
    .await;
    let picker = knobas_search::picker::Picker::default();
    picker.reload(&pool).await.unwrap();
    let searchers = [
        ("no picker", Searcher::new(pool.clone())),
        (
            "picker",
            Searcher::new(pool.clone()).with_picker(picker.clone()),
        ),
    ];

    let mut starts: Vec<String> = (1..=TRACE.len()).map(|n| TRACE[..n].to_owned()).collect();
    starts.extend(
        [
            "ORD-",
            "ORD-2",
            "ORD-2024",
            "ORD-2024-",
            "ORD-2024-0",
            "ORD_",
            "ORD_2",
            "ORD_2024_0",
            "ord_2024_0001",
            "K-1",
            "K-10",
            "k-1048",
            "K-10482",
        ]
        .map(str::to_owned),
    );
    starts.push(TRACE.to_uppercase());
    for (name, searcher) in &searchers {
        for raw in &starts {
            for titles in [false, true] {
                let answer = searcher.search(query(&s, raw, titles)).await.unwrap();
                assert_eq!(
                    hits(&answer, "process"),
                    std::slice::from_ref(&process),
                    "{raw:?} is a start, titles: {titles}, {name}"
                );
            }
        }
        for raw in [
            "c890",
            "c89",
            "253e",
            "5727",
            "8b6a",
            "b6a",
            "c890815b70e6",
            "b6a-c890815b70e6",
            "253e-5727",
            "2024",
            "202",
            "0001",
            "2024_0001",
            "10482",
            "1048",
        ] {
            for titles in [false, true] {
                let answer = searcher.search(query(&s, raw, titles)).await.unwrap();
                assert!(
                    hits(&answer, "process").is_empty(),
                    "{raw:?} is a piece, titles: {titles}, {name}"
                );
            }
        }
        // The title's other words find it as before.
        for raw in [
            "itokeb",
            "frame",
            "trace",
            "itokeb 4eb1a580-25",
            "completed",
        ] {
            let answer = searcher.search(query(&s, raw, false)).await.unwrap();
            assert_eq!(
                hits(&answer, "process"),
                std::slice::from_ref(&process),
                "{raw:?}, {name}"
            );
        }
        for raw in ["itokeb c890", "frame 2024"] {
            let answer = searcher.search(query(&s, raw, false)).await.unwrap();
            assert!(hits(&answer, "process").is_empty(), "{raw:?}, {name}");
        }
    }
}

/// **A value may hold a comma** (the spec's early review, in #3063's
/// bundle): a comma ends a value only where what follows it starts a pair,
/// so `customer: Smith, John` is one value, whatever its shape. Found
/// pasted and by its start, its words typed apart or together, and not by a
/// piece inside it, in the first-letter index, the text and the picker.
#[tokio::test]
async fn a_value_may_hold_a_comma() {
    let pool = pool().await;
    let s = source("comma");
    let process = item(
        &pool,
        &s,
        "process",
        "P-1",
        "settle payout · customer: Smith, John, ref: K-1",
        "",
        at(5),
    )
    .await;
    let rows = initials(&pool, &process).await;
    assert!(rows.contains("smith, john"), "{rows:?}");
    assert!(!rows.contains("joh"), "{rows:?}");
    let picker = knobas_search::picker::Picker::default();
    picker.reload(&pool).await.unwrap();
    let searchers = [
        ("no picker", Searcher::new(pool.clone())),
        ("picker", Searcher::new(pool.clone()).with_picker(picker)),
    ];
    for (name, searcher) in &searchers {
        for raw in ["Smith, John", "smith, jo", "smith,", "Smi", "smith", "k-1"] {
            for titles in [false, true] {
                let answer = searcher.search(query(&s, raw, titles)).await.unwrap();
                assert_eq!(
                    hits(&answer, "process"),
                    std::slice::from_ref(&process),
                    "{raw:?}, titles: {titles}, {name}"
                );
            }
        }
        for raw in ["john", "jo"] {
            for titles in [false, true] {
                let answer = searcher.search(query(&s, raw, titles)).await.unwrap();
                assert!(
                    hits(&answer, "process").is_empty(),
                    "{raw:?}, titles: {titles}, {name}"
                );
            }
        }
    }
}

/// **Every write keeps the vector, and its search copy**, now that `fts`
/// is a plain column written by `0117`'s triggers and no longer generated:
/// an insert, an update of each column the vector is worked out from, the
/// sync's upsert, and a stamp that changes none of them. After each, every
/// row of the source holds `sync.item_vector` of its row, and its copy in
/// `sync.item_search` holds the same.
#[tokio::test]
async fn every_write_keeps_the_vector_and_its_copy() {
    let pool = pool().await;
    let s = source("writes");
    let stale = |step: &'static str| {
        let pool = pool.clone();
        let s = s.clone();
        async move {
            let stale: Vec<String> = sqlx::query_scalar(
                "select i.entity_id from sync.item i
                   left join sync.item_search c using (entity_id)
                  where i.source_id = $1
                    and (i.fts is distinct from
                           sync.item_vector(i.title, i.kind, i.entity_id, i.key_cell, i.body_text)
                         or c.fts is distinct from i.fts
                         or c.fts_a is distinct from ts_filter(i.fts, '{a}'))",
            )
            .bind(&s)
            .fetch_all(&pool)
            .await
            .unwrap();
            assert!(stale.is_empty(), "{step}: {stale:?}");
        }
    };
    let id = item(
        &pool,
        &s,
        "process",
        "P-1",
        &format!("itokeb frame · trace_id: {TRACE}"),
        "nothing said",
        at(5),
    )
    .await;
    stale("insert").await;
    let has = |word: &'static str| {
        let pool = pool.clone();
        let id = id.clone();
        async move {
            sqlx::query_scalar::<_, bool>(
                "select fts @@ sync.typed_query($2, true) from sync.item where entity_id = $1",
            )
            .bind(&id)
            .bind(word)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    for (step, statement) in [
        (
            "title",
            "update sync.item set title = 'itokeb frame · trace_id: ' || $2 where entity_id = $1",
        ),
        (
            "body",
            "update sync.item set body_text = 'said ' || $2 where entity_id = $1",
        ),
        (
            "kind",
            "update sync.item set kind = 'ticket' where entity_id = $1 and $2 <> ''",
        ),
        (
            "key cell",
            "update sync.item set key_cell = 'payouts' where entity_id = $1 and $2 <> ''",
        ),
        (
            "stamp",
            "update sync.item set synced_at = now() where entity_id = $1 and $2 <> ''",
        ),
    ] {
        sqlx::query(sqlx::AssertSqlSafe(statement))
            .bind(&id)
            .bind(OTHER)
            .execute(&pool)
            .await
            .unwrap();
        stale(step).await;
    }
    assert!(has(OTHER).await, "the new value is one word");
    assert!(!has(TRACE).await, "the old value is gone");
    assert!(!has("d901").await, "no piece of the new one");
    assert!(has("payouts").await, "the key cell");
    assert!(has("P-1").await, "a ticket's key");

    // The sync's upsert: its proposed row loses to the stored one.
    sqlx::query(
        "insert into sync.item (entity_id, source_id, kind, title, body_text, payload)
         values ($1, $2, 'ticket', 'settle payout · ref: K-10482', 'K-10482 is late', '{}'::jsonb)
         on conflict (entity_id) do update
            set title = excluded.title, body_text = excluded.body_text",
    )
    .bind(&id)
    .bind(&s)
    .execute(&pool)
    .await
    .unwrap();
    stale("upsert").await;
    assert!(has("k-104").await && !has("10482").await);
    assert!(!has(OTHER).await);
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
                                from unnest(tsvector_to_array(to_tsvector('english', i.title))) x,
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

/// The vector `0072`'s generated column wrote, as a mirror written before
/// `0117` holds it.
macro_rules! before_0117 {
    () => {
        "setweight(to_tsvector('english', coalesce(title, '')), 'A') ||
    setweight(case when strpos(coalesce(title, ''), '/') > 0
                   then to_tsvector('english', translate(title, '/', ' '))
                   else ''::tsvector end, 'A') ||
    setweight(case when kind = 'ticket'
                   then to_tsvector('english', substr(entity_id, strpos(entity_id, ':') + 1))
                   else ''::tsvector end, 'A') ||
    setweight(case when kind = 'pr'
                   then to_tsvector('english', coalesce(substring(entity_id from '#([0-9]+)$'), ''))
                   else ''::tsvector end, 'A') ||
    setweight(to_tsvector('english', coalesce(key_cell, '')), 'A') ||
    setweight(to_tsvector('english', coalesce(body_text, '')), 'B')"
    };
}

/// **The vectors written before are rewritten** (#3063, migration `0117`),
/// behind the app's bring-up (`knobas_core::item_search::fill`), the search
/// copy with them. Until then a piece of a value finds its item by the
/// words, as it did; after, none does, and its starts still do. An item
/// without keys is written as `0072` wrote it, and is left as it is.
#[tokio::test]
async fn the_vectors_written_before_are_rewritten() {
    let pool = knobas_db::test_util::scratch_database("business_key_vectors")
        .await
        .pool(4)
        .await
        .expect("a pool on the scratch database");
    let s = source("vectors");
    let mut traced = Vec::new();
    for n in 0..400 {
        let uuid = format!("{n:08x}-253e-5727-8b6a-c890815b70e6");
        let title = format!("Trace · itokeb frame · trace_id: {uuid}");
        let body = format!("Tread\ntrace_id: {uuid}\nend");
        traced.push(item(&pool, &s, "trace", &format!("T-{n}"), &title, &body, at(n)).await);
    }
    let plain = item(
        &pool,
        &s,
        "ticket",
        "OPS-1",
        "Payout scheduler / retries",
        "c890 in a body",
        at(1),
    )
    .await;
    let vector = |id: String| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, String>(
                "select i.fts::text || ' / ' || s.fts::text || ' / ' || s.fts_a::text
                   from sync.item i join sync.item_search s using (entity_id)
                  where i.entity_id = $1",
            )
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    let rewritten = vector(traced[0].clone()).await;
    let untouched = vector(plain.clone()).await;
    let same: bool = sqlx::query_scalar(concat!(
        "select fts = (",
        before_0117!(),
        ") from sync.item where entity_id = $1"
    ))
    .bind(&plain)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(same, "a title without keys is written as 0072 wrote it");

    sqlx::query(concat!(
        "update sync.item set fts = ",
        before_0117!(),
        " where entity_id like $1 || ':T-%'"
    ))
    .bind(&s)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("delete from sync.item_vector_keys_whole")
        .execute(&pool)
        .await
        .unwrap();
    assert_ne!(vector(traced[0].clone()).await, rewritten);

    let searcher = Searcher::new(pool.clone());
    let piece = "c890";
    let start = "00000000-25";
    for titles in [false, true] {
        let answer = searcher.search(query(&s, piece, titles)).await.unwrap();
        assert!(
            !hits(&answer, "trace").is_empty(),
            "before, titles: {titles}"
        );
    }

    let batches = knobas_core::item_search::fill(&pool).await.unwrap();
    assert!(batches > 0, "every item looked at");
    assert_eq!(vector(traced[0].clone()).await, rewritten);
    assert!(!vector(traced[399].clone()).await.contains("'c890815b70e6'"));
    assert_eq!(vector(plain.clone()).await, untouched);
    for titles in [false, true] {
        let answer = searcher.search(query(&s, piece, titles)).await.unwrap();
        assert!(hits(&answer, "trace").is_empty(), "after, titles: {titles}");
        let answer = searcher.search(query(&s, start, titles)).await.unwrap();
        assert_eq!(
            hits(&answer, "trace"),
            std::slice::from_ref(&traced[0]),
            "after, titles: {titles}"
        );
    }
    assert_eq!(
        knobas_core::item_search::fill(&pool).await.unwrap(),
        0,
        "nothing left to rewrite"
    );
}

/// Whether the word list (`sync.word`) holds `word`.
async fn listed(pool: &sqlx::PgPool, word: &str) -> bool {
    sqlx::query_scalar("select exists (select from sync.word where word = $1)")
        .bind(word)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// A process titled by keys of `tag`'s own words, whose body says one of
/// its values: `(id, the piece inside a value, the value that is a word,
/// a word of the body)`.
async fn keyed(pool: &sqlx::PgPool, s: &str) -> (String, String, String, String) {
    let tag = &s[s.len() - 10..];
    let (piece, value, said) = (
        format!("qz{tag}"),
        format!("qzenv{tag}"),
        format!("qzbody{tag}"),
    );
    let id = item(
        pool,
        s,
        "process",
        "P-1",
        &format!("itokeb frame · trace_id: {TRACE}, extOrderId: ORD_{piece}_0001, env: {value}"),
        &format!("{said} completed ORD_{piece}_0001 for {TRACE}"),
        at(5),
    )
    .await;
    (id, piece, value, said)
}

/// **A business key's value is no piece of the word list** (spec #3047's
/// final review, story 31): typo correction never offers a word nothing
/// searchable finds, and since `0117` no vector holds a piece of a value.
/// A value goes in whole where it is a word, and else not at all, from the
/// title and from a body that says it; the title's other words and the
/// body's go in as before.
#[tokio::test]
async fn a_business_key_s_pieces_are_no_words_of_the_list() {
    let pool = pool().await;
    let s = source("word-list");
    let (_, piece, value, said) = keyed(&pool, &s).await;
    for word in ["itokeb", "frame", "completed", &value, &said] {
        assert!(listed(&pool, word).await, "{word} is a word");
    }
    // The trace id's last piece is a word to `0100`, but the file's other
    // tests write it too: only this test's own piece is asked.
    assert!(
        !listed(&pool, &piece).await,
        "{piece} is a piece of a value"
    );
}

/// **The word list written before is read again**, behind the app's
/// bring-up (`knobas_core::word_list::fill`): a list that holds the pieces
/// of values, as every list written before holds them, is emptied once and
/// filled from every item again, then marked whole; later fills read
/// nothing. A picker that held the list before reads it whole again at its
/// next reload, so typo correction no longer offers a piece.
#[tokio::test]
async fn the_word_list_written_before_is_read_again() {
    let pool = knobas_db::test_util::scratch_database("business_key_word_list")
        .await
        .pool(4)
        .await
        .expect("a pool on the scratch database");
    let s = source("word-list-again");
    let (_, piece, value, said) = keyed(&pool, &s).await;

    // As a list written before holds it: the value's pieces in it.
    for word in [piece.as_str(), "c890815b70e6"] {
        sqlx::query("insert into sync.word (word) values ($1) on conflict do nothing")
            .bind(word)
            .execute(&pool)
            .await
            .unwrap();
    }
    sqlx::query("delete from sync.word_keys_whole")
        .execute(&pool)
        .await
        .unwrap();
    assert!(knobas_core::word_list::whole(&pool).await.unwrap());
    let picker = knobas_search::picker::Picker::default();
    picker.reload(&pool).await.unwrap();
    let typo = format!("{piece}x");
    assert_eq!(
        picker.reading(&typo, false).corrected.as_deref(),
        Some(piece.as_str()),
        "before, a typo is read as the piece"
    );

    let batches = knobas_core::word_list::fill(&pool).await.unwrap();
    assert!(batches > 0, "every item read again");
    assert!(knobas_core::word_list::whole(&pool).await.unwrap());
    for word in [piece.as_str(), "c890815b70e6"] {
        assert!(!listed(&pool, word).await, "{word} is gone");
    }
    for word in ["itokeb", "completed", &value, &said] {
        assert!(listed(&pool, word).await, "{word} is read again");
    }
    picker.reload(&pool).await.unwrap();
    assert!(picker.holds_words(), "the list read again is held");
    assert_ne!(
        picker.reading(&typo, false).corrected.as_deref(),
        Some(piece.as_str()),
        "after, no typo is read as the piece"
    );
    assert_eq!(
        knobas_core::word_list::fill(&pool).await.unwrap(),
        0,
        "nothing left to read"
    );
}

/// **A run under way as the word list is emptied loses no word**: a run
/// writes in one transaction, and a word the list already held it did not
/// write again. Emptied under it, the list would lack that word, and the
/// fill, which does not see the run's new item before it commits, would
/// mark the list whole without it. So the emptying waits for the run.
#[tokio::test]
async fn a_run_under_way_as_the_list_is_emptied_loses_no_word() {
    let pool = knobas_db::test_util::scratch_database("business_key_word_list_run")
        .await
        .pool(4)
        .await
        .expect("a pool on the scratch database");
    let s = source("word-list-run");
    keyed(&pool, &s).await;
    // A word only the run's item says, in the list from before.
    let word = "qzunderway";
    sqlx::query("insert into sync.word (word) values ($1)")
        .bind(word)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("delete from sync.word_keys_whole")
        .execute(&pool)
        .await
        .unwrap();

    // The run: its item written, not yet committed.
    let mut run = pool.begin().await.unwrap();
    let id = format!("{s}:P-2");
    sqlx::query("insert into knobas.entity (id, kind) values ($1, 'process')")
        .bind(&id)
        .execute(&mut *run)
        .await
        .unwrap();
    sqlx::query(
        "insert into sync.item (entity_id, source_id, kind, title, body_text, payload)
         values ($1, $2, 'process', $3, '', '{}'::jsonb)",
    )
    .bind(&id)
    .bind(&s)
    .bind(word)
    .execute(&mut *run)
    .await
    .unwrap();

    let fill = tokio::spawn({
        let pool = pool.clone();
        async move { knobas_core::word_list::fill(&pool).await }
    });
    // Until the fill waits for the run, or has ended without waiting.
    loop {
        let waits: bool = sqlx::query_scalar(
            "select exists (select from pg_locks
              where not granted and relation = 'sync.word'::regclass
                and database = (select oid from pg_database where datname = current_database()))",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        if waits || fill.is_finished() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    run.commit().await.unwrap();
    fill.await.unwrap().unwrap();
    assert!(knobas_core::word_list::whole(&pool).await.unwrap());
    assert!(listed(&pool, word).await, "the run's word is listed");
}
