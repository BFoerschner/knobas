//! Issue #141's report, end to end against a real PostgreSQL.
//!
//! The claim under test is the one the launcher renders: an `author:` query
//! that comes back empty says *why* it came back empty, and says something
//! different for a source that answered than for a source that could not be
//! asked.
//!
//! Every test in this binary shares one database (`knobas_db::test_util`) and
//! `Vocabulary::load` reads **every enabled source**, so a source seeded by one
//! test is in every other test's vocabulary. Each test therefore owns its own
//! source ids and narrows the query with `source:` where the exact list is what
//! it asserts. Nothing truncates, and libtest does not order these, so no test
//! may assume which of the others have already run.

use knobas_search::{
    FilterAnswer, FilterDimension, KindCatalog, SearchFilters, SearchQuery, Searcher, Vouchers,
};

fn q(raw: &str) -> SearchQuery {
    SearchQuery {
        titles: false,
        raw: raw.to_owned(),
        limit: 30,
        filters: SearchFilters::default(),
    }
}

fn token(tag: &str) -> String {
    format!("zc{tag}{}", uuid::Uuid::new_v4().simple())
}

async fn pool() -> sqlx::PgPool {
    let pool = knobas_db::test_util::test_pool().await;
    knobas_db::migrate::run(&pool).await.unwrap();
    pool
}

fn searcher(pool: &sqlx::PgPool) -> Searcher {
    Searcher::with_kinds(
        pool.clone(),
        KindCatalog::from_descriptors([knobas_source_mock::descriptor_template()]),
    )
}

/// Register one configured source instance, with the username `@me` resolves
/// through when it is given one.
async fn seed_source(
    pool: &sqlx::PgPool,
    id: &str,
    kind: &str,
    name: &str,
    username: Option<&str>,
) {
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

async fn seed_item(
    pool: &sqlx::PgPool,
    id: &str,
    kind: &str,
    source_id: &str,
    title: &str,
    author: Option<&str>,
) {
    sqlx::query("insert into knobas.entity (id, kind, title) values ($1,$2,$3)")
        .bind(id)
        .bind(kind)
        .bind(title)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "insert into sync.item
           (entity_id, source_id, kind, title, body_text, author, item_updated_at,
            synced_at, payload)
         values ($1,$2,$3,$4,$4,$5, now(), now(), '{}'::jsonb)",
    )
    .bind(id)
    .bind(source_id)
    .bind(kind)
    .bind(title)
    .bind(author)
    .execute(pool)
    .await
    .unwrap();
}

/// The verdict for one source in the one reported dimension.
fn answer_for(response: &knobas_search::SearchResponse, source_id: &str) -> Option<FilterAnswer> {
    let coverage = response.coverage.first()?;
    assert_eq!(coverage.dimension, FilterDimension::Author);
    coverage
        .sources
        .iter()
        .find(|source| source.source_id == source_id)
        .map(|source| source.answer)
}

/// **The issue, in one test.**
///
/// Two sources in one corpus, one query, and the two states #141 exists to
/// keep apart. The Jira answers and has nobody by that name; the TeamCity is
/// *unable to answer* -- and before this, both came back as an empty result
/// with nothing to tell them apart.
#[tokio::test]
async fn a_source_with_no_authors_is_reported_apart_from_one_that_simply_did_not_match() {
    let pool = pool().await;
    let t = token("apart");
    let jira = format!("jira-{t}");
    let teamcity = format!("tc-{t}");
    seed_source(&pool, &jira, "jira", "Jira", Some("mara.lindqvist")).await;
    seed_source(&pool, &teamcity, "teamcity", "Buildserver", None).await;

    seed_item(
        &pool,
        &format!("{jira}:PAY-1"),
        "ticket",
        &jira,
        &format!("Retry {t} payouts"),
        Some("mara.lindqvist"),
    )
    .await;
    // Real CI builds are VCS-triggered and name no user (issue #106 measured
    // 100 of 100 on a live server). That is the corpus this reports on.
    seed_item(
        &pool,
        &format!("{teamcity}:99"),
        "build",
        &teamcity,
        &format!("{t} deploy"),
        None,
    )
    .await;

    let response = searcher(&pool)
        .search(q(&format!(
            "{t} author:nobody.at.all source:{jira} source:{teamcity}"
        )))
        .await
        .unwrap();

    // The user's own reading of the answer: nothing came back.
    assert_eq!(response.total, 0, "{:?}", response.groups);
    // And now it says why, differently for each source.
    assert_eq!(answer_for(&response, &jira), Some(FilterAnswer::Answered));
    assert_eq!(
        answer_for(&response, &teamcity),
        Some(FilterAnswer::NoValues)
    );

    // The name is on the wire, because the launcher has no other way to say
    // "Buildserver" -- `CredentialHealth` carries no display name.
    let named = &response.coverage[0].sources;
    assert!(
        named
            .iter()
            .any(|source| source.source_id == teamcity && source.display_name == "Buildserver"),
        "{named:?}"
    );
    // Exactly the two sources the query named, in id order, and no others --
    // this binary's other tests have sources in the vocabulary too.
    let mut ids: Vec<&str> = named.iter().map(|s| s.source_id.as_str()).collect();
    ids.sort_unstable();
    let mut expected = [jira.as_str(), teamcity.as_str()];
    expected.sort_unstable();
    assert_eq!(ids, expected);
}

/// The miss direction the ruling names: a corpus whose sources all answered
/// has nothing to explain.
#[tokio::test]
async fn a_corpus_whose_sources_all_answered_reports_no_gap() {
    let pool = pool().await;
    let t = token("allok");
    let jira = format!("jira-{t}");
    let gitea = format!("gitea-{t}");
    seed_source(&pool, &jira, "jira", "Jira", None).await;
    seed_source(&pool, &gitea, "gitea", "Gitea", None).await;
    seed_item(
        &pool,
        &format!("{jira}:PAY-1"),
        "ticket",
        &jira,
        &format!("{t} ledger"),
        Some("jonas.k"),
    )
    .await;
    seed_item(
        &pool,
        &format!("{gitea}:11"),
        "pr",
        &gitea,
        &format!("{t} backoff"),
        Some("mara.lindqvist"),
    )
    .await;

    let response = searcher(&pool)
        .search(q(&format!("{t} @jonas.k source:{jira} source:{gitea}")))
        .await
        .unwrap();

    // It found the one item, so this is not vacuously green.
    assert_eq!(response.total, 1, "{:?}", response.groups);
    // Measured, and every source answered -- so the launcher has nothing to
    // explain. The dimension is still reported, which is what tells a reader
    // "asked and fine" from "never asked".
    let coverage = response.coverage.first().expect("the author dimension");
    assert!(
        coverage
            .sources
            .iter()
            .all(|source| source.answer == FilterAnswer::Answered),
        "{:?}",
        coverage.sources
    );
}

