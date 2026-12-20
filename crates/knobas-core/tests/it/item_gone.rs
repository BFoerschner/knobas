//! What a reader is told who writes about an item that expired and was deleted
//! (#3138): while the panel was still open on it, or in the very instant a
//! batch deletes it. It is a refusal in words or a record without it, never a
//! record that names nothing and never a fault.

use std::future::Future;
use std::time::Duration;

use knobas_core::entity::EntityRef;
use knobas_core::start_work::{self, PlannedStep, Step};
use knobas_core::{CoreError, context, link, note};
use sqlx::PgPool;

const ACTOR: &str = "mara";

/// A ticket and a page, in a database of this test's own.
async fn yard(label: &str) -> (PgPool, EntityRef, EntityRef) {
    let pool = knobas_db::test_util::scratch_database(label)
        .await
        .pool(5)
        .await
        .unwrap();
    let (ticket, page) = (
        EntityRef::new("jira", "PAY-231"),
        EntityRef::new("confluence", "payouts"),
    );
    for (id, kind) in [(&ticket, "ticket"), (&page, "page")] {
        sqlx::query("insert into knobas.entity (id, kind, title) values ($1, $2, 'Payouts')")
            .bind(id.to_string())
            .bind(kind)
            .execute(&pool)
            .await
            .unwrap();
    }
    (pool, ticket, page)
}

/// Run `write` while a batch deletes `id`: the batch has the row, the write
/// waits for it, and then the batch commits.
async fn while_deleted<T>(pool: &PgPool, id: &EntityRef, write: impl Future<Output = T>) -> T {
    let mut batch = pool.begin().await.unwrap();
    sqlx::query("delete from knobas.entity where id = $1")
        .bind(id.to_string())
        .execute(&mut *batch)
        .await
        .unwrap();
    let commit = async {
        tokio::time::timeout(Duration::from_secs(20), async {
            while !sqlx::query_scalar::<_, bool>(
                "select exists (select 1 from pg_locks l
                   join pg_stat_activity a on a.pid = l.pid
                  where not l.granted and a.datname = current_database())",
            )
            .fetch_one(pool)
            .await
            .unwrap()
            {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("the write waits for the batch");
        batch.commit().await.unwrap();
    };
    tokio::join!(write, commit).0
}

async fn count(pool: &PgPool, table: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!("select count(*) from {table}")))
        .fetch_one(pool)
        .await
        .unwrap()
}

fn plan() -> Vec<PlannedStep> {
    vec![PlannedStep {
        step: Step::CreateBranch,
        payload: serde_json::json!({}),
    }]
}

#[tokio::test]
async fn a_link_to_an_item_being_deleted_is_refused_in_words() {
    let (pool, ticket, page) = yard("gone-link").await;
    let drawn = while_deleted(
        &pool,
        &page,
        link::create(
            &pool,
            &ticket,
            &page,
            "related",
            link::Origin::Manual,
            None,
            ACTOR,
        ),
    )
    .await;
    assert!(
        matches!(drawn, Err(CoreError::EndpointMissing)),
        "{drawn:?}"
    );
    assert_eq!(count(&pool, "knobas.link").await, 0);
}

/// A note saves itself as it is typed: it is kept, without the link.
#[tokio::test]
async fn a_note_that_names_an_item_being_deleted_is_saved_without_the_link() {
    let (pool, _, page) = yard("gone-note").await;
    let written = note::create(&pool, "Standup", "", &[], ACTOR)
        .await
        .unwrap();
    let id = EntityRef::parse(&written.id).unwrap();
    let body = format!("see [[{page}]]");
    let saved = while_deleted(
        &pool,
        &page,
        note::save(&pool, &id, "Standup", &body, ACTOR),
    )
    .await
    .unwrap()
    .expect("the note is there");
    assert_eq!(saved.body_md, body);
    assert_eq!(count(&pool, "knobas.link").await, 0);
    let refs = note::refs_of(&pool, &id).await.unwrap();
    assert!(refs[0].target.is_none(), "drawn as unresolved");
}

/// So is one born with a link.
#[tokio::test]
async fn a_note_born_on_an_item_being_deleted_is_saved_without_the_link() {
    let (pool, _, page) = yard("gone-born").await;
    let born = [note::BornLink {
        target: page.clone(),
        relation: "related".to_owned(),
    }];
    while_deleted(
        &pool,
        &page,
        note::create(&pool, "Standup", "Blocker: none.", &born, ACTOR),
    )
    .await
    .unwrap();
    assert_eq!(count(&pool, "knobas.note").await, 1);
    assert_eq!(count(&pool, "knobas.link").await, 0);
}

#[tokio::test]
async fn a_start_of_work_on_a_ticket_being_deleted_plans_nothing() {
    let (pool, ticket, _) = yard("gone-start").await;
    let planned = while_deleted(&pool, &ticket, start_work::plan(&pool, &ticket, &plan())).await;
    assert!(
        matches!(&planned, Err(CoreError::Gone(id)) if *id == ticket.to_string()),
        "{planned:?}"
    );
    assert_eq!(count(&pool, "knobas.start_work_step").await, 0);
}

/// A job on it is not made, as for an id that never was: the caller says so.
#[tokio::test]
async fn a_job_on_an_item_being_deleted_is_not_made() {
    let (pool, ticket, _) = yard("gone-job").await;
    let declarations = knobas_core::payload::Declarations::default();
    let made = while_deleted(
        &pool,
        &ticket,
        context::promote(&pool, &ticket, &declarations),
    )
    .await
    .unwrap();
    assert!(made.is_none());
    assert_eq!(count(&pool, "knobas.context").await, 0);
}

/// A detection that proposes a link to an item while it is deleted is asked
/// again, and the rules after it are still asked.
#[tokio::test]
async fn a_detection_overtaken_by_a_delete_is_asked_again() {
    let (pool, ticket, _) = yard("gone-detection").await;
    for sql in [
        "insert into knobas.entity (id, kind, title)
         values ('gitea:payouts@feature/PAY-231', 'branch', 'feature/PAY-231')",
        "insert into sync.item (entity_id, source_id, kind, title, payload)
         values ('jira:PAY-231', 'jira', 'ticket', 'Payouts', '{}'),
                ('gitea:payouts@feature/PAY-231', 'gitea', 'branch', 'feature/PAY-231', '{}')",
    ] {
        sqlx::query(sql).execute(&pool).await.unwrap();
    }
    assert_eq!(
        knobas_core::suggest::detect(&pool).await.unwrap(),
        1,
        "the branch names the ticket"
    );
    sqlx::query("delete from knobas.link")
        .execute(&pool)
        .await
        .unwrap();

    let found = while_deleted(&pool, &ticket, knobas_core::suggest::detect(&pool)).await;
    assert_eq!(found.unwrap(), 0);
}
