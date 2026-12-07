//! A custom role's page across the WIT boundary (spec #2719, #2725): a
//! constant in the descriptor, read from a component built against 1.9.0 and
//! dropped from an older one, which has no page; and the view of an
//! address (#2726), a read the 1.9.0 component answers and an older one
//! answers as the default, no page.

use knobas_source::Tone;
use knobas_source::instance::SourceInstance;
use knobas_source::page::PageAddress;
use knobas_source::view::{Block, SourceView};
use knobas_source::{Source, SourceError};
use knobas_wasm_host::WasmAdapter;
use serde_json::json;

/// The kinds whose items expire in `adapter`'s template (#2751), with the
/// states they rest in.
fn expiring(adapter: &WasmAdapter) -> Vec<(String, Vec<String>)> {
    adapter
        .template()
        .payload_paths
        .into_iter()
        .filter_map(|paths| {
            let rest = paths.expiry?.rest.into_iter().map(|r| r.value).collect();
            Some((paths.kind, rest))
        })
        .collect()
}

/// That a kind's items expire is a constant of a 1.9.0 descriptor
/// (#2751): the fixture's transfers rest when done or failed, or once the
/// yard let them go (#2778), and a component built against 1.8.0 or earlier
/// has the declaration dropped.
#[test]
fn a_1_9_component_declares_that_its_transfers_expire_and_an_older_one_does_not() {
    let adapter = knobas_wasm_host::load_fixture();
    assert_eq!(
        expiring(&adapter),
        [(
            "transfer".to_owned(),
            vec!["done".to_owned(), "failed".to_owned(), "removed".to_owned()]
        )]
    );
    for (path, version) in [
        (knobas_wasm_host::fixture_component_v1_8(), "1.8.0"),
        (knobas_wasm_host::fixture_component_v1_7(), "1.7.0"),
    ] {
        let adapter = WasmAdapter::load(&path).unwrap_or_else(|e| panic!("{version} loads: {e}"));
        assert_eq!(expiring(&adapter), [], "{version}: its JSON declares one");
    }
}

/// Where a kind's items open is a constant of a 1.9.0 descriptor (#2740):
/// the fixture's transfers open on its page at `transfer/<key>`, and a
/// component built against 1.8.0 or earlier has the declaration dropped.
#[test]
fn a_1_9_component_opens_its_transfers_on_its_page_and_an_older_one_does_not() {
    let opening = |adapter: &WasmAdapter| -> Vec<(String, String, String)> {
        adapter
            .template()
            .payload_paths
            .into_iter()
            .filter_map(|paths| {
                let opens = paths.opens_at?;
                Some((paths.kind, opens.page, opens.path))
            })
            .collect()
    };
    let adapter = knobas_wasm_host::load_fixture();
    assert_eq!(
        opening(&adapter),
        [(
            "transfer".to_owned(),
            PAGE.to_owned(),
            "transfer/{key}".to_owned()
        )]
    );
    assert_eq!(
        knobas_source::page::check_opens_at(&adapter.template()),
        Ok(())
    );
    for (path, version) in [
        (knobas_wasm_host::fixture_component_v1_8(), "1.8.0"),
        (knobas_wasm_host::fixture_component_v1_7(), "1.7.0"),
    ] {
        let adapter = WasmAdapter::load(&path).unwrap_or_else(|e| panic!("{version} loads: {e}"));
        assert_eq!(opening(&adapter), [], "{version}: its JSON declares one");
    }
}

// -- The view of an address (#2726): `page-views.page-view`.

const PAGE: &str = "wasm-fixture:survey-desk";