/// No author filter, no report -- and therefore no second round trip on the
/// ordinary keystroke.
#[tokio::test]
async fn a_query_that_named_nobody_is_not_reported_on() {
    let pool = pool().await;
    let t = token("quiet");
    let source = format!("tc-{t}");
    seed_source(&pool, &source, "teamcity", "Buildserver", None).await;
    seed_item(
        &pool,
        &format!("{source}:99"),
        "build",
        &source,
        &format!("{t} deploy"),
        None,
    )
    .await;
    let s = searcher(&pool);

    // The same unauthored corpus that *would* be reported on, searched without
    // an author filter: the build comes back and nothing is explained.
    let plain = s.search(q(&t)).await.unwrap();
    assert_eq!(plain.total, 1, "{:?}", plain.groups);
    assert!(plain.coverage.is_empty(), "{:?}", plain.coverage);

    // A different filter dimension is still not the author dimension.
    let by_source = s.search(q(&format!("{t} source:{source}"))).await.unwrap();
    assert!(by_source.coverage.is_empty(), "{:?}", by_source.coverage);
}

/// `@me` is the same predicate and the same gap.
///
/// Both halves matter. A source configured with a username that its corpus
/// never names cannot answer `@me` either -- and the report has to survive the
/// state where knobas does not know who the user is at all, which is exactly
/// where `identity_authors` is empty and a check written against it would read
/// the query as unfiltered.
#[tokio::test]
async fn mine_is_an_author_query_even_when_nobody_is_configured() {
    let pool = pool().await;
    let t = token("mine");
    let source = format!("tc-{t}");
    // No username: `@me` resolves to nobody on this source.
    seed_source(&pool, &source, "teamcity", "Buildserver", None).await;
    seed_item(
        &pool,
        &format!("{source}:99"),
        "build",
        &source,
        &format!("{t} deploy"),
        None,
    )
    .await;

    let response = searcher(&pool)
        .search(SearchQuery {
            titles: false,
            raw: format!("{t} source:{source}"),
            limit: 30,
            filters: SearchFilters {
                mine: true,
                ..SearchFilters::default()
            },
        })
        .await
        .unwrap();

    assert_eq!(response.total, 0, "{:?}", response.groups);
    assert_eq!(answer_for(&response, &source), Some(FilterAnswer::NoValues));
}

/// A source that has mirrored nothing is not accused of having no authors.
///
/// "It has synced nothing yet" and "nothing it syncs names a person" are
/// different facts with different remedies, and a report that called the first
/// one the second would put *Buildserver cannot answer that* on screen for a
/// source that has never run. It gets no verdict at all instead: whatever it is
/// missing from the results, authorship is not the reason.
#[tokio::test]
async fn a_source_that_has_synced_nothing_gets_no_verdict() {
    let pool = pool().await;
    let t = token("empty");
    let source = format!("tc-{t}");
    seed_source(&pool, &source, "teamcity", "Buildserver", None).await;

    let response = searcher(&pool)
        .search(q(&format!("{t} author:someone source:{source}")))
        .await
        .unwrap();

    assert_eq!(answer_for(&response, &source), None);
    // Not merely absent from the list -- there is no list, because the only
    // source in scope contributed no corpus.
    assert!(response.coverage.is_empty(), "{:?}", response.coverage);
}

/// **The report is narrowed by the query's kind scope, not only by `source:`.**
///
/// `note:` searches knobas' own notes and nothing else. A build source
/// contributes no row to that query because of the *kind* filter, so naming it
/// here would explain an absence authorship had nothing to do with -- which is
/// the very failure `Searcher::search`'s short-circuits refuse, arrived at
/// through the other scoping dimension.
#[tokio::test]
async fn a_source_the_kind_scope_excluded_is_not_accused() {
    let pool = pool().await;
    let t = token("kinds");
    let source = format!("tc-{t}");
    seed_source(&pool, &source, "teamcity", "Buildserver", None).await;
    seed_item(
        &pool,
        &format!("{source}:99"),
        "build",
        &source,
        &format!("{t} deploy"),
        None,
    )
    .await;
    let s = searcher(&pool);

    // The control: with no kind scope, this same corpus *is* reported on.
    let unscoped = s
        .search(q(&format!("{t} author:someone source:{source}")))
        .await
        .unwrap();
    assert_eq!(
        answer_for(&unscoped, &source),
        Some(FilterAnswer::NoValues),
        "the fixture has something to report in the first place"
    );

    // A notes-only search, and a kind filter typed the other way. Neither can
    // return a build, and neither is the build source's fault.
    //
    // The assertion names *this* source rather than demanding an empty report:
    // these two queries carry no `source:` filter, so they legitimately report
    // on whatever else this binary's other tests have configured (a Jira with
    // tickets in it answers `kind:ticket` perfectly well). What must not happen
    // is a verdict on the build source.
    for raw in [
        format!("note: {t} author:someone"),
        format!("kind:ticket {t} author:someone"),
    ] {
        let response = s.search(q(&raw)).await.unwrap();
        assert_eq!(response.total, 0, "{raw}: {:?}", response.groups);
        assert_eq!(
            answer_for(&response, &source),
            None,
            "{raw} accused a source its kind scope had already excluded: {:?}",
            response.coverage
        );
    }
}

/// A tombstoned row does not vouch for a capability the live corpus lost.
///
/// The probe reads `sync.live_item`, not `sync.item` -- the same rule every
/// other read of the mirror follows, and here it is what stops a build a source
/// has since deleted from claiming its whole source can answer author queries.
#[tokio::test]
async fn an_author_a_source_has_deleted_does_not_count() {
    let pool = pool().await;
    let t = token("tomb");
    let source = format!("tc-{t}");
    seed_source(&pool, &source, "teamcity", "Buildserver", None).await;
    let live = format!("{source}:99");
    let gone = format!("{source}:98");
    seed_item(&pool, &live, "build", &source, &format!("{t} deploy"), None).await;
    // The only authored row this source has, and the source has withdrawn it.
    seed_item(
        &pool,
        &gone,
        "build",
        &source,
        &format!("{t} manual"),
        Some("mara.lindqvist"),
    )
    .await;
    sqlx::query("update knobas.entity set deleted_at = now() where id = $1")
        .bind(&gone)
        .execute(&pool)
        .await
        .unwrap();

    let response = searcher(&pool)
        .search(q(&format!("{t} author:mara.lindqvist source:{source}")))
        .await
        .unwrap();

    assert_eq!(response.total, 0, "{:?}", response.groups);
    assert_eq!(answer_for(&response, &source), Some(FilterAnswer::NoValues));
}

