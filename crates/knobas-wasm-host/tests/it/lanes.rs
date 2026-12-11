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
/// that was running as it stands now: the lanes are not handed again. A
/// transfer that failed since brings the message the yard kept of it
/// (#2843), and nothing else comes.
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
        second
            .iter()
            .all(|i| i.kind == "transfer" || i.kind == "message"),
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
    // a multiple of five seconds, but for a *Tally*, at rest by then): the
    // run hands nothing and keeps the cursor, though the clock it read moved.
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
            // A failed transfer's kept message (#2843) has no state.
            if item.kind == "transfer" && state(&item) == "removed" {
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
    let older = knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component_v1_9())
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

/// The JSON of a view, for reading its blocks by name.
fn json_of(view: &knobas_source::view::SourceView) -> serde_json::Value {
    serde_json::to_value(view).expect("a view serializes")
}

/// The yard's page address of transfer `key`.
fn address_of(key: &str) -> knobas_source::page::PageAddress {
    knobas_source::page::PageAddress::new("wasm-fixture:survey-desk", format!("transfer/{key}"))
}

/// The first block of `view`.
fn head(view: &knobas_source::view::SourceView) -> serde_json::Value {
    json_of(view)["sections"][0]["blocks"][0].clone()
}

/// A transfer the yard let go, handed the payload the mirror holds (#2808):
/// its view is drawn from that payload, with and without the standing, and
/// says the yard no longer has it, where the view without it draws nothing.
/// One the yard still holds is drawn as the view without the payload draws
/// it. A component built against 1.10.0 exports no `payload-views`, and the
/// host asks it the view without the payload.
#[tokio::test]
async fn the_view_of_a_transfer_the_yard_let_go_is_drawn_from_the_mirror_s_payload() {
    let (items, _) = synced(yard(Some(noon())).as_ref(), None).await;
    let running = transfers(&items)
        .into_iter()
        .find(|t| state(t) == "running")
        .expect("something is running at noon");
    let id = running.entity.to_string();

    // Still held: the payload changes nothing.
    let later = yard(Some(noon() + Duration::seconds(90)));
    assert_eq!(
        later
            .view_with_payload(&id, None, &running.payload)
            .await
            .unwrap(),
        later.view(&id, None).await.unwrap(),
    );

    let gone = yard(Some(noon() + Duration::hours(1)));
    assert_eq!(gone.view(&id, None).await.unwrap(), None);
    let kept = gone
        .view_with_payload(&id, None, &running.payload)
        .await
        .unwrap()
        .expect("a transfer the yard let go is drawn from the payload");
    let kept = json_of(&kept);
    let blocks = &kept["sections"][0]["blocks"];
    assert!(
        blocks[0]["text"]
            .as_str()
            .is_some_and(|text| text.contains("no longer has")),
        "{kept}"
    );
    let fact = |label: &str| {
        blocks[1]["facts"]
            .as_array()
            .and_then(|facts| facts.iter().find(|f| f["label"] == label))
            .map(|f| f["value"].clone())
    };
    assert_eq!(
        fact("Container"),
        Some(running.payload["container"].clone())
    );
    assert_eq!(fact("State"), Some(json!("running")));
    let standing = gone
        .view_with_standing_and_payload(&id, None, &running.payload)
        .await
        .unwrap();
    assert_eq!(standing.standing, None);
    assert_eq!(standing.answer.as_ref().map(json_of), Some(kept));

    let config = json!({ "lanes": true, "now": (noon() + Duration::hours(1)).to_rfc3339() });
    let older = knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component_v1_10())
        .build(instance(config))
        .expect("the 1.10.0 build builds");
    assert_eq!(
        older
            .view_with_payload(&id, None, &running.payload)
            .await
            .unwrap(),
        None
    );
    assert_eq!(
        older
            .view_with_standing_and_payload(&id, None, &running.payload)
            .await
            .unwrap()
            .answer,
        None
    );
}

