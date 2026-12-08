//! **Recovery writes from a transfer's toolbar** (#2795, spec #2784): over
//! the fixture's page, as `page_writes` runs it. A *Delete…* goes through
//! the write queue like every other write, echoes, and takes the transfer
//! out of the mirror: the read-back's refresh answers gone, so knobas
//! tombstones it, and the launcher no longer finds it. A *Restart…*
//! (#2813) is queued the same way, echoes, and the transfer it walks again
//! is followed until it rests.

use knobas_app::sources::{SourcesState, write_queue};
use knobas_core::write_queue::WriteState;
use knobas_source::page::PageAddress;
use knobas_source::view::{Block, ViewAction};
use serde_json::json;

use crate::page_writes::{PAGE, ahead, mirrored, movable, read, rows, state_of};
use crate::refresh::{run_after, settled};

/// The launcher's hits for `raw` among the yard's items.
async fn found(state: &SourcesState, raw: &str) -> Vec<String> {
    knobas_app::commands::search::search_inner(
        &state.pool,
        &*state.registry,
        knobas_search::SearchQuery {
            titles: false,
            raw: raw.to_owned(),
            limit: 50,
            filters: knobas_search::SearchFilters {
                sources: vec!["yard".to_owned()],
                ..knobas_search::SearchFilters::default()
            },
        },
    )
    .await
    .expect("the launcher answers")
    .groups
    .iter()
    .flat_map(|group| group.hits.iter().map(|hit| hit.row.entity_id.clone()))
    .collect()
}

/// The toolbar of transfer `key`'s own address.
async fn toolbar(state: &SourcesState, key: &str) -> Vec<ViewAction> {
    let view = read(state, &PageAddress::new(PAGE, format!("transfer/{key}"))).await;
    match &view.sections[0].blocks[0] {
        Block::PageHead { actions, .. } => actions.clone(),
        other => panic!("a head: {other:?}"),
    }
}

/// The verbs the activity stream holds for write `id`, oldest first.
async fn echoes(state: &SourcesState, id: i64) -> Vec<String> {
    sqlx::query_scalar(
        "select verb from knobas.activity where (detail->>'write_id')::bigint = $1 order by id",
    )
    .bind(id)
    .fetch_all(&state.pool)
    .await
    .unwrap()
}

/// **A Delete that lands leaves the transfer tombstoned** (#2795): the
/// toolbar's *Delete…* is queued as the page queues it, against the
/// transfer its action names, sent, and echoed; the read-back's refresh
/// answers gone, so the mirror tombstones the transfer, and the launcher,
/// which found it by its key before, no longer does. A run after the write
/// does not bring it back.
#[tokio::test(flavor = "multi_thread")]
async fn a_delete_that_lands_leaves_the_transfer_tombstoned() {
    let state = movable("page_recovery_delete").await;
    let all = rows(&read(&state, &PageAddress::new(PAGE, "")).await);
    let newest_done = all
        .iter()
        .find(|r| state_of(r) == "done")
        .expect("a done transfer now")
        .clone();
    // The newest done one: a full sync keeps a lane's newest few.
    synced(&state).await;
    assert!(
        mirrored(&state, newest_done.entity.as_deref().unwrap())
            .await
            .is_some(),
        "the sync mirrors it"
    );
    let done = newest_done;
    let entity = done.entity.clone().unwrap();
    let container = container_of(&done);
    until_found(&state, &container, &entity).await;

    let delete = toolbar(&state, &done.key)
        .await
        .into_iter()
        .find(|a| a.label == "Delete…")
        .expect("a done transfer's toolbar offers Delete…");
    assert!(delete.confirm.is_some(), "it asks");
    let queued = write_queue::submit_in_background(
        &state,
        json!({ "SourceAction": {
            "entity": delete.entity.clone().expect("it names the transfer"),
            "id": delete.values["id"],
            "fields": {},
        } }),
    )
    .await
    .expect("queued");
    assert_eq!(queued.entity_id, entity, "held against its item");
    assert_eq!(settled(&state, queued.id).await, WriteState::Sent);
    run_after(&state.pool, "yard", queued.id).await;

    let deleted: Option<bool> =
        sqlx::query_scalar("select deleted_at is not null from knobas.entity where id = $1")
            .bind(&entity)
            .fetch_optional(&state.pool)
            .await
            .unwrap();
    assert_eq!(deleted, Some(true), "tombstoned");
    // By the read-back's refresh, which answered gone, not by the run that
    // followed, which hands it deleted too.
    let by_the_refresh: Option<bool> = sqlx::query_scalar(
        "select e.deleted_at < (
             select min(r.started_at) from knobas.sync_run r, knobas.write_queue w
              where w.id = $2 and r.source_id = 'yard' and r.started_at > w.settled_at)
           from knobas.entity e where e.id = $1",
    )
    .bind(&entity)
    .bind(queued.id)
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(by_the_refresh, Some(true), "tombstoned before the run");
    assert!(
        !found(&state, &container).await.contains(&entity),
        "the launcher no longer finds it"
    );
    let verbs = echoes(&state, queued.id).await;
    assert!(
        verbs.first().map(String::as_str) == Some("queued"),
        "echoed: {verbs:?}"
    );
    state.scheduler.shutdown().await;
}