/// More items than a look reads of a kind before it stops and leaves the source
/// to be read whole (`coverage::KEPT_SQL`'s 64).
const PAST_A_LOOK: i64 = 70;

/// `count` rows of one shape, all newer than anything [`seed_item`] writes, so
/// they are what a look at their kind meets first.
async fn seed_newest_rows(
    pool: &sqlx::PgPool,
    source: &str,
    kind: &str,
    author: Option<&str>,
    count: i64,
) {
    sqlx::query(
        "insert into knobas.entity (id, kind, title)
         select $1 || ':newest-' || g, $2, 'newest ' || g
           from generate_series(1, $3::bigint) g",
    )
    .bind(source)
    .bind(kind)
    .bind(count)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "insert into sync.item
           (entity_id, source_id, kind, title, body_text, author, item_updated_at,
            synced_at, payload)
         select $1 || ':newest-' || g, $1, $2, 'newest ' || g, 'newest ' || g, $3,
                now() + make_interval(mins => g::int), now(), '{}'::jsonb
           from generate_series(1, $4::bigint) g",
    )
    .bind(source)
    .bind(kind)
    .bind(author)
    .bind(count)
    .execute(pool)
    .await
    .unwrap();
}

/// One source's rows, newest first, and what an `author:` query should say.
struct Shape {
    case: &'static str,
    /// The query's kind scope, typed before the rest of it.
    prefix: &'static str,
    /// The rows a look meets first: kind, author, how many.
    newest: (&'static str, Option<&'static str>, i64),
    /// One older row: kind, author. The only row that can change the verdict
    /// when the newest rows did not.
    older: Option<(&'static str, Option<&'static str>)>,
    /// Withdraw the older row, so it vouches for nothing.
    older_withdrawn: bool,
    expected: Option<FilterAnswer>,
}

/// **The verdict never depends on how far back the row that decides it sits.**
///
/// The probe stops early on purpose, and every shape here is one where stopping
/// early would be wrong: what decides the verdict is older than what a bounded
/// read of the source's newest items sees. Since #3115 the looks are at the named
/// items and at the kinds a query keeps, so most of these no longer stop one short;
/// [`withdrawn_rows_on_top_of_a_source_vouch_for_nothing_and_hide_nothing`] has the
/// shapes that do. `commit` is the kind the launcher always
/// leaves out (`frames::ALWAYS_LEFT_OUT`). The expected values are written by
/// hand from the module docs' rules, not read off either statement, and this
/// table passed against the grouped aggregate alone before any look existed.
#[tokio::test]
async fn the_verdict_does_not_depend_on_how_far_back_the_deciding_row_sits() {
    use FilterAnswer::{Answered, NoValues};
    const SOMEONE: Option<&str> = Some("mara.lindqvist");
    let n = PAST_A_LOOK;
    let shapes = [
        Shape {
            case: "left-out rows on top, an authored row beneath",
            prefix: "",
            newest: ("commit", SOMEONE, n),
            older: Some(("ticket", SOMEONE)),
            older_withdrawn: false,
            expected: Some(Answered),
        },
        Shape {
            case: "left-out rows on top, an unauthored row beneath",
            prefix: "",
            newest: ("commit", SOMEONE, n),
            older: Some(("ticket", None)),
            older_withdrawn: false,
            expected: Some(NoValues),
        },
        Shape {
            case: "nothing but left-out rows, which is no corpus at all",
            prefix: "",
            newest: ("commit", SOMEONE, n),
            older: None,
            older_withdrawn: false,
            expected: None,
        },
        Shape {
            case: "a few left-out rows and nothing else, read to the end",
            prefix: "",
            newest: ("commit", SOMEONE, 3),
            older: None,
            older_withdrawn: false,
            expected: None,
        },
        Shape {
            case: "unauthored rows on top, an authored row beneath",
            prefix: "",
            newest: ("ticket", None, n),
            older: Some(("ticket", SOMEONE)),
            older_withdrawn: false,
            expected: Some(Answered),
        },
        Shape {
            case: "exactly as many unauthored rows as a look reads, an authored row beneath",
            prefix: "",
            newest: ("ticket", None, 64),
            older: Some(("ticket", SOMEONE)),
            older_withdrawn: false,
            expected: Some(Answered),
        },
        Shape {
            case: "one row fewer than a look reads, an authored row beneath",
            prefix: "",
            newest: ("ticket", None, 63),
            older: Some(("ticket", SOMEONE)),
            older_withdrawn: false,
            expected: Some(Answered),
        },
        Shape {
            case: "blank authors on top, an authored row beneath",
            prefix: "",
            newest: ("ticket", Some(""), n),
            older: Some(("ticket", SOMEONE)),
            older_withdrawn: false,
            expected: Some(Answered),
        },
        Shape {
            case: "unauthored all the way down",
            prefix: "",
            newest: ("ticket", None, n),
            older: None,
            older_withdrawn: false,
            expected: Some(NoValues),
        },
        Shape {
            case: "a few unauthored rows, read to the end",
            prefix: "",
            newest: ("ticket", None, 3),
            older: None,
            older_withdrawn: false,
            expected: Some(NoValues),
        },
        Shape {
            case: "the only authored row is beneath the look and withdrawn",
            prefix: "",
            newest: ("ticket", None, n),
            older: Some(("ticket", SOMEONE)),
            older_withdrawn: true,
            expected: Some(NoValues),
        },
        Shape {
            case: "the only row in the corpus is beneath the look and withdrawn",
            prefix: "",
            newest: ("commit", SOMEONE, n),
            older: Some(("ticket", SOMEONE)),
            older_withdrawn: true,
            expected: None,
        },
        Shape {
            case: "another kind on top, an authored row of the scoped kind beneath",
            prefix: "kind:ticket ",
            newest: ("build", SOMEONE, n),
            older: Some(("ticket", SOMEONE)),
            older_withdrawn: false,
            expected: Some(Answered),
        },
        Shape {
            case: "another kind on top, an unauthored row of the scoped kind beneath",
            prefix: "kind:ticket ",
            newest: ("build", SOMEONE, n),
            older: Some(("ticket", None)),
            older_withdrawn: false,
            expected: Some(NoValues),
        },
        Shape {
            case: "authored rows of another kind only: they do not vouch for this scope",
            prefix: "kind:ticket ",
            newest: ("build", SOMEONE, n),
            older: None,
            older_withdrawn: false,
            expected: None,
        },
    ];

    let pool = pool().await;
    let s = searcher(&pool);
    for (index, shape) in shapes.iter().enumerate() {
        let t = token("deep");
        let source = format!("src{index}-{t}");
        seed_source(&pool, &source, "teamcity", "Source", None).await;
        let (kind, author, count) = shape.newest;
        seed_newest_rows(&pool, &source, kind, author, count).await;
        if let Some((kind, author)) = shape.older {
            let older = format!("{source}:older");
            seed_item(&pool, &older, kind, &source, &format!("{t} older"), author).await;
            if shape.older_withdrawn {
                sqlx::query("update knobas.entity set deleted_at = now() where id = $1")
                    .bind(&older)
                    .execute(&pool)
                    .await
                    .unwrap();
            }
        }
        let raw = format!("{}{t} author:nobody.at.all source:{source}", shape.prefix);
        let response = s.search(q(&raw)).await.unwrap();
        assert_eq!(
            answer_for(&response, &source),
            shape.expected,
            "{}: {:?}",
            shape.case,
            response.coverage
        );
    }
}

