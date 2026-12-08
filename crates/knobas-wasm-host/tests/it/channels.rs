//! **The yard's channels** (#2796, spec #2784): a channel is an item of the
//! fixture's channel kind under its lane, synced and refreshed as one, and
//! listed on the page's *Channels* tab at every scope, with a column for the
//! lane where the scope is wider than one. Its writes target its item:
//! *Start* a stopped one, *Stop…* (asks) or *Reset* a running one. The
//! 1.11.0 build alone has them.

use knobas_source::instance::SourceInstance;
use knobas_source::page::PageAddress;
use knobas_source::table::TableRow;
use knobas_source::view::{Block, SourceView, ViewValue};
use knobas_source::{RefreshAnswer, Source, SourceError, SyncItem, WriteOp};
use serde_json::json;

const PAGE: &str = "wasm-fixture:survey-desk";
/// Noon is a turn of the scheduled channel's stop (a multiple of 1 200 s).
const NOON: &str = "2026-12-01T12:00:00Z";

fn yard_of(adapter: &knobas_wasm_host::WasmAdapter) -> Box<dyn Source> {
    adapter
        .build(SourceInstance {
            id: "yard".to_owned(),
            kind: "wasm-fixture".to_owned(),
            display_name: "Harbour yard".to_owned(),
            base_url: "https://yard.example".to_owned(),
            auth: None,
            secret: None,
            account: None,
            config: json!({ "lanes": true, "now": NOON, "kept_script": true }),
        })
        .expect("the fixture builds")
}

fn yard() -> Box<dyn Source> {
    yard_of(&knobas_wasm_host::load_fixture())
}

async fn ahead(source: &dyn Source, secs: i64) {
    let kept = source
        .reachable_transitions(&format!("kept:set yard-ahead {secs}"))
        .await
        .expect("the script runs");
    assert_eq!(kept, ["ok"]);
}

/// The yard's *Channels* tab, in `scope` (a lane's key) or the whole yard.
fn channels_tab(scope: Option<&str>) -> PageAddress {
    let mut address = PageAddress::new(PAGE, "");
    address.state.insert("tab".into(), vec!["channels".into()]);
    if let Some(lane) = scope {
        address.state.insert("scope".into(), vec![lane.into()]);
    }
    address
}

async fn read(source: &dyn Source, address: &PageAddress) -> SourceView {
    source
        .page_view(address)
        .await
        .expect("the read crosses")
        .expect("the fixture has the page")
}

/// The headers and rows of the view's last table.
fn table(view: &SourceView) -> (Vec<String>, Vec<TableRow>) {
    let Some(Block::Table { columns, rows, .. }) = view.sections[0].blocks.last() else {
        panic!("a table last: {view:?}");
    };
    (
        columns.iter().map(|c| c.label.clone()).collect(),
        rows.clone(),
    )
}

/// The names of the head's tabs.
fn tabs(view: &SourceView) -> Vec<String> {
    let Block::PageHead { tabs, .. } = &view.sections[0].blocks[0] else {
        panic!("a head: {view:?}");
    };
    tabs.iter().map(|t| t.name.clone()).collect()
}

fn word(row: &TableRow) -> String {
    match &row.cells[0] {
        Some(ViewValue::State { word, .. }) => word.clone(),
        other => panic!("a state: {other:?}"),
    }
}

/// One row's actions as a reader meets them: words, write, asks, danger.
fn acts(row: &TableRow) -> Vec<(String, String, bool, bool)> {
    row.actions
        .iter()
        .map(|a| {
            (
                a.label.clone(),
                a.values.get("id").cloned().unwrap_or_default(),
                a.confirm.is_some(),
                a.danger,
            )
        })
        .collect()
}

async fn row_of(source: &dyn Source, reference: &str) -> TableRow {
    let (_, rows) = table(&read(source, &channels_tab(None)).await);
    rows.into_iter()
        .find(|r| r.key == reference)
        .unwrap_or_else(|| panic!("a row {reference}"))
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
    assert_eq!(item.kind, "channel");
    item.payload
}

