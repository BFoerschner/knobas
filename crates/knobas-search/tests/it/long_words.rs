//! Four typed characters and more, and a finished word (the long-words pass,
//! 2026-11-16; `docs/decisions/2026-11-16-a-word-many-rows-hold.md`).
//!
//! The launcher counts a query's matches, no further than one past a bound
//! (2,000 in the app, `sql::RANKED_WHOLE`):
//!
//! * **few rows hold it**: every match is ranked, the answer it always had,
//!   under one plan a connection (`sql::kept_search_sql`);
//! * **many do**: the rows it names, and under *Everything*, where they
//!   leave a kind room, that kind's newest rows whose text holds it
//!   (`sql::broad_sql`), read off the names' index and the empty start's
//!   (`sync.item_initial`, migration `0095`).
//!
//! Held here: the bounded answer as decided, on rows written for it; that
//! answer to the unbounded reads it stands for, over the scale seed's words
//! at every bound; that the walk's budget changes no answer; the page dealt a
//! row a kind at a time at every length; the plan; and the fallback while the
//! stored rows are not whole. `one_letter.rs` and `short_words.rs` hold a
//! word's first characters, and that what few rows hold is answered as it
//! was.
//!
//! This module has a database of its own (`knobas_db::test_util` keys it by
//! file), shared by its tests, so each test reads the rows of a source it
//! made. The tests that unmark the stored rows take a scratch database.

use std::collections::BTreeMap;

use knobas_search::{AnswerOrder, SearchFilters, SearchQuery, SearchResponse, Searcher};

use super::item_search::{seed_scale_words, source};
use super::one_letter::{Answer, at, item, pool, query, read, said};

/// `raw` asked of `source`'s rows by a searcher that ranks whole while no
/// more than `ranked_whole` rows hold the query, and looks for a broader
/// one's text in `walk` of a kind's newest rows.
async fn bounded(
    pool: &sqlx::PgPool,
    source: &str,
    raw: &str,
    titles: bool,
    (ranked_whole, walk): (u32, u32),
    limit: u32,
) -> SearchResponse {
    Searcher::new(pool.clone())
        .bounded_at(ranked_whole, walk)
        .search(SearchQuery {
            limit,
            ..query(source, raw, titles)
        })
        .await
        .unwrap()
}

/// `raw` ranked whole, as every query was before this pass, the page as
/// large as every kind's ten rows.
async fn ranked(pool: &sqlx::PgPool, source: &str, raw: &str, titles: bool) -> SearchResponse {
    Searcher::new(pool.clone())
        .search_by_words(SearchQuery {
            limit: 200,
            ..query(source, raw, titles)
        })
        .await
        .unwrap()
}

/// Each kind's hits as `(id, rank)`, in order.
fn kinds(response: &SearchResponse) -> BTreeMap<String, Vec<(String, f32)>> {
    read(response)
        .into_iter()
        .map(|(kind, _, hits)| (kind, hits))
        .collect()
}

