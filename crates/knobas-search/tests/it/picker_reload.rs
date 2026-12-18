//! The picker reads again only what a run changed (#3053, spec #3047).
//!
//! The launcher's picker (`knobas_search::picker`, the fuzzy-search
//! decisions, 2026-11-19, D3) held every name of the mirror and read them
//! all again after every run that wrote something: 250 to 470 ms on a
//! mirror of 300,000 Orchestra items. It now reads the items a run added,
//! renamed, moved, redated or removed (migration `0115`), and answers as a
//! picker that read the whole mirror would.
//!
//! Each test takes a scratch database: the changes a picker reads are the
//! database's, and the app has one picker.

use knobas_search::picker::{Limits, Picker};

use super::item_search::source;
use super::one_letter::{at, item};

async fn scratch(label: &str) -> sqlx::PgPool {
    knobas_db::test_util::scratch_database(label)
        .await
        .pool(4)
        .await
        .expect("a pool on the scratch database")
}

/// A run's stamp: `synced_at` on every row it saw, as `knobas_sync` stamps
/// the rows it left alone.
async fn stamp(pool: &sqlx::PgPool) {
    sqlx::query("update sync.item set synced_at = synced_at + interval '5 minutes'")
        .execute(pool)
        .await
        .unwrap();
}

/// What `picker` answers, for every text a test asks: its picks, what the
/// words make of the text, and the projects.
fn answers(picker: &Picker) -> Vec<String> {
    let mut said = Vec::new();
    for text in [
        "payout", "sched", "schedul", "ledger", "renamed", "zephyr", "ops", "new", "pay", "pyout",
        "runbook", "moved",
    ] {
        said.push(format!(
            "{text}: {:?} {:?}",
            picker.pick(text, &Limits::default()).rows,
            picker.reading(text, true)
        ));
    }
    said.push(format!("{:?}", picker.projects()));
    said
}

/// **After a run that writes, renames and removes items, the picker answers
/// exactly as a picker loaded from scratch would**, and its reload reads
/// only the items the run changed: added, renamed, moved to another kind,
/// redated, its body changed, removed. A stamp of every row is no change.
#[tokio::test]
async fn a_reload_reads_what_a_run_changed_and_answers_as_a_whole_read() {
    let pool = scratch("picker_reload_changed").await;
    let s = source("pick");
    let mut tickets = Vec::new();
    for n in 0..30 {
        let title = format!("Payout scheduler step {n}");
        tickets.push(
            item(
                &pool,
                &s,
                "ticket",
                &format!("OPS-{n}"),
                &title,
                "ledger",
                at(n),
            )
            .await,
        );
    }
    for n in 0..10 {
        let title = format!("Runbook {n}");
        item(
            &pool,
            &s,
            "page",
            &format!("page-{n}"),
            &title,
            "",
            at(100 + n),
        )
        .await;
    }
    let picker = Picker::default();
    let first = picker.reload(&pool).await.unwrap().expect("a read");
    assert_eq!(
        (first.names, first.read),
        (40, 40),
        "the first read is whole"
    );

    // The run.
    item(
        &pool,
        &s,
        "ticket",
        "NEW-1",
        "Payout scheduler for zephyr",
        "",
        at(50),
    )
    .await;
    item(
        &pool,
        &s,
        "page",
        "page-new",
        "Runbook for payouts",
        "",
        at(5),
    )
    .await;
    for (sql, id) in [
        (
            "update sync.item set title = 'Renamed payout job' where entity_id = $1",
            &tickets[3],
        ),
        (
            "update sync.item set item_updated_at = item_updated_at + interval '1 day' where entity_id = $1",
            &tickets[4],
        ),
        // Twice in one run: held where it was before the first.
        (
            "update sync.item set item_updated_at = item_updated_at + interval '2 days' where entity_id = $1",
            &tickets[4],
        ),
        (
            "update sync.item set kind = 'moved' where entity_id = $1",
            &tickets[5],
        ),
        (
            "update sync.item set body_text = 'zephyrine ledger' where entity_id = $1",
            &tickets[6],
        ),
        ("delete from knobas.entity where id = $1", &tickets[7]),
    ] {
        sqlx::query(sql).bind(id).execute(&pool).await.unwrap();
    }
    stamp(&pool).await;

    let again = picker.reload(&pool).await.unwrap().expect("a read");
    assert_eq!(again.read, 7, "the run's items, the removed one included");
    assert_eq!(again.names, 41);
    let whole = Picker::default();
    whole.reload(&pool).await.unwrap();
    assert_eq!(answers(&picker), answers(&whole));
}

/// **A run that changed nothing reloads nothing**: every row stamped, and
/// no item read again.
#[tokio::test]
async fn a_run_that_changed_nothing_reloads_nothing() {
    let pool = scratch("picker_reload_nothing").await;
    let s = source("still");
    for n in 0..5 {
        let title = format!("Payout scheduler step {n}");
        item(&pool, &s, "ticket", &format!("OPS-{n}"), &title, "", at(n)).await;
    }
    let picker = Picker::default();
    picker.reload(&pool).await.unwrap();
    stamp(&pool).await;
    let again = picker.reload(&pool).await.unwrap().expect("a read");
    assert_eq!((again.names, again.read), (5, 0));
}

/// **The changes' read probes each changed item by its key**, whatever the
/// planner makes of the kept-out kinds (`CHANGED_SQL`, #3050). With the
/// kept-out anti-join estimated at one row, the read joined every changed
/// item to every item by a filter: on the 300k Orchestra case, after the
/// flip that noted 188,750 items and a run of 90,000, a reload ran past
/// fifteen minutes (issue-3063's `just search-perf`). The plan is read with
/// hash and merge joins off, which is the plan that estimate chose.
#[tokio::test]
async fn the_changes_read_probes_each_changed_item_by_its_key() {
    let pool = scratch("picker_changed_plan").await;
    let mut tx = pool.begin().await.unwrap();
    for setting in [
        "set local enable_hashjoin = off",
        "set local enable_mergejoin = off",
    ] {
        sqlx::query(setting).execute(&mut *tx).await.unwrap();
    }
    let plan: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "explain (costs off) {}",
        knobas_search::picker::CHANGED_SQL
    )))
    .bind("1:1:")
    .bind(20_001_i64)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    let plan = plan.join("\n");
    assert!(
        plan.contains("Index Scan using item_pkey on item"),
        "{plan}"
    );
    assert!(
        !plan.contains("Join Filter: (i.entity_id = c.entity_id)"),
        "{plan}"
    );
}
