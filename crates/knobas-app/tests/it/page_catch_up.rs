//! **A watch brings the mirror up to date** (#2746, spec #2719, ADR-0067):
//! after a watch's read, the rows on screen that name an item are compared
//! with the mirror, and an item the mirror lacks, or holds in another state
//! than the row shows, is refreshed (ADR-0031), in the background lane, under
//! the source's lock only if it is free. The fixture loaded into the
//! registry, a source of it with its yard on at noon, under a scheduler
//! started as the app starts it, synced once.

use knobas_app::sources::SourcesState;
use knobas_app::sources::catch_up::{CATCH_UP_MOST, CaughtUp, SeenRow, catch_up};
use knobas_source::page::PageAddress;
use knobas_source::table::TableRow;
use knobas_source::view::{Block, SourceView, ViewValue};
use serde_json::json;

use crate::refresh::scheduled;

const PAGE: &str = "wasm-fixture:survey-desk";
const ROLE: &str = "wasm-fixture:survey-desk";
const NOON: &str = "2026-12-01T12:00:00Z";

fn noon() -> chrono::DateTime<chrono::Utc> {
    chrono::DateTime::parse_from_rfc3339(NOON)
        .unwrap()
        .with_timezone(&chrono::Utc)
}

/// One source of the fixture, `yard`, with its yard on at noon, synced once
/// with the engine judging keep times at noon too.
async fn yard(name: &str) -> SourcesState {
    let adapter = knobas_wasm_host::WasmAdapter::load(&knobas_wasm_host::fixture_component())
        .expect("the fixture loads; `just wasm-fixture` builds it");
    let registry = knobas_app::sources::Registry::default();
    registry.add(adapter).expect("the fixture's kind is free");
    let (state, _heard) = scheduled(
        name,
        registry,
        "wasm-fixture",
        &[("yard", json!({ "lanes": true, "now": NOON }))],
    )
    .await;
    let source = state
        .registry
        .build(knobas_source::instance::SourceInstance {
            id: "yard".to_owned(),
            kind: "wasm-fixture".to_owned(),
            display_name: "yard".to_owned(),
            base_url: String::new(),
            auth: None,
            secret: None,
            account: None,
            config: json!({ "lanes": true, "now": NOON }),
        })
        .expect("the yard builds");
    let mut conn = state.pool.acquire().await.unwrap();
    knobas_sync::expiry::at(
        noon(),
        knobas_sync::run_from_stored_cursor(&mut conn, &state.pool, source.as_ref()),
    )
    .await
    .expect("the yard syncs");
    state
}

async fn read(state: &SourcesState) -> SourceView {
    knobas_app::sources::crud::page_view(
        &state.pool,
        &state.secrets,
        &state.registry,
        &state.live,
        "yard",
        &PageAddress::new(PAGE, ""),
    )
    .await
    .expect("the read answers")
    .expect("the fixture has the page")
}

fn rows(view: &SourceView) -> Vec<TableRow> {
    match view.sections[0].blocks.last() {
        Some(Block::Table { rows, .. }) => rows.clone(),
        other => panic!("a table last: {other:?}"),
    }
}

fn state_of(row: &TableRow) -> String {
    match &row.cells[0] {
        Some(ViewValue::State { word, .. }) => word.clone(),
        other => panic!("a state first: {other:?}"),
    }
}

/// What the shell hands over of a row on screen: the item it names, and the
/// state its state cell shows.
fn seen(row: &TableRow) -> SeenRow {
    SeenRow {
        entity: row.entity.clone().expect("a yard row names its transfer"),
        state: Some(state_of(row)),
    }
}

/// The catch-up after a read, with the engine judging keep times at noon.
async fn caught(state: &SourcesState, rows: &[SeenRow]) -> CaughtUp {
    knobas_sync::expiry::at(noon(), catch_up(state, "yard", ROLE, rows.to_vec()))
        .await
        .expect("the catch-up runs")
}

/// The state the mirror holds `entity` in, live; `None` where it holds no
/// live copy.
async fn mirrored(state: &SourcesState, entity: &str) -> Option<String> {
    sqlx::query_scalar("select payload->>'state' from sync.live_item where entity_id = $1")
        .bind(entity)
        .fetch_optional(&state.pool)
        .await
        .unwrap()
}

