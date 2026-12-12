//! The empty-query board, against a real PostgreSQL.
//!
//! The board is a whole-corpus read: "the newest twenty
//! items" is not something a per-test token can isolate, so the tests take
//! [`SERIAL`] and one of them deliberately loads the mirror up.
//!
//! [`SERIAL`] serialises but does **not** order -- libtest decides that -- so a
//! test here may run before or after the one that seeds 3 200 rows and has to
//! be right either way. The board tests get that by owning the *newest* rows in
//! the mirror, which is an invariant strong enough to be worth asserting rather
//! than assuming: see [`assert_nothing_newer`]. The database itself is fresh
//! per run (`test_util::run_nonce` is `{pid}-{nanos}`), so nothing an earlier
//! run seeded is ever in play.

use std::sync::LazyLock;

use chrono::{DateTime, Duration, TimeZone, Utc};
use knobas_search::{KindCatalog, Searcher};
use tokio::sync::Mutex;

/// The board reads the whole mirror, so these cannot run concurrently against
/// one shared database -- `recency_reads_are_index_backed_per_kind` seeds
/// thousands of rows and would otherwise decide what the other tests see.
static SERIAL: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));

async fn pool() -> sqlx::PgPool {
    let pool = knobas_db::test_util::test_pool().await;
    knobas_db::migrate::run(&pool).await.unwrap();
    pool
}

fn searcher(pool: &sqlx::PgPool) -> Searcher {
    Searcher::with_kinds(pool.clone(), KindCatalog::default())
}

fn token(tag: &str) -> String {
    format!("zh{tag}{}", uuid::Uuid::new_v4().simple())
}

/// A timestamp strictly newer than every row already in the mirror.
///
/// Seeding at `Utc::now()` is **not** enough to make a row the newest, and
/// assuming it was cost this file a red gate: another test in this file
/// seeds at its own `now()`, and under a mutex that serialises without ordering
/// there is no telling whether that happened a moment before or a moment after.
/// A row stamped `now() - 5s` then sits *behind* a row another test stamped
/// four seconds ago.
///
/// So the base comes from the data rather than from the clock. Everything
/// seeded above it is newer than everything already there, whoever ran first.
async fn newest_base(pool: &sqlx::PgPool) -> DateTime<Utc> {
    let max: Option<DateTime<Utc>> =
        sqlx::query_scalar("select max(item_updated_at) from sync.item")
            .fetch_one(pool)
            .await
            .unwrap();
    // A fixed floor for an empty mirror: no test here reads the clock.
    let floor = Utc.with_ymd_and_hms(2026, 11, 1, 12, 0, 0).unwrap();
    max.unwrap_or(floor).max(floor)
}

/// **The board inherits the disabled-source filter too** (issue #202).
///
/// The ruling is "every reader", and the launcher's board is a *different
/// statement* from the search — `home::recent` orders by recency and never
/// touches the FTS index. Since #778 it reads `sync.item` with
/// `knobas_core::live_by_key!` rather than through `sync.live_item`, so this
/// is the test that its copy of the view's filter keeps the disabled source
/// out.
///
/// Serialised and stamped newest like every test here: the board is a
/// whole-corpus read, so the row has to be the newest one to be certain of a
/// place on it.
#[tokio::test]
async fn the_board_drops_a_source_the_user_turned_off() {
    let _serial = SERIAL.lock().await;
    let pool = pool().await;
    let t = token("off");
    let source = format!("src-{t}");
    sqlx::query(
        "insert into knobas.source_config
           (id, kind, display_name, base_url, auth_kind, config)
         values ($1, 'test-kind', 'Test', 'http://x', 'Pat', '{}'::jsonb)",
    )
    .bind(&source)
    .execute(&pool)
    .await
    .unwrap();

    let id = format!("{source}:PAY-1");
    let newest = newest_base(&pool).await + Duration::seconds(60);
    sqlx::query("insert into knobas.entity (id, kind, title) values ($1,'ticket',$2)")
        .bind(&id)
        .bind(&t)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "insert into sync.item
           (entity_id, source_id, kind, title, body_text, item_updated_at, synced_at, payload)
         values ($1,$2,'ticket',$3,'body',$4, now(), '{}'::jsonb)",
    )
    .bind(&id)
    .bind(&source)
    .bind(&t)
    .bind(newest)
    .execute(&pool)
    .await
    .unwrap();

    let on = searcher(&pool).launcher_board().await.unwrap();
    assert!(
        on.recent.iter().any(|row| row.entity_id == id),
        "the newest row is not on the board, so this test cannot show it leaving"
    );

    sqlx::query("update knobas.source_config set enabled = false where id = $1")
        .bind(&source)
        .execute(&pool)
        .await
        .unwrap();

    let off = searcher(&pool).launcher_board().await.unwrap();
    assert!(
        off.recent.iter().all(|row| row.entity_id != id),
        "a source the user turned off is still on the board: {:?}",
        off.recent.iter().map(|r| &r.entity_id).collect::<Vec<_>>()
    );
}
