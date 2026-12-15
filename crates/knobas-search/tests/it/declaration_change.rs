//! A changed adapter's declarations, stored and worked off in counted batches
//! (#2980, migration `0112`).
//!
//! The boot screen waits on [`Searcher::declaring_with`] while it recomputes
//! what the new declarations change, and says how far it is from the counts it
//! reports. These tests hold what it reports, what it leaves behind, and what
//! the next start does with a recompute a quit cut off.
//!
//! The pull requests are Gitea's: its declarations give a pull request the
//! names of its base repository as parents, and a Gitea whose declarations
//! say nothing of parents gives none. Switching between the two is a change
//! of the part `sync.item_parent` reads.

use knobas_search::{Rereading, Searcher};
use knobas_source::SourceDescriptor;
use sqlx::PgPool;

const PULL_REQUESTS: usize = 25;

/// A database of the test's own: every test here writes Gitea's stored
/// declarations, which one database holds once.
async fn pool(label: &str) -> PgPool {
    let pool = knobas_db::test_util::scratch_database(label)
        .await
        .pool(4)
        .await
        .expect("a pool on the scratch database");
    sqlx::query(
        "insert into knobas.source_config (id, kind, display_name, base_url, auth_kind)
         values ('gitea', 'gitea', 'Gitea', 'http://x', 'Pat')",
    )
    .execute(&pool)
    .await
    .unwrap();
    pool
}

/// Gitea's declarations as the adapter ships them.
fn gitea() -> SourceDescriptor {
    knobas_source_gitea::descriptor_template()
}

/// Gitea's declarations with every parent taken out.
fn gitea_without_parents() -> SourceDescriptor {
    let mut descriptor = gitea();
    for kind in &mut descriptor.payload_paths {
        kind.parent.clear();
    }
    descriptor
}

/// `PULL_REQUESTS` pull requests, `o/r0#1` to `o/r24#1`, each into its own
/// repository.
async fn pull_requests(pool: &PgPool) {
    for n in 0..PULL_REQUESTS {
        let id = format!("gitea:o/r{n}#1");
        sqlx::query("insert into knobas.entity (id, kind, title) values ($1, 'pr', 'Retry')")
            .bind(&id)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query(
            "insert into sync.item (entity_id, source_id, kind, title, payload, item_updated_at)
             values ($1, 'gitea', 'pr', 'Retry', $2, '2026-12-01T09:00:00Z')",
        )
        .bind(&id)
        .bind(serde_json::json!({
            "number": 1,
            "base": { "ref": "main", "repo": { "full_name": format!("o/r{n}"), "name": format!("r{n}") } }
        }))
        .execute(pool)
        .await
        .unwrap();
    }
}