/// **A withdrawn row spends the look and vouches for nothing.** The look counts
/// rows of `sync.item`, so withdrawn rows on top can end it having seen nothing.
/// That has to send the source on, and not read as the source having run out.
#[tokio::test]
async fn withdrawn_rows_on_top_of_a_source_vouch_for_nothing_and_hide_nothing() {
    use FilterAnswer::{Answered, NoValues};
    const SOMEONE: Option<&str> = Some("mara.lindqvist");
    let n = PAST_A_LOOK;
    // (case, withdrawn authored tickets, a live unauthored row of another kind
    // beside them, the ticket beneath, the verdict)
    let cases = [
        (
            "an authored row beneath",
            n,
            false,
            Some(SOMEONE),
            Some(Answered),
        ),
        (
            "an unauthored row beneath",
            n,
            false,
            Some(None),
            Some(NoValues),
        ),
        ("nothing beneath", n, false, None, None),
        (
            "a few, read to the end, nothing beneath",
            3,
            false,
            None,
            None,
        ),
        // The look is full, and the row that decides is the first past it.
        (
            "exactly a look, an authored row beneath",
            64,
            false,
            Some(SOMEONE),
            Some(Answered),
        ),
        (
            "exactly a look, an unauthored row beneath",
            64,
            false,
            Some(None),
            Some(NoValues),
        ),
        (
            "one fewer, an authored row beneath",
            63,
            false,
            Some(SOMEONE),
            Some(Answered),
        ),
        // In the corpus by the row beside, and still open on who is named.
        (
            "a row beside, an authored one beneath",
            n,
            true,
            Some(SOMEONE),
            Some(Answered),
        ),
        (
            "a row beside, an unauthored one beneath",
            n,
            true,
            Some(None),
            Some(NoValues),
        ),
        (
            "a row beside, nothing beneath",
            n,
            true,
            None,
            Some(NoValues),
        ),
        (
            "exactly a look, a row beside, an authored one beneath",
            64,
            true,
            Some(SOMEONE),
            Some(Answered),
        ),
    ];
    let pool = pool().await;
    let s = searcher(&pool);
    for (case, count, beside, older, expected) in cases {
        let t = token("withdrawn");
        let source = format!("src-{t}");
        seed_source(&pool, &source, "teamcity", "Source", None).await;
        seed_newest_rows(&pool, &source, "ticket", SOMEONE, count).await;
        sqlx::query("update knobas.entity set deleted_at = now() where id like $1")
            .bind(format!("{source}:newest-%"))
            .execute(&pool)
            .await
            .unwrap();
        if beside {
            let id = format!("{source}:beside");
            seed_item(&pool, &id, "pr", &source, &format!("{t} beside"), None).await;
        }
        if let Some(author) = older {
            let id = format!("{source}:older");
            seed_item(&pool, &id, "ticket", &source, &format!("{t} older"), author).await;
        }
        let raw = format!("{t} author:nobody.at.all source:{source}");
        let response = s.search(q(&raw)).await.unwrap();
        assert_eq!(
            answer_for(&response, &source),
            expected,
            "{case}: {:?}",
            response.coverage
        );
    }
}

/// **What a source keeps beneath its left-out rows decides its verdict, whoever else
/// holds that kind.** It vouches only for what it is: a withdrawn row for nothing, and
/// an unauthored or blank one for the corpus and not for an author. A look is at one
/// source's items, so another source with newer ones of the kind changes nothing.
#[tokio::test]
async fn a_kept_row_beneath_left_out_rows_decides_whoever_else_holds_its_kind() {
    use FilterAnswer::{Answered, NoValues};
    const SOMEONE: Option<&str> = Some("mara.lindqvist");
    // (case, the source's own kept rows as (author, withdrawn), the verdict)
    type Kept = &'static [(Option<&'static str>, bool)];
    let cases: [(&str, Kept, Option<FilterAnswer>); 6] = [
        ("an authored row", &[(SOMEONE, false)], Some(Answered)),
        ("an unauthored row", &[(None, false)], Some(NoValues)),
        ("a blank author", &[(Some(""), false)], Some(NoValues)),
        ("a withdrawn row and nothing else", &[(SOMEONE, true)], None),
        (
            "an unauthored row, and an authored one withdrawn",
            &[(None, false), (SOMEONE, true)],
            Some(NoValues),
        ),
        (
            "an unauthored row, and an authored one beside it",
            &[(None, false), (SOMEONE, false)],
            Some(Answered),
        ),
    ];
    let pool = pool().await;
    let s = searcher(&pool);
    for crowded in [false, true] {
        for (case, kept, expected) in cases {
            let t = token("kept");
            let source = format!("src-{t}");
            seed_source(&pool, &source, "teamcity", "Source", None).await;
            seed_newest_rows(&pool, &source, "commit", SOMEONE, PAST_A_LOOK).await;
            let own_kind = format!("kind-{t}");
            let kind = if crowded { "ticket" } else { own_kind.as_str() };
            if crowded {
                // Newer than the source's own tickets, and more than one look reads.
                let other = format!("other-{t}");
                seed_source(&pool, &other, "teamcity", "Other", None).await;
                seed_newest_rows(&pool, &other, kind, SOMEONE, PAST_A_LOOK).await;
            }
            for (index, (author, withdrawn)) in kept.iter().enumerate() {
                let id = format!("{source}:kept-{index}");
                seed_item(&pool, &id, kind, &source, &format!("{t} kept"), *author).await;
                if *withdrawn {
                    sqlx::query("update knobas.entity set deleted_at = now() where id = $1")
                        .bind(&id)
                        .execute(&pool)
                        .await
                        .unwrap();
                }
            }
            let raw = format!("{t} author:nobody.at.all source:{source}");
            let response = s.search(q(&raw)).await.unwrap();
            assert_eq!(
                answer_for(&response, &source),
                expected,
                "{case}, crowded: {crowded}: {:?}",
                response.coverage
            );
        }
    }
}

