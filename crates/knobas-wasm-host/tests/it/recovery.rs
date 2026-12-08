//! **Recovery writes on a transfer** (#2795, spec #2784): a transfer's
//! toolbar on its own address holds the writes its state allows and leaves
//! the others out; one it allows but cannot take now is drawn disabled with
//! the fixture's reason. *Skip the step…*, *Abort…*, *Restart…* (#2813)
//! and *Delete…* each ask in a sentence that says what will not happen
//! afterwards. A landed *Restart…* walks the transfer again from its first
//! step to rest `done`. A landed *Delete…* takes the transfer out of the
//! yard: its refresh answers gone, handed the mirror's payload or not, so
//! knobas tombstones it.

use knobas_source::instance::SourceInstance;
use knobas_source::page::PageAddress;
use knobas_source::table::TableRow;
use knobas_source::view::{Block, SourceView, ViewAction, ViewValue};
use knobas_source::{RefreshAnswer, Source, SourceError, WriteOp};
use serde_json::json;

const PAGE: &str = "wasm-fixture:survey-desk";

/// A yard at `now` whose clock a test moves through the kept memory.
fn movable_yard(now: &str) -> Box<dyn Source> {
    knobas_wasm_host::load_fixture()
        .build(SourceInstance {
            id: "yard".to_owned(),
            kind: "wasm-fixture".to_owned(),
            display_name: "Harbour yard".to_owned(),
            base_url: "https://yard.example".to_owned(),
            auth: None,
            secret: None,
            account: None,
            config: json!({ "lanes": true, "now": now, "kept_script": true }),
        })
        .expect("the fixture builds")
}

const NOON: &str = "2026-12-01T12:00:00Z";

async fn ahead(source: &dyn Source, secs: i64) {
    let kept = source
        .reachable_transitions(&format!("kept:set yard-ahead {secs}"))
        .await
        .expect("the script runs");
    assert_eq!(kept, ["ok"]);
}

async fn view(source: &dyn Source, path: &str) -> SourceView {
    source
        .page_view(&PageAddress::new(PAGE, path))
        .await
        .expect("the read crosses")
        .expect("the fixture has the page")
}

async fn yard_rows(source: &dyn Source) -> Vec<TableRow> {
    let view = view(source, "").await;
    let Some(Block::Table { rows, .. }) = view.sections[0].blocks.last() else {
        panic!("a table: {view:?}");
    };
    rows.clone()
}

fn state(row: &TableRow) -> String {
    match &row.cells[0] {
        Some(ViewValue::State { word, .. }) => word.clone(),
        other => panic!("a state: {other:?}"),
    }
}

async fn first_in(source: &dyn Source, word: &str) -> TableRow {
    yard_rows(source)
        .await
        .into_iter()
        .find(|row| state(row) == word)
        .unwrap_or_else(|| panic!("a {word} transfer"))
}

/// The page head of a transfer's address and its toolbar.
async fn toolbar(source: &dyn Source, key: &str) -> (String, Vec<ViewAction>) {
    let view = view(source, &format!("transfer/{key}")).await;
    let Block::PageHead { title, actions, .. } = &view.sections[0].blocks[0] else {
        panic!("a head: {view:?}");
    };
    (title.clone(), actions.clone())
}

fn write(entity: &str, id: &str) -> WriteOp {
    WriteOp::SourceAction {
        entity: entity.to_owned(),
        id: id.to_owned(),
        fields: std::collections::BTreeMap::new(),
    }
}

async fn refreshed(source: &dyn Source, entity: &str) -> serde_json::Value {
    let RefreshAnswer::Item(item) = source.refresh(entity).await.expect("refreshed") else {
        panic!("{entity} is read back");
    };
    item.payload
}

/// One action of a toolbar as a reader meets it: its words, its write, why
/// it is disabled, and whether it asks and is drawn as a danger.
type Drawn = (String, String, Option<String>, bool, bool);