fn yard(adapter: &WasmAdapter, config: serde_json::Value) -> Box<dyn Source> {
    adapter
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

fn at_noon() -> serde_json::Value {
    json!({ "lanes": true, "now": "2026-12-01T12:00:00Z" })
}

/// The first block of the view's first section.
fn head(view: &SourceView) -> &Block {
    &view.sections[0].blocks[0]
}

/// The yard's table rows (#2748): each names its transfer's item and
/// carries the actions its state may take. A running one *Pause*, a paused
/// one *Resume*, a failed one *Retry…* with its sentence, a waiting one
/// *Pause* disabled with the fixture's reason, a done one none.
fn rows_of(view: &SourceView) -> Vec<knobas_source::table::TableRow> {
    let Some(Block::Table { rows, .. }) = view.sections[0].blocks.last() else {
        panic!("a table: {view:?}");
    };
    rows.clone()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_row_carries_its_item_and_the_actions_its_state_may_take() {
    let source = yard(&knobas_wasm_host::load_fixture(), at_noon());
    let view = source
        .page_view(&PageAddress::new(PAGE, ""))
        .await
        .expect("the read crosses")
        .expect("the fixture has the page");
    let rows = rows_of(&view);
    let state = |row: &knobas_source::table::TableRow| match &row.cells[0] {
        Some(knobas_source::view::ViewValue::State { word, .. }) => word.clone(),
        other => panic!("a state: {other:?}"),
    };
    for row in &rows {
        assert_eq!(row.entity.as_deref(), Some(&*format!("yard:{}", row.key)));
        let drawn: Vec<(&str, Option<&str>, bool, bool)> = row
            .actions
            .iter()
            .map(|a| {
                (
                    a.label.as_str(),
                    a.values.get("id").map(String::as_str),
                    a.disabled.is_some(),
                    a.confirm.is_some(),
                )
            })
            .collect();
        let wanted: &[(&str, Option<&str>, bool, bool)] = match state(row).as_str() {
            "running" => &[("Pause", Some("pause_transfer"), false, false)],
            "paused" => &[("Resume", Some("resume_transfer"), false, false)],
            "failed" => &[("Retry…", Some("retry_transfer"), false, true)],
            "waiting" => &[("Pause", Some("pause_transfer"), true, false)],
            _ => &[],
        };
        assert_eq!(drawn, wanted, "{}", row.key);
    }
    for word in ["running", "paused", "failed", "waiting", "done"] {
        assert!(
            rows.iter().any(|r| state(r) == word),
            "the yard holds a {word} one at noon"
        );
    }
}

/// A row's action lands (#2748): the fixture keeps the state it set, so
/// the next read of the page, the transfer's own address and its refresh
/// show it; one taken in another state is refused by name.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_row_s_action_lands_and_the_next_read_shows_its_state() {
    use knobas_source::{RefreshAnswer, WriteOp};
    let source = yard(&knobas_wasm_host::load_fixture(), at_noon());
    assert!(
        ["pause_transfer", "resume_transfer", "retry_transfer"]
            .iter()
            .all(|id| source.descriptor().source_actions.iter().any(|a| a == id)),
        "declared beside book_repair"
    );
    let read = || async {
        rows_of(
            &source
                .page_view(&PageAddress::new(PAGE, ""))
                .await
                .expect("the read crosses")
                .expect("the fixture has the page"),
        )
    };
    let running = read().await[0].clone();
    let entity = running.entity.clone().unwrap();
    let act = |id: &str| WriteOp::SourceAction {
        entity: entity.clone(),
        id: id.to_owned(),
        fields: std::collections::BTreeMap::new(),
    };
    let refused = source.write(act("resume_transfer")).await;
    assert!(
        matches!(&refused, Err(SourceError::Protocol { message, .. }) if message.contains("running")),
        "{refused:?}"
    );
    source.write(act("pause_transfer")).await.expect("it lands");
    let after = read().await;
    let row = after.iter().find(|r| r.key == running.key).unwrap();
    assert!(
        matches!(&row.cells[0], Some(knobas_source::view::ViewValue::State { word, .. }) if word == "paused"),
        "{row:?}"
    );
    assert_eq!(row.actions[0].label, "Resume");
    let RefreshAnswer::Item(item) = source.refresh(&entity).await.expect("refreshed") else {
        panic!("the transfer is read back");
    };
    assert_eq!(item.payload["state"], "paused");
    source
        .write(act("resume_transfer"))
        .await
        .expect("it lands");
    let RefreshAnswer::Item(item) = source.refresh(&entity).await.expect("refreshed") else {
        panic!("the transfer is read back");
    };
    assert_eq!(item.payload["state"], "running");
}

/// #2749: the yard's gate is written to the address it is pressed on, no
/// item: *Close the gate…* lands and the head says the gate is closed and
/// offers *Open the gate*, which asks nothing. A gate write to another
/// address, or one that sets the state the gate is in, is refused.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_yard_s_gate_is_written_to_its_address() {
    use knobas_source::WriteOp;
    let source = yard(&knobas_wasm_host::load_fixture(), at_noon());
    let first = PageAddress::new(PAGE, "");
    let gate = |id: &str, at: &PageAddress| {
        WriteOp::source_action_at("yard", at, id, std::collections::BTreeMap::new())
    };
    let elsewhere = source
        .write(gate(
            "close_gate",
            &PageAddress::new(PAGE, "transfer/reefer-1"),
        ))
        .await;
    assert!(elsewhere.is_err(), "{elsewhere:?}");
    source
        .write(gate("close_gate", &first))
        .await
        .expect("it lands");
    let again = source.write(gate("close_gate", &first)).await;
    assert!(
        matches!(&again, Err(SourceError::Protocol { message, .. }) if message.contains("closed already")),
        "{again:?}"
    );
    let view = source.page_view(&first).await.unwrap().unwrap();
    let Block::PageHead { facts, actions, .. } = head(&view) else {
        panic!("a page head: {view:?}");
    };
    assert_eq!(facts.last().map(|f| f.value.as_str()), Some("closed"));
    assert_eq!(actions[1].label, "Open the gate");
    assert_eq!(actions[1].confirm, None, "it asks nothing");
    source
        .write(gate("open_gate", &first))
        .await
        .expect("it lands");
}

