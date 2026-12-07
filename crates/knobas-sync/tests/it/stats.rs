//! The numbers the status bar and the diagnostics view read.

use sqlx::PgPool;

async fn pool() -> PgPool {
    let pool = knobas_db::test_util::test_pool().await;
    knobas_db::migrate::run(&pool).await.unwrap();
    pool
}

/// The re-index button. `reindex index concurrently` cannot run inside a
/// transaction block, so it goes straight to the pool -- and the FTS index must
/// still answer afterwards, which is the thing worth asserting.
#[tokio::test]
async fn reindexing_leaves_the_fts_index_usable() {
    let pool = pool().await;
    let id = format!("reidx-{}", uuid::Uuid::new_v4().simple());
    let entity = format!("{id}:R-1");
    sqlx::query("insert into knobas.entity (id, kind, title) values ($1, 'ticket', 'sepa retry')")
        .bind(&entity)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "insert into sync.item (entity_id, source_id, kind, title, body_text, payload)
         values ($1, $2, 'ticket', 'sepa retry', 'retry the sepa payouts', '{}'::jsonb)",
    )
    .bind(&entity)
    .bind(&id)
    .execute(&pool)
    .await
    .unwrap();

    knobas_sync::stats::reindex_fts(&pool).await.unwrap();

    // A row that *should* match, so a rebuild that left the index unusable --
    // or rebuilt the wrong one -- shows up as zero rather than as "0 >= 0".
    let (n,): (i64,) = sqlx::query_as(
        "select count(*) from sync.item, websearch_to_tsquery('english', $1) q
          where fts @@ q and source_id = $2",
    )
    .bind("sepa retry")
    .bind(&id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(n, 1, "the index still answers the query it was rebuilt for");
}
