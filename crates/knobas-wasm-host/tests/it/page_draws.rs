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

/// A long transfer's messages drawn from its record come from the entries a
/// read shows (#2861), so the read lands over the same list: the record keeps
/// no trace, and the one it walks says which messages the window holds. On
/// its *Messages* tab: the read's *Overview*, the way in (#2972), lists none.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_long_transfer_s_messages_are_drawn_from_the_window_a_read_shows() {
    let source = yard(&knobas_wasm_host::load_fixture());
    let records = records(source.as_ref(), "transfer").await;
    let long = records
        .iter()
        .find(|record| record.payload["flow"] == "Tally" && record.payload["state"] == "failed")
        .expect("the sync keeps the failed Tally");
    let path = format!("transfer/{}", long.payload["key"].as_str().unwrap());
    let list = |view: &SourceView| {
        let blocks = view.every_block().into_iter();
        let mut lists = blocks.filter(|block| matches!(block, Block::FileList { .. }));
        lists.next().expect("its messages").clone()
    };
    let address = at(&path, &[("tab", &["messages"][..])]);
    let drawn = source.page_draw(&address, &records).expect("a draw");
    let read = source.page_view(&address).await.unwrap().unwrap();
    let Block::FileList { window, .. } = list(&read) else {
        unreachable!("a file list");
    };
    assert!(window.is_some(), "the read says its window");
    assert_eq!(list(&drawn), list(&read));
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

/// **The yard's failed counts name what can be read** (#3020, 1.21.0): on
/// the source's row, the group's and each lane's, in the rail the source
/// answers, the one drawn from the records and the one drawn with counts,
/// and its `transfer` declares the tone. The 1.20.0 build sends both keys
/// too: it is hosted, and neither reaches knobas, so its counts stay its
/// own.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_failed_counts_name_what_can_be_read_and_an_older_component_s_do_not() {
    use knobas_source::Tone;
    use knobas_source::page::{PageRail, RecordCount, UnreadOf};
    let failed = UnreadOf {
        kind: "transfer".to_owned(),
        tone: Tone::Err,
    };
    for (component, named) in [
        (knobas_wasm_host::load_fixture(), Some(failed)),
        (
            knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component_v1_20()),
            None,
        ),
    ] {
        let source = yard(&component);
        let records = records(source.as_ref(), "transfer").await;
        let d = source.descriptor();
        let transfer = d
            .payload_paths
            .iter()
            .find(|paths| paths.kind == "transfer")
            .expect("declared");
        let tones = if named.is_some() {
            vec![Tone::Err]
        } else {
            Vec::new()
        };
        assert_eq!(transfer.unread, tones);

        let kinds = vec!["transfer".to_owned()];
        let counts = RecordCount::of("yard", &kinds, &records, &d.payload_paths);
        let read = source.page_rail(PAGE).await.expect("the read crosses");
        for rail in [
            read,
            source.rail_draw(PAGE, &records),
            source.rail_draw_with_counts(PAGE, &records, &counts),
        ] {
            let rail: PageRail = rail.expect("the fixture has a rail");
            let per_tone = |tone: Tone| -> Vec<Option<UnreadOf>> {
                rail.every_count()
                    .filter(|(_, count)| count.tone == tone)
                    .map(|(_, count)| count.unread.clone())
                    .collect()
            };
            // The source's row, the group and its three lanes.
            assert_eq!(per_tone(Tone::Err), vec![named.clone(); 5]);
            assert_eq!(per_tone(Tone::Warn), vec![None; 5]);
            assert_eq!(per_tone(Tone::Info), vec![None; 5]);
        }
    }
}