/// **The answer as decided.** A word more rows hold than the bound is
/// answered by the rows it names, ranked as *Titles* ranks them, and after
/// them, where they leave a kind room, the newest rows whose text holds it,
/// not ranked: a body that says the word twenty times stands after a name
/// that says it once, and between two bodies the newer is first. A kind's
/// total is the rows the answer holds of it. Under *Titles* the names were
/// the question. The same word under a bound it is within is ranked whole,
/// as before: the loud body first.
#[tokio::test]
async fn a_word_many_rows_hold_is_answered_by_its_names_then_the_newest_text() {
    let pool = pool().await;
    let s = source("long");
    let scheduler = item(
        &pool,
        &s,
        "ticket",
        "OPS-1",
        "Payout scheduler times out",
        "",
        at(5),
    )
    .await;
    // The oldest name, and the one its body backs: ranked first among names.
    let rounding = item(
        &pool,
        &s,
        "ticket",
        "OPS-2",
        "Fix the payout rounding",
        "payout payout payout",
        at(1),
    )
    .await;
    // Bodies alone.
    let loud = item(
        &pool,
        &s,
        "ticket",
        "OPS-3",
        "Ledger drift",
        "payout payout payout payout payout payout payout payout payout payout payout payout \
         payout payout payout payout payout payout payout payout",
        at(60),
    )
    .await;
    let quiet = item(
        &pool,
        &s,
        "ticket",
        "OPS-4",
        "Queue backlog",
        "one payout",
        at(70),
    )
    .await;
    let old = item(&pool, &s, "ticket", "OPS-5", "Cache key", "a payout", at(2)).await;
    item(&pool, &s, "ticket", "OPS-6", "Nothing here", "", at(80)).await;
    let repo = item(
        &pool,
        &s,
        "repo",
        "tidewater/payout-service",
        "tidewater/payout-service",
        "",
        at(3),
    )
    .await;
    let page = item(
        &pool,
        &s,
        "page",
        "page-1",
        "Runbook",
        "the payout runs nightly",
        at(4),
    )
    .await;

    // Seven rows hold it and three name it: past a bound of three.
    for raw in ["payout", "payo", "payout ", "PAYOUT"] {
        let names = kinds(&ranked(&pool, &s, raw, true).await);
        assert_eq!(
            names["ticket"]
                .iter()
                .map(|(id, _)| id.as_str())
                .collect::<Vec<_>>(),
            [rounding.as_str(), scheduler.as_str()],
            "{raw:?}: *Titles* ranks the name its body backs first"
        );
        let answer = bounded(&pool, &s, raw, false, (3, 500), 40).await;
        let drawn = read(&answer);
        let mut tickets = names["ticket"].clone();
        tickets.extend([
            (quiet.clone(), 0.0),
            (loud.clone(), 0.0),
            (old.clone(), 0.0),
        ]);
        let expected: Answer = vec![
            ("ticket".to_owned(), 5, tickets),
            ("repo".to_owned(), 1, names["repo"].clone()),
            ("page".to_owned(), 1, vec![(page.clone(), 0.0)]),
        ];
        assert_eq!(drawn, expected, "{raw:?}");
        assert_eq!(names["repo"][0].0, repo);
        assert_eq!(answer.total, 7, "{raw:?}: the rows the answer holds");

        // Under *Titles* three rows hold it: within the bound, ranked whole.
        let titled = bounded(&pool, &s, raw, true, (3, 500), 200).await;
        assert_eq!(
            said(&titled),
            said(&ranked(&pool, &s, raw, true).await),
            "{raw:?}"
        );

        // Within the bound the word is ranked whole, as it was: the loud
        // body first.
        let whole = bounded(&pool, &s, raw, false, (7, 500), 200).await;
        assert_eq!(
            said(&whole),
            said(&ranked(&pool, &s, raw, false).await),
            "{raw:?}"
        );
        assert_eq!(kinds(&whole)["ticket"][0].0, loud, "{raw:?}");
        // One row fewer in the bound and it is past it.
        let past = bounded(&pool, &s, raw, false, (6, 500), 200).await;
        assert_eq!(read(&past), read(&answer), "{raw:?}");
    }
}