/// The *Lanes* tab arranges its blocks (#2731): a side panel on a typed
/// width holding a stack of the yard's facts, beside a main stack of a note
/// on the gate, with its tone and its action, over a column per lane on
/// typed tracks, each a stack of its pace and its counts. The lanes' counts
/// add up to the head's.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_lanes_tab_arranges_a_column_per_lane_beside_a_panel_under_a_note() {
    use knobas_source::view::Size;
    let source = yard(&knobas_wasm_host::load_fixture(), at_noon());
    let mut address = PageAddress::new(PAGE, "");
    address.state.insert("tab".into(), vec!["lanes".into()]);
    let view = source.page_view(&address).await.unwrap().unwrap();
    let blocks = &view.sections[0].blocks;
    assert_eq!(
        blocks.len(),
        2,
        "the head, then the arrangement: {blocks:?}"
    );
    let Block::SidePanel { width, panel, main } = &blocks[1] else {
        panic!("a side panel: {:?}", blocks[1]);
    };
    assert_eq!(
        *width,
        Some(Size::Between {
            least: 180,
            most: Some(240)
        })
    );
    let Block::Stack { blocks: panel } = &**panel else {
        panic!("the panel is a stack: {panel:?}");
    };
    assert!(
        matches!(&panel[0], Block::Facts { facts } if facts[0].label == "lanes" && facts[0].value == "3")
    );
    let Block::Stack { blocks: main } = &**main else {
        panic!("the main block is a stack: {main:?}");
    };
    let Block::Note {
        text,
        tone,
        actions,
    } = &main[0]
    else {
        panic!("a note first: {:?}", main[0]);
    };
    assert!(text.starts_with("The gate is open"), "{text}");
    assert_eq!(*tone, Some(Tone::Info));
    assert_eq!(
        actions.iter().map(|a| a.label.as_str()).collect::<Vec<_>>(),
        ["Close the gate…"]
    );
    let Block::Columns { columns } = &main[1] else {
        panic!("the lanes' columns: {:?}", main[1]);
    };
    assert_eq!(
        columns.iter().map(|c| c.width).collect::<Vec<_>>(),
        [
            Some(Size::Fraction { fr: 2 }),
            Some(Size::Pixels { px: 180 }),
            Some(Size::Wrap { px: 160 }),
        ]
    );
    let mut lanes: Vec<&str> = Vec::new();
    let mut sums = [0_u64; 3];
    for column in columns {
        let Block::Stack { blocks: lane } = &*column.block else {
            panic!("a lane is a stack: {:?}", column.block);
        };
        let (Block::Text { text, .. }, Block::Facts { facts }) = (&lane[0], &lane[1]) else {
            panic!("a lane's pace, then its counts: {lane:?}");
        };
        lanes.push(text.split(':').next().unwrap());
        for (sum, fact) in sums.iter_mut().zip(facts) {
            *sum += fact.value.parse::<u64>().unwrap();
        }
    }
    assert_eq!(lanes, ["Reefer lane", "Feeder lane", "Rail lane"]);
    let Block::PageHead { facts, .. } = head(&view) else {
        panic!("a page head");
    };
    let counted: Vec<u64> = facts[..3]
        .iter()
        .map(|f| f.value.parse().unwrap())
        .collect();
    assert_eq!(
        sums.to_vec(),
        counted,
        "running, waiting and failed, lane by lane"
    );
}