/// The address of a transfer the yard's log no longer reaches, handed the
/// payload the mirror holds once a refresh found it let go (#2808): its head
/// names it from the payload and says the yard no longer has it, and its
/// trace is the one that payload draws, oldest first, ending in how it came
/// to rest. Without the payload, and in the 1.10.0 build, it is a transfer
/// the yard does not know. One the log still reaches draws as it does
/// without the payload.
#[tokio::test]
async fn the_address_of_a_transfer_the_yard_let_go_is_drawn_from_the_mirror_s_payload() {
    let (items, _) = synced(yard(Some(noon())).as_ref(), None).await;
    let running = transfers(&items)
        .into_iter()
        .find(|t| state(t) == "running")
        .expect("something is running at noon");
    let id = running.entity.to_string();
    let key = &running.entity.key;
    let address = address_of(key);
    let RefreshAnswer::Item(removed) = yard(Some(noon() + Duration::hours(1)))
        .refresh_with_payload(&id, &running.payload)
        .await
        .unwrap()
    else {
        panic!("{id}, let go, is answered from the payload");
    };
    assert_eq!(state(&removed), "removed");

    // The log still reaches it: the payload changes nothing.
    let logged = yard(Some(noon() + Duration::hours(1)));
    assert_eq!(
        logged
            .page_view_with_payload(&address, &removed.payload)
            .await
            .unwrap(),
        logged.page_view(&address).await.unwrap(),
    );

    let past = noon() + Duration::hours(3);
    let gone = yard(Some(past));
    let plain = gone.page_view(&address).await.unwrap().expect("a view");
    assert_eq!(head(&plain)["title"], "No such transfer");
    let kept = gone
        .page_view_with_payload(&address, &removed.payload)
        .await
        .unwrap()
        .expect("a transfer the yard let go is drawn from the payload");
    let top = head(&kept);
    assert_eq!(top["title"], json!(running.title));
    assert_eq!(top["chip"], "removed");
    assert!(
        top["sub"]
            .as_str()
            .is_some_and(|sub| sub.contains("no longer has")),
        "{top}"
    );
    assert_eq!(top["actions"], json!([]));
    // Its tabs, as a live transfer's (#2794): *Overview* draws its facts,
    // and *Trace* the trace the payload draws, as a *Timeline*. No
    // *Messages* (story 2, #2869): the record knobas kept holds none, so
    // the tab would open on nothing. *Diagram* stays (#2866): the picture
    // is its flow's, which the yard still has, marked from that trace.
    let tabs: Vec<&str> = top["tabs"]
        .as_array()
        .expect("its tabs")
        .iter()
        .map(|tab| tab["name"].as_str().unwrap())
        .collect();
    assert_eq!(tabs, ["Overview", "Trace", "Diagram"]);
    let blocks = json_of(&kept)["sections"][0]["blocks"].clone();
    let types: Vec<&str> = blocks
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["type"].as_str().unwrap())
        .collect();
    assert_eq!(types, ["page_head", "steps", "facts"], "the Overview");
    // Its times (#2817): when it started, and how long it took only if it
    // finished; nothing of it counts on, so no time is "so far".
    let facts: Vec<(&str, &str)> = blocks[2]["facts"]
        .as_array()
        .expect("its facts")
        .iter()
        .map(|f| (f["label"].as_str().unwrap(), f["value"].as_str().unwrap()))
        .collect();
    let labels: Vec<&str> = facts.iter().map(|(label, _)| *label).collect();
    assert!(
        labels == ["Lane", "Flow", "Container", "Bay", "Started"]
            || labels == ["Lane", "Flow", "Container", "Bay", "Started", "Took"],
        "{facts:?}"
    );
    assert!(
        facts.iter().all(|(_, value)| !value.ends_with(" so far")),
        "{facts:?}"
    );
    let mut on_trace = address.clone();
    on_trace.state.insert("tab".into(), vec!["trace".into()]);
    let traced = gone
        .page_view_with_payload(&on_trace, &removed.payload)
        .await
        .unwrap()
        .expect("its Trace tab is drawn from the payload");
    let blocks = json_of(&traced)["sections"][0]["blocks"].clone();
    let timeline = blocks
        .as_array()
        .unwrap()
        .iter()
        .find(|block| block["type"] == "timeline")
        .unwrap_or_else(|| panic!("a timeline: {blocks}"));
    let rows = timeline["entries"].as_array().expect("the trace's entries");
    let text = |row: &serde_json::Value| row["text"].as_str().unwrap().to_owned();
    assert_eq!(
        text(&rows[0]),
        format!("Step 1 of {}", running.payload["steps"])
    );
    assert_eq!(rows[0]["heading"], true);
    let last = rows.last().unwrap();
    assert!(text(last).starts_with("Let go by the yard at"), "{last}");
    let instants: Vec<&str> = rows.iter().map(|row| row["at"].as_str().unwrap()).collect();
    assert!(instants.windows(2).all(|w| w[0] < w[1]), "{instants:?}");
    // It has no *Messages* tab, so a message it names is its words alone.
    let trace = timeline.to_string();
    assert!(
        trace.contains(r#"{"text":"statusIn","type":"text"}"#),
        "{trace}"
    );
    assert!(!trace.contains("\"message\""), "{trace}");
    let mut on_diagram = address.clone();
    on_diagram
        .state
        .insert("tab".into(), vec!["diagram".into()]);
    let drawn = gone
        .page_view_with_payload(&on_diagram, &removed.payload)
        .await
        .unwrap()
        .expect("its Diagram tab is drawn from the payload");
    let blocks = json_of(&drawn)["sections"][0]["blocks"].clone();
    let picture = blocks.as_array().unwrap().last().unwrap();
    assert_eq!(picture["type"], "picture", "{blocks}");

    let config = json!({ "lanes": true, "now": past.to_rfc3339() });
    let older = knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component_v1_10())
        .build(instance(config))
        .expect("the 1.10.0 build builds");
    let older = older
        .page_view_with_payload(&address, &removed.payload)
        .await
        .unwrap()
        .expect("a view");
    assert_eq!(head(&older)["title"], "No such transfer");
}