fn drawn(actions: &[ViewAction]) -> Vec<Drawn> {
    actions
        .iter()
        .map(|a| {
            (
                a.label.clone(),
                a.values.get("id").cloned().unwrap_or_default(),
                a.disabled.clone(),
                a.confirm.is_some(),
                a.danger,
            )
        })
        .collect()
}

fn d(label: &str, id: &str, disabled: Option<&str>, asks: bool, danger: bool) -> Drawn {
    (
        label.to_owned(),
        id.to_owned(),
        disabled.map(str::to_owned),
        asks,
        danger,
    )
}

/// **Each state offers exactly the writes it allows** (#2795): a running
/// transfer *Pause*, *Abort…* and *Delete…*; a paused one *Resume* in place
/// of *Pause*; a waiting one *Pause* disabled with the fixture's reason,
/// *Recover* (#2802), which asks nothing, *Skip the step…*, *Abort…* and
/// *Delete…*; a failed one *Retry…* in place of *Pause*; a done one
/// *Restart…* (#2813) and *Delete…*. Each names the transfer, since the
/// address is no item, and none is bulk-able.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_transfer_s_toolbar_holds_the_writes_its_state_allows() {
    let source = movable_yard(NOON);
    let delete = || d("Delete…", "delete_transfer", None, true, true);
    let abort = || d("Abort…", "abort_transfer", None, true, true);
    let skip = || d("Skip the step…", "skip_step", None, true, false);
    let restart = || d("Restart…", "restart_transfer", None, true, false);
    let wanted = |word: &str| -> Vec<Drawn> {
        match word {
            "running" => vec![
                d("Pause", "pause_transfer", None, false, false),
                abort(),
                delete(),
            ],
            "paused" => vec![
                d("Resume", "resume_transfer", None, false, false),
                abort(),
                delete(),
            ],
            "waiting" => vec![
                d(
                    "Pause",
                    "pause_transfer",
                    Some("A waiting transfer can be paused once the yard lets it go."),
                    false,
                    false,
                ),
                d("Recover", "recover_transfer", None, false, false),
                skip(),
                abort(),
                delete(),
            ],
            "failed" => vec![
                d("Retry…", "retry_transfer", None, true, false),
                skip(),
                abort(),
                delete(),
            ],
            "done" => vec![restart(), delete()],
            other => panic!("no {other} transfer at noon"),
        }
    };
    for word in ["running", "paused", "waiting", "failed", "done"] {
        let row = first_in(&*source, word).await;
        let (_, actions) = toolbar(&*source, &row.key).await;
        assert_eq!(drawn(&actions), wanted(word), "{word} {}", row.key);
        for action in &actions {
            assert_eq!(
                action.entity, row.entity,
                "{} names its transfer",
                action.label
            );
            assert!(!action.bulk, "{}", action.label);
        }
    }
    let descriptor = source.descriptor();
    for id in [
        "skip_step",
        "abort_transfer",
        "restart_transfer",
        "delete_transfer",
        "recover_transfer",
    ] {
        assert!(
            descriptor.source_actions.iter().any(|a| a == id),
            "{id} is declared"
        );
    }
}

/// **Each asking write says what will not happen afterwards** (#2795), in
/// the fixture's sentence, naming the transfer and its step.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn each_asking_write_says_what_will_not_happen_afterwards() {
    let source = movable_yard(NOON);
    let failed = first_in(&*source, "failed").await;
    let (_, actions) = toolbar(&*source, &failed.key).await;
    let asks = |id: &str| {
        actions
            .iter()
            .find(|a| a.values.get("id").map(String::as_str) == Some(id))
            .and_then(|a| a.confirm.clone())
            .unwrap_or_else(|| panic!("{id} asks"))
    };
    let step = state_step(&failed);
    let key = &failed.key;
    assert!(
        asks("skip_step").starts_with(&format!("Skip {step} of {key}? It goes on at "))
            && asks("skip_step").ends_with(&format!(
                "as if {step} had worked. What {step} would have done does not happen."
            )),
        "{}",
        asks("skip_step")
    );
    assert_eq!(
        asks("abort_transfer"),
        format!(
            "Abort {key}? It ends where it stands, at {step}. No step after it happens, and it can't be recovered afterwards, only restarted from its first step."
        )
    );
    assert_eq!(
        asks("delete_transfer"),
        format!(
            "Delete {key}? The yard aborts it if it still runs and deletes it with its trace. It can't be undone: nothing finds it afterwards, in the yard or in knobas."
        )
    );
}