/// **An answer says how its rows were chosen** (#3119), since the page can't: at
/// the bound every match is ranked, one row past it the newest lead, under
/// *Everything* and under *Titles*, and where names alone fill the answer. Letters
/// say that names answered them, unless their text was past the bound. What is
/// ranked whole whatever it holds says so, and so does an answer of nothing. An
/// author's search takes the bounded read (#3110) and says so as any other does.
#[tokio::test]
async fn an_answer_says_how_its_rows_were_chosen() {
    let pool = pool().await;
    let s = source("order");
    // Three rows name `payout`, four more say it in their text. One name and one
    // more text begin with `qu`, and no name but a text with `zy`.
    for (key, title, body, minutes) in [
        ("OPS-1", "Payout scheduler", "", 1),
        ("OPS-2", "Payout rounding", "", 2),
        ("OPS-3", "The payout runbook", "", 3),
        ("OPS-4", "Ledger drift", "a payout", 4),
        ("OPS-5", "Quiet hours", "a payout", 5),
        ("OPS-6", "Cache key", "a payout, quietly", 6),
        ("OPS-7", "Backlog", "a payout and a zygote", 7),
    ] {
        item(&pool, &s, "ticket", key, title, body, at(minutes)).await;
    }
    sqlx::query("update sync.item set author = 'mara' where source_id = $1")
        .bind(&s)
        .execute(&pool)
        .await
        .unwrap();
    use AnswerOrder::{Names, Newest, Whole};
    for (raw, titles, bound, order) in [
        ("payout", false, 7, Whole),
        ("payout", false, 6, Newest),
        // The names are past the bound too.
        ("payout", false, 2, Newest),
        ("payout", true, 3, Whole),
        ("payout", true, 2, Newest),
        // Letters a name begins with, the text of two letters within the bound and past it.
        ("q", false, 1, Names),
        ("qu", true, 1, Names),
        ("qu", false, 2, Names),
        ("qu", false, 1, Newest),
        // Letters no name begins with are the text's.
        ("zy", false, 1, Whole),
        ("payout zy", false, 1, Whole),
        // Ranked whole however many rows match.
        ("name:*a* payout", false, 1, Whole),
        ("-status:done payout", false, 1, Whole),
        ("#t", false, 1, Whole),
        // An author's rows, at the bound and past it.
        ("by:mara payout", false, 7, Whole),
        ("by:mara payout", false, 6, Newest),
        ("by:mara payout", true, 2, Newest),
        // A word's first characters with an author, and a filter the copy lacks.
        ("by:mara pa", false, 1, Whole),
        ("by:mara -status:done payout", false, 1, Whole),
    ] {
        let answer = bounded(&pool, &s, raw, titles, (bound, 500), 40).await;
        assert!(answer.total > 0, "{raw:?}, titles: {titles}, at {bound}");
        assert_eq!(
            answer.order, order,
            "{raw:?}, titles: {titles}, at {bound}, {} rows",
            answer.total
        );
    }

    // Nothing found, by words, by letters and by a name nobody has.
    for (raw, titles) in [
        ("nobodywrotethis", false),
        ("xq", true),
        ("by:nobody-at-all payout", false),
    ] {
        let answer = bounded(&pool, &s, raw, titles, (1, 500), 40).await;
        assert_eq!((answer.total, answer.order), (0, Whole), "{raw:?}");
    }

    // On the wire by its name, and an answer without one ranked every match.
    let answer = bounded(&pool, &s, "payout", false, (6, 500), 40).await;
    let mut sent = serde_json::to_value(&answer).unwrap();
    assert_eq!(
        sent.as_object_mut().unwrap().remove("order"),
        Some("newest".into())
    );
    let older: SearchResponse = serde_json::from_value(sent).unwrap();
    assert_eq!(older.order, Whole);
}

/// **Names that fill a kind are that kind's answer.** Ten tickets the word
/// names leave the tickets no room: no ticket only whose body holds it is
/// drawn, however new. A kind they leave room in takes the text's rows.
#[tokio::test]
async fn names_that_fill_a_kind_leave_the_text_out_of_it() {
    let pool = pool().await;
    let s = source("full");
    let mut named = Vec::new();
    for n in 0..10 {
        named.push(
            item(
                &pool,
                &s,
                "ticket",
                &format!("OPS-{n}"),
                &format!("Payout step {n}"),
                "",
                at(n),
            )
            .await,
        );
    }
    for n in 10..13 {
        item(
            &pool,
            &s,
            "ticket",
            &format!("OPS-{n}"),
            "Ledger drift",
            "payout payout payout payout",
            at(100 + n),
        )
        .await;
    }
    let newer = item(&pool, &s, "page", "page-1", "Runbook", "payout", at(9)).await;
    let older = item(&pool, &s, "page", "page-2", "Notes", "payout", at(8)).await;

    // Fifteen rows hold it, ten name it: the names are ranked (a bound of
    // twelve), each at the one mention its title makes, so the newest first.
    let answer = bounded(&pool, &s, "payout", false, (12, 500), 40).await;
    let by_kind = kinds(&answer);
    named.reverse();
    assert_eq!(
        by_kind["ticket"]
            .iter()
            .map(|(id, _)| id.clone())
            .collect::<Vec<_>>(),
        named
    );
    assert!(by_kind["ticket"].iter().all(|(_, rank)| *rank > 0.0));
    assert_eq!(by_kind["page"], [(newer, 0.0), (older, 0.0)]);
}