/// The rail drawn handed the mirror's counts (#2826,
/// `rail-counts.rail-draw-with-counts`): handed the counts of the records,
/// a component built against 1.12.0 or later draws the source's rail;
/// handed counts of more than the records hold, it counts from the counts,
/// lane by lane. A component built against 1.11.0 exports none, and the
/// host asks it `rail-draw` with the records alone.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_rail_drawn_with_the_mirror_s_counts_counts_from_them() {
    use knobas_source::Tone;
    use knobas_source::page::RecordCount;
    let source = yard(&knobas_wasm_host::load_fixture());
    let records = records(source.as_ref(), "transfer").await;
    let d = source.descriptor();
    let kinds = vec!["transfer".to_owned()];
    let counts = RecordCount::of("yard", &kinds, &records, &d.payload_paths);
    let read = source
        .page_rail(PAGE)
        .await
        .expect("the read crosses")
        .expect("the fixture has a rail");
    assert_eq!(
        source.rail_draw_with_counts(PAGE, &records, &counts),
        Some(read.clone())
    );

    // 1,200 more failed transfers in the reefer lane than the records hold.
    let mut more = counts.clone();
    RecordCount::add(
        &mut more,
        "transfer",
        Some("yard:lane-reefer".to_owned()),
        Some(Tone::Err),
        1200,
    );
    let busy = source
        .rail_draw_with_counts(PAGE, &records, &more)
        .expect("drawn");
    let failed = |counts: &[knobas_source::page::RailCount]| counts[2].count;
    assert_eq!(failed(&busy.counts), failed(&read.counts) + 1200);
    let lanes = &busy.rows[0].rows;
    for (lane, was) in lanes.iter().zip(&read.rows[0].rows) {
        let more = if lane.key == "reefer" { 1200 } else { 0 };
        assert_eq!(
            failed(&lane.counts),
            failed(&was.counts) + more,
            "{}",
            lane.key
        );
        assert_eq!(lane.counts[..2], was.counts[..2], "{}", lane.key);
    }
    assert_eq!(
        source.rail_draw_with_counts("wasm-fixture:another", &records, &more),
        None
    );

    let older = yard(&knobas_wasm_host::load_fixture_at(
        &knobas_wasm_host::fixture_component_v1_11(),
    ));
    assert_eq!(
        older.rail_draw_with_counts(PAGE, &records, &more),
        older.rail_draw(PAGE, &records),
        "the 1.11.0 build draws from the records alone"
    );
    // But for what a count says can be read (#3020), which the host drops from
    // the older build.
    let mut plain = read;
    for count in plain.every_count_mut() {
        count.unread = None;
    }
    assert_eq!(
        older.rail_draw(PAGE, &records),
        Some(plain),
        "which count what they hold"
    );
}

/// The yard's state pills, `(state, count)` in the head's order.
fn pills(view: &SourceView) -> Vec<(String, Option<u64>)> {
    view.sections
        .iter()
        .flat_map(|section| &section.blocks)
        .find_map(|block| match block {
            Block::Filters { pills, .. } => Some(
                pills
                    .iter()
                    .map(|pill| (pill.value.clone(), pill.count))
                    .collect(),
            ),
            _ => None,
        })
        .expect("the yard's list has its filters")
}

