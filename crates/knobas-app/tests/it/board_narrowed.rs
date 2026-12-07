//! A filter typed into Tickets narrows the board's own scan (the broad-keys
//! pass of PR #2479, 2026-11-13): the search's predicates go into the board's
//! statement (`knobas_search::Narrowing`, a
//! `knobas_core::mini_board::CardsNarrowing`), where the filter was two
//! statements, the search's ids and then the board of them.
//!
//! Held here to those two statements, which are still in the tree: the ids
//! ([`knobas_search::Narrowing::ids`]) and the board of exactly those tickets
//! ([`knobas_core::mini_board::Scope::only`]). Every word and key the grammar
//! has, each alone, left out and beside another, on a board with lanes and
//! without, cut and whole, narrowed to some ids too, with every ticket's card
//! stored, a third gone and none, under the declarations the database stored
//! and under ones it never stored (where every key and field walks the
//! payload), and under declarations that are not the search's, where the
//! narrowing reads its ids first.

use knobas_app::sources::Registry;
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::item_card::{gitea_tickets, jira_tickets, mock_tickets, pool, source, upsert};

/// Twelve more Jira tickets: two statuses, three priorities, a label on
/// every other one, an assignee on two in three, and in sprints active or
/// not, so each key keeps some and leaves some.
fn more_jira() -> Vec<(String, String, Value)> {
    (10..22)
        .map(|n| {
            let key = format!("PAY-{n}");
            let status = if n % 3 == 0 { "Done" } else { "To Do" };
            let priority = ["High", "Low", "Medium"][n % 3];
            let mut fields = json!({
                "status": { "name": status },
                "priority": { "name": priority },
                "issuetype": { "name": if n % 2 == 0 { "Story" } else { "Bug" } },
                "labels": if n % 2 == 0 { json!(["backend"]) } else { json!([]) },
            });
            if n % 3 != 1 {
                fields["assignee"] = json!({ "name": if n % 2 == 0 { "mara" } else { "jonas" } });
            }
            if n % 4 == 0 {
                fields["parent"] = json!({ "key": "PAY-0" });
            }
            let payload = json!({
                "key": key,
                "fields": fields,
                "sprints": if n % 5 == 0 { json!([{ "state": "active" }]) } else { json!([]) },
            });
            (key.clone(), format!("Ticket {n} payout"), payload)
        })
        .collect()
}

/// The mirror every read below is asked of: three sources' tickets (Jira,
/// Gitea, the mock adapter), dates that tie, one ticket withdrawn, and a
/// fourth source, switched off, whose ticket every word here matches.
/// `(sources, ids)`, the ids of every ticket written.
async fn mirror(pool: &PgPool) -> (Vec<String>, Vec<String>) {
    let jira = source(pool, "jira").await;
    let gitea = source(pool, "gitea").await;
    let mock = source(pool, "mock").await;
    let off = source(pool, "jira").await;
    upsert(pool, &jira, &jira_tickets()).await;
    upsert(pool, &gitea, &gitea_tickets()).await;
    upsert(pool, &mock, &mock_tickets()).await;
    let more = more_jira();
    let rows: Vec<(&str, &str, Value)> = more
        .iter()
        .map(|(k, t, p)| (k.as_str(), t.as_str(), p.clone()))
        .collect();
    upsert(pool, &jira, &rows).await;
    upsert(
        pool,
        &off,
        &[(
            "PAY-1",
            "Retry the payout, mara",
            json!({ "key": "PAY-1", "fields": { "status": { "name": "To Do" },
                "priority": { "name": "High" }, "assignee": { "name": "mara" } } }),
        )],
    )
    .await;
    // Dated in pairs: ties the cut must break by id. Two of them older than
    // a week, for `updated:` and `assigned:`.
    sqlx::query(
        "update sync.item
            set item_updated_at = now() - ((right(entity_id, 2)::int / 2) || ' hours')::interval
                                  - case when right(entity_id, 2)::int > 19
                                         then interval '30 days' else interval '0' end
          where source_id = $1 and entity_id ~ 'PAY-1[0-9]$|PAY-2[01]$'",
    )
    .bind(&jira)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("update knobas.entity set deleted_at = now() where id = $1")
        .bind(format!("{jira}:PAY-11"))
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("update knobas.source_config set enabled = false where id = $1")
        .bind(&off)
        .execute(pool)
        .await
        .unwrap();
    // The reader is `mara` on the Jira source, so `@me` is somebody.
    sqlx::query("update knobas.source_config set config = $2 where id = $1")
        .bind(&jira)
        .bind(json!({ "username": "MARA" }))
        .execute(pool)
        .await
        .unwrap();
    let sources = vec![jira, gitea, mock, off];
    let ids: Vec<String> = sqlx::query_scalar(
        "select entity_id from sync.item where source_id = any($1) order by entity_id",
    )
    .bind(&sources)
    .fetch_all(pool)
    .await
    .unwrap();
    (sources, ids)
}

/// The cards of `sources` on the board `raw` narrows, by id, sorted.
async fn keyed_board(
    pool: &PgPool,
    sources: &[String],
    raw: &str,
    picker: Option<&knobas_search::picker::Picker>,
) -> Vec<String> {
    let registry = Registry::for_process();
    let board = knobas_app::commands::entity::mini_board_laned(
        pool,
        &registry,
        knobas_app::commands::entity::Room {
            picker,
            ..knobas_app::commands::entity::Room::default()
        },
        None,
        Some(raw),
        None,
    )
    .await
    .unwrap();
    let mut ids: Vec<String> = board
        .columns
        .iter()
        .flat_map(|column| column.cards.iter())
        .filter(|card| sources.contains(&card.source_id))
        .map(|card| card.entity_id.clone())
        .collect();
    ids.sort();
    ids
}

/// **A key typed with a space or none narrows the board as the key does**
/// (ux25): with the launcher's picker handed to the command, `pay1`,
/// `pay_1` and `pay.1` draw what `PAY-1` draws, and `pay 1` what it drew
/// before and that too. Without a picker no key is read.
#[tokio::test]
async fn a_key_typed_with_a_space_or_none_narrows_the_board_as_the_key_does() {
    let pool = pool().await;
    let (sources, _) = mirror(&pool).await;
    let picker = knobas_search::picker::Picker::default();
    picker.reload(&pool).await.unwrap();
    let dashed = keyed_board(&pool, &sources, "PAY-1", Some(&picker)).await;
    assert!(!dashed.is_empty());
    for raw in ["pay1", "pay_1", "pay.1", "PAY1"] {
        assert_eq!(
            keyed_board(&pool, &sources, raw, Some(&picker)).await,
            dashed,
            "{raw}"
        );
    }
    let spaced = keyed_board(&pool, &sources, "pay 1", Some(&picker)).await;
    let before = keyed_board(&pool, &sources, "pay 1", None).await;
    assert!(dashed.iter().all(|id| spaced.contains(id)), "{spaced:?}");
    assert!(before.iter().all(|id| spaced.contains(id)), "{spaced:?}");
    assert!(keyed_board(&pool, &sources, "pay1", None).await.is_empty());
}
