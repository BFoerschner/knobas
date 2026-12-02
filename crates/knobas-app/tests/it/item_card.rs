//! `sync.item_card` (migration `0075`): each ticket's card as the database
//! keeps it, held to the payload walks it replaces for every field and every
//! adapter that makes tickets, and the reads that take it: the same answer
//! whether every ticket, some or none has a stored card.

use knobas_app::sources::Registry;
use knobas_core::mini_board::{LaneField, Lanes, MiniBoard, Scope};
use knobas_core::payload::Declarations;
use serde_json::{Value, json};
use sqlx::PgPool;

/// This file's database, migrated, the adapters' declarations stored as
/// bring-up stores them (ADR-0019).
pub(crate) async fn pool() -> PgPool {
    let pool = knobas_db::test_util::test_pool().await;
    knobas_db::migrate::run(&pool).await.unwrap();
    declared(&pool).await;
    pool
}

/// A database of its own, for a test that changes what every other test's
/// cards stand on (the declarations, the whole fill).
async fn scratch(label: &str) -> PgPool {
    let pool = knobas_db::test_util::scratch_database(label)
        .await
        .pool(4)
        .await
        .expect("a pool on the scratch database");
    declared(&pool).await;
    pool
}

async fn declared(pool: &PgPool) {
    knobas_app::commands::search::searcher(pool, &Registry::for_process())
        .await
        .unwrap();
}

/// A source of adapter `adapter` nothing else in this database holds.
pub(crate) async fn source(pool: &PgPool, adapter: &str) -> String {
    let source = format!(
        "{adapter}-{}",
        &uuid::Uuid::new_v4().simple().to_string()[..12]
    );
    crate::support::source_config(pool, &source, adapter, adapter, &json!({})).await;
    source
}

/// Write `rows` -- `(key, title, payload)` tickets of `source` -- as one
/// multi-row upsert, the sync writer's shape (a sync, and a write's echo,
/// which the sink writes the same way).
pub(crate) async fn upsert(pool: &PgPool, source: &str, rows: &[(&str, &str, Value)]) {
    let ids: Vec<String> = rows
        .iter()
        .map(|(k, _, _)| format!("{source}:{k}"))
        .collect();
    let titles: Vec<&str> = rows.iter().map(|(_, t, _)| *t).collect();
    let payloads: Vec<&Value> = rows.iter().map(|(_, _, p)| p).collect();
    sqlx::query(
        "insert into knobas.entity (id, kind, title)
         select id, 'ticket', id from unnest($1::text[]) id on conflict (id) do nothing",
    )
    .bind(&ids)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "insert into sync.item (entity_id, source_id, kind, title, body_text, payload, item_updated_at)
         select t.id, $4, 'ticket', t.title, '', t.payload, now() - (t.n || ' minutes')::interval
           from unnest($1::text[], $2::text[], $3::jsonb[]) with ordinality as t(id, title, payload, n)
             on conflict (entity_id) do update set payload = excluded.payload, title = excluded.title",
    )
    .bind(&ids)
    .bind(&titles)
    .bind(&payloads)
    .bind(source)
    .execute(pool)
    .await
    .unwrap();
}

/// Jira tickets: every field found, every kind of miss (absent, blank, not a
/// string, not a list, a number written as a string), a parent by
/// `fields.parent` and one by `epic`, and the parent itself.
pub(crate) fn jira_tickets() -> Vec<(&'static str, &'static str, Value)> {
    vec![
        (
            "PAY-0",
            "Payout reliability",
            json!({ "key": "PAY-0", "fields": { "status": { "name": "In Progress" },
                "issuetype": { "name": "Epic" } } }),
        ),
        (
            "PAY-1",
            "Retry the payout",
            json!({ "key": "PAY-1", "fields": {
                "status": { "name": "To Do" },
                "assignee": { "name": "mara", "key": "mara-key", "displayName": "Mara Lindqvist" },
                "priority": { "name": "High" },
                "issuetype": { "name": "Story" },
                "labels": ["backend", "  ", "", "payouts"],
                "comment": { "total": 3 },
                "parent": { "key": "PAY-0" } },
                "sprints": [{ "id": 1, "state": "closed" }, { "id": 2, "state": " ACTIVE " },
                            { "id": 3, "state": "" }, { "id": 4 }, { "id": 5, "state": 7 },
                            { "id": 6, "state": "future" }] }),
        ),
        (
            "PAY-2",
            "Ledger drift",
            json!({ "key": "PAY-2", "epic": { "key": "PAY-0" }, "fields": {
                "status": { "name": "  " },
                "assignee": { "key": "jon" },
                "priority": { "name": 3 },
                "labels": "not a list",
                "comment": { "total": "4" } },
                "sprints": { "state": "active" } }),
        ),
        ("PAY-3", "Nothing declared here", json!({})),
    ]
}

/// Gitea issues: the declared `knobas` block, labels as objects, and a
/// parent named in it.
pub(crate) fn gitea_tickets() -> Vec<(&'static str, &'static str, Value)> {
    vec![
        (
            "o/r/issues/1",
            "Cart rejects IBANs",
            json!({ "state": "open", "comments": 2,
                "assignee": { "login": "jonas", "full_name": "Jonas Becker" },
                "labels": [{ "name": "kind/bug" }, { "name": " " }, { "color": "red" }, { "name": "area/pay" }],
                "knobas": { "key": "o/r/issues/1", "priority": "high", "issue_type": null,
                            "parent": { "knobas": { "key": "o/r/issues/9" } } } }),
        ),
        (
            "o/r/issues/9",
            "Payments epic",
            json!({ "state": "closed", "labels": [], "knobas": { "key": "o/r/issues/9" } }),
        ),
        ("o/r/issues/2", "Bare", json!({ "state": 7 })),
    ]
}

/// The mock adapter's tickets, the third adapter that declares them.
pub(crate) fn mock_tickets() -> Vec<(&'static str, &'static str, Value)> {
    vec![
        (
            "M-1",
            "Mock child",
            json!({ "key": "M-1", "status": "Doing", "assignee": "ada", "priority": "P1",
                "type": "Bug", "labels": ["one", "two"], "parent": { "key": "M-0" } }),
        ),
        (
            "M-0",
            "Mock parent",
            json!({ "key": "M-0", "status": "Done" }),
        ),
    ]
}

/// What each stored field is, in [`both`]'s arrays.
const FIELDS: [&str; 20] = [
    "status",
    "assignee",
    "assignee_name",
    "priority",
    "issue_type",
    "path",
    "labels",
    "first_label",
    "comment_count",
    "parent_kind",
    "parent_name",
    "answers_to",
    "parent_text",
    "source_id",
    "sprint_active",
    "title",
    "item_updated_at",
    "words",
    "project_key",
    "project_name",
];