/// The yard's table and its filters at `state` on the page's first address.
async fn narrowed(
    source: &dyn Source,
    state: &[(&str, &[&str])],
) -> (Vec<knobas_source::view::TableRow>, Option<String>, Block) {
    let mut address = PageAddress::new(PAGE, "");
    for (key, values) in state {
        address.state.insert(
            (*key).to_owned(),
            values.iter().map(|v| (*v).to_owned()).collect(),
        );
    }
    let view = source
        .page_view(&address)
        .await
        .expect("the read crosses")
        .expect("the fixture has the page");
    let blocks = &view.sections[0].blocks;
    let filters = blocks
        .iter()
        .find(|b| matches!(b, Block::Filters { .. }))
        .cloned()
        .unwrap_or_else(|| panic!("a filters block: {view:?}"));
    let Some(Block::Table { rows, no_match, .. }) = blocks.last() else {
        panic!("a table: {view:?}");
    };
    (rows.clone(), no_match.clone(), filters)
}

/// The yard's filters (#2734) cross bound to the keys the page names: a
/// pill per state with its count, a search and a range. Each narrows the
/// table the fixture answers, several pills at once; with nothing left the
/// table says, in the fixture's words, that the whole range was searched.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_filters_narrow_the_yard_s_table() {
    use knobas_source::view::ViewValue;
    let source = yard(&knobas_wasm_host::load_fixture(), at_noon());
    let state_of = |row: &knobas_source::view::TableRow| match &row.cells[0] {
        Some(ViewValue::State { word, .. }) => word.clone(),
        other => panic!("a state cell: {other:?}"),
    };
    let (all, no_match, filters) = narrowed(source.as_ref(), &[]).await;
    assert_eq!(no_match, None, "nothing is set");
    let Block::Filters {
        pills,
        search,
        range,
        note,
    } = filters
    else {
        unreachable!()
    };
    assert_eq!(
        pills
            .iter()
            .map(|p| (p.key.as_str(), p.value.as_str()))
            .collect::<Vec<_>>(),
        [
            ("state", "running"),
            ("state", "waiting"),
            ("state", "failed"),
            ("state", "paused"),
            ("state", "done")
        ]
    );
    let failed = all.iter().filter(|r| state_of(r) == "failed").count();
    assert!(failed > 0, "the yard holds a failed transfer at noon");
    assert_eq!(pills[2].count, Some(failed as u64));
    assert_eq!(pills[2].tone, Some(Tone::Err));
    assert_eq!(search.expect("a search").key, "q");
    let range = range.expect("a range");
    assert_eq!(range.key, "range");
    assert_eq!(range.options[0].value, None, "the default is the key unset");
    assert!(note.is_some());

    let (rows, no_match, _) = narrowed(source.as_ref(), &[("state", &["failed", "waiting"])]).await;
    assert!(!rows.is_empty());
    assert!(
        rows.iter()
            .all(|r| ["failed", "waiting"].contains(&state_of(r).as_str())),
        "{rows:?}"
    );
    assert!(rows.len() > failed, "two pills on show both states");
    assert!(no_match.is_some(), "a filter is set");

    let key = &all[5].key;
    let (rows, _, _) = narrowed(source.as_ref(), &[("q", &[key.as_str()])]).await;
    assert_eq!(rows.iter().map(|r| &r.key).collect::<Vec<_>>(), [key]);

    let (rows, _, _) = narrowed(source.as_ref(), &[("range", &["5m"])]).await;
    assert!(
        !rows.is_empty() && rows.len() < all.len(),
        "{} of {}",
        rows.len(),
        all.len()
    );

    let (rows, no_match, _) = narrowed(source.as_ref(), &[("q", &["no-such-transfer"])]).await;
    assert!(rows.is_empty());
    assert_eq!(
        no_match.as_deref(),
        Some("Searched every transfer of the last 30 minutes: none matches.")
    );
}

