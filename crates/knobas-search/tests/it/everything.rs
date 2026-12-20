//! *Everything* (#2431, spec #2419): with `titles` off every hit carries the
//! excerpts where the words appear, each with its place -- a page's section,
//! a comment's author, a run log's line -- and a pipeline whose latest log
//! holds the words is a hit. With `titles` on a hit carries none.

use chrono::{DateTime, TimeZone, Utc};
use knobas_core::payload::StateChip;
use knobas_core::tone::Tone;
use knobas_search::{Excerpt, SearchFilters, SearchHit, SearchQuery, SearchResponse, Searcher};

async fn pool() -> sqlx::PgPool {
    let pool = knobas_db::test_util::test_pool().await;
    knobas_db::migrate::run(&pool).await.unwrap();
    for (id, kind) in [
        ("teamcity", "teamcity"),
        ("jira", "jira"),
        ("confluence", "confluence"),
    ] {
        sqlx::query(
            "insert into knobas.source_config (id, kind, display_name, base_url, auth_kind)
             values ($1, $2, $2, 'http://x', 'Pat')
             on conflict (id) do update set kind = excluded.kind, enabled = true",
        )
        .bind(id)
        .bind(kind)
        .execute(&pool)
        .await
        .unwrap();
    }
    pool
}

async fn searcher(pool: &sqlx::PgPool) -> Searcher {
    Searcher::declaring(
        pool.clone(),
        [
            knobas_source_teamcity::descriptor_template(),
            knobas_source_jira::descriptor_template(),
            knobas_source_confluence::descriptor_template(),
        ],
    )
    .await
    .unwrap()
}

/// A word no other row holds, in letters only, so it lexes as one word.
fn token() -> String {
    let hex = uuid::Uuid::new_v4().simple().to_string();
    let letters: String = hex[..12]
        .chars()
        .map(|c| match c.to_digit(16) {
            Some(n) => char::from(b'g' + u8::try_from(n).unwrap()),
            None => c,
        })
        .collect();
    format!("ev{letters}")
}

/// The instant these tests call now: fixed, so no test reads the clock.
fn at() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 11, 1, 12, 0, 0).unwrap()
}

async fn search(pool: &sqlx::PgPool, raw: &str, titles: bool) -> SearchResponse {
    searcher(pool)
        .await
        .search(SearchQuery {
            titles,
            raw: raw.to_owned(),
            limit: 50,
            filters: SearchFilters::default(),
        })
        .await
        .unwrap()
}

fn all_hits(response: &SearchResponse) -> Vec<&SearchHit> {
    response.groups.iter().flat_map(|g| &g.hits).collect()
}

fn the_hit<'a>(response: &'a SearchResponse, id: &str) -> &'a SearchHit {
    all_hits(response)
        .into_iter()
        .find(|hit| hit.row.entity_id == id)
        .unwrap_or_else(|| panic!("no hit {id} in {response:#?}"))
}

