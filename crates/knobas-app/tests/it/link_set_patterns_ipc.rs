//! Link-set patterns (#868, R-7.2, R-7.7) and the member rows the editor
//! draws (#1008), through the link-set commands and the job's read, over the
//! embedded PostgreSQL with the declarations the compiled-in adapters make
//! (`Registry::for_process`) for a Jira, a TeamCity, a Confluence, an Uptime Kuma
//! and a Gitea source.
//!
//! This file's database is its own (#572); each test makes keys and project
//! names nothing else holds.

use knobas_app::IpcErrorCode;
use knobas_app::link_sets::{self, LinkSetDraft, LinkSetMember, LinkSetPattern, LinkSetRule};
use knobas_app::sources::Registry;
use knobas_core::reach::{self, Origin};
use sqlx::PgPool;
use std::collections::BTreeSet;

async fn pool() -> PgPool {
    let pool = knobas_db::test_util::test_pool().await;
    knobas_db::migrate::run(&pool).await.unwrap();
    for (id, kind) in [
        ("jira", "jira"),
        ("tc", "teamcity"),
        ("wiki", "confluence"),
        ("kuma", "kuma"),
        ("git", "gitea"),
    ] {
        sqlx::query(
            "insert into knobas.source_config (id, kind, display_name, base_url, auth_kind, config)
             values ($1, $2, $1, 'http://x.example', 'Pat', '{}')
             on conflict (id) do update set kind = excluded.kind, enabled = true",
        )
        .bind(id)
        .bind(kind)
        .execute(&pool)
        .await
        .unwrap();
    }
    knobas_app::commands::search::searcher(&pool, &Registry::for_process())
        .await
        .unwrap();
    pool
}

/// A tag nothing else in this database holds, letters only.
fn tag() -> String {
    uuid::Uuid::new_v4()
        .simple()
        .to_string()
        .chars()
        .filter(char::is_ascii_hexdigit)
        .take(6)
        .map(|c| char::from(b'A' + (c.to_digit(16).unwrap() as u8)))
        .collect()
}

/// One live mirror item and its entity row.
async fn mirrored(
    pool: &PgPool,
    source: &str,
    kind: &str,
    key: &str,
    title: &str,
    payload: serde_json::Value,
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
        "insert into sync.item (entity_id, source_id, kind, title, body_text, payload, item_updated_at)
         values ($1,$2,$3,$4,'',$5, now())",
    )
    .bind(&id)
    .bind(source)
    .bind(kind)
    .bind(title)
    .bind(payload)
    .execute(pool)
    .await
    .unwrap();
    id
}

/// A TeamCity configuration in `project`, as the adapter mirrors one.
async fn pipeline(pool: &PgPool, project: &str, id: &str) -> String {
    mirrored(
        pool,
        "tc",
        "build_config",
        id,
        &format!("{project} / {id}"),
        serde_json::json!({
            "id": id, "name": id, "projectId": project, "projectName": project,
            "projectPath": [{ "name": "Root" }, { "name": project }],
        }),
    )
    .await
}

/// A Confluence page in `space` under the ancestor titles `ancestors`.
async fn page(pool: &PgPool, space: &str, id: &str, title: &str, ancestors: &[&str]) -> String {
    let ancestors: Vec<_> = ancestors
        .iter()
        .map(|t| serde_json::json!({ "title": t }))
        .collect();
    mirrored(
        pool,
        "wiki",
        "page",
        id,
        title,
        serde_json::json!({
            "id": id, "title": title, "space": { "key": space, "name": space },
            "ancestors": ancestors,
        }),
    )
    .await
}

/// A Jira ticket of its own project, for a `manual` rule.
async fn ticket(pool: &PgPool) -> String {
    let key = format!("{}-1", tag());
    let project = key.trim_end_matches("-1").to_owned();
    mirrored(
        pool,
        "jira",
        "ticket",
        &key,
        &key,
        serde_json::json!({ "key": key, "fields": { "project": { "key": project } } }),
    )
    .await
}

