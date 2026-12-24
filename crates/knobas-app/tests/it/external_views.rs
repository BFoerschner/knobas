//! **An external adapter's view says whether knobas may keep it** (#2674,
//! ADR-0065 *How a pure answer crosses*): the fixture installed as an
//! external adapter says `live`, `fixed` or `moving` with each view, and the
//! app's kept-read layer keeps the standing beside the answer, as it keeps a
//! built-in's. Nothing is asked of the component before the read. The
//! fixture asks its stand-in instance for each view it reads, so the stand-in
//! counts the reads.

use knobas_app::sources::live::LiveSources;
use knobas_sync::scheduler::AdapterRegistry;
use sqlx::PgPool;

use crate::external_docs::{instance_server, reaching_its_instance, synced_at};

type Registry = std::sync::Arc<dyn AdapterRegistry>;

/// The fixture over its stand-in instance, every view saying `standing`,
/// and how many reads of the first survey's view the instance received.
async fn viewing(standing: &str) -> (PgPool, Registry, String, impl Fn() -> usize) {
    let (url, received) = instance_server("").await;
    let registry = reaching_its_instance();
    let (pool, id) = synced_at(&registry, &url).await;
    sqlx::query("update knobas.source_config set config = $2 where id = $1")
        .bind(&id)
        .bind(serde_json::json!({ "view_standing": standing }))
        .execute(&pool)
        .await
        .unwrap();
    let reads = move || {
        received
            .lock()
            .unwrap()
            .iter()
            .filter(|(method, path, _)| method == "GET" && path == "/views/survey-1")
            .count()
    };
    (pool, std::sync::Arc::new(registry), id, reads)
}

fn secrets() -> std::sync::Arc<dyn knobas_secrets::SecretStore> {
    std::sync::Arc::new(knobas_secrets::MemoryStore::new())
}

/// The survey's view as a detail reads it (`sources::crud::view`), its
/// title.
async fn view(pool: &PgPool, registry: &Registry, live: &LiveSources, id: &str) -> String {
    let view = knobas_app::sources::crud::view(
        pool,
        &secrets(),
        registry,
        live,
        &format!("{id}:survey-1"),
        None,
    )
    .await
    .expect("the view reads")
    .expect("the survey draws a view");
    view.sections[0].title.clone()
}

/// The survey's view as a page draws it (`sources::crud::shown`): its title
/// and when knobas read what it answers from, where that is earlier.
async fn shown(
    pool: &PgPool,
    registry: &Registry,
    live: &LiveSources,
    id: &str,
) -> (String, Option<chrono::DateTime<chrono::Utc>>) {
    let shown = knobas_app::sources::crud::shown(
        pool,
        &secrets(),
        registry,
        live,
        &format!("{id}:survey-1"),
        None,
    )
    .await
    .expect("the view reads")
    .expect("the survey draws a view");
    (shown.view.sections[0].title.clone(), shown.held_at)
}

const TITLE: &str = "Quay crane 4 inspection";

/// A view that says `fixed` is kept for the session and never read again,
/// however old.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_fixed_view_is_kept_for_the_session_and_never_read_again() {
    let (pool, registry, id, reads) = viewing("fixed").await;
    let live = LiveSources::default();
    assert_eq!(view(&pool, &registry, &live, &id).await, TITLE);
    assert_eq!(reads(), 1);
    live.age_reads(chrono::TimeDelta::hours(1));
    assert_eq!(view(&pool, &registry, &live, &id).await, TITLE);
    live.settled().await;
    assert_eq!(reads(), 1, "from memory, and never read behind");
}

/// A view that says `moving` is answered from memory and read again behind
/// the answer.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_moving_view_is_answered_from_memory_and_read_again_behind() {
    let (pool, registry, id, reads) = viewing("moving").await;
    let live = LiveSources::default();
    assert_eq!(view(&pool, &registry, &live, &id).await, TITLE);
    assert_eq!(reads(), 1);
    assert_eq!(view(&pool, &registry, &live, &id).await, TITLE);
    live.settled().await;
    assert_eq!(reads(), 2, "from memory, and read again behind");
}

/// A view that says `live`, or says nothing, is read every time.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_live_view_or_one_that_says_nothing_is_read_every_time() {
    for standing in ["live", "unsaid"] {
        let (pool, registry, id, reads) = viewing(standing).await;
        let live = LiveSources::default();
        for _ in 0..3 {
            assert_eq!(view(&pool, &registry, &live, &id).await, TITLE);
        }
        live.settled().await;
        assert_eq!(reads(), 3, "{standing}");
    }
}

/// A view knobas held between sessions follows the standing its source said
/// with it, as a built-in's follows its own (ADR-0042): a fixed one is drawn
/// in the next session with no read and not said to be from earlier; a
/// moving one is drawn from when it was read and read again behind.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_view_held_between_sessions_follows_the_standing_it_was_read_with() {
    for (standing, reads_after, earlier) in [("fixed", 1, false), ("moving", 2, true)] {
        let (pool, registry, id, reads) = viewing(standing).await;
        knobas_app::sources::pace::set_page_pace(
            &pool,
            &id,
            Some(knobas_source::page::Pace::FifteenSeconds),
        )
        .await
        .unwrap();
        let first = LiveSources::default();
        first.hold_in(pool.clone());
        assert_eq!(
            shown(&pool, &registry, &first, &id).await,
            (TITLE.to_owned(), None)
        );
        first.settled().await;
        assert_eq!(reads(), 1, "{standing}");

        let next = LiveSources::default();
        next.hold_in(pool.clone());
        let (title, held_at) = shown(&pool, &registry, &next, &id).await;
        next.settled().await;
        assert_eq!(title, TITLE, "{standing}");
        assert_eq!(held_at.is_some(), earlier, "{standing}");
        assert_eq!(reads(), reads_after, "{standing}");
    }
}
