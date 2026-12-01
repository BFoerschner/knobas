//! A page drawn from the mirror across the WIT boundary (spec #2719,
//! #2738): `page-draws.page-draw`, a pure call the 1.9.0 component answers
//! from the records it is handed and an older one answers as the default,
//! nothing drawn.

use knobas_source::contract::VecSink;
use knobas_source::instance::SourceInstance;
use knobas_source::page::{PageAddress, PageRecord, ViewState};
use knobas_source::view::{Block, SourceView, TableRow};
use knobas_source::{Source, SyncItem};
use knobas_wasm_host::WasmAdapter;
use serde_json::json;

const PAGE: &str = "wasm-fixture:survey-desk";

fn yard(adapter: &WasmAdapter) -> Box<dyn Source> {
    adapter
        .build(SourceInstance {
            id: "yard".to_owned(),
            kind: "wasm-fixture".to_owned(),
            display_name: "Harbour yard".to_owned(),
            base_url: "https://yard.example".to_owned(),
            auth: None,
            secret: None,
            account: None,
            config: json!({ "lanes": true, "now": "2026-12-01T12:00:00Z" }),
        })
        .expect("the fixture builds")
}

/// What a full sync at noon emits, as the records the mirror then holds of
/// `kind`.
async fn records(source: &dyn Source, kind: &str) -> Vec<PageRecord> {
    let mut sink = VecSink(Vec::new());
    source.sync(None, &mut sink).await.expect("the yard syncs");
    sink.0
        .into_iter()
        .filter(|item: &SyncItem| item.kind == kind)
        .map(|item| PageRecord {
            id: item.entity.to_string(),
            kind: item.kind,
            payload: item.payload,
        })
        .collect()
}

fn at(path: &str, state: &[(&str, &[&str])]) -> PageAddress {
    let mut address = PageAddress::new(PAGE, path);
    address.state = state
        .iter()
        .map(|(key, values)| {
            (
                (*key).to_owned(),
                values.iter().map(|v| (*v).to_owned()).collect(),
            )
        })
        .collect::<ViewState>();
    address
}

/// The rows of the view's table.
fn rows(view: &SourceView) -> &[TableRow] {
    view.sections
        .iter()
        .flat_map(|section| &section.blocks)
        .find_map(|block| match block {
            Block::Table { rows, .. } => Some(rows.as_slice()),
            _ => None,
        })
        .expect("the yard has a table")
}

fn keys(rows: &[TableRow]) -> Vec<&str> {
    rows.iter().map(|row| row.key.as_str()).collect()
}

/// The yard's first address drawn from the transfers a full sync kept: a
/// row for each record, newest first, each row as the source's own read
/// draws it at the same instant, so the read lands on the same rows. The
/// sync keeps fewer than the yard holds, so the read has more.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_yard_is_drawn_from_the_records_the_sync_kept_with_the_rows_a_read_draws() {
    let source = yard(&knobas_wasm_host::load_fixture());
    let records = records(source.as_ref(), "transfer").await;
    let drawn = source
        .page_draw(&at("", &[]), &records)
        .expect("the fixture draws the yard");
    let read = source
        .page_view(&at("", &[]))
        .await
        .expect("the read crosses")
        .expect("the fixture has the page");

    let drawn_rows = rows(&drawn);
    assert_eq!(drawn_rows.len(), records.len(), "a row per record");
    assert!(
        rows(&read).len() > drawn_rows.len(),
        "the yard holds more than the sync keeps"
    );
    for row in drawn_rows {
        let theirs = rows(&read).iter().find(|r| r.key == row.key);
        assert_eq!(
            Some(row),
            theirs,
            "{} is drawn as the read draws it",
            row.key
        );
    }
    let read_order: Vec<&str> = keys(rows(&read))
        .into_iter()
        .filter(|key| drawn_rows.iter().any(|row| row.key == *key))
        .collect();
    assert_eq!(
        keys(drawn_rows),
        read_order,
        "newest first, as the read lists them"
    );
    let Block::PageHead { title, facts, .. } = &drawn.sections[0].blocks[0] else {
        panic!("a page head first");
    };
    assert_eq!(title, "Yard");
    let failed = records
        .iter()
        .filter(|r| r.payload["state"] == "failed")
        .count();
    assert!(failed > 0, "at noon the sync keeps a failed transfer");
    assert_eq!(
        facts
            .iter()
            .find(|f| f.label == "failed")
            .map(|f| f.value.clone()),
        Some(failed.to_string()),
        "the head counts the records"
    );
}

/// A filter is drawn from the mirror: the view state narrows the records
/// as it narrows a read.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_view_state_narrows_what_is_drawn() {
    let source = yard(&knobas_wasm_host::load_fixture());
    let records = records(source.as_ref(), "transfer").await;
    let address = at(
        "",
        &[("state", &["waiting", "failed"]), ("scope", &["reefer"])],
    );
    let drawn = source.page_draw(&address, &records).expect("drawn");
    let mut expected: Vec<&str> = records
        .iter()
        .filter(|r| {
            matches!(r.payload["state"].as_str(), Some("waiting" | "failed"))
                && r.payload["lane"]["key"] == "lane-reefer"
        })
        .map(|r| r.payload["key"].as_str().unwrap())
        .collect();
    expected.sort_unstable();
    let mut got = keys(rows(&drawn));
    got.sort_unstable();
    assert!(
        !got.is_empty(),
        "the reefer lane holds a waiting or failed transfer at noon"
    );
    assert_eq!(got, expected);
}