fn pattern(kind: &str, query: &str) -> LinkSetPattern {
    LinkSetPattern {
        kind: kind.to_owned(),
        query: query.to_owned(),
    }
}

fn draft(
    name: &str,
    members: Vec<LinkSetMember>,
    patterns: Vec<LinkSetPattern>,
    on: &str,
) -> LinkSetDraft {
    LinkSetDraft {
        id: None,
        name: name.to_owned(),
        description: String::new(),
        members,
        patterns,
        rules: vec![LinkSetRule {
            kind: "manual".to_owned(),
            value: on.to_owned(),
        }],
    }
}

/// What `ticket` reaches through link sets.
async fn from_sets(pool: &PgPool, ticket: &str) -> BTreeSet<String> {
    reach::reach(pool, ticket)
        .await
        .unwrap()
        .into_iter()
        .filter(|row| matches!(row.origin, Origin::LinkSet { .. }))
        .map(|row| row.entity_id)
        .collect()
}

fn ids(list: &[&str]) -> BTreeSet<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

/// R-7.2: "a pattern ... picks up new items as they appear". The set's
/// pattern brings the project's matching pipelines onto the job and not the
/// rest, and a pipeline that syncs afterwards is on the job's next read with
/// no edit to the set.
#[tokio::test]
async fn a_pattern_brings_what_it_matches_and_a_new_match_without_a_set_edit() {
    let pool = pool().await;
    let p = format!("Payouts{}", tag());
    let build = pipeline(&pool, &p, &format!("{p}_Payout_Build")).await;
    let deploy = pipeline(&pool, &p, &format!("{p}_Payout_Deploy")).await;
    let _dashboard = pipeline(&pool, &p, &format!("{p}_Dashboard")).await;
    let _elsewhere = pipeline(&pool, &format!("Other{}", tag()), &format!("{p}_Payout_X")).await;
    let job = ticket(&pool).await;

    link_sets::save(
        &pool,
        &Registry::for_process(),
        draft(
            "Payout stack",
            vec![],
            vec![pattern("pipeline", &format!("project:{p} name:*_payout_*"))],
            &job,
        ),
    )
    .await
    .unwrap();
    assert_eq!(from_sets(&pool, &job).await, ids(&[&build, &deploy]));

    let later = pipeline(&pool, &p, &format!("{p}_Payout_Smoke")).await;
    assert_eq!(
        from_sets(&pool, &job).await,
        ids(&[&build, &deploy, &later])
    );
}

/// R-7.7's page pattern: a space, and a parent page or the whole space.
#[tokio::test]
async fn a_page_pattern_is_a_space_and_a_parent_page() {
    let pool = pool().await;
    let space = format!("OPS{}", tag());
    let runbooks = page(&pool, &space, &format!("{space}1"), "Runbooks", &[]).await;
    let restart = page(
        &pool,
        &space,
        &format!("{space}2"),
        "Restart",
        &["Runbooks"],
    )
    .await;
    let deep = page(
        &pool,
        &space,
        &format!("{space}3"),
        "Deep",
        &["Runbooks", "Restart"],
    )
    .await;
    let other = page(&pool, &space, &format!("{space}4"), "Onboarding", &[]).await;
    let _else = page(
        &pool,
        &format!("X{space}"),
        &format!("{space}5"),
        "Elsewhere",
        &["Runbooks"],
    )
    .await;
    let job = ticket(&pool).await;
    let whole = ticket(&pool).await;

    link_sets::save(
        &pool,
        &Registry::for_process(),
        draft(
            "Runbooks",
            vec![],
            vec![pattern("page", &format!("project:{space} under:Runbooks"))],
            &job,
        ),
    )
    .await
    .unwrap();
    link_sets::save(
        &pool,
        &Registry::for_process(),
        draft(
            "Space",
            vec![],
            vec![pattern("page", &format!("project:{space}"))],
            &whole,
        ),
    )
    .await
    .unwrap();
    assert_eq!(
        from_sets(&pool, &job).await,
        ids(&[&runbooks, &restart, &deep])
    );
    assert_eq!(
        from_sets(&pool, &whole).await,
        ids(&[&runbooks, &restart, &deep, &other])
    );
}