/// Every field of each of `source`'s tickets as the payload macros walk it
/// under the bound declarations, the first label being the first of the
/// labels walked (what `MiniBoardCard::lane` reads); the answers-to names and
/// the parent names as sorted sets.
const WALKED: &str = concat!(
    "select i.entity_id, jsonb_build_array(",
    knobas_core::declared_string!("$1", "status_name"),
    ", ",
    knobas_core::declared_string!("$1", "assignee"),
    ", ",
    knobas_core::declared_string!("$1", "assignee_name"),
    ", ",
    knobas_core::declared_string!("$1", "priority"),
    ", ",
    knobas_core::declared_string!("$1", "issue_type"),
    ", ",
    knobas_core::path_line_read!("$1"),
    ", array(select l.value from ",
    knobas_core::declared_list!("$1", "labels"),
    " l), (array(select l.value from ",
    knobas_core::declared_list!("$1", "labels"),
    " l))[1], ",
    knobas_core::declared_integer!("$1", "comment_count"),
    ", (select pn.kind from ",
    knobas_core::declared_parent_names!("$1"),
    " pn order by pn.pos desc, pn.name_ord limit 1), (select pn.name from ",
    knobas_core::declared_parent_names!("$1"),
    " pn order by pn.pos desc, pn.name_ord limit 1), array(select n.name from ",
    knobas_core::declared_names_as_parent!("$1"),
    " n order by 1), array(select lower(ip.name) from sync.item_parent ip
       where ip.entity_id = i.entity_id order by 1), i.source_id,
       exists (select 1 from ",
    knobas_core::declared_list!("$1", "sprint_state"),
    " l where lower(l.value) = 'active'), i.title, i.item_updated_at,
       lower(substr(i.entity_id, strpos(i.entity_id, ':') + 1)) || chr(31) || lower(i.title), ",
    knobas_core::project_key_read!("$1"),
    ", ",
    knobas_core::declared_string!("$1", "project_name"),
    ")
       from sync.item i where i.source_id = $2 order by i.entity_id"
);

/// The same, off each ticket's stored card under the key of the bound
/// declarations; `null` for a ticket with none.
const STORED: &str =
    "select i.entity_id, case when c.entity_id is null then null else jsonb_build_array(
       c.status, c.assignee, c.assignee_name, c.priority, c.issue_type, c.path, c.labels,
       c.first_label, c.comment_count, c.parent_kind, c.parent_name,
       array(select unnest(c.answers_to) order by 1),
       array(select x from unnest(string_to_array(c.parent_text, chr(31))) x order by 1),
       c.source_id, c.sprint_active, c.title, c.item_updated_at, c.words, c.project_key,
       c.project_name) end
       from sync.item i
       left join sync.item_card c
         on c.entity_id = i.entity_id and c.paths_key = sync.card_key($1::jsonb -> i.source_id)
      where i.source_id = $2 order by i.entity_id";

pub(crate) async fn declarations(pool: &PgPool) -> Declarations {
    knobas_app::sources::paths::declared_paths(pool, &Registry::for_process())
        .await
        .unwrap()
}

/// `(walked, stored)` per ticket of `source`.
async fn both(pool: &PgPool, source: &str) -> Vec<(String, Value, Option<Value>)> {
    let declared = declarations(pool).await.as_param();
    let walked: Vec<(String, Value)> = sqlx::query_as(WALKED)
        .bind(&declared)
        .bind(source)
        .fetch_all(pool)
        .await
        .unwrap();
    let stored: Vec<(String, Option<Value>)> = sqlx::query_as(STORED)
        .bind(&declared)
        .bind(source)
        .fetch_all(pool)
        .await
        .unwrap();
    assert_eq!(walked.len(), stored.len());
    walked
        .into_iter()
        .zip(stored)
        .map(|((id, walked), (sid, stored))| {
            assert_eq!(id, sid);
            (id, walked, stored)
        })
        .collect()
}

/// Every stored field of every ticket is the walk's, field by field.
fn assert_stored_is_walked(read: &[(String, Value, Option<Value>)], when: &str) {
    for (id, walked, stored) in read {
        let stored = stored
            .as_ref()
            .unwrap_or_else(|| panic!("{when}: {id} has no stored card"));
        for (n, field) in FIELDS.iter().enumerate() {
            assert_eq!(
                stored[n], walked[n],
                "{when}: {id} {field}: the stored value is the walk's"
            );
        }
    }
}

