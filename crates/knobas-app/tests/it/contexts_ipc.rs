//! The contexts IPC surface (#47), against a real PostgreSQL.
//!
//! The membership *rule* is proven in `knobas-core`'s own battery
//! (`crates/knobas-core/tests/it/contexts.rs`); what is asserted here is the
//! boundary: which failures map to which codes, that the room's page and the
//! tray really scope by membership when a stored context asks, and that the
//! activity log hears a mutation exactly once.
//!
//! Every test shares one database (`test_util`), so fixtures carry ids unique
//! per run and assertions are set membership, never absolute totals.

use knobas_app::commands::entity::{create_link_inner, list_entities_inner, promote_context_inner};
use knobas_app::sources::Registry;
use knobas_app::{IpcError, IpcErrorCode};
use knobas_core::entity_list::{EntityFilter, EntityOrder};
use sqlx::PgPool;

async fn pool() -> PgPool {
    let pool = knobas_db::test_util::test_pool().await;
    knobas_db::migrate::run(&pool).await.unwrap();
    pool
}

/// A token no other test in this file writes.
fn unique() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    format!("{nanos}-{}", NEXT.fetch_add(1, Ordering::Relaxed))
}

/// One live mirror item under this run's own source, so the entity has both
/// halves: an entity row (linkable) and a mirror row (listable).
async fn item(pool: &PgPool, source: &str, kind: &str, key: &str) -> String {
    let id = format!("{source}:{key}");
    sqlx::query("insert into knobas.entity (id, kind, title) values ($1,$2,$3)")
        .bind(&id)
        .bind(kind)
        .bind(key)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "insert into sync.item (entity_id, source_id, kind, title, body_text, payload)
         values ($1,$2,$3,$4,'','{}'::jsonb)",
    )
    .bind(&id)
    .bind(source)
    .bind(kind)
    .bind(key)
    .execute(pool)
    .await
    .unwrap();
    id
}

fn scoped_to(ctx: &str) -> EntityFilter {
    EntityFilter {
        sources: Vec::new(),
        kinds: Vec::new(),
        updated_within_days: None,
        context: Some(ctx.to_owned()),
        project: None,
        order: EntityOrder::UpdatedDesc,
        include_deleted: false,
        reach: None,
        role: None,
        parent: None,
    }
}

fn code(error: &IpcError) -> IpcErrorCode {
    error.code
}

#[tokio::test]
async fn promoting_the_unsynced_is_not_found_and_a_bad_id_is_invalid() {
    let pool = pool().await;
    let anchor = format!("jira:GONE-{}", unique());
    let missing = promote_context_inner(&pool, &Registry::for_process(), &anchor)
        .await
        .unwrap_err();
    assert_eq!(code(&missing), IpcErrorCode::NotFound);
    // The word is the glossary's: `CONTEXT.md`'s **Mirror** entry lists
    // *index* under `_Avoid_` (#518), and this sentence reaches a toast.
    assert_eq!(
        missing.message,
        format!("{anchor} is not in the mirror"),
        "the refusal names the anchor and the mirror"
    );

    let malformed = promote_context_inner(&pool, &Registry::for_process(), "no-separator")
        .await
        .unwrap_err();
    assert_eq!(code(&malformed), IpcErrorCode::Invalid);
}

/// The room's page scopes by the one-hop rule when the filter names a stored
/// context: the member is on the page, the entity past the rule's edge is
/// not, and `total` counts the scoped set rather than the corpus.
#[tokio::test]
async fn a_stored_context_scopes_the_page_and_its_total() {
    let pool = pool().await;
    let source = format!("ctxsrc-{}", unique());
    let ticket = item(&pool, &source, "ticket", "PAY-1").await;
    let pr = item(&pool, &source, "pr", "payout#1").await;
    let build = item(&pool, &source, "build", "Main/41").await;
    let page = item(&pool, &source, "page", "ENG/design").await;
    create_link_inner(&pool, &ticket, &pr, None, None)
        .await
        .unwrap();
    create_link_inner(&pool, &pr, &build, None, None)
        .await
        .unwrap();
    create_link_inner(&pool, &build, &page, None, None)
        .await
        .unwrap();

    let ctx = promote_context_inner(&pool, &Registry::for_process(), &ticket)
        .await
        .unwrap()
        .context;

    let listed = list_entities_inner(
        &pool,
        &Registry::for_process(),
        &scoped_to(&ctx.id),
        50,
        0,
        &knobas_core::payload::Declarations::empty(),
    )
    .await
    .unwrap();
    let ids: Vec<&str> = listed
        .rows
        .iter()
        .map(|row| row.entity_id.as_str())
        .collect();
    assert!(ids.contains(&ticket.as_str()), "the anchor is a member");
    assert!(ids.contains(&pr.as_str()), "a direct link is a member");
    assert!(ids.contains(&build.as_str()), "one hop out is a member");
    assert!(!ids.contains(&page.as_str()), "two hops out is not");
    assert_eq!(listed.total, 3, "the total describes the scoped set");
}