/// The rail of a source's page crosses (#2735): a group *Lanes* that
/// opens the *Lanes* tab, a row per lane under it that opens the table
/// scoped to that lane, each marked by the tone of what most asks for a
/// person in it. A lane's address narrows the table to that lane. A source
/// with no yard has no rows; another page has no rail; a faulted source
/// fails the read; a component built before 1.9.0 has none.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_rail_of_a_source_s_page_crosses_and_a_lane_scopes_the_table() {
    let adapter = knobas_wasm_host::load_fixture();
    let source = yard(&adapter, at_noon());
    let rail = source
        .page_rail(PAGE)
        .await
        .expect("the read crosses")
        .expect("the fixture has a rail");
    let [group] = rail.rows.as_slice() else {
        panic!("one group: {rail:?}");
    };
    assert_eq!(
        (group.label.as_str(), group.folded, &group.state["tab"]),
        ("Lanes", false, &vec!["lanes".to_owned()])
    );
    assert_eq!(
        group.tone,
        Some(Tone::Err),
        "the yard holds a failed transfer at noon"
    );
    assert_eq!(
        group
            .rows
            .iter()
            .map(|r| (
                r.key.as_str(),
                r.label.as_str(),
                r.path.as_str(),
                r.state["scope"][0].as_str()
            ))
            .collect::<Vec<_>>(),
        [
            ("reefer", "Reefer lane", "", "reefer"),
            ("feeder", "Feeder lane", "", "feeder"),
            ("rail", "Rail lane", "", "rail")
        ]
    );
    // Each lane is the transfers' parent, named by its entity id (#2753);
    // the group row is no item.
    assert_eq!(
        group
            .rows
            .iter()
            .map(|r| r.entity.as_deref())
            .collect::<Vec<_>>(),
        [
            Some("yard:lane-reefer"),
            Some("yard:lane-feeder"),
            Some("yard:lane-rail")
        ]
    );
    assert_eq!(group.entity, None);
    // Its counts (#2736): three columns, running, waiting, failed, each the
    // scope's own count and the address of that scope with that state on.
    let rail_lane = &group.rows[2];
    let (all, _, _) = narrowed(source.as_ref(), &[]).await;
    let in_rail = |state: &str| {
        all.iter()
            .filter(|r| {
                r.key.starts_with("rail-")
                    && matches!(&r.cells[0], Some(knobas_source::view::ViewValue::State { word, .. }) if word == state)
            })
            .count() as u64
    };
    assert_eq!(
        rail_lane
            .counts
            .iter()
            .map(|c| (c.tone, c.count))
            .collect::<Vec<_>>(),
        [
            (Tone::Info, in_rail("running")),
            (Tone::Warn, in_rail("waiting")),
            (Tone::Err, in_rail("failed"))
        ]
    );
    let failed = &rail_lane.counts[2];
    assert_eq!(
        (
            failed.path.as_str(),
            &failed.state["scope"],
            &failed.state["state"]
        ),
        ("", &vec!["rail".to_owned()], &vec!["failed".to_owned()])
    );
    assert!(
        failed.title.ends_with("failed transfer in Rail lane")
            || failed.title.ends_with("failed transfers in Rail lane"),
        "{}",
        failed.title
    );
    let (narrowed_rows, _, _) = narrowed(
        source.as_ref(),
        &[("scope", &["rail"]), ("state", &["failed"])],
    )
    .await;
    assert_eq!(
        narrowed_rows.len() as u64,
        failed.count,
        "the count's address lists what it counts"
    );
    assert_eq!(rail.counts.len(), 3, "the source's own row has counts");
    assert_eq!(group.counts, rail.counts);

    let json = serde_json::to_string(&rail).unwrap();
    assert!(
        !json.contains("Harbour yard") && !json.contains("\"yard\""),
        "it names no source: {json}"
    );

    let (reefer, no_match, _) = narrowed(source.as_ref(), &[("scope", &["reefer"])]).await;
    assert!(!reefer.is_empty() && reefer.len() < all.len());
    assert!(
        reefer.iter().all(|r| r.key.starts_with("reefer-")),
        "{reefer:?}"
    );
    assert_eq!(no_match, None, "a scope is not a filter the reader set");

    let quay = yard(&adapter, json!({}));
    assert_eq!(
        quay.page_rail(PAGE)
            .await
            .expect("the read crosses")
            .map(|r| r.rows.len()),
        Some(0)
    );
    assert_eq!(
        source
            .page_rail("wasm-fixture:other")
            .await
            .expect("the read crosses"),
        None
    );
    let down = yard(&adapter, json!({ "fault": "unreachable" }));
    assert!(matches!(
        down.page_rail(PAGE).await,
        Err(SourceError::Unreachable(_))
    ));
    let older = WasmAdapter::load(&knobas_wasm_host::fixture_component_v1_8()).unwrap();
    assert_eq!(
        yard(&older, at_noon())
            .page_rail(PAGE)
            .await
            .expect("the default"),
        None
    );
}

