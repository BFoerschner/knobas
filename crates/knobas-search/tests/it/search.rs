//! The launcher's answer, end to end, against a real PostgreSQL.
//!
//! `sql_shape.rs` runs the generated statement; this runs the whole pipeline --
//! vocabulary, grammar, statement, grouping -- through the public
//! [`Searcher`], which is what the IPC command calls.
//!
//! Every test in this file shares one database (`knobas_db::test_util`), so
//! each seeds a token unique to itself and searches for *that*. Nothing
//! truncates, and no test can be made to pass by a row another one left behind.
//!
//! The database does **not** outlive the run, and getting that wrong once cost
//! this stream a misdiagnosed test failure: `test_util::run_nonce` is
//! `{pid}-{nanos}`, so a scratch directory an earlier run left behind can never
//! match this process's stamp, and `take_over` stops its server and deletes it.
//! What a test can see is exactly what the other tests *in this run of this
//! file* have seeded -- and libtest does not order those, so no test may
//! assume which of them have already run.

use chrono::{DateTime, Duration, TimeZone, Utc};
use knobas_search::{
    KindCatalog, Prefix, SearchError, SearchFilters, SearchQuery, SearchResponse, Searcher,
};

/// Every hit's entity id, in the order the groups and hits came back.
fn ids(response: &SearchResponse) -> Vec<String> {
    response
        .groups
        .iter()
        .flat_map(|g| &g.hits)
        .map(|h| h.row.entity_id.clone())
        .collect()
}

/// A query object with the defaults the launcher sends.
fn q(raw: &str) -> SearchQuery {
    SearchQuery {
        titles: false,
        raw: raw.to_owned(),
        limit: 30,
        filters: SearchFilters::default(),
    }
}

fn token(tag: &str) -> String {
    format!("zt{tag}{}", uuid::Uuid::new_v4().simple())
}

async fn pool() -> sqlx::PgPool {
    let pool = knobas_db::test_util::test_pool().await;
    knobas_db::migrate::run(&pool).await.unwrap();
    pool
}

/// A searcher labelling groups from the **mock adapter's own** `KindInfo`.
///
/// Not a hand-written table: spec §3a says the launcher renders a kind from
/// what the adapter declared, so the test asserts against the declaration
/// rather than against a copy of it.
fn searcher(pool: &sqlx::PgPool) -> Searcher {
    Searcher::with_kinds(
        pool.clone(),
        KindCatalog::from_descriptors([knobas_source_mock::descriptor_template()]),
    )
}

/// Register the source instances the grammar resolves `in:ji` against.
///
/// Only ever `jira` and `gitea`, and only from this file: `Vocabulary::load`
/// reads every enabled source, so a second instance of the *jira* adapter kind
/// anywhere in this file would make `in:ji` plural and change what
/// `filters_narrow_and_are_echoed_back_as_the_launcher_will_chip_them`
/// asserts.
/// The groups of a statement asked for a headline, over every corpus: the
/// builder's `ts_headline`, which no command asks for since the launcher
/// draws excerpts (`EffectiveFilters::headline`). What it quotes and how it
/// marks a match is still the builder's to keep right.
async fn headlined(pool: &sqlx::PgPool, raw: &str) -> Vec<knobas_search::ResultGroup> {
    let built = knobas_search::sql::search_sql(
        knobas_search::corpus::ALL,
        Some(raw),
        false,
        &knobas_search::query::EffectiveFilters {
            headline: true,
            ..knobas_search::query::EffectiveFilters::default()
        },
        10,
        30,
    );
    let rows: Vec<knobas_search::RawHit> = knobas_search::sql::query_as_with(built)
        .fetch_all(pool)
        .await
        .unwrap();
    knobas_search::group::group(rows, &KindCatalog::default())
}