async fn runs(state: &SourcesState) -> i64 {
    sqlx::query_scalar("select count(*) from knobas.sync_run where source_id = 'yard'")
        .fetch_one(&state.pool)
        .await
        .unwrap()
}

/// The nav's count of the page's warn tone, its waiting transfers (#2741).
async fn waiting(state: &SourcesState) -> u32 {
    knobas_app::sources::nav::page_counts(&state.pool, state.registry.as_ref())
        .await
        .unwrap()
        .into_iter()
        .find(|page| page.role == ROLE)
        .expect("the fixture's page is counted")
        .counts
        .into_iter()
        .find(|count| count.tone == knobas_source::Tone::Warn)
        .map_or(0, |count| count.count)
}

/// The yard's rows whose item the mirror holds no live copy of.
async fn lacking(state: &SourcesState, view: &SourceView) -> Vec<TableRow> {
    let mut out = Vec::new();
    for row in rows(view) {
        if mirrored(state, row.entity.as_deref().unwrap())
            .await
            .is_none()
        {
            out.push(row);
        }
    }
    out
}

/// **An item the mirror lacks is refreshed**, a bounded number a read, and
/// the launcher finds it then, with no run made.
#[tokio::test(flavor = "multi_thread")]
async fn a_row_naming_an_item_the_mirror_lacks_has_it_refreshed_and_the_launcher_finds_it() {
    let state = yard("catch_up_lacks").await;
    let view = read(&state).await;
    let lacking = lacking(&state, &view).await;
    assert!(
        lacking.len() > CATCH_UP_MOST,
        "the yard shows more done transfers than the sync keeps: {}",
        lacking.len()
    );
    let runs_before = runs(&state).await;

    let seen_rows: Vec<SeenRow> = lacking.iter().map(seen).collect();
    let answer = caught(&state, &seen_rows).await;
    let first: Vec<String> = seen_rows
        .iter()
        .take(CATCH_UP_MOST)
        .map(|row| row.entity.clone())
        .collect();
    assert_eq!(answer.asked, first, "the first rows, at most the bound");
    assert!(!answer.run_in_flight);
    for (row, entity) in lacking.iter().zip(&first) {
        assert_eq!(
            mirrored(&state, entity).await,
            Some(state_of(row)),
            "{entity} is in the mirror as the row shows it"
        );
    }
    assert_eq!(
        mirrored(&state, &seen_rows[CATCH_UP_MOST].entity).await,
        None,
        "past the bound waits for the next read"
    );

    // A transfer is called by its flow and its container.
    let container = match &lacking[0].cells[2] {
        Some(ViewValue::Mono { text }) => text.clone(),
        other => panic!("the container third: {other:?}"),
    };
    let found = knobas_app::commands::search::search_inner(
        &state.pool,
        state.registry.as_ref(),
        knobas_search::SearchQuery {
            titles: false,
            raw: container.clone(),
            limit: 20,
            filters: knobas_search::SearchFilters {
                sources: vec!["yard".to_owned()],
                ..knobas_search::SearchFilters::default()
            },
        },
    )
    .await
    .unwrap();
    assert!(
        found
            .groups
            .iter()
            .flat_map(|group| &group.hits)
            .any(|hit| Some(&hit.row.entity_id) == lacking[0].entity.as_ref()),
        "the launcher finds {container}: {found:?}"
    );

    // The next read goes on where this one stopped.
    let next = caught(&state, &seen_rows).await;
    assert_eq!(
        next.asked.first(),
        Some(&seen_rows[CATCH_UP_MOST].entity),
        "{next:?}"
    );
    assert_eq!(runs(&state).await, runs_before, "no run was made");
    state.scheduler.shutdown().await;
}