/// **A word that names more rows than the bound is answered by each kind's
/// newest names, however far each kind is walked** (#3049). The names are
/// read kind by kind, newest first, as far as a kind's ten: a kind they are
/// dense in is filled by its walk, one they are rare in is asked of the
/// names' index after its walk ran out, and a kind no larger than the bound
/// is walked to its end. The text then takes the room the names leave, as
/// before. The answer is the same rows in the same order at every budget,
/// under *Everything* and under *Titles*. Kinds of this test's own, so how
/// many rows a kind holds is this test's.
#[tokio::test]
async fn a_word_that_names_many_rows_is_answered_by_each_kinds_newest_names() {
    let pool = pool().await;
    let s = source("names");
    // Fourteen names: the newest ten fill the kind within a walk of twelve.
    let mut dense = Vec::new();
    for n in 0..14 {
        let title = format!("Payout step {n}");
        dense.push(item(&pool, &s, "dense", &format!("D-{n}"), &title, "", at(n)).await);
    }
    // Two old names below thirteen newer rows whose text alone holds it.
    let guide = item(&pool, &s, "sparse", "G-0", "Payout guide", "", at(0)).await;
    let handbook = item(&pool, &s, "sparse", "G-1", "Payout handbook", "", at(1)).await;
    let mut runbooks = Vec::new();
    for n in 2..15 {
        let title = format!("Runbook {n}");
        runbooks.push(
            item(
                &pool,
                &s,
                "sparse",
                &format!("R-{n}"),
                &title,
                "the payout runs",
                at(n),
            )
            .await,
        );
    }
    // Two rows, their text alone.
    let notes = item(&pool, &s, "small", "S-0", "Notes", "a payout", at(20)).await;
    let more = item(&pool, &s, "small", "S-1", "More notes", "payout", at(21)).await;
    // Three rows, the oldest named.
    let monitor = item(&pool, &s, "tiny", "T-0", "Payout monitor", "", at(0)).await;
    item(&pool, &s, "tiny", "T-1", "Disk monitor", "", at(5)).await;
    item(&pool, &s, "tiny", "T-2", "CPU monitor", "", at(6)).await;

    let named = |ids: &[String]| ids.iter().map(|id| (id.clone(), 1.0)).collect::<Vec<_>>();
    let texted = |ids: &[String]| ids.iter().map(|id| (id.clone(), 0.0)).collect::<Vec<_>>();
    let newest_dense: Vec<String> = dense.iter().rev().take(10).cloned().collect();
    let names_of_sparse = [handbook.clone(), guide.clone()];
    let mut sparse = named(&names_of_sparse);
    sparse.extend(texted(
        &runbooks.iter().rev().take(8).cloned().collect::<Vec<_>>(),
    ));
    let everything: BTreeMap<String, Vec<(String, f32)>> = BTreeMap::from([
        ("dense".to_owned(), named(&newest_dense)),
        ("sparse".to_owned(), sparse),
        ("small".to_owned(), texted(&[more.clone(), notes.clone()])),
        ("tiny".to_owned(), named(std::slice::from_ref(&monitor))),
    ]);
    let titles: BTreeMap<String, Vec<(String, f32)>> = BTreeMap::from([
        ("dense".to_owned(), named(&newest_dense)),
        ("sparse".to_owned(), named(&names_of_sparse)),
        ("tiny".to_owned(), named(std::slice::from_ref(&monitor))),
    ]);

    // Thirty-two rows hold the word and seventeen name it: past each bound
    // below, so every one is answered by the newest names.
    for bounds in [(3, 12), (3, 1), (3, 500), (16, 12)] {
        for (scope, expected) in [(false, &everything), (true, &titles)] {
            let answer = bounded(&pool, &s, "payout", scope, bounds, 200).await;
            assert_eq!(&kinds(&answer), expected, "{bounds:?}, titles: {scope}");
            for (kind, total, hits) in read(&answer) {
                assert_eq!(
                    total as usize,
                    hits.len(),
                    "{bounds:?} {kind}: the rows held"
                );
            }
        }
    }
}

