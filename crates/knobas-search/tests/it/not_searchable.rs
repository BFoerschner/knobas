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

/// What a browse of the branches alone counts, and how many it draws.
async fn branches(pool: &PgPool) -> (u32, usize) {
    let searcher = Searcher::new(pool.clone());
    let response = searcher
        .search(query("gitea", "kind:branch", false))
        .await
        .unwrap();
    (response.total, hits(&response).len())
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

/// **A browse counts no item of a kind that is not searchable** (#3150), and has no
/// group of it: that would be a header with no row under it.
#[tokio::test]
async fn a_browse_counts_no_item_of_a_kind_kept_out_of_search() {
    let pool = pool("not_searchable_browse").await;
    Searcher::declaring(pool.clone(), [gitea(false)])
        .await
        .unwrap();
    items(&pool).await;
    for n in 0..12 {
        mirrored(&pool, "gitea", &format!("gitea:o/r:b{n}"), "branch", 10 + n).await;
    }
    let searcher = Searcher::new(pool.clone());
    for (raw, found) in [
        ("src:gitea", vec![("pr", 1, 1)]),
        ("name:Settle*", vec![("pr", 1, 1)]),
        ("kind:branch", Vec::new()),
    ] {
        for titles in [false, true] {
            let response = searcher.search(query("gitea", raw, titles)).await.unwrap();
            let groups: Vec<(&str, u32, usize)> = response
                .groups
                .iter()
                .map(|group| (group.kind.as_str(), group.total, group.hits.len()))
                .collect();
            assert_eq!(groups, found, "{raw:?}, titles {titles}");
        }
    }

    // A source whose adapter declares nothing keeps the same kind in.
    sqlx::query(
        "insert into knobas.source_config (id, kind, display_name, base_url, auth_kind)
         values ('other', 'other-adapter', 'Other', 'http://y', 'Pat')",
    )
    .execute(&pool)
    .await
    .unwrap();
    mirrored(&pool, "other", "other:o/r:kept-in", "branch", 5).await;
    let response = searcher
        .search(query("other", "kind:branch", false))
        .await
        .unwrap();
    assert_eq!(response.total, 1);
    assert_eq!(hits(&response), ["other:o/r:kept-in"]);
}

/// **A word only in a run log neither finds nor counts an item of a kind kept out
/// of search** (#3166). Its log is stored as any other's, here the pull request's.
#[tokio::test]
async fn a_run_log_finds_no_item_of_a_kind_kept_out_of_search() {
    let pool = pool("not_searchable_log").await;
    Searcher::declaring(pool.clone(), [gitea(false)])
        .await
        .unwrap();
    items(&pool).await;
    for id in [PR, BRANCH] {
        sqlx::query(
            "insert into sync.pipeline_log (pipeline_id, run_id, first_line, body)
             values ($1, $1 || ':run', 1, 'Step 1/1: moleskine refused')",
        )
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
    }
    let response = Searcher::new(pool.clone())
        .search(query("gitea", "moleskine", false))
        .await
        .unwrap();
    assert_eq!((response.total, hits(&response)), (1, vec![PR.to_owned()]));
}

/// **A source removed with its items kept keeps its kinds out of a browse too**
/// (#3150). Its declarations are no longer its own, so they say nothing of the
/// items that stay, which have no search copy still.
#[tokio::test]
async fn a_browse_counts_no_kept_out_item_of_a_removed_source() {
    let pool = pool("not_searchable_removed").await;
    Searcher::declaring(pool.clone(), [gitea(false)])
        .await
        .unwrap();
    items(&pool).await;
    // `knobas_sync::config::delete`, the items not purged.
    sqlx::query("delete from knobas.source_config where id = 'gitea'")
        .execute(&pool)
        .await
        .unwrap();

    assert_eq!(branches(&pool).await, (0, 0));
    let response = Searcher::new(pool.clone())
        .search(query("gitea", "name:Settle*", false))
        .await
        .unwrap();
    assert_eq!((response.total, hits(&response)), (1, vec![PR.to_owned()]));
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
    assert_eq!(branches(&pool).await, (1, 1));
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
    assert_eq!(branches(&pool).await, (0, 0));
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
    assert_eq!(branches(&pool).await, (1, 1));
    assert!(a_word(&pool, "quokka").await);
}

/// One mirror row of `source`, `minutes` past the fixture's hour.
async fn mirrored(pool: &PgPool, source: &str, id: &str, kind: &str, minutes: i32) {
    sqlx::query("insert into knobas.entity (id, kind, title) values ($1, $2, $1)")
        .bind(id)
        .bind(kind)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "insert into sync.item (entity_id, source_id, kind, title, body_text, payload,
                                item_updated_at)
         values ($1, $2, $3, $1, '', '{}',
                 '2026-12-01T09:00:00Z'::timestamptz + make_interval(mins => $4))",
    )
    .bind(id)
    .bind(source)
    .bind(kind)
    .bind(minutes)
    .execute(pool)
    .await
    .unwrap();
}