/// **The verdict is the mirror's as it stands.** A source of unauthored items,
/// more of them than a look reads, and one that comes to name somebody, stops,
/// and comes to again, every way a sync does either. Each step is asked by name
/// and as `@me`.
#[tokio::test]
async fn the_verdict_follows_the_first_named_item_and_the_last_one() {
    use FilterAnswer::{Answered, NoValues};
    let pool = pool().await;
    let s = searcher(&pool);
    let t = token("follows");
    let source = format!("src-{t}");
    seed_source(&pool, &source, "teamcity", "Source", Some("mara.lindqvist")).await;
    seed_newest_rows(&pool, &source, "ticket", None, PAST_A_LOOK).await;
    let id = format!("{source}:named");
    seed_item(&pool, &id, "ticket", &source, &format!("{t} named"), None).await;

    let steps: [(&str, &str, Option<FilterAnswer>); 12] = [
        ("nobody named", "select $1", Some(NoValues)),
        (
            "the first",
            "update sync.item set author = 'jonas.k' where entity_id = $1",
            Some(Answered),
        ),
        (
            "blanked",
            "update sync.item set author = '' where entity_id = $1",
            Some(NoValues),
        ),
        (
            "again",
            "update sync.item set author = 'jonas.k' where entity_id = $1",
            Some(Answered),
        ),
        (
            "taken off",
            "update sync.item set author = null where entity_id = $1",
            Some(NoValues),
        ),
        (
            "and again",
            "update sync.item set author = 'jonas.k' where entity_id = $1",
            Some(Answered),
        ),
        (
            "withdrawn",
            "update knobas.entity set deleted_at = timestamptz '2026-12-02' where id = $1",
            Some(NoValues),
        ),
        (
            "back",
            "update knobas.entity set deleted_at = null where id = $1",
            Some(Answered),
        ),
        (
            "a kind left out",
            "update sync.item set kind = 'commit' where entity_id = $1",
            Some(NoValues),
        ),
        (
            "a kind of its own",
            "update sync.item set kind = 'incident' where entity_id = $1",
            Some(Answered),
        ),
        (
            "purged",
            "delete from sync.item where entity_id = $1",
            Some(NoValues),
        ),
        (
            "the source withdrawn whole",
            "update knobas.entity set deleted_at = timestamptz '2026-12-02'
              where id like split_part($1, ':', 1) || ':%'",
            None,
        ),
    ];
    for (step, sql, expected) in steps {
        sqlx::query(sql).bind(&id).execute(&pool).await.unwrap();
        for who in ["author:nobody.at.all", "@me"] {
            let response = s.search(q(&format!("{t} {who} source:{source}"))).await;
            let response = response.unwrap();
            assert_eq!(
                answer_for(&response, &source),
                expected,
                "{step}, {who}: {:?}",
                response.coverage
            );
        }
    }
}

/// A source whose newest tickets, more than a look reads, are by `author` and all
/// withdrawn, with one unnamed live row of another kind beside them where `beside`. So
/// nothing but a read of it all, or an item kept from one, can say what lies behind them.
async fn seed_withdrawn_on_top(
    pool: &sqlx::PgPool,
    t: &str,
    name: &str,
    author: Option<&str>,
    beside: bool,
) -> String {
    let source = format!("{name}-{t}");
    seed_source(pool, &source, "teamcity", "Source", None).await;
    seed_newest_rows(pool, &source, "ticket", author, PAST_A_LOOK).await;
    sqlx::query("update knobas.entity set deleted_at = now() where id like $1")
        .bind(format!("{source}:newest-%"))
        .execute(pool)
        .await
        .unwrap();
    if beside {
        let id = format!("{source}:beside");
        seed_item(pool, &id, "pr", &source, &format!("{t} beside"), None).await;
    }
    source
}

/// Whether the source would be read whole, with what `vouchers` holds of it.
async fn is_read_whole(pool: &sqlx::PgPool, source: &str, vouchers: &Vouchers) -> bool {
    let left = knobas_search::testing::left_for_the_grouped_read(
        pool,
        &[source.to_owned()],
        &[],
        &["commit".to_owned()],
        true,
        vouchers,
    );
    !left.await.unwrap().is_empty()
}

/// **What a whole read remembers is read again before it vouches** (#3118). One store
/// throughout, and the item it keeps is withdrawn, blanked, moved to a kind left out and
/// purged between two searches, with nobody telling the store. Each verdict is the
/// mirror's as it stands.
#[tokio::test]
async fn a_remembered_item_vouches_only_for_what_it_is_now() {
    use FilterAnswer::{Answered, NoValues};
    let pool = pool().await;
    let t = token("vouched");
    let author = Some("mara.lindqvist");
    let source = seed_withdrawn_on_top(&pool, &t, "src", author, true).await;
    let id = format!("{source}:older");
    seed_item(&pool, &id, "ticket", &source, &format!("{t} older"), author).await;
    let vouchers = Vouchers::default();
    let s = searcher(&pool).with_vouchers(vouchers.clone());
    assert!(is_read_whole(&pool, &source, &vouchers).await);

    let steps: [(&str, &str, FilterAnswer); 8] = [
        ("read whole", "select $1", Answered),
        ("remembered", "select $1", Answered),
        (
            "withdrawn",
            "update knobas.entity set deleted_at = now() where id = $1",
            NoValues,
        ),
        (
            "back",
            "update knobas.entity set deleted_at = null where id = $1",
            Answered,
        ),
        (
            "blanked",
            "update sync.item set author = '' where entity_id = $1",
            NoValues,
        ),
        (
            "named again, of a kind left out",
            "update sync.item set author = 'jonas.k', kind = 'commit' where entity_id = $1",
            NoValues,
        ),
        (
            "of a kind kept",
            "update sync.item set kind = 'incident' where entity_id = $1",
            Answered,
        ),
        (
            "purged",
            "delete from sync.item where entity_id = $1",
            NoValues,
        ),
    ];
    for (step, sql, expected) in steps {
        sqlx::query(sql).bind(&id).execute(&pool).await.unwrap();
        let response = s.search(q(&format!("{t} author:nobody.at.all source:{source}")));
        let response = response.await.unwrap();
        assert_eq!(answer_for(&response, &source), Some(expected), "{step}");
        assert!(vouchers.held(&source).contains(&id), "{step}: it was kept");
        assert_eq!(
            is_read_whole(&pool, &source, &vouchers).await,
            expected == NoValues,
            "{step}: read whole next time only where nothing vouches"
        );
    }
}

/// A kept item vouches for its own kind alone: asked for a kind of which the source holds
/// nothing but withdrawn items, it is no corpus, and the source gets no verdict.
#[tokio::test]
async fn a_remembered_item_of_another_kind_vouches_for_nothing() {
    let pool = pool().await;
    let t = token("otherkind");
    let author = Some("mara.lindqvist");
    let source = seed_withdrawn_on_top(&pool, &t, "src", author, false).await;
    let id = format!("{source}:build");
    seed_item(&pool, &id, "build", &source, &format!("{t} build"), author).await;
    let vouchers = Vouchers::default();
    vouchers.keep(&source, id);
    let s = searcher(&pool).with_vouchers(vouchers);
    let response = s.search(q(&format!(
        "kind:ticket {t} author:nobody.at.all source:{source}"
    )));
    assert_eq!(answer_for(&response.await.unwrap(), &source), None);
}