/// **The Channels tab at every scope** (#2796): the yard's lists every
/// channel with a column for its lane; a lane's lists its own, without
/// one. Each row names its channel's item. The 1.10.0 build has no such
/// tab.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_channels_tab_lists_a_scope_s_channels_with_the_lane_column_only_where_wider() {
    let source = yard();
    let whole = read(&*source, &channels_tab(None)).await;
    assert_eq!(tabs(&whole), ["Transfers", "Lanes", "Channels"]);
    let (headers, rows) = table(&whole);
    assert_eq!(
        headers,
        [
            "",
            "Channel",
            "Lane",
            "Type",
            "Direction",
            "Steps",
            "Last error",
            "Failed at"
        ]
    );
    assert_eq!(rows.len(), 7, "every channel of the yard");
    for row in &rows {
        assert_eq!(
            row.entity.as_deref(),
            Some(&*format!("yard:channel-{}", row.key)),
            "it names its item"
        );
    }

    let lane = read(&*source, &channels_tab(Some("reefer"))).await;
    let (headers, rows) = table(&lane);
    assert!(!headers.iter().any(|h| h == "Lane"), "{headers:?}");
    assert_eq!(
        rows.iter().map(|r| r.key.as_str()).collect::<Vec<_>>(),
        ["REEFER_GATE_IN", "REEFER_CRANE_OUT", "REEFER_PLUG_OUT"]
    );
    match &rows[1].cells[1] {
        Some(ViewValue::Key { key, second }) => {
            assert_eq!(
                (key.as_str(), second.as_deref()),
                ("REEFER_CRANE_OUT", Some("Reefer cranes")),
                "its reference with its name"
            );
        }
        other => panic!("a key: {other:?}"),
    }

    let older = yard_of(&knobas_wasm_host::load_fixture_at(
        &knobas_wasm_host::fixture_component_v1_10(),
    ));
    let view = read(&*older, &PageAddress::new(PAGE, "")).await;
    assert_eq!(
        tabs(&view),
        ["Transfers", "Lanes"],
        "1.10.0 has no channels"
    );
    assert!(
        !older
            .descriptor()
            .entity_kinds
            .iter()
            .any(|k| k.id == "channel")
    );
}

/// **Each row offers only the writes its state allows** (#2796): at noon
/// the scheduled channel is stopped and offers *Start*, which asks nothing;
/// a running one offers *Stop…*, which asks in the fixture's sentence and
/// is a danger, and *Reset*, which asks nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn each_channel_row_offers_only_the_writes_its_state_allows() {
    let source = yard();
    let (_, rows) = table(&read(&*source, &channels_tab(None)).await);
    for row in &rows {
        let wanted = match word(row).as_str() {
            "stopped" => vec![("Start".to_owned(), "start_channel".to_owned(), false, false)],
            "running" => vec![
                ("Stop…".to_owned(), "stop_channel".to_owned(), true, true),
                ("Reset".to_owned(), "reset_channel".to_owned(), false, false),
            ],
            other => panic!("a channel {other}"),
        };
        assert_eq!(acts(row), wanted, "{}", row.key);
    }
    let stopped: Vec<&str> = rows
        .iter()
        .filter(|r| word(r) == "stopped")
        .map(|r| r.key.as_str())
        .collect();
    assert_eq!(stopped, ["REEFER_PLUG_OUT"], "one stops on a schedule");
    let lash = rows.iter().find(|r| r.key == "FEEDER_LASH_OUT").unwrap();
    assert_eq!(
        lash.actions[0].confirm.as_deref(),
        Some(
            "Stop FEEDER_LASH_OUT? Nothing goes through it until it is started again: a transfer that reaches Unlash or Lash waits for it."
        )
    );
    assert!(
        matches!(lash.cells[6], Some(ViewValue::Text { .. })),
        "it failed a call: its last error shows"
    );
}

/// **A channel write lands as its new state** (#2796): *Stop…* stops a
/// running channel, so its refresh answers it stopped and its row offers
/// *Start*; *Start* runs it again; *Reset* clears its last error. One
/// taken in the other state is refused by name.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_channel_write_lands_as_the_channel_s_new_state() {
    let source = yard();
    let crane = "yard:channel-REEFER_CRANE_OUT";
    let refused = source.write(write(crane, "start_channel")).await;
    assert!(
        matches!(&refused, Err(SourceError::Protocol { message, .. }) if message.contains("running")),
        "{refused:?}"
    );
    source
        .write(write(crane, "stop_channel"))
        .await
        .expect("it lands");
    assert_eq!(refreshed(&*source, crane).await["state"], "stopped");
    let row = row_of(&*source, "REEFER_CRANE_OUT").await;
    assert_eq!(word(&row), "stopped");
    assert_eq!(acts(&row)[0].0, "Start");
    ahead(&*source, 60).await;
    assert_eq!(
        refreshed(&*source, crane).await["state"],
        "stopped",
        "it stays stopped until it is started"
    );
    source
        .write(write(crane, "start_channel"))
        .await
        .expect("it lands");
    assert_eq!(refreshed(&*source, crane).await["state"], "running");

    let lash = "yard:channel-FEEDER_LASH_OUT";
    let before = refreshed(&*source, lash).await;
    assert!(before["last_error"].is_string(), "{before}");
    source
        .write(write(lash, "reset_channel"))
        .await
        .expect("it lands");
    let after = refreshed(&*source, lash).await;
    assert!(after["last_error"].is_null(), "{after}");
    assert_eq!(after["state"], "running");
}

