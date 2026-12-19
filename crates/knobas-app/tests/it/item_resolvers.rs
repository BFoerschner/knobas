//! Migration `0076`: the five resolvers read a batch through fenced
//! subqueries, and `sync.item.key_cell` is kept by an insert trigger and by
//! `sync.item_updated()`. Held here to what they replaced: the rows the
//! earlier function bodies write, over real row shapes of every adapter and
//! kind, and the key cell under each kind of write.
//!
//! Migration `0119` states the field and mention resolvers again. Both are
//! held to the bodies before them, and the fields to writing only the rows
//! that differ from what is stored.

use serde_json::Value;
use sqlx::{PgConnection, PgPool};

use knobas_app::sources::Registry;

/// One row of every adapter and kind, as the live products' seed left them
/// in the scale mirror (2026-11-12): the smallest of each, and a second
/// Jira ticket with a parent, build configuration with a project chain and
/// build with a revision.
const ROWS: &str = include_str!("support/resolver-rows.json");

/// The migration that last stated each resolver before `0076`, and the
/// table it writes.
const BEFORE: [(&str, &str, &str); 5] = [
    (
        "resolve_item_parents",
        "item_parent",
        include_str!("../../../knobas-db/migrations/0032_the_project_an_item_belongs_to.sql"),
    ),
    (
        "resolve_item_revisions",
        "item_revision",
        include_str!("../../../knobas-db/migrations/0030_the_commits_a_build_ran_on.sql"),
    ),
    (
        "resolve_item_projects",
        "item_project",
        include_str!("../../../knobas-db/migrations/0043_the_projects_above_an_item.sql"),
    ),
    (
        "resolve_item_pipelines",
        "item_pipeline",
        include_str!("../../../knobas-db/migrations/0065_the_branch_a_run_was_built_on.sql"),
    ),
    (
        "resolve_item_fields",
        "item_field",
        include_str!("../../../knobas-db/migrations/0063_the_fields_a_ticket_is_read_by.sql"),
    ),
];

/// A migrated database of the test's own: these tests write rows dated now,
/// which in the binary's shared database were the newest rows every other
/// test's unfiltered read met first.
async fn pool(label: &str) -> PgPool {
    let pool = knobas_db::test_util::scratch_database(label)
        .await
        .pool(4)
        .await
        .expect("a pool on the scratch database");
    // The declarations' stored copy, written as bring-up writes it (ADR-0019).
    knobas_app::commands::search::searcher(&pool, &Registry::for_process())
        .await
        .unwrap();
    pool
}

/// The body `migration` gives `sync.<name>(ids text[])`, between its `$fn$`
/// marks.
fn body_of<'a>(migration: &'a str, name: &str) -> &'a str {
    let head = format!("function sync.{name}(ids text[]) returns void\nlanguage plpgsql as $fn$");
    let (_, rest) = migration
        .rsplit_once(&head)
        .unwrap_or_else(|| panic!("the migration states sync.{name}"));
    let (body, _) = rest.split_once("$fn$").expect("the body's closing mark");
    body
}

/// Every row of `sync.<table>` for `ids`, in one order.
async fn rows_of(conn: &mut PgConnection, table: &str, ids: &[String]) -> Value {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "select coalesce(jsonb_agg(to_jsonb(t) order by to_jsonb(t)::text), '[]'::jsonb)
           from sync.{table} t where t.entity_id = any($1)"
    )))
    .bind(ids)
    .fetch_one(conn)
    .await
    .unwrap()
}