/// The rows a filter left out, read by their keys (#2766, ADR-0067): the
/// yard answers each key it holds as its table draws the row, whatever the
/// address's view state narrows, in the order asked, and leaves out a key
/// it holds no transfer of. So a row that stopped matching the reader's
/// pill is drawn in its new state, and one the yard let go stays muted.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_rows_a_filter_left_out_are_read_by_their_keys_as_the_table_draws_them() {
    let source = yard(&knobas_wasm_host::load_fixture(), at_noon());
    let (all, _, _) = narrowed(source.as_ref(), &[]).await;
    let (running, _, _) = narrowed(source.as_ref(), &[("state", &["running"])]).await;
    let left: Vec<&knobas_source::view::TableRow> = all
        .iter()
        .filter(|row| running.iter().all(|kept| kept.key != row.key))
        .rev()
        .take(3)
        .collect();
    assert_eq!(left.len(), 3, "the yard holds rows that are not running");
    let mut keys: Vec<String> = left.iter().map(|row| row.key.clone()).collect();
    keys.insert(1, "no-such-transfer".to_owned());
    let mut address = PageAddress::new(PAGE, "");
    address
        .state
        .insert("state".to_owned(), vec!["running".to_owned()]);
    let rows = source
        .page_rows(&address, "", &keys)
        .await
        .expect("the read crosses")
        .expect("the yard answers rows by key");
    assert_eq!(
        rows,
        left.into_iter().cloned().collect::<Vec<_>>(),
        "each held key as the unfiltered table draws it, the unknown one left out"
    );
    for elsewhere in [
        PageAddress::new("another:page", ""),
        PageAddress::new(PAGE, "transfer/reefer-1"),
    ] {
        assert_eq!(
            source.page_rows(&elsewhere, "", &keys).await.unwrap(),
            None,
            "{elsewhere:?} lists no transfers"
        );
    }
}

/// #2773: a read by key names the table it is of, and the name crosses the
/// WIT: the yard's table names none, so the fixture answers its rows for
/// the empty name and none for a table the yard does not hold.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_read_by_key_names_the_table_its_rows_are_of() {
    let source = yard(&knobas_wasm_host::load_fixture(), at_noon());
    let (all, _, _) = narrowed(source.as_ref(), &[]).await;
    let keys = vec![all[0].key.clone()];
    let yard = PageAddress::new(PAGE, "");
    assert_eq!(
        source.page_rows(&yard, "", &keys).await.unwrap(),
        Some(vec![all[0].clone()]),
        "the yard's own table"
    );
    assert_eq!(
        source.page_rows(&yard, "steps", &keys).await.unwrap(),
        None,
        "a table the yard does not hold"
    );
}

/// #2773: a view with two tables that name no `id` fails the read, naming
/// the adapter and the fault: a read of one table's rows could not say
/// which it is of.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_view_whose_tables_do_not_name_themselves_apart_fails_its_read() {
    let source = yard(&knobas_wasm_host::load_fixture(), at_noon());
    let error = source
        .page_view(&PageAddress::new(PAGE, "two-unnamed-tables"))
        .await
        .expect_err("refused");
    let said = error.to_string();
    assert!(
        said.contains("wasm-fixture adapter")
            && said.contains("two tables name no `id`: every table of a view but one names itself"),
        "{said}"
    );
}

/// A component built against 1.8.0 or earlier has no `page-views` export,
/// still loads, and answers the default: no page.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_older_component_answers_no_page() {
    for (path, version) in [
        (knobas_wasm_host::fixture_component_v1_8(), "1.8.0"),
        (knobas_wasm_host::fixture_component_v1_0(), "1.0.0"),
    ] {
        let adapter = WasmAdapter::load(&path).unwrap_or_else(|e| panic!("{version} loads: {e}"));
        let config = if version == "1.8.0" {
            at_noon()
        } else {
            json!({})
        };
        let source = yard(&adapter, config);
        assert_eq!(
            source
                .page_view(&PageAddress::new(PAGE, ""))
                .await
                .unwrap_or_else(|e| panic!("{version}: {e}")),
            None,
            "{version}"
        );
        // Nor rows by key (#2766): the shell keeps such a row muted, as last answered.
        assert_eq!(
            source
                .page_rows(&PageAddress::new(PAGE, ""), "", &["reefer-1".to_owned()])
                .await
                .unwrap_or_else(|e| panic!("{version}: {e}")),
            None,
            "{version}"
        );
    }
}