/// The resolver carries the payload macros' expansions as text, because a
/// migration is SQL and cannot call them. This holds that text to what they
/// expand to **now**: change one and this fails until a new migration
/// restates `sync.item_card_rows`.
#[tokio::test]
async fn the_stored_rows_are_the_macros_expansions() {
    let pool = pool().await;
    let source: String = sqlx::query_scalar(
        "select p.prosrc from pg_proc p join pg_namespace n on n.oid = p.pronamespace
          where n.nspname = 'sync' and p.proname = 'item_card_rows'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    for expansion in [
        knobas_core::declared_string!("dd.decl", "status_name"),
        knobas_core::declared_string!("dd.decl", "assignee"),
        knobas_core::declared_string!("dd.decl", "assignee_name"),
        knobas_core::declared_string!("dd.decl", "priority"),
        knobas_core::declared_string!("dd.decl", "issue_type"),
        knobas_core::declared_string!("dd.decl", "project_key"),
        knobas_core::declared_string!("dd.decl", "project_name"),
        knobas_core::path_line_read!("dd.decl"),
        knobas_core::declared_list!("dd.decl", "labels"),
        knobas_core::declared_list!("dd.decl", "sprint_state"),
        knobas_core::declared_integer!("dd.decl", "comment_count"),
        knobas_core::declared_parent_names!("dd.decl"),
        knobas_core::declared_names_as_parent!("dd.decl"),
        knobas_core::declared_array!("dd.decl", "labels"),
        knobas_core::declared_segments!("cand->'at'"),
        knobas_core::declared_segments!("cand->'entry'"),
    ] {
        assert!(
            source.contains(expansion),
            "sync.item_card_rows no longer carries a macro's expansion; \
             restate it in a new migration:\n{expansion}"
        );
    }
}

/// Every field of every ticket, for each adapter that makes tickets, is what
/// the walk reads: on the first write, after a sync rewrites the payload, and
/// untouched by a stamp, which writes nothing here (#2189).
#[tokio::test]
async fn a_stored_card_is_the_walks_answer_for_every_field_and_adapter() {
    let pool = pool().await;
    for (adapter, tickets) in [
        ("jira", jira_tickets()),
        ("gitea", gitea_tickets()),
        ("mock", mock_tickets()),
    ] {
        let source = source(&pool, adapter).await;
        upsert(&pool, &source, &tickets).await;
        let read = both(&pool, &source).await;
        assert_eq!(read.len(), tickets.len());
        assert_stored_is_walked(&read, adapter);
        // Something found for every field somewhere, so no field passes by
        // being null on both sides.
        if adapter == "jira" {
            let child = &read
                .iter()
                .find(|(id, _, _)| id.ends_with(":PAY-1"))
                .unwrap()
                .1;
            assert_eq!(
                child.as_array().unwrap()[..11],
                json!([
                    "To Do",
                    "mara",
                    "Mara Lindqvist",
                    "High",
                    "Story",
                    "PAY-0",
                    ["backend", "payouts"],
                    "backend",
                    3,
                    "ticket",
                    "PAY-0"
                ])
                .as_array()
                .unwrap()[..],
            );
            assert!(child[12].as_array().unwrap().contains(&json!("pay-0")));
            // One of its sprints is active, however the record spells it,
            // among a closed one, a future one, a blank, an absent and a
            // numeric state. A record whose sprints are no list has none.
            assert_eq!(child[14], json!(true));
            let no_list = &read
                .iter()
                .find(|(id, _, _)| id.ends_with(":PAY-2"))
                .unwrap()
                .1;
            assert_eq!(no_list[14], json!(false));
            assert_eq!(
                read.iter().filter(|(_, w, _)| w[14] == json!(true)).count(),
                1
            );
            let parent = &read
                .iter()
                .find(|(id, _, _)| id.ends_with(":PAY-0"))
                .unwrap()
                .1;
            assert_eq!(parent[11], json!(["PAY-0"]), "the epic answers to its key");
        }

        // A sync that rewrites a payload rewrites its card.
        let (key, title, _) = &tickets[0];
        upsert(
            &pool,
            &source,
            &[(
                key,
                title,
                json!({ "key": "X", "status": "Moved", "state": "moved",
                "fields": { "status": { "name": "Moved" }, "labels": ["moved"] } }),
            )],
        )
        .await;
        assert_stored_is_walked(
            &both(&pool, &source).await,
            &format!("{adapter}, rewritten"),
        );

        // A stamp leaves the card where it is.
        let before: Vec<(String, String)> = sqlx::query_as(
            "select c.entity_id, c.xmin::text from sync.item_card c
               join sync.item i on i.entity_id = c.entity_id where i.source_id = $1 order by 1",
        )
        .bind(&source)
        .fetch_all(&pool)
        .await
        .unwrap();
        sqlx::query(
            "update sync.item set synced_at = now() + interval '1 second' where source_id = $1",
        )
        .bind(&source)
        .execute(&pool)
        .await
        .unwrap();
        let after: Vec<(String, String)> = sqlx::query_as(
            "select c.entity_id, c.xmin::text from sync.item_card c
               join sync.item i on i.entity_id = c.entity_id where i.source_id = $1 order by 1",
        )
        .bind(&source)
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(before, after, "{adapter}: a stamp writes no card");
    }
}

/// Every read a typed word in Tickets makes, over `sources`' tickets: the
/// board as the page reads it and in each kind of lane, a saved view's
/// statuses in lanes, the sources' statuses, and the search's ids for words
/// that each reach another field (the key, the title, the assignee, a
/// parent's name), two words, a phrase, a word left out, alternatives and a
/// word nothing holds. The ids are cut to `sources`' tickets, which nothing
/// else in this file writes.
async fn every_read(pool: &PgPool, sources: &[String], ids: &[String]) -> Vec<String> {
    let registry = Registry::for_process();
    let declared = declarations(pool).await;
    let mut out = Vec::new();
    let board = |lanes: Option<Lanes>, per_column: Option<u32>| {
        let declared = &declared;
        async move {
            let board: MiniBoard = knobas_core::mini_board::read_scoped(
                pool,
                Scope {
                    sources,
                    identity: &["MARA".to_owned()],
                    lanes,
                    ..Scope::default()
                },
                declared,
                per_column,
            )
            .await
            .unwrap();
            serde_json::to_string(&board).unwrap()
        }
    };
    out.push(board(None, None).await);
    out.push(board(None, Some(1)).await);
    for by in [
        LaneField::Epic,
        LaneField::Assignee,
        LaneField::Priority,
        LaneField::IssueType,
        LaneField::Label,
    ] {
        out.push(board(Some(Lanes { by, first: None }), Some(1)).await);
        out.push(board(Some(Lanes { by, first: Some(1) }), None).await);
        let placed = knobas_core::mini_board::statuses_of(pool, ids, &declared, Some(by))
            .await
            .unwrap();
        out.push(format!("{:?} {:?}", placed.columns, placed.sources));
    }
    let only: Vec<String> = ids.iter().take(3).cloned().collect();
    let kept: MiniBoard = knobas_core::mini_board::read_scoped(
        pool,
        Scope {
            only: Some(&only),
            ..Scope::default()
        },
        &declared,
        None,
    )
    .await
    .unwrap();
    out.push(serde_json::to_string(&kept).unwrap());
    let sources_set = sources.iter().cloned().collect();
    out.push(format!(
        "{:?}",
        knobas_core::mini_board::observed_statuses(pool, &sources_set, &declared)
            .await
            .unwrap()
            .iter()
            .map(|s| (s.source_id.clone(), s.statuses.clone()))
            .collect::<Vec<_>>()
    ));
    let searcher = knobas_app::commands::search::searcher(pool, &registry)
        .await
        .unwrap();
    for words in [
        "pay-1",
        "payout",
        "mara",
        "jon",
        "pay-0",
        "o/r/issues/9",
        "m-0",
        "mara payout",
        "\"retry the\"",
        "pay -mara",
        "mara or jonas",
        "zzqx",
        // The keys a stored card answers as a set (`priority:`,
        // `issuetype:`, `label:`) and the ones `sync.item_field` does,
        // each also left out, whose answer keeps the tickets that miss.
        "priority:high",
        "-priority:high",
        "issuetype:story issuetype:epic",
        "-issuetype:story",
        "label:backend",
        "label:kind/bug label:payouts",
        "-label:backend",
        "status:\"to do\"",
        "status:open status:\"in progress\"",
        "-status:open",
        "assignee:mara",
        "-assignee:jonas",
        "priority:high pay",
    ] {
        let mut matched = searcher
            .matching_ids(words, "ticket")
            .await
            .unwrap()
            .unwrap_or_default();
        matched.retain(|id| ids.contains(id));
        matched.sort();
        out.push(format!("{words}: {matched:?}"));
    }
    out
}

/// The reads answer the same whether every ticket has a stored card, some
/// do, or none: a ticket with none walks its payload, as before `0075`, and
/// the fill brings the cards back to the same answer.
#[tokio::test]
async fn the_reads_answer_the_same_with_every_card_some_or_none() {
    // Its own database: the fill writes every ticket's card and marks every
    // source whole, the cards another test took away on purpose included.
    let pool = scratch("item-card-every-some-none").await;
    let jira = source(&pool, "jira").await;
    let gitea = source(&pool, "gitea").await;
    upsert(&pool, &jira, &jira_tickets()).await;
    upsert(&pool, &gitea, &gitea_tickets()).await;
    let sources = vec![jira.clone(), gitea.clone()];
    let mut ids: Vec<String> = sqlx::query_scalar(
        "select entity_id from sync.item where source_id = any($1) order by entity_id",
    )
    .bind(&sources)
    .fetch_all(&pool)
    .await
    .unwrap();
    ids.sort();
    let cards = async |pool: &PgPool| -> i64 {
        sqlx::query_scalar("select count(*) from sync.item_card where entity_id = any($1)")
            .bind(&ids)
            .fetch_one(pool)
            .await
            .unwrap()
    };
    assert_eq!(
        cards(&pool).await,
        ids.len() as i64,
        "every ticket written has its card"
    );
    let every = every_read(&pool, &sources, &ids).await;
    assert!(
        every.iter().any(|read| read.contains("Mara Lindqvist")),
        "the board drew the cards: {every:?}"
    );

    let half: Vec<&String> = ids.iter().step_by(2).collect();
    sqlx::query("delete from sync.item_card where entity_id = any($1)")
        .bind(&half)
        .execute(&pool)
        .await
        .unwrap();
    assert!(cards(&pool).await < ids.len() as i64);
    let some = every_read(&pool, &sources, &ids).await;
    for (n, (every, some)) in every.iter().zip(&some).enumerate() {
        assert_eq!(some, every, "read {n}: half the cards stored");
    }

    sqlx::query("delete from sync.item_card where entity_id = any($1)")
        .bind(&ids)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(cards(&pool).await, 0);
    let none = every_read(&pool, &sources, &ids).await;
    for (n, (every, none)) in every.iter().zip(&none).enumerate() {
        assert_eq!(none, every, "read {n}: no card stored");
    }

    knobas_core::item_card::fill(&pool).await.unwrap();
    assert_eq!(
        cards(&pool).await,
        ids.len() as i64,
        "the fill wrote them again"
    );
    let filled = every_read(&pool, &sources, &ids).await;
    for (n, (every, filled)) in every.iter().zip(&filled).enumerate() {
        assert_eq!(filled, every, "read {n}: filled");
    }
}

/// The board without lanes reads what the board in lanes reads when it is
/// asked for none (the broad-filters pass, 2026-11-13): every row, every
/// column, in the same order, on one snapshot, with every ticket's card
/// stored, half and none, cut to one a column and to none, narrowed to a set
/// of ids and not, over tickets whose dates tie and one withdrawn.
#[tokio::test]
async fn the_board_without_lanes_is_the_board_in_lanes_asked_for_none() {
    let pool = pool().await;
    let jira = source(&pool, "jira").await;
    let gitea = source(&pool, "gitea").await;
    upsert(&pool, &jira, &jira_tickets()).await;
    upsert(&pool, &gitea, &gitea_tickets()).await;
    // Twelve more in two statuses, dated in pairs: ties the cut must break by id.
    let more: Vec<(String, String, Value)> = (10..22)
        .map(|n| {
            let key = format!("PAY-{n}");
            let status = if n % 3 == 0 { "Done" } else { "To Do" };
            let payload = json!({ "key": key, "fields": { "status": { "name": status } } });
            (key.clone(), format!("Ticket {n}"), payload)
        })
        .collect();
    let rows: Vec<(&str, &str, Value)> = more
        .iter()
        .map(|(k, t, p)| (k.as_str(), t.as_str(), p.clone()))
        .collect();
    upsert(&pool, &jira, &rows).await;
    sqlx::query(
        "update sync.item set item_updated_at = timestamptz '2026-11-01' + ((right(entity_id, 2)::int / 2) || ' hours')::interval
          where source_id = $1 and entity_id ~ 'PAY-1[0-9]$|PAY-2[01]$'",
    )
    .bind(&jira)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("update knobas.entity set deleted_at = now() where id = $1")
        .bind(format!("{jira}:PAY-11"))
        .execute(&pool)
        .await
        .unwrap();
    let sources = vec![jira.clone(), gitea.clone()];
    let ids: Vec<String> = sqlx::query_scalar(
        "select entity_id from sync.item where source_id = any($1) order by entity_id",
    )
    .bind(&sources)
    .fetch_all(&pool)
    .await
    .unwrap();
    let declared = declarations(&pool).await.as_param();
    let narrowed: Vec<String> = ids.iter().step_by(2).cloned().collect();

    let read = async |when: &str| {
        let mut tx = pool.begin().await.unwrap();
        sqlx::query("set transaction isolation level repeatable read")
            .execute(&mut *tx)
            .await
            .unwrap();
        for only in [None, Some(&narrowed)] {
            for per_column in [None, Some(1_i64), Some(3)] {
                let mut answers = Vec::new();
                // The first cards (seven binds, no page), and the paged
                // statements asked `Page::default()`: the same rows (the ux18
                // Windows pass).
                for (statement, page) in [
                    (knobas_core::mini_board::planned_statement(), None),
                    (knobas_core::mini_board::planned_statement_unlaned(), None),
                    (
                        knobas_core::mini_board::planned_statement_paged(),
                        Some(default_page()),
                    ),
                    (
                        knobas_core::mini_board::planned_statement_unlaned_paged(),
                        Some(default_page()),
                    ),
                ] {
                    let query = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                        "select t::text from ({statement}) t"
                    )))
                    .bind(only)
                    .bind(&sources)
                    .bind(None::<String>)
                    .bind(&declared)
                    .bind(per_column)
                    .bind(None::<String>)
                    .bind(None::<i64>);
                    let rows: Vec<String> = match page {
                        Some(page) => query.bind(page).fetch_all(&mut *tx).await,
                        None => query.fetch_all(&mut *tx).await,
                    }
                    .unwrap();
                    answers.push(rows);
                }
                assert!(!answers[0].is_empty(), "{when}: {only:?} {per_column:?}");
                for (at, answer) in answers.iter().enumerate().skip(1) {
                    assert_eq!(
                        *answer,
                        answers[0],
                        "{when}: statement {at}, narrowed {} cut {per_column:?}",
                        only.is_some()
                    );
                }
            }
        }
    };
    read("every card stored").await;
    let half: Vec<&String> = ids.iter().step_by(2).collect();
    sqlx::query("delete from sync.item_card where entity_id = any($1)")
        .bind(&half)
        .execute(&pool)
        .await
        .unwrap();
    read("half the cards stored").await;
    sqlx::query("delete from sync.item_card where entity_id = any($1)")
        .bind(&ids)
        .execute(&pool)
        .await
        .unwrap();
    read("no card stored").await;
}

