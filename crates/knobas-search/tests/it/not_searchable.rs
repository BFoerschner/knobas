//! A kind may be not searchable, and its items never enter the search index
//! (#3050, spec #3047, migration `0116`).
//!
//! Gitea's declarations as the adapter ships them, but for its branches,
//! declared not searchable here as Orchestra declares its kept messages: a
//! branch is mirrored and kept as before, and gets no row in the words
//! (`sync.item_search`), none in the first-letter index
//! (`sync.item_initial`), no word in the word list and no name in the
//! picker. Its pull request beside it is found as before.
//!
//! Each test takes a scratch database: each writes Gitea's stored
//! declarations, and one reloads a picker.

use knobas_search::picker::{Limits, Picker};
use knobas_search::{SearchResponse, Searcher};
use knobas_source::SourceDescriptor;
use sqlx::PgPool;

use super::one_letter::{out_of_step, query};

const PR: &str = "gitea:o/r#1";
const BRANCH: &str = "gitea:o/r:settle-ledger";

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

/// Gitea's declarations, its branches searchable or not.
fn gitea(branches_searchable: bool) -> SourceDescriptor {
    let mut descriptor = knobas_source_gitea::descriptor_template();
    for kind in &mut descriptor.entity_kinds {
        if kind.id == "branch" {
            kind.searchable = branches_searchable;
        }
    }
    descriptor
}

/// A pull request titled with `zephyr` and a branch titled with `quokka`,
/// both with `settle`.
async fn items(pool: &PgPool) {
    for (id, kind, title, minutes) in [
        (PR, "pr", "Settle zephyr payouts", 1),
        (BRANCH, "branch", "Settle quokka ledger", 2),
    ] {
        sqlx::query("insert into knobas.entity (id, kind, title) values ($1, $2, $3)")
            .bind(id)
            .bind(kind)
            .bind(title)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query(
            "insert into sync.item (entity_id, source_id, kind, title, body_text, payload,
                                    item_updated_at)
             values ($1, 'gitea', $2, $3, 'moored at the dock', '{}',
                     '2026-12-01T09:00:00Z'::timestamptz + make_interval(mins => $4))",
        )
        .bind(id)
        .bind(kind)
        .bind(title)
        .bind(minutes)
        .execute(pool)
        .await
        .unwrap();
    }
}

/// The ids of every hit, in order.
fn hits(response: &SearchResponse) -> Vec<String> {
    response
        .groups
        .iter()
        .flat_map(|group| group.hits.iter().map(|hit| hit.row.entity_id.clone()))
        .collect()
}