/// The board's rows, by id.
async fn board(pool: &PgPool) -> Vec<String> {
    Searcher::new(pool.clone())
        .launcher_board()
        .await
        .unwrap()
        .recent
        .into_iter()
        .map(|row| row.entity_id)
        .collect()
}

/// **The empty box's board lists no item of a kind its source keeps out of
/// search** (#3065), however many and however new, and the same kind of a
/// source that keeps it in is listed. A kind kept out in every source that
/// holds it is not among the kinds the board walks, so no walk reads its
/// rows. Until the first-letter index is whole, the board reads the
/// mirror's own rows and leaves such an item out row by row.
#[tokio::test]
async fn the_board_lists_no_item_of_a_kind_kept_out_of_search() {
    let pool = pool("not_searchable_board").await;
    Searcher::declaring(pool.clone(), [gitea(false)])
        .await
        .unwrap();
    items(&pool).await;
    for n in 0..30 {
        mirrored(&pool, "gitea", &format!("gitea:o/r:b{n}"), "branch", 10 + n).await;
    }

    let listed = board(&pool).await;
    assert!(listed.contains(&PR.to_owned()), "{listed:?}");
    assert!(
        listed.iter().all(|id| !id.starts_with("gitea:o/r:")),
        "{listed:?}"
    );
    let walked = knobas_search::home::kinds_walked(&pool).await.unwrap();
    assert!(!walked.contains(&"branch".to_owned()), "{walked:?}");
    assert!(walked.contains(&"pr".to_owned()), "{walked:?}");

    // A source whose adapter declares nothing keeps every kind in.
    sqlx::query(
        "insert into knobas.source_config (id, kind, display_name, base_url, auth_kind)
         values ('other', 'other-adapter', 'Other', 'http://y', 'Pat')",
    )
    .execute(&pool)
    .await
    .unwrap();
    mirrored(&pool, "other", "other:o/r:kept-in", "branch", 5).await;
    let listed = board(&pool).await;
    assert!(
        listed.contains(&"other:o/r:kept-in".to_owned()),
        "{listed:?}"
    );
    assert!(listed.contains(&PR.to_owned()), "{listed:?}");
    assert!(
        listed.iter().all(|id| !id.starts_with("gitea:o/r:")),
        "{listed:?}"
    );
    assert!(
        knobas_search::home::kinds_walked(&pool)
            .await
            .unwrap()
            .contains(&"branch".to_owned())
    );

    // Each kind's walk is the index's, stopped at the board's limit.
    let plan = Searcher::new(pool.clone()).explain_recent().await.unwrap();
    assert!(plan.contains("item_initial_newest_idx"), "{plan}");
    assert!(!plan.contains("Seq Scan"), "{plan}");

    // Before the first-letter index is whole: the same board.
    sqlx::query("delete from sync.item_initial_whole")
        .execute(&pool)
        .await
        .unwrap();
    let unnamed = board(&pool).await;
    assert_eq!(unnamed, listed);
}