/// **A transfer the yard let go takes no writes** (#2795: "one the state
/// allows but that cannot be taken now is drawn disabled with its reason"):
/// its log still opens it, with the toolbar its state allows, but each
/// write, the problem block's too, is drawn disabled with the fixture's
/// reason, and the write is refused.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_transfer_the_yard_let_go_draws_its_writes_disabled() {
    let source = movable_yard(NOON);
    let failed = first_in(&*source, "failed").await;
    let held = toolbar(&*source, &failed.key).await.1;
    assert!(held.iter().all(|a| a.disabled.is_none()), "held: {held:?}");
    // Past the 30 minutes the yard holds a transfer, inside its log's two hours.
    ahead(&*source, 1900).await;
    assert!(
        yard_rows(&*source)
            .await
            .iter()
            .all(|r| r.key != failed.key),
        "the yard let it go"
    );
    let reason = format!("The yard let {} go: it takes no writes.", failed.key);
    let view = view(&*source, &format!("transfer/{}", failed.key)).await;
    let blocks = &view.sections[0].blocks;
    let Block::PageHead { actions, .. } = &blocks[0] else {
        panic!("a head: {view:?}");
    };
    let labels: Vec<&str> = actions.iter().map(|a| a.label.as_str()).collect();
    assert_eq!(labels, ["Retry…", "Skip the step…", "Abort…", "Delete…"]);
    for action in actions {
        assert_eq!(action.disabled.as_ref(), Some(&reason), "{}", action.label);
    }
    let problem = blocks.iter().find_map(|b| match b {
        Block::Problem { actions, .. } => Some(actions),
        _ => None,
    });
    let problem = problem.expect("a failed one's problem block");
    assert!(!problem.is_empty());
    for action in problem {
        assert_eq!(action.disabled.as_ref(), Some(&reason), "{}", action.label);
    }
    let refused = source
        .write(write(failed.entity.as_deref().unwrap(), "delete_transfer"))
        .await;
    assert!(
        matches!(&refused, Err(SourceError::Protocol { message, .. }) if message.contains("holds no transfer")),
        "{refused:?}"
    );
}

/// The step a row's *At* column names.
fn state_step(row: &TableRow) -> String {
    match &row.cells[5] {
        Some(ViewValue::Text { text }) => text.clone(),
        other => panic!("a step: {other:?}"),
    }
}

/// **Skip the step…** (#2795): a failed transfer goes on at the step after
/// the one it failed at, as if that had worked, a step every 10 s, and comes
/// to rest `done`; its trace says the reader skipped it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_skipped_step_walks_on_past_it_and_comes_to_rest() {
    let source = movable_yard(NOON);
    let failed = first_in(&*source, "failed").await;
    let entity = failed.entity.clone().unwrap();
    let before = refreshed(&*source, &entity).await;
    let (step, steps) = (
        before["step"].as_u64().unwrap(),
        before["steps"].as_u64().unwrap(),
    );
    source
        .write(write(&entity, "skip_step"))
        .await
        .expect("it lands");
    let after = refreshed(&*source, &entity).await;
    if step < steps {
        assert_eq!(after["state"], "running", "{after}");
        assert_eq!(after["step"].as_u64(), Some(step + 1), "it goes on past it");
    } else {
        assert_eq!(after["state"], "done", "skipping the last step ends it");
    }
    ahead(&*source, 120).await;
    let rested = refreshed(&*source, &entity).await;
    assert_eq!(rested["state"], "done", "{rested}");
    assert!(!rested["finished"].is_null());
    let refused = source.write(write(&entity, "skip_step")).await;
    assert!(
        matches!(&refused, Err(SourceError::Protocol { message, .. }) if message.contains("done")),
        "a done one has no step to skip: {refused:?}"
    );
}

