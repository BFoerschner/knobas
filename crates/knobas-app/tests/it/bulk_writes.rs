//! **Several writes queued in one command** (#2797, spec #2784): a bulk queues one
//! write for each item in one command, in the order given, all or none. Each
//! is its own row of the queue, so it is sent, held and echoed as a write
//! queued alone would be. Over the fixture's page, as `page_writes` runs it.

use knobas_app::IpcErrorCode;
use knobas_app::sources::{SourcesState, write_queue};
use knobas_core::write_queue::WriteState;
use knobas_source::page::PageAddress;
use knobas_source::table::TableRow;
use serde_json::json;

use crate::page_writes::{PAGE, act, echoes, read, rows, yard};
use crate::refresh::settled;

/// Three rows whose first action the page offers enabled, in the table's
/// order.
async fn three(state: &SourcesState) -> Vec<TableRow> {
    let picked: Vec<TableRow> = rows(&read(state, &PageAddress::new(PAGE, "")).await)
        .into_iter()
        .filter(|row| {
            row.entity.is_some() && row.actions.first().is_some_and(|a| a.disabled.is_none())
        })
        .take(3)
        .collect();
    assert_eq!(picked.len(), 3, "three rows with an action at noon");
    picked
}

/// Sync the yard once and wait for the run to end, so the mirror holds the
/// items a write is queued against.
async fn mirrored(state: &SourcesState) {
    let run = state
        .scheduler
        .trigger("yard", knobas_sync::SyncTrigger::Manual, None)
        .await
        .expect("a run");
    tokio::time::timeout(std::time::Duration::from_secs(60), async {
        loop {
            let finished: bool = sqlx::query_scalar(
                "select finished_at is not null from knobas.sync_run where id = $1",
            )
            .bind(run)
            .fetch_one(&state.pool)
            .await
            .unwrap();
            if finished {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the sync ends");
}

/// How many rows the write queue holds, whatever their state.
async fn queued_rows(state: &SourcesState) -> i64 {
    sqlx::query_scalar("select count(*) from knobas.write_queue")
        .fetch_one(&state.pool)
        .await
        .unwrap()
}

/// **Three writes in one command are three rows, in the order given**, each
/// against its own item, each sent and echoed on its own: *queued*, then
/// *sent*.
#[tokio::test(flavor = "multi_thread")]
async fn three_writes_queued_in_one_command_are_three_rows_each_sent_and_echoed() {
    let state = yard("bulk_writes_three").await;
    let picked = three(&state).await;
    let payloads: Vec<_> = picked.iter().map(|row| act(row, 0)).collect();

    let queued = write_queue::submit_all_in_background(&state, payloads)
        .await
        .expect("queued");

    let targets: Vec<_> = queued.iter().map(|w| w.entity_id.clone()).collect();
    let given: Vec<_> = picked.iter().map(|r| r.entity.clone().unwrap()).collect();
    assert_eq!(targets, given, "one row for each write, in the order given");
    assert!(
        queued.windows(2).all(|pair| pair[0].id < pair[1].id),
        "queued in that order: {queued:?}"
    );
    for write in &queued {
        assert_eq!(settled(&state, write.id).await, WriteState::Sent);
        // The send's echo is recorded after the write's state turns sent, so
        // a read at once may find only *queued* (2 runs in 5 did).
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let mut echoed = echoes(&state, write.id).await;
        while !echoed.iter().any(|verb| verb == "sent") && std::time::Instant::now() < deadline {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            echoed = echoes(&state, write.id).await;
        }
        assert_eq!(
            echoed.first().map(String::as_str),
            Some("queued"),
            "write {} echoes its own queuing first: {echoed:?}",
            write.id
        );
        assert!(
            echoed.iter().any(|verb| verb == "sent"),
            "write {} echoes its own send: {echoed:?}",
            write.id
        );
    }
    state.scheduler.shutdown().await;
}

/// **One write that fails its check refuses the command**, with that write's
/// reason and its place in the list, and no row is queued: not the writes
/// before it, not the ones after.
#[tokio::test(flavor = "multi_thread")]
async fn one_write_that_fails_its_check_refuses_the_command_and_queues_nothing() {
    let state = yard("bulk_writes_refused").await;
    let picked = three(&state).await;
    let mut wrong = act(&picked[1], 0);
    wrong["SourceAction"]["entity"] = json!("nowhere:transfer/1");
    let payloads = vec![act(&picked[0], 0), wrong, act(&picked[2], 0)];

    let refused = write_queue::submit_all_in_background(&state, payloads)
        .await
        .expect_err("refused whole");

    assert_eq!(refused.code, IpcErrorCode::NotFound, "{refused:?}");
    assert!(
        refused.message.starts_with("write 2 of 3: ") && refused.message.contains("nowhere"),
        "names the write and its reason: {}",
        refused.message
    );
    assert_eq!(queued_rows(&state).await, 0, "nothing queued");
    state.scheduler.shutdown().await;
}

/// **A write whose target changed between queuing and sending is held, and
/// the others still go**: each write is held on its own target, as a write
/// queued alone is.
#[tokio::test(flavor = "multi_thread")]
async fn a_write_whose_target_changed_is_held_and_the_others_still_go() {
    let state = yard("bulk_writes_held").await;
    mirrored(&state).await;
    let picked = three(&state).await;
    let payloads: Vec<_> = picked.iter().map(|row| act(row, 0)).collect();

    let queued = write_queue::queue_all(&state, payloads)
        .await
        .expect("queued, nothing sent yet");
    assert!(queued.iter().all(|w| w.state == WriteState::Pending));
    let moved = sqlx::query(
        "update sync.item set payload = payload || '{\"moved\": true}'::jsonb where entity_id = $1",
    )
    .bind(&queued[1].entity_id)
    .execute(&state.pool)
    .await
    .unwrap();
    assert_eq!(moved.rows_affected(), 1, "the mirror holds the target");

    write_queue::flush_now(&state, Some("yard".to_owned()))
        .await
        .expect("flushed");

    let mut states = Vec::new();
    for write in &queued {
        states.push(settled(&state, write.id).await);
    }
    assert_eq!(
        states,
        [WriteState::Sent, WriteState::Held, WriteState::Sent],
        "only the moved target is held"
    );
    state.scheduler.shutdown().await;
}

/// **A bulk over the picked rows queues one write for each row that takes
/// it, in the table's order** (#2800): every row whose bulk-able action is
/// *Pause*, matched by its write and fixed values, picked; those whose own
/// *Pause* is disabled left out, as the bar leaves them out; the rest queued
/// in one command, each against its own item.
#[tokio::test(flavor = "multi_thread")]
async fn a_bulk_over_the_picked_rows_queues_one_write_for_each_row_that_takes_it_in_row_order() {
    let state = yard("bulk_writes_picked").await;
    let pause = |a: &knobas_source::view::ViewAction| {
        a.bulk
            && a.write_op == "source_action"
            && a.values.get("id").map(String::as_str) == Some("pause_transfer")
    };
    let drawn = rows(&read(&state, &PageAddress::new(PAGE, "")).await);
    let picked: Vec<&TableRow> = drawn
        .iter()
        .filter(|row| row.actions.iter().any(pause))
        .collect();
    let taking: Vec<&TableRow> = picked
        .iter()
        .copied()
        .filter(|row| row.actions.iter().any(|a| pause(a) && a.disabled.is_none()))
        .collect();
    assert!(
        taking.len() >= 2 && taking.len() < picked.len(),
        "at noon some picked rows take Pause and some have it disabled: {} of {}",
        taking.len(),
        picked.len()
    );
    let payloads: Vec<_> = taking
        .iter()
        .map(|row| act(row, row.actions.iter().position(pause).unwrap()))
        .collect();

    let queued = write_queue::submit_all_in_background(&state, payloads)
        .await
        .expect("queued");

    let targets: Vec<_> = queued.iter().map(|w| w.entity_id.clone()).collect();
    let given: Vec<_> = taking.iter().map(|r| r.entity.clone().unwrap()).collect();
    assert_eq!(
        targets, given,
        "one write for each row that takes it, in the table's order"
    );
    assert!(
        queued.windows(2).all(|pair| pair[0].id < pair[1].id),
        "queued in that order: {queued:?}"
    );
    assert!(queued.iter().all(|w| w.op == "source_action"));
    assert_eq!(
        queued_rows(&state).await,
        taking.len() as i64,
        "no write for a row left out"
    );
    state.scheduler.shutdown().await;
}

/// **An action that names its items writes to those and no others** (#2801,
/// spec #2784): the yard's head scoped to a lane carries *Retry all N…*,
/// naming the lane's failed transfers. The shell queues one write for each
/// item it names, in one command and in the order named, and the queue
/// holds exactly those: no failed transfer of another lane, no row of the
/// table. Each is sent on its own.
#[tokio::test(flavor = "multi_thread")]
async fn an_action_that_names_its_items_queues_one_write_for_each_and_no_other() {
    let state = yard("bulk_writes_named").await;
    let mut found = None;
    for lane in ["reefer", "feeder", "rail"] {
        let mut address = PageAddress::new(PAGE, "");
        address.state.insert("scope".into(), vec![lane.into()]);
        let view = read(&state, &address).await;
        let Some(knobas_source::view::Block::PageHead { actions, .. }) =
            view.sections[0].blocks.first()
        else {
            panic!("a head first: {view:?}");
        };
        if let Some(all) = actions.iter().find(|a| !a.items.is_empty()) {
            found = Some((lane, all.clone()));
            break;
        }
    }
    let (lane, all) = found.expect("a lane's head names its failed transfers at noon");
    assert!(all.label.starts_with("Retry all"), "{all:?}");
    let yard_rows = rows(&read(&state, &PageAddress::new(PAGE, "")).await);
    let failed = |of_lane: bool| -> Vec<String> {
        let mut keys: Vec<String> = yard_rows
            .iter()
            .filter(|row| crate::page_writes::state_of(row) == "failed")
            .filter(|row| !of_lane || row.key.starts_with(&format!("{lane}-")))
            .map(|row| row.entity.clone().unwrap())
            .collect();
        keys.sort();
        keys
    };
    let mut named = all.items.clone();
    named.sort();
    assert_eq!(
        named,
        failed(true),
        "it names its lane's failed transfers, no other"
    );
    assert!(
        failed(false).len() > named.len(),
        "another lane holds a failed one, which it leaves out: {:?}",
        failed(false)
    );
    // As the shell builds them: the action's fixed answers, against each item.
    let payloads: Vec<_> = all
        .items
        .iter()
        .map(|item| json!({ "SourceAction": { "entity": item, "id": all.values["id"], "fields": {} } }))
        .collect();

    let queued = write_queue::submit_all_in_background(&state, payloads)
        .await
        .expect("queued");

    let targets: Vec<_> = queued.iter().map(|w| w.entity_id.clone()).collect();
    assert_eq!(
        targets, all.items,
        "one write for each item, in the order named"
    );
    assert_eq!(
        queued_rows(&state).await,
        all.items.len() as i64,
        "and no write to anything it does not name"
    );
    for write in &queued {
        assert_eq!(settled(&state, write.id).await, WriteState::Sent);
    }
    state.scheduler.shutdown().await;
}
