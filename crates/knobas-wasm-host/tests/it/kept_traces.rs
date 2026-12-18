//! A transfer's kept trace handed beside it at its address (#2937,
//! `payload-items`, 1.16.0): the fixture's yard with `"traces": true` keeps
//! each ended transfer's trace as an item of its own under it, and its
//! address is drawn from the transfer's record and that trace, on a read
//! and on a draw, with no read of the yard.

use chrono::{DateTime, Utc};
use knobas_source::contract::VecSink;
use knobas_source::instance::SourceInstance;
use knobas_source::page::{PageAddress, PageRecord};
use knobas_source::{Source, SyncItem};
use serde_json::json;

/// A pinned instant on the yard's clock.
const NOON: &str = "2026-12-01T12:00:00Z";

fn yard_at(path: &std::path::Path, config: serde_json::Value) -> Box<dyn Source> {
    let mut config = config;
    config["lanes"] = json!(true);
    config["traces"] = json!(true);
    config["now"] = json!(NOON.parse::<DateTime<Utc>>().unwrap().to_rfc3339());
    knobas_wasm_host::load_fixture_at(path)
        .build(SourceInstance {
            id: "yard".to_owned(),
            kind: "wasm-fixture".to_owned(),
            display_name: "Harbour yard".to_owned(),
            base_url: "https://yard.example".to_owned(),
            auth: None,
            secret: None,
            account: None,
            config,
        })
        .expect("the fixture builds")
}

fn yard(config: serde_json::Value) -> Box<dyn Source> {
    yard_at(&knobas_wasm_host::fixture_component(), config)
}

async fn synced(source: &dyn Source) -> Vec<SyncItem> {
    let mut sink = VecSink(Vec::new());
    source.sync(None, &mut sink).await.expect("the yard syncs");
    sink.0
}

fn record(item: &SyncItem) -> PageRecord {
    PageRecord {
        id: item.entity.to_string(),
        kind: item.kind.clone(),
        payload: item.payload.clone(),
    }
}

/// The transfer's address on its *Trace* tab.
fn trace_tab(key: &str) -> PageAddress {
    let mut address = PageAddress::new("wasm-fixture:survey-desk", format!("transfer/{key}"));
    address.state.insert("tab".into(), vec!["trace".into()]);
    address
}

/// The texts of the view's *Timeline*, oldest first; `None` for no timeline.
fn timeline(view: &knobas_source::view::SourceView) -> Option<Vec<String>> {
    let view = serde_json::to_value(view).unwrap();
    let blocks = view["sections"][0]["blocks"].as_array()?.clone();
    let timeline = blocks.iter().find(|block| block["type"] == "timeline")?;
    Some(
        timeline["entries"]
            .as_array()?
            .iter()
            .map(|entry| entry["text"].as_str().unwrap().to_owned())
            .collect(),
    )
}

/// An ended transfer of a synced yard and its kept trace, that trace's last
/// entry reworded, so a view that draws it can only have read it from the
/// record handed over: the yard's clock never says "Kept by the mirror".
async fn ended_with_its_trace() -> (SyncItem, PageRecord) {
    let items = synced(yard(json!({})).as_ref()).await;
    let ended = items
        .iter()
        .find(|item| item.kind == "transfer" && !item.payload["finished"].is_null())
        .expect("a transfer has ended by noon")
        .clone();
    let key = &ended.entity.key;
    let running = items
        .iter()
        .find(|item| item.kind == "transfer" && item.payload["finished"].is_null())
        .expect("a transfer runs at noon");
    assert!(
        !items
            .iter()
            .any(|item| item.entity.key == format!("trace:{}", running.entity.key)),
        "a running transfer keeps no trace"
    );
    let trace = items
        .iter()
        .find(|item| item.kind == "trace" && item.entity.key == format!("trace:{key}"))
        .unwrap_or_else(|| panic!("{key} ended and keeps its trace"));
    let mut kept = record(trace);
    let entries = kept.payload["entries"].as_array_mut().unwrap();
    entries.last_mut().unwrap()["text"] = json!("Kept by the mirror");
    (ended, kept)
}

/// The transfer kind hands its kept trace with it (`opens_at.with`), and
/// the trace names the transfer as its parent by name and key.
#[tokio::test]
async fn the_transfer_hands_its_kept_trace_with_it() {
    let descriptor = yard(json!({})).descriptor();
    knobas_source::page::check_opens_at(&descriptor).expect("well formed");
    let transfer = descriptor
        .payload_paths
        .iter()
        .find(|paths| paths.kind == "transfer")
        .unwrap();
    assert_eq!(transfer.opens_at.as_ref().unwrap().with, ["trace"]);
}