/// **The scheduled channel** (#2796): stopped for ten minutes from each
/// twenty-minute turn, so running ten minutes past noon and stopped again
/// at twenty. A *Start* runs it until the schedule's next turn.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_scheduled_channel_stops_and_runs_by_the_clock_and_a_start_holds_to_its_next_turn() {
    let source = yard();
    let plugs = "yard:channel-REEFER_PLUG_OUT";
    assert_eq!(refreshed(&*source, plugs).await["state"], "stopped");
    ahead(&*source, 600).await;
    assert_eq!(refreshed(&*source, plugs).await["state"], "running");
    ahead(&*source, 1_200).await;
    assert_eq!(refreshed(&*source, plugs).await["state"], "stopped");
    source
        .write(write(plugs, "start_channel"))
        .await
        .expect("it lands");
    ahead(&*source, 1_500).await;
    assert_eq!(
        refreshed(&*source, plugs).await["state"],
        "running",
        "started, it runs past the end of its stop"
    );
    ahead(&*source, 2_400).await;
    assert_eq!(
        refreshed(&*source, plugs).await["state"],
        "stopped",
        "the next turn stops it"
    );
}

async fn synced(source: &dyn Source, cursor: Option<String>) -> (Vec<SyncItem>, String) {
    let mut sink = knobas_source::contract::VecSink(Vec::new());
    let cursor = source
        .sync(cursor, &mut sink)
        .await
        .expect("the yard syncs");
    (sink.0, cursor)
}