/// Each excerpt as `(place, the whole text, the marked words)`.
fn read(excerpts: &[Excerpt]) -> Vec<(Option<String>, String, Vec<String>)> {
    excerpts
        .iter()
        .map(|e| {
            (
                e.place.clone(),
                e.segments.iter().map(|s| s.text.as_str()).collect(),
                e.segments
                    .iter()
                    .filter(|s| s.hit)
                    .map(|s| s.text.clone())
                    .collect(),
            )
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
async fn item(
    pool: &sqlx::PgPool,
    source: &str,
    kind: &str,
    key: &str,
    title: &str,
    body: &str,
    payload: serde_json::Value,
    at: DateTime<Utc>,
) -> String {
    let id = format!("{source}:{key}");
    sqlx::query("insert into knobas.entity (id, kind, title) values ($1,$2,$3)")
        .bind(&id)
        .bind(kind)
        .bind(title)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "insert into sync.item (entity_id, source_id, kind, title, body_text, payload,
                                item_updated_at, synced_at)
         values ($1,$2,$3,$4,$5,$6,$7,$7)",
    )
    .bind(&id)
    .bind(source)
    .bind(kind)
    .bind(title)
    .bind(body)
    .bind(payload)
    .bind(at)
    .execute(pool)
    .await
    .unwrap();
    id
}

/// A TeamCity configuration `<t>_Deploy` named `name`, with one failed run
/// that finished an hour ago. Answers the configuration's and the run's id.
async fn pipeline(pool: &sqlx::PgPool, t: &str, name: &str) -> (String, String) {
    let at = at();
    let config = format!("{t}_Deploy");
    let id = item(
        pool,
        "teamcity",
        "build_config",
        &config,
        name,
        "",
        serde_json::json!({
            "id": config, "name": name,
            "projectId": "Payouts", "projectName": "Payouts",
            "projectPath": [{ "id": "Root", "name": "Root" }, { "id": "Payouts", "name": "Payouts" }],
        }),
        at,
    )
    .await;
    let run = item(
        pool,
        "teamcity",
        "build",
        &format!("{t}9"),
        &format!("{name} #9"),
        "",
        serde_json::json!({
            "buildTypeId": config, "number": "9", "state": "finished", "status": "FAILURE",
            "finishDate": "20261102T100000+0000",
            "buildType": { "id": config, "name": name, "projectId": "Payouts" },
        }),
        at - chrono::Duration::hours(1),
    )
    .await;
    (id, run)
}

async fn log(pool: &sqlx::PgPool, pipeline: &str, run: &str, first_line: i64, body: &str) {
    sqlx::query(
        "insert into sync.pipeline_log (pipeline_id, run_id, first_line, body)
         values ($1, $2, $3, $4)",
    )
    .bind(pipeline)
    .bind(run)
    .bind(first_line)
    .bind(body)
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn a_word_only_in_a_run_log_answers_the_pipeline_coloured_by_its_last_run() {
    let pool = pool().await;
    searcher(&pool).await;
    let t = token();
    let (id, run) = pipeline(&pool, &t, "Deploy payouts").await;
    log(
        &pool,
        &id,
        &run,
        381,
        &format!("Step 3/4: tests\nconnection refused {t} at 10:02\nBuild failed"),
    )
    .await;

    let response = search(&pool, &t, false).await;
    let hits = all_hits(&response);
    assert_eq!(hits.len(), 1, "{response:#?}");
    let hit = hits[0];
    assert_eq!(
        (hit.row.kind.as_str(), hit.row.entity_id.as_str()),
        ("pipeline", id.as_str())
    );
    assert_eq!(hit.row.path.as_deref(), Some("Root › Payouts"));
    assert_eq!(
        hit.row.state,
        Some(StateChip {
            text: "FAILURE".to_owned(),
            tone: Some(Tone::Err)
        })
    );
    assert_eq!(
        read(&hit.excerpts),
        vec![(
            Some("Log line 382".to_owned()),
            format!("connection refused {t} at 10:02"),
            vec![t.clone()]
        )]
    );

    // Titles reads what is on screen, and a log is not.
    assert!(all_hits(&search(&pool, &t, true).await).is_empty());
}

/// A browse, a filter and no word, draws and counts a pipeline with a stored run
/// log once (#3166): its own row is the hit, and there is no word its log could
/// hold.
#[tokio::test]
async fn a_browse_counts_a_pipeline_with_a_run_log_once() {
    let pool = pool().await;
    searcher(&pool).await;
    let t = token();
    let name = format!("deploy-{t}");
    let (id, run) = pipeline(&pool, &t, &name).await;
    log(&pool, &id, &run, 1, "Step 1/1: ledger posted").await;

    for raw in [
        format!("name:{name}"),
        format!("type:pipeline name:{name}"),
        format!("in:teamcity name:{name}"),
    ] {
        for titles in [false, true] {
            let response = search(&pool, &raw, titles).await;
            let drawn: Vec<&str> = all_hits(&response)
                .iter()
                .map(|hit| hit.row.entity_id.as_str())
                .collect();
            assert_eq!(drawn, [id.as_str()], "{raw}, titles {titles}");
            assert_eq!(response.total, 1, "{raw}, titles {titles}");
        }
    }
}

// -- Settings › Search (the everything-search decisions, 2026-11-20, D13) --

async fn search_with(
    pool: &sqlx::PgPool,
    raw: &str,
    titles: bool,
    matches: knobas_search::EverythingMatches,
) -> SearchResponse {
    searcher(pool)
        .await
        .with_everything(matches)
        .search(SearchQuery {
            titles,
            raw: raw.to_owned(),
            limit: 50,
            filters: SearchFilters::default(),
        })
        .await
        .unwrap()
}

fn holds(response: &SearchResponse, id: &str) -> bool {
    all_hits(response).iter().any(|hit| hit.row.entity_id == id)
}

/// A cleared box leaves its kind to its names: a word only its text holds
/// finds nothing, a word its title holds still finds the row, and with the
/// box set again the text answers at once. *Titles* is the same whatever is
/// set.
#[tokio::test]
async fn a_cleared_box_leaves_a_ticket_or_a_page_to_its_names() {
    let pool = pool().await;
    searcher(&pool).await;
    let body = token();
    let named = token();
    let key = token();
    let ticket = item(
        &pool,
        "jira",
        "ticket",
        &format!("{}-1", key.to_uppercase()),
        &format!("Payout {named}"),
        &format!(
            "Payout {named}\n\nThe batch fails.\n\u{1f}Priya\nThe {body} cap holds for {named}."
        ),
        serde_json::json!({}),
        at(),
    )
    .await;
    let page = item(
        &pool,
        "confluence",
        "page",
        &format!("{key}-page"),
        &format!("Runbook {named}"),
        &format!("Runbook {named}\n\u{1e}Backoff\nWait for the {body} window."),
        serde_json::json!({}),
        at(),
    )
    .await;
    let all = knobas_search::EverythingMatches::default();
    assert!(holds(&search_with(&pool, &body, false, all).await, &ticket));
    assert!(holds(&search_with(&pool, &body, false, all).await, &page));

    let no_tickets = knobas_search::EverythingMatches {
        ticket_text: false,
        ..all
    };
    let found = search_with(&pool, &body, false, no_tickets).await;
    assert!(!holds(&found, &ticket), "{found:#?}");
    assert!(holds(&found, &page), "the page's box is still set");
    let by_name = search_with(&pool, &named, false, no_tickets).await;
    assert!(holds(&by_name, &ticket));
    // Matched by its name alone: nothing of its text is quoted, though a
    // comment says the word too.
    assert!(the_hit(&by_name, &ticket).excerpts.is_empty());
    assert!(
        !the_hit(&search_with(&pool, &named, false, all).await, &ticket)
            .excerpts
            .is_empty()
    );

    let no_pages = knobas_search::EverythingMatches {
        page_text: false,
        ..all
    };
    let found = search_with(&pool, &body, false, no_pages).await;
    assert!(!holds(&found, &page), "{found:#?}");
    assert!(holds(&found, &ticket));
    assert!(holds(
        &search_with(&pool, &named, false, no_pages).await,
        &page
    ));

    // *Titles* matches names and keys whatever is set.
    let none = knobas_search::EverythingMatches {
        ticket_text: false,
        pr_text: false,
        page_text: false,
        build_logs: false,
        file_names: false,
        file_text: false,
    };
    let titled = search_with(&pool, &named, true, none).await;
    assert!(holds(&titled, &ticket) && holds(&titled, &page));
}