/// The pull requests that answer to their repository's full name.
async fn under_their_repository(pool: &PgPool) -> usize {
    let (count,): (i64,) = sqlx::query_as(
        "select count(distinct p.entity_id) from sync.item_parent p
          where p.entity_id like 'gitea:o/r%#1'
            and p.name = substr(p.entity_id, 7, strpos(p.entity_id, '#') - 7)",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    usize::try_from(count).unwrap()
}

#[tokio::test]
async fn a_changed_declaration_is_counted_batch_by_batch_to_the_end() {
    let pool = pool("declared_counted").await;
    Searcher::declaring(pool.clone(), [gitea_without_parents()])
        .await
        .unwrap();
    pull_requests(&pool).await;
    assert_eq!(
        under_their_repository(&pool).await,
        0,
        "no parent declared yet"
    );

    let mut seen = Vec::new();
    Searcher::declaring_with(pool.clone(), [gitea()], 10, |at: Rereading| seen.push(at))
        .await
        .unwrap();

    let total = u64::try_from(PULL_REQUESTS).unwrap();
    assert_eq!(
        seen,
        [
            Rereading { done: 0, total },
            Rereading { done: 10, total },
            Rereading { done: 20, total },
            Rereading { done: 25, total },
        ],
        "one count before the first batch and one after each"
    );
    assert_eq!(under_their_repository(&pool).await, PULL_REQUESTS);
}

#[tokio::test]
async fn declarations_that_did_not_change_reread_nothing() {
    let pool = pool("declared_unchanged").await;
    Searcher::declaring(pool.clone(), [gitea()]).await.unwrap();
    pull_requests(&pool).await;

    let mut seen = Vec::new();
    Searcher::declaring_with(pool.clone(), [gitea()], 10, |at: Rereading| seen.push(at))
        .await
        .unwrap();

    assert_eq!(seen, [], "nothing to count, so no line on the boot screen");
}

#[tokio::test]
async fn a_change_no_stored_table_reads_rereads_nothing() {
    let pool = pool("declared_retoned").await;
    Searcher::declaring(pool.clone(), [gitea()]).await.unwrap();
    pull_requests(&pool).await;
    // A new version that says a state word in another tone: no stored table
    // reads `state`, the reader's tone is applied when it is read.
    let mut retoned = gitea();
    let kind = retoned
        .payload_paths
        .iter_mut()
        .find(|kind| !kind.state.is_empty())
        .expect("Gitea declares a state somewhere");
    kind.state[0].open = !kind.state[0].open;

    let mut seen = Vec::new();
    Searcher::declaring_with(pool.clone(), [retoned.clone()], 10, |at: Rereading| {
        seen.push(at);
    })
    .await
    .unwrap();

    assert_eq!(seen, []);
    let (stored,): (serde_json::Value,) = sqlx::query_as(
        "select payload_paths from sync.parent_declaration where adapter_kind = 'gitea'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        stored,
        serde_json::to_value(&retoned.payload_paths).unwrap(),
        "still stored"
    );
    assert_eq!(under_their_repository(&pool).await, PULL_REQUESTS);
}

#[tokio::test]
async fn a_recompute_a_quit_cut_off_is_finished_by_the_next_start() {
    let pool = pool("declared_cut_off").await;
    Searcher::declaring(pool.clone(), [gitea_without_parents()])
        .await
        .unwrap();
    pull_requests(&pool).await;
    // The new declarations stored and owed, one batch of ten worked off, and
    // then the process gone: what a quit between batches leaves.
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("set local knobas.owe_declared = 'on'")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query(
        "update sync.parent_declaration set payload_paths = $1 where adapter_kind = 'gitea'",
    )
    .bind(sqlx::types::Json(&gitea().payload_paths))
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    sqlx::query("select sync.resolve_owed(10)")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        under_their_repository(&pool).await,
        10,
        "cut off after one batch"
    );

    let mut seen = Vec::new();
    Searcher::declaring_with(pool.clone(), [gitea()], 10, |at: Rereading| seen.push(at))
        .await
        .unwrap();

    assert_eq!(
        seen.first(),
        Some(&Rereading { done: 0, total: 15 }),
        "what was left"
    );
    assert_eq!(
        seen.last(),
        Some(&Rereading {
            done: 15,
            total: 15
        })
    );
    assert_eq!(under_their_repository(&pool).await, PULL_REQUESTS);
}

/// A card a fill writes while the parents are still owed is written again
/// with them: the card's parents (`0089`'s `parent_text`) are read from
/// `sync.item_parent`, and the fill writes a card only for a ticket that has
/// none, so a card read from the old parents would otherwise stay until the
/// ticket is next written.
#[tokio::test]
async fn a_card_filled_while_its_parents_were_owed_is_written_again() {
    let pool = pool("declared_carded").await;
    Searcher::declaring(pool.clone(), [gitea_without_parents()])
        .await
        .unwrap();
    let id = "gitea:o/r#2";
    sqlx::query("insert into knobas.entity (id, kind, title) values ($1, 'ticket', 'Crash')")
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "insert into sync.item (entity_id, source_id, kind, title, payload, item_updated_at)
         values ($1, 'gitea', 'ticket', 'Crash', $2, '2026-12-01T09:00:00Z')",
    )
    .bind(id)
    .bind(serde_json::json!({
        "state": "open",
        "repository": { "full_name": "o/r", "name": "r" },
        "knobas": { "key": "o/r#2", "parent": { "knobas": { "key": "o/r#1" } } }
    }))
    .execute(&pool)
    .await
    .unwrap();
    // The new declarations stored and owed, as `declaring_with` stores them.
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("set local knobas.owe_declared = 'on'")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query(
        "update sync.parent_declaration set payload_paths = $1 where adapter_kind = 'gitea'",
    )
    .bind(sqlx::types::Json(&gitea().payload_paths))
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    // A fill's batch before the first owed batch: the card under the new
    // declarations, read from the parents of the old.
    sqlx::query("select sync.resolve_item_cards(array[$1])")
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();

    Searcher::declaring(pool.clone(), [gitea()]).await.unwrap();

    let (now,): (Option<String>,) =
        sqlx::query_as("select r.parent_text from sync.item_card_rows(array[$1]) r")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(
        now.as_deref().is_some_and(|text| text.contains("o/r#1")),
        "the new declarations give the ticket its parent: {now:?}"
    );
    let stored: Option<(Option<String>,)> =
        sqlx::query_as("select c.parent_text from sync.item_card c where c.entity_id = $1")
            .bind(id)
            .fetch_optional(&pool)
            .await
            .unwrap();
    assert_eq!(
        stored,
        Some((now,)),
        "the card kept, read from the parents of the new declarations"
    );
}