/// The fixture's rows written as the sync writer writes a batch: one source
/// per adapter, one multi-row upsert. The ids written.
async fn seed(pool: &PgPool) -> Vec<String> {
    let rows: Vec<Value> = serde_json::from_str(ROWS).unwrap();
    let tag = uuid::Uuid::new_v4().simple().to_string()[..8].to_owned();
    let mut adapters: Vec<&str> = rows
        .iter()
        .map(|r| r["adapter"].as_str().unwrap())
        .collect();
    adapters.sort_unstable();
    adapters.dedup();
    for adapter in &adapters {
        crate::support::source_config(
            pool,
            &format!("{adapter}-{tag}"),
            adapter,
            adapter,
            &serde_json::json!({}),
        )
        .await;
    }
    let text = |row: &Value, field: &str| row[field].as_str().unwrap().to_owned();
    let sources: Vec<String> = rows
        .iter()
        .map(|r| format!("{}-{tag}", text(r, "adapter")))
        .collect();
    let ids: Vec<String> = rows
        .iter()
        .zip(&sources)
        .map(|(r, source)| format!("{source}:{}", text(r, "key")))
        .collect();
    let kinds: Vec<String> = rows.iter().map(|r| text(r, "kind")).collect();
    let titles: Vec<String> = rows.iter().map(|r| text(r, "title")).collect();
    let payloads: Vec<&Value> = rows.iter().map(|r| &r["payload"]).collect();
    sqlx::query(
        "insert into knobas.entity (id, kind, title)
         select * from unnest($1::text[], $2::text[], $3::text[])",
    )
    .bind(&ids)
    .bind(&kinds)
    .bind(&titles)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "insert into sync.item (entity_id, source_id, kind, title, body_text, payload, item_updated_at)
         select t.id, t.source, t.kind, t.title, '', t.payload, now()
           from unnest($1::text[], $2::text[], $3::text[], $4::text[], $5::jsonb[])
                as t(id, source, kind, title, payload)",
    )
    .bind(&ids)
    .bind(&sources)
    .bind(&kinds)
    .bind(&titles)
    .bind(&payloads)
    .execute(pool)
    .await
    .unwrap();
    ids
}

/// Each resolver writes the rows its earlier body wrote: the batch is
/// resolved by the triggers, then again by the body the earlier migration
/// stated, and every side table holds the same rows both times. The fixture
/// gives every table a row, so none of the five is compared empty.
#[tokio::test]
async fn a_batch_resolves_to_the_rows_the_earlier_resolvers_wrote() {
    let pool = pool("resolvers_1").await;
    let ids = seed(&pool).await;
    // The earlier bodies are session-local functions.
    let mut conn = pool.acquire().await.unwrap();
    for (name, table, migration) in BEFORE {
        let now = rows_of(&mut conn, table, &ids).await;
        assert!(
            now.as_array().is_some_and(|rows| !rows.is_empty()),
            "the fixture leaves sync.{table} a row"
        );
        resolve_as_before(&mut conn, name, migration, &ids).await;
        let before = rows_of(&mut conn, table, &ids).await;
        assert_eq!(now, before, "sync.{name} writes other rows than it did");
        // And once more through the stored function, over rows that exist.
        resolve(&mut conn, name, &ids).await;
        assert_eq!(rows_of(&mut conn, table, &ids).await, before);
    }
}

/// Run `sync.<name>` over `ids`.
async fn resolve(conn: &mut PgConnection, name: &str, ids: &[String]) {
    sqlx::query(sqlx::AssertSqlSafe(format!("select sync.{name}($1)")))
        .bind(ids)
        .execute(conn)
        .await
        .unwrap();
}

/// Run over `ids` the body `migration` gave `sync.<name>`, as a function of
/// the session's own.
async fn resolve_as_before(conn: &mut PgConnection, name: &str, migration: &str, ids: &[String]) {
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "create function pg_temp.{name}(ids text[]) returns void
         language plpgsql as $before${}$before$",
        body_of(migration, name)
    )))
    .execute(&mut *conn)
    .await
    .unwrap();
    sqlx::query(sqlx::AssertSqlSafe(format!("select pg_temp.{name}($1)")))
        .bind(ids)
        .execute(conn)
        .await
        .unwrap();
}

/// Where each stored field of `ids` lies: the row's key, and the version of
/// it (`ctid`), which any write to the row changes.
async fn field_versions(
    conn: &mut PgConnection,
    ids: &[String],
) -> std::collections::BTreeMap<(String, String, String), String> {
    let rows: Vec<(String, String, String, String)> = sqlx::query_as(
        "select f.entity_id, f.field, f.paths::text, f.ctid::text
           from sync.item_field f where f.entity_id = any($1)",
    )
    .bind(ids)
    .fetch_all(conn)
    .await
    .unwrap();
    rows.into_iter()
        .map(|(id, field, paths, at)| ((id, field, paths), at))
        .collect()
}