/// A transfer's address is drawn from its record; one the mirror does not
/// hold, a path the fixture does not know and another page draw nothing,
/// and the page waits for the source.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_transfer_is_drawn_from_its_record_and_what_the_mirror_lacks_is_not() {
    let source = yard(&knobas_wasm_host::load_fixture());
    let records = records(source.as_ref(), "transfer").await;
    let key = records[0].payload["key"].as_str().unwrap().to_owned();
    let path = format!("transfer/{key}");
    let drawn = source.page_draw(&at(&path, &[]), &records).expect("drawn");
    let read = source.page_view(&at(&path, &[])).await.unwrap().unwrap();
    assert_eq!(
        drawn, read,
        "a transfer that did not move is drawn as it reads"
    );
    assert_eq!(source.page_draw(&at(&path, &[]), &records[1..]), None);
    assert_eq!(source.page_draw(&at("berth/1", &[]), &records), None);
    let mut other = at("", &[]);
    other.page = "wasm-fixture:another".into();
    assert_eq!(source.page_draw(&other, &records), None);
}

/// The rail drawn from the transfers a full sync kept is the rail the
/// source answers (#2739): the sync keeps every transfer that runs, waits
/// or failed, which is all the rail counts, so where nothing moved the
/// read lands on the same rail. Another page draws none.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_rail_drawn_from_the_mirror_is_the_rail_the_source_answers() {
    let source = yard(&knobas_wasm_host::load_fixture());
    let records = records(source.as_ref(), "transfer").await;
    let drawn = source
        .rail_draw(PAGE, &records)
        .expect("the fixture draws its rail");
    let read = source
        .page_rail(PAGE)
        .await
        .expect("the read crosses")
        .expect("the fixture has a rail");
    assert_eq!(drawn, read);
    assert!(
        drawn.counts.iter().any(|count| count.count > 0),
        "{drawn:?}"
    );
    assert_eq!(source.rail_draw("wasm-fixture:another", &records), None);
    // Drawn from nothing, the lanes stand with nothing counted.
    let empty = source.rail_draw(PAGE, &[]).expect("drawn");
    assert!(
        empty.counts.iter().all(|count| count.count == 0),
        "{empty:?}"
    );
}

// -- Rows past what the mirror keeps (#2747): `page-views.page-older`.

/// The started instant a transfer row's key names, in unix seconds: the
/// fixture numbers each lane's transfers by their start.
fn started_of(key: &str) -> i64 {
    let (lane, number) = key.rsplit_once('-').unwrap();
    let every = match lane {
        "reefer" => 20,
        "feeder" => 45,
        "rail" => 90,
        other => panic!("no lane {other}"),
    };
    number.parse::<i64>().unwrap() * every
}

const NOON_SECS: i64 = 1_796_126_400;

/// Past the yard's table, with the range reaching back two hours, the log's
/// older transfers are read a page at a time, each before the last, as the
/// sync would emit them, and drawn as the table's own rows; the page short
/// of what was asked is the log's start. A row read so opens its address.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rows_past_the_table_are_read_from_the_source_until_the_start_of_its_history() {
    let source = yard(&knobas_wasm_host::load_fixture());
    let address = at("", &[("range", &["2h"])]);
    let read = source.page_view(&address).await.unwrap().unwrap();
    let mut last = rows(&read).last().unwrap().key.clone();
    let mut pages = 0;
    let mut older = 0;
    loop {
        let items = source
            .page_older(&address, "", &last, 100)
            .await
            .expect("the read crosses")
            .expect("the yard has a log");
        assert!(
            items
                .iter()
                .all(|item| item.kind == "transfer" && !item.deleted)
        );
        let records: Vec<PageRecord> = items
            .iter()
            .map(|item| PageRecord {
                id: item.entity.to_string(),
                kind: item.kind.clone(),
                payload: item.payload.clone(),
            })
            .collect();
        let drawn = if records.is_empty() {
            Vec::new()
        } else {
            rows(&source.page_draw(&address, &records).expect("drawn")).to_vec()
        };
        assert_eq!(drawn.len(), items.len(), "each item drawn as a row");
        for row in &drawn {
            assert!(
                started_of(&row.key) <= started_of(&last),
                "{} after {last}",
                row.key
            );
            assert!(
                started_of(&row.key) > NOON_SECS - 7200,
                "{} is past the log",
                row.key
            );
        }
        older += drawn.len();
        pages += 1;
        if items.len() < 100 {
            break;
        }
        last = drawn.last().unwrap().key.clone();
        assert!(pages < 20, "the log never started");
    }
    // Two hours of the three lanes, less the half hour the yard's table lists.
    assert_eq!(older + rows(&read).len(), 360 + 160 + 80);
    assert!(pages > 1, "read a page at a time");

    let oldest = format!("transfer/{last}");
    let opened = source.page_view(&at(&oldest, &[])).await.unwrap().unwrap();
    let Block::PageHead { title, .. } = &opened.sections[0].blocks[0] else {
        panic!("a head");
    };
    assert_ne!(
        title, "No such transfer",
        "a row read past the mirror opens its address"
    );
}