/// A backfill handed the cursor it discards (#2821): an hour after a full
/// sync at noon, the yard has let go of what was running then, so the walk
/// from the top lists none of it. `sync_anew`, handed noon's cursor, hands
/// each `removed` from what the cursor followed, as a run from it would,
/// and everything the walk from the top hands besides. A component built
/// against 1.11.0 exports no `backfill`, and the host asks it `sync` with
/// no cursor, which hands none of them.
#[tokio::test]
async fn a_backfill_handed_the_cursor_it_discards_brings_what_it_followed_to_rest() {
    let (items, cursor) = synced(yard(Some(noon())).as_ref(), None).await;
    let running: Vec<&SyncItem> = transfers(&items)
        .into_iter()
        .filter(|t| state(t) == "running")
        .collect();
    assert!(!running.is_empty(), "something is running at noon");
    let an_hour_on = noon() + Duration::hours(1);

    let later = yard(Some(an_hour_on));
    let (full, _) = synced(later.as_ref(), None).await;
    for was in &running {
        assert!(
            !full.iter().any(|i| i.entity == was.entity),
            "{} is let go: the walk from the top no longer lists it",
            was.entity
        );
    }
    let mut sink = VecSink(Vec::new());
    let next = later
        .sync_anew(cursor.clone(), &mut sink)
        .await
        .expect("the yard's backfill walks");
    for was in &running {
        let now = sink
            .0
            .iter()
            .find(|i| i.entity == was.entity)
            .unwrap_or_else(|| panic!("the backfill hands {} again", was.entity));
        assert_eq!(state(now), "removed", "{}", was.entity);
        assert!(!now.deleted, "{}", was.entity);
    }
    for item in &full {
        assert!(
            sink.0.iter().any(|i| i.entity == item.entity),
            "the backfill hands {}, as the walk from the top does",
            item.entity
        );
    }
    assert_ne!(next, cursor, "the backfill returns its own cursor");

    // A cursor it cannot read is no reason to fail: it walks without it.
    let mut blind = VecSink(Vec::new());
    later
        .sync_anew("not the yard's".into(), &mut blind)
        .await
        .expect("a cursor the yard did not write still walks");
    assert_eq!(blind.0.len(), full.len());

    let config = json!({ "lanes": true, "now": an_hour_on.to_rfc3339() });
    let older = knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component_v1_11())
        .build(instance(config))
        .expect("the 1.11.0 build builds");
    let mut old = VecSink(Vec::new());
    older
        .sync_anew(cursor, &mut old)
        .await
        .expect("the 1.11.0 build walks");
    for was in &running {
        assert!(
            !old.0.iter().any(|i| i.entity == was.entity),
            "the 1.11.0 build is asked sync(None), which lists no {}",
            was.entity
        );
    }
}