/// **An author is a filter like a source** (#3110, amending ruling 11 of
/// 2026-11-16): `by:mara W` over a mirror of two people's rows answers what `W`
/// answers over a mirror of Mara's alone, whichever of the three reads the
/// bounds choose: ranked whole, its names ranked with the newest text, or its
/// names newest first. The same rows, ranks and totals, under *Everything* and
/// *Titles*.
#[tokio::test]
async fn an_author_is_counted_and_answered_as_a_source_is() {
    let pool = pool().await;
    let both = source("authored");
    let hers = source("hers");
    for n in 0..30_i64 {
        let kind = ["ticket", "page"][usize::try_from(n % 2).unwrap()];
        let (title, body) = match n % 5 {
            0 => (format!("Payout step {n}"), "payout payout".to_owned()),
            1 | 2 => (format!("Runbook {n}"), "the payout runs".to_owned()),
            3 => (format!("Ledger {n}"), "payout ".repeat(9)),
            _ => (format!("Queue {n}"), "nothing".to_owned()),
        };
        let key = format!("K-{n:02}");
        let mine = item(&pool, &both, kind, &key, &title, &body, at(n)).await;
        item(&pool, &hers, kind, &key, &title, &body, at(n)).await;
        // Jonas says it more often and more lately, so an author dropped from
        // any read shows.
        let his = item(
            &pool,
            &both,
            kind,
            &format!("J-{n:02}"),
            &format!("Payout {n}"),
            "payout payout payout",
            at(100 + n),
        )
        .await;
        for (id, author) in [(mine, "mara"), (his, "jonas")] {
            sqlx::query("update sync.item set author = $2 where entity_id = $1")
                .bind(id)
                .bind(author)
                .execute(&pool)
                .await
                .unwrap();
        }
    }
    let of_key = |response: &SearchResponse| -> Answer {
        read(response)
            .into_iter()
            .map(|(kind, total, hits)| {
                let hits = hits
                    .into_iter()
                    .map(|(id, rank)| (id.rsplit(':').next().unwrap().to_owned(), rank))
                    .collect();
                (kind, total, hits)
            })
            .collect()
    };
    // Twenty-four of hers hold the word and six name it.
    for (what, bounds) in [
        ("ranked whole", (24, 500)),
        ("names ranked, then the newest text", (10, 500)),
        ("names ranked, the walk cut short", (10, 3)),
        ("names newest first", (3, 500)),
        ("names newest first, the walk cut short", (3, 2)),
    ] {
        for titles in [false, true] {
            for word in ["payout", "payo", "payout "] {
                let by = format!("by:mara {word}");
                let with = bounded(&pool, &both, &by, titles, bounds, 200).await;
                let alone = bounded(&pool, &hers, word, titles, bounds, 200).await;
                assert!(with.total > 0, "{what}, titles: {titles}, {word:?}");
                assert_eq!(
                    of_key(&with),
                    of_key(&alone),
                    "{what}, titles: {titles}, {word:?}"
                );
            }
        }
    }
    // Few rows hold it: the read that ranks every match, whatever the bound.
    for titles in [false, true] {
        let few = bounded(&pool, &both, "by:mara payout", titles, (24, 500), 200).await;
        let every = ranked(&pool, &both, "by:mara payout", titles).await;
        assert_eq!(said(&few), said(&every), "titles: {titles}");
    }
    // A word's first characters with an author are ranked whole still.
    for word in ["p", "pa", "pay"] {
        let by = format!("by:mara {word}");
        let now = bounded(&pool, &both, &by, false, (3, 500), 200).await;
        assert_eq!(said(&now), said(&ranked(&pool, &both, &by, false).await));
    }
}