/// **A Restart is queued, echoes, and is followed until it rests**
/// (#2813): a done transfer's toolbar offers *Restart…*, which asks; it is
/// queued as the page queues it, against the transfer its action names,
/// sent and echoed. The read-back finds the transfer running again, none of
/// the states it rests in, so it is followed though no page shows it; once
/// the clock walks it to `done`, the follow brings that in and ends.
#[tokio::test(flavor = "multi_thread")]
async fn a_restart_is_queued_echoes_and_is_followed_until_it_rests() {
    let state = movable("page_recovery_restart").await;
    let done = rows(&read(&state, &PageAddress::new(PAGE, "")).await)
        .into_iter()
        .find(|r| state_of(r) == "done")
        .expect("a done transfer now");
    let entity = done.entity.clone().unwrap();
    let restart = toolbar(&state, &done.key)
        .await
        .into_iter()
        .find(|a| a.label == "Restart…")
        .expect("a done transfer's toolbar offers Restart…");
    assert!(restart.confirm.is_some(), "it asks");
    let queued = write_queue::submit_in_background(
        &state,
        json!({ "SourceAction": {
            "entity": restart.entity.clone().expect("it names the transfer"),
            "id": restart.values["id"],
            "fields": {},
        } }),
    )
    .await
    .expect("queued");
    assert_eq!(queued.entity_id, entity, "held against its item");
    assert_eq!(settled(&state, queued.id).await, WriteState::Sent);
    run_after(&state.pool, "yard", queued.id).await;
    assert_eq!(mirrored(&state, &entity).await.as_deref(), Some("running"));
    let verbs = echoes(&state, queued.id).await;
    assert!(
        verbs.first().map(String::as_str) == Some("queued"),
        "echoed: {verbs:?}"
    );
    let followed = || knobas_app::sources::follow_run::followed(&state.scheduler, "yard");
    crate::refresh::until("the restarted transfer is followed", || async {
        followed() == [entity.clone()]
    })
    .await;

    ahead(&state, 120).await;
    crate::refresh::until("the follow brings it rested", || async {
        mirrored(&state, &entity).await.as_deref() == Some("done")
    })
    .await;
    crate::refresh::until("the follow ends", || async { followed().is_empty() }).await;
    state.scheduler.shutdown().await;
}

/// Wait until the launcher finds `entity` by `words`.
async fn until_found(state: &SourcesState, words: &str, entity: &str) {
    crate::refresh::until("the launcher finds the transfer", || async {
        found(state, words).await.iter().any(|hit| hit == entity)
    })
    .await;
}

/// A row's container number (`1234567` of `QWRU 1234567`), which its
/// title holds.
fn container_of(row: &knobas_source::table::TableRow) -> String {
    match &row.cells[2] {
        Some(knobas_source::view::ViewValue::Mono { text }) => {
            text.rsplit(' ').next().unwrap().to_owned()
        }
        other => panic!("a container: {other:?}"),
    }
}

/// Sync the yard once and wait for the run to end.
async fn synced(state: &SourcesState) {
    let run = state
        .scheduler
        .trigger("yard", knobas_sync::SyncTrigger::Manual, None)
        .await
        .expect("a run");
    crate::refresh::until("the sync ends", || async {
        sqlx::query_scalar::<_, bool>(
            "select finished_at is not null from knobas.sync_run where id = $1",
        )
        .bind(run)
        .fetch_one(&state.pool)
        .await
        .unwrap()
    })
    .await;
}