/// `(source, status)` as `statement` answers for `among`, in one order, on
/// `conn`.
async fn statuses(
    conn: &mut sqlx::PgConnection,
    statement: &'static str,
    among: Option<&[String]>,
    declared: &sqlx::types::Json<Value>,
) -> Vec<(String, String)> {
    let mut rows: Vec<(String, String)> = sqlx::query_as(statement)
        .persistent(false)
        .bind(among)
        .bind(declared)
        .fetch_all(conn)
        .await
        .unwrap();
    rows.sort();
    rows
}

/// The statuses a board's sources show, read off the cards' index (migration
/// `0078`), are the ones the earlier statement read by joining every live
/// ticket to its card: for the sources asked and for every source, with
/// every card stored, with a source's cards half gone (it is then read the
/// earlier way), with a status only a withdrawn ticket holds, and with a
/// source switched off.
#[tokio::test]
async fn the_statuses_off_the_cards_index_are_the_joined_reads() {
    let pool = pool().await;
    let jira = source(&pool, "jira").await;
    let gitea = source(&pool, "gitea").await;
    let off = source(&pool, "jira").await;
    upsert(&pool, &jira, &jira_tickets()).await;
    upsert(&pool, &gitea, &gitea_tickets()).await;
    upsert(&pool, &off, &jira_tickets()).await;
    // A status one ticket alone holds.
    upsert(
        &pool,
        &jira,
        &[(
            "PAY-9",
            "Withdrawn",
            json!({ "key": "PAY-9", "fields": { "status": { "name": "Only Withdrawn" } } }),
        )],
    )
    .await;
    let declared = declarations(&pool).await.as_param();
    let asked = vec![jira.clone(), gitea.clone(), off.clone()];
    let now = knobas_core::mini_board::planned_observed_statuses();
    let before = knobas_core::mini_board::planned_observed_statuses_joined();

    // One snapshot for both statements: the other tests of this file write
    // tickets of their own, which the read of every source sees.
    let both = async |among: Option<&[String]>, when: &str| -> Vec<(String, String)> {
        let mut tx = pool.begin().await.unwrap();
        sqlx::query("set transaction isolation level repeatable read")
            .execute(&mut *tx)
            .await
            .unwrap();
        let read = statuses(&mut tx, now, among, &declared).await;
        let joined = statuses(&mut tx, before, among, &declared).await;
        assert_eq!(read, joined, "{when}");
        read
    };

    let whole = both(Some(&asked), "every card stored").await;
    assert!(
        whole.contains(&(jira.clone(), "Only Withdrawn".to_owned()))
            && whole.contains(&(gitea.clone(), "open".to_owned())),
        "{whole:?}"
    );
    both(None, "every source").await;

    sqlx::query("update knobas.entity set deleted_at = now() where id = $1")
        .bind(format!("{jira}:PAY-9"))
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("update knobas.source_config set enabled = false where id = $1")
        .bind(&off)
        .execute(&pool)
        .await
        .unwrap();
    let live = both(Some(&asked), "a withdrawn ticket and a source switched off").await;
    assert!(
        !live.iter().any(|(_, status)| status == "Only Withdrawn")
            && !live.iter().any(|(source, _)| *source == off),
        "{live:?}"
    );
    both(None, "every source, after").await;

    sqlx::query(
        "delete from sync.item_card where entity_id in (
           select entity_id from sync.item where source_id = $1 order by entity_id limit 2)",
    )
    .bind(&jira)
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(
        both(Some(&asked), "a source with cards missing").await,
        live
    );
    both(None, "every source, cards missing").await;
}