fn channels_in(items: &[SyncItem]) -> Vec<(String, String)> {
    items
        .iter()
        .filter(|i| i.kind == "channel")
        .map(|i| {
            (
                i.entity.key.clone(),
                i.payload["state"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

/// **Channels sync as items** (#2796): a full sync hands every channel
/// under its lane; a run from the cursor hands the one that changed.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_full_sync_hands_every_channel_and_a_run_the_one_that_changed() {
    let source = yard();
    let (first, cursor) = synced(&*source, None).await;
    let all = channels_in(&first);
    assert_eq!(all.len(), 7, "{all:?}");
    let plugs = first
        .iter()
        .find(|i| i.entity.key == "channel-REEFER_PLUG_OUT")
        .unwrap();
    assert_eq!(plugs.payload["lane"]["key"], "lane-reefer");
    assert_eq!(plugs.payload["reference"], "REEFER_PLUG_OUT");
    assert_eq!(plugs.payload["direction"], "outbound");
    assert_eq!(plugs.payload["steps"], json!(["Stack"]));
    source
        .write(write("yard:channel-RAIL_CRANE_OUT", "stop_channel"))
        .await
        .expect("it lands");
    ahead(&*source, 5).await;
    let (second, _) = synced(&*source, Some(cursor)).await;
    assert_eq!(
        channels_in(&second),
        [("channel-RAIL_CRANE_OUT".to_owned(), "stopped".to_owned())]
    );
}

/// The yard's *Transfers* tab, in `scope` (a lane's key) or the whole yard.
fn transfers_tab(scope: Option<&str>) -> PageAddress {
    let mut address = PageAddress::new(PAGE, "");
    if let Some(lane) = scope {
        address.state.insert("scope".into(), vec![lane.into()]);
    }
    address
}

/// The view's notes, each its words and its actions.
fn notes(view: &SourceView) -> Vec<(String, Vec<knobas_source::view::ViewAction>)> {
    view.sections[0]
        .blocks
        .iter()
        .filter_map(|b| match b {
            Block::Note { text, actions, .. } => Some((text.clone(), actions.clone())),
            _ => None,
        })
        .collect()
}

/// A row's words in the column headed `label`.
fn cell(view: &SourceView, row: &TableRow, label: &str) -> String {
    let (headers, _) = table(view);
    let at = headers.iter().position(|h| h == label).expect("the column");
    match &row.cells[at] {
        Some(ViewValue::State { word, .. }) => word.clone(),
        Some(ViewValue::Text { text }) => text.clone(),
        other => panic!("words in {label}: {other:?}"),
    }
}

/// The entity ids of the rows of the yard's table that wait at `step` in
/// `lane`, as the reader sees them.
async fn waiting_at(source: &dyn Source, lane: &str, step: &str) -> Vec<String> {
    let view = read(source, &transfers_tab(None)).await;
    let (_, rows) = table(&view);
    rows.iter()
        .filter(|r| r.key.starts_with(&format!("{lane}-")))
        .filter(|r| word(r) == "waiting" && cell(&view, r, "At") == step)
        .map(|r| format!("yard:{}", r.key))
        .collect()
}

/// The problem block of transfer `entity`'s address: its detail and its
/// actions' words.
async fn problem_of(source: &dyn Source, entity: &str) -> (String, Vec<String>) {
    let key = entity.strip_prefix("yard:").unwrap();
    let view = read(source, &PageAddress::new(PAGE, format!("transfer/{key}"))).await;
    view.sections[0]
        .blocks
        .iter()
        .find_map(|b| match b {
            Block::Problem {
                detail, actions, ..
            } => Some((
                detail.clone().unwrap_or_default(),
                actions.iter().map(|a| a.label.clone()).collect(),
            )),
            _ => None,
        })
        .unwrap_or_else(|| panic!("a problem block on {key}: {view:?}"))
}

/// The state of transfer `entity` as a refresh reads it.
async fn transfer_state(source: &dyn Source, entity: &str) -> String {
    refreshed_transfer(source, entity).await["state"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// **A stopped channel's banner** (#2802): at noon `REEFER_PLUG_OUT` is
/// stopped, and the reefer lane's transfers that reached *Stack*, the step
/// that uses it, wait there. Over the yard's table and the reefer lane's
/// stands one note, offering *Start REEFER_PLUG_OUT* on the channel's item
/// and *Recover all N…*, which names those transfers; each one's problem
/// block names the channel and offers the same two writes. A lane where no
/// transfer waits on a stopped channel draws none, and the 1.10.0 build
/// draws none anywhere.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stopped_channel_s_banner_stands_over_every_scope_that_holds_a_transfer_waiting_on_it() {
    let source = yard();
    let at_stack = waiting_at(&*source, "reefer", "Stack").await;
    let mut seen = None;
    for scope in [None, Some("reefer")] {
        let view = read(&*source, &transfers_tab(scope)).await;
        view.check_named_items().expect("clause 39");
        let notes = notes(&view);
        assert_eq!(notes.len(), 1, "one stopped channel, one note: {notes:?}");
        let (text, actions) = &notes[0];
        assert!(text.contains("REEFER_PLUG_OUT"), "{text}");
        let start = &actions[0];
        assert_eq!(start.label, "Start REEFER_PLUG_OUT");
        assert_eq!(start.values["id"], "start_channel");
        assert_eq!(
            start.entity.as_deref(),
            Some("yard:channel-REEFER_PLUG_OUT")
        );
        let recover = &actions[1];
        assert_eq!(recover.values["id"], "recover_transfer");
        assert!(!recover.items.is_empty(), "transfers wait on it at noon");
        assert_eq!(
            recover.label,
            format!("Recover all {}…", recover.items.len())
        );
        for item in &recover.items {
            assert!(
                at_stack.contains(item),
                "{item} waits at Stack: {at_stack:?}"
            );
        }
        assert_eq!(actions.len(), 2);
        assert!(seen.is_none_or(|items: Vec<String>| items == recover.items));
        seen = Some(recover.items.clone());
    }
    let items = seen.unwrap();
    for scope in ["feeder", "rail"] {
        let view = read(&*source, &transfers_tab(Some(scope))).await;
        assert_eq!(
            notes(&view),
            [],
            "no transfer of the {scope} lane waits on a stopped channel"
        );
    }
    for item in &items {
        let (detail, actions) = problem_of(&*source, item).await;
        assert!(detail.contains("REEFER_PLUG_OUT"), "{item}: {detail}");
        let mut wanted = vec!["Start REEFER_PLUG_OUT".to_owned()];
        if at_stack.len() > 1 {
            wanted.push(format!("Recover all {}…", at_stack.len()));
        }
        assert_eq!(actions, wanted, "{item}");
    }

    let older = yard_of(&knobas_wasm_host::load_fixture_at(
        &knobas_wasm_host::fixture_component_v1_10(),
    ));
    for scope in [None, Some("reefer")] {
        let view = read(&*older, &transfers_tab(scope)).await;
        assert_eq!(notes(&view), [], "the 1.10.0 build has no channels");
    }
}

/// ***Start REF* takes the banner down** (#2802): once the channel runs,
/// no note stands over the table. What it held up still waits, and each
/// one's problem block offers *Recover all N…* without *Start*.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn start_takes_the_banner_down_and_what_waited_still_waits() {
    let source = yard();
    let at_stack = waiting_at(&*source, "reefer", "Stack").await;
    assert!(at_stack.len() > 1, "{at_stack:?}");
    source
        .write(write("yard:channel-REEFER_PLUG_OUT", "start_channel"))
        .await
        .expect("it lands");
    for scope in [None, Some("reefer")] {
        let view = read(&*source, &transfers_tab(scope)).await;
        assert_eq!(notes(&view), [], "the channel runs");
    }
    assert_eq!(waiting_at(&*source, "reefer", "Stack").await, at_stack);
    let (detail, actions) = problem_of(&*source, &at_stack[0]).await;
    assert!(detail.contains("REEFER_PLUG_OUT"), "{detail}");
    assert_eq!(actions, [format!("Recover all {}…", at_stack.len())]);
}

/// ***Recover all N…* walks each on** (#2802): a *Recover* written to each
/// transfer the banner names runs its step again and walks the rest, so ten
/// seconds on each has come to rest `done`, and the banner names none.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn recover_all_walks_each_transfer_it_names_on() {
    let source = yard();
    let view = read(&*source, &transfers_tab(None)).await;
    let items = notes(&view)[0].1[1].items.clone();
    for item in &items {
        source
            .write(write(item, "recover_transfer"))
            .await
            .expect("it lands");
    }
    let refused = source.write(write(&items[0], "recover_transfer")).await;
    assert!(
        matches!(&refused, Err(SourceError::Protocol { message, .. }) if message.contains("waiting")),
        "a recovered transfer waits no more: {refused:?}"
    );
    ahead(&*source, 10).await;
    for item in &items {
        assert_eq!(transfer_state(&*source, item).await, "done", "{item}");
    }
    let view = read(&*source, &transfers_tab(Some("reefer"))).await;
    assert_eq!(notes(&view), [], "none waits on the channel");
}

/// **A walk a write starts asks each step's channel** (#2802): a *Restart…*
/// of a reefer discharge that came to rest `done` walks from *Berth* again,
/// and at *Stack*, whose channel is still stopped, it waits on it and joins
/// the banner. Only the step a *Recover* runs again goes through
/// (`recover_all_walks_each_transfer_it_names_on`).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_restart_while_the_channel_is_stopped_waits_at_its_step() {
    let source = yard();
    let view = read(&*source, &transfers_tab(None)).await;
    let (_, rows) = table(&view);
    let done = rows
        .iter()
        .find(|r| {
            r.key.starts_with("reefer-") && word(r) == "done" && cell(&view, r, "At") == "Stack"
        })
        .map(|r| format!("yard:{}", r.key))
        .expect("a reefer discharge done at noon");
    source
        .write(write(&done, "restart_transfer"))
        .await
        .expect("it lands");
    ahead(&*source, 60).await;
    let item = refreshed_transfer(&*source, &done).await;
    assert_eq!(item["state"], "waiting", "{item}");
    assert_eq!(item["step_name"], "Stack", "{item}");
    assert_eq!(item["waits_on"], "REEFER_PLUG_OUT", "{item}");
    let view = read(&*source, &transfers_tab(Some("reefer"))).await;
    assert!(
        notes(&view)[0].1[1].items.contains(&done),
        "the banner names it"
    );
}

/// Transfer `entity`'s payload as a refresh reads it.
async fn refreshed_transfer(source: &dyn Source, entity: &str) -> serde_json::Value {
    let RefreshAnswer::Item(item) = source.refresh(entity).await.expect("refreshed") else {
        panic!("{entity} is read back");
    };
    item.payload
}