/// What the index holds of `id`: its copy's rows, its first-letter rows.
async fn indexed(pool: &PgPool, id: &str) -> (i64, i64) {
    sqlx::query_as(
        "select (select count(*) from sync.item_search where entity_id = $1),
                (select count(*) from sync.item_initial where entity_id = $1)",
    )
    .bind(id)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn a_word(pool: &PgPool, word: &str) -> bool {
    sqlx::query_scalar("select exists (select from sync.word where word = $1)")
        .bind(word)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// What the launcher answers for `raw`, under *Everything* and under
/// *Titles*.
async fn found(pool: &PgPool, raw: &str) -> Vec<Vec<String>> {
    let searcher = Searcher::new(pool.clone());
    let mut said = Vec::new();
    for titles in [false, true] {
        said.push(hits(
            &searcher.search(query("gitea", raw, titles)).await.unwrap(),
        ));
    }
    said
}

/// What a picker read now offers for `text`.
async fn picked(picker: &Picker, pool: &PgPool, text: &str) -> Vec<String> {
    picker.reload(pool).await.unwrap();
    picker.pick(text, &Limits::default()).ids()
}

/// **An item of a kind that is not searchable leaves no row in the words,
/// the first-letter index or the word list, and the picker never offers
/// it.** The fills behind the app write none for it either, and the
/// first-letter index is whole without it. It is still mirrored.
#[tokio::test]
async fn an_item_of_a_kind_that_is_not_searchable_enters_no_index() {
    let pool = pool("not_searchable_enters_none").await;
    Searcher::declaring(pool.clone(), [gitea(false)])
        .await
        .unwrap();
    items(&pool).await;

    assert_eq!(indexed(&pool, BRANCH).await, (0, 0));
    assert_ne!(indexed(&pool, PR).await, (0, 0));
    assert!(!a_word(&pool, "quokka").await);
    assert!(a_word(&pool, "zephyr").await);
    for raw in ["quokka", "quo", "q", "ledger", "led"] {
        assert_eq!(
            found(&pool, raw).await,
            [Vec::<String>::new(), Vec::new()],
            "{raw:?}"
        );
    }
    assert_eq!(
        found(&pool, "settle").await,
        [vec![PR.to_owned()], vec![PR.to_owned()]]
    );
    // Nor by a query of filters alone, or one a name glob narrows, which
    // read the mirror's own rows.
    for raw in ["src:gitea", "name:Settle*", "quokka name:*"] {
        for hits in found(&pool, raw).await {
            assert!(!hits.contains(&BRANCH.to_owned()), "{raw:?}: {hits:?}");
        }
    }
    let picker = Picker::default();
    assert!(picked(&picker, &pool, "quokka").await.is_empty());
    assert_eq!(picked(&picker, &pool, "zephyr").await, [PR]);

    // The fills behind the app write it nothing, and do not wait for it.
    sqlx::query("select * from sync.fill_item_initial_beside(null, 100)")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("select * from sync.rewrite_item_initial_keys_beside(null, 100)")
        .execute(&pool)
        .await
        .unwrap();
    let whole: bool = sqlx::query_scalar("select sync.mark_item_initial_whole()")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(whole, "the first-letter index is whole without it");
    sqlx::query("delete from sync.word_whole")
        .execute(&pool)
        .await
        .unwrap();
    knobas_core::word_list::fill(&pool).await.unwrap();
    assert_eq!(indexed(&pool, BRANCH).await, (0, 0));
    assert!(!a_word(&pool, "quokka").await);

    // A change of it writes it nothing, and tells the picker nothing.
    sqlx::query(
        "update sync.item set title = 'Settle quokka ledgers', body_text = 'moored'
                  where entity_id = $1",
    )
    .bind(BRANCH)
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(indexed(&pool, BRANCH).await, (0, 0));
    let noted: i64 =
        sqlx::query_scalar("select count(*) from sync.name_change where entity_id = $1")
            .bind(BRANCH)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(noted, 0);

    let mirrored: i64 = sqlx::query_scalar("select count(*) from sync.item where entity_id = $1")
        .bind(BRANCH)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(mirrored, 1);
}

/// **Flipping the declaration's flag takes the kind's existing rows out of
/// the index, and flipping it back writes them in again**, as an insert
/// writes them, on the next declaring. The picker reads the change, and the
/// word list is read again without the words only the kind held.
#[tokio::test]
async fn flipping_the_flag_takes_the_rows_out_and_writes_them_back() {
    let pool = pool("not_searchable_flipped").await;
    Searcher::declaring(pool.clone(), [gitea(true)])
        .await
        .unwrap();
    items(&pool).await;
    let picker = Picker::default();
    let before = indexed(&pool, BRANCH).await;
    assert_ne!(before, (0, 0));
    assert_eq!(
        found(&pool, "quokka").await,
        [vec![BRANCH.to_owned()], vec![BRANCH.to_owned()]]
    );
    assert_eq!(picked(&picker, &pool, "quokka").await, [BRANCH]);
    for raw in ["src:gitea", "name:Settle*", "quokka name:*"] {
        for hits in found(&pool, raw).await {
            assert!(hits.contains(&BRANCH.to_owned()), "{raw:?}: {hits:?}");
        }
    }

    Searcher::declaring(pool.clone(), [gitea(false)])
        .await
        .unwrap();
    assert_eq!(indexed(&pool, BRANCH).await, (0, 0));
    assert_ne!(indexed(&pool, PR).await, (0, 0));
    for raw in ["quokka", "quo"] {
        assert_eq!(
            found(&pool, raw).await,
            [Vec::<String>::new(), Vec::new()],
            "{raw:?}"
        );
    }
    for raw in ["src:gitea", "name:Settle*", "quokka name:*"] {
        for hits in found(&pool, raw).await {
            assert!(!hits.contains(&BRANCH.to_owned()), "{raw:?}: {hits:?}");
        }
    }
    assert!(picked(&picker, &pool, "quokka").await.is_empty());
    assert_eq!(picked(&picker, &pool, "zephyr").await, [PR]);
    // The word list goes, and is read again behind the app without it.
    assert!(!knobas_core::word_list::whole(&pool).await.unwrap());
    knobas_core::word_list::fill(&pool).await.unwrap();
    assert!(knobas_core::word_list::whole(&pool).await.unwrap());
    assert!(!a_word(&pool, "quokka").await);
    assert!(a_word(&pool, "zephyr").await);

    Searcher::declaring(pool.clone(), [gitea(true)])
        .await
        .unwrap();
    assert_eq!(indexed(&pool, BRANCH).await, before);
    assert_eq!(out_of_step(&pool, "gitea").await, 0);
    assert_eq!(
        found(&pool, "quokka").await,
        [vec![BRANCH.to_owned()], vec![BRANCH.to_owned()]]
    );
    assert_eq!(found(&pool, "quo").await[1], [BRANCH]);
    assert_eq!(picked(&picker, &pool, "quokka").await, [BRANCH]);
    assert!(a_word(&pool, "quokka").await);
}