/// The reads take a stored card's fields where there is one, and nothing
/// else: shown by a card nothing but this test would write.
#[tokio::test]
async fn the_reads_take_the_stored_card() {
    let pool = pool().await;
    let jira = source(&pool, "jira").await;
    upsert(&pool, &jira, &jira_tickets()).await;
    let id = format!("{jira}:PAY-1");
    sqlx::query(
        "update sync.item_card set status = 'Stored', priority = 'Stored', assignee = 'zzstored',
                labels = '{stored}', parent_text = 'zzparent'
          where entity_id = $1",
    )
    .bind(&id)
    .execute(&pool)
    .await
    .unwrap();
    let declared = declarations(&pool).await;
    let only = vec![id.clone()];
    let board = knobas_core::mini_board::read_scoped(
        &pool,
        Scope {
            only: Some(&only),
            ..Scope::default()
        },
        &declared,
        None,
    )
    .await
    .unwrap();
    let card = &board.columns[0].cards[0];
    assert_eq!(
        (
            card.status.as_deref(),
            card.priority.as_deref(),
            card.assignee.as_deref(),
            card.labels.clone()
        ),
        (
            Some("Stored"),
            Some("Stored"),
            Some("zzstored"),
            vec!["stored".to_owned()]
        )
    );
    let searcher = knobas_app::commands::search::searcher(&pool, &Registry::for_process())
        .await
        .unwrap();
    for word in ["zzstored", "zzparent"] {
        let matched = searcher
            .matching_ids(word, "ticket")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(matched, only, "{word} is the stored card's");
    }
}