/// **An item that names nobody can't say that nobody is named.** An `under:` search reads
/// the source whole and keeps its one live item, which names nobody. Then one that does
/// arrives, behind as many withdrawn ones, and an author search has to find it.
#[tokio::test]
async fn a_remembered_item_that_names_nobody_does_not_speak_for_the_named() {
    let pool = pool().await;
    let t = token("unnamed");
    let author = Some("mara.lindqvist");
    let source = seed_withdrawn_on_top(&pool, &t, "src", author, false).await;
    let unnamed = format!("{source}:unnamed");
    seed_item(&pool, &unnamed, "ticket", &source, &format!("{t} a"), None).await;
    sqlx::query(
        "update sync.item set item_updated_at = now() - interval '1 day' where entity_id = $1",
    )
    .bind(&unnamed)
    .execute(&pool)
    .await
    .unwrap();
    let vouchers = Vouchers::default();
    let s = searcher(&pool).with_vouchers(vouchers.clone());
    s.search(q(&format!("{t} under:nothing source:{source}")))
        .await
        .unwrap();
    assert_eq!(vouchers.held(&source), [unnamed]);

    let named = format!("{source}:named");
    seed_item(&pool, &named, "ticket", &source, &format!("{t} b"), author).await;
    let response = s.search(q(&format!("{t} author:nobody.at.all source:{source}")));
    assert_eq!(
        answer_for(&response.await.unwrap(), &source),
        Some(FilterAnswer::Answered)
    );
    assert!(vouchers.held(&source).contains(&named));
}

/// Two sources read whole side by side keep an item each, and each gets its own verdict,
/// the first time and from what is kept. The one whose withdrawn tickets named nobody is
/// settled by an item that names nobody either.
#[tokio::test]
async fn two_sources_read_whole_are_each_vouched_for_by_their_own() {
    let pool = pool().await;
    let t = token("pair");
    let author = Some("mara.lindqvist");
    let named = seed_withdrawn_on_top(&pool, &t, "named", author, false).await;
    let nobody = seed_withdrawn_on_top(&pool, &t, "nobody", None, false).await;
    for (source, author) in [(&named, Some("mara.lindqvist")), (&nobody, None)] {
        let id = format!("{source}:older");
        seed_item(&pool, &id, "ticket", source, &format!("{t} older"), author).await;
    }
    let vouchers = Vouchers::default();
    let s = searcher(&pool).with_vouchers(vouchers.clone());
    for time in ["read whole", "from what is kept"] {
        let raw = format!("{t} author:nobody.at.all source:{named} source:{nobody}");
        let response = s.search(q(&raw)).await.unwrap();
        for (source, expected) in [
            (&named, FilterAnswer::Answered),
            (&nobody, FilterAnswer::NoValues),
        ] {
            assert_eq!(answer_for(&response, source), Some(expected), "{time}");
            assert_eq!(vouchers.held(source), [format!("{source}:older")], "{time}");
            assert!(!is_read_whole(&pool, source, &vouchers).await, "{time}");
        }
    }
}

/// What the rule says of every source, read the plain way: every live row in
/// scope, grouped. `commit` is left out, as the launcher does.
async fn read_whole(
    pool: &sqlx::PgPool,
    tag: &str,
    kind: Option<&str>,
) -> std::collections::BTreeMap<String, FilterAnswer> {
    let rows: Vec<(String, bool)> = sqlx::query_as(
        "select i.source_id, bool_or(coalesce(i.author, '') <> '')
           from sync.item i
           join knobas.entity e on e.id = i.entity_id and e.deleted_at is null
           join knobas.source_config c on c.id = i.source_id and c.enabled
          where i.source_id like $1 || '-%' and i.kind <> 'commit'
            and ($2::text is null or i.kind = $2)
          group by i.source_id",
    )
    .bind(tag)
    .bind(kind)
    .fetch_all(pool)
    .await
    .unwrap();
    rows.into_iter()
        .map(|(source, named)| {
            let answer = if named {
                FilterAnswer::Answered
            } else {
                FilterAnswer::NoValues
            };
            (source, answer)
        })
        .collect()
}