/// A TeamCity configuration in a subproject: `chain` is the projects from
/// below `_Root` down to its own, `(id, name)`, as the adapter writes
/// `projectPath` (#849).
async fn nested_pipeline(pool: &PgPool, chain: &[(String, String)], id: &str) -> String {
    let (own_id, own_name) = chain.last().unwrap();
    let path: Vec<_> = chain
        .iter()
        .map(|(id, name)| serde_json::json!({ "id": id, "name": name }))
        .collect();
    mirrored(
        pool,
        "tc",
        "build_config",
        id,
        &format!("{own_name} / {id}"),
        serde_json::json!({
            "id": id, "name": id, "projectId": own_id, "projectName": own_name,
            "projectPath": path,
        }),
    )
    .await
}

/// #1019: a pipeline pattern naming a parent project takes the configurations
/// of its subprojects ("Payout_* under TeamCity project Payments" in
/// prototype-6), by the project's id or its name, on the job, in the editor's
/// count, in the dialog's preview and in the launcher; and the dialog offers
/// each project of the chain with its path.
#[tokio::test]
async fn a_pipeline_pattern_naming_a_parent_project_takes_its_subprojects() {
    let pool = pool().await;
    let t = tag();
    let top = (format!("Pay{t}"), format!("Payments{t}"));
    let payouts = (format!("Pay{t}_Payouts"), "Payouts".to_owned());
    let psp = (format!("Pay{t}_Psp"), "PSP client".to_owned());
    let chain = |sub: &(String, String)| {
        [
            (top.0.clone(), top.1.clone()),
            (sub.0.clone(), sub.1.clone()),
        ]
    };
    let build = nested_pipeline(&pool, &chain(&payouts), &format!("{t}_Payout_Build")).await;
    let client = nested_pipeline(&pool, &chain(&psp), &format!("{t}_Payout_Client")).await;
    let _dashboard = nested_pipeline(&pool, &chain(&payouts), &format!("{t}_Dashboard")).await;
    let _elsewhere = pipeline(&pool, &format!("Other{t}"), &format!("{t}_Payout_X")).await;

    for parent in [&top.0, &top.1] {
        let job = ticket(&pool).await;
        let query = format!("project:\"{parent}\" name:*_payout_*");
        let saved = link_sets::save(
            &pool,
            &Registry::for_process(),
            draft("Payments", vec![], vec![pattern("pipeline", &query)], &job),
        )
        .await
        .unwrap();
        let editor: BTreeSet<String> = saved.set.patterns[0]
            .matches
            .iter()
            .map(|m| m.entity_id.clone())
            .collect();
        assert_eq!(editor, ids(&[&build, &client]), "{query}");
        assert_eq!(saved.set.patterns[0].count, 2, "{query}");
        assert_eq!(from_sets(&pool, &job).await, editor, "{query}");
        let preview = link_sets::preview_pattern(
            &pool,
            &Registry::for_process(),
            &pattern("pipeline", &query),
        )
        .await
        .unwrap();
        assert_eq!(preview.count, 2, "{query}");
        let launcher: BTreeSet<String> =
            knobas_app::commands::search::searcher(&pool, &Registry::for_process())
                .await
                .unwrap()
                .search(knobas_search::SearchQuery {
                    titles: false,
                    raw: query.clone(),
                    limit: 200,
                    filters: knobas_search::SearchFilters::default(),
                })
                .await
                .unwrap()
                .groups
                .iter()
                .flat_map(|g| g.hits.iter().map(|h| h.row.entity_id.clone()))
                .collect();
        assert_eq!(launcher, editor, "{query}");
    }

    // A subproject still takes only its own.
    let job = ticket(&pool).await;
    let saved = link_sets::save(
        &pool,
        &Registry::for_process(),
        draft(
            "Payouts",
            vec![],
            vec![pattern(
                "pipeline",
                &format!("project:{} name:*_payout_*", payouts.0),
            )],
            &job,
        ),
    )
    .await
    .unwrap();
    assert_eq!(saved.set.patterns[0].count, 1);
    assert_eq!(from_sets(&pool, &job).await, ids(&[&build]));

    // The dialog offers the parent, which no configuration sits in directly,
    // and each subproject, each with its chain of names.
    let preview =
        link_sets::preview_pattern(&pool, &Registry::for_process(), &pattern("pipeline", ""))
            .await
            .unwrap();
    let offered = |key: &str| {
        preview
            .projects
            .iter()
            .find(|x| x.source_id == "tc" && x.key == key)
            .map(|x| x.path.clone())
    };
    assert_eq!(offered(&top.0), Some(vec![top.1.clone()]));
    assert_eq!(
        offered(&payouts.0),
        Some(vec![top.1.clone(), "Payouts".to_owned()])
    );
    assert_eq!(
        offered(&psp.0),
        Some(vec![top.1.clone(), "PSP client".to_owned()])
    );
}