/// **An author who wrote little is answered from their own items, and a name
/// nobody has by nothing** (#3110): the same rows, ranks and totals as the copy
/// gives where the bound is below what they wrote. Beside a word, a word's first
/// letters, a kind, and no word at all, in the launcher and in the Docs search.
#[tokio::test]
async fn an_author_who_wrote_little_answers_the_same() {
    let pool = pool().await;
    let s = source("little");
    let name = format!("few-{s}");
    let mut hers = Vec::new();
    for n in 0..24_i64 {
        let kind = ["ticket", "page"][usize::try_from(n % 2).unwrap()];
        // Half of hers say `ledger`, the other half `payout`.
        let word = ["payout", "ledger"][usize::try_from(n / 4 % 2).unwrap()];
        let id = item(
            &pool,
            &s,
            kind,
            &format!("L-{n:02}"),
            &format!("{word} {n}"),
            "a plain row",
            at(n),
        )
        .await;
        if n % 4 < 2 {
            hers.push(id);
        }
    }
    sqlx::query("update sync.item set author = $2 where entity_id = any($1)")
        .bind(&hers)
        .bind(&name)
        .execute(&pool)
        .await
        .unwrap();
    let wrote = async |author: &str, bound: u32| {
        knobas_search::corpus::written(&pool, &[author.to_owned()], bound)
            .await
            .unwrap()
    };
    use knobas_search::corpus::Written;
    assert_eq!(wrote(&name, 12).await, Written::Few, "twelve, at the bound");
    assert_eq!(wrote(&name, 11).await, Written::Many);
    assert_eq!(wrote("nobody-at-all", 12).await, Written::Nothing);

    // Read through the mirror's own rows, as before the copy held an author.
    let reference = async |raw: &str| {
        let searcher = Searcher::new(pool.clone());
        let vocab = searcher.vocabulary().await.unwrap();
        let parsed = knobas_search::query::parse(raw, &vocab);
        let filters = knobas_search::query::EffectiveFilters {
            sources: vec![s.clone()],
            hidden_kinds: vec!["commit".to_owned()],
            ..knobas_search::query::merge(&parsed, &SearchFilters::default())
        };
        let built = knobas_search::sql::search_sql(
            &[&knobas_search::corpus::LIVE_ITEM],
            Some(parsed.query.text.as_str()),
            parsed.prefix_last_term,
            &filters,
            10,
            200,
        );
        super::one_letter::answer(
            knobas_search::sql::fetch_matched(&pool, built)
                .await
                .unwrap(),
        )
    };
    // Twelve items: at a bound of twelve they are read from hers, at eleven from
    // the copy, where the six that hold a word are ranked whole too.
    for raw in ["payout", "payo", "pa", "#t payout", "ledger plain"] {
        let by = format!("by:{name} {raw}");
        let expected = reference(&by).await;
        assert!(!expected.is_empty(), "{raw:?}");
        for bound in [12, 11] {
            let answer = bounded(&pool, &s, &by, false, (bound, 500), 200).await;
            assert_eq!(read(&answer), expected, "{raw:?} at {bound}");
        }
        let nobody = format!("by:nobody-at-all {raw}");
        let none = bounded(&pool, &s, &nobody, false, (12, 500), 200).await;
        assert_eq!((none.total, none.groups.len()), (0, 0), "{raw:?}");
        assert_eq!(none.interpreted.filters.authors, ["nobody-at-all"]);
    }
    // The Docs search: her six pages, off her items and off the copy, as through
    // the mirror's own rows.
    let docs = async |raw: &str, bound: u32| {
        let found = Searcher::new(pool.clone())
            .bounded_at(bound, 500)
            .page_search(raw, None, 50)
            .await
            .unwrap()
            .expect("a filter");
        let ids: Vec<String> = found
            .hits
            .into_iter()
            .map(|hit| hit.row.entity_id)
            .collect();
        (found.total, ids)
    };
    let by = format!("by:{name} plain");
    let expected: Vec<String> = reference(&format!("kind:page {by}"))
        .await
        .into_iter()
        .flat_map(|(_, _, hits)| hits.into_iter().map(|(id, _)| id))
        .collect();
    assert_eq!(expected.len(), 6);
    for bound in [12, 11] {
        assert_eq!(docs(&by, bound).await, (6, expected.clone()), "at {bound}");
    }
    assert_eq!(docs("by:nobody-at-all payout", 12).await, (0, Vec::new()));
}