/// Handed its kept trace, an ended transfer's address is drawn from the
/// record and that trace: its *Timeline* is the kept one, last entry and
/// all, and a yard that cannot be reached draws it as well, where its plain
/// read fails. Handed no trace, it is drawn as it is handed its payload
/// alone.
#[tokio::test]
async fn an_ended_transfer_s_address_is_read_from_its_kept_trace_with_no_read_of_the_yard() {
    let (ended, kept) = ended_with_its_trace().await;
    let address = trace_tab(&ended.entity.key);

    let down = yard(json!({ "fault": "unreachable" }));
    assert!(down.page_view(&address).await.is_err(), "the yard is down");
    let view = down
        .page_view_with_items(&address, &ended.payload, std::slice::from_ref(&kept))
        .await
        .expect("drawn from the mirror, with no read of the yard")
        .expect("a view");
    let drawn = timeline(&view).expect("its Timeline");
    assert_eq!(drawn.last().map(String::as_str), Some("Kept by the mirror"));
    let kept_texts: Vec<&str> = kept.payload["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["text"].as_str().unwrap())
        .collect();
    assert_eq!(drawn, kept_texts);

    let up = yard(json!({}));
    assert_eq!(
        up.page_view_with_items(&address, &ended.payload, &[])
            .await
            .unwrap(),
        up.page_view_with_payload(&address, &ended.payload)
            .await
            .unwrap(),
        "no child: as before"
    );
}

/// A draw of the address handed the transfer's record and its kept trace
/// draws that trace as its *Timeline*; handed the record alone it draws
/// none, as before.
#[tokio::test]
async fn a_draw_of_an_ended_transfer_s_address_draws_its_kept_trace() {
    let (ended, kept) = ended_with_its_trace().await;
    let address = trace_tab(&ended.entity.key);
    let source = yard(json!({}));
    let view = source
        .page_draw(&address, &[kept, record(&ended)])
        .expect("drawn from the mirror");
    let drawn = timeline(&view).expect("its kept Timeline");
    assert_eq!(drawn.last().map(String::as_str), Some("Kept by the mirror"));
    let alone = source
        .page_draw(&address, &[record(&ended)])
        .expect("drawn from its record");
    assert_eq!(timeline(&alone), None, "no trace to draw");
}

/// The 1.15.0 build hands nothing with a transfer: its descriptor's
/// `with` is empty, and its address handed a trace is drawn as it is
/// handed the payload alone.
#[tokio::test]
async fn a_1_15_build_draws_its_address_as_before() {
    let (ended, kept) = ended_with_its_trace().await;
    let older = yard_at(&knobas_wasm_host::fixture_component_v1_15(), json!({}));
    let transfer = older
        .descriptor()
        .payload_paths
        .into_iter()
        .find(|paths| paths.kind == "transfer")
        .unwrap();
    assert!(transfer.opens_at.unwrap().with.is_empty());
    let address = trace_tab(&ended.entity.key);
    assert_eq!(
        older
            .page_view_with_items(&address, &ended.payload, &[kept])
            .await
            .unwrap(),
        older
            .page_view_with_payload(&address, &ended.payload)
            .await
            .unwrap(),
    );
}

/// Whether the descriptor `source` answers says its kept trace is searchable.
fn trace_searchable(source: &dyn Source) -> bool {
    source
        .descriptor()
        .entity_kinds
        .iter()
        .find(|kind| kind.id == "trace")
        .expect("the fixture declares its kept trace")
        .searchable
}

/// **The fixture declares its kept trace not searchable** (#3050, 1.20.0),
/// and the host keeps the flag; the transfer it is kept under stays
/// searchable. A component built against 1.19.0 has every kind read as
/// searchable, whatever its JSON says: its kept trace is the same item,
/// declared the same way, but the world it was built against had no such
/// key.
#[test]
fn the_kept_trace_is_not_searchable_and_an_older_component_s_every_kind_is() {
    let current = yard(json!({}));
    assert!(!trace_searchable(&*current));
    assert!(
        current
            .descriptor()
            .entity_kinds
            .iter()
            .filter(|kind| kind.id != "trace")
            .all(|kind| kind.searchable)
    );
    let older = yard_at(&knobas_wasm_host::fixture_component_v1_19(), json!({}));
    assert!(trace_searchable(&*older));
}

/// **The fixture declares that a transfer's slip leaves with it** (#2855,
/// 1.21.0), and the host keeps the flag, on that kind alone; the slip is
/// under its transfer by key. The kind is the 1.21.0 build's own, so what an
/// older component's descriptor loses is `declared_paths`' own test.
#[tokio::test]
async fn a_transfer_s_slip_is_declared_to_leave_with_it() {
    let source = yard(json!({ "slips": true }));
    let descriptor = source.descriptor();
    knobas_source::expiry::check_leaves_with_parent(&descriptor).expect("well formed");
    let leaving: Vec<&knobas_source::KindPaths> = descriptor
        .payload_paths
        .iter()
        .filter(|paths| paths.leaves_with_parent)
        .collect();
    assert_eq!(
        leaving.iter().map(|p| p.kind.as_str()).collect::<Vec<_>>(),
        ["slip"]
    );
    let items = synced(&*source).await;
    let slips: Vec<&SyncItem> = items.iter().filter(|item| item.kind == "slip").collect();
    assert!(!slips.is_empty());
    for slip in slips {
        let transfer = slip.payload["transfer"]["key"]
            .as_str()
            .expect("a slip names its transfer");
        assert_eq!(slip.entity.key, format!("slip:{transfer}"));
        assert!(items.iter().any(|item| item.entity.key == transfer));
    }
}