/// A pattern is stored only as a filter the grammar reads, for a kind that
/// has patterns (R-7.7: builds and pages); the preview says why instead of
/// failing.
#[tokio::test]
async fn a_pattern_knobas_cannot_read_is_refused() {
    let pool = pool().await;
    let job = ticket(&pool).await;
    for (kind, query) in [
        ("pipeline", "payout"),
        ("pipeline", ""),
        ("pipeline", "name:x status:done"),
        ("repo", "name:x"),
    ] {
        let refused = link_sets::save(
            &pool,
            &Registry::for_process(),
            draft("Bad", vec![], vec![pattern(kind, query)], &job),
        )
        .await
        .unwrap_err();
        assert_eq!(refused.code, IpcErrorCode::Invalid, "{kind} {query:?}");
    }
    let twice = link_sets::save(
        &pool,
        &Registry::for_process(),
        draft(
            "Twice",
            vec![],
            vec![pattern("page", "name:a"), pattern("page", "name:a")],
            &job,
        ),
    )
    .await
    .unwrap_err();
    assert_eq!(twice.code, IpcErrorCode::Invalid);

    let preview = link_sets::preview_pattern(
        &pool,
        &Registry::for_process(),
        &pattern("pipeline", "payout"),
    )
    .await
    .unwrap();
    assert!(preview.refusal.is_some());
    assert!(preview.matches.is_empty());
}