/// **The page is dealt a row a kind at a time, at every length.** Five kinds
/// hold ten rows each of a word few rows hold: a page of forty takes eight of
/// each, a kind's rows the first of its ranking, where the forty best ranked
/// of all left a kind out. A page of seven takes each kind's first, then the
/// two best of the seconds.
#[tokio::test]
async fn the_page_is_dealt_a_row_a_kind_at_a_time() {
    let pool = pool().await;
    let s = source("dealt");
    for (kind, mentions) in [
        ("ticket", 9),
        ("page", 7),
        ("pr", 5),
        ("repo", 3),
        ("monitor", 1),
    ] {
        for n in 0..10 {
            // A kind's rows rank apart from every other kind's, and from
            // each other.
            let body = "settlement ".repeat(mentions * 10 + n);
            item(
                &pool,
                &s,
                kind,
                &format!("{kind}-{n}"),
                "Row",
                &body,
                at(i64::try_from(n).unwrap()),
            )
            .await;
        }
    }
    let every = kinds(&ranked(&pool, &s, "settlement", false).await);
    assert_eq!(every.len(), 5);
    assert!(every.values().all(|rows| rows.len() == 10));

    for searcher in [
        Searcher::new(pool.clone()),
        // And where the word is past the bound.
        Searcher::new(pool.clone()).bounded_at(3, 500),
    ] {
        let page = searcher
            .search(query(&s, "settlement", false))
            .await
            .unwrap();
        let dealt = kinds(&page);
        assert_eq!(dealt.len(), 5, "every kind is on the page");
        for (kind, rows) in &dealt {
            assert_eq!(rows.len(), 8, "{kind}");
        }
    }
    let page = kinds(
        &Searcher::new(pool.clone())
            .search(query(&s, "settlement", false))
            .await
            .unwrap(),
    );
    for (kind, rows) in &page {
        assert_eq!(
            rows[..],
            every[kind][..8],
            "{kind}: the first of its ranking"
        );
    }
    let seven = kinds(
        &Searcher::new(pool.clone())
            .search(SearchQuery {
                limit: 7,
                ..query(&s, "settlement", false)
            })
            .await
            .unwrap(),
    );
    let held: BTreeMap<&str, usize> = seven
        .iter()
        .map(|(kind, rows)| (kind.as_str(), rows.len()))
        .collect();
    assert_eq!(
        held,
        BTreeMap::from([
            ("ticket", 2),
            ("page", 2),
            ("pr", 1),
            ("repo", 1),
            ("monitor", 1)
        ]),
        "each kind's first, then the best ranked of the seconds"
    );
}

/// **Until every item has its stored rows, the launcher answers as it did
/// before them.** A mirror whose `sync.item_initial` is not marked whole
/// (one that held items before the migrations, until bring-up's fill has
/// passed) is asked a word's first characters and a word many rows hold by
/// the ranking of every match: the same answers a longer wait. The fill
/// (`knobas_core::item_initial::fill`) writes the rows of the items that have
/// none, marks the table, and finds nothing to do the next time. On a
/// database of its own: it unmarks the table for every reader.
#[tokio::test]
async fn until_the_stored_rows_are_whole_every_query_is_ranked_as_before() {
    let pool = knobas_db::test_util::scratch_database("long_words_whole")
        .await
        .pool(4)
        .await
        .expect("a pool on the scratch database");
    let s = seed_scale_words(&pool, 60).await;
    let searcher = Searcher::new(pool.clone()).bounded_at(5, 500);
    let asked = ["p", "pa", "pay", "payout", "retry queue", "sched"];
    let differs = async || -> usize {
        let mut differing = 0;
        for raw in asked {
            for titles in [false, true] {
                let now = searcher.search(query(&s, raw, titles)).await.unwrap();
                let before = searcher
                    .search_by_words(query(&s, raw, titles))
                    .await
                    .unwrap();
                differing += usize::from(said(&now) != said(&before));
            }
        }
        differing
    };
    assert!(
        knobas_search::corpus::stored(&pool).await.unwrap().whole(),
        "a new mirror is whole: its items' own writes stored their rows"
    );
    assert!(differs().await >= 6, "whole: names and bounded answers");

    // An install that held these items before the migrations: no row of
    // theirs stored, the table not marked.
    sqlx::query("delete from sync.item_initial_whole")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("delete from sync.item_initial where entity_id like $1 || ':%'")
        .bind(&s)
        .execute(&pool)
        .await
        .unwrap();
    let stored = knobas_search::corpus::stored(&pool).await.unwrap();
    assert!(!stored.names && !stored.whole());
    assert_eq!(differs().await, 0, "not whole: every answer the ranking's");

    let batches = knobas_core::item_initial::fill(&pool).await.unwrap();
    let items: i64 = sqlx::query_scalar("select count(*) from sync.item")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        i64::from(batches),
        (items + i64::from(knobas_core::item_initial::BATCH) - 1)
            / i64::from(knobas_core::item_initial::BATCH),
        "every item looked at, a batch at a time"
    );
    assert_eq!(super::one_letter::out_of_step(&pool, &s).await, 0);
    assert!(knobas_search::corpus::stored(&pool).await.unwrap().whole());
    assert!(differs().await >= 6, "whole again");
    assert_eq!(knobas_core::item_initial::fill(&pool).await.unwrap(), 0);

    // An item under the empty start: one row, whatever it is named.
    let (starts, items): (i64, i64) = sqlx::query_as(
        "select (select count(*) from sync.item_initial where initial = '' and leads),
                (select count(*) from sync.item)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(starts, items);
}