/// **An item the mirror holds in another state than the row shows is
/// refreshed**; one it holds as the row shows is asked nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_row_in_another_state_than_the_mirror_has_its_item_refreshed() {
    let state = yard("catch_up_state").await;
    let view = read(&state).await;
    let running = rows(&view)
        .into_iter()
        .find(|row| state_of(row) == "running")
        .expect("a running transfer at noon");
    let entity = running.entity.clone().unwrap();
    assert_eq!(mirrored(&state, &entity).await.as_deref(), Some("running"));

    let same = caught(&state, &[seen(&running)]).await;
    assert!(same.asked.is_empty(), "the mirror agrees: {same:?}");

    sqlx::query(
        "update sync.item set payload = jsonb_set(payload, '{state}', '\"waiting\"')
          where entity_id = $1",
    )
    .bind(&entity)
    .execute(&state.pool)
    .await
    .unwrap();
    let waiting_before = waiting(&state).await;
    let runs_before = runs(&state).await;
    let answer = caught(&state, &[seen(&running)]).await;
    assert_eq!(answer.asked, std::slice::from_ref(&entity));
    assert_eq!(mirrored(&state, &entity).await.as_deref(), Some("running"));
    assert_eq!(
        waiting(&state).await,
        waiting_before - 1,
        "the nav's count of waiting transfers moved with the refresh"
    );
    assert_eq!(runs(&state).await, runs_before, "no run was made");
    state.scheduler.shutdown().await;
}

/// **Nothing is asked while a run of the source holds its lock**: the
/// catch-up never waits for a run and never makes one stand aside.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_read_while_a_run_of_the_source_is_in_flight() {
    let state = yard("catch_up_run").await;
    let view = read(&state).await;
    let lacking = lacking(&state, &view).await;
    let mut run = state.pool.acquire().await.unwrap();
    sqlx::query("select pg_advisory_lock(hashtext('yard'))")
        .execute(&mut *run)
        .await
        .unwrap();

    let seen_rows: Vec<SeenRow> = lacking.iter().map(seen).collect();
    let answer = caught(&state, &seen_rows).await;
    assert!(answer.run_in_flight, "{answer:?}");
    assert!(answer.asked.is_empty(), "{answer:?}");
    assert_eq!(mirrored(&state, &seen_rows[0].entity).await, None);

    sqlx::query("select pg_advisory_unlock(hashtext('yard'))")
        .execute(&mut *run)
        .await
        .unwrap();
    let after = caught(&state, &seen_rows).await;
    assert_eq!(after.asked.len(), CATCH_UP_MOST, "the run over: {after:?}");
    state.scheduler.shutdown().await;
}

/// The yard's source row told `fault`. Its live instance is built again from
/// the changed row, and the catch-up's memory is kept: no `forget`.
async fn fault(state: &SourcesState, fault: &str) {
    sqlx::query(
        "update knobas.source_config set config = config || jsonb_build_object('fault', $1::text)
          where id = 'yard'",
    )
    .bind(fault)
    .execute(&state.pool)
    .await
    .unwrap();
}

/// **A refresh that fails is only a failed read**: it ends the catch-up,
/// nothing past it is asked, nothing is remembered, and the next read asks
/// it again.
#[tokio::test(flavor = "multi_thread")]
async fn a_refresh_that_fails_ends_the_catch_up_and_is_asked_at_the_next_read() {
    let state = yard("catch_up_fails").await;
    let view = read(&state).await;
    let seen_rows: Vec<SeenRow> = lacking(&state, &view).await.iter().map(seen).collect();
    assert!(seen_rows.len() > 1, "{seen_rows:?}");
    let first = seen_rows[0].clone();

    fault(&state, "unreachable").await;
    let failed = caught(&state, &seen_rows).await;
    assert_eq!(
        failed.asked,
        std::slice::from_ref(&seen_rows[0].entity),
        "the first one failed and ended it"
    );
    assert!(!failed.run_in_flight);
    assert_eq!(mirrored(&state, &seen_rows[0].entity).await, None);

    fault(&state, "none").await;
    let next = caught(&state, &seen_rows).await;
    assert_eq!(
        next.asked.first(),
        Some(&seen_rows[0].entity),
        "asked again at the next read: {next:?}"
    );
    assert_eq!(mirrored(&state, &first.entity).await, first.state);
    state.scheduler.shutdown().await;
}