/// #1020: a monitor row draws its type and its state's dot, and a repository
/// row its teams, else its owner, all from what Uptime Kuma and Gitea declare
/// (ADR-0007). The payloads are the adapters' own shapes (`map`).
#[tokio::test]
async fn a_monitor_row_draws_its_type_and_dot_and_a_repository_its_team_or_owner() {
    let pool = pool().await;
    let t = tag();
    async fn monitor(pool: &PgPool, key: String, kind: &str, state: &str) -> String {
        let payload = serde_json::json!({ "id": 1, "name": key, "type": kind, "state": state });
        mirrored(pool, "kuma", "monitor", &key, &key, payload).await
    }
    async fn repo(pool: &PgPool, name: String, teams: serde_json::Value) -> String {
        let payload = serde_json::json!({
            "name": name, "full_name": format!("tidewater/{name}"),
            "owner": { "login": "tidewater" }, "teams": teams,
        });
        mirrored(
            pool,
            "git",
            "repo",
            &format!("tidewater/{name}"),
            &name,
            payload,
        )
        .await
    }
    let up = monitor(&pool, format!("api{t}"), "http", "up").await;
    let down = monitor(&pool, format!("db{t}"), "ping", "down").await;
    let pending = monitor(&pool, format!("dns{t}"), "dns", "pending").await;
    let resting = monitor(&pool, format!("mq{t}"), "port", "maintenance").await;
    let teamed = repo(
        &pool,
        format!("payout-service{t}"),
        serde_json::json!([{ "name": "Payments" }, { "name": "Platform" }]),
    )
    .await;
    let bare = repo(&pool, format!("ledger{t}"), serde_json::json!([])).await;
    let job = ticket(&pool).await;
    let member = |kind: &str, id: &str| LinkSetMember {
        kind: kind.to_owned(),
        entity_id: id.to_owned(),
    };
    let saved = link_sets::save(
        &pool,
        &Registry::for_process(),
        draft(
            "Watched",
            vec![
                member("monitor", &up),
                member("monitor", &down),
                member("monitor", &pending),
                member("monitor", &resting),
                member("repo", &teamed),
                member("repo", &bare),
            ],
            vec![],
            &job,
        ),
    )
    .await
    .unwrap();
    use knobas_core::tone::Tone;
    let view: Vec<_> = saved
        .set
        .members
        .iter()
        .map(|row| {
            (
                row.line.clone(),
                row.state
                    .as_ref()
                    .and_then(|chip| Some((chip.text.clone(), chip.tone?))),
            )
        })
        .collect();
    let line = |s: &str| Some(s.to_owned());
    let dot = |s: &str, tone| Some((s.to_owned(), tone));
    assert_eq!(
        view,
        vec![
            (line("http"), dot("up", Tone::Ok)),
            (line("ping"), dot("down", Tone::Err)),
            (line("dns"), dot("pending", Tone::Info)),
            (line("port"), dot("maintenance", Tone::Muted)),
            (line("Payments, Platform"), None),
            (line("tidewater"), None),
        ]
    );
}

/// #1843: a pattern's `project:` and `under:` hold a value the server and
/// Rust's `to_lowercase` fold differently (`İ`). The pattern is stored as
/// typed and the read folds both sides with `lower()`, so the page and the
/// pipeline are found, and `lower()` leaves a value Rust folded already as it is.
#[tokio::test]
async fn a_pattern_with_a_dotted_capital_i_matches_under_the_servers_fold() {
    let pool = pool().await;
    let t = tag();
    let space = format!("OPS{t}");
    let parent = format!("İstanbul Rollout {t}");
    let child = page(
        &pool,
        &space,
        &format!("{space}1"),
        "Plan",
        &[parent.as_str()],
    )
    .await;
    let project = format!("İstanbul{t}");
    // Its id is not its name and its path does not hold the project, so the
    // read's name branch is the one that has to fold.
    let build = mirrored(
        &pool,
        "tc",
        "build_config",
        &format!("{t}_Build"),
        &format!("{project} / {t}_Build"),
        serde_json::json!({
            "id": format!("{t}_Build"), "name": "Build", "projectId": format!("Ist{t}"),
            "projectName": project, "projectPath": [{ "name": "Root" }],
        }),
    )
    .await;
    // And one found by its project's key alone.
    let keyed_project = format!("İkey{t}");
    let keyed = mirrored(
        &pool,
        "tc",
        "build_config",
        &format!("{t}_Keyed"),
        &format!("Plain / {t}_Keyed"),
        serde_json::json!({
            "id": format!("{t}_Keyed"), "name": "Keyed", "projectId": keyed_project,
            "projectName": format!("Plain{t}"), "projectPath": [{ "name": "Root" }],
        }),
    )
    .await;
    let job = ticket(&pool).await;

    let saved = link_sets::save(
        &pool,
        &Registry::for_process(),
        draft(
            "Istanbul",
            vec![],
            vec![
                pattern("page", &format!(r#"project:{space} under:"{parent}""#)),
                pattern("pipeline", &format!(r#"project:"{project}""#)),
                pattern("pipeline", &format!("project:{keyed_project}")),
            ],
            &job,
        ),
    )
    .await
    .unwrap();
    assert_eq!(from_sets(&pool, &job).await, ids(&[&child, &build, &keyed]));
    assert_eq!(saved.set.patterns[0].count, 1);
    assert_eq!(saved.set.patterns[1].count, 1);
    assert_eq!(saved.set.patterns[2].count, 1);
}
