//! The link and activity stores, against a real PostgreSQL.
//!
//! `test_util` roots its server at `$TMPDIR/knobas-test-<pid>` and reaps
//! earlier runs, so each `cargo test` gets a freshly `initdb`-ed database --
//! but one database, shared by every test in this file, and those tests run
//! concurrently. Each test therefore seeds entity ids unique to itself rather
//! than fixed ones, so that its rows are its own; truncating the shared tables
//! instead would break the tests running beside it.

use knobas_core::entity::EntityRef;
use knobas_core::{CoreError, link};
use uuid::Uuid;

/// A migrated pool plus a ticket and a note entity unique to this run.
async fn seeded_pool() -> (sqlx::PgPool, EntityRef, EntityRef) {
    let pool = knobas_db::test_util::test_pool().await;
    knobas_db::migrate::run(&pool).await.unwrap();

    let run = Uuid::new_v4();
    let ticket = EntityRef::new("jira", &format!("LNK-{run}"));
    let note = EntityRef::new("note", &format!("lnk-{run}"));
    for (entity, kind) in [(&ticket, "ticket"), (&note, "note")] {
        sqlx::query(
            "insert into knobas.entity (id, kind) values ($1,$2) on conflict (id) do nothing",
        )
        .bind(entity.to_string())
        .bind(kind)
        .fetch_optional(&pool)
        .await
        .unwrap();
    }
    (pool, ticket, note)
}

