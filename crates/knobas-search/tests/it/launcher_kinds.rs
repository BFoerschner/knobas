//! The launcher's own kinds (#2422, spec #2419), against a real PostgreSQL:
//! a saved ticket view is kind `view` and a link set kind `set`, each found
//! by what it is called and what it holds, with the path line the row's key
//! cell reads; a build configuration is kind `pipeline` behind `#b`, coloured
//! by its newest run; and a run, a commit and a Jira board's mirror row are
//! in neither the answer nor the board's newest rows, whatever the query.
//!
//! The mirror rows are shaped the way the TeamCity, Gitea and Jira adapters
//! store them, under those adapters' own descriptors. This module has a
//! database of its own (`knobas_db::test_util` keys it by file); every row
//! carries a fresh token.

use chrono::{DateTime, TimeZone, Utc};
use knobas_core::payload::StateChip;
use knobas_core::tone::Tone;
use knobas_search::{FilterAnswer, SearchFilters, SearchQuery, SearchResponse, Searcher};

async fn pool() -> sqlx::PgPool {
    let pool = knobas_db::test_util::test_pool().await;
    knobas_db::migrate::run(&pool).await.unwrap();
    for (id, kind) in [
        ("gitea", "gitea"),
        ("teamcity", "teamcity"),
        ("jira", "jira"),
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
            knobas_source_gitea::descriptor_template(),
            knobas_source_teamcity::descriptor_template(),
            knobas_source_jira::descriptor_template(),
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
    format!("lk{letters}")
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

/// Each hit as `(kind, entity id, path)`, in the answer's order.
fn hits(response: &SearchResponse) -> Vec<(String, String, Option<String>)> {
    response
        .groups
        .iter()
        .flat_map(|group| &group.hits)
        .map(|hit| {
            (
                hit.row.kind.clone(),
                hit.row.entity_id.clone(),
                hit.row.path.clone(),
            )
        })
        .collect()
}

fn ids(response: &SearchResponse) -> Vec<String> {
    hits(response).into_iter().map(|(_, id, _)| id).collect()
}

async fn view(pool: &sqlx::PgPool, id: &str, name: &str, group: &str, query: &str) {
    sqlx::query(
        "insert into knobas.ticket_view (id, name, view_group, position, query)
         values ($1, $2, $3, 0, $4)",
    )
    .bind(id)
    .bind(name)
    .bind(group)
    .bind(query)
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn a_view_is_found_by_its_name_its_group_and_its_conditions() {
    let pool = pool().await;
    let t = token();
    let id = format!("{t}-board");
    view(
        &pool,
        &id,
        &format!("Payouts {t}name"),
        &format!("Team {t}group"),
        &format!("#t status:open {t}cond"),
    )
    .await;

    for word in ["name", "group", "cond"] {
        let response = search(&pool, &format!("{t}{word}"), false).await;
        assert_eq!(
            hits(&response),
            vec![(
                "view".to_owned(),
                id.clone(),
                Some(format!("Team {t}group · #t status:open {t}cond"))
            )],
            "searching its {word}"
        );
    }
    let group = &search(&pool, &format!("{t}name"), false).await.groups[0];
    assert_eq!(
        (
            group.label.as_str(),
            group.plural.as_str(),
            group.monogram.as_str()
        ),
        ("Ticket view", "Ticket views", "VW")
    );
}

/// The instant these tests call now: fixed, so no test reads the clock.
fn at() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 11, 1, 12, 0, 0).unwrap()
}

/// A mirrored row: an entity and its live item.
async fn item(
    pool: &sqlx::PgPool,
    source: &str,
    kind: &str,
    key: &str,
    title: &str,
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
         values ($1,$2,$3,$4,'',$5,$6,$6)",
    )
    .bind(&id)
    .bind(source)
    .bind(kind)
    .bind(title)
    .bind(payload)
    .bind(at)
    .execute(pool)
    .await
    .unwrap();
    id
}

