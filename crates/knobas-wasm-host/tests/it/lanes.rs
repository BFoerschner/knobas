//! The fixture's yard (#2724, spec #2719): with `"lanes": true` it syncs
//! three lanes and the transfers under them, which start, walk their steps
//! and end by the clock the component reads, with no server. `"now"` pins
//! that clock, so a test can run it forward.
//!
//! Through the host, at the SPI: the battery over it, the keep rule of a
//! full sync, a later run that shows a running transfer as ended, a refresh
//! by id, and the wall clock the component reads when nothing pins it.

use std::collections::BTreeMap;

use chrono::{DateTime, Duration, Utc};
use knobas_source::contract::{Fault, VecSink, battery};
use knobas_source::instance::SourceInstance;
use knobas_source::{RefreshAnswer, Source, SyncItem};
use knobas_spi_types::payload::{KindPaths, resolve_state};
use knobas_wasm_host::load_fixture;
use serde_json::json;

/// A pinned instant on the yard's clock.
const NOON: &str = "2026-12-01T12:00:00Z";

fn instance(config: serde_json::Value) -> SourceInstance {
    SourceInstance {
        id: "yard".to_owned(),
        kind: "wasm-fixture".to_owned(),
        display_name: "Harbour yard".to_owned(),
        base_url: "https://yard.example".to_owned(),
        auth: None,
        secret: None,
        account: None,
        config,
    }
}

fn yard(now: Option<DateTime<Utc>>) -> Box<dyn Source> {
    let mut config = json!({ "lanes": true });
    if let Some(now) = now {
        config["now"] = json!(now.to_rfc3339());
    }
    load_fixture()
        .build(instance(config))
        .expect("the fixture builds")
}

fn noon() -> DateTime<Utc> {
    NOON.parse().unwrap()
}

async fn synced(source: &dyn Source, cursor: Option<String>) -> (Vec<SyncItem>, String) {
    let mut sink = VecSink(Vec::new());
    let cursor = source
        .sync(cursor, &mut sink)
        .await
        .expect("the yard syncs");
    (sink.0, cursor)
}

fn paths(source: &dyn Source, kind: &str) -> KindPaths {
    source
        .descriptor()
        .payload_paths
        .into_iter()
        .find(|p| p.kind == kind)
        .unwrap_or_else(|| panic!("the descriptor declares paths for {kind}"))
}

fn transfers(items: &[SyncItem]) -> Vec<&SyncItem> {
    items.iter().filter(|i| i.kind == "transfer").collect()
}

fn state(item: &SyncItem) -> &str {
    item.payload["state"].as_str().unwrap()
}

#[tokio::test]
async fn the_yard_passes_the_contract_battery() {
    let adapter = load_fixture();
    battery(|fault| {
        let fault = match fault {
            Fault::None => "none",
            Fault::Unauthorized => "unauthorized",
            Fault::Unreachable => "unreachable",
        };
        adapter
            .build(instance(
                json!({ "lanes": true, "now": NOON, "fault": fault }),
            ))
            .expect("the fixture builds")
    })
    .await;
}

/// The keep rule: every running, waiting, failed and paused transfer, and
/// of the done ones only the newest few of each lane.
#[tokio::test]
async fn a_full_sync_keeps_what_asks_for_a_person_and_the_newest_of_each_lane() {
    let source = yard(Some(noon()));
    let (items, _) = synced(source.as_ref(), None).await;
    for lane in ["lane-reefer", "lane-feeder", "lane-rail"] {
        let under: Vec<&SyncItem> = transfers(&items)
            .into_iter()
            .filter(|t| t.payload["lane"]["key"] == lane)
            .collect();
        let done = under.iter().filter(|t| state(t) == "done").count();
        assert!(
            (1..=5).contains(&done),
            "{lane} keeps at most five done transfers, the newest: {done}"
        );
        assert!(
            under.len() > done,
            "{lane} keeps more than its done ones: {}",
            under.len()
        );
    }
    // One that asks for a person is kept however long ago it started.
    let old = transfers(&items)
        .into_iter()
        .filter(|t| state(t) != "done")
        .find(|t| {
            let started: DateTime<Utc> = t.payload["started"].as_str().unwrap().parse().unwrap();
            started < noon() - Duration::minutes(15)
        });
    assert!(
        old.is_some(),
        "a transfer from a quarter of an hour ago is kept"
    );
}