/// **The looks say what reading everything says**, over sixty sources drawn by
/// a hash: up to 511 items each of up to four kinds, named, blank or not, their
/// newest withdrawn in runs of every length. Thirteen leave a look at 64 withdrawn
/// items, with each of the three verdicts behind it. Each source is asked alone and
/// all of them together.
#[tokio::test]
async fn every_verdict_is_what_reading_the_whole_mirror_says() {
    let pool = pool().await;
    let t = token("drawn");
    sqlx::query(
        "insert into knobas.source_config (id, kind, display_name, base_url, auth_kind, enabled)
         select $1 || '-' || s, 'teamcity', 'Source ' || s, 'http://x', 'Pat', s % 15 <> 0
           from generate_series(1, 60) s",
    )
    .bind(&t)
    .execute(&pool)
    .await
    .unwrap();
    // A source's bytes: its items, how many kinds they are of, the share of them
    // withdrawn from the newest (or all), the share that carries an author, and
    // whether some have no date.
    let drawn = "from generate_series(1, 60) s
                cross join lateral (select decode(md5('drawn' || s), 'hex') as h) d
                cross join lateral (select 1 + 2 * get_byte(d.h, 0) as items) n
                cross join lateral generate_series(1, n.items) g
                cross join lateral (select decode(md5('item' || s || '.' || g), 'hex') as i) r
                cross join lateral (select (array['ticket', 'pr', 'commit', 'build'])
                                             [1 + get_byte(r.i, 0) % (1 + get_byte(d.h, 1) % 4)] as kind) k";
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "insert into knobas.entity (id, kind, title, deleted_at)
         select $1 || '-' || s || ':' || g, k.kind, 'Drawn',
                case when get_byte(d.h, 5) % 10 = 0 or g * 256 <= get_byte(d.h, 2) * n.items
                     then timestamptz '2026-12-02 00:00:00+00' end
           {drawn}"
    )))
    .bind(&t)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "insert into sync.item (entity_id, source_id, kind, title, body_text, author,
                                item_updated_at, synced_at, payload)
         select $1 || '-' || s || ':' || g, $1 || '-' || s, k.kind, 'Drawn', '',
                case when get_byte(r.i, 1) % 8 < (array[0, 1, 4, 8])[1 + get_byte(d.h, 3) % 4]
                     then (array['mara.lindqvist', '', 'jonas.k'])[1 + get_byte(r.i, 2) % 3] end,
                case when get_byte(d.h, 4) % 4 <> 0 or g % 11 <> 0
                     then timestamptz '2026-12-01 00:00:00+00' - make_interval(mins => g) end,
                timestamptz '2026-12-01 00:00:00+00', '{{}}'::jsonb
           {drawn}"
    )))
    .bind(&t)
    .execute(&pool)
    .await
    .unwrap();

    let sources: Vec<String> = (1..=60).map(|n| format!("{t}-{n}")).collect();
    let short = knobas_search::testing::left_for_the_grouped_read(
        &pool,
        &sources,
        &[],
        &["commit".to_owned()],
        true,
        &Vouchers::default(),
    )
    .await
    .unwrap();
    assert!(
        short.len() >= 8,
        "looks that stop short are drawn: {short:?}"
    );

    // Each is asked twice on one store (#3118), so what the first kept vouches in the
    // second, of these kinds and of the others.
    let vouchers = Vouchers::default();
    let s = searcher(&pool).with_vouchers(vouchers.clone());
    let mut seen = std::collections::BTreeMap::new();
    for kind in [None, Some("ticket"), Some("pr"), Some("build")] {
        let whole = read_whole(&pool, &t, kind).await;
        let scope = kind.map(|kind| format!("kind:{kind} ")).unwrap_or_default();
        for source in &sources {
            let raw = format!("{scope}author:nobody.at.all source:{source}");
            let response = s.search(q(&raw)).await.unwrap();
            let answer = answer_for(&response, source);
            assert_eq!(answer, whole.get(source).copied(), "{raw}");
            let again = s.search(q(&raw)).await.unwrap();
            assert_eq!(answer_for(&again, source), answer, "{raw}, again");
            let how = if short.contains(source) {
                "short"
            } else {
                "settled"
            };
            *seen.entry(format!("{how} {answer:?}")).or_insert(0) += 1;
        }
        let response = s
            .search(q(&format!("{scope}author:nobody.at.all")))
            .await
            .unwrap();
        let together: std::collections::BTreeMap<String, FilterAnswer> = response.coverage[0]
            .sources
            .iter()
            .filter(|source| source.source_id.starts_with(&format!("{t}-")))
            .map(|source| (source.source_id.clone(), source.answer))
            .collect();
        assert_eq!(together, whole, "every source at once, kind {kind:?}");
    }
    assert!(
        sources
            .iter()
            .any(|source| !vouchers.held(source).is_empty()),
        "some were read whole and kept"
    );
    // A fixture that drew only the easy ones would prove nothing.
    assert_eq!(seen.len(), 6, "every verdict is drawn, both ways: {seen:?}");
}

/// An author column that is present and blank is nobody.
///
/// `Vocabulary::load` already drops a blank configured username for this
/// reason; the corpus side has to agree, or a source that writes `''` where it
/// means "no user" reads as able to answer a question it cannot.
#[tokio::test]
async fn a_blank_author_is_not_an_author() {
    let pool = pool().await;
    let t = token("blank");
    let source = format!("tc-{t}");
    seed_source(&pool, &source, "teamcity", "Buildserver", None).await;
    seed_item(
        &pool,
        &format!("{source}:99"),
        "build",
        &source,
        &format!("{t} deploy"),
        Some(""),
    )
    .await;

    let response = searcher(&pool)
        .search(q(&format!("{t} author:someone source:{source}")))
        .await
        .unwrap();

    assert_eq!(answer_for(&response, &source), Some(FilterAnswer::NoValues));
}

/// The report is about the **corpus**, not about the match set.
///
/// This is the design decision that keeps the two states apart, and it is only
/// visible from a query whose text excludes every authored row: the Jira here
/// has an author, the searched word is in an item that does not, and the source
/// must still read as `answered`. A probe narrowed by the query's text would
/// call it `no_values` and put "Jira cannot answer that" on screen.
#[tokio::test]
async fn a_source_whose_authored_items_did_not_match_still_answered() {
    let pool = pool().await;
    let t = token("scope");
    let jira = format!("jira-{t}");
    seed_source(&pool, &jira, "jira", "Jira", None).await;
    seed_item(
        &pool,
        &format!("{jira}:PAY-1"),
        "ticket",
        &jira,
        &format!("{t} ledger"),
        None,
    )
    .await;
    // Authored, and deliberately without the searched-for token in it.
    seed_item(
        &pool,
        &format!("{jira}:PAY-2"),
        "ticket",
        &jira,
        "Reconcile the ledger",
        Some("jonas.k"),
    )
    .await;

    let response = searcher(&pool)
        .search(q(&format!("{t} author:jonas.k source:{jira}")))
        .await
        .unwrap();

    assert_eq!(response.total, 0, "{:?}", response.groups);
    assert_eq!(answer_for(&response, &jira), Some(FilterAnswer::Answered));
}

/// **What the second round trip costs**, measured rather than asserted to be
/// fine.
///
/// Issue #141 adds one probe per in-scope source to every query that filters by
/// author, on the launcher's hot path -- so the claim "two `exists` probes are
/// affordable" is one this repo does not get to make without a number behind
/// it. `#[ignore]`d for the same reason `tests/perf.rs` is: seeding 100,000
/// rows costs tens of seconds and a timing on a shared runner is a coin flip.
///
/// ```text
/// cargo test -p knobas-search --test coverage -- --ignored --nocapture
/// ```
///
/// # The two directions, and why both are printed
///
/// * **`answered`** -- a source whose corpus carries authors.
/// * **`no_values`** -- the case #141 exists for, a TeamCity that names nobody.
///   There is no row to stop at. Until #3115 proving that read every row of the
///   source, and this was the number worth watching. Now an index says it, and
///   neither should grow with the corpus.
///
/// The gate is on the sum against the launcher's own budget (spec §14: local
/// search under 100 ms), because the user does not experience the probe on its
/// own -- they experience the keystroke.
#[tokio::test]
#[ignore = "seeds 100k rows; run deliberately with --ignored"]
async fn the_author_probe_stays_inside_the_launchers_budget() {
    /// Spec §14's budget, which the whole keystroke has to fit inside.
    const BUDGET_MS: u128 = 100;
    /// The exit criterion's corpus size, and one smaller point, so a cost that
    /// grows with the corpus is distinguishable from a fixed one.
    const SIZES: [i64; 2] = [25_000, 100_000];

    let pool = pool().await;
    knobas_search::testing::seed_sources(&pool).await.unwrap();

    for size in SIZES {
        knobas_search::testing::seed_corpus(&pool, size)
            .await
            .unwrap();
        // The bench corpus authors every row. TeamCity's share of it is
        // stripped, which is the corpus #106 measured on a live server: builds
        // are VCS-triggered and name no user.
        sqlx::query("update sync.item set author = null where source_id = 'teamcity'")
            .execute(&pool)
            .await
            .unwrap();
        knobas_search::testing::prepare(&pool).await.unwrap();
        // The writes above leave the shared buffers dirty, and the first read to
        // need one writes it out. Over one source that read is serial, so one
        // keystroke pays for the whole fixture: 75 to 108 ms, against 42 to 46 for
        // that sample after a checkpoint (#2502). That is the bulk write's cost,
        // once, and not the probe's.
        sqlx::query("checkpoint").execute(&pool).await.unwrap();

        let s = searcher(&pool);
        // The same query with and without the author filter, so the difference
        // *is* the probe rather than an absolute nobody can attribute.
        let plain = worst_of_ten(&s, "payout").await;
        let authored = worst_of_ten(&s, "@mara.lindqvist payout").await;
        let (mirrored,): (i64,) = sqlx::query_as("select count(*) from sync.live_item")
            .fetch_one(&pool)
            .await
            .unwrap();
        let (unauthored,): (i64,) =
            sqlx::query_as("select count(*) from sync.live_item where source_id = 'teamcity'")
                .fetch_one(&pool)
                .await
                .unwrap();

        println!(
            "{mirrored:>7} rows ({unauthored} of them a source with no authors at all): \
             plain {plain:>3} ms, author-filtered {authored:>3} ms, probe {} ms",
            authored.saturating_sub(plain)
        );
        assert!(
            authored <= BUDGET_MS,
            "an author query over {mirrored} rows took {authored} ms, past the \
             {BUDGET_MS} ms budget"
        );
    }
}