/// A list drawn handed the mirror's counts (#3060,
/// `page-counts.page-draw-with-counts`): handed the counts of the records,
/// a component built against 1.20.0 draws what `page-draw` draws, its pills
/// those the source's read draws; handed counts of more than the records
/// hold, its pills count from the counts, in the lane scoped too. A
/// component built against 1.19.0 exports none, and the host asks it
/// `page-draw` with the records alone.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_list_drawn_with_the_mirror_s_counts_counts_its_pills_from_them() {
    use knobas_source::Tone;
    use knobas_source::page::RecordCount;
    let adapter = knobas_wasm_host::load_fixture();
    assert!(adapter.draws_lists_with_counts());
    let source = yard(&adapter);
    let records = records(source.as_ref(), "transfer").await;
    let d = source.descriptor();
    let kinds = vec!["transfer".to_owned()];
    let counts = RecordCount::of("yard", &kinds, &records, &d.payload_paths);
    let list = at("", &[]);
    let drawn = source.page_draw(&list, &records).expect("drawn");
    assert_eq!(
        source.page_draw_with_counts(&list, &records, &counts),
        Some(drawn.clone())
    );
    let read = source
        .page_view(&list)
        .await
        .expect("the read crosses")
        .expect("the fixture has a page");
    let running_waiting_failed = |view: &SourceView| pills(view)[..3].to_vec();
    assert_eq!(
        running_waiting_failed(&drawn),
        running_waiting_failed(&read),
        "the full sync keeps every transfer running or asking for a person"
    );

    // 1,200 more failed transfers in the reefer lane than the records hold.
    let mut more = counts.clone();
    RecordCount::add(
        &mut more,
        "transfer",
        Some("yard:lane-reefer".to_owned()),
        Some(Tone::Err),
        1200,
    );
    let failed = |view: &SourceView| pills(view)[2].1.unwrap();
    let busy = source
        .page_draw_with_counts(&list, &records, &more)
        .expect("drawn");
    assert_eq!(failed(&busy), failed(&drawn) + 1200);
    assert_eq!(pills(&busy)[..2], pills(&drawn)[..2], "the rest as drawn");
    for lane in ["reefer", "feeder"] {
        let scoped = at("", &[("scope", &[lane])]);
        let was = source.page_draw(&scoped, &records).expect("drawn");
        let now = source
            .page_draw_with_counts(&scoped, &records, &more)
            .expect("drawn");
        let more = if lane == "reefer" { 1200 } else { 0 };
        assert_eq!(failed(&now), failed(&was) + more, "{lane}");
    }
    // A search narrows past what a count says: the records count it.
    let searched = at("", &[("q", &["reefer"]), ("ask", &["reefer"])]);
    assert_eq!(
        source.page_draw_with_counts(&searched, &records, &more),
        source.page_draw(&searched, &records),
    );

    let older = yard(&knobas_wasm_host::load_fixture_at(
        &knobas_wasm_host::fixture_component_v1_19(),
    ));
    assert_eq!(
        older.page_draw_with_counts(&list, &records, &more),
        older.page_draw(&list, &records),
        "the 1.19.0 build draws from the records alone"
    );
    assert_eq!(
        older.page_draw(&list, &records).map(|view| pills(&view)),
        Some(pills(&drawn)),
        "which count what they hold"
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
        &[
            ("range", &["2h"]),
            ("ask", &["rail"]),
            ("state", &["failed"]),
        ],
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
        &[
            ("range", &["2h"]),
            ("ask", &["rail"]),
            ("state", &["failed"]),
        ],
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

/// The zone a view names crosses the boundary on a read and on a draw from
/// the mirror alike (#3002, 1.21.0), so no time changes as the source's
/// answer lands; and a view that names none says none.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_read_and_a_draw_name_the_zone_their_times_are_said_in() {
    let built = |config: serde_json::Value| {
        knobas_wasm_host::load_fixture()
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
    };
    for (config, zone) in [
        (
            json!({ "lanes": true, "now": "2026-12-01T12:00:00Z", "zone": "UTC" }),
            Some("UTC"),
        ),
        (
            json!({ "lanes": true, "now": "2026-12-01T12:00:00Z" }),
            None,
        ),
    ] {
        let source = built(config);
        let held = records(&*source, "transfer").await;
        let key = held[0].payload["key"].as_str().expect("a key").to_owned();
        for address in [at("", &[]), at(&format!("transfer/{key}"), &[])] {
            let read = source.page_view(&address).await.expect("the read");
            let read = read.expect("a view");
            let drawn = source.page_draw(&address, &held).expect("a draw");
            assert_eq!(read.zone.as_deref(), zone, "{address:?}");
            assert_eq!(drawn.zone.as_deref(), zone, "{address:?}");
            assert_eq!(read.check_zone(), Ok(()));
        }
    }
}