/// The view state narrows the older rows as it narrows the table: within
/// the default half hour there is nothing older than the table's last row,
/// and a search reaches back through the log for its words.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_view_state_narrows_the_rows_read_past_the_table() {
    let source = yard(&knobas_wasm_host::load_fixture());
    let plain = source.page_view(&at("", &[])).await.unwrap().unwrap();
    let last = rows(&plain).last().unwrap().key.clone();
    let none = source
        .page_older(&at("", &[]), "", &last, 50)
        .await
        .unwrap()
        .unwrap();
    assert!(
        none.is_empty(),
        "the default range holds nothing older than the yard"
    );

    let searched = at(
        "",
        &[("range", &["2h"]), ("q", &["rail"]), ("state", &["failed"])],
    );
    let items = source
        .page_older(&searched, "", &last, 50)
        .await
        .unwrap()
        .unwrap();
    assert!(!items.is_empty(), "failed rail transfers are in the log");
    for item in &items {
        assert_eq!(item.payload["lane"]["key"], "lane-rail");
        assert_eq!(item.payload["state"], "failed");
    }
    // A table with no row (an empty `before`) is read past what the yard holds: a search the yard has no row for
    // still finds the log's.
    let gone = at(
        "",
        &[("range", &["2h"]), ("q", &["rail"]), ("state", &["failed"])],
    );
    let from_start = source.page_older(&gone, "", "", 50).await.unwrap().unwrap();
    assert_eq!(
        from_start.first().map(|item| item.entity.to_string()),
        items.first().map(|item| item.entity.to_string())
    );
    assert!(
        from_start
            .iter()
            .all(|item| started_of(item.payload["key"].as_str().unwrap()) <= NOON_SECS - 1800),
        "past what the yard holds"
    );
    assert!(
        source
            .page_older(&at("transfer/x", &[]), "", &last, 50)
            .await
            .unwrap()
            .is_none(),
        "an address that lists no transfers has no older rows"
    );
    // #2773: the read names its table, and the yard holds none named `steps`.
    assert!(
        source
            .page_older(&searched, "steps", &last, 50)
            .await
            .unwrap()
            .is_none(),
        "a table the yard does not hold has no older rows"
    );
}

/// A component built against 1.8.0 answers the default: nothing drawn.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_older_component_draws_nothing() {
    let adapter = WasmAdapter::load(&knobas_wasm_host::fixture_component_v1_8()).unwrap();
    let source = yard(&adapter);
    let records = records(source.as_ref(), "transfer").await;
    assert!(!records.is_empty());
    assert_eq!(source.page_draw(&at("", &[]), &records), None);
    assert_eq!(source.rail_draw(PAGE, &records), None);
    assert!(
        source
            .page_older(&at("", &[("range", &["2h"])]), "", "reefer-1", 10)
            .await
            .unwrap()
            .is_none()
    );
}

/// What a draw costs for a scope of a few hundred records (the spec's *Not
/// yet verified*): run by hand, `-- --ignored --nocapture
/// a_draw_of_a_few_hundred_records`, and written into the run's notes.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "a measurement, run by hand"]
async fn a_draw_of_a_few_hundred_records() {
    let source = yard(&knobas_wasm_host::load_fixture());
    let one = records(source.as_ref(), "transfer").await;
    // The newest reefer transfer at noon: one every 20 s since the epoch.
    let newest = 1_796_126_400 / 20;
    for n in [100_usize, 300, 600, 1000] {
        // n records, each a real transfer's payload under its own number,
        // newest first: the yard's range (30 minutes) draws the newest 90
        // of them, as the mirror's older waiting and failed ones are not.
        let records: Vec<PageRecord> = (0..n)
            .map(|i| {
                let mut record = one[i % one.len()].clone();
                let key = format!("reefer-{}", newest - i64::try_from(i).unwrap());
                record.payload["key"] = json!(key);
                record.id = format!("yard:{key}");
                record
            })
            .collect();
        let bytes: usize = records.iter().map(|r| r.payload.to_string().len()).sum();
        let mut took = Vec::new();
        let mut drawn_rows = 0;
        for _ in 0..7 {
            let start = std::time::Instant::now();
            let drawn = source.page_draw(&at("", &[]), &records).expect("drawn");
            took.push(start.elapsed());
            drawn_rows = rows(&drawn).len();
        }
        took.sort();
        println!(
            "page_draw of {n} records ({bytes} bytes of payload, {drawn_rows} rows drawn): median {:?}, fastest {:?}, slowest {:?}",
            took[3], took[0], took[6]
        );
    }
}