/// **No read loops**: an item a row names that a refresh did not bring into
/// the mirror as the row shows it (the source has it no longer, or its keep
/// time is past) is asked once for that state, and again only once the row
/// shows another. An expired item the row shows in the state it expired in
/// is asked nothing.
#[tokio::test(flavor = "multi_thread")]
async fn an_item_a_refresh_could_not_bring_is_not_asked_again_until_its_row_moves() {
    let state = yard("catch_up_loop").await;
    let gone = SeenRow {
        entity: "yard:no-such-transfer".to_owned(),
        state: Some("running".to_owned()),
    };
    assert_eq!(
        caught(&state, std::slice::from_ref(&gone)).await.asked,
        std::slice::from_ref(&gone.entity)
    );
    assert!(
        caught(&state, std::slice::from_ref(&gone))
            .await
            .asked
            .is_empty(),
        "asked once for the state the row shows"
    );
    let moved = SeenRow {
        state: Some("failed".to_owned()),
        ..gone.clone()
    };
    assert_eq!(
        caught(&state, &[moved]).await.asked,
        std::slice::from_ref(&gone.entity)
    );

    // An expired transfer: a tombstone marked so, whose payload stays.
    let view = read(&state).await;
    let done = rows(&view)
        .into_iter()
        .find(|row| state_of(row) == "done" && row.entity.is_some())
        .expect("a done transfer");
    let entity = done.entity.clone().unwrap();
    caught(&state, &[seen(&done)]).await;
    sqlx::query("update knobas.entity set deleted_at = now(), expired = true where id = $1")
        .bind(&entity)
        .execute(&state.pool)
        .await
        .unwrap();
    // A new memory, as after a restart: the mirror alone says it is held.
    state.live.forget("yard");
    let answer = caught(&state, &[seen(&done)]).await;
    assert!(
        answer.asked.is_empty(),
        "expired as the row shows it: {answer:?}"
    );
    state.scheduler.shutdown().await;
}

/// What `page_held` answers of the yard's first address: whether it is the
/// mirror's draw, and from when.
async fn held(state: &SourcesState) -> (bool, chrono::DateTime<chrono::Utc>) {
    let shown = knobas_app::sources::crud::page_held(
        &state.pool,
        &state.secrets,
        &state.registry,
        &state.live,
        "yard",
        &PageAddress::new(PAGE, ""),
    )
    .await
    .expect("the held answer answers")
    .expect("a read of it is held");
    (shown.drawn, shown.held_at.expect("it says from when"))
}

/// **A catch-up does not overtake the read that caused it** (#2770): the
/// refresh brings into the mirror what that read already showed, so the
/// read stays the answer drawn first, labelled with its own instant, not
/// the mirror's "as of the last sync". Another refresh of the item does
/// overtake it.
#[tokio::test(flavor = "multi_thread")]
async fn the_read_a_catch_up_followed_is_still_drawn_first_until_the_item_changes_again() {
    let state = yard("catch_up_held").await;
    state.live.hold_in(state.pool.clone());
    let view = read(&state).await;
    let (drawn, read_at) = held(&state).await;
    assert!(!drawn, "the read is held and drawn first");

    let running = rows(&view)
        .into_iter()
        .find(|row| state_of(row) == "running")
        .expect("a running transfer at noon");
    let entity = running.entity.clone().unwrap();
    sqlx::query(
        "update sync.item set payload = jsonb_set(payload, '{state}', '\"waiting\"')
          where entity_id = $1",
    )
    .bind(&entity)
    .execute(&state.pool)
    .await
    .unwrap();
    let answer = caught(&state, &[seen(&running)]).await;
    assert_eq!(answer.asked, std::slice::from_ref(&entity));
    assert_eq!(
        held(&state).await,
        (false, read_at),
        "the read the catch-up followed is still the answer, from its own instant"
    );

    // The same item refreshed again, not by a catch-up (a detail's refresh,
    // a write's): the source's items changed after the read.
    knobas_sync::expiry::at(
        noon(),
        knobas_app::sources::refresh::refresh(
            &state.scheduler,
            &entity,
            None,
            knobas_sync::refresh::Lock::Wait,
        ),
    )
    .await
    .expect("the refresh answers");
    assert!(
        held(&state).await.0,
        "a refresh after the read overtakes it: the mirror is drawn"
    );
    state.scheduler.shutdown().await;
}