/// **Abort…** (#2795): a running transfer ends where it stands, `aborted`,
/// with a finished instant, and stays there as the clock moves; its toolbar
/// then offers *Restart…* (#2813) and *Delete…*.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_aborted_transfer_ends_where_it_stands() {
    let source = movable_yard(NOON);
    let running = first_in(&*source, "running").await;
    let entity = running.entity.clone().unwrap();
    let step = refreshed(&*source, &entity).await["step"].clone();
    source
        .write(write(&entity, "abort_transfer"))
        .await
        .expect("it lands");
    ahead(&*source, 120).await;
    let after = refreshed(&*source, &entity).await;
    assert_eq!(after["state"], "aborted", "{after}");
    assert_eq!(after["step"], step, "where it stood");
    assert!(!after["finished"].is_null(), "it has ended");
    let (_, actions) = toolbar(&*source, &running.key).await;
    assert_eq!(
        drawn(&actions),
        [
            d("Restart…", "restart_transfer", None, true, false),
            d("Delete…", "delete_transfer", None, true, true),
        ]
    );
}

/// **Restart…** (#2813, spec: "an aborted process can be restarted, not
/// recovered"): an aborted transfer's *Restart…* asks in the fixture's
/// sentence, then walks it again from its first step, a step every 10 s,
/// and it comes to rest `done`. Its trace says the reader restarted it,
/// then heads every step again in order, then *Done*. A failed one is
/// not restarted (it has *Retry…*); one it aborted is.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_restarted_transfer_walks_from_its_first_step_and_comes_to_rest() {
    let source = movable_yard(NOON);
    // A failed one stopped at its third step or later, so a walk from the
    // first is told apart from one where it stood.
    let failed = first_in(&*source, "failed").await;
    let entity = failed.entity.clone().unwrap();
    assert!(refreshed(&*source, &entity).await["step"].as_u64() >= Some(3));
    let refused = source.write(write(&entity, "restart_transfer")).await;
    assert!(
        matches!(&refused, Err(SourceError::Protocol { message, .. })
            if message.contains("takes a done or aborted transfer")),
        "a failed one is not restarted: {refused:?}"
    );
    source
        .write(write(&entity, "abort_transfer"))
        .await
        .expect("it lands");
    ahead(&*source, 30).await;
    let (_, actions) = toolbar(&*source, &failed.key).await;
    let asks = actions
        .iter()
        .find(|a| a.label == "Restart…")
        .and_then(|a| a.confirm.clone())
        .expect("Restart… asks");
    let payload = refreshed(&*source, &entity).await;
    let first = match payload["flow"].as_str() {
        Some("Discharge") => "Berth",
        Some("Load") => "Pick",
        Some("Restow") => "Unlash",
        other => panic!("a flow: {other:?}"),
    };
    assert_eq!(
        asks,
        format!(
            "Restart {}? It runs again from its first step, {first}, and each step it already ran runs once more. Nothing it did before is undone.",
            failed.key
        )
    );

    source
        .write(write(&entity, "restart_transfer"))
        .await
        .expect("it lands");
    let after = refreshed(&*source, &entity).await;
    assert_eq!(after["state"], "running", "{after}");
    assert_eq!(after["step"], 1, "from its first step: {after}");
    assert!(after["finished"].is_null(), "it has not ended: {after}");

    ahead(&*source, 120).await;
    let rested = refreshed(&*source, &entity).await;
    assert_eq!(rested["state"], "done", "{rested}");
    assert!(!rested["finished"].is_null());
    let steps = rested["steps"].as_u64().unwrap();

    let trace = trace_texts(&*source, &failed.key).await;
    let after: Vec<&str> = trace
        .iter()
        .map(String::as_str)
        .skip_while(|what| *what != "Restarted by the reader")
        .skip(1)
        .collect();
    let walked: Vec<String> = (1..=steps)
        .map(|n| format!("Step {n} of {steps}"))
        .chain(["Done".to_owned()])
        .collect();
    assert_eq!(after, walked, "{trace:?}");
}