/// A TeamCity configuration `<t>_Deploy` under *Root › Payouts*, with an
/// older passing run and a newer failing one, the way the adapter stores
/// them. Answers with the configuration's and the two runs' ids.
async fn pipeline(pool: &sqlx::PgPool, t: &str, at: DateTime<Utc>) -> (String, [String; 2]) {
    let config = format!("{t}_Deploy");
    let id = item(
        pool,
        "teamcity",
        "build_config",
        &config,
        &format!("Deploy {t}"),
        serde_json::json!({
            "id": config, "name": format!("Deploy {t}"),
            "projectId": "Payouts", "projectName": "Payouts",
            "projectPath": [{ "id": "Root", "name": "Root" }, { "id": "Payouts", "name": "Payouts" }],
        }),
        at,
    )
    .await;
    let run = |n: i64, status: &str| {
        serde_json::json!({
            "buildTypeId": config, "number": n.to_string(), "state": "finished", "status": status,
            "buildType": { "id": config, "name": format!("Deploy {t}"), "projectId": "Payouts" },
        })
    };
    let older = item(
        pool,
        "teamcity",
        "build",
        &format!("{t}1"),
        &format!("Deploy {t} #1"),
        run(1, "SUCCESS"),
        at - chrono::Duration::hours(2),
    )
    .await;
    let newer = item(
        pool,
        "teamcity",
        "build",
        &format!("{t}2"),
        &format!("Deploy {t} #2"),
        run(2, "FAILURE"),
        at - chrono::Duration::hours(1),
    )
    .await;
    (id, [older, newer])
}

#[tokio::test]
async fn hash_b_answers_a_configuration_as_a_pipeline_coloured_by_its_newest_run() {
    let pool = pool().await;
    searcher(&pool).await;
    let t = token();
    let (id, _) = pipeline(&pool, &t, at()).await;

    let response = search(&pool, &format!("#b {t}"), false).await;
    assert_eq!(
        hits(&response),
        vec![("pipeline".to_owned(), id, Some("Root › Payouts".to_owned()))]
    );
    let group = &response.groups[0];
    assert_eq!(
        (
            group.label.as_str(),
            group.plural.as_str(),
            group.monogram.as_str()
        ),
        ("Pipeline", "Pipelines", "PL")
    );
    assert_eq!(
        group.hits[0].row.state,
        Some(StateChip {
            text: "FAILURE".to_owned(),
            tone: Some(Tone::Err)
        })
    );
}

#[tokio::test]
async fn combined_letters_answer_tickets_and_pipelines() {
    let pool = pool().await;
    searcher(&pool).await;
    let t = token();
    let (config, _) = pipeline(&pool, &t, at()).await;
    let ticket = item(
        &pool,
        "jira",
        "ticket",
        &format!("{t}-9"),
        &format!("Fix {t}"),
        serde_json::json!({}),
        at(),
    )
    .await;
    for raw in [format!("#t #b {t}"), format!("#tb {t}")] {
        let response = search(&pool, &raw, false).await;
        let mut got: Vec<(String, String)> = hits(&response)
            .into_iter()
            .map(|(kind, id, _)| (kind, id))
            .collect();
        got.sort();
        assert_eq!(
            got,
            vec![
                ("pipeline".to_owned(), config.clone()),
                ("ticket".to_owned(), ticket.clone())
            ],
            "{raw}"
        );
    }
}

/// A run, a commit and a Jira board's mirror row, each holding the word,
/// beside the configuration and a ticket that hold it too.
async fn everything(pool: &sqlx::PgPool, t: &str, at: DateTime<Utc>) -> (Vec<String>, Vec<String>) {
    let (config, runs) = pipeline(pool, t, at).await;
    let ticket = item(
        pool,
        "jira",
        "ticket",
        &format!("{t}-1"),
        &format!("Fix {t}"),
        serde_json::json!({}),
        at,
    )
    .await;
    let commit = item(
        pool,
        "gitea",
        "commit",
        &format!("tidewater/payout-service@{t}"),
        &format!("Bump {t}"),
        serde_json::json!({}),
        at,
    )
    .await;
    let board = item(
        pool,
        "jira",
        "jira_view",
        &format!("board-{t}"),
        &format!("Board {t}"),
        serde_json::json!({}),
        at,
    )
    .await;
    let [older, newer] = runs;
    (vec![config, ticket], vec![older, newer, commit, board])
}

#[tokio::test]
async fn runs_commits_and_jira_boards_are_in_no_answer_whatever_the_query() {
    let pool = pool().await;
    searcher(&pool).await;
    let t = token();
    let (kept, left_out) = everything(&pool, &t, at()).await;

    let mut found = ids(&search(&pool, &t, false).await);
    found.sort();
    let mut want = kept.clone();
    want.sort();
    assert_eq!(found, want);
    for raw in [
        format!("kind:build {t}"),
        format!("kind:commit {t}"),
        format!("kind:jira_view {t}"),
        format!("Deploy {t} #2"),
    ] {
        let found = ids(&search(&pool, &raw, false).await);
        assert!(
            found.iter().all(|id| !left_out.contains(id)),
            "{raw} answered {found:?}"
        );
    }
}