#[tokio::test]
async fn link_lifecycle_with_tombstone() {
    let (pool, t, n) = seeded_pool().await;

    let id = link::create(
        &pool,
        &t,
        &n,
        "documents",
        link::Origin::Manual,
        None,
        "mara",
    )
    .await
    .unwrap()
    .id;
    let dup = link::create(
        &pool,
        &t,
        &n,
        "documents",
        link::Origin::Manual,
        None,
        "mara",
    )
    .await;
    assert!(matches!(dup, Err(CoreError::Duplicate)), "{dup:?}");
    assert_eq!(link::entries_of(&pool, &t).await.unwrap().len(), 1);
    assert_eq!(link::entries_of(&pool, &n).await.unwrap().len(), 1);

    link::unlink(&pool, id).await.unwrap();
    assert!(link::entries_of(&pool, &t).await.unwrap().is_empty());
    // tombstone remains in the table
    let (cnt,): (i64,) = sqlx::query_as("select count(*) from knobas.link where id = $1")
        .bind(id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(cnt, 1);
    // and re-linking after unlink is allowed again
    link::create(
        &pool,
        &t,
        &n,
        "documents",
        link::Origin::Manual,
        None,
        "mara",
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn link_row_carries_its_origin_and_direction() {
    let (pool, t, n) = seeded_pool().await;

    let id = link::create(
        &pool,
        &t,
        &n,
        "documents",
        link::Origin::Suggested,
        None,
        "sync:jira",
    )
    .await
    .unwrap()
    .id;

    let rows = link::entries_of(&pool, &n).await.unwrap();
    assert_eq!(rows.len(), 1);
    let row = &rows[0].link;
    assert_eq!(row.id, id);
    assert_eq!(row.from_id, t.to_string());
    assert_eq!(row.to_id, n.to_string());
    assert_eq!(row.relation, "documents");
    assert_eq!(row.origin, link::Origin::Suggested);
    assert_eq!(row.created_by, "sync:jira");

    // Read from `n`, the resolved end is `t` -- the end the reader is *not*
    // on. A hydration keyed on `to_id` would hand `n`'s own panel a row
    // describing `n`.
    let other = &rows[0].other;
    assert_eq!(other.entity_id, t.to_string());
    assert_eq!(other.deleted_at, None);
}

/// The same pair linked the other way round is the **same** link (#70).
///
/// `link_pair_active_idx` (migration `0011`) normalises the pair with
/// `least`/`greatest`, so the rule and `entries_of`'s undirected read finally
/// agree. Before it, `A -> B` and `B -> A` both landed and both panels drew two
/// rows for one relationship -- which is #40's story 14 read backwards.
///
/// Unordered for uniqueness, **ordered for storage**: the surviving row still
/// says which end is which, or `blocks` could not be told from `blocked by`
/// (story 7).
#[tokio::test]
async fn the_reverse_of_an_active_link_is_a_duplicate_and_the_stored_direction_survives() {
    let (pool, t, n) = seeded_pool().await;

    let drawn = link::create(&pool, &t, &n, "blocks", link::Origin::Manual, None, "mara")
        .await
        .unwrap();

    let reversed = link::create(&pool, &n, &t, "blocks", link::Origin::Manual, None, "mara").await;
    assert!(
        matches!(reversed, Err(CoreError::Duplicate)),
        "the reverse of an active link must be a duplicate, not a second row: {reversed:?}"
    );

    // One row, and it still points the way it was drawn.
    let rows = link::entries_of(&pool, &n).await.unwrap();
    let blocking: Vec<&link::LinkEntry> = rows
        .iter()
        .filter(|row| row.link.relation == "blocks")
        .collect();
    assert_eq!(
        blocking.len(),
        1,
        "the panel must show one row for one link"
    );
    assert_eq!(blocking[0].link.from_id, t.to_string());
    assert_eq!(blocking[0].link.to_id, n.to_string());
    assert_eq!(blocking[0].link.id, drawn.id);

    // Still per relation, and still from either end (story 15).
    link::create(
        &pool,
        &n,
        &t,
        "documents",
        link::Origin::Manual,
        None,
        "mara",
    )
    .await
    .expect("the same pair under another relation is its own link");

    // Still partial: withdrawing frees the pair the other way round too.
    link::unlink(&pool, drawn.id).await.unwrap();
    link::create(&pool, &n, &t, "blocks", link::Origin::Manual, None, "mara")
        .await
        .expect("a tombstone must not block re-linking in the other direction");
}

#[tokio::test]
async fn unlink_is_idempotent_but_unknown_ids_are_reported() {
    let (pool, t, n) = seeded_pool().await;

    let id = link::create(
        &pool,
        &t,
        &n,
        "documents",
        link::Origin::Manual,
        None,
        "mara",
    )
    .await
    .unwrap()
    .id;
    let withdrawn = link::unlink(&pool, id).await.unwrap();
    assert_eq!(
        withdrawn.map(|row| row.id),
        Some(id),
        "the call that tombstoned the link hands back the row it tombstoned"
    );
    assert_eq!(
        link::unlink(&pool, id).await.unwrap().map(|row| row.id),
        None,
        "the second call changed nothing, and says so by handing back no row -- \
         a caller that logged one line per `Ok` would write a second `unlinked` \
         for a link that was already withdrawn"
    );

    let missing = link::unlink(&pool, Uuid::new_v4()).await;
    assert!(
        matches!(missing, Err(CoreError::LinkNotFound(_))),
        "{missing:?}"
    );
}

/// An endpoint with no `knobas.entity` row is its own error, not a database
/// fault.
///
/// The distinction is what the IPC boundary needs: linking to an entity that
/// has not synced yet is a normal event the UI reports as `not_found`, while
/// `CoreError::Db` crosses as `internal` -- "knobas is broken" for something
/// the user merely mistyped.
#[tokio::test]
async fn a_link_endpoint_with_no_entity_row_is_its_own_error() {
    let (pool, ticket, _note) = seeded_pool().await;
    let absent = EntityRef::new("jira", &format!("GONE-{}", Uuid::new_v4()));

    // Both ends, because `from_id` and `to_id` carry a foreign key each and
    // they are separate constraints: a classifier keyed on one of them by name
    // would leave the other end reporting `internal`.
    for (from, to) in [(&ticket, &absent), (&absent, &ticket)] {
        let created = link::create(
            &pool,
            from,
            to,
            "documents",
            link::Origin::Manual,
            None,
            "mara",
        )
        .await;
        assert!(
            matches!(created, Err(CoreError::EndpointMissing)),
            "{created:?}"
        );
    }
}

/// A foreign-key violation somewhere other than a link write is **not** an
/// endpoint.
///
/// `EndpointMissing` says "one of the link's endpoints has no entity" and
/// crosses the bridge as `not_found`, which is right for a user naming an
/// entity that has not synced yet -- and wrong for anything else. `0001`
/// carries foreign keys on `knobas.context.anchor_id` and
/// `sync.item.entity_id` as well, and violating one of those is knobas' own
/// bug: `internal`, not "no such thing".
///
/// This is the test that keeps the claim honest as this crate grows writes.
/// Classifying every 23503 crate-wide would pass every other test in this file
/// and mislabel the first one of those writes that lands.
#[tokio::test]
async fn a_foreign_key_violation_outside_a_link_write_is_not_an_endpoint() {
    let (pool, _t, _n) = seeded_pool().await;
    let absent = EntityRef::new("jira", &format!("GONE-{}", Uuid::new_v4()));

    let violated = sqlx::query(
        "insert into knobas.context (id, kind, title, anchor_id) values ($1,'adhoc','ctx',$2)",
    )
    .bind(format!("ctx:{}", Uuid::new_v4()))
    .bind(absent.to_string())
    .execute(&pool)
    .await
    .expect_err("the anchor has no entity row, so the foreign key rejects it");

    // The same conversion every `?` in this crate performs.
    let classified = CoreError::from(violated);
    assert!(
        matches!(classified, CoreError::Db(_)),
        "a foreign key that is not a link endpoint must stay a database fault, \
         got {classified:?}"
    );
}