/// A word holding the character the stored parent names are joined by is
/// held to the names one by one, so it never matches across two of them.
#[tokio::test]
async fn a_word_never_matches_across_two_parent_names() {
    let pool = pool().await;
    let jira = source(&pool, "jira").await;
    upsert(&pool, &jira, &jira_tickets()).await;
    let id = format!("{jira}:PAY-1");
    let joined: Option<String> =
        sqlx::query_scalar("select parent_text from sync.item_card where entity_id = $1")
            .bind(&id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(joined.unwrap().split('\u{1f}').any(|name| name == "pay-0"));
    // Two names stored, as two parents would be.
    sqlx::query(
        "insert into sync.item_parent (entity_id, adapter_kind, name, kind, arm, source_id)
         values ($1, 'jira', 'Zeta', 'ticket', 'child', $2)",
    )
    .bind(&id)
    .bind(&jira)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("select sync.resolve_item_cards(array[$1])")
        .bind(&id)
        .execute(&pool)
        .await
        .unwrap();
    // Joined in the one order a word could run across them in.
    sqlx::query(
        "update sync.item_card set parent_text = 'pay-0' || chr(31) || 'zeta' where entity_id = $1",
    )
    .bind(&id)
    .execute(&pool)
    .await
    .unwrap();
    let searcher = knobas_app::commands::search::searcher(&pool, &Registry::for_process())
        .await
        .unwrap();
    let across = searcher
        .matching_ids("\"0\u{1f}zeta\"", "ticket")
        .await
        .unwrap()
        .unwrap();
    assert!(!across.contains(&id), "no name holds 0␟zeta: {across:?}");
    let within = searcher
        .matching_ids("zeta", "ticket")
        .await
        .unwrap()
        .unwrap();
    assert!(within.contains(&id), "a name holds zeta");
}

/// A change to the declarations that reaches tickets drops every card, and
/// the reads walk until the fill writes them again, under the new paths. A
/// fill writes only the tickets with no card, so a card a sync wrote while it
/// ran is left as that sync wrote it.
#[tokio::test]
async fn a_declaration_change_drops_the_cards_and_the_fill_writes_them_again() {
    let pool = scratch("item-card-declarations").await;
    let jira = source(&pool, "jira").await;
    upsert(&pool, &jira, &jira_tickets()).await;
    let count = async |pool: &PgPool| -> i64 {
        sqlx::query_scalar("select count(*) from sync.item_card")
            .fetch_one(pool)
            .await
            .unwrap()
    };
    assert_eq!(count(&pool).await, 4);

    // Another adapter's change that does not reach tickets keeps them.
    sqlx::query(
        "update sync.parent_declaration
            set payload_paths = payload_paths || '[]'::jsonb || jsonb_build_array(jsonb_build_object('kind', 'nothing'))
          where adapter_kind = 'kuma'",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(count(&pool).await, 4, "kuma's declarations reach no ticket");

    sqlx::query(
        "update sync.parent_declaration set payload_paths = payload_paths || '[]'::jsonb
          where adapter_kind = 'jira' and false",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(count(&pool).await, 4, "a statement that changed nothing");

    // Jira's declarations as the binary has them, written again changed.
    sqlx::query(
        "update sync.parent_declaration
            set payload_paths = (select jsonb_agg(case when kp->>'kind' = 'ticket'
                                   then kp || '{\"priority\": [[\"fields\", \"status\", \"name\"]]}'::jsonb
                                   else kp end)
                                   from jsonb_array_elements(payload_paths) kp)
          where adapter_kind = 'jira'",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(count(&pool).await, 0, "jira's change reaches its tickets");
    let read = both(&pool, &jira).await;
    assert!(read.iter().all(|(_, _, stored)| stored.is_none()));

    // The stored declarations are the binary's again (bring-up writes them),
    // the cards are dropped once more, and the fill writes them under them.
    declared(&pool).await;
    knobas_core::item_card::fill(&pool).await.unwrap();
    assert_stored_is_walked(&both(&pool, &jira).await, "filled");

    let id = format!("{jira}:PAY-1");
    sqlx::query("update sync.item_card set status = 'Synced meanwhile' where entity_id = $1")
        .bind(&id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("delete from sync.item_card where entity_id = $1")
        .bind(format!("{jira}:PAY-2"))
        .execute(&pool)
        .await
        .unwrap();
    knobas_core::item_card::fill(&pool).await.unwrap();
    let status: String =
        sqlx::query_scalar("select status from sync.item_card where entity_id = $1")
            .bind(&id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(status, "Synced meanwhile", "a card that was there is kept");
    assert_eq!(count(&pool).await, 4, "the one with none is written");
}

/// #2774: an adapter that declares tickets, installed while the app runs,
/// changes the stored declarations, and that change drops every ticket's
/// card, every source's. Only bring-up filled them, so the Tickets board read
/// every ticket's payload until the next start: 750 ms where it read 33 off
/// the cards, on Björn's scale. What an install, an update or an uninstall
/// runs after it ([`knobas_app::sources::adapters_changed`]) stores the
/// declarations and fills the cards again, and the board reads off them.
#[tokio::test]
async fn an_adapter_installed_while_the_app_runs_has_the_cards_filled_again() {
    // Its own database: it changes the declarations every other test binds.
    let pool = scratch("item-card-installed-while-running").await;
    let jira = source(&pool, "jira").await;
    upsert(&pool, &jira, &jira_tickets()).await;
    mark_whole(&pool).await;
    let registry = Registry::default();
    let whole = async |registry: &Registry| -> bool {
        let declared = knobas_app::sources::paths::declared_paths(&pool, registry)
            .await
            .unwrap()
            .as_param();
        is_whole(&pool, &jira, &declared).await
    };
    assert!(whole(&registry).await);

    registry.add(knobas_wasm_host::load_fixture()).unwrap();
    knobas_app::sources::adapters_changed(&pool, &registry).await;
    let stored: Vec<String> =
        sqlx::query_scalar("select adapter_kind from sync.parent_declaration")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert!(stored.contains(&"wasm-fixture".to_owned()), "{stored:?}");
    assert!(
        whole(&registry).await,
        "the cards the declaration change dropped are written again and marked whole"
    );
}

/// #2774: two adapter changes close together (an install, then another,
/// before the first's background store and fill are done) run their
/// [`knobas_app::sources::adapters_changed`] at once. The database keeps
/// them apart: the second store waits on the first's declaration row, the
/// declaration trigger takes the cards' key exclusive while each fill batch
/// takes it shared, and a batch writes only the cards no one wrote. Both
/// end, nothing deadlocks, and the cards are whole under what is stored.
#[tokio::test(flavor = "multi_thread")]
async fn two_adapter_changes_at_once_both_end_with_the_cards_whole() {
    // Its own database: it changes the declarations every other test binds.
    let pool = scratch("item-card-two-changes-at-once").await;
    let jira = source(&pool, "jira").await;
    upsert(&pool, &jira, &jira_tickets()).await;
    mark_whole(&pool).await;
    let registry = Registry::default();
    registry.add(knobas_wasm_host::load_fixture()).unwrap();
    let both = async {
        tokio::join!(
            knobas_app::sources::adapters_changed(&pool, &registry),
            knobas_app::sources::adapters_changed(&pool, &registry),
        )
    };
    tokio::time::timeout(std::time::Duration::from_secs(60), both)
        .await
        .expect("both changes end");
    let declared = knobas_app::sources::paths::declared_paths(&pool, &registry)
        .await
        .unwrap()
        .as_param();
    assert!(
        is_whole(&pool, &jira, &declared).await,
        "the cards are whole under the stored declarations"
    );
}

/// Mark the whole sources (`sync.mark_cards_whole`, migration `0089`), again
/// while another test's write holds the key it takes or does nothing under.
pub(crate) async fn mark_whole(pool: &PgPool) {
    for _ in 0..200 {
        if knobas_core::item_card::mark_whole(pool).await.unwrap() {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    panic!("the key stayed held for four seconds");
}

/// Whether `source` is whole under the key `declared` gives it.
async fn is_whole(pool: &PgPool, source: &str, declared: &sqlx::types::Json<Value>) -> bool {
    sqlx::query_scalar(
        "select exists (select from sync.card_whole w
                         where w.source_id = $1 and w.paths_key = sync.card_key($2::jsonb -> $1))",
    )
    .bind(source)
    .bind(declared)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// The board off the cards alone (migration `0089`) is the board joined,
/// row for row and in the same order, on one snapshot: with lanes by every
/// field and without, cut and whole, narrowed to some ids and not, a project
/// room, dates that tie, a withdrawn ticket. Where a source of the scope is
/// not whole it answers one row of no ticket's id, and nothing else, and the
/// fill makes it whole again.
#[tokio::test]
async fn the_board_off_the_cards_alone_is_the_board_joined() {
    // Its own database: another test's fill would give back the card this
    // one takes away, and mark its source whole, before it reads the board
    // (#2548); and its own fill reaches every other test's cards.
    let pool = scratch("item-card-board-joined").await;
    let jira = source(&pool, "jira").await;
    let gitea = source(&pool, "gitea").await;
    upsert(&pool, &jira, &jira_tickets()).await;
    upsert(&pool, &gitea, &gitea_tickets()).await;
    let more: Vec<(String, String, Value)> = (10..22)
        .map(|n| {
            let key = format!("PAY-{n}");
            let status = if n % 3 == 0 { "Done" } else { "To Do" };
            let payload = json!({ "key": key, "fields": { "status": { "name": status },
                "project": { "key": if n % 2 == 0 { "PAY" } else { "OPS" }, "name": "Payments" },
                "labels": if n % 4 == 0 { json!(["backend"]) } else { json!([]) } } });
            (key.clone(), format!("Ticket {n}"), payload)
        })
        .collect();
    let rows: Vec<(&str, &str, Value)> = more
        .iter()
        .map(|(k, t, p)| (k.as_str(), t.as_str(), p.clone()))
        .collect();
    upsert(&pool, &jira, &rows).await;
    sqlx::query(
        "update sync.item set item_updated_at = timestamptz '2026-11-01' + ((right(entity_id, 2)::int / 2) || ' hours')::interval
          where source_id = $1 and entity_id ~ 'PAY-1[0-9]$|PAY-2[01]$'",
    )
    .bind(&jira)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("update knobas.entity set deleted_at = now() where id = $1")
        .bind(format!("{jira}:PAY-11"))
        .execute(&pool)
        .await
        .unwrap();
    let sources = vec![jira.clone(), gitea.clone()];
    let ids: Vec<String> = sqlx::query_scalar(
        "select entity_id from sync.item where source_id = any($1) order by entity_id",
    )
    .bind(&sources)
    .fetch_all(&pool)
    .await
    .unwrap();
    let declared = declarations(&pool).await.as_param();
    let narrowed: Vec<String> = ids.iter().step_by(2).cloned().collect();
    mark_whole(&pool).await;
    assert!(is_whole(&pool, &jira, &declared).await);
    assert!(is_whole(&pool, &gitea, &declared).await);

    // Every shape of the board, each as `(statement joined, off the cards)`
    // and the binds `$1` to `$7`.
    type Binds = (
        Option<Vec<String>>,
        Option<Vec<String>>,
        Option<String>,
        Option<i64>,
        Option<String>,
        Option<i64>,
    );
    let mut shapes: Vec<(&str, &str, Binds)> = Vec::new();
    for only in [None, Some(narrowed.clone())] {
        for per_column in [None, Some(1_i64), Some(3)] {
            shapes.push((
                knobas_core::mini_board::planned_statement_unlaned(),
                knobas_core::mini_board::planned_statement_unlaned_carded(),
                (
                    only.clone(),
                    Some(sources.clone()),
                    None,
                    per_column,
                    None,
                    None,
                ),
            ));
            for lane in ["epic", "label", "assignee", "priority", "issuetype"] {
                for first in [None, Some(1_i64)] {
                    shapes.push((
                        knobas_core::mini_board::planned_statement(),
                        knobas_core::mini_board::planned_statement_carded(),
                        (
                            only.clone(),
                            Some(sources.clone()),
                            None,
                            per_column,
                            Some(lane.to_owned()),
                            first,
                        ),
                    ));
                }
            }
        }
    }
    // A project room, within its source; one source alone.
    shapes.push((
        knobas_core::mini_board::planned_statement_unlaned(),
        knobas_core::mini_board::planned_statement_unlaned_carded(),
        (
            None,
            Some(vec![jira.clone()]),
            Some("PAY".to_owned()),
            Some(3),
            None,
            None,
        ),
    ));
    shapes.push((
        knobas_core::mini_board::planned_statement_unlaned(),
        knobas_core::mini_board::planned_statement_unlaned_carded(),
        (None, Some(vec![gitea.clone()]), None, None, None, None),
    ));

    // Each row as text, its laned board's column counts as a set: neither
    // statement orders them, and the board places its columns itself.
    // `paged`: the statement past a page, asked `Page::default()`.
    let read = async |statement: &str, binds: &Binds, paged: bool, tx: &mut sqlx::PgConnection| {
        let query = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(format!(
            "select (to_jsonb(t) - 'column_totals')::text || ' ' || coalesce((select string_agg(x::text, ',' order by x::text)
                       from jsonb_array_elements(t.column_totals) x), '')
               from ({statement}) t"
        )))
        .bind(&binds.0)
        .bind(&binds.1)
        .bind(&binds.2)
        .bind(&declared)
        .bind(binds.3)
        .bind(&binds.4)
        .bind(binds.5);
        if paged {
            query.bind(default_page()).fetch_all(tx).await
        } else {
            query.fetch_all(tx).await
        }
        .unwrap()
    };
    // `unwhole`: the sources not whole; a scope with one answers one row.
    let hold = async |when: &str, unwhole: Option<&str>| {
        let mut tx = pool.begin().await.unwrap();
        sqlx::query("set transaction isolation level repeatable read")
            .execute(&mut *tx)
            .await
            .unwrap();
        for (joined, carded, binds) in &shapes {
            let expected = read(joined, binds, false, &mut tx).await;
            let got = read(carded, binds, false, &mut tx).await;
            // The paged statements asked `Page::default()` answer each the
            // same rows as the first (the ux18 Windows pass): a read with no
            // page sends ux17's statement and loses nothing by it.
            assert_eq!(
                read(paged_of(joined), binds, true, &mut tx).await,
                expected,
                "{when}: paged joined, {binds:?}"
            );
            assert_eq!(
                read(paged_of(carded), binds, true, &mut tx).await,
                got,
                "{when}: paged off the cards, {binds:?}"
            );
            let whole = unwhole.is_none_or(|source| {
                !binds
                    .1
                    .as_ref()
                    .is_some_and(|sources| sources.iter().any(|s| s == source))
            });
            if whole {
                assert!(!expected.is_empty(), "{when}: {binds:?}");
                assert_eq!(got, expected, "{when}: {binds:?}");
            } else {
                assert!(
                    got.len() == 1 && got[0].contains(r#""entity_id": "", "#),
                    "{when}: one row of no ticket's id: {got:?}"
                );
            }
        }
    };
    hold("every card stored", None).await;

    // A title and a date a write changed without the payload: the card's.
    sqlx::query(
        "update sync.item set title = 'Renamed alone', item_updated_at = timestamptz '2026-11-02'
          where entity_id = $1",
    )
    .bind(format!("{jira}:PAY-12"))
    .execute(&pool)
    .await
    .unwrap();
    hold("a title changed alone", None).await;

    sqlx::query("delete from sync.item_card where entity_id = $1")
        .bind(format!("{jira}:PAY-13"))
        .execute(&pool)
        .await
        .unwrap();
    assert!(!is_whole(&pool, &jira, &declared).await, "a card deleted");
    assert!(
        is_whole(&pool, &gitea, &declared).await,
        "the other source's"
    );
    hold("one card gone", Some(&jira)).await;

    knobas_core::item_card::fill(&pool).await.unwrap();
    mark_whole(&pool).await;
    assert!(is_whole(&pool, &jira, &declared).await, "filled");
    hold("filled", None).await;
}

/// A source stays whole across the writes that keep each ticket's card
/// (a ticket written, rewritten, renamed alone, deleted, made another kind)
/// and stops being whole at the first one that leaves a ticket without its
/// card under the key, which a mark finds and keeps.
#[tokio::test]
async fn a_source_is_whole_while_every_ticket_has_its_card() {
    // Its own database: it gives its source another adapter for a while,
    // which changes the declarations every other test binds, and no other
    // test's mark or write meets its own.
    let pool = scratch("item-card-whole").await;
    let jira = source(&pool, "jira").await;
    upsert(&pool, &jira, &jira_tickets()).await;
    let declared = declarations(&pool).await.as_param();
    assert!(
        !is_whole(&pool, &jira, &declared).await,
        "nothing marked it"
    );
    mark_whole(&pool).await;
    assert!(is_whole(&pool, &jira, &declared).await);

    let more = [(
        "PAY-40",
        "Written after the mark",
        json!({ "key": "PAY-40", "fields": { "status": { "name": "To Do" } } }),
    )];
    upsert(&pool, &jira, &more).await;
    assert!(is_whole(&pool, &jira, &declared).await, "a ticket written");
    let renamed = [(
        "PAY-40",
        "Written again",
        json!({ "key": "PAY-40", "fields": { "status": { "name": "Done" } } }),
    )];
    upsert(&pool, &jira, &renamed).await;
    assert!(
        is_whole(&pool, &jira, &declared).await,
        "a ticket rewritten"
    );
    sqlx::query("update sync.item set title = 'Renamed' where entity_id = $1")
        .bind(format!("{jira}:PAY-40"))
        .execute(&pool)
        .await
        .unwrap();
    let card: (String, String) =
        sqlx::query_as("select title, words from sync.item_card where entity_id = $1")
            .bind(format!("{jira}:PAY-40"))
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        card,
        ("Renamed".to_owned(), "pay-40\u{1f}renamed".to_owned())
    );
    assert!(is_whole(&pool, &jira, &declared).await, "a ticket renamed");
    sqlx::query("delete from sync.item where entity_id = $1")
        .bind(format!("{jira}:PAY-40"))
        .execute(&pool)
        .await
        .unwrap();
    assert!(is_whole(&pool, &jira, &declared).await, "a ticket deleted");
    sqlx::query("update sync.item set kind = 'page' where entity_id = $1")
        .bind(format!("{jira}:PAY-2"))
        .execute(&pool)
        .await
        .unwrap();
    assert!(
        is_whole(&pool, &jira, &declared).await,
        "a ticket made a page"
    );

    // A card gone from under its ticket.
    sqlx::query("delete from sync.item_card where entity_id = $1")
        .bind(format!("{jira}:PAY-1"))
        .execute(&pool)
        .await
        .unwrap();
    assert!(!is_whole(&pool, &jira, &declared).await, "a card deleted");
    mark_whole(&pool).await;
    assert!(
        !is_whole(&pool, &jira, &declared).await,
        "a mark finds the ticket without its card"
    );
    knobas_core::item_card::fill(&pool).await.unwrap();
    assert!(is_whole(&pool, &jira, &declared).await, "the fill marks it");

    // A ticket written while its source's declarations give it no card under
    // the key the board reads: its card is under another, so the board's is
    // not whole.
    sqlx::query("update knobas.source_config set kind = 'gitea' where id = $1")
        .bind(&jira)
        .execute(&pool)
        .await
        .unwrap();
    upsert(&pool, &jira, &more).await;
    assert!(
        !is_whole(&pool, &jira, &declared).await,
        "a ticket with no card under jira's key"
    );
    sqlx::query("update knobas.source_config set kind = 'jira' where id = $1")
        .bind(&jira)
        .execute(&pool)
        .await
        .unwrap();
}

/// **A fill with nothing to write is one read** (the ux18 pass, 2026-11-17),
/// as `item_row`'s: with every ticket's card written by the triggers the
/// fill runs no batch; one ticket without its card, and it walks and writes
/// it again.
#[tokio::test]
async fn a_fill_with_every_card_written_runs_no_batch() {
    let pool = scratch("item-card-owed").await;
    let jira = source(&pool, "jira").await;
    upsert(&pool, &jira, &jira_tickets()).await;
    assert_eq!(
        knobas_core::item_card::fill(&pool).await.unwrap(),
        0,
        "nothing owed, no batch"
    );
    let ticket = format!("{jira}:PAY-900");
    let cards = async || -> i64 {
        sqlx::query_scalar("select count(*) from sync.item_card c join sync.item i using (entity_id) where i.source_id = $1")
            .bind(&jira)
            .fetch_one(&pool)
            .await
            .unwrap()
    };
    let had = cards().await;
    assert!(had > 0);
    upsert(
        &pool,
        &jira,
        &[(
            "PAY-900",
            "One more",
            json!({ "key": "PAY-900", "fields": {} }),
        )],
    )
    .await;
    sqlx::query("delete from sync.item_card where entity_id = $1")
        .bind(&ticket)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(cards().await, had);
    assert!(
        knobas_core::item_card::fill(&pool).await.unwrap() > 0,
        "owed one"
    );
    assert_eq!(cards().await, had + 1, "written again");
    assert_eq!(knobas_core::item_card::fill(&pool).await.unwrap(), 0);
}

/// `Page::default()` as the cards statement binds it (`$8`).
fn default_page() -> sqlx::types::Json<serde_json::Value> {
    sqlx::types::Json(serde_json::to_value(knobas_core::mini_board::Page::default()).unwrap())
}

/// The paged statement of a first-cards statement.
fn paged_of(statement: &str) -> &'static str {
    use knobas_core::mini_board as mb;
    [
        (mb::planned_statement(), mb::planned_statement_paged()),
        (
            mb::planned_statement_unlaned(),
            mb::planned_statement_unlaned_paged(),
        ),
        (
            mb::planned_statement_carded(),
            mb::planned_statement_carded_paged(),
        ),
        (
            mb::planned_statement_unlaned_carded(),
            mb::planned_statement_unlaned_carded_paged(),
        ),
    ]
    .into_iter()
    .find(|(first, _)| *first == statement)
    .map(|(_, paged)| paged)
    .expect("a first-cards statement")
}
