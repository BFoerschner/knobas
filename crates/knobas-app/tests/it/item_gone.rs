//! Time, a link set, a checkout's path and a hidden monitor on an item that
//! expired and was deleted (#3138): while a panel was still open on it, or in
//! the very instant a batch deletes it. The reader is told in words that it is
//! gone, and no record is left that names nothing. `knobas-core`'s test of the
//! same name does it for links, notes, jobs and *Start work*.

use std::future::Future;
use std::time::Duration;

use chrono::{DateTime, TimeZone as _, Utc};
use knobas_app::link_sets::{self, LinkSetDraft, LinkSetMember, LinkSetRule};
use knobas_app::time::{self, TimerTarget};
use knobas_app::{IpcError, IpcErrorCode};
use sqlx::PgPool;

const ITEM: &str = "gitea:tidewater/payout-service";

/// A database of this test's own with one item, of `kind`.
async fn with(label: &str, kind: &str) -> PgPool {
    let pool = knobas_db::test_util::scratch_database(label)
        .await
        .pool(5)
        .await
        .unwrap();
    sqlx::query("insert into knobas.entity (id, kind, title) values ($1, $2, 'payout-service')")
        .bind(ITEM)
        .bind(kind)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "insert into sync.item (entity_id, source_id, kind, title, payload)
         values ($1, 'gitea', $2, 'payout-service', '{}')",
    )
    .bind(ITEM)
    .bind(kind)
    .execute(&pool)
    .await
    .unwrap();
    pool
}

fn on() -> TimerTarget {
    TimerTarget::Entity {
        entity_id: ITEM.to_owned(),
    }
}

fn at(hour: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 1, hour, 0, 0).unwrap()
}

async fn delete(pool: &PgPool) {
    sqlx::query("delete from knobas.entity where id = $1")
        .bind(ITEM)
        .execute(pool)
        .await
        .unwrap();
}

/// Run `write` while a batch deletes the item: the batch has the row, the write
/// waits for it, and then the batch commits.
async fn while_deleted<T>(pool: &PgPool, write: impl Future<Output = T>) -> T {
    let mut batch = pool.begin().await.unwrap();
    sqlx::query("delete from knobas.entity where id = $1")
        .bind(ITEM)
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

fn told_it_is_gone<T: std::fmt::Debug>(answer: Result<T, IpcError>) {
    let refusal = answer.expect_err("nothing is written about an item that is gone");
    assert_eq!(refusal.code, IpcErrorCode::NotFound, "{refusal:?}");
    assert_eq!(
        refusal.message,
        format!("{ITEM} is not in knobas: it expired, or it was never here")
    );
}

/// A timer, and a stretch assigned on the day: refused in the instant of the
/// delete and any time after it.
#[tokio::test]
async fn no_time_is_put_on_an_item_that_is_gone() {
    let pool = with("gone-timer", "pipeline").await;
    told_it_is_gone(while_deleted(&pool, time::start(&pool, on(), None)).await);
    told_it_is_gone(time::start(&pool, on(), None).await);
    told_it_is_gone(time::day::create(&pool, at(9), at(10), on()).await);
    assert_eq!(count(&pool, "knobas.timer").await, 0);

    let label = TimerTarget::Label {
        label: "Payouts".to_owned(),
    };
    let block = time::day::create(&pool, at(9), at(10), label)
        .await
        .unwrap()
        .block
        .id;
    told_it_is_gone(time::day::update(&pool, block, at(9), at(11), on()).await);
    assert_eq!(count(&pool, "knobas.block").await, 1);

    let pool = with("gone-block", "pipeline").await;
    told_it_is_gone(while_deleted(&pool, time::day::create(&pool, at(9), at(10), on())).await);
    assert_eq!(count(&pool, "knobas.block").await, 0);
}

/// A block that already names what is gone, from a database older than this
/// rule, can still be moved.
#[tokio::test]
async fn a_block_on_what_is_gone_can_still_be_moved() {
    let pool = with("gone-moved", "pipeline").await;
    let block = time::day::create(&pool, at(9), at(10), on())
        .await
        .unwrap()
        .block
        .id;
    delete(&pool).await;
    let moved = time::day::update(&pool, block, at(9), at(11), on())
        .await
        .unwrap();
    assert_eq!(moved.block.ended_at, at(11));
}

/// What was observed stays observed, with no target.
#[tokio::test]
async fn an_observation_of_an_item_that_is_gone_keeps_the_time_alone() {
    let pool = with("gone-beat", "pipeline").await;
    while_deleted(&pool, time::passive::record_at(&pool, at(9), Some(&on())))
        .await
        .unwrap();
    time::passive::record_at(&pool, at(10), Some(&on()))
        .await
        .unwrap();
    let beats: Vec<Option<String>> = sqlx::query_scalar("select entity_id from knobas.heartbeat")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(beats, [None, None]);
}

#[tokio::test]
async fn a_link_set_takes_no_member_and_no_rule_being_deleted() {
    let registry = knobas_app::sources::Registry::default();
    let member = vec![LinkSetMember {
        kind: "repo".to_owned(),
        entity_id: ITEM.to_owned(),
    }];
    let rule = vec![LinkSetRule {
        kind: "manual".to_owned(),
        value: ITEM.to_owned(),
    }];
    for (label, kind, members, rules) in [
        ("gone-member", "repo", member, Vec::new()),
        ("gone-rule", "ticket", Vec::new(), rule),
    ] {
        let pool = with(label, kind).await;
        let draft = |name: &str, members, rules| LinkSetDraft {
            id: None,
            name: name.to_owned(),
            description: String::new(),
            members,
            patterns: Vec::new(),
            rules,
        };
        // The first save stores the adapters' declarations, behind the lock
        // the batch's delete holds too.
        link_sets::save(&pool, &registry, draft("Other", Vec::new(), Vec::new()))
            .await
            .unwrap();
        let save = link_sets::save(&pool, &registry, draft("Payouts", members, rules));
        told_it_is_gone(while_deleted(&pool, save).await);
        assert_eq!(count(&pool, "knobas.link_set").await, 1);
    }
}

#[tokio::test]
async fn a_checkout_path_and_a_hidden_monitor_are_refused_in_words() {
    let pool = with("gone-checkout", "repo").await;
    let set = knobas_app::checkout::set_override(&pool, ITEM, Some("/src/payout-service"));
    told_it_is_gone(while_deleted(&pool, set).await);

    let pool = with("gone-monitor", "monitor").await;
    let hide = knobas_app::assets::set_monitor_hidden(&pool, ITEM, true);
    told_it_is_gone(while_deleted(&pool, hide).await);
}
