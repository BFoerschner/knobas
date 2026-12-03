//! The nav's counts read a page's kind, never the mirror (#2741, spec
//! #2719: "a test holds the read's plan at the scale database's size").
//!
//! The counts are read again after every run and refresh of a page's
//! source, on every window with a page, so their statement
//! (`sources::nav::count_statement`) must cost what the counted kind holds,
//! not what the mirror holds. **The plan is the assertion**, as in
//! `builds_list_plan.rs`: over a mirror the size of the saved scale
//! database's (39,770 items, `testenv/perf/README.md`, most of them another
//! kind's), with a page source
//! whose switch is on and one whose switch is off, no node of `explain
//! analyze` handles, over all its loops and with what it filtered away,
//! more than the counted source's items of the kind: not the mirror, and
//! not the switched-off source's. Planned before and after an `analyze`. A
//! wall-clock budget would measure the machine.

use knobas_app::sources::Registry;
use sqlx::PgPool;

/// The mirror's items of other kinds: tickets of a Jira-shaped source, so
/// that the mirror holds the saved scale database's 39,770 items.
const OTHERS: i32 = 39_770 - 2 * TRANSFERS;
/// The counted kind's items of each of the two page sources.
const TRANSFERS: i32 = 2_000;

async fn seed(pool: &PgPool) {
    knobas_app::commands::search::searcher(pool, &Registry::for_process())
        .await
        .unwrap();
    sqlx::query(
        "insert into knobas.source_config (id, kind, display_name, base_url, auth_kind)
         values ('jira', 'jira', 'Jira', 'http://x', 'Pat'),
                ('yard', 'wasm-fixture', 'Yard', 'http://y', 'Pat'),
                ('quay', 'wasm-fixture', 'Quay', 'http://q', 'Pat')",
    )
    .execute(pool)
    .await
    .unwrap();
    let mut tx = pool.begin().await.unwrap();
    sqlx::query(
        "insert into knobas.entity (id, kind, title, deleted_at)
         select 'jira:T-' || g, 'ticket', 'T-' || g, null from generate_series(1, $1) g
         union all
         select s || ':t-' || g, 'transfer', 'Transfer ' || g,
                case when g % 10 = 0 then now() end
           from generate_series(1, $2) g, unnest(array['yard', 'quay']) s",
    )
    .bind(OTHERS)
    .bind(TRANSFERS)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "insert into sync.item (entity_id, source_id, kind, title, body_text, payload, item_updated_at)
         select 'jira:T-' || g, 'jira', 'ticket', 'T-' || g, '',
                jsonb_build_object('key', 'T-' || g, 'fields', jsonb_build_object('status', jsonb_build_object('name', 'Open'))),
                now() - make_interval(mins => g)
           from generate_series(1, $1) g
         union all
         select s || ':t-' || g, s, 'transfer', 'Transfer ' || g, '',
                jsonb_build_object('key', 't-' || g,
                  'state', (array['running', 'done', 'waiting', 'failed', 'paused'])[g % 5 + 1]),
                now() - make_interval(secs => g)
           from generate_series(1, $2) g, unnest(array['yard', 'quay']) s",
    )
    .bind(OTHERS)
    .bind(TRANSFERS)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// The plan's largest node, as `(node, rows it handled over all its loops,
/// filtered ones included)`.
fn largest(explain: &serde_json::Value) -> (String, f64) {
    let mut nodes = Vec::new();
    walk(&explain[0]["Plan"], &mut nodes);
    nodes
        .into_iter()
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .expect("a plan")
}

fn walk(node: &serde_json::Value, out: &mut Vec<(String, f64)>) {
    let kind = match node["Relation Name"].as_str() {
        Some(relation) => format!(
            "{} on {relation}",
            node["Node Type"].as_str().unwrap_or_default()
        ),
        None => node["Node Type"].as_str().unwrap_or_default().to_owned(),
    };
    let handled = node["Actual Rows"].as_f64().unwrap_or_default()
        + node["Rows Removed by Filter"].as_f64().unwrap_or_default()
        + node["Rows Removed by Index Recheck"]
            .as_f64()
            .unwrap_or_default()
        + node["Rows Removed by Join Filter"]
            .as_f64()
            .unwrap_or_default();
    out.push((
        kind,
        handled * node["Actual Loops"].as_f64().unwrap_or_default(),
    ));
    for child in node["Plans"].as_array().map_or(&[][..], Vec::as_slice) {
        walk(child, out);
    }
}

async fn plan(pool: &PgPool) -> serde_json::Value {
    let (json,): (serde_json::Value,) = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "explain (analyze, format json) {}",
        knobas_app::sources::nav::count_statement(1)
    )))
    .bind("transfer")
    .bind(vec!["yard".to_owned()])
    .bind(vec!["state".to_owned()])
    .fetch_one(pool)
    .await
    .unwrap();
    json
}

#[tokio::test]
async fn the_nav_counts_read_the_counted_kind_and_not_the_mirror() {
    let connector = knobas_db::test_util::scratch_database("page-counts-plan").await;
    let pool = connector
        .pool(2)
        .await
        .expect("a pool on the scratch database");
    knobas_db::plan_shape::never_analyzed(&pool).await;
    seed(&pool).await;
    // The yard's transfers: the quay's, switched off, are not bound.
    let bound = f64::from(TRANSFERS);
    let mirror = OTHERS + 2 * TRANSFERS;

    for analyzed in [false, true] {
        if analyzed {
            sqlx::query("analyze").execute(&pool).await.unwrap();
        }
        let json = plan(&pool).await;
        let (node, most) = largest(&json);
        println!(
            "the nav's counts at {mirror} items, analyzed {analyzed}: at most {most} rows in {node}"
        );
        assert!(
            most <= bound,
            "analyzed {analyzed}: {node} handles {most} rows of a {mirror}-item mirror, \
             more than the yard's {bound} transfers: the counts read past the counted source's kind\n{json:#}"
        );
    }

    // What it counts: the yard's live transfers by state, not the quay's,
    // not a tombstone.
    let rows: Vec<(Option<serde_json::Value>, i64)> = sqlx::query_as(sqlx::AssertSqlSafe(
        knobas_app::sources::nav::count_statement(1),
    ))
    .bind("transfer")
    .bind(vec!["yard".to_owned()])
    .bind(vec!["state".to_owned()])
    .fetch_all(&pool)
    .await
    .unwrap();
    let total: i64 = rows.iter().map(|(_, n)| n).sum();
    assert_eq!(total, i64::from(TRANSFERS - TRANSFERS / 10));
    assert_eq!(rows.len(), 5, "one row a state");
}