/// A batch read again writes the field rows that differ and no other
/// (migration `0119`): one with nothing to change leaves every row where it
/// lies, and one with a wrong value, a missing row and a row no declaration
/// gives mends those three alone. An id named twice counts once.
#[tokio::test]
async fn a_batch_read_again_writes_only_the_fields_that_differ() {
    let pool = pool("resolvers_3").await;
    let ids = seed(&pool).await;
    let mut conn = pool.acquire().await.unwrap();
    let rows = rows_of(&mut conn, "item_field", &ids).await;
    let versions = field_versions(&mut conn, &ids).await;
    assert!(versions.len() > 20, "the fixture stores fields: {rows}");

    resolve(&mut conn, "resolve_item_fields", &ids).await;
    assert_eq!(
        field_versions(&mut conn, &ids).await,
        versions,
        "nothing changed, so no row is written"
    );

    let ticket = ids
        .iter()
        .find(|id| id.contains("SCLPAY-2001"))
        .expect("the fixture's Jira ticket");
    for spoil in [
        "update sync.item_field set value = 'nobody' where entity_id = $1 and field = 'status_name'",
        "delete from sync.item_field where entity_id = $1 and field = 'project_key'",
        "insert into sync.item_field (entity_id, field, paths, value)
         values ($1, 'assignee', '[[\"nowhere\"]]', 'nobody')",
    ] {
        let hit = sqlx::query(spoil)
            .bind(ticket)
            .execute(&mut *conn)
            .await
            .unwrap();
        assert!(hit.rows_affected() > 0, "{spoil}");
    }
    let twice: Vec<String> = ids.iter().chain(&ids).cloned().collect();
    resolve(&mut conn, "resolve_item_fields", &twice).await;

    assert_eq!(rows_of(&mut conn, "item_field", &ids).await, rows);
    let mended = field_versions(&mut conn, &ids).await;
    for (key, at) in &versions {
        let spoiled = key.0 == *ticket && ["status_name", "project_key"].contains(&key.1.as_str());
        if !spoiled {
            assert_eq!(mended.get(key), Some(at), "{key:?} was right and is left");
        }
    }
}

/// The mentions are the rows `0109`'s body stored, over every place and
/// shape a declaration reads one from: threads and records, an account named
/// twice, blanks and numbers, entries with no date or none that is one, and
/// an adapter whose declaration spells out nulls and
/// lists its kind twice.
#[tokio::test]
async fn a_batchs_mentions_are_the_rows_the_earlier_resolver_wrote() {
    let pool = pool("resolvers_4").await;
    let ids = seed(&pool).await;
    let nulls = serde_json::json!({
        "kind": "ticket", "created": null, "author": null,
        "comments": [{
            "at": ["fields", "comment", "comments"], "body": [["body"]], "created": null,
            "mentions": [{ "at": ["mentions"], "entry": null }, null],
        }],
        "mentions": [{ "at": ["mentions"], "entry": [] }, { "at": null, "entry": [] }],
    });
    sqlx::query(
        "insert into sync.parent_declaration (adapter_kind, payload_paths) values ('nulls', $1)",
    )
    .bind(serde_json::json!([nulls, nulls]))
    .execute(&pool)
    .await
    .unwrap();
    let thread = serde_json::json!([
        { "body": "a", "created": "2026-12-01T09:00:00Z", "mentions": ["mara", "mara", " jonas "] },
        { "body": "b", "created": "2026-12-03T09:00:00Z", "mentions": ["mara", "", 7, null] },
        { "body": "c", "created": "not a time", "mentions": ["tomasz"] },
        { "body": "d", "mentions": ["jonas"] },
        { "body": " ", "created": "2026-12-04T09:00:00Z", "mentions": ["unsaid"] },
        "no entry",
    ]);
    sqlx::query(
        "update sync.item
            set payload = payload
              || jsonb_build_object('mentions', '[\"mara\", \"eva\"]'::jsonb)
              || jsonb_build_object('fields', coalesce(payload->'fields', '{}'::jsonb)
                   || jsonb_build_object('comment', jsonb_build_object('comments', $2::jsonb)))
              || jsonb_build_object('knobas', coalesce(payload->'knobas', '{}'::jsonb)
                   || jsonb_build_object('comments', $2::jsonb, 'mentions', '[\"eva\"]'::jsonb))
          where entity_id = any($1)",
    )
    .bind(&ids)
    .bind(&thread)
    .execute(&pool)
    .await
    .unwrap();

    let mut conn = pool.acquire().await.unwrap();
    let now = rows_of(&mut conn, "item_mention", &ids).await;
    let mentioned = |id: &str, who: &str| {
        now.as_array()
            .unwrap()
            .iter()
            .filter(|row| row["entity_id"].as_str().unwrap().contains(id) && row["mention"] == *who)
            .count()
    };
    assert_eq!(
        mentioned("SCLPAY-2001", "unsaid"),
        0,
        "an entry with no body"
    );
    for (id, who) in [
        ("SCLPAY-2001", "tomasz"),
        ("ledger-api#139", "jonas"),
        ("360454", "eva"),
    ] {
        assert!(mentioned(id, who) > 0, "{id} mentions {who}: {now}");
    }
    let under_nulls: Vec<String> = sqlx::query_scalar(
        "select m.mention from sync.item_mention m
          where m.entity_id like '%SCLPAY-2001' and m.paths = sync.mention_paths($1) order by 1",
    )
    .bind(&nulls)
    .fetch_all(&mut *conn)
    .await
    .unwrap();
    assert_eq!(
        under_nulls,
        ["eva", "jonas", "mara", "tomasz"],
        "a null is read as a member left out"
    );
    resolve_as_before(
        &mut conn,
        "resolve_item_mentions",
        include_str!(
            "../../../knobas-db/migrations/0109_the_names_an_adapter_says_are_mentioned.sql"
        ),
        &ids,
    )
    .await;
    assert_eq!(now, rows_of(&mut conn, "item_mention", &ids).await);
}