/// The slowest of ten runs of one query, in milliseconds.
///
/// The worst rather than the mean: one keystroke in ten taking half a second is
/// a launcher that feels broken, however good the average is. It also asserts
/// the query it timed actually carried a report, so a loop that quietly stopped
/// exercising the probe cannot go on printing a number.
async fn worst_of_ten(searcher: &Searcher, raw: &str) -> u128 {
    let mut max = 0_u128;
    for _ in 0..10 {
        let started = std::time::Instant::now();
        let response = searcher.search(q(raw)).await.unwrap();
        max = max.max(started.elapsed().as_millis());
        assert_eq!(
            response.coverage.is_empty(),
            !raw.contains('@'),
            "{raw} measured a path that is not the one it is named for"
        );
    }
    max
}

/// **A source the user turned off leaves the corpus, so it gets no verdict**
/// (issue #202, overturning #200's premise).
///
/// #200 reasoned from "its rows are still searchable" to "it still owes a
/// verdict". Björn ruled the antecedent away: a disabled source is invisible to
/// every reader, and migration `0012` put that filter in `sync.live_item`. So
/// the conclusion inverts — a verdict here would explain an absence authorship
/// had nothing to do with, exactly like verdicting a source the kind scope
/// excluded.
///
/// The first assertion is the ruling itself and is what this test is really
/// about; without it the second would pass for the wrong reason, since a source
/// contributing no rows is omitted by the existing rule either way.
#[tokio::test]
async fn a_disabled_sources_rows_leave_the_corpus_so_it_gets_no_verdict() {
    let pool = pool().await;
    let t = token("disabled");
    let jira = format!("jira-{t}");
    let teamcity = format!("tc-{t}");
    seed_source(&pool, &jira, "jira", "Jira", None).await;
    seed_source(&pool, &teamcity, "teamcity", "Buildserver", None).await;
    seed_item(
        &pool,
        &format!("{jira}:PAY-1"),
        "ticket",
        &jira,
        &format!("{t} ledger"),
        Some("jonas.k"),
    )
    .await;
    seed_item(
        &pool,
        &format!("{teamcity}:99"),
        "build",
        &teamcity,
        &format!("{t} deploy"),
        None,
    )
    .await;
    let s = searcher(&pool);

    // Before: enabled, mirrored, and therefore verdicted -- so the change below
    // is the disabling and nothing else.
    let before = s.search(q(&t)).await.unwrap();
    assert!(
        before
            .groups
            .iter()
            .flat_map(|group| &group.hits)
            .any(|hit| hit.row.source_id == teamcity),
        "the fixture never had the build in the corpus: {:?}",
        before.groups
    );

    sqlx::query("update knobas.source_config set enabled = false where id = $1")
        .bind(&teamcity)
        .execute(&pool)
        .await
        .unwrap();

    // The ruling: its rows leave every reader, search included.
    let plain = s.search(q(&t)).await.unwrap();
    assert!(
        plain
            .groups
            .iter()
            .flat_map(|group| &group.hits)
            .all(|hit| hit.row.source_id != teamcity),
        "a disabled source's rows are still searchable: {:?}",
        plain.groups
    );

    // And therefore no verdict: it is absent from the results because it is
    // off, not because it cannot answer an author query.
    let authored = s
        .search(q(&format!("{t} author:nobody.at.all")))
        .await
        .unwrap();
    assert_eq!(
        answer_for(&authored, &teamcity),
        None,
        "a source the user turned off was verdicted, explaining the wrong absence"
    );
    // The enabled one still is, so this is not a blanket silencing.
    assert_eq!(answer_for(&authored, &jira), Some(FilterAnswer::Answered));
}

/// The grammar still cannot name a source the user turned off.
///
/// The other half of #200, unchanged by #202: `source:` / `in:` read the
/// **enabled** sources, and since #202 `coverage::in_scope` does too -- the
/// same answer to what are still different questions. A disabled source
/// resolving again would put it back in the chip row and let a query narrow to
/// a source the sources list no longer offers.
#[tokio::test]
async fn a_disabled_source_is_still_unnameable_by_the_grammar() {
    let pool = pool().await;
    let t = token("unnameable");
    let source = format!("gitea-{t}");
    seed_source(&pool, &source, "gitea", "Gitea", None).await;
    seed_item(
        &pool,
        &format!("{source}:11"),
        "pr",
        &source,
        &format!("{t} backoff"),
        Some("mara.lindqvist"),
    )
    .await;
    sqlx::query("update knobas.source_config set enabled = false where id = $1")
        .bind(&source)
        .execute(&pool)
        .await
        .unwrap();

    let response = searcher(&pool)
        .search(q(&format!("{t} source:{source}")))
        .await
        .unwrap();

    assert!(
        response
            .interpreted
            .unknown_tokens
            .iter()
            .any(|token| token == &format!("source:{source}")),
        "a disabled source became nameable again: {:?}",
        response.interpreted
    );
    assert!(
        response.interpreted.filters.sources.is_empty(),
        "a disabled source resolved into the chip row: {:?}",
        response.interpreted.filters
    );
}