async fn seed_sources(pool: &sqlx::PgPool) {
    for (id, kind, name, username) in [
        ("jira", "jira", "Jira", Some("mara.lindqvist")),
        ("gitea", "gitea", "Gitea", None),
    ] {
        sqlx::query(
            "insert into knobas.source_config
               (id, kind, display_name, base_url, auth_kind, config)
             values ($1, $2, $3, 'http://x', 'Pat', coalesce($4::jsonb, '{}'::jsonb))
             on conflict (id) do update
                set kind = excluded.kind, display_name = excluded.display_name,
                    config = excluded.config, enabled = true",
        )
        .bind(id)
        .bind(kind)
        .bind(name)
        .bind(username.map(|name| format!(r#"{{"username":"{name}"}}"#)))
        .execute(pool)
        .await
        .unwrap();
    }
}

#[allow(clippy::too_many_arguments)]
async fn seed(
    pool: &sqlx::PgPool,
    id: &str,
    kind: &str,
    source_id: &str,
    title: &str,
    body: &str,
    author: Option<&str>,
    updated_at: DateTime<Utc>,
) {
    sqlx::query("insert into knobas.entity (id, kind, title) values ($1,$2,$3)")
        .bind(id)
        .bind(kind)
        .bind(title)
        .execute(pool)
        .await
        .unwrap();
    // `synced_at` is seeded distinctly in the past: a mirror is as old as its
    // last run, and §4 renders "synced 4 min ago" from this column rather than
    // from the source's own stamp.
    sqlx::query(
        "insert into sync.item
           (entity_id, source_id, kind, title, body_text, author, item_updated_at,
            synced_at, payload)
         values ($1,$2,$3,$4,$5,$6,$7, now() - interval '4 minutes', '{}'::jsonb)",
    )
    .bind(id)
    .bind(source_id)
    .bind(kind)
    .bind(title)
    .bind(body)
    .bind(author)
    .bind(updated_at)
    .execute(pool)
    .await
    .unwrap();
}

/// The instant these tests call now: fixed, so no test reads the clock.
fn at() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 11, 1, 12, 0, 0).unwrap()
}

/// The round-3 corpus in miniature: three tickets, two PRs, one build, one
/// page -- and the page deliberately does **not** carry the token, so a group
/// order taken from the DB's row order has something to get wrong.
async fn seeded_corpus(pool: &sqlx::PgPool, tag: &str) -> String {
    let t = token(tag);
    let day = |n: i64| at() - Duration::days(n);
    seed(
        pool,
        &format!("jira:{t}-PAY-231"),
        "ticket",
        "jira",
        &format!("Retry failed {t} payouts"),
        &format!("The {t} batch gives up after one retry instead of backing off."),
        Some("mara.lindqvist"),
        day(1),
    )
    .await;
    seed(
        pool,
        &format!("jira:{t}-PAY-244"),
        "ticket",
        "jira",
        "Reconcile the ledger",
        &format!("Blocked on the {t} work above."),
        Some("jonas.k"),
        day(2),
    )
    .await;
    seed(
        pool,
        &format!("jira:{t}-PAY-250"),
        "ticket",
        "jira",
        "Ledger window",
        &format!("Mentions {t} once, in passing."),
        None,
        day(3),
    )
    .await;
    seed(
        pool,
        &format!("gitea:{t}-11"),
        "pr",
        "gitea",
        &format!("{t} retry backoff"),
        "Implements the backoff.",
        Some("mara.lindqvist"),
        day(1),
    )
    .await;
    seed(
        pool,
        &format!("gitea:{t}-12"),
        "pr",
        "gitea",
        "Ledger cleanup",
        &format!("Depends on {t}."),
        None,
        day(4),
    )
    .await;
    // The build ranks its token in the *title*, and "build" sorts before both
    // "pr" and "ticket": the fixed group order has to beat both the ranking
    // and the row order to come out right.
    seed(
        pool,
        &format!("tc:{t}-99"),
        "build",
        "teamcity",
        &format!("{t} {t} deploy"),
        &format!("{t} {t} {t}"),
        None,
        day(1),
    )
    .await;
    seed(
        pool,
        &format!("cf:{t}-page"),
        "page",
        "confluence",
        "Runbook for the ledger window",
        "Nothing here matches.",
        None,
        day(5),
    )
    .await;
    t
}

#[tokio::test]
async fn finds_by_full_text_and_groups_by_kind_in_a_fixed_order() {
    let pool = pool().await;
    seed_sources(&pool).await;
    let t = seeded_corpus(&pool, "order").await;
    let s = searcher(&pool);

    let r = s.search(q(&t)).await.unwrap();
    let kinds: Vec<&str> = r.groups.iter().map(|g| g.kind.as_str()).collect();
    // §4's order, not the DB's (which is alphabetical: build, pr, ticket) and
    // not the ranking's (the build carries the token twice, in its title).
    assert_eq!(kinds, ["ticket", "pr", "build"]);
    assert_eq!(r.groups[0].plural, "Tickets");
    assert_eq!(r.groups[0].monogram, "TK");
    assert_eq!(r.total, 6);
    assert_eq!(r.total, r.groups.iter().map(|g| g.total).sum::<u32>());
    assert!(r.groups[0].hits[0].row.entity_id.ends_with("PAY-231"));
    assert!(r.groups[0].hits[0].rank > 0.0);
    // The page is in the corpus and does not match, so it is not a group.
    assert!(r.groups.iter().all(|g| g.kind != "page"));
}

/// The excerpt crosses the bridge as flagged segments, never as markup
/// (roadmap §4 gotcha 7).
///
/// Two separate facts, and only the first is a safety property:
///
/// * **Nothing the highlighter invented is in the text.** The sentinels are
///   two control characters that Rust consumes; a build that fell back to
///   `ts_headline`'s default `<b>…</b>` selectors would put literal tags into
///   a string the renderer prints as text.
/// * **Postgres elides source markup.** `ts_headline` rebuilds its fragment
///   from parsed tokens and the default parser classifies `<script>` as a tag
///   it does not emit, so `<script>alert(1)</script>` comes back as
///   ` alert(1) `. Recorded because it is a *fidelity* caveat -- an excerpt is
///   not byte-for-byte the source -- and explicitly **not** the reason the
///   bridge is safe. The safety is the flag-not-markup contract above plus a
///   renderer that prints `seg.text`; a source string with no tags in it at
///   all (`onclick=…`, a bare `<`) travels through untouched, which is exactly
///   why the frontend may never use `{@html}`.
#[tokio::test]
async fn the_snippet_is_segments_of_raw_text_with_the_match_flagged() {
    let pool = pool().await;
    let t = token("snip");
    seed(
        &pool,
        &format!("jira:{t}"),
        "ticket",
        "jira",
        &format!("Retry {t} now"),
        "A body that holds <script>alert(1)</script> and a <b>bold</b> claim.",
        None,
        at(),
    )
    .await;

    let groups = headlined(&pool, &t).await;
    let hit = &groups[0].hits[0];
    assert!(
        hit.snippet
            .iter()
            .any(|seg| seg.hit && seg.text.to_lowercase().contains(&t)),
        "{:?}",
        hit.snippet
    );
    assert!(
        hit.snippet
            .iter()
            .all(|seg| !seg.text.contains(['\u{1}', '\u{2}']))
    );
    assert!(
        hit.snippet.iter().all(|seg| !seg.text.is_empty()),
        "an empty segment is a row the UI draws nothing into: {:?}",
        hit.snippet
    );

    let joined: String = hit.snippet.iter().map(|s| s.text.as_str()).collect();
    // Nothing the highlighter invented: the marks are the `hit` flag, and the
    // only reason a tag could appear here is a build that stopped passing the
    // sentinel selectors.
    assert!(
        !joined.contains("<b>") && !joined.contains("</b>"),
        "{joined:?}"
    );
    // What is not markup is untouched, punctuation and all -- so the renderer
    // is the thing that has to treat it as text.
    assert!(joined.contains("alert(1)"), "{joined:?}");
    // Exactly one run is flagged, and it is the match.
    let flagged: Vec<&str> = hit
        .snippet
        .iter()
        .filter(|s| s.hit)
        .map(|s| s.text.as_str())
        .collect();
    assert_eq!(flagged, [t.as_str()], "{:?}", hit.snippet);
}

/// A page's `body_text` carries the Docs search's marks (#860): a heading's
/// mark, a comment's author line and a line per linked page. A headline
/// shows the words the page holds and none of the three: no mark, no
/// author line, no link line run together as `ENGRetry budget`.
#[tokio::test]
async fn a_pages_docs_marks_never_reach_a_headline() {
    use knobas_source::docs::indexed::{comment_line, link_line, section_line};
    let pool = pool().await;
    let t = token("marks");
    let body = [
        section_line("Backoff policy"),
        "Base 30 s.".to_owned(),
        comment_line(Some("Priya Nair")),
        format!("Should {t} cap?"),
        link_line("ENG", &format!("Retry {t} budget")),
    ]
    .join("\n");
    seed(
        &pool,
        &format!("cf:{t}-marked"),
        "page",
        "confluence",
        "SEPA payout retry design",
        &body,
        None,
        at(),
    )
    .await;

    let groups = headlined(&pool, &t).await;
    let hit = &groups[0].hits[0];
    let joined: String = hit.snippet.iter().map(|s| s.text.as_str()).collect();
    assert!(joined.contains(&format!("Should {t} cap")), "{joined:?}");
    assert!(
        !joined.contains(knobas_source::docs::indexed::is_mark),
        "{joined:?}"
    );
    assert!(!joined.contains("Priya"), "{joined:?}");
    assert!(!joined.contains("ENG"), "{joined:?}");
    assert!(!joined.contains("budget"), "{joined:?}");
}

#[tokio::test]
async fn a_deleted_item_disappears_from_the_index() {
    let pool = pool().await;
    seed_sources(&pool).await;
    let t = seeded_corpus(&pool, "del").await;
    let s = searcher(&pool);
    let id = format!("jira:{t}-PAY-231");

    let raw = t.clone();
    assert!(
        s.search(q(&raw))
            .await
            .unwrap()
            .groups
            .iter()
            .flat_map(|g| &g.hits)
            .any(|h| h.row.entity_id == id)
    );

    sqlx::query("update knobas.entity set deleted_at = now() where id = $1")
        .bind(&id)
        .execute(s.pool())
        .await
        .unwrap();

    let after = s.search(q(&raw)).await.unwrap();
    assert!(
        after
            .groups
            .iter()
            .flat_map(|g| &g.hits)
            .all(|h| h.row.entity_id != id)
    );
    // And the group's total drops with it -- a tombstone that only hid the
    // row would leave a header counting something nobody can open.
    assert_eq!(after.groups[0].total, 2);
}

#[tokio::test]
async fn filters_narrow_and_are_echoed_back_as_the_launcher_will_chip_them() {
    let pool = pool().await;
    seed_sources(&pool).await;
    let t = seeded_corpus(&pool, "chip").await;
    let s = searcher(&pool);

    let unfiltered = s.search(q(&t)).await.unwrap();
    assert!(
        unfiltered
            .groups
            .iter()
            .flat_map(|g| &g.hits)
            .any(|h| h.row.source_id == "gitea"),
        "the filter has to have something to remove"
    );

    let r = s.search(q(&format!("in:ji {t}"))).await.unwrap();
    assert_eq!(r.interpreted.filters.sources, ["jira"]);
    assert!(
        r.groups
            .iter()
            .flat_map(|g| &g.hits)
            .all(|h| h.row.source_id == "jira")
    );
    assert_eq!(r.interpreted.prefix, Some(Prefix::Source));
    // The totals are the *filtered* corpus, not the whole one.
    assert_eq!(r.total, 3);
}

/// A named person narrows, in all four spellings, with text and without it
/// (ruling **E-Q1**).
///
/// The no-text half is the one that can regress silently. [`Searcher::search`]
/// refuses a query with neither text nor a filter -- that answer belongs to
/// the board -- so an author list the refusal does not count reads as "no
/// filter", and `@jonas` on its own comes back empty instead of with jonas's
/// work. Nothing else in this file would notice.
///
/// The two authors are tokens rather than names, because every test in this
/// file shares one database: a filter on a plain `jonas` would be answered
/// with whatever another test seeded under that name.
#[tokio::test]
async fn a_named_person_filters_with_or_without_search_text() {
    let pool = pool().await;
    let t = token("author");
    let hers = format!("ada-{t}");
    let his = format!("bob-{t}");
    seed(
        &pool,
        &format!("jira:{t}-1"),
        "ticket",
        "jira",
        &format!("{t} hers"),
        "body",
        Some(&hers),
        at() - Duration::days(1),
    )
    .await;
    seed(
        &pool,
        &format!("gitea:{t}-2"),
        "pr",
        "gitea",
        &format!("{t} his"),
        "body",
        Some(&his),
        at() - Duration::days(2),
    )
    .await;
    let s = searcher(&pool);

    // The control: without the author filter the text matches both rows, so
    // the filter has something to remove rather than an empty world to be
    // trivially right in.
    assert_eq!(ids(&s.search(q(&t)).await.unwrap()).len(), 2);

    for raw in [
        format!("@{hers} {t}"),
        format!("author:{hers} {t}"),
        format!("owner:{hers} {t}"),
        format!("by:{hers} {t}"),
    ] {
        let r = s.search(q(&raw)).await.unwrap();
        assert_eq!(ids(&r), [format!("jira:{t}-1")], "{raw:?}");
        assert_eq!(r.interpreted.filters.authors, [hers.as_str()], "{raw:?}");
        assert!(r.interpreted.unknown_tokens.is_empty(), "{raw:?}");
        assert_eq!(r.interpreted.prefix, Some(Prefix::Person), "{raw:?}");
        // A named person is not `mine`: reading it as the identity filter
        // would answer with the wrong person's work.
        assert!(!r.interpreted.filters.mine, "{raw:?}");
    }

    // And with no search word at all: a browse of that person's items.
    let r = s.search(q(&format!("@{his}"))).await.unwrap();
    assert_eq!(ids(&r), [format!("gitea:{t}-2")]);
    assert_eq!(r.total, 1);
}

#[tokio::test]
async fn corpora_that_m1_does_not_have_return_nothing_rather_than_pretending() {
    let pool = pool().await;
    seed_sources(&pool).await;
    let t = seeded_corpus(&pool, "absent").await;
    let s = searcher(&pool);

    for raw in [
        format!("asset: {t}"),
        format!("note: {t}"),
        format!("t {t}"),
        format!("> {t}"),
        format!("? {t}"),
    ] {
        let r = s.search(q(&raw)).await.unwrap();
        assert!(r.groups.is_empty() && r.total == 0, "{raw}");
        assert!(
            r.interpreted.prefix.is_some(),
            "{raw} must still be understood"
        );
    }
    // The control: the same text with no prefix does find the corpus, so the
    // emptiness above is the prefix's doing and not the token's.
    assert!(!s.search(q(&t)).await.unwrap().groups.is_empty());
}

#[tokio::test]
async fn an_empty_query_is_the_boards_job_not_a_full_table_count() {
    let pool = pool().await;
    seed_sources(&pool).await;
    seeded_corpus(&pool, "board").await;
    let s = searcher(&pool);
    for raw in ["", "   "] {
        let r = s.search(q(raw)).await.unwrap();
        assert!(r.groups.is_empty() && r.total == 0, "{raw:?}");
    }
}

/// A filter with no text is still a query -- "everything from Jira, last week"
/// is a browse the user asked for, and it is bounded by the filter.
///
/// The source id is unique to this test on purpose: a browse has no text to
/// narrow it, so it returns the newest rows of whatever it is pointed at, and
/// pointing it at a shared `jira` would return whatever the rest of this
/// file seeded most recently.
#[tokio::test]
async fn a_filter_with_no_text_browses_rather_than_answering_nothing() {
    let pool = pool().await;
    let t = token("browse");
    let mine = format!("jira-{t}");
    for (n, kind) in [(0_i64, "ticket"), (1, "ticket"), (2, "pr")] {
        seed(
            &pool,
            &format!("{mine}:{n}"),
            kind,
            &mine,
            &format!("{t} item {n}"),
            "body",
            None,
            at() - Duration::minutes(n),
        )
        .await;
    }
    // A row of the same vintage under another source, so the filter has
    // something to exclude rather than an empty world to be trivially right in.
    seed(
        &pool,
        &format!("other-{t}:9"),
        "ticket",
        &format!("other-{t}"),
        &format!("{t} elsewhere"),
        "body",
        None,
        at(),
    )
    .await;

    let mut query = q("");
    query.filters.sources = vec![mine.clone()];
    let r = searcher(&pool).search(query).await.unwrap();
    let ids: Vec<&str> = r
        .groups
        .iter()
        .flat_map(|g| &g.hits)
        .map(|h| h.row.entity_id.as_str())
        .collect();
    assert_eq!(ids.len(), 3, "a source chip alone must browse that source");
    assert!(
        r.groups
            .iter()
            .flat_map(|g| &g.hits)
            .all(|h| h.row.source_id == mine),
        "{ids:?}"
    );
    // Browse mode ranks nothing: the order within a group is recency.
    let stamps: Vec<_> = r.groups[0].hits.iter().map(|h| h.row.updated_at).collect();
    assert!(stamps.windows(2).all(|w| w[0] >= w[1]), "{stamps:?}");
    assert!(r.groups[0].hits.iter().all(|h| h.rank == 0.0));
    assert!(r.groups[0].hits.iter().all(|h| h.snippet.is_empty()));
}

/// A browse leaves out what is not live, and counts none of it: an item its
/// source withdrew, and every item of a source that is turned off.
#[tokio::test]
async fn a_browse_leaves_out_a_withdrawn_item_and_a_source_turned_off() {
    let pool = pool().await;
    let t = token("live");
    let (on, off) = (format!("on-{t}"), format!("off-{t}"));
    for (id, source) in [("1", &on), ("2", &on), ("3", &off)] {
        seed(
            &pool,
            &format!("{source}:{id}"),
            "ticket",
            source,
            &format!("{t} item {id}"),
            "body",
            None,
            at(),
        )
        .await;
    }
    let browse = async || {
        let mut query = q("");
        query.filters.sources = vec![on.clone(), off.clone()];
        let response = searcher(&pool).search(query).await.unwrap();
        (ids(&response), response.total)
    };
    // A source nobody configured is not turned off.
    let all = [format!("{off}:3"), format!("{on}:1"), format!("{on}:2")];
    assert_eq!(browse().await, (all.to_vec(), 3));

    sqlx::query(
        "insert into knobas.source_config (id, kind, display_name, base_url, auth_kind, enabled)
         values ($1, 'teamcity', $1, 'https://example.invalid', 'none', false)",
    )
    .bind(&off)
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(browse().await, (all[1..].to_vec(), 2));

    sqlx::query(
        "update knobas.entity set deleted_at = timestamptz '2026-12-02 00:00:00+00' where id = $1",
    )
    .bind(&all[1])
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(browse().await, (all[2..].to_vec(), 1));
}

#[tokio::test]
async fn hostile_input_is_answered_not_executed() {
    let pool = pool().await;
    seed_sources(&pool).await;
    seeded_corpus(&pool, "hostile").await;
    let s = searcher(&pool);

    for raw in [
        "'; drop schema knobas cascade; --",
        "\\",
        "&&&",
        "\"unclosed",
        "  ",
        "!!!",
        "sepa'::text||(select 1)",
        // The last token is a negated phrase, an `or`, a phrase with text
        // glued to its closing quote, or non-ASCII (#1648).
        "-\"a b\"",
        "a -\"b c\"",
        "sepa -\"retry batch\"",
        // A negated phrase, then a word `websearch_to_tsquery` drops: the
        // tsquery text still ends in `)` (#1971).
        "sepa -\"retry batch\" a",
        "sepa -\"retry batch\" the",
        "sepa -\"retry batch\" or",
        "sepa -\"retry batch\" -",
        "a or",
        "\"a b\"c",
        "überweisung",
        "größe -\"zürich büro\"",
    ] {
        s.search(q(raw)).await.expect(raw); // no error, no damage
    }

    let mut long = q(&"x".repeat(600));
    long.limit = 10_000;
    let err = s.search(long).await.unwrap_err();
    assert!(matches!(err, SearchError::Invalid(_)), "{err:?}"); // bounded, on purpose

    assert!(
        sqlx::query_scalar::<_, i64>("select count(*) from sync.item")
            .fetch_one(s.pool())
            .await
            .unwrap()
            > 0
    ); // still there
}

/// One query, both corpora: what knobas synced and what it owns come back
/// together (#46 stories 12 and 13).
///
/// Written through `knobas_core::note`, not by seeding two rows, because the
/// claim is that a note the user *wrote* is findable -- and the store is what
/// writes one. Story 15's "as soon as I have written it" is the same
/// assertion: the corpus is `knobas.note` itself and `fts` is a stored
/// generated column, so there is no index to catch up.
#[tokio::test]
async fn a_note_is_found_by_the_same_search_that_finds_a_ticket() {
    let pool = pool().await;
    seed_sources(&pool).await;
    let t = token("note");

    seed(
        &pool,
        &format!("jira:{t}-1"),
        "ticket",
        "jira",
        &format!("{t} SEPA retry"),
        "the retry counter is off by one",
        Some("mara.lindqvist"),
        at(),
    )
    .await;
    let note = knobas_core::note::create(
        &pool,
        &format!("{t} investigation"),
        "the counter starts at zero, not one",
        &[],
        "user",
    )
    .await
    .unwrap();

    // Story 13: the *body* is searchable, not just the title -- the phrase
    // below is in neither title.
    let by_body = searcher(&pool)
        .search(q(&format!("{t} counter")))
        .await
        .unwrap();
    let found: Vec<&str> = by_body
        .groups
        .iter()
        .flat_map(|group| &group.hits)
        .map(|hit| hit.row.entity_id.as_str())
        .collect();
    assert!(found.contains(&note.id.as_str()), "{found:?}");
    assert!(found.contains(&format!("jira:{t}-1").as_str()), "{found:?}");

    // Story 12: one search box, and the note is grouped and labelled like
    // anything else -- from the catalog, which knows the kind knobas owns
    // even though no adapter declares it.
    let both = searcher(&pool).search(q(&t)).await.unwrap();
    let groups: Vec<(&str, &str)> = both
        .groups
        .iter()
        .map(|group| (group.kind.as_str(), group.plural.as_str()))
        .collect();
    assert_eq!(groups, [("ticket", "Tickets"), ("note", "Notes")]);
    assert_eq!(both.total, 2);
}

/// Story 14: `note:` narrows to what the user wrote, and does not narrow it
/// away.
#[tokio::test]
async fn the_note_prefix_returns_notes_and_only_notes() {
    let pool = pool().await;
    seed_sources(&pool).await;
    let t = token("pfx");

    seed(
        &pool,
        &format!("jira:{t}-1"),
        "ticket",
        "jira",
        &format!("{t} a ticket"),
        "",
        None,
        at(),
    )
    .await;
    let note = knobas_core::note::create(&pool, &format!("{t} a note"), "", &[], "user")
        .await
        .unwrap();

    for raw in [format!("note: {t}"), format!("type:note {t}")] {
        let answer = searcher(&pool).search(q(&raw)).await.unwrap();
        let ids: Vec<&str> = answer
            .groups
            .iter()
            .flat_map(|group| &group.hits)
            .map(|hit| hit.row.entity_id.as_str())
            .collect();
        assert_eq!(ids, [note.id.as_str()], "{raw:?}");
        assert_eq!(answer.total, 1, "{raw:?}");
        // The prefix is understood and echoed, not silently dropped.
        assert!(answer.interpreted.unknown_tokens.is_empty(), "{raw:?}");
        assert!(
            answer
                .interpreted
                .filters
                .kinds
                .iter()
                .any(|kind| kind == "note"),
            "{raw:?}"
        );
    }
    // And `note:` is no longer a prefix that answers with nothing on purpose.
    assert_eq!(
        searcher(&pool)
            .search(q(&format!("note: {t}")))
            .await
            .unwrap()
            .interpreted
            .prefix,
        Some(Prefix::Note)
    );
}

/// #1648: the half-typed word is what the launcher sends on every keystroke,
/// so a negated phrase typed last must answer, not fail.
#[tokio::test]
async fn a_negated_phrase_typed_last_answers_while_typing() {
    let pool = pool().await;
    seed_sources(&pool).await;
    seeded_corpus(&pool, "negphrase").await;
    let s = searcher(&pool);
    for raw in [
        "sepa -\"retry batch\"",
        "-\"retry batch\"",
        "sepa -\"retry",
        // #1971: the next keystroke after the phrase, while `a` (on its way
        // to `api`), a stopword, `or` or a lone `-` is the last word typed.
        "sepa -\"retry batch\" a",
        "sepa -\"retry batch\" the",
        "sepa -\"retry batch\" or",
        "sepa -\"retry batch\" -",
    ] {
        s.search(q(raw)).await.expect(raw);
    }
}

/// #1971: the guard on the prefix cast skips only the shapes that cannot take
/// `:*`. A half-typed last word is still a prefix: `retr` finds `retry`,
/// whose lexeme `retri` it does not equal.
#[tokio::test]
async fn a_half_typed_last_word_is_still_a_prefix() {
    let pool = pool().await;
    seed_sources(&pool).await;
    let t = token("halfword");
    let id = format!("jira:{t}-SEPA-1");
    seed(
        &pool,
        &id,
        "ticket",
        "jira",
        &format!("{t} SEPA retry"),
        "body",
        None,
        at() - Duration::days(1),
    )
    .await;
    let s = searcher(&pool);
    let typing = s.search(q(&format!("{t} sepa retr"))).await.unwrap();
    assert_eq!(ids(&typing), vec![id.clone()], "{typing:?}");
    // The control: the same word finished is not a prefix and finds nothing,
    // so the hit above is the cast's doing.
    let done = s.search(q(&format!("{t} sepa retr "))).await.unwrap();
    assert!(ids(&done).is_empty(), "{done:?}");
}

/// #1648: `page_search` is reached only through knobas-app elsewhere. It
/// answers pages only, keeps its needles, and survives a negated phrase typed
/// last.
#[tokio::test]
async fn page_search_answers_pages_only_and_survives_a_negated_phrase() {
    let pool = pool().await;
    seed_sources(&pool).await;
    let t = token("pagesearch");
    seed(
        &pool,
        &format!("acme:{t}-page"),
        "page",
        "confluence",
        &format!("{t} runbook"),
        "how to retry batch jobs",
        None,
        at() - Duration::days(1),
    )
    .await;
    seed(
        &pool,
        &format!("acme:{t}-ticket"),
        "ticket",
        "jira",
        &format!("{t} ticket"),
        "body",
        None,
        at() - Duration::days(1),
    )
    .await;
    let s = searcher(&pool);

    let found = s.page_search(&t, None, 10).await.unwrap().expect("words");
    assert_eq!(found.total, 1, "{found:?}");
    assert_eq!(found.hits.len(), 1);
    assert_eq!(found.hits[0].row.entity_id, format!("acme:{t}-page"));
    assert!(found.needles.iter().any(|n| n == &t), "{:?}", found.needles);

    // Half-typed, and with a negated phrase typed last: both answer.
    let half = &t[..t.len() - 1];
    let typing = s.page_search(half, None, 10).await.unwrap().expect("words");
    assert_eq!(typing.hits.len(), 1, "{typing:?}");
    let negated = format!("{t} -\"retry batch\"");
    let excluded = s
        .page_search(&negated, None, 10)
        .await
        .unwrap()
        .expect("words");
    assert!(excluded.hits.is_empty(), "{excluded:?}");

    // Nothing to search for is `None`, not an error.
    assert!(s.page_search("  ", None, 10).await.unwrap().is_none());
}