/// `(entity id, stored key cell, sync.key_cell_of over the stored row)` of
/// every row of `ids`.
async fn key_cells(pool: &PgPool, ids: &[String]) -> Vec<(String, Option<String>, Option<String>)> {
    sqlx::query_as(
        "select i.entity_id, i.key_cell, sync.key_cell_of(i.source_id, i.kind, i.payload)
           from sync.item i where i.entity_id = any($1) order by i.entity_id",
    )
    .bind(ids)
    .fetch_all(pool)
    .await
    .unwrap()
}

/// The key cell follows `source_id`, `kind` and `payload` under every kind
/// of write, as `0068` promised: an insert, the sync writer's upsert over a
/// stored row, and an update that names the payload alone. A ticket stores
/// none, and a stamp leaves every cell alone.
#[tokio::test]
async fn the_key_cell_follows_its_row_under_any_writer() {
    let pool = pool("resolvers_2").await;
    let ids = seed(&pool).await;
    let all_agree = |cells: &[(String, Option<String>, Option<String>)], when: &str| {
        for (id, stored, resolved) in cells {
            assert_eq!(stored, resolved, "{id}: the stored key cell, {when}");
        }
    };

    let inserted = key_cells(&pool, &ids).await;
    all_agree(&inserted, "inserted");
    assert!(
        inserted
            .iter()
            .filter(|(_, cell, _)| cell.is_some())
            .count()
            >= 5,
        "the fixture's pages, pull requests, branches, builds and monitors have a key cell: {inserted:?}"
    );
    for (id, stored, _) in &inserted {
        if id.contains("jira-") && !id.contains("filter-") {
            assert_eq!(*stored, None, "{id}: a ticket stores no key cell");
        }
    }

    // Every payload moved to where another key cell is read from: the names
    // an adapter declares for it, each given a new value.
    let moved = "update sync.item
                    set payload = payload
                      || jsonb_build_object('type', 'moved-type')
                      || case when payload ? 'projectName'
                              then jsonb_build_object('projectName', 'Moved project') else '{}'::jsonb end
                      || case when payload ? 'space'
                              then jsonb_build_object('space', jsonb_build_object('key', 'MV', 'name', 'Moved space'))
                              else '{}'::jsonb end
                  where entity_id = any($1)";
    sqlx::query(moved).bind(&ids).execute(&pool).await.unwrap();
    let updated = key_cells(&pool, &ids).await;
    all_agree(&updated, "after an update of the payload");
    assert_ne!(
        inserted, updated,
        "the update moved a key cell, or this compares nothing"
    );

    // The sync writer's shape over the stored rows: the first payloads again.
    let rows: Vec<Value> = serde_json::from_str(ROWS).unwrap();
    let payloads: Vec<&Value> = rows.iter().map(|r| &r["payload"]).collect();
    sqlx::query(
        "insert into sync.item (entity_id, source_id, kind, title, body_text, payload)
         select i.entity_id, i.source_id, i.kind, i.title, i.body_text, t.payload
           from unnest($1::text[], $2::jsonb[]) as t(id, payload)
           join sync.item i on i.entity_id = t.id
             on conflict (entity_id) do update set payload = excluded.payload",
    )
    .bind(&ids)
    .bind(&payloads)
    .execute(&pool)
    .await
    .unwrap();
    let upserted = key_cells(&pool, &ids).await;
    all_agree(&upserted, "after an upsert over the stored row");
    assert_eq!(
        upserted, inserted,
        "the first payloads give the first cells"
    );

    // A stamp names none of the three columns and changes no cell.
    sqlx::query(
        "update sync.item set synced_at = now() + interval '1 second' where entity_id = any($1)",
    )
    .bind(&ids)
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(key_cells(&pool, &ids).await, inserted);
}