/// The texts of transfer `key`'s trace, as its *Trace* tab draws them.
async fn trace_texts(source: &dyn Source, key: &str) -> Vec<String> {
    let mut address = PageAddress::new(PAGE, format!("transfer/{key}"));
    address.state.insert("tab".into(), vec!["trace".into()]);
    let view = source
        .page_view(&address)
        .await
        .expect("the read crosses")
        .expect("the fixture has the page");
    view.every_block()
        .into_iter()
        .find_map(|block| match block {
            Block::Timeline { entries, .. } => {
                Some(entries.iter().map(|e| e.text.clone()).collect())
            }
            _ => None,
        })
        .expect("a timeline")
}

/// **Delete…** (#2795, spec: "the refresh after it answers *gone*"): a
/// landed delete takes the transfer out of the yard. Its refresh answers
/// gone, and so does one handed the payload the mirror holds, which for a
/// transfer the yard let go of answers it `removed` (#2778): a delete the
/// reader asked for is not the yard's housekeeping. The yard's table leaves
/// it out, its address says the yard holds none, and a second delete is
/// refused.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_deleted_transfer_is_gone_from_the_yard_and_its_refresh() {
    let source = movable_yard(NOON);
    let done = first_in(&*source, "done").await;
    let entity = done.entity.clone().unwrap();
    let payload = refreshed(&*source, &entity).await;
    source
        .write(write(&entity, "delete_transfer"))
        .await
        .expect("it lands");

    assert!(
        matches!(source.refresh(&entity).await, Ok(RefreshAnswer::Gone)),
        "its refresh answers gone"
    );
    assert!(
        matches!(
            source.refresh_with_payload(&entity, &payload).await,
            Ok(RefreshAnswer::Gone)
        ),
        "handed the mirror's payload too"
    );
    assert!(
        yard_rows(&*source).await.iter().all(|r| r.key != done.key),
        "the yard's table leaves it out"
    );
    let (title, actions) = toolbar(&*source, &done.key).await;
    assert_eq!(title, "No such transfer");
    assert!(actions.is_empty());
    let refused = source.write(write(&entity, "delete_transfer")).await;
    assert!(
        matches!(&refused, Err(SourceError::Protocol { message, .. }) if message.contains("holds no transfer")),
        "{refused:?}"
    );
}

/// **A run from a cursor hands a deleted transfer as deleted** (#2795): a
/// sync that follows the yard tombstones it as a refresh would.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_run_from_a_cursor_hands_a_deleted_transfer_as_deleted() {
    let source = movable_yard(NOON);
    let (_, cursor) = synced(&*source, None).await;
    let running = first_in(&*source, "running").await;
    let entity = running.entity.clone().unwrap();
    source
        .write(write(&entity, "delete_transfer"))
        .await
        .expect("it lands");
    ahead(&*source, 5).await;
    let (handed, _) = synced(&*source, Some(cursor)).await;
    let it = handed
        .iter()
        .find(|item| item.entity.to_string() == entity)
        .expect("the run hands the deleted transfer");
    assert!(it.deleted, "{it:?}");
}

async fn synced(
    source: &dyn Source,
    cursor: Option<String>,
) -> (Vec<knobas_source::SyncItem>, String) {
    let mut sink = knobas_source::contract::VecSink(Vec::new());
    let cursor = source
        .sync(cursor, &mut sink)
        .await
        .expect("the yard syncs");
    (sink.0, cursor)
}