/// A second run later, from the first run's cursor, hands each transfer
/// that was running as it stands now: the lanes are not handed again.
#[tokio::test]
async fn a_later_run_from_the_cursor_shows_a_running_transfer_ended() {
    let (first, cursor) = synced(yard(Some(noon())).as_ref(), None).await;
    let running: Vec<&SyncItem> = transfers(&first)
        .into_iter()
        .filter(|t| state(t) == "running")
        .collect();
    assert!(!running.is_empty(), "something is running at noon");

    let later = yard(Some(noon() + Duration::seconds(90)));
    let (second, next) = synced(later.as_ref(), Some(cursor.clone())).await;
    assert_ne!(next, cursor, "a run that handed items moves its cursor");
    assert!(
        second.iter().all(|i| i.kind == "transfer"),
        "nothing but transfers moved"
    );
    for was in &running {
        let now = second
            .iter()
            .find(|i| i.entity == was.entity)
            .unwrap_or_else(|| panic!("{} is read again", was.entity));
        assert_ne!(state(now), "running", "{} has come to rest", was.entity);
        assert!(now.updated_at > was.updated_at, "{} moved", was.entity);
    }

    // A second on nothing moves (a transfer starts, steps or rests only on
    // a multiple of five seconds): the run hands nothing and keeps the
    // cursor, though the clock it read moved.
    let idle_yard = yard(Some(noon() + Duration::seconds(91)));
    let (idle, kept) = synced(idle_yard.as_ref(), Some(next.clone())).await;
    assert!(idle.is_empty(), "{idle:?}");
    assert_eq!(kept, next);
}

/// A chain of runs from the cursor leaves the mirror agreeing with a full
/// sync at each instant: every transfer a full sync would hand is there as
/// it stands, the ones that started after the cursor's instant included.
/// The steps cover a quiet run (+30 to +31) and a gap longer than the yard
/// holds (+400 to +2600), whose running transfers come back `removed`, as
/// the yard let them go (#2778), and are never tombstoned.
#[tokio::test]
async fn runs_from_the_cursor_keep_the_mirror_as_a_full_sync_would() {
    let mut mirror: BTreeMap<String, SyncItem> = BTreeMap::new();
    let (first, mut cursor) = synced(yard(Some(noon())).as_ref(), None).await;
    for item in first {
        mirror.insert(item.entity.to_string(), item);
    }
    let mut removed = 0;
    for offset in [7, 30, 31, 95, 400, 2600] {
        let at = noon() + Duration::seconds(offset);
        let (handed, next) = synced(yard(Some(at)).as_ref(), Some(cursor)).await;
        cursor = next;
        for item in handed {
            assert!(!item.deleted, "+{offset}s: {} is tombstoned", item.entity);
            if state(&item) == "removed" {
                removed += 1;
            }
            mirror.insert(item.entity.to_string(), item);
        }
        let (full, _) = synced(yard(Some(at)).as_ref(), None).await;
        for t in transfers(&full) {
            let held = mirror
                .get(&t.entity.to_string())
                .unwrap_or_else(|| panic!("+{offset}s: the runs handed {}", t.entity));
            assert_eq!(held.payload, t.payload, "+{offset}s: {}", t.entity);
        }
    }
    assert!(
        removed > 0,
        "a gap past what the yard holds hands what it let go, removed"
    );
}

/// A transfer the yard let go, which the mirror holds (#2778): asked with
/// the mirror's payload, the yard answers it from that payload, `removed` and
/// finished, so it stays in every view; asked without one it is gone. A
/// component built against 1.9.0 exports no `refresh-with-payload`, and the
/// host asks it `refresh`, which answers gone.
#[tokio::test]
async fn a_transfer_the_yard_let_go_is_answered_from_the_mirror_s_payload() {
    let (items, _) = synced(yard(Some(noon())).as_ref(), None).await;
    let running = transfers(&items)
        .into_iter()
        .find(|t| state(t) == "running")
        .expect("something is running at noon");
    let id = running.entity.to_string();
    let an_hour_on = noon() + Duration::hours(1);

    // Still held: the payload changes nothing.
    let later = yard(Some(noon() + Duration::seconds(90)));
    let RefreshAnswer::Item(read) = later
        .refresh_with_payload(&id, &running.payload)
        .await
        .unwrap()
    else {
        panic!("{id} is still held 90 s on");
    };
    assert_ne!(state(&read), "removed");

    let gone = yard(Some(an_hour_on));
    let RefreshAnswer::Item(kept) = gone
        .refresh_with_payload(&id, &running.payload)
        .await
        .unwrap()
    else {
        panic!("{id}, let go, is answered from the payload");
    };
    assert_eq!(kept.entity, running.entity);
    assert_eq!(kept.kind, "transfer");
    assert_eq!(kept.title, running.title);
    assert!(!kept.deleted);
    assert_eq!(state(&kept), "removed");
    assert_eq!(kept.payload["container"], running.payload["container"]);
    assert_eq!(kept.payload["finished"], "2026-12-01T13:00:00Z");
    // `removed` is a declared state, in the muted tone.
    let tone = resolve_state(&kept.payload, &paths(gone.as_ref(), "transfer").state)
        .and_then(|chip| chip.tone);
    assert_eq!(tone, Some(knobas_source::Tone::Muted));

    assert!(matches!(
        gone.refresh(&id).await.unwrap(),
        RefreshAnswer::Gone
    ));

    let config = json!({ "lanes": true, "now": an_hour_on.to_rfc3339() });
    let older = knobas_wasm_host::WasmAdapter::load(&knobas_wasm_host::fixture_component_v1_9())
        .expect("the 1.9.0 build loads")
        .build(instance(config))
        .expect("the 1.9.0 build builds");
    assert!(matches!(
        older
            .refresh_with_payload(&id, &running.payload)
            .await
            .unwrap(),
        RefreshAnswer::Gone
    ));
}