/// A saved list counts what applying its text answers (#2422 with #2423):
/// `#b` counts the configuration as the pipeline it is, and the word alone
/// counts neither of its runs.
#[tokio::test]
async fn a_saved_lists_count_is_the_answer_its_text_applies() {
    let pool = pool().await;
    let searcher = searcher(&pool).await;
    let t = token();
    pipeline(&pool, &t, at()).await;

    let pipelines = searcher
        .save_list(&format!("Pipelines {t}"), &format!("#b {t}"))
        .await
        .unwrap();
    assert_eq!(pipelines.count, 1, "{pipelines:?}");
    let word = searcher.save_list(&format!("Word {t}"), &t).await.unwrap();
    assert_eq!(word.count, 1, "{word:?}");
}

/// A commit of a repository the mirror does not hold, the shape Gitea stores:
/// the name it declares is known, and nothing else sits beneath it.
async fn lone_commit(pool: &sqlx::PgPool, t: &str, name: &str) {
    let full = format!("o{t}/{name}");
    item(
        pool,
        "gitea",
        "commit",
        &format!("{full}@{t}"),
        &format!("Bump {t}"),
        serde_json::json!({ "sha": t, "repository": { "full_name": full, "name": name } }),
        at(),
    )
    .await;
}

/// #2488: the name is known, so it is no unknown token, and the coverage cannot
/// say why the answer is empty: the source holding the commit has no row if it
/// holds only commits and `Answered` if it holds more, never `NoValues`. The
/// left-out token is what says why.
#[tokio::test]
async fn under_a_name_only_left_out_kinds_declare_says_so() {
    let pool = pool().await;
    let t = token();
    let name = format!("unmirrored-{t}");
    lone_commit(&pool, &t, &name).await;

    let token = format!("under:{name}");
    for raw in [
        token.clone(),
        format!("{token} {t}"),
        format!("{token} nothing{t}"),
    ] {
        let answer = search(&pool, &raw, false).await;
        assert_eq!(answer.total, 0, "{raw}");
        assert_eq!(
            answer.interpreted.left_out_tokens,
            [token.as_str()],
            "{raw}"
        );
        assert!(answer.interpreted.unknown_tokens.is_empty(), "{raw}");
        let holder_says_no_values = answer
            .coverage
            .iter()
            .flat_map(|c| &c.sources)
            .any(|s| s.source_id == "gitea" && s.answer == FilterAnswer::NoValues);
        assert!(!holder_says_no_values, "{raw}: {:?}", answer.coverage);
    }
}

/// A group and the `kind:` value list carry the words the kind's adapter
/// declares, not words made from its id (#2931): `process` derives to
/// *Processs*.
#[tokio::test]
async fn a_kind_is_named_with_the_words_its_adapter_declares() {
    let pool = pool().await;
    let t = token();
    item(
        &pool,
        "gitea",
        "process",
        &t,
        &format!("Saddles {t}"),
        serde_json::json!({}),
        at(),
    )
    .await;
    let mut adapter = knobas_source_gitea::descriptor_template();
    adapter.entity_kinds[0].id = "process".to_owned();
    adapter.entity_kinds[0].label = "Process step".to_owned();
    adapter.entity_kinds[0].plural = "Processes".to_owned();
    adapter.entity_kinds[0].monogram = "PX".to_owned();
    // Not `declaring`, which would store this one adapter's declarations in the
    // database the other tests here share.
    let searcher = Searcher::new(pool.clone()).with_payload_paths([adapter]);

    let answer = searcher
        .search(SearchQuery {
            titles: false,
            raw: t,
            limit: 50,
            filters: SearchFilters::default(),
        })
        .await
        .unwrap();
    let words: Vec<_> = answer
        .groups
        .iter()
        .map(|g| (g.label.as_str(), g.plural.as_str(), g.monogram.as_str()))
        .collect();
    assert_eq!(words, [("Process step", "Processes", "PX")]);

    let offered = searcher.filter_suggestions("").await.unwrap().kinds;
    let process = offered.iter().find(|k| k.kind == "process").unwrap();
    assert_eq!(process.label, "Process step");
}
