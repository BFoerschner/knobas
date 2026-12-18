//! A custom role's page across the WIT boundary (spec #2719, #2725): a
//! constant in the descriptor, read from a component built against 1.9.0 and
//! dropped from an older one, which has no page; and the view of an
//! address (#2726), a read the 1.9.0 component answers and an older one
//! answers as the default, no page.

use knobas_source::Tone;
use knobas_source::instance::SourceInstance;
use knobas_source::page::PageAddress;
use knobas_source::view::{Block, HeldValue, SourceView, VALUE_TEXT, WriteSide};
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
/// yard let them go (#2778), or the reader aborted them (#2795), and a
/// component built against 1.8.0 or earlier
/// has the declaration dropped.
#[test]
fn a_1_9_component_declares_that_its_transfers_expire_and_an_older_one_does_not() {
    let adapter = knobas_wasm_host::load_fixture();
    assert_eq!(
        expiring(&adapter),
        [(
            "transfer".to_owned(),
            vec![
                "done".to_owned(),
                "failed".to_owned(),
                "removed".to_owned(),
                "aborted".to_owned()
            ]
        )]
    );
    for (path, version) in [
        (knobas_wasm_host::fixture_component_v1_8(), "1.8.0"),
        (knobas_wasm_host::fixture_component_v1_7(), "1.7.0"),
    ] {
        let adapter = knobas_wasm_host::load_fixture_at(&path);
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
        let adapter = knobas_wasm_host::load_fixture_at(&path);
        assert_eq!(opening(&adapter), [], "{version}: its JSON declares one");
    }
}

// -- The view of an address (#2726): `page-views.page-view`.

const PAGE: &str = "wasm-fixture:survey-desk";

/// The fixture's yard built from `adapter` with `config`. The page's tests
/// share it and the helpers below (#2814).
pub(crate) fn yard(adapter: &WasmAdapter, config: serde_json::Value) -> Box<dyn Source> {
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

pub(crate) fn at_noon() -> serde_json::Value {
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

/// A row's actions are bulk-able in the 1.11.0 build (spec #2784, #2799),
/// typed as they cross; the transfer's toolbar, which copies them, is not
/// (battery clause 35). The 1.10.0 build marks none: what 1.11.0 adds stays
/// off an older world's page.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_row_s_actions_cross_bulk_able_in_1_11_and_not_before() {
    let bulk_of = |rows: &[knobas_source::table::TableRow]| -> Vec<(String, bool)> {
        rows.iter()
            .flat_map(|row| {
                row.actions
                    .iter()
                    .map(move |a| (format!("{} {}", row.key, a.label), a.bulk))
            })
            .collect()
    };
    let current = yard(&knobas_wasm_host::load_fixture(), at_noon());
    let view = current
        .page_view(&PageAddress::new(PAGE, ""))
        .await
        .expect("the read crosses")
        .expect("the fixture has the page");
    let rows = rows_of(&view);
    let marked = bulk_of(&rows);
    assert!(!marked.is_empty(), "the yard's rows carry actions");
    assert!(marked.iter().all(|(_, bulk)| *bulk), "{marked:?}");
    view.check_bulk().expect("only a row's action is bulk-able");
    let acting = rows
        .iter()
        .find(|row| !row.actions.is_empty())
        .expect("a row that acts");
    let own = current
        .page_view(&PageAddress::new(PAGE, format!("transfer/{}", acting.key)))
        .await
        .expect("the read crosses")
        .expect("the transfer has its address");
    let Block::PageHead { actions, .. } = head(&own) else {
        panic!("a head: {own:?}");
    };
    assert!(
        !actions.is_empty() && actions.iter().all(|a| !a.bulk),
        "{actions:?}"
    );

    let older = yard(
        &knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component_v1_10()),
        at_noon(),
    );
    let view = older
        .page_view(&PageAddress::new(PAGE, ""))
        .await
        .expect("the read crosses")
        .expect("the fixture has the page");
    let marked = bulk_of(&rows_of(&view));
    assert!(!marked.is_empty(), "the 1.10.0 yard's rows carry actions");
    assert!(marked.iter().all(|(_, bulk)| !*bulk), "{marked:?}");
}

/// The yard's head scoped to a lane carries *Retry all N…* in the 1.11.0
/// build (spec #2784, #2801): an action that names its items, every failed
/// transfer of that lane as an entity id, typed as it crosses, not bulk-able
/// and naming no `entity` (battery clause 39). A lane with none failed gets
/// none, and the 1.10.0 build names no items anywhere.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_lane_s_head_names_its_failed_transfers_in_1_11_and_not_before() {
    let named = |view: &SourceView| -> Vec<(String, Vec<String>)> {
        let Block::PageHead { actions, .. } = head(view) else {
            panic!("a head: {view:?}");
        };
        actions
            .iter()
            .filter(|a| !a.items.is_empty() || a.label.starts_with("Retry all"))
            .map(|a| {
                assert!(!a.bulk && a.entity.is_none(), "{a:?}");
                (a.label.clone(), a.items.clone())
            })
            .collect()
    };
    let scoped = |lane: &str| {
        let mut address = PageAddress::new(PAGE, "");
        address.state.insert("scope".into(), vec![lane.into()]);
        address
    };
    for (adapter, current) in [
        (knobas_wasm_host::load_fixture(), true),
        (
            knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component_v1_10()),
            false,
        ),
    ] {
        let source = yard(&adapter, at_noon());
        let all = source
            .page_view(&PageAddress::new(PAGE, ""))
            .await
            .expect("the read crosses")
            .expect("the fixture has the page");
        assert_eq!(named(&all), [], "the yard as a whole names none");
        let mut lanes_with_failed = 0;
        for lane in ["reefer", "feeder", "rail"] {
            let view = source
                .page_view(&scoped(lane))
                .await
                .expect("the read crosses")
                .expect("the fixture has the page");
            view.check_named_items()
                .expect("an action naming its items is no row action");
            let failed: Vec<String> = rows_of(&all)
                .iter()
                .filter(|r| r.key.starts_with(&format!("{lane}-")) && word(r, 0) == "failed")
                .map(|r| format!("yard:{}", r.key))
                .collect();
            let wanted = if current && !failed.is_empty() {
                lanes_with_failed += 1;
                vec![(format!("Retry all {}…", failed.len()), failed)]
            } else {
                vec![]
            };
            assert_eq!(named(&view), wanted, "{lane}, 1.11.0 build: {current}");
        }
        assert!(
            !current || lanes_with_failed > 0,
            "a lane holds a failed one at noon"
        );
    }
}

/// A row's action lands (#2748): the fixture keeps the write, so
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

// -- A write moves the transfer on, and its trace (#2790).

/// A yard whose clock a test moves: pinned at `now`, and moved on through
/// the kept memory, since a changed `"now"` is a changed config and starts
/// the kept memory, and the writes it holds, anew.
pub(crate) fn movable_yard(now: &str) -> Box<dyn Source> {
    yard(
        &knobas_wasm_host::load_fixture(),
        json!({ "lanes": true, "now": now, "kept_script": true }),
    )
}

/// Move `source`'s yard `secs` seconds past its pinned instant.
pub(crate) async fn ahead(source: &dyn Source, secs: i64) {
    let kept = source
        .reachable_transitions(&format!("kept:set yard-ahead {secs}"))
        .await
        .expect("the script runs");
    assert_eq!(kept, ["ok"]);
}

/// The yard's table rows at the page's first address.
pub(crate) async fn yard_rows(source: &dyn Source) -> Vec<knobas_source::table::TableRow> {
    rows_of(
        &source
            .page_view(&PageAddress::new(PAGE, ""))
            .await
            .expect("the read crosses")
            .expect("the fixture has the page"),
    )
}

fn word(row: &knobas_source::table::TableRow, at: usize) -> String {
    match &row.cells[at] {
        Some(knobas_source::view::ViewValue::State { word, .. }) => word.clone(),
        Some(knobas_source::view::ViewValue::Text { text }) => text.clone(),
        // From 1.16.0 the flow is a chip's name (#2941).
        Some(knobas_source::view::ViewValue::Chip(chip)) => chip.name.clone(),
        other => panic!("a word: {other:?}"),
    }
}

/// The first row of the yard in `state`, as the table draws it.
async fn first_in(source: &dyn Source, state: &str) -> knobas_source::table::TableRow {
    yard_rows(source)
        .await
        .into_iter()
        .find(|row| word(row, 0) == state)
        .unwrap_or_else(|| panic!("a {state} transfer"))
}

/// One trace entry as its *Timeline* draws it (#2794): `(instant, label,
/// tone, text)`.
type Drawn = (String, String, Tone, String);

/// A transfer's address with its *Trace* tab open (#2792).
fn trace_tab(key: &str) -> PageAddress {
    let mut address = PageAddress::new(PAGE, format!("transfer/{key}"));
    address.state.insert("tab".into(), vec!["trace".into()]);
    address
}

/// The *Timeline* a transfer's address answers on its *Trace* tab (#2794),
/// crossed typed, with how many entries it holds where it says.
async fn timeline_of(
    source: &dyn Source,
    key: &str,
) -> (Vec<knobas_source::view::TimelineEntry>, Option<u64>) {
    let view = source
        .page_view(&trace_tab(key))
        .await
        .expect("the read crosses")
        .expect("the fixture has the page");
    let mut timelines = view
        .every_block()
        .into_iter()
        .filter_map(|block| match block {
            Block::Timeline { entries, total, .. } => Some((entries.clone(), *total)),
            _ => None,
        });
    let one = timelines
        .next()
        .unwrap_or_else(|| panic!("a timeline: {view:?}"));
    assert!(timelines.next().is_none(), "one timeline: {view:?}");
    one
}

/// The trace a transfer's address answers on its *Trace* tab.
async fn trace_of(source: &dyn Source, key: &str) -> Vec<Drawn> {
    timeline_of(source, key)
        .await
        .0
        .into_iter()
        .map(|e| (e.at, e.label, e.tone, e.text))
        .collect()
}

async fn refreshed_state(source: &dyn Source, entity: &str) -> (String, u64, bool) {
    let knobas_source::RefreshAnswer::Item(item) = source.refresh(entity).await.expect("refreshed")
    else {
        panic!("the transfer is read back");
    };
    (
        item.payload["state"].as_str().unwrap().to_owned(),
        item.payload["step"].as_u64().unwrap(),
        !item.payload["finished"].is_null(),
    )
}

/// A transfer's trace (#2790) is derived from the clock: two reads at one
/// clock answer the same, each entry to the millisecond and after the one
/// before, a heading for each step it reached; a later clock only adds
/// entries at the end. A failed transfer's trace ends with an entry in the
/// error tone at the step it failed.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_transfer_s_trace_holds_at_one_clock_grows_as_it_moves_and_ends_where_it_failed() {
    let source = movable_yard("2026-12-01T12:00:00Z");
    let running = first_in(source.as_ref(), "running").await;
    let failed = first_in(source.as_ref(), "failed").await;

    let first = trace_of(source.as_ref(), &running.key).await;
    assert_eq!(first, trace_of(source.as_ref(), &running.key).await);
    assert!(!first.is_empty(), "a running transfer has reached a step");
    assert!(first[0].3.starts_with("Step 1 of "), "{first:?}");
    let ms = |at: &str| {
        chrono::DateTime::parse_from_rfc3339(at)
            .unwrap_or_else(|e| panic!("{at}: {e}"))
            .timestamp_millis()
    };
    assert!(
        first.iter().all(|(at, ..)| at.contains('.')),
        "to the millisecond: {first:?}"
    );

    ahead(source.as_ref(), 30).await;
    let later = trace_of(source.as_ref(), &running.key).await;
    assert!(later.len() > first.len(), "{first:?} then {later:?}");
    assert_eq!(later[..first.len()], first[..], "it only grows");
    assert!(
        later.windows(2).all(|w| ms(&w[0].0) < ms(&w[1].0)),
        "in order: {later:?}"
    );

    // A *Timeline* crosses typed (#2794): a step's start is a heading and
    // nothing else is, the trace is all of it (no `total`), and the entry
    // where it failed carries a chip of its lane, which opens the yard's
    // table scoped to the lane. (A heading's chips that open a message,
    // #2847, are the ways into a message's test.)
    let (entries, total) = timeline_of(source.as_ref(), &failed.key).await;
    assert_eq!(total, None, "a trace under the limit is whole");
    assert!(
        entries
            .iter()
            .all(|e| e.heading == e.text.starts_with("Step ")),
        "headings: {entries:?}"
    );
    let chips: Vec<_> = entries
        .iter()
        .filter(|e| e.chips.iter().any(|c| !c.state.contains_key("message")))
        .collect();
    let [failing] = chips[..] else {
        panic!("one entry has chips, where it failed: {entries:?}");
    };
    assert_eq!(failing.tone, Tone::Err);
    let chip = &failing.chips[0];
    let Some(knobas_source::view::ViewValue::Key { second: lane, .. }) = &failed.cells[1] else {
        panic!("a key with its lane: {failed:?}");
    };
    assert_eq!((Some(&chip.label), chip.path.as_str()), (lane.as_ref(), ""));
    assert_eq!(chip.state.keys().collect::<Vec<_>>(), ["scope"]);
    let stopped = trace_of(source.as_ref(), &failed.key).await;
    let (_, step, tone, what) = stopped.last().expect("a failed transfer's trace");
    assert_eq!(*tone, Tone::Err, "{stopped:?}");
    assert_eq!(*step, word(&failed, 5), "at the step it failed");
    assert!(what.contains("failed"), "{what}");
    assert!(
        stopped
            .iter()
            .any(|(_, s, _, what)| s == step && what.starts_with("Step ")),
        "the failed step has its heading: {stopped:?}"
    );

    // The 1.10.0 build answers the address with its head alone (#2787): what
    // 1.11.0 adds to a page stays off an older world's.
    let older = yard(
        &knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component_v1_10()),
        json!({ "lanes": true, "now": "2026-12-01T12:00:00Z" }),
    );
    let view = older
        .page_view(&PageAddress::new(PAGE, format!("transfer/{}", failed.key)))
        .await
        .expect("the read crosses")
        .expect("the fixture has the page");
    let blocks = &view.sections[0].blocks;
    assert!(
        matches!(blocks[..], [Block::PageHead { .. }]),
        "the head alone: {view:?}"
    );
}

/// From the 1.14.0 build on the yard runs two flows that loop (#2859): a
/// *Count*, whose steps name their pass and which stops in its third, and a
/// *Tally*, whose trace holds 527 entries, 500 of them sent with how many
/// there are. The 1.13.0 build's yard holds the same keys in the three flows
/// it always had. What their entries changed is the fixture's own tests'.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_flows_that_loop_run_in_1_14_and_not_before() {
    let config = json!({ "lanes": true, "now": "2026-12-01T12:00:00Z" });
    let flows = |rows: &[knobas_source::table::TableRow]| {
        let flows = rows.iter().map(|row| word(row, 3));
        flows.collect::<std::collections::BTreeSet<_>>()
    };
    let source = yard(&knobas_wasm_host::load_fixture(), config.clone());
    let rows = yard_rows(source.as_ref()).await;
    assert_eq!(
        flows(&rows).into_iter().collect::<Vec<_>>(),
        ["Count", "Discharge", "Load", "Restow", "Tally"]
    );
    let one = |flow: &str, state: &str| {
        let found = rows
            .iter()
            .find(|row| word(row, 3) == flow && word(row, 0) == state);
        found.expect("the yard holds one").key.clone()
    };
    let stopped = trace_of(source.as_ref(), &one("Count", "failed")).await;
    let (_, step, tone, _) = stopped.last().unwrap();
    assert_eq!((step.as_str(), *tone), ("Compare", Tone::Err));
    assert_eq!(stopped[stopped.len() - 2].3, "Step 4 of 5, pass 3");
    let (entries, total) = timeline_of(source.as_ref(), &one("Tally", "failed")).await;
    assert_eq!((entries.len(), total), (500, Some(527)));

    let older = yard(
        &knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component_v1_13()),
        config,
    );
    let before = yard_rows(older.as_ref()).await;
    assert_eq!(
        flows(&before).into_iter().collect::<Vec<_>>(),
        ["Discharge", "Load", "Restow"]
    );
    let keys = |rows: &[knobas_source::table::TableRow]| {
        rows.iter().map(|row| row.key.clone()).collect::<Vec<_>>()
    };
    assert_eq!(keys(&before), keys(&rows));
}

/// A transfer's address with its *Variables* tab open (#2862).
fn variables_tab(key: &str) -> PageAddress {
    let mut address = PageAddress::new(PAGE, format!("transfer/{key}"));
    let tab = vec!["variables".to_owned()];
    address.state.insert("tab".into(), tab);
    address
}

/// A column whose entries are not one run crosses typed (#2964): the
/// fixture's transfer that walks two paths at once hands its `Unlash` and its
/// `Lift` each as one column of two runs, the second's between the first's,
/// a write of each in the column whose runs hold it, and the block keeps
/// clause 44. Runs cross from 1.17.0: the fixture's 1.16.0 build walks no
/// two paths at once, and the same transfer hands no column with runs.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_column_of_two_paths_at_once_crosses_as_its_runs() {
    use knobas_source::view::ValueRun;
    let source = yard(&knobas_wasm_host::load_fixture(), at_noon());
    let keys = {
        let claims = source.descriptor().roles;
        let page = claims.into_iter().find_map(|claim| claim.page);
        page.expect("the fixture has the page").state_keys
    };
    let read = async |state: &[(&str, &str)]| {
        let mut address = PageAddress::new(PAGE, format!("transfer/{PAIRED_AT_NOON}"));
        for (key, value) in state {
            address
                .state
                .insert((*key).to_owned(), vec![(*value).to_owned()]);
        }
        let view = source.page_view(&address).await;
        let view = view.expect("the read crosses").expect("a view");
        assert_eq!(view.check_values_by_step(&keys), Ok(()), "{address:?}");
        let Some(Block::ValuesByStep {
            columns, writes, ..
        }) = view.sections[0].blocks.last().cloned()
        else {
            panic!("the tab ends in its values: {view:?}");
        };
        (columns, writes)
    };
    let run = |first, last| ValueRun { first, last };
    let (columns, writes) = read(&[("tab", "variables")]).await;
    let said: Vec<(Option<&str>, u64, u64, &[ValueRun])> = columns
        .iter()
        .map(|c| (c.label.as_deref(), c.first, c.last, c.runs.as_slice()))
        .collect();
    assert_eq!(
        said,
        [
            (Some("Berth"), 0, 0, &[][..]),
            (Some("Unlash"), 1, 5, &[run(1, 2), run(5, 5)][..]),
            (Some("Lift"), 3, 6, &[run(3, 4), run(6, 6)][..]),
            (Some("Stack"), 7, 8, &[][..]),
        ]
    );
    let gang = writes
        .iter()
        .find(|w| w.name == "gang")
        .expect("Unlash takes a gang");
    assert!(columns[1].holds(gang.entry) && !columns[2].holds(gang.entry));
    let crane = writes
        .iter()
        .find(|w| w.name == "crane")
        .expect("Lift takes a crane");
    assert!(columns[2].holds(crane.entry) && !columns[1].holds(crane.entry));
    // What a step called is read from its own runs: Lift's heading lies
    // between Unlash's, and Lift alone calls the lane's Restow.
    let called: Vec<usize> = columns.iter().map(|c| c.called.len()).collect();
    assert_eq!(called, [0, 0, 1, 0]);

    let older = yard(
        &knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component_v1_16()),
        at_noon(),
    );
    let view = older
        .page_view(&variables_tab(PAIRED_AT_NOON))
        .await
        .expect("the read crosses")
        .expect("a view");
    assert_eq!(view.check_values_by_step(&keys), Ok(()));
    let Some(Block::ValuesByStep { columns, .. }) = view.sections[0].blocks.last() else {
        panic!("the tab ends in its values: {view:?}");
    };
    assert!(
        !columns.is_empty()
            && columns
                .iter()
                .all(|c| c.runs.is_empty() && c.passes.iter().all(|pass| pass.runs.is_empty())),
        "a 1.16.0 build hands each column as one run: {columns:?}"
    );
}

/// The *values by step* block crosses typed from a 1.14.0 component (#2862)
/// on a transfer's *Variables* tab, and a 1.13.0 component has no such tab
/// and draws none on its address. Every transfer's keeps the block's shape
/// (clause 44), which the battery reads on the first transfer alone, and
/// these carry its cases: a *Load* its start state, a *Discharge* a local name let
/// go, the stopped *Count* a column a pass and a text cut at 64 KiB, the
/// *Tally* its newest 500 entries of 527. An `entry` in the address moves
/// where the block opens, and not where the transfer stands.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_values_by_step_block_crosses_typed_and_a_1_13_component_draws_none() {
    use knobas_source::view::{
        HeldValue, VALUE_TEXT, ValueColumn, ValueWrite, ValuesBefore, ViewWindow,
    };
    struct Values {
        columns: Vec<ValueColumn>,
        writes: Vec<ValueWrite>,
        before: Option<ValuesBefore>,
        focus: Option<u64>,
        stands: Option<u64>,
        window: Option<ViewWindow>,
    }
    let config = json!({ "lanes": true, "now": "2026-12-01T12:00:00Z" });
    let source = yard(&knobas_wasm_host::load_fixture(), config.clone());
    let rows = yard_rows(source.as_ref()).await;
    let one = |flow: &str, state: &str| {
        let found = rows
            .iter()
            .find(|row| word(row, 3) == flow && word(row, 0) == state);
        found.expect("the yard holds one").key.clone()
    };
    let keys = {
        let claims = source.descriptor().roles;
        let page = claims.into_iter().find_map(|claim| claim.page);
        page.expect("the fixture has the page").state_keys
    };
    let read_at = async |address: &PageAddress| {
        let view = source.page_view(address).await;
        let view = view.expect("the read crosses").expect("a view");
        assert_eq!(view.check_values_by_step(&keys), Ok(()), "{address:?}");
        let Some(Block::ValuesByStep {
            columns,
            writes,
            before,
            focus,
            stands,
            window,
            ..
        }) = view.sections[0].blocks.last().cloned()
        else {
            panic!("the tab ends in its values: {view:?}");
        };
        // A loop's passes as columns of their own, as the grid draws them
        // since 1.16.0 (#2946); this test is of the columns before that.
        let columns = columns.into_iter().flat_map(|column| {
            if column.passes.len() > 1 {
                column.passes
            } else {
                vec![column]
            }
        });
        Values {
            columns: columns.collect(),
            writes,
            before,
            focus,
            stands,
            window,
        }
    };
    let read = async |key: &str| read_at(&variables_tab(key)).await;
    for row in &rows {
        let view = source.page_view(&variables_tab(&row.key)).await;
        let view = view.expect("the read crosses").expect("a view");
        assert_eq!(view.check_values_by_step(&keys), Ok(()), "{}", row.key);
        assert_eq!(view.check_steps(&keys), Ok(()), "{}", row.key);
    }
    let labels = |values: &Values| -> Vec<String> {
        values
            .columns
            .iter()
            .map(|c| c.label.clone().unwrap_or_default())
            .collect()
    };

    let load = read(&one("Load", "done")).await;
    assert_eq!(labels(&load), ["Pick", "Lift", "Lash", "Seal", "Sail"]);
    let start = load.before.expect("a Load keeps what it started with");
    assert_eq!(start.label, "Start");
    assert!(start.values.iter().any(|v| v.name == "carrier"));
    assert!(load.window.is_none());

    let discharge = read(&one("Discharge", "done")).await;
    assert!(discharge.before.is_none(), "no other flow does");
    let gone: Vec<_> = discharge
        .writes
        .iter()
        .filter(|w| w.after.is_none())
        .map(|w| (w.name.as_str(), w.local.as_deref(), w.entry))
        .collect();
    assert_eq!(
        gone,
        [
            ("gang", Some("local to Unlash"), 2),
            ("crane", Some("local to Lift"), 3)
        ]
    );
    let again = discharge.writes.iter().rfind(|w| w.name == "statusIn");
    let Some(HeldValue::File { file, opens, tag }) = again.and_then(|w| w.after.clone()) else {
        panic!("a message is a loose file: {again:?}");
    };
    assert_eq!(opens.label, "statusIn · written again");
    assert_eq!(tag.as_deref(), Some("m5"));
    assert_eq!(opens.state["message"], [file.key]);
    assert_eq!(opens.state["tab"], ["messages"]);

    let stopped = read(&one("Count", "failed")).await;
    assert_eq!(labels(&stopped), ["Open", "B01", "B02", "B03"]);
    let pass = stopped.columns.last().unwrap();
    assert_eq!((pass.tone, pass.first, pass.last), (Tone::Err, 7, 10));
    assert_eq!(
        (stopped.focus, stopped.stands),
        (Some(10), Some(10)),
        "it opens where it stopped"
    );
    let mut at_three = variables_tab(&one("Count", "failed"));
    at_three.state.insert("entry".into(), vec!["3".into()]);
    let from_three = read_at(&at_three).await;
    assert_eq!(
        (from_three.focus, from_three.stands),
        (Some(3), Some(10)),
        "the address's entry is where it opens, and it stopped where it did"
    );
    let opens = pass.state.as_ref().expect("a header opens the trace");
    assert_eq!(
        (&opens["tab"][0][..], &opens["entry"][0][..]),
        ("trace", "7")
    );
    let list = stopped.writes.iter().find(|w| w.name == "packingList");
    let Some(HeldValue::Text { text, cut: true }) = list.and_then(|w| w.after.clone()) else {
        panic!("70,000 bytes are cut");
    };
    assert_eq!(text.len(), VALUE_TEXT);

    let long = read(&one("Tally", "failed")).await;
    let window = ViewWindow {
        first: 27,
        last: 526,
        total: 527,
    };
    assert_eq!((long.window, long.focus), (Some(window), Some(526)));
    assert_eq!(long.stands, Some(526));
    let mut start = variables_tab(&one("Tally", "failed"));
    start.state.insert("from".into(), vec!["0".into()]);
    let start = read_at(&start).await;
    assert_eq!(
        (start.focus, start.stands),
        (Some(499), Some(526)),
        "an earlier part opens on its newest entry, and the transfer stopped past it"
    );
    assert_eq!(long.before.expect("what it held").label, "Before entry 27");
    assert_eq!((long.columns.len(), long.columns[0].first), (125, 27));

    let older = yard(
        &knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component_v1_13()),
        config,
    );
    let address = variables_tab(&one("Load", "done"));
    let view = older.page_view(&address).await.unwrap().unwrap();
    let json = serde_json::to_string(&view).unwrap();
    assert!(!json.contains("Variables"), "{json}");
    let types = block_types(older.as_ref(), &address).await;
    assert!(!types.contains(&"values_by_step".to_owned()), "{types:?}");
}

/// *Step by step* crosses typed from the 1.16.0 build (spec #2939, #2942) on
/// a transfer's *Variables* tab: the block names its view and the key
/// `step` that holds the open step, each column its number in the whole run,
/// its kind and its instants, and the writes a step's parameters passed in
/// and handed back, some with the expression that produced them. A step
/// held in the address is read as an entry: the long *Tally* answers the
/// window that holds it. The 1.15.0 build hands none of it and draws the
/// tab as before.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn step_by_step_crosses_typed_and_a_1_15_component_draws_as_before() {
    let config = json!({ "lanes": true, "now": "2026-12-01T12:00:00Z" });
    let source = yard(&knobas_wasm_host::load_fixture(), config.clone());
    let rows = yard_rows(source.as_ref()).await;
    let one = |flow: &str, state: &str| {
        let found = rows
            .iter()
            .find(|row| word(row, 3) == flow && word(row, 0) == state);
        found.expect("the yard holds one").key.clone()
    };
    let read = async |source: &dyn Source, address: &PageAddress| {
        let view = source.page_view(address).await.unwrap().unwrap();
        match view.sections[0].blocks.last().cloned() {
            Some(block @ Block::ValuesByStep { .. }) => block,
            other => panic!("the tab ends in its values: {other:?}"),
        }
    };
    let Block::ValuesByStep {
        view,
        pick,
        columns,
        writes,
        ..
    } = read(source.as_ref(), &variables_tab(&one("Load", "done"))).await
    else {
        unreachable!()
    };
    assert_eq!(
        (view.as_deref(), pick.as_deref()),
        (Some("step_by_step"), Some("step"))
    );
    let numbers: Vec<_> = columns.iter().map(|c| c.number.as_deref()).collect();
    assert_eq!(
        numbers,
        [Some("1"), Some("2"), Some("3"), Some("4"), Some("5")]
    );
    assert_eq!(columns[1].kind.as_deref(), Some("Crane move"));
    assert_eq!(
        (columns[0].began.as_deref(), columns[0].ended.as_deref()),
        (
            Some(
                &writes
                    .iter()
                    .find(|w| w.entry == columns[0].first)
                    .unwrap()
                    .at[..]
            ),
            columns[1].began.as_deref()
        ),
        "a step ends as the next begins"
    );
    assert!(columns.iter().all(|c| c.ended.is_some()), "a done transfer");
    let params = |first: u64, side: WriteSide| -> Vec<(String, Option<String>)> {
        let of = writes.iter().filter(|w| w.side == Some(side));
        of.filter(|w| {
            (first..=columns.iter().find(|c| c.first == first).unwrap().last).contains(&w.entry)
        })
        .map(|w| (w.name.clone(), w.expression.clone()))
        .collect()
    };
    assert_eq!(
        params(columns[0].first, WriteSide::In),
        [("unit".to_owned(), Some("$container".to_owned()))]
    );
    assert_eq!(
        params(columns[0].first, WriteSide::Out),
        [],
        "the first hands nothing back"
    );
    assert_eq!(
        params(columns[1].first, WriteSide::Out),
        [("outcome".to_owned(), None)]
    );

    // A step of an older window in the address opens that window.
    let tally = one("Tally", "failed");
    let mut at_three = variables_tab(&tally);
    at_three.state.insert("step".into(), vec!["3".into()]);
    let Block::ValuesByStep {
        window, columns, ..
    } = read(source.as_ref(), &at_three).await
    else {
        unreachable!()
    };
    assert_eq!(window.map(|w| (w.first, w.last)), Some((0, 499)));
    let tally_loop = columns.last().unwrap();
    assert_eq!(
        (tally_loop.number.as_deref(), tally_loop.passes.len() > 100),
        (Some("3"), true),
        "the window cuts the tally's loop, its passes in it"
    );

    let older = yard(
        &knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component_v1_15()),
        config,
    );
    let block = read(older.as_ref(), &variables_tab(&one("Load", "done"))).await;
    let json = serde_json::to_string(&block).unwrap();
    for field in [
        "\"view\"",
        "\"pick\"",
        "\"number\"",
        "\"kind\"",
        "\"began\"",
        "\"side\"",
        "\"expression\"",
        "\"loop\"",
        "\"passes\"",
    ] {
        assert!(!json.contains(field), "{field} in {json}");
    }
}

/// *Step by step*'s panel names cross (spec #2939, #2944): a transfer's
/// two keys, and the one name it declares that holds no value before the
/// window, written by a later step than the first. A 1.15.0 component
/// names neither.
#[tokio::test]
async fn the_panel_s_keys_and_unset_name_cross_and_a_1_15_component_names_neither() {
    let config = json!({ "lanes": true, "now": "2026-12-01T12:00:00Z" });
    let source = yard(&knobas_wasm_host::load_fixture(), config.clone());
    let rows = yard_rows(source.as_ref()).await;
    let load = rows
        .iter()
        .find(|row| word(row, 3) == "Load" && word(row, 0) == "done")
        .expect("the yard holds one")
        .key
        .clone();
    let read = async |source: &dyn Source| {
        let view = source
            .page_view(&variables_tab(&load))
            .await
            .unwrap()
            .unwrap();
        match view.sections[0].blocks.last().cloned() {
            Some(block @ Block::ValuesByStep { .. }) => block,
            other => panic!("the tab ends in its values: {other:?}"),
        }
    };
    let Block::ValuesByStep {
        keys,
        unset,
        columns,
        writes,
        before,
        ..
    } = read(source.as_ref()).await
    else {
        unreachable!()
    };
    assert_eq!(keys, ["carrier", "container"]);
    let [name] = &unset[..] else {
        panic!("one name not set yet: {unset:?}")
    };
    let held = before
        .iter()
        .flat_map(|b| &b.values)
        .any(|v| &v.name == name);
    assert!(!held, "{name} held no value before the first step");
    let set = writes
        .iter()
        .find(|w| &w.name == name)
        .expect("a later step sets it");
    assert!(
        set.side.is_none() && set.local.is_none() && set.entry > columns[0].last,
        "the item's own, set after the first step: {set:?}"
    );

    let older = yard(
        &knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component_v1_15()),
        config,
    );
    let json = serde_json::to_string(&read(older.as_ref()).await).unwrap();
    for field in ["\"keys\"", "\"unset\""] {
        assert!(!json.contains(field), "{field} in {json}");
    }
}

/// What a step called and its lines cross (spec #2939, #2945): a failed
/// transfer's failed step carries its error line in `err`, naming its lane
/// and the step in a chip on the page's keys; a rail transfer's `Lift` calls the
/// lane's `Restow`, which the yard no longer runs, so the call is gone and
/// leads nowhere. A 1.15.0 component hands neither.
#[tokio::test]
async fn what_a_step_called_and_its_lines_cross_and_a_1_15_component_hands_neither() {
    let config = json!({ "lanes": true, "now": "2026-12-01T12:00:00Z" });
    let source = yard(&knobas_wasm_host::load_fixture(), config.clone());
    let rows = yard_rows(source.as_ref()).await;
    let columns = async |source: &dyn Source, key: &str| {
        let view = source
            .page_view(&variables_tab(key))
            .await
            .unwrap()
            .unwrap();
        match view.sections[0].blocks.last().cloned() {
            Some(Block::ValuesByStep { columns, .. }) => columns,
            other => panic!("the tab ends in its values: {other:?}"),
        }
    };
    let failed = rows
        .iter()
        .find(|row| {
            word(row, 0) == "failed"
                && ["Load", "Discharge", "Restow"].contains(&word(row, 3).as_str())
        })
        .expect("the yard holds a failed transfer")
        .key
        .clone();
    let steps = columns(source.as_ref(), &failed).await;
    let stopped = steps
        .iter()
        .find(|c| !c.lines.is_empty())
        .expect("a step with a line");
    let line = &stopped.lines[0];
    assert_eq!(
        (stopped.tone, line.tone),
        (Tone::Err, Tone::Err),
        "{stopped:?}"
    );
    assert!(line.text.contains("failed"), "{line:?}");
    let chip = &line.chips[0];
    assert_eq!(
        (chip.name.as_str(), chip.gone, chip.path.as_deref()),
        (
            stopped.label.as_deref().unwrap_or_default(),
            false,
            Some("")
        ),
        "the lane and the step it stopped at: {chip:?}"
    );
    assert_eq!(
        chip.state.keys().collect::<Vec<_>>(),
        ["scope"],
        "on the page's keys"
    );

    let rail = rows
        .iter()
        .find(|row| {
            row.key.starts_with("rail-")
                && ["Load", "Discharge"].contains(&word(row, 3).as_str())
                && word(row, 0) == "done"
        })
        .expect("the yard holds a done rail transfer that lifts")
        .key
        .clone();
    let steps = columns(source.as_ref(), &rail).await;
    let lift = steps
        .iter()
        .find(|c| c.label.as_deref() == Some("Lift"))
        .expect("a Lift");
    assert_eq!(lift.called.len(), 1);
    let call = &lift.called[0];
    assert_eq!(
        (
            call.name.as_str(),
            call.gone,
            call.path.as_deref(),
            call.state.len()
        ),
        ("Restow", true, None, 0)
    );
    assert!(
        steps
            .iter()
            .filter(|c| c.label.as_deref() != Some("Lift"))
            .all(|c| c.called.is_empty())
    );

    let older = yard(
        &knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component_v1_15()),
        config,
    );
    for key in [&failed, &rail] {
        let view = older.page_view(&variables_tab(key)).await.unwrap().unwrap();
        let json = serde_json::to_string(&view).unwrap();
        for field in ["\"called\"", "\"lines\""] {
            assert!(!json.contains(field), "{field} in {json}");
        }
    }
}

/// A loop's passes cross nested under its column (spec #2939, #2946): a
/// count's twelve bays under one row that says what it runs over, a load's
/// `Lash` a loop of one pass and its `Seal` one that found nothing, and the
/// long tally's loop cut at the newest window. A 1.15.0 component draws
/// every pass as a column of its own, as before.
#[tokio::test]
async fn a_loop_s_passes_cross_nested_and_a_1_15_component_draws_them_flat() {
    let config = json!({ "lanes": true, "now": "2026-12-01T12:00:00Z" });
    let source = yard(&knobas_wasm_host::load_fixture(), config.clone());
    let rows = yard_rows(source.as_ref()).await;
    let one = |flow: &str, state: &str| {
        let found = rows
            .iter()
            .find(|row| word(row, 3) == flow && word(row, 0) == state);
        found.expect("the yard holds one").key.clone()
    };
    let columns = async |source: &dyn Source, key: &str| {
        let view = source
            .page_view(&variables_tab(key))
            .await
            .unwrap()
            .unwrap();
        match view.sections[0].blocks.last().cloned() {
            Some(Block::ValuesByStep {
                columns,
                window,
                writes,
                ..
            }) => (columns, window, writes),
            other => panic!("the tab ends in its values: {other:?}"),
        }
    };
    let said =
        |columns: &[knobas_source::view::ValueColumn]| -> Vec<(String, Option<String>, usize)> {
            columns
                .iter()
                .map(|c| {
                    (
                        c.label.clone().unwrap_or_default(),
                        c.looped.clone(),
                        c.passes.len(),
                    )
                })
                .collect()
        };

    let (count, _, writes) = columns(source.as_ref(), &one("Count", "done")).await;
    assert_eq!(
        said(&count),
        [
            ("Open".to_owned(), None, 0),
            (
                "Count bays".to_owned(),
                Some("once for each bay of the lane".to_owned()),
                12
            ),
            ("Close".to_owned(), None, 0),
        ]
    );
    let bays = &count[1];
    let labels: Vec<_> = bays
        .passes
        .iter()
        .map(|p| p.label.as_deref().unwrap_or_default())
        .collect();
    assert_eq!(labels[..3], ["B01", "B02", "B03"]);
    assert_eq!(
        (bays.first, bays.last),
        (bays.passes[0].first - 1, bays.passes[11].last + 1),
        "the loop covers its passes, and owns the entry before them and the one after (#2947)"
    );
    // What the loop keeps (#2947): a list, the entry it stands at and its
    // counter, its list set up at its own first entry and its counter
    // counted at its own last.
    assert_eq!(bays.keeps, ["bays", "bay", "index"]);
    let text = |write: &knobas_source::view::ValueWrite| match &write.after {
        Some(knobas_source::view::HeldValue::Text { text, .. }) => text.clone(),
        other => panic!("a text: {other:?}"),
    };
    let at = |entry: u64| -> Vec<(String, String)> {
        let here = writes
            .iter()
            .filter(|w| w.entry == entry && w.side.is_none());
        here.filter(|w| {
            bays.keeps
                .iter()
                .any(|k| w.name == *k || w.name.starts_with(&format!("{k}[")))
        })
        .map(|w| (w.name.clone(), text(w)))
        .collect()
    };
    let head = at(bays.first);
    assert_eq!(
        head.len(),
        13,
        "twelve entries of the list, and the bay: {head:?}"
    );
    assert_eq!(
        (&head[0], &head[11], head.last().unwrap()),
        (
            &("bays[0]".to_owned(), "B01".to_owned()),
            &("bays[11]".to_owned(), "B12".to_owned()),
            &("bay".to_owned(), "B01".to_owned())
        )
    );
    assert_eq!(
        at(bays.passes[5].first),
        [
            ("index".to_owned(), "5".to_owned()),
            ("bay".to_owned(), "B06".to_owned())
        ]
    );
    assert_eq!(at(bays.last), [("index".to_owned(), "12".to_owned())]);
    assert_eq!(
        (
            bays.number.as_deref(),
            bays.kind.as_deref(),
            count[2].number.as_deref()
        ),
        (Some("2"), Some("Subflow"), Some("3")),
        "a loop is one step of the run"
    );
    assert!(
        bays.began < bays.passes[0].began && bays.passes[11].ended < bays.ended,
        "a loop runs from its own first entry to its own last (#2947)"
    );
    assert!(
        bays.passes
            .iter()
            .all(|p| p.number.is_none() && p.began.is_some()),
        "a pass has its times and no number"
    );

    let (load, ..) = columns(source.as_ref(), &one("Load", "done")).await;
    let lash = load
        .iter()
        .find(|c| c.label.as_deref() == Some("Lash"))
        .expect("a load lashes");
    assert_eq!(
        (
            lash.looped.as_deref(),
            lash.passes.len(),
            (lash.passes[0].first, lash.passes[0].last)
        ),
        (
            Some("once for each lashing gang"),
            1,
            (lash.first, lash.last)
        ),
        "a loop that ran once"
    );
    let seal = load
        .iter()
        .find(|c| c.label.as_deref() == Some("Seal"))
        .expect("a load seals");
    assert_eq!(
        (seal.looped.as_deref(), seal.passes.len()),
        (Some("once for each customs hold"), 0),
        "a loop that found nothing"
    );

    let (tally, window, _) = columns(source.as_ref(), &one("Tally", "failed")).await;
    let window = window.expect("the long tally is a window");
    let boxes = tally.last().expect("the tally ends in its loop");
    assert_eq!(
        (
            boxes.first,
            boxes.passes[0].first,
            boxes.passes.last().unwrap().last
        ),
        (window.first, window.first, window.last),
        "the newest window cuts the loop at its start"
    );

    let older = yard(
        &knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component_v1_15()),
        config,
    );
    let (flat, ..) = columns(older.as_ref(), &one("Count", "done")).await;
    assert_eq!(flat.len(), 14, "Open, twelve bays and Close");
    assert!(
        flat.iter()
            .all(|c| c.looped.is_none() && c.passes.is_empty())
    );
}

/// Every tab of every transfer of `source`'s yard, where its first step
/// leads, and every tab of the window before where a trace names one
/// (`earlier`): the addresses the battery, which opens each kind's first item
/// alone, does not reach (#2867).
async fn every_transfer_s_tabs(source: &dyn Source) -> Vec<(PageAddress, SourceView)> {
    let read = async |address: &PageAddress| {
        let view = source.page_view(address).await;
        view.expect("the read crosses")
            .unwrap_or_else(|| panic!("a view of {address:?}"))
    };
    let mut all = Vec::new();
    for row in yard_rows(source).await {
        let first = PageAddress::new(PAGE, format!("transfer/{}", row.key));
        let view = read(&first).await;
        let Block::PageHead { tabs, .. } = head(&view) else {
            panic!("a page head first: {view:?}");
        };
        let set = tabs.iter().filter_map(|tab| {
            let value = tab.value.clone()?;
            let mut address = first.clone();
            address.state.insert(tab.key.clone(), vec![value]);
            Some(address)
        });
        let mut tabs: Vec<PageAddress> = set.collect();
        let mut next = tabs.clone();
        tabs.push(first.clone());
        if let Some(Block::Steps { steps, .. }) = view.sections[0].blocks.get(1) {
            let mut address = first.clone();
            address.state = steps[0].state.clone().expect("a step opens its entry");
            next.push(address);
        }
        all.push((first, view));
        let mut opened = std::collections::BTreeSet::new();
        while let Some(address) = next.pop() {
            let view = read(&address).await;
            for block in view.every_block() {
                if let Block::Timeline {
                    earlier: Some(earlier),
                    ..
                } = block
                {
                    // A press on a tab there keeps the rest of the state.
                    for tab in &tabs {
                        let mut before = tab.clone();
                        let kept = earlier.state.iter().filter(|(key, _)| *key != "tab");
                        before
                            .state
                            .extend(kept.map(|(key, values)| (key.clone(), values.clone())));
                        if opened.insert(before.state.clone()) {
                            next.push(before);
                        }
                    }
                }
            }
            all.push((address, view));
        }
    }
    all
}

/// The fixture keeps the clause of every block it draws, on every tab of
/// every transfer and not only on the first one's, which is all the battery
/// opens (#2867). `docs/adapters/pages.md` (*What knobas checks*) tells an
/// author to hold their own page so. The cases its clauses are there for are
/// counted: were one gone from the yard, its clause would pass over nothing.
/// And the blocks of one view drawn from the trace all name the same window, or
/// none does, which no clause compares.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_tab_of_every_transfer_keeps_its_blocks_clauses() {
    let source = yard(&knobas_wasm_host::load_fixture(), at_noon());
    let descriptor = source.descriptor();
    let kinds: Vec<&str> = descriptor
        .entity_kinds
        .iter()
        .map(|k| k.id.as_str())
        .collect();
    let claims = descriptor.roles.iter();
    let page = claims.filter_map(|claim| claim.page.as_ref()).next();
    let keys = page.expect("the fixture has the page").state_keys.clone();
    let cut = |value: &Option<HeldValue>| matches!(value, Some(HeldValue::Text { cut: true, .. }));
    let mut cases = std::collections::BTreeSet::new();
    for (address, view) in every_transfer_s_tabs(source.as_ref()).await {
        for held in [
            view.check_tables(),
            view.check_bulk(),
            view.check_steps(&keys),
            view.check_problems(),
            view.check_problem_links(&keys),
            view.check_timelines(&keys),
            view.check_named_items(),
            view.check_search_fields(&keys),
            view.check_file_lists(&keys),
            view.check_loose_items(&kinds),
            view.check_values_by_step(&keys),
            view.check_pictures(&keys),
            view.check_table_cells(&keys),
            view.check_page_parts(&keys),
        ] {
            assert_eq!(held, Ok(()), "{address:?}");
        }
        let mut windows = std::collections::BTreeSet::new();
        for block in view.every_block() {
            let mut case = |there: bool, name: &'static str| {
                if there {
                    cases.insert(name);
                }
            };
            match block {
                Block::Steps { steps, window } => {
                    case(
                        steps.iter().any(|s| !s.passes.is_empty()),
                        "a step's passes",
                    );
                    case(window.is_some(), "a steps bar's window");
                    windows.insert(window.map(|w| (w.first, w.last, w.total)));
                }
                Block::Timeline {
                    entries,
                    start,
                    earlier,
                    later,
                    focus,
                    total,
                    ..
                } => {
                    let end = |start: u64| (start + entries.len() as u64).saturating_sub(1);
                    // One that says no start is the first entries of the
                    // whole, as *Overview*'s log (#2972), and names no window.
                    if start.is_some() {
                        windows.insert(start.zip(*total).map(|(s, of)| (s, end(s), of)));
                    }
                    case(focus.is_some(), "a timeline's focus");
                    case(start.is_some(), "a timeline's start");
                    case(earlier.is_some(), "an earlier link");
                    case(later.is_some(), "a later link");
                    let mut changes = entries.iter().flat_map(|entry| &entry.changes);
                    case(
                        changes.any(|c| c.local.is_some() && c.after.is_none()),
                        "a local change gone",
                    );
                }
                Block::FileList { window, .. } => {
                    case(window.is_some(), "a file list's window");
                    windows.insert(window.map(|w| (w.first, w.last, w.total)));
                }
                Block::ValuesByStep {
                    columns,
                    writes,
                    before,
                    window,
                    keys,
                    unset,
                    ..
                } => {
                    // A loop's nested passes (#2946): several, one, none,
                    // and one the window cuts.
                    let loops = || columns.iter().filter(|c| c.looped.is_some());
                    case(
                        loops().any(|c| c.passes.len() > 1),
                        "a loop of several passes",
                    );
                    case(loops().any(|c| c.passes.len() == 1), "a loop of one pass");
                    case(
                        loops().any(|c| c.passes.is_empty()),
                        "a loop that found nothing",
                    );
                    case(
                        loops().any(|c| window.is_some_and(|w| w.first > 0 && c.first == w.first)),
                        "a loop the window cuts",
                    );
                    // What a loop keeps (#2947): a list among its names.
                    case(
                        loops().any(|c| {
                            let list = |k: &String| {
                                writes.iter().any(|w| w.name.starts_with(&format!("{k}[")))
                            };
                            c.keeps.len() > 1 && c.keeps.iter().any(list)
                        }),
                        "a loop that keeps names, a list among them",
                    );
                    let side = |side| writes.iter().any(|w| w.side == Some(side));
                    case(side(WriteSide::In), "a parameter passed in");
                    case(side(WriteSide::Out), "a parameter that came back");
                    case(
                        writes.iter().any(|w| w.expression.is_some()),
                        "an expression",
                    );
                    case(writes.iter().any(|w| cut(&w.after)), "a value cut");
                    case(before.is_some(), "values before the first column");
                    case(window.is_some(), "the values' window");
                    // *Step by step*'s panel (#2944) and what a step called
                    // and its lines (#2945), on a step or a pass.
                    case(!keys.is_empty(), "the item's keys");
                    case(!unset.is_empty(), "a name not set yet");
                    let steps = || columns.iter().chain(columns.iter().flat_map(|c| &c.passes));
                    let lined = |tone| {
                        steps().any(|c| {
                            c.lines
                                .iter()
                                .any(|l| l.tone == tone && !l.chips.is_empty())
                        })
                    };
                    case(lined(Tone::Err), "an error line with a chip");
                    case(
                        steps().any(|c| c.lines.iter().any(|l| l.tone == Tone::Warn)),
                        "a warning line",
                    );
                    case(
                        steps().any(|c| c.called.iter().any(|chip| chip.gone)),
                        "a call that is gone",
                    );
                    case(
                        steps().any(|c| c.called.iter().any(|chip| !chip.gone)),
                        "a call",
                    );
                    windows.insert(window.map(|w| (w.first, w.last, w.total)));
                }
                Block::Picture { marks, .. } => {
                    case(marks.is_empty(), "a picture without marks");
                    case(marks.iter().any(|m| m.count.is_some()), "a mark's count");
                }
                _ => {}
            }
        }
        assert!(windows.len() <= 1, "{address:?} names {windows:?}");
    }
    assert_eq!(
        Vec::from_iter(cases),
        [
            "a call",
            "a call that is gone",
            "a file list's window",
            "a later link",
            "a local change gone",
            "a loop of one pass",
            "a loop of several passes",
            "a loop that found nothing",
            "a loop that keeps names, a list among them",
            "a loop the window cuts",
            "a mark's count",
            "a name not set yet",
            "a parameter passed in",
            "a parameter that came back",
            "a picture without marks",
            "a step's passes",
            "a steps bar's window",
            "a timeline's focus",
            "a timeline's start",
            "a value cut",
            "a warning line",
            "an earlier link",
            "an error line with a chip",
            "an expression",
            "the item's keys",
            "the values' window",
            "values before the first column",
        ]
    );
}

/// The yard's own addresses, outside its transfers: the yard, every row of
/// its rail (the *Lanes* group and each lane), and every tab each one's head
/// offers there, with what each draws (#2871).
async fn the_yard_s_own_tabs(source: &dyn Source) -> Vec<(PageAddress, SourceView)> {
    let read = async |address: &PageAddress| {
        let view = source.page_view(address).await;
        view.expect("the read crosses")
            .unwrap_or_else(|| panic!("a view of {address:?}"))
    };
    let rail = source.page_rail(PAGE).await.expect("the read crosses");
    let rail = rail.expect("the fixture has a rail");
    let mut firsts = vec![PageAddress::new(PAGE, "")];
    let mut rows: Vec<&knobas_source::page::RailRow> = rail.rows.iter().collect();
    while let Some(row) = rows.pop() {
        let mut address = PageAddress::new(PAGE, row.path.clone());
        address.state = row.state.clone();
        firsts.push(address);
        rows.extend(&row.rows);
    }
    let mut all: Vec<(PageAddress, SourceView)> = Vec::new();
    for first in firsts {
        let view = read(&first).await;
        let mut addresses = vec![first.clone()];
        if let Block::PageHead { tabs, .. } = head(&view) {
            for tab in tabs {
                let Some(value) = &tab.value else { continue };
                let mut address = first.clone();
                address.state.insert(tab.key.clone(), vec![value.clone()]);
                addresses.push(address);
            }
        }
        for address in addresses {
            if all.iter().all(|(seen, _)| *seen != address) {
                let view = read(&address).await;
                all.push((address, view));
            }
        }
    }
    all
}

/// The rail transfer of the yard at noon whose `Unlash` and `Lift` run at
/// once from the fixture's 1.17.0 build on (#2964): the one numbered 17 of
/// twenty.
const PAIRED_AT_NOON: &str = "rail-19956957";

/// The fixture built against the frozen 1.14.0 world draws its page as the
/// current build does (#2871): the same rail, and the same view on every
/// address of the yard and every tab of every transfer, but for what 1.15.0
/// adds. That is a lane's *Settings* tab with its form (#2872), in the
/// current build alone, so the comparison leaves the tab out of each lane's
/// head and its addresses out of the list;
/// `a_lane_s_form_crosses_typed_and_a_1_14_component_draws_none` holds that
/// the 1.14.0 build draws none of it. Nor is what 1.16.0 adds to a values by
/// step block (spec #2939, #2942) compared ([`before_1_16`]);
/// `step_by_step_crosses_typed_and_a_1_15_component_draws_as_before` holds it.
/// Nor is a transfer's *Changes* tab (#2948), in the current build alone: the
/// comparison leaves it out of each transfer's head and its addresses out of
/// the list, as it does a lane's *Settings*.
/// Nor is a waiting transfer's *Recover with changes…* link (#2882), in the
/// current build alone ([`without_recovery_links`]);
/// `recover_with_changes::a_1_15_component_declares_no_direct_only_action`
/// holds that an older build draws none.
/// Nor is the transfer that walks two paths at once (#2964,
/// [`PAIRED_AT_NOON`]), in the current build alone: its trace says what each
/// of the two did in turn, so every tab of it differs, and the comparison
/// leaves its addresses out of both lists;
/// `every_tab_of_every_transfer_keeps_its_blocks_clauses` reads them.
/// Nor are a values by step block's `earlier` and `later` (#2959), from the
/// 1.17.0 build on ([`without_window_links`]);
/// `a_long_trace_s_values_lead_between_windows_and_a_1_16_component_hands_no_link`
/// holds that an older build hands neither.
/// Nor is what the 1.17.0 build adds for a list narrowed as the reader types
/// (#2974, [`without_narrowing`]);
/// `the_yard_s_list_narrows_as_the_reader_types_from_1_17` holds that the
/// 1.16.0 build hands none of it.
/// Nor is what a rail count says can be read (#3020), from the 1.21.0 build
/// on; `page_draws::the_failed_counts_name_what_can_be_read_and_an_older_component_s_do_not`
/// holds that an older build's is dropped.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_1_14_build_draws_the_page_as_the_current_one_does() {
    let current = yard(&knobas_wasm_host::load_fixture(), at_noon());
    let older = yard(
        &knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component_v1_14()),
        at_noon(),
    );
    let rail = async |source: &dyn Source| {
        let mut rail = source.page_rail(PAGE).await.expect("the read crosses");
        for count in rail.iter_mut().flat_map(|rail| rail.every_count_mut()) {
            count.unread = None;
        }
        rail
    };
    assert_eq!(rail(older.as_ref()).await, rail(current.as_ref()).await);
    let mut now = the_yard_s_own_tabs(current.as_ref()).await;
    let mut then = the_yard_s_own_tabs(older.as_ref()).await;
    assert!(
        now.iter().any(|(a, _)| a.state.contains_key("scope")),
        "a lane among the yard's addresses: {:?}",
        now.iter().map(|(a, _)| a).collect::<Vec<_>>()
    );
    let settings = |address: &PageAddress| {
        address.state.get("tab").map(Vec::as_slice) == Some(&["settings".to_owned()])
    };
    let lanes = now.iter().filter(|(a, _)| settings(a)).count();
    assert_eq!(lanes, 3, "a Settings tab on each lane");
    now.retain(|(address, _)| !settings(address));
    for (_, view) in &mut now {
        if let Block::PageHead { tabs, .. } = &mut view.sections[0].blocks[0] {
            tabs.retain(|tab| tab.name != "Settings");
        }
    }
    now.extend(every_transfer_s_tabs(current.as_ref()).await);
    then.extend(every_transfer_s_tabs(older.as_ref()).await);
    let paired = |address: &PageAddress| address.path == format!("transfer/{PAIRED_AT_NOON}");
    assert!(
        now.iter().any(|(a, _)| paired(a)),
        "the yard holds {PAIRED_AT_NOON} at noon"
    );
    now.retain(|(address, _)| !paired(address));
    then.retain(|(address, _)| !paired(address));
    let changes = |address: &PageAddress| {
        address.state.get("tab").map(Vec::as_slice) == Some(&["changes".to_owned()])
    };
    now.retain(|(address, _)| !changes(address));
    let mut ways_in: Vec<PageAddress> = Vec::new();
    for (address, view) in &mut now {
        if let Block::PageHead { tabs, .. } = &mut view.sections[0].blocks[0] {
            tabs.retain(|tab| tab.name != "Changes");
        }
        as_before_1_16(view);
        before_1_16(view);
        without_dialogs(view);
        without_recovery_links(view);
        without_window_links(view);
        without_narrowing(view);
        without_call_trees(view);
        without_state_below(view);
        // An *Overview* the 1.17.0 build draws as its way in (#2972).
        if as_before_1_17(view) {
            ways_in.push(address.clone());
        }
        without_a_failed_problem(view);
        without_value_dialog(view);
    }
    assert!(!ways_in.is_empty(), "a way in among the transfers' tabs");
    assert!(now.len() > 20, "the yard's tabs: {}", now.len());
    for (address, view) in &mut then {
        without_manifest(view);
        without_a_failed_problem(view);
        if ways_in.contains(address) {
            without_facts_and_messages(view);
        }
    }
    let addresses = |all: &[(PageAddress, SourceView)]| -> Vec<PageAddress> {
        all.iter().map(|(address, _)| address.clone()).collect()
    };
    assert_eq!(addresses(&then), addresses(&now));
    for ((address, view), (_, before)) in now.iter().zip(&then) {
        assert_eq!(before, view, "{address:?}");
    }
}

/// `view` without what the 1.17.0 build adds for the value dialog (#2973):
/// a held file's `tag` and `values_by_step`'s `open` key.
fn without_value_dialog(view: &mut SourceView) {
    fn clear(value: &mut knobas_source::view::HeldValue) {
        if let knobas_source::view::HeldValue::File { tag, .. } = value {
            *tag = None;
        }
    }
    view.each_block_mut(|block| match block {
        Block::ValuesByStep {
            open,
            before,
            writes,
            ..
        } => {
            *open = None;
            if let Some(before) = before {
                for held in &mut before.values {
                    clear(&mut held.value);
                }
            }
            for write in writes {
                if let Some(v) = &mut write.before {
                    clear(v);
                }
                if let Some(v) = &mut write.after {
                    clear(v);
                }
            }
        }
        Block::Timeline { entries, .. } => {
            for entry in entries {
                for change in &mut entry.changes {
                    if let Some(v) = &mut change.before {
                        clear(v);
                    }
                    if let Some(v) = &mut change.after {
                        clear(v);
                    }
                }
            }
        }
        _ => {}
    });
}

/// `view` without what the 1.17.0 build adds for a list narrowed as the
/// reader types (#2974): the columns' `searched`, the table's `total`, the
/// search's `ask`, and its note back to the words of a search whose field
/// stands before it. The yard's *Seal and gang* pairs column stands in
/// *Manifest*'s place, so both sides go without that column
/// ([`without_manifest`]); [`as_before_1_16`] draws the widths as before.
fn without_narrowing(view: &mut SourceView) {
    use knobas_source::table::ColumnKind;
    view.each_block_mut(|block| match block {
        Block::Table {
            columns,
            rows,
            total,
            ..
        } => {
            *total = None;
            if let Some(at) = columns.iter().position(|c| c.kind == ColumnKind::Pairs) {
                without_column(columns, rows, at);
            }
            columns
                .iter_mut()
                .for_each(|column| column.searched = false);
        }
        Block::Filters {
            search: Some(search),
            note,
            ..
        } => {
            if search.ask.take().is_some() {
                *note = Some("The search matches a part of the field chosen before it.".into());
            }
        }
        _ => {}
    });
}

/// The table's column `at` and every row's cell there taken out.
fn without_column(
    columns: &mut Vec<knobas_source::table::TableColumn>,
    rows: &mut [knobas_source::table::TableRow],
    at: usize,
) {
    columns.remove(at);
    for row in rows.iter_mut() {
        if at < row.cells.len() {
            row.cells.remove(at);
        }
    }
}

/// `view`, a build's before 1.17.0, without the yard's *Manifest* column
/// (#2974), whose place the 1.17.0 build's *Seal and gang* takes.
fn without_manifest(view: &mut SourceView) {
    view.each_block_mut(|block| {
        if let Block::Table { columns, rows, .. } = block
            && let Some(at) = columns.iter().position(|c| c.label == "Manifest")
        {
            without_column(columns, rows, at);
        }
    });
}

/// `view` without its call tree (#2982), which only the 1.17.0 build draws.
fn without_call_trees(view: &mut SourceView) {
    for section in &mut view.sections {
        section
            .blocks
            .retain(|block| !matches!(block, Block::CallTree { .. }));
    }
}

/// `view` without `below` on table `state` cells (#3041), which only the
/// 1.19.0 build sends.
fn without_state_below(view: &mut SourceView) {
    view.each_block_mut(|block| {
        if let Block::Table { rows, .. } = block {
            for row in rows {
                for cell in &mut row.cells {
                    if let Some(knobas_source::view::ViewValue::State { below, .. }) = cell {
                        *below = None;
                    }
                }
            }
        }
    });
}

/// `view` as an *Overview* was before the way in (#2972), which only the
/// 1.17.0 build hands: no keys in its head, and in place of its lead or
/// problem, links and panels, the problem alone. The way in holds no facts
/// and no messages, which an older build's *Overview* draws after the
/// problem ([`without_facts_and_messages`] leaves them out there). The
/// model's dialog is the upright picture from 1.17.0 on, which
/// [`without_dialogs`] leaves out of the comparison, and a failed
/// transfer's problem is headed otherwise ([`without_a_failed_problem`]).
/// `a_transfer_s_overview_is_its_way_in` reads the way in itself. Returns
/// whether `view` held a way in.
fn as_before_1_17(view: &mut SourceView) -> bool {
    let blocks = &mut view.sections[0].blocks;
    if let Some(Block::PageHead { keys, .. }) = blocks.first_mut() {
        keys.clear();
    }
    let Some(links) = blocks.iter().position(|b| matches!(b, Block::Links { .. })) else {
        return false;
    };
    let way_in = blocks.split_off(links - 1);
    blocks.extend(
        way_in
            .into_iter()
            .next()
            .filter(|b| matches!(b, Block::Problem { .. })),
    );
    true
}

/// `view`, an older build's *Overview*, without the facts and the short list
/// of messages its problem is followed by, which the way in (#2972) draws
/// none of.
fn without_facts_and_messages(view: &mut SourceView) {
    view.sections[0]
        .blocks
        .retain(|b| !matches!(b, Block::Facts { .. } | Block::FileList { .. }));
}

/// `view` without a failed transfer's problem, which from 1.17.0 on its
/// *Overview* heads by the step that failed and hands with no action and no
/// link (#2972): its *Retry…* stands in the head's toolbar, its links among
/// the ways in. `a_stopped_transfer_s_overview_opens_with_its_problem_then_its_facts`
/// reads both shapes.
fn without_a_failed_problem(view: &mut SourceView) {
    let failed = matches!(view.sections[0].blocks.first(),
        Some(Block::PageHead { chip: Some(chip), .. }) if chip == "failed");
    if failed {
        view.sections[0]
            .blocks
            .retain(|block| !matches!(block, Block::Problem { .. }));
    }
}

/// `view` without a values by step block's `earlier` and `later` (#2959),
/// which only the 1.17.0 build hands.
fn without_window_links(view: &mut SourceView) {
    view.each_block_mut(|block| {
        if let Block::ValuesByStep { earlier, later, .. } = block {
            (*earlier, *later) = (None, None);
        }
    });
}

/// `view` without the *Problem* block's *Recover with changes…* link
/// (#2882), which only the 1.16.0 build draws.
fn without_recovery_links(view: &mut SourceView) {
    for section in &mut view.sections {
        for block in &mut section.blocks {
            block.each_block_mut(&mut |block| {
                if let Block::Problem { links, .. } = block {
                    links.retain(|link| link.label != "Recover with changes…");
                }
            });
        }
    }
}

/// `view` as a build before 1.16.0 draws it (spec #2939, #2941): the yard's
/// chip back to the *Flow* text it stands for, its span back to the
/// *Started* instant it starts at, and the columns drawn narrower for them
/// as wide as they were.
fn as_before_1_16(view: &mut SourceView) {
    use knobas_source::table::{ColumnKind, Size, TableColumn};
    use knobas_source::view::ViewValue;
    for section in &mut view.sections {
        for block in &mut section.blocks {
            block.each_block_mut(&mut |block| {
                let Block::Table { columns, rows, .. } = block else {
                    return;
                };
                if !columns.iter().any(|c| c.kind == ColumnKind::Chip) {
                    return;
                }
                let px = |px| Some(Size::Pixels { px });
                for column in columns.iter_mut() {
                    *column = match (column.label.as_str(), column.kind) {
                        (_, ColumnKind::Chip) => TableColumn {
                            label: "Flow".into(),
                            kind: ColumnKind::Text,
                            width: Some(Size::Wrap { px: 64 }),
                            grain: None,
                            searched: false,
                            since: None,
                            align: None,
                        },
                        (_, ColumnKind::Span) => TableColumn {
                            label: "Started".into(),
                            kind: ColumnKind::Instant,
                            width: px(84),
                            grain: None,
                            searched: false,
                            since: None,
                            align: None,
                        },
                        ("Transfer", _) => TableColumn {
                            width: Some(Size::Between {
                                least: 150,
                                most: Some(210),
                            }),
                            ..column.clone()
                        },
                        ("Container", _) => TableColumn {
                            width: px(128),
                            ..column.clone()
                        },
                        ("Step" | "Manifest" | "Took", _) => TableColumn {
                            width: px(84),
                            ..column.clone()
                        },
                        ("Bay", _) => TableColumn {
                            width: px(56),
                            ..column.clone()
                        },
                        _ => column.clone(),
                    };
                }
                for cell in rows.iter_mut().flat_map(|row| &mut row.cells) {
                    *cell = match cell.take() {
                        Some(ViewValue::Chip(chip)) => Some(ViewValue::Text { text: chip.name }),
                        Some(ViewValue::Span { from, .. }) => Some(ViewValue::Instant { at: from }),
                        other => other,
                    };
                }
            });
        }
    }
}

/// The yard's table draws a chip and a span cell (spec #2939, #2941,
/// 1.16.0), each crossing typed: a transfer's lane and flow as a chip that
/// opens the lane, `×12` for a flow whose loop runs twelve passes, gone and
/// leading nowhere where the yard no longer runs the flow on the lane; and
/// the transfer's run, open while it runs, a loop's passes in pieces. The
/// view keeps clause 48, and a row read by key is the row the view drew. A
/// component built against 1.15.0 draws neither on the same address.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_chip_and_span_cells_cross_typed_and_a_1_15_component_draws_neither() {
    use knobas_source::table::{Chip, SpanPiece};
    use knobas_source::view::{ColumnKind, ViewValue};

    let source = yard(&knobas_wasm_host::load_fixture(), at_noon());
    let view = source
        .page_view(&PageAddress::new(PAGE, ""))
        .await
        .expect("the read crosses")
        .expect("the fixture has the page");
    let descriptor = source.descriptor();
    let claim = descriptor.roles.iter().find(|claim| claim.role == PAGE);
    let keys = &claim.unwrap().page.as_ref().unwrap().state_keys;
    assert_eq!(view.check_table_cells(keys), Ok(()));
    let Some(Block::Table { columns, .. }) = view.sections[0].blocks.last() else {
        panic!("a table: {view:?}");
    };
    let labels: Vec<&str> = columns.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(
        labels,
        [
            "",
            "Transfer",
            "Container",
            "Lane and flow",
            "Step",
            "At",
            "Bay",
            "Seal and gang",
            "Run",
            "Took"
        ],
        "the chip in the flow's place, the run in its start's, and from 1.17.0 the seal and gang in the manifest's"
    );
    let (chip_at, span_at) = (3, 8);
    assert_eq!(
        (columns[chip_at].kind, columns[span_at].kind),
        (ColumnKind::Chip, ColumnKind::Span)
    );
    let rows = rows_of(&view);
    let chip = |row: &knobas_source::table::TableRow| match &row.cells[chip_at] {
        Some(ViewValue::Chip(chip)) => chip.clone(),
        other => panic!("a chip: {other:?}"),
    };
    let span = |row: &knobas_source::table::TableRow| match &row.cells[span_at] {
        Some(ViewValue::Span { from, to, pieces }) => (from.clone(), to.clone(), pieces.clone()),
        other => panic!("a span: {other:?}"),
    };

    let reefer = rows
        .iter()
        .find(|row| row.key.starts_with("reefer-") && word(row, 3) == "Load")
        .expect("a reefer load");
    assert_eq!(
        chip(reefer),
        Chip {
            context: "Reefer lane".into(),
            name: "Load".into(),
            count: None,
            path: Some(String::new()),
            state: [("scope".to_owned(), vec!["reefer".to_owned()])].into(),
            gone: false,
        }
    );
    let gone = rows
        .iter()
        .find(|row| row.key.starts_with("rail-") && word(row, 3) == "Restow")
        .expect("a rail restow");
    assert_eq!(
        chip(gone),
        Chip {
            context: String::new(),
            name: "Restow".into(),
            count: None,
            path: None,
            state: knobas_source::page::ViewState::new(),
            gone: true,
        }
    );

    let running = rows
        .iter()
        .find(|row| word(row, 0) == "running")
        .expect("a running one");
    let (from, to, _) = span(running);
    assert_eq!(to, None, "a running span has no end");
    assert!(from.as_str() <= "2026-12-01T12:00:00Z", "{from}");

    // A count that stopped in its third pass (`LOOPED`): its loop runs
    // twelve passes, and it ran three, ten steps of 10 s from its start.
    let count = rows
        .iter()
        .find(|row| word(row, 3) == "Count" && word(row, 0) == "failed")
        .expect("a count that stopped");
    assert_eq!(chip(count).count, Some(12));
    let (from, to, pieces) = span(count);
    let to = to.expect("a stopped span ends");
    let at = |secs: i64| {
        let from = chrono::DateTime::parse_from_rfc3339(&from).unwrap();
        (from + chrono::Duration::seconds(secs))
            .to_utc()
            .to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
    };
    assert_eq!(
        pieces,
        [
            SpanPiece {
                from: at(10),
                to: at(40)
            },
            SpanPiece {
                from: at(40),
                to: at(70)
            },
            SpanPiece {
                from: at(70),
                to: to.clone().min(at(100))
            },
        ],
        "{count:?}"
    );

    let read = source
        .page_rows(
            &PageAddress::new(PAGE, ""),
            "",
            std::slice::from_ref(&count.key),
        )
        .await
        .expect("the read crosses")
        .expect("the fixture reads rows by key");
    assert_eq!(read, std::slice::from_ref(count));

    let older = yard(
        &knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component_v1_15()),
        at_noon(),
    );
    let view = older
        .page_view(&PageAddress::new(PAGE, ""))
        .await
        .expect("the read crosses")
        .expect("the fixture has the page");
    let Some(Block::Table { columns, rows, .. }) = view.sections[0].blocks.last() else {
        panic!("a table: {view:?}");
    };
    assert!(
        columns
            .iter()
            .all(|c| !matches!(c.kind, ColumnKind::Chip | ColumnKind::Span)),
        "{columns:?}"
    );
    assert!(
        rows.iter()
            .flat_map(|row| &row.cells)
            .all(|cell| !matches!(cell, Some(ViewValue::Chip(_) | ViewValue::Span { .. }))),
        "a 1.15.0 row holds no chip and no span"
    );
}

/// `view` with what 1.16.0 adds to its values by step blocks taken out (spec
/// #2939, #2942): the block's `view` and `pick`, a column's number, kind and
/// instants, a loop's passes nested (#2946), and the writes of a step's
/// parameters with their expressions; and a steps bar's unnamed ticks
/// (#2962), each labelled by its number as before, and its loops' lines
/// (#2976).
fn before_1_16(view: &mut SourceView) {
    panel_and_calls_before_1_16(view);
    view.each_block_mut(|block| {
        if let Block::Steps { steps, .. } = block {
            // A loop says what it runs over (#2976), and `Lash`, a loop that
            // ran once, hands its one pass: before, a step of its own.
            for step in steps.iter_mut() {
                if step.looped.take().is_some() && step.name == "Lash" {
                    step.passes.clear();
                }
            }
            for pass in steps.iter_mut().flat_map(|step| step.passes.iter_mut()) {
                if pass.label.is_none() {
                    // Its tip said the pass, as the Tally's box: `pass 6`,
                    // and on the last how the run ended after it.
                    let number = pass
                        .number
                        .take()
                        .expect("an unnamed tick hands its number");
                    pass.tip = Some(match pass.tip.take() {
                        Some(ended) => format!("pass {number}. {ended}"),
                        None => format!("pass {number}"),
                    });
                    pass.label = Some(number);
                }
            }
        }
    });
    for section in &mut view.sections {
        for block in &mut section.blocks {
            if let Block::ValuesByStep {
                view,
                pick,
                columns,
                writes,
                before,
                ..
            } = block
            {
                (*view, *pick) = (None, None);
                if let Some(before) = before {
                    before
                        .values
                        .retain(|held| !(held.name == "index" || held.name.contains('[')));
                }
                // A loop's passes were columns of their own (#2946); the
                // fixture's `Lash`, a loop of one pass, and its `Seal`, of
                // none, were steps.
                // A loop's own entries (#2947) were its first pass's and its
                // last's, and what it keeps was not written.
                let kept: Vec<String> = columns.iter().flat_map(|c| c.keeps.clone()).collect();
                writes.retain(|write| {
                    !(write.name == "index"
                        || kept
                            .iter()
                            .any(|k| write.name.starts_with(&format!("{k}["))))
                });
                let flat = std::mem::take(columns).into_iter().flat_map(|mut column| {
                    let mut passes = std::mem::take(&mut column.passes);
                    // A Tally's unnamed pass (#2962) was labelled by its number.
                    for pass in &mut passes {
                        if pass.label.is_none() {
                            pass.label = pass.number.take();
                        }
                    }
                    column.looped = None;
                    column.keeps.clear();
                    if let [head, .., tail] = passes.as_mut_slice() {
                        (head.first, head.state) = (column.first, column.state.clone());
                        tail.last = column.last;
                    }
                    if passes.is_empty() || column.label.as_deref() == Some("Lash") {
                        vec![column]
                    } else {
                        passes
                    }
                });
                *columns = flat.collect();
                for column in columns {
                    (column.number, column.kind, column.began, column.ended) =
                        (None, None, None, None);
                }
                writes.retain(|write| write.side.is_none());
                for write in writes {
                    write.expression = None;
                }
            }
        }
    }
}

/// [`before_1_16`] of the panel's names (#2944) and what a step called and
/// its lines (#2945): none of them before 1.16.0.
fn panel_and_calls_before_1_16(view: &mut SourceView) {
    view.each_block_mut(|block| {
        if let Block::ValuesByStep {
            keys,
            unset,
            columns,
            ..
        } = block
        {
            keys.clear();
            unset.clear();
            for column in columns {
                column.called.clear();
                column.lines.clear();
                for pass in &mut column.passes {
                    pass.called.clear();
                    pass.lines.clear();
                }
            }
        }
    });
}

/// `view` without the pictures it draws as a dialog (spec #2939, #2949),
/// which a build before 1.16.0 sends on no tab:
/// `the_model_dialog_crosses_on_every_tab_and_a_1_15_component_sends_none`
/// holds them.
fn without_dialogs(view: &mut SourceView) {
    for section in &mut view.sections {
        section
            .blocks
            .retain(|block| !matches!(block, Block::Picture { dialog, .. } if dialog.is_some()));
    }
}

/// A lane's *Settings* tab (spec #2870, #2872, 1.15.0) draws its settings
/// as a *form* block that crosses typed: on each lane's own address, the
/// head read at a minute's pace, and a form that targets the lane's item,
/// with one field of each kind but secret, the lane's key read-only, the
/// speed limit's hint, each lane's first settings, saved by the source
/// action the descriptor declares (clause 46). The yard's own address has
/// no such tab. A component built against 1.14.0 draws no *Settings* tab
/// and no form on the same addresses.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_lane_s_form_crosses_typed_and_a_1_14_component_draws_none() {
    use knobas_source::view::{ChoiceOption, FormAction, FormKind};

    let source = yard(&knobas_wasm_host::load_fixture(), at_noon());
    let declared = source.descriptor().source_actions;
    assert!(
        declared.contains(&"save_lane_settings".to_owned()),
        "{declared:?}"
    );
    let settings_of = |lane: &str| {
        let mut address = PageAddress::new(PAGE, "");
        address.state.insert("scope".into(), vec![lane.into()]);
        address.state.insert("tab".into(), vec!["settings".into()]);
        address
    };
    let first = source
        .page_view(&PageAddress::new(PAGE, ""))
        .await
        .unwrap()
        .unwrap();
    let Block::PageHead { tabs, .. } = head(&first) else {
        panic!("a head")
    };
    assert!(
        tabs.iter().all(|tab| tab.name != "Settings"),
        "the yard's own head: {tabs:?}"
    );
    for (lane, name, speed, mode, night, gate) in [
        ("reefer", "Reefer lane", "25", "steady", false, true),
        ("feeder", "Feeder lane", "40", "rush", false, false),
        ("rail", "Rail lane", "15", "quiet", true, false),
    ] {
        let view = source.page_view(&settings_of(lane)).await.unwrap().unwrap();
        assert_eq!(
            view.check_forms(&declared, &source.descriptor().direct_actions),
            Ok(()),
            "{lane}"
        );
        let Block::PageHead { tabs, pace, .. } = head(&view) else {
            panic!("a head")
        };
        assert_eq!(*pace, Some(knobas_source::page::Pace::Minute), "{lane}");
        assert_eq!(
            tabs.last().map(|t| (t.name.as_str(), t.value.as_deref())),
            Some(("Settings", Some("settings")))
        );
        let Some(Block::Form {
            item,
            title,
            fields,
            save,
            test,
            after: None,
            proposal: None,
        }) = view.every_block().last().copied().cloned()
        else {
            panic!("{lane}'s tab ends in its form: {view:?}");
        };
        assert_eq!(item.as_deref(), Some(format!("yard:lane-{lane}").as_str()));
        assert_eq!(title.as_deref(), Some("Lane settings"));
        assert_eq!(
            save,
            FormAction {
                id: "save_lane_settings".into(),
                label: None,
                disabled: None,
                ask: None,
            }
        );
        assert_eq!(
            test,
            Some(FormAction {
                id: "test_lane_settings".into(),
                label: None,
                disabled: None,
                ask: None,
            }),
            "Test, a direct check (#2874)"
        );
        let kinds: Vec<(&str, bool, &FormKind)> = fields
            .iter()
            .map(|f| (f.id.as_str(), f.read_only, &f.kind))
            .collect();
        let modes = vec![
            ChoiceOption::new("steady", "Steady"),
            ChoiceOption::new("rush", "Rush hours"),
            ChoiceOption::new("quiet", "Quiet"),
        ];
        assert_eq!(
            kinds,
            [
                (
                    "key",
                    true,
                    &FormKind::Text {
                        value: format!("lane-{lane}"),
                        proposed: None,
                    }
                ),
                (
                    "name",
                    false,
                    &FormKind::Text {
                        value: name.into(),
                        proposed: None,
                    }
                ),
                (
                    "note",
                    false,
                    &FormKind::LongText {
                        value: String::new(),
                        proposed: None,
                    }
                ),
                (
                    "speed",
                    false,
                    &FormKind::Number {
                        value: speed.into(),
                        proposed: None,
                    }
                ),
                (
                    "mode",
                    false,
                    &FormKind::Choice {
                        value: mode.into(),
                        options: modes,
                        proposed: None,
                    }
                ),
                (
                    "night",
                    false,
                    &FormKind::OnOff {
                        value: night,
                        proposed: None,
                    }
                ),
                // Whether a gate code is set, never the code (#2875).
                ("gate", false, &FormKind::Secret { set: gate }),
            ]
        );
        assert_eq!(fields[3].hint.as_deref(), Some("km/h"));
    }

    let older = yard(
        &knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component_v1_14()),
        at_noon(),
    );
    for lane in ["reefer", "feeder", "rail"] {
        let view = older.page_view(&settings_of(lane)).await.unwrap().unwrap();
        let Block::PageHead { tabs, .. } = head(&view) else {
            panic!("a head")
        };
        assert!(
            tabs.iter().all(|tab| tab.name != "Settings"),
            "1.14.0, {lane}: {tabs:?}"
        );
        assert!(
            view.every_block()
                .iter()
                .all(|b| !matches!(b, Block::Form { .. })),
            "1.14.0 draws no form on {lane}: {view:?}"
        );
    }
}

/// A lane's *Save* (#2872) keeps what it is handed, and the next read of its
/// *Settings* draws it. A speed limit left empty is none, as a form's number
/// may hold (clause 46), so the shell's *Save* of a cleared field is kept,
/// not refused; one that is no number is refused with the fixture's reason.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_lane_s_save_keeps_an_empty_speed_limit_as_none() {
    use knobas_source::WriteOp;
    use knobas_source::view::FormKind;

    let source = yard(&knobas_wasm_host::load_fixture(), at_noon());
    let save = |speed: &str| WriteOp::SourceAction {
        entity: "yard:lane-reefer".to_owned(),
        id: "save_lane_settings".to_owned(),
        fields: [("speed".to_owned(), speed.to_owned())].into(),
    };
    let refused = source.write(save("fast")).await.map_err(|e| e.to_string());
    assert!(
        refused
            .as_ref()
            .is_err_and(|e| e.contains("the speed limit \"fast\" is no number")),
        "{refused:?}"
    );
    source
        .write(save(""))
        .await
        .expect("an empty speed limit is kept");
    let mut address = PageAddress::new(PAGE, "");
    address.state.insert("scope".into(), vec!["reefer".into()]);
    address.state.insert("tab".into(), vec!["settings".into()]);
    let view = source.page_view(&address).await.unwrap().unwrap();
    let d = source.descriptor();
    assert_eq!(
        view.check_forms(&d.source_actions, &d.direct_actions),
        Ok(())
    );
    let Some(Block::Form { fields, .. }) = view.every_block().last().copied() else {
        panic!("the tab ends in its form: {view:?}");
    };
    let speed = fields.iter().find(|f| f.id == "speed").map(|f| &f.kind);
    assert_eq!(
        speed,
        Some(&FormKind::Number {
            value: String::new(),
            proposed: None,
        })
    );
}

/// A form of 40 fields for the speed budgets (#2878): with `"form_fields":
/// 40` a lane's form holds its own fields and then a text field a bay,
/// `Bay 1` on, each naming the crane that works it, which moves on every
/// two seconds of the yard's clock, so a read lands on every bay.
/// Clause 46 holds it. A *Save* takes a bay's value and keeps nothing of
/// it (the yard moves its cranes itself) beside the lane's own fields.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_lane_s_form_holds_forty_fields_where_the_config_asks() {
    use knobas_source::WriteOp;
    use knobas_source::view::FormKind;

    let mut address = PageAddress::new(PAGE, "");
    address.state.insert("scope".into(), vec!["reefer".into()]);
    address.state.insert("tab".into(), vec!["settings".into()]);
    let at = |time: &str| json!({ "lanes": true, "now": format!("2026-12-01T{time}Z"), "form_fields": 40 });
    let fields = async |source: &dyn Source| {
        let view = source.page_view(&address).await.unwrap().unwrap();
        let descriptor = source.descriptor();
        assert_eq!(
            view.check_forms(&descriptor.source_actions, &descriptor.direct_actions),
            Ok(())
        );
        let Some(Block::Form { fields, .. }) = view.every_block().last().copied() else {
            panic!("the tab ends in its form: {view:?}");
        };
        fields.clone()
    };
    let text = |kind: &FormKind| match kind {
        FormKind::Text { value, .. } => value.clone(),
        other => panic!("a bay is a text field: {other:?}"),
    };

    let noon = yard(&knobas_wasm_host::load_fixture(), at("12:00:00"));
    let drawn = fields(noon.as_ref()).await;
    // By id, so a field the lane gains of its own leaves the test standing.
    let by_id = |fields: &[knobas_source::view::FormField], id: &str| {
        fields.iter().find(|f| f.id == id).expect(id).clone()
    };
    let own = drawn
        .iter()
        .take_while(|f| !f.id.starts_with("bay-"))
        .count();
    assert_eq!(drawn.len(), 40);
    assert_eq!(
        drawn
            .iter()
            .take(6)
            .map(|f| f.id.as_str())
            .collect::<Vec<_>>(),
        ["key", "name", "note", "speed", "mode", "night"]
    );
    let bays: Vec<_> = drawn.iter().skip(own).collect();
    assert_eq!(bays.len(), 40 - own);
    assert_eq!(bays[0].id, "bay-1");
    assert_eq!(bays[0].label, "Bay 1");
    assert_eq!(bays.last().unwrap().id, format!("bay-{}", 40 - own));
    assert!(bays.iter().all(|f| !f.read_only));

    let later = yard(&knobas_wasm_host::load_fixture(), at("12:00:02"));
    let moved = fields(later.as_ref()).await;
    assert!(
        drawn
            .iter()
            .zip(&moved)
            .skip(own)
            .all(|(a, b)| text(&a.kind) != text(&b.kind)),
        "every bay's crane moves on in two seconds"
    );

    noon.write(WriteOp::SourceAction {
        entity: "yard:lane-reefer".to_owned(),
        id: "save_lane_settings".to_owned(),
        fields: [
            ("name".to_owned(), "Cold lane".to_owned()),
            ("bay-3".to_owned(), "crane 9".to_owned()),
        ]
        .into(),
    })
    .await
    .expect("a save with a bay lands");
    let saved = fields(noon.as_ref()).await;
    assert_eq!(
        by_id(&saved, "name").kind,
        FormKind::Text {
            value: "Cold lane".into(),
            proposed: None,
        }
    );
    assert_eq!(
        text(&by_id(&saved, "bay-3").kind),
        text(&by_id(&drawn, "bay-3").kind),
        "the yard keeps its own crane"
    );

    let plain = yard(&knobas_wasm_host::load_fixture(), at_noon());
    assert_eq!(fields(plain.as_ref()).await.len(), own, "no bays unasked");
    let refused = plain
        .write(WriteOp::SourceAction {
            entity: "yard:lane-reefer".to_owned(),
            id: "save_lane_settings".to_owned(),
            fields: [("bay-3".to_owned(), "crane 9".to_owned())].into(),
        })
        .await;
    assert!(
        refused.is_err(),
        "a form with no bays takes none: {refused:?}"
    );
}

/// A lane's settings change by the clock now and then (#2873): from each
/// hour's 40th minute to its 45th the lane is under inspection, its note
/// says so and its night shifts are on, and outside it they are as kept. A
/// save in that time keeps the settings as the form drew them, with its
/// changed fields set, so its read draws what it sent.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_lane_s_settings_change_by_the_clock_under_inspection() {
    use knobas_source::WriteOp;
    use knobas_source::view::FormKind;

    let mut address = PageAddress::new(PAGE, "");
    address.state.insert("scope".into(), vec!["reefer".into()]);
    address.state.insert("tab".into(), vec!["settings".into()]);
    let drawn = async |source: &dyn Source| -> Vec<FormKind> {
        let view = source.page_view(&address).await.unwrap().unwrap();
        let Some(Block::Form { fields, .. }) = view.every_block().last().copied() else {
            panic!("the tab ends in its form: {view:?}");
        };
        ["note", "speed", "night"]
            .map(|id| fields.iter().find(|f| f.id == id).expect(id).kind.clone())
            .into()
    };
    let at = |time: &str| json!({ "lanes": true, "now": format!("2026-12-01T{time}Z") });
    let kind = |note: &str, speed: &str, night: bool| {
        vec![
            FormKind::LongText {
                value: note.into(),
                proposed: None,
            },
            FormKind::Number {
                value: speed.into(),
                proposed: None,
            },
            FormKind::OnOff {
                value: night,
                proposed: None,
            },
        ]
    };

    let before = yard(&knobas_wasm_host::load_fixture(), at("12:39:59"));
    assert_eq!(drawn(before.as_ref()).await, kind("", "25", false));
    let after = yard(&knobas_wasm_host::load_fixture(), at("12:45:00"));
    assert_eq!(drawn(after.as_ref()).await, kind("", "25", false));

    let under = yard(&knobas_wasm_host::load_fixture(), at("12:41:00"));
    assert_eq!(
        drawn(under.as_ref()).await,
        kind("Under inspection", "25", true)
    );
    under
        .write(WriteOp::SourceAction {
            entity: "yard:lane-reefer".to_owned(),
            id: "save_lane_settings".to_owned(),
            fields: [
                ("note".to_owned(), "Plugs checked".to_owned()),
                ("speed".to_owned(), "30".to_owned()),
            ]
            .into(),
        })
        .await
        .expect("the save lands");
    assert_eq!(
        drawn(under.as_ref()).await,
        kind("Plugs checked", "30", true),
        "the save keeps what the form drew, with its change"
    );
}

/// The inspection (#2873) beside the history (#2876): drawn on the form
/// only, it is no version of the lane, and a revert that lands during it
/// stamps its time as a save does, so the inspection draws over it no more.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_inspection_is_no_version_and_a_revert_during_it_is_not_drawn_over() {
    use knobas_source::WriteOp;
    use knobas_source::view::FormKind;

    let mut address = PageAddress::new(PAGE, "");
    address.state.insert("scope".into(), vec!["reefer".into()]);
    address.state.insert("tab".into(), vec!["settings".into()]);
    // The note as the form draws it, and the history's versions, newest first.
    let drawn = async |source: &dyn Source| -> (String, Vec<String>) {
        let view = source.page_view(&address).await.unwrap().unwrap();
        let blocks = view.every_block();
        let Some(Block::Form { fields, .. }) = blocks.last().copied() else {
            panic!("the tab ends in its form: {view:?}");
        };
        let FormKind::LongText { value: note, .. } =
            &fields.iter().find(|f| f.id == "note").unwrap().kind
        else {
            panic!("the note is a long text");
        };
        let Some(Block::Table { rows, .. }) =
            blocks.iter().find(|b| matches!(b, Block::Table { .. }))
        else {
            panic!("the history is a table: {view:?}");
        };
        (note.clone(), rows.iter().map(|r| r.key.clone()).collect())
    };
    let write = |id: &str, fields: &[(&str, &str)]| WriteOp::SourceAction {
        entity: "yard:lane-reefer".to_owned(),
        id: id.to_owned(),
        fields: fields
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect(),
    };

    let source = yard(
        &knobas_wasm_host::load_fixture(),
        json!({ "lanes": true, "kept_script": true, "now": "2026-12-01T12:30:00Z" }),
    );
    source
        .write(write("save_lane_settings", &[("speed", "30")]))
        .await
        .expect("the save lands");
    ahead(source.as_ref(), 11 * 60).await;
    assert_eq!(
        drawn(source.as_ref()).await,
        (
            "Under inspection".to_owned(),
            vec!["Version 2".to_owned(), "Version 1".to_owned()]
        ),
        "at 12:41 the form is under inspection, and the history holds no version of it"
    );

    source
        .write(write("revert_lane_settings", &[("version", "1")]))
        .await
        .expect("the revert lands");
    assert_eq!(
        drawn(source.as_ref()).await,
        (
            String::new(),
            vec![
                "Version 3".to_owned(),
                "Version 2".to_owned(),
                "Version 1".to_owned()
            ]
        ),
        "the revert landed since the inspection began: version 1's note, not the inspection's"
    );
}

/// Whether `example` is `answer`, shortened: an object may leave fields out,
/// a list entries, in their order, and a text its end, where it ends in `…`.
pub(crate) fn shortens(example: &serde_json::Value, answer: &serde_json::Value) -> bool {
    use serde_json::Value;
    match (example, answer) {
        (Value::Object(some), Value::Object(all)) => some
            .iter()
            .all(|(key, value)| all.get(key).is_some_and(|of| shortens(value, of))),
        (Value::Array(some), Value::Array(all)) => {
            let mut rest = all.iter();
            some.iter().all(|one| rest.any(|of| shortens(one, of)))
        }
        (Value::String(some), Value::String(all)) => match some.strip_suffix('…') {
            Some(begun) => all.starts_with(begun),
            None => some == all,
        },
        _ => example == answer,
    }
}

/// `value` and every value within it.
fn each_within(value: &serde_json::Value) -> Vec<&serde_json::Value> {
    use serde_json::Value;
    let inner: Vec<&Value> = match value {
        Value::Object(fields) => fields.values().collect(),
        Value::Array(entries) => entries.iter().collect(),
        _ => Vec::new(),
    };
    let mut all = vec![value];
    all.extend(inner.into_iter().flat_map(each_within));
    all
}

/// Each JSON example of the guide's sections on a transfer's blocks is what
/// the fixture answers for one of its transfers, shortened (#2867), so its
/// fields are ones knobas reads and its values cannot drift from the component
/// an author is told to read. What it leaves out, it doesn't say.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_guide_s_examples_of_a_transfer_s_blocks_are_the_fixture_s_answers() {
    const GUIDE: &str = include_str!("../../../../docs/adapters/pages.md");
    let source = yard(&knobas_wasm_host::load_fixture(), at_noon());
    let answers: Vec<serde_json::Value> = every_transfer_s_tabs(source.as_ref())
        .await
        .iter()
        .map(|(_, view)| serde_json::to_value(view).expect("a view"))
        .collect();
    let parts: Vec<&serde_json::Value> = answers.iter().flat_map(each_within).collect();
    for (name, least) in [
        ("Steps", 2),
        ("Problem", 1),
        ("Timeline", 2),
        ("File list", 1),
        ("Values by step", 2),
        ("Picture", 1),
        ("Call tree", 1),
    ] {
        let section = GUIDE
            .split("\n### ")
            .find(|part| part.starts_with(&format!("{name}\n")))
            .unwrap_or_else(|| panic!("pages.md has a section `### {name}`"));
        let examples: Vec<&str> = section
            .split("```json\n")
            .skip(1)
            .map(|rest| rest.split("\n```").next().unwrap_or_default())
            .collect();
        // A section whose examples went, or are fenced otherwise, holds none.
        assert!(examples.len() >= least, "the examples under {name}");
        for example in examples {
            let example: serde_json::Value = serde_json::from_str(example)
                .unwrap_or_else(|error| panic!("{name}: {error}: {example}"));
            assert!(
                parts.iter().any(|part| shortens(&example, part)),
                "no transfer of the yard answers this example of {name}: {example:#}"
            );
        }
    }
}

/// Each JSON example of the guide's section on the form is the fixture's
/// (#2877), so an author can read the fixture beside it and nothing in it
/// drifts. A block, shortened as the transfers' examples are, is what a
/// lane's *Settings* tab answers. A direct action is one knobas can send
/// (every key known), and the answer that follows it is what the fixture
/// answers it, shortened. The feeder lane's queued *Save*, the guide's own,
/// lands first, so its history holds a version to revert to; all the views
/// are read before any action is sent, since a direct *Save* changes the
/// lane.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_guide_s_examples_of_a_form_are_the_fixture_s_answers() {
    use knobas_source::WriteOp;
    use knobas_source::direct::DirectAction;
    const GUIDE: &str = include_str!("../../../../docs/adapters/pages.md");
    let source = yard(&knobas_wasm_host::load_fixture(), at_noon());
    // The guide's *Save*, queued (#2935: with its value as read).
    let queued = WriteOp::SourceAction {
        entity: "yard:lane-feeder".into(),
        id: "save_lane_settings".into(),
        fields: [
            ("speed".into(), "30".into()),
            ("knobas:read".into(), r#"{"speed":"40"}"#.into()),
        ]
        .into(),
    };
    source.write(queued).await.expect("the save lands");
    let mut answers = Vec::new();
    for lane in ["reefer", "feeder", "rail"] {
        let mut address = PageAddress::new(PAGE, "");
        address.state.insert("scope".into(), vec![lane.into()]);
        address.state.insert("tab".into(), vec!["settings".into()]);
        let view = source.page_view(&address).await.unwrap().unwrap();
        answers.push(serde_json::to_value(view).expect("a view"));
    }
    let section = GUIDE
        .split("\n### ")
        .find(|part| part.starts_with("Form\n"))
        .expect("pages.md has a section `### Form`");
    let (mut blocks, mut actions, mut answered) = (0, 0, 0);
    let mut last: Option<serde_json::Value> = None;
    for example in section.split("```json\n").skip(1) {
        let example = example.split("\n```").next().unwrap_or_default();
        let json: serde_json::Value =
            serde_json::from_str(example).unwrap_or_else(|error| panic!("{error}: {example}"));
        if json.get("answer").is_some() {
            let sent = last
                .take()
                .expect("an answer follows the action it answers");
            assert!(
                shortens(&json, &sent),
                "the fixture answers {sent:#}, not {json:#}"
            );
            answered += 1;
        } else if json.get("fields").is_some() && json.get("entity").is_some() {
            let parts: Vec<&serde_json::Value> = answers.iter().flat_map(each_within).collect();
            let action: DirectAction = serde_json::from_value(json.clone())
                .unwrap_or_else(|error| panic!("{error}: {json:#}"));
            let is_reefer_save =
                action.id == "save_lane_settings" && action.entity == "yard:lane-reefer";
            assert_eq!(
                json["fields"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|field| {
                        let read = field.get("read").or_else(|| field.get("set"));
                        (field["id"].to_string(), read.map(as_text))
                    })
                    .collect::<Vec<_>>(),
                form_as_read(&parts, &json["entity"]),
                "the shell sends every field of the form, in its order, as read"
            );
            let answer = source.direct_action(action).await.expect("an answer");
            last = Some(serde_json::to_value(answer).unwrap());
            actions += 1;
            // After the guide's direct save on the reefer lane (speed limit +
            // gate code), previewing version 1 produces the Proposed values
            // example that follows (#3019).
            if is_reefer_save {
                let mut address = PageAddress::new(PAGE, "");
                address.state.insert("scope".into(), vec!["reefer".into()]);
                address.state.insert("tab".into(), vec!["settings".into()]);
                address.state.insert("version".into(), vec!["1".into()]);
                let view = source.page_view(&address).await.unwrap().unwrap();
                answers.push(serde_json::to_value(view).expect("a preview view"));
            }
        } else {
            let parts: Vec<&serde_json::Value> = answers.iter().flat_map(each_within).collect();
            assert!(
                parts.iter().any(|part| shortens(&json, part)),
                "no lane's Settings tab answers this example: {json:#}"
            );
            blocks += 1;
        }
    }
    // The form, the history beside it, the preview proposal; Test and a Save sent directly.
    assert!(blocks >= 3, "{blocks} examples of a block");
    assert!(
        actions >= 2 && answered >= 2,
        "{actions} actions, {answered} answers"
    );
}

/// The fields of the form among `parts` whose `item` is `entity`, each its
/// id and its value as text, as a direct action sends it as read; a
/// secret's whether one is set.
fn form_as_read(
    parts: &[&serde_json::Value],
    entity: &serde_json::Value,
) -> Vec<(String, Option<String>)> {
    let form = parts
        .iter()
        .find(|part| part["type"] == "form" && part["item"] == *entity)
        .unwrap_or_else(|| panic!("no Settings tab draws a form on {entity}"));
    form["fields"]
        .as_array()
        .expect("a form's fields")
        .iter()
        .map(|field| {
            let kind = &field["kind"];
            let read = kind.get("value").or_else(|| kind.get("set"));
            (field["id"].to_string(), read.map(as_text))
        })
        .collect()
}

/// `value` as a form's field hands it on: a string as it is, any other as
/// its JSON (`true`, `false`).
fn as_text(value: &serde_json::Value) -> String {
    value
        .as_str()
        .map_or_else(|| value.to_string(), str::to_owned)
}

/// The kinds of block `address` answers, by their wire `type`.
async fn block_types(source: &dyn Source, address: &PageAddress) -> Vec<String> {
    let view = source
        .page_view(address)
        .await
        .expect("the read crosses")
        .expect("the fixture has the page");
    view.every_block()
        .into_iter()
        .map(|block| {
            let block = serde_json::to_value(block).expect("a block");
            block["type"]
                .as_str()
                .expect("a block names its type")
                .to_owned()
        })
        .collect()
}

/// The *Steps*, *Problem* and *Timeline* blocks cross the WIT typed from a
/// 1.11.0 component (#2792, #2793, #2794), the timeline with its `focus`
/// (#2810), and a 1.10.0 component's same addresses draw none of them. The
/// pin of their shape across the boundary; what the fixture draws in them
/// is the other tests'.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_1_11_blocks_cross_typed_and_a_1_10_component_draws_none() {
    let config = json!({ "lanes": true, "now": "2026-12-01T12:00:00Z" });
    let source = yard(&knobas_wasm_host::load_fixture(), config.clone());
    let failed = first_in(source.as_ref(), "failed").await;
    let overview = PageAddress::new(PAGE, format!("transfer/{}", failed.key));
    let mut entry = trace_tab(&failed.key);
    entry.state.insert("entry".into(), vec!["0".into()]);

    let types = block_types(source.as_ref(), &overview).await;
    assert!(
        types.iter().any(|t| t == "steps") && types.iter().any(|t| t == "problem"),
        "{types:?}"
    );
    let (focus, entries) = focus_at(source.as_ref(), &entry).await;
    assert!(!entries.is_empty());
    assert_eq!(focus, Some(0));

    let older = yard(
        &knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component_v1_10()),
        config,
    );
    for address in [overview, trace_tab(&failed.key), entry] {
        let types = block_types(older.as_ref(), &address).await;
        assert!(
            !types
                .iter()
                .any(|t| ["steps", "problem", "timeline"].contains(&t.as_str())),
            "{address:?}: {types:?}"
        );
    }
}

/// The *picture* block (spec #2857, #2866, 1.14.0) crosses typed, and holds
/// clause 45 for a transfer of every flow, the ones the battery never opens
/// among them: a *Count* that stopped in its third pass has each step it
/// took marked once on its box, as a box with its picture's round corners
/// (#2902), the loop's three with their count, the one it stopped at in its
/// tone, its tip naming each step and its state, and each opening *Trace* at
/// the entry that began the step last. `Restow`'s picture is smaller than
/// its boxes, so it comes with no mark, under the fixture's note. The bytes
/// come from the byte read alone, a PNG. A
/// component built against 1.13.0 has no *Diagram* tab and draws no picture
/// on the same address.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_picture_block_crosses_typed_and_a_1_13_component_draws_none() {
    use knobas_source::view::{BYTES_CAP, LooseAt, LooseBytes, MarkShape, PictureMark};

    let config = json!({ "lanes": true, "now": "2026-12-01T12:00:00Z" });
    let source = yard(&knobas_wasm_host::load_fixture(), config.clone());
    let diagram_of = |key: &str| {
        let mut address = PageAddress::new(PAGE, format!("transfer/{key}"));
        address.state.insert("tab".into(), vec!["diagram".into()]);
        address
    };
    let descriptor = source.descriptor();
    let claim = descriptor.roles.iter().find(|claim| claim.role == PAGE);
    let keys = &claim.unwrap().page.as_ref().unwrap().state_keys;
    let rows = yard_rows(source.as_ref()).await;
    for flow in ["Discharge", "Load", "Restow", "Count", "Tally"] {
        for row in rows.iter().filter(|row| word(row, 3) == flow) {
            let address = diagram_of(&row.key);
            let view = source.page_view(&address).await.unwrap().unwrap();
            assert_eq!(view.check_pictures(keys), Ok(()), "{flow}: {address:?}");
            let blocks = view.every_block();
            let Some(Block::Picture { file, marks, .. }) = blocks.last() else {
                panic!("{flow}'s tab ends in its picture: {blocks:?}");
            };
            assert_eq!(file.key, format!("model-{}", flow.to_lowercase()));
            let noted = blocks.iter().any(|b| matches!(b, Block::Note { .. }));
            assert_eq!(
                (marks.is_empty(), noted),
                (flow == "Restow", flow == "Restow"),
                "{flow}"
            );
        }
    }

    let stopped = rows
        .iter()
        .find(|row| word(row, 3) == "Count" && word(row, 0) == "failed")
        .expect("a count that stopped");
    let address = diagram_of(&stopped.key);
    let view = source.page_view(&address).await.unwrap().unwrap();
    let Some(Block::Picture {
        file,
        width,
        height,
        marks,
        dialog: None,
        heading: None,
    }) = view.every_block().pop().cloned()
    else {
        panic!("a picture: {view:?}");
    };
    assert_eq!((width, height), (Some(1020), Some(148)));
    let mark = |label: &str, x: u32, tone: Tone, (count, entry, tip)| PictureMark {
        x,
        y: 66,
        width: 148,
        height: 48,
        shape: Some(MarkShape::Box),
        radius: Some(5),
        label: label.into(),
        tone,
        count,
        tip: Some(String::from(tip)),
        state: Some(
            [
                ("tab".to_owned(), vec!["trace".to_owned()]),
                ("entry".to_owned(), vec![String::from(entry)]),
            ]
            .into(),
        ),
        detail: None,
    };
    // Its 11 entries: *Open*, three passes of three steps, and its failure.
    assert_eq!(
        marks,
        [
            mark("1", 60, Tone::Ok, (None, "0", "Open, step 1 of 5")),
            mark(
                "2",
                248,
                Tone::Ok,
                (Some(3), "7", "Locate, step 2 of 5, pass 3")
            ),
            mark(
                "3",
                436,
                Tone::Ok,
                (Some(3), "8", "Scan, step 3 of 5, pass 3")
            ),
            mark(
                "4",
                624,
                Tone::Err,
                (
                    Some(3),
                    "9",
                    "Compare, step 4 of 5, pass 3. Compare failed. The bay holds one container more than its plan."
                )
            ),
        ]
    );
    let read = source
        .loose_bytes(&LooseAt::Page(address.clone()), &file.key, None, BYTES_CAP)
        .await
        .expect("the read crosses");
    let Some(LooseBytes::Read(bytes)) = read else {
        panic!("the picture's bytes: {read:?}");
    };
    assert!(bytes.starts_with(b"\x89PNG"), "a PNG");
    assert_eq!(file.size, Some(bytes.len() as u64));

    let older = yard(
        &knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component_v1_13()),
        config,
    );
    let view = older.page_view(&address).await.unwrap().unwrap();
    let json = serde_json::to_string(&view).unwrap();
    assert!(
        !json.contains("picture") && !json.contains("Diagram"),
        "{json}"
    );
}

/// The picture as a dialog (spec #2939, #2949, 1.16.0) crosses typed on
/// every tab of a transfer, *Diagram* too, beside its inline picture: the
/// same picture keyed the same, so its bytes are read once, words *Model*,
/// and the marks of *Diagram* in the order the transfer reached them, each
/// opening the `step` its step's row in *Step by step* opens, keeping the
/// tab: a *Count* that stopped in its third pass has its loop's three marks
/// open the loop, at entry 1. Each mark's detail says its kind and when it
/// began, a loop's also how many passes ran it, and that it called the loop,
/// a chip opening the loop on *Variables*. The views keep clause 45. A
/// component built against 1.15.0 sends no dialog on the same addresses,
/// and its *Diagram* draws its picture inline.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_model_dialog_crosses_on_every_tab_and_a_1_15_component_sends_none() {
    use knobas_source::table::Chip;
    use knobas_source::view::{Fact, MarkDetail};

    let config = json!({ "lanes": true, "now": "2026-12-01T12:00:00Z" });
    let source = yard(&knobas_wasm_host::load_fixture(), config.clone());
    let descriptor = source.descriptor();
    let claim = descriptor.roles.iter().find(|claim| claim.role == PAGE);
    let keys = &claim.unwrap().page.as_ref().unwrap().state_keys;
    let rows = yard_rows(source.as_ref()).await;
    let stopped = rows
        .iter()
        .find(|row| word(row, 3) == "Count" && word(row, 0) == "failed")
        .expect("a count that stopped");
    let path = format!("transfer/{}", stopped.key);
    let on = |tab: Option<&str>| {
        let mut address = PageAddress::new(PAGE, path.clone());
        if let Some(tab) = tab {
            address.state.insert("tab".into(), vec![tab.to_owned()]);
        }
        address
    };
    let tabs = [
        None,
        Some("trace"),
        Some("messages"),
        Some("variables"),
        Some("diagram"),
    ];
    let dialogs = async |source: &dyn Source, tab: Option<&str>| -> Vec<Block> {
        let view = source.page_view(&on(tab)).await.unwrap().unwrap();
        assert_eq!(view.check_pictures(keys), Ok(()), "{tab:?}");
        view.every_block()
            .into_iter()
            .filter(|block| {
                matches!(
                    block,
                    Block::Picture {
                        dialog: Some(_),
                        ..
                    }
                )
            })
            .cloned()
            .collect()
    };
    let rows_said: Vec<Option<String>> = source
        .page_view(&on(Some("variables")))
        .await
        .unwrap()
        .unwrap()
        .every_block()
        .into_iter()
        .find_map(|block| match block {
            Block::ValuesByStep { columns, .. } => {
                Some(columns.iter().map(|c| c.number.clone()).collect())
            }
            _ => None,
        })
        .expect("Variables draws Step by step");
    assert_eq!(rows_said, [Some("1".into()), Some("2".into())]);
    let inline = source
        .page_view(&on(Some("diagram")))
        .await
        .unwrap()
        .unwrap();
    let Some(Block::Picture {
        file: drawn,
        marks: drawn_marks,
        dialog: None,
        ..
    }) = inline.every_block().pop().cloned()
    else {
        panic!("Diagram ends in its picture, inline: {inline:?}");
    };
    for tab in tabs {
        let found = dialogs(source.as_ref(), tab).await;
        let [
            Block::Picture {
                file,
                marks,
                dialog,
                width,
                ..
            },
        ] = found.as_slice()
        else {
            panic!("{tab:?}: one dialog: {found:?}");
        };
        assert_eq!(dialog.as_deref(), Some("Model"), "{tab:?}");
        // From 1.17.0 the dialog is the flow's upright picture (#2972), its
        // boxes one under the other; *Diagram* keeps the wide one.
        assert_eq!(drawn.key, "model-count");
        assert_eq!(
            (file.key.as_str(), *width),
            ("model-count-upright", Some(300)),
            "{tab:?}"
        );
        let boxes = |marks: &[knobas_source::view::PictureMark]| -> Vec<_> {
            marks
                .iter()
                .map(|m| (m.tone, m.count, m.tip.clone()))
                .collect()
        };
        assert_eq!(boxes(marks), boxes(&drawn_marks), "{tab:?}");
        // The same steps' boxes: the nth across stands nth down.
        let across: Vec<u32> = drawn_marks.iter().map(|m| (m.x - 60) / 188).collect();
        let down: Vec<(u32, u32)> = marks.iter().map(|m| (m.x, (m.y - 44) / 80)).collect();
        assert_eq!(
            down,
            across.iter().map(|n| (76, *n)).collect::<Vec<_>>(),
            "{tab:?}"
        );
        // Diagram's marks say the flow's step; the dialog's the run's, as
        // Step by step's rows say them (spec #2939, *A column*), the loop's
        // three boxes each the loop's.
        let numbers = |marks: &[knobas_source::view::PictureMark]| -> Vec<String> {
            marks.iter().map(|m| m.label.clone()).collect()
        };
        assert_eq!(numbers(&drawn_marks), ["1", "2", "3", "4"]);
        assert_eq!(numbers(marks), ["1", "2", "2", "2"], "{tab:?}");
        let opens: Vec<_> = marks
            .iter()
            .map(|m| m.state.clone().unwrap_or_default())
            .collect();
        let step = |entry: &str| -> knobas_source::page::ViewState {
            [("step".to_owned(), vec![entry.to_owned()])].into()
        };
        assert_eq!(
            opens,
            [step("0"), step("1"), step("1"), step("1")],
            "{tab:?}"
        );
        let said = |m: &knobas_source::view::PictureMark| -> Vec<(String, String)> {
            let detail = m.detail.as_ref().expect("a detail on every mark");
            detail
                .facts
                .iter()
                .map(|f| (f.label.clone(), f.value.clone()))
                .collect()
        };
        let labels = |m| {
            said(m)
                .into_iter()
                .map(|(label, _)| label)
                .collect::<Vec<_>>()
        };
        assert_eq!(labels(&marks[0]), ["Kind", "Began"], "{tab:?}");
        assert_eq!(said(&marks[0])[0].1, "Start");
        assert_eq!(said(&marks[3])[0].1, "Check");
        assert_eq!(said(&marks[3])[2], ("Passes".to_owned(), "3".to_owned()));
        assert_eq!(marks[0].detail.as_ref().unwrap().called, []);
        let looped = Chip {
            context: "Count".into(),
            name: "Count bays".into(),
            count: Some(3),
            path: Some(path.clone()),
            state: [
                ("tab".to_owned(), vec!["variables".to_owned()]),
                ("step".to_owned(), vec!["1".to_owned()]),
            ]
            .into(),
            gone: false,
        };
        for mark in &marks[1..] {
            let MarkDetail { called, facts } = mark.detail.clone().unwrap();
            assert_eq!(called, std::slice::from_ref(&looped), "{tab:?}");
            assert!(matches!(facts.as_slice(), [Fact { .. }, _, _]), "{facts:?}");
        }
    }

    let older = yard(
        &knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component_v1_15()),
        config,
    );
    for tab in tabs {
        assert_eq!(dialogs(older.as_ref(), tab).await, [], "{tab:?}");
    }
    let view = older
        .page_view(&on(Some("diagram")))
        .await
        .unwrap()
        .unwrap();
    assert!(
        matches!(view.every_block().pop(), Some(Block::Picture { dialog: None, marks, .. }) if marks.len() == 4),
        "{view:?}"
    );
}

/// The ways into a message (spec #2838, #2847, 1.13.0) cross typed: a
/// failed transfer's *Problem* block links the message its step read and the
/// answer it got, its *Overview* lists its messages short, each row opening
/// the *Messages* tab, cut at the first four with how many there are in
/// `total` (#2869) (up to 1.16.0: the way in, from 1.17.0, lists none,
/// #2972), its row of the yard links its *Messages* tab (#2869),
/// and the trace entry that heads each step carries a
/// chip for each message the step wrote, opening it. A component built
/// against 1.12.0 draws its *Problem* block as before, with no links, and
/// neither the short list, a message's chip nor a row's link.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_ways_into_a_message_cross_typed_and_a_1_12_component_draws_none() {
    let config = json!({ "lanes": true, "now": "2026-12-01T12:00:00Z" });
    let source = yard(&knobas_wasm_host::load_fixture(), config.clone());
    let failed = first_in(source.as_ref(), "failed").await;
    let key = failed.key.clone();
    let overview = PageAddress::new(PAGE, format!("transfer/{key}"));
    let row_links: Vec<(String, String, knobas_source::page::ViewState)> = failed
        .links
        .iter()
        .map(|l| (l.label.clone(), l.path.clone(), l.state.clone()))
        .collect();
    assert_eq!(
        row_links,
        [(
            "Messages".to_owned(),
            format!("transfer/{key}"),
            [("tab".to_owned(), vec!["messages".to_owned()])].into()
        )],
        "the row links its Messages tab"
    );
    let opening = |n: usize| -> knobas_source::page::ViewState {
        [
            ("message".to_owned(), vec![format!("{key}-m{n}")]),
            ("tab".to_owned(), vec!["messages".to_owned()]),
        ]
        .into()
    };
    let view = source.page_view(&overview).await.unwrap().unwrap();
    let blocks = view.every_block();
    let mut links = blocks
        .iter()
        .find_map(|b| match b {
            Block::Problem { links, heading, .. } => Some((heading.clone(), links.clone())),
            _ => None,
        })
        .unwrap_or_else(|| panic!("a problem block: {view:?}"));
    // From 1.17.0 a failed transfer's *Overview* moves its problem's links
    // among the ways in, after the step that failed (#2972).
    if links.1.is_empty() {
        links.1 = blocks
            .iter()
            .find_map(|b| match b {
                Block::Links { links } => Some(links.clone()),
                _ => None,
            })
            .unwrap_or_default()
            .into_iter()
            .filter(|l| l.label.starts_with("Message read: ") || l.label.starts_with("Answer: "))
            .collect();
    }
    // The step it stopped at, from its head's sub line (`At Lift, step 2 of
    // 3`): the step before it wrote the message it read, and it wrote the
    // answer, the messages being written by the steps in turn.
    let step: usize = blocks
        .iter()
        .find_map(|b| match b {
            Block::PageHead { sub: Some(sub), .. } => {
                sub.split("step ").nth(1)?.split(' ').next()?.parse().ok()
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("the step it stopped at: {view:?}"));
    let names = ["statusIn", "ordersOut", "invoiceOut", "desadvOut"];
    let mut expected = Vec::new();
    if step >= 2 {
        expected.push((
            format!("Message read: {}", names[step - 2]),
            opening(step - 1),
        ));
    }
    if step <= 4 {
        expected.push((format!("Answer: {}", names[step - 1]), opening(step)));
    }
    let drawn: Vec<(String, knobas_source::page::ViewState)> = links
        .1
        .iter()
        .map(|l| {
            assert_eq!(l.path, format!("transfer/{key}"), "{}", l.label);
            (l.label.clone(), l.state.clone())
        })
        .collect();
    assert!(step >= 2, "a failed transfer read a message: step {step}");
    assert_eq!(drawn, expected, "{}'s links at step {step}", links.0);
    // The way in lists no messages (#2972): the 1.16.0 build's *Overview* does.
    assert!(
        !blocks.iter().any(|b| matches!(b, Block::FileList { .. })),
        "the way in lists no messages: {view:?}"
    );
    let listed = yard(
        &knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component_v1_16()),
        config.clone(),
    );
    let view = listed.page_view(&overview).await.unwrap().unwrap();
    let short = view
        .every_block()
        .iter()
        .find_map(|b| match b {
            Block::FileList {
                files,
                opens,
                pick,
                total,
                ..
            } => Some((files.len(), opens.clone(), pick.clone(), *total)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("a short list: {view:?}"));
    assert_eq!(
        short,
        (
            4,
            Some([("tab".to_owned(), vec!["messages".to_owned()])].into()),
            "message".to_owned(),
            // Its five, and a failed transfer's three more (#2843).
            Some(8),
        )
    );
    // In the 1.13.0 build: from 1.14.0 on the entry's change names the
    // message, and the chip is not drawn twice (#2860).
    let chips = yard(
        &knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component_v1_13()),
        config.clone(),
    );
    let (entries, _) = timeline_of(chips.as_ref(), &key).await;
    let chipped: Vec<(String, knobas_source::page::ViewState)> = entries
        .iter()
        .flat_map(|e| e.chips.iter())
        .filter(|c| c.state.contains_key("message"))
        .map(|c| (c.label.clone(), c.state.clone()))
        .collect();
    assert!(
        chipped
            .iter()
            .any(|(label, state)| label == "statusIn" && state == &opening(1)),
        "the first step's heading opens the first message: {chipped:?}"
    );
    assert!(
        entries
            .iter()
            .filter(|e| !e.heading)
            .all(|e| e.chips.iter().all(|c| !c.state.contains_key("message"))),
        "only a step's heading names a message"
    );

    let older = yard(
        &knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component_v1_12()),
        config,
    );
    assert!(
        first_in(older.as_ref(), "failed").await.links.is_empty(),
        "a 1.12.0 row links nothing"
    );
    let view = older.page_view(&overview).await.unwrap().unwrap();
    let blocks = view.every_block();
    assert!(
        blocks
            .iter()
            .any(|b| matches!(b, Block::Problem { links, .. } if links.is_empty())),
        "a 1.12.0 problem block, without links: {view:?}"
    );
    assert!(
        !blocks.iter().any(|b| matches!(b, Block::FileList { .. })),
        "{view:?}"
    );
    let (entries, _) = timeline_of(older.as_ref(), &key).await;
    assert!(
        entries
            .iter()
            .all(|e| e.chips.iter().all(|c| !c.state.contains_key("message"))),
        "no chip names a message on 1.12.0"
    );
}

/// What a trace entry changed crosses typed (#2860, 1.14.0): a name with its
/// value before and after, the line of a local one, a message as a loose
/// file that opens its *Messages* tab, named there and by no chip besides, and
/// a text past what a value holds cut and said to be. Clause 38 holds every
/// transfer's trace the yard lists. A component built against 1.13.0 hands no
/// change.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_entry_s_changes_cross_typed_and_a_1_13_component_hands_none() {
    let config = json!({ "lanes": true, "now": "2026-12-01T12:00:00Z" });
    let adapter = knobas_wasm_host::load_fixture();
    let keys = adapter.template().roles[0].page.clone().unwrap().state_keys;
    let source = yard(&adapter, config.clone());
    let rows = yard_rows(source.as_ref()).await;
    for row in &rows {
        let view = source.page_view(&trace_tab(&row.key)).await;
        let view = view.unwrap().unwrap();
        assert_eq!(view.check_timelines(&keys), Ok(()), "{}", row.key);
    }
    let text = |value: &Option<HeldValue>| match value {
        Some(HeldValue::Text { text, cut }) => Some((text.clone(), *cut)),
        _ => None,
    };
    let load = rows
        .iter()
        .find(|row| word(row, 3) == "Load" && word(row, 0) == "done")
        .expect("a Load that is done");
    let (entries, _) = timeline_of(source.as_ref(), &load.key).await;
    let lift = entries.iter().find(|e| e.label == "Lift").expect("Lift");
    let changed: Vec<_> = lift
        .changes
        .iter()
        .map(|c| (c.name.as_str(), c.local.as_deref()))
        .collect();
    assert_eq!(
        changed,
        [
            ("status", None),
            ("bay", None),
            ("ordersOut", None),
            ("crane", Some("local to Lift"))
        ]
    );
    let status = &lift.changes[0];
    assert_eq!(text(&status.before), Some(("picking".to_owned(), false)));
    assert_eq!(text(&status.after), Some(("lifting".to_owned(), false)));
    assert_eq!(lift.changes[1].before, None, "it had no bay");
    let Some(HeldValue::File { file, opens, tag }) = &lift.changes[2].after else {
        panic!("a message: {:?}", lift.changes[2]);
    };
    assert_eq!(tag.as_deref(), Some("m2"));
    let message = format!("{}-m2", load.key);
    assert_eq!(
        (&file.key, file.path.as_str()),
        (&message, "Load/ordersOut")
    );
    assert_eq!(opens.label, "ordersOut");
    assert_eq!(opens.path, format!("transfer/{}", load.key));
    assert_eq!(opens.state["message"], [message]);
    assert!(lift.chips.is_empty(), "its change names it: {lift:?}");
    let lash = entries.iter().find(|e| e.label == "Lash").expect("Lash");
    let gone = lash.changes.iter().find(|c| c.name == "crane").unwrap();
    assert_eq!(gone.local.as_deref(), Some("local to Lift"));
    assert!(gone.before.is_some() && gone.after.is_none());

    let stopped = rows
        .iter()
        .find(|row| word(row, 3) == "Count" && word(row, 0) == "failed")
        .expect("a Count that stopped");
    let (entries, _) = timeline_of(source.as_ref(), &stopped.key).await;
    let mut lists = entries
        .iter()
        .flat_map(|e| &e.changes)
        .filter(|c| c.name == "packingList");
    let (list, cut) = text(&lists.next().expect("its packing list").after).unwrap();
    assert!(cut && list.len() <= VALUE_TEXT && list.len() > 65_000);

    let older = yard(
        &knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component_v1_13()),
        config,
    );
    let (entries, _) = timeline_of(older.as_ref(), &load.key).await;
    assert!(!entries.is_empty() && entries.iter().all(|e| e.changes.is_empty()));
}

/// A loop crosses as one step with its passes (#2865, 1.14.0): the Count that
/// walked twelve bays draws three segments, the second with a pass for each
/// bay, told by it, each opening *Trace* at its first entry; the one that
/// stopped in its third has three passes, the last toned as it stands; and
/// the Tally's 130 passes are one step, of which its window shows 125, each
/// left unnamed and handing its box's number from 1.16.0 (#2962). Clause
/// 36 holds each. A component built against 1.15.0 names every pass, and
/// one built against 1.13.0 hands no pass.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_loop_s_passes_cross_typed_and_a_1_13_component_hands_none() {
    let config = json!({ "lanes": true, "now": "2026-12-01T12:00:00Z" });
    let adapter = knobas_wasm_host::load_fixture();
    let keys = adapter.template().roles[0].page.clone().unwrap().state_keys;
    let source = yard(&adapter, config.clone());
    let rows = yard_rows(source.as_ref()).await;
    let one = |flow: &str, state: &str| {
        let mut rows = rows.iter();
        let found = rows.find(|row| word(row, 3) == flow && word(row, 0) == state);
        found.expect("the yard holds one").key.clone()
    };
    let bar = async |source: &dyn Source, key: &str| {
        let view = source.page_view(&trace_tab(key)).await.unwrap().unwrap();
        assert_eq!(view.check_steps(&keys), Ok(()), "{key}");
        let blocks = view.every_block().into_iter();
        let mut bars = blocks.filter_map(|block| match block {
            Block::Steps { steps, .. } => Some(steps.clone()),
            _ => None,
        });
        bars.next().expect("a steps bar")
    };

    let walked = one("Count", "done");
    let steps = bar(source.as_ref(), &walked).await;
    let named: Vec<(&str, Tone, usize)> = steps
        .iter()
        .map(|step| (step.name.as_str(), step.tone, step.passes.len()))
        .collect();
    assert_eq!(
        named,
        [
            ("Open", Tone::Ok, 0),
            ("Locate to Compare", Tone::Ok, 12),
            ("Close", Tone::Ok, 0)
        ]
    );
    let (entries, _) = timeline_of(source.as_ref(), &walked).await;
    for (n, pass) in steps[1].passes.iter().enumerate() {
        assert_eq!(pass.label, Some(format!("B{:02}", n + 1)));
        let state = pass.state.as_ref().expect("it opens its first entry");
        assert_eq!(state["tab"], ["trace"]);
        let at: usize = state["entry"][0].parse().unwrap();
        let text = format!("Step 2 of 5, pass {}", n + 1);
        assert_eq!(entries[at].text, text, "the pass' first entry");
    }

    let stopped = bar(source.as_ref(), &one("Count", "failed")).await;
    let tones: Vec<Tone> = stopped[1].passes.iter().map(|pass| pass.tone).collect();
    assert_eq!((stopped.len(), stopped[1].tone), (2, Tone::Err));
    assert_eq!(tones, [Tone::Ok, Tone::Ok, Tone::Err]);
    let tip = stopped[1].passes[2].tip.as_deref();
    assert!(tip.is_some_and(|tip| tip.contains("Compare failed.")));

    let long = bar(source.as_ref(), &one("Tally", "failed")).await;
    let named: Vec<(&str, usize)> = long
        .iter()
        .map(|step| (step.name.as_str(), step.passes.len()))
        .collect();
    assert_eq!(named, [("Place to Weigh", 125)]);
    let told = |pass: &knobas_source::view::StepPass| (pass.label.clone(), pass.number.clone());
    assert_eq!(told(&long[0].passes[0]), (None, Some("6".to_owned())));

    // #2962: a component built against an older minor names every pass,
    // and its bar is drawn as before.
    let older = yard(
        &knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component_v1_15()),
        config.clone(),
    );
    let long = bar(older.as_ref(), &one("Tally", "failed")).await;
    assert_eq!(long[0].passes.len(), 125);
    assert_eq!(told(&long[0].passes[0]), (Some("6".to_owned()), None));
    assert!(
        long[0]
            .passes
            .iter()
            .all(|pass| pass.label.is_some() && pass.number.is_none())
    );

    let older = yard(
        &knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component_v1_13()),
        config,
    );
    let steps = bar(older.as_ref(), &walked).await;
    assert!(!steps.is_empty() && steps.iter().all(|step| step.passes.is_empty()));
}

/// The timeline `address` answers, as what it says of its window: the first
/// and last entry's text and how many there are, `start`, `total`, `focus`
/// and the `earlier` and `later` links.
#[derive(Debug)]
struct Part {
    entries: Vec<knobas_source::view::TimelineEntry>,
    said: (Option<u64>, Option<u64>, Option<u64>),
    earlier: Option<(String, knobas_source::page::ViewState)>,
    later: Option<(String, knobas_source::page::ViewState)>,
}

/// The view state of `pairs`, a value each.
fn state_of(pairs: &[(&str, &str)]) -> knobas_source::page::ViewState {
    let pairs = pairs.iter();
    pairs
        .map(|(key, value)| ((*key).to_owned(), vec![(*value).to_owned()]))
        .collect()
}

fn part_of(view: &SourceView) -> Part {
    let timeline = view
        .every_block()
        .into_iter()
        .find_map(|block| match block {
            Block::Timeline {
                entries,
                start,
                total,
                focus,
                earlier,
                later,
            } => Some(Part {
                entries: entries.clone(),
                said: (*start, *total, *focus),
                earlier: earlier.clone().map(|link| (link.label, link.state)),
                later: later.clone().map(|link| (link.label, link.state)),
            }),
            _ => None,
        });
    timeline.unwrap_or_else(|| panic!("a timeline: {view:?}"))
}

/// The view state of every way to a message `view` names: the links of its
/// problem block, its short list, and the held files of its trace's changes
/// and its variables.
fn opened_messages(view: &SourceView) -> Vec<knobas_source::page::ViewState> {
    use knobas_source::view::HeldValue;
    let of = |value: &Option<HeldValue>| match value {
        Some(HeldValue::File { opens, .. }) => Some(opens.state.clone()),
        _ => None,
    };
    let mut states = Vec::new();
    for block in view.every_block() {
        match block {
            Block::Problem { links, .. } => {
                states.extend(links.iter().map(|link| link.state.clone()));
            }
            Block::FileList { opens, .. } => states.extend(opens.clone()),
            Block::Timeline { entries, .. } => {
                let changes = entries.iter().flat_map(|entry| &entry.changes);
                states.extend(
                    changes
                        .flat_map(|c| [of(&c.before), of(&c.after)])
                        .flatten(),
                );
            }
            Block::ValuesByStep { writes, .. } => {
                states.extend(
                    writes
                        .iter()
                        .flat_map(|w| [of(&w.before), of(&w.after)])
                        .flatten(),
                );
            }
            _ => {}
        }
    }
    states
}

/// The window the steps block, the file list and the values by step block of
/// `view` say they cover.
fn windows_of(view: &SourceView) -> Vec<Option<(u64, u64, u64)>> {
    let said = |window: &Option<knobas_source::view::ViewWindow>| {
        window.map(|window| (window.first, window.last, window.total))
    };
    let blocks = view.every_block().into_iter();
    blocks
        .filter_map(|block| match block {
            Block::Steps { window, .. }
            | Block::FileList { window, .. }
            | Block::ValuesByStep { window, .. } => Some(said(window)),
            _ => None,
        })
        .collect()
}

/// The `earlier` and `later` links of `view`'s values by step block, each as
/// its words and view state.
type Links = (
    Option<(String, knobas_source::page::ViewState)>,
    Option<(String, knobas_source::page::ViewState)>,
);
fn window_links(view: &SourceView) -> Links {
    let blocks = view.every_block();
    let Some(Block::ValuesByStep { earlier, later, .. }) = blocks
        .into_iter()
        .find(|block| matches!(block, Block::ValuesByStep { .. }))
    else {
        panic!("a values by step block: {view:?}");
    };
    let said = |link: &Option<knobas_source::view::EarlierLink>| {
        link.clone().map(|link| (link.label, link.state))
    };
    (said(earlier), said(later))
}

/// A long trace's *Variables* and *Changes* lead between their windows as
/// *Trace* does (#2959, 1.17.0): the newest window to the 500 before, that
/// one back to the newest, one between both ways, each on the tab it is
/// drawn on, and clause 44 holds every one. A component built against 1.16.0
/// says its window and hands neither link.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_long_trace_s_values_lead_between_windows_and_a_1_16_component_hands_no_link() {
    let config = json!({ "lanes": true, "now": "2026-12-01T12:00:00Z" });
    let adapter = knobas_wasm_host::load_fixture();
    let keys = adapter.template().roles[0].page.clone().unwrap().state_keys;
    let source = yard(&adapter, config.clone());
    let rows = yard_rows(source.as_ref()).await;
    let long = rows
        .iter()
        .find(|row| word(row, 3) == "Tally")
        .expect("a Tally")
        .key
        .clone();
    let read = async |source: &dyn Source, pairs: &[(&str, &str)]| {
        let mut address = PageAddress::new(PAGE, format!("transfer/{long}"));
        address.state = state_of(pairs);
        let view = source.page_view(&address).await.unwrap().unwrap();
        assert_eq!(view.check_values_by_step(&keys), Ok(()), "{pairs:?}");
        view
    };
    for tab in ["variables", "changes"] {
        let before = state_of(&[("tab", tab), ("from", "0")]);
        let back = state_of(&[("tab", tab)]);
        let newest = read(source.as_ref(), &[("tab", tab)]).await;
        assert_eq!(windows_of(&newest).last(), Some(&Some((27, 526, 527))));
        assert_eq!(
            window_links(&newest),
            (
                Some(("Read the 500 before".to_owned(), before.clone())),
                None
            ),
            "{tab}: the newest leads to the 500 before"
        );
        let older = read(source.as_ref(), &[("tab", tab), ("from", "0")]).await;
        assert_eq!(windows_of(&older).last(), Some(&Some((0, 499, 527))));
        assert_eq!(
            window_links(&older),
            (None, Some(("Read the newest".to_owned(), back.clone()))),
            "{tab}: the first 500 lead back to the newest"
        );
        let between = read(source.as_ref(), &[("tab", tab), ("from", "10")]).await;
        let (earlier, later) = window_links(&between);
        assert_eq!(
            (
                earlier.map(|(_, state)| state),
                later.map(|(_, state)| state)
            ),
            (Some(before), Some(back)),
            "{tab}: one between leads both ways"
        );
    }

    let older = yard(
        &knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component_v1_16()),
        config,
    );
    for pairs in [
        &[("tab", "variables")][..],
        &[("tab", "changes"), ("from", "0")],
    ] {
        let view = read(older.as_ref(), pairs).await;
        assert!(
            windows_of(&view).last().is_some_and(Option::is_some),
            "{pairs:?}: a 1.16.0 component still says its window"
        );
        assert_eq!(window_links(&view), (None, None), "{pairs:?}");
    }
}

/// A long trace is read from its newest end (#2861, 1.14.0): the Tally of
/// 527 entries answers 27 to 526, says where they begin and leads to the 500
/// before, which its `from` answers, and that one back to the newest. The steps bar and the messages cover the
/// same window and say so. An address that leads to an entry or a message
/// outside of it shows the window that holds it, with `focus` a place among
/// the entries sent. Clauses 36, 38 and 43 hold each of these addresses,
/// which the battery does not reach. A component built against 1.13.0 says no
/// window.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_long_trace_crosses_from_its_newest_end_and_a_1_13_component_says_no_window() {
    let config = json!({ "lanes": true, "now": "2026-12-01T12:00:00Z" });
    let adapter = knobas_wasm_host::load_fixture();
    let keys = adapter.template().roles[0].page.clone().unwrap().state_keys;
    let source = yard(&adapter, config.clone());
    let rows = yard_rows(source.as_ref()).await;
    let long = rows
        .iter()
        .find(|row| word(row, 3) == "Tally")
        .expect("a Tally")
        .key
        .clone();
    let read = async |pairs: &[(&str, &str)]| {
        let mut address = PageAddress::new(PAGE, format!("transfer/{long}"));
        address.state = state_of(pairs);
        let view = source.page_view(&address).await.unwrap().unwrap();
        assert_eq!(view.check_timelines(&keys), Ok(()), "{pairs:?}");
        assert_eq!(view.check_steps(&keys), Ok(()), "{pairs:?}");
        assert_eq!(view.check_file_lists(&keys), Ok(()), "{pairs:?}");
        view
    };
    let newest = read(&[("tab", "trace")]).await;
    let part = part_of(&newest);
    assert_eq!(part.entries.len(), 500);
    assert_eq!(part.said, (Some(27), Some(527), None));
    assert_eq!(part.entries[0].text, "Weigh worked");
    assert_eq!(part.entries[499].tone, Tone::Err);
    let before = state_of(&[("tab", "trace"), ("from", "0")]);
    assert_eq!(
        part.earlier,
        Some(("Read the 500 before".to_owned(), before.clone()))
    );
    assert_eq!(part.later, None, "nothing is after the last");
    assert_eq!(windows_of(&newest), [Some((27, 526, 527))]);

    let older = read(&[("tab", "trace"), ("from", "0")]).await;
    let part = part_of(&older);
    assert_eq!(part.entries.len(), 500);
    assert_eq!(part.said, (Some(0), Some(527), None));
    assert_eq!(part.entries[0].text, "Step 1 of 4");
    assert_eq!(part.earlier, None, "nothing is before the first");
    let back = Some(("Read the newest".to_owned(), state_of(&[("tab", "trace")])));
    assert_eq!(part.later, back);
    assert_eq!(windows_of(&older), [Some((0, 499, 527))]);

    // One between the two leads both ways.
    let between = part_of(&read(&[("tab", "trace"), ("from", "10")]).await);
    assert_eq!(between.said, (Some(10), Some(527), None));
    assert_eq!(between.earlier.map(|(_, state)| state), Some(before));
    assert_eq!(between.later, back);

    // A step's press in either window opens its entry in that window.
    for (view, window) in [(&newest, (27, 526, 527)), (&older, (0, 499, 527))] {
        let blocks = view.every_block();
        let Some(Block::Steps { steps, .. }) = blocks
            .into_iter()
            .find(|block| matches!(block, Block::Steps { .. }))
        else {
            panic!("a steps bar: {view:?}");
        };
        let step = steps.last().expect("the window falls in a step");
        // The loop's last pass, whose first entry the window holds.
        let pass = step.passes.last().expect("the loop's passes");
        let state = pass.state.clone().expect("a pass opens its entry");
        let pairs: Vec<(&str, &str)> = state
            .iter()
            .map(|(key, values)| (key.as_str(), values[0].as_str()))
            .collect();
        let opened = read(&pairs).await;
        assert_eq!(windows_of(&opened), [Some(window)]);
        let part = part_of(&opened);
        let focus = usize::try_from(part.said.2.expect("it leads to the step")).unwrap();
        assert!(part.entries[focus].heading);
        assert_eq!(part.entries[focus].label, "Place");
    }
    // One outside of the newest window, as a link kept from before names it:
    // the 500 it stands among, the ones *Read the 500 before* shows.
    let opened = read(&[("tab", "trace"), ("entry", "2")]).await;
    let part = part_of(&opened);
    assert_eq!(part.said, (Some(0), Some(527), Some(2)));
    assert_eq!(part.entries[2].text, "Step 2 of 4");

    // The messages the window's entries wrote, without the one a message
    // written again follows where the window begins after it.
    let files = |view: &SourceView| -> Vec<(String, Option<String>)> {
        let blocks = view.every_block().into_iter();
        let files = blocks.filter_map(|block| match block {
            Block::FileList { files, .. } => Some(files.clone()),
            _ => None,
        });
        files
            .flatten()
            .map(|one| (one.file.key, one.file.follows))
            .collect()
    };
    let message = |n: &str| format!("{long}-{n}");
    let newest = read(&[("tab", "messages")]).await;
    assert_eq!(
        files(&newest),
        ["m5", "big", "kept", "gone"].map(|n| (message(n), None))
    );
    assert_eq!(windows_of(&newest), [Some((27, 526, 527)); 2]);
    let first = message("m1");
    let opened = read(&[("tab", "messages"), ("message", &first)]).await;
    assert_eq!(
        files(&opened),
        ["m1", "m2", "m3", "m4"].map(|n| (message(n), None))
    );
    assert_eq!(windows_of(&opened), [Some((0, 499, 527)); 2]);

    // A message opened from the trace, its changes and *Variables* alike,
    // keeps the window and the entry the reader chose, so the tabs beside it
    // are where they left them; one opened from the newest window and no
    // entry carries neither.
    for (pairs, stays) in [
        (&[("tab", "trace")][..], &[][..]),
        (&[("tab", "trace"), ("from", "0")], &[("from", "0")]),
        (
            &[("tab", "trace"), ("from", "0"), ("entry", "2")],
            &[("from", "0"), ("entry", "2")],
        ),
        (
            &[("tab", "variables"), ("from", "0"), ("entry", "2")],
            &[("from", "0"), ("entry", "2")],
        ),
        (
            &[("from", "0"), ("entry", "2")],
            &[("from", "0"), ("entry", "2")],
        ),
    ] {
        let opened = opened_messages(&read(pairs).await);
        assert!(!opened.is_empty(), "{pairs:?}");
        for mut state in opened {
            state.remove("message");
            assert_eq!(state.remove("tab"), Some(vec!["messages".to_owned()]));
            assert_eq!(state, state_of(stays), "{pairs:?}");
        }
    }

    // So do the variables (#2862), in the window before too.
    for (pairs, window) in [
        (&[("tab", "variables")][..], (27, 526, 527)),
        (&[("tab", "variables"), ("from", "0")], (0, 499, 527)),
    ] {
        let view = read(pairs).await;
        assert_eq!(view.check_values_by_step(&keys), Ok(()), "{pairs:?}");
        assert_eq!(windows_of(&view), [Some(window); 2]);
    }

    // Every other transfer's trace is whole, and no block says a window.
    let load = first_in(source.as_ref(), "done").await;
    let whole = source.page_view(&trace_tab(&load.key)).await;
    let whole = whole.unwrap().unwrap();
    assert_eq!(windows_of(&whole), [None]);
    assert_eq!(part_of(&whole).said, (None, None, None));

    let older = yard(
        &knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component_v1_13()),
        config,
    );
    let view = older.page_view(&trace_tab(&long)).await.unwrap().unwrap();
    assert_eq!(windows_of(&view), [None]);
    let part = part_of(&view);
    assert_eq!((part.said.0, part.earlier, part.later), (None, None, None));
}

/// The steps a transfer's address draws after its head (#2792), as
/// `(name, tone, view state)`.
async fn steps_of(
    source: &dyn Source,
    key: &str,
) -> Vec<(String, Tone, Option<knobas_source::page::ViewState>)> {
    let view = source
        .page_view(&PageAddress::new(PAGE, format!("transfer/{key}")))
        .await
        .expect("the read crosses")
        .expect("the fixture has the page");
    let blocks = &view.sections[0].blocks;
    let [Block::PageHead { tabs, .. }, Block::Steps { steps, .. }, ..] = &blocks[..] else {
        panic!("a head, then its steps: {view:?}");
    };
    let tabs: Vec<_> = tabs
        .iter()
        .map(|t| (t.name.as_str(), t.value.as_deref()))
        .collect();
    assert_eq!(
        tabs,
        [
            ("Overview", None),
            ("Trace", Some("trace")),
            ("Messages", Some("messages")),
            ("Variables", Some("variables")),
            ("Changes", Some("changes")),
            ("Diagram", Some("diagram"))
        ]
    );
    for step in steps {
        assert!(
            step.tip.starts_with(&step.name),
            "a tip names its step: {step:?}"
        );
    }
    steps
        .iter()
        .map(|step| (step.name.clone(), step.tone, step.state.clone()))
        .collect()
}

/// A *Steps* block crosses typed (#2792, 1.11.0): a transfer's head draws a
/// segment for each step its trace reached, the steps before the last
/// passed and the last toned as it stands, failed or running, and each
/// opens the *Trace* tab at its heading's entry. No tail of steps to come.
/// The 1.10.0 build's page names no `entry` key.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_transfer_s_head_draws_its_steps_each_opening_its_trace_entry() {
    let source = movable_yard("2026-12-01T12:00:00Z");
    for (state, last) in [("failed", Tone::Err), ("running", Tone::Info)] {
        let row = first_in(source.as_ref(), state).await;
        let steps = steps_of(source.as_ref(), &row.key).await;
        let trace = trace_of(source.as_ref(), &row.key).await;
        let headings: Vec<(usize, &Drawn)> = trace
            .iter()
            .enumerate()
            .filter(|(_, e)| e.3.starts_with("Step "))
            .collect();
        assert_eq!(
            steps.len(),
            headings.len(),
            "{state}: {steps:?} for {trace:?}"
        );
        let (end, before) = steps.split_last().expect("a step reached");
        assert!(before.iter().all(|s| s.1 == Tone::Ok), "{state}: {steps:?}");
        assert_eq!(end.1, last, "{state}: the last is toned as it stands");
        assert_eq!(end.0, word(&row, 5), "{state}: the last is where it stands");
        for ((name, _, state_of), (at, heading)) in steps.iter().zip(&headings) {
            assert_eq!(*name, heading.1);
            let opens: knobas_source::page::ViewState = [
                ("tab".to_owned(), vec!["trace".to_owned()]),
                ("entry".to_owned(), vec![at.to_string()]),
            ]
            .into();
            assert_eq!(state_of.as_ref(), Some(&opens), "{state}: {name}");
        }
    }

    let keys = |adapter: &WasmAdapter| -> Vec<String> {
        adapter
            .template()
            .roles
            .into_iter()
            .find_map(|claim| claim.page)
            .expect("the page")
            .state_keys
    };
    assert!(keys(&knobas_wasm_host::load_fixture()).contains(&"entry".to_owned()));
    assert!(
        !keys(&knobas_wasm_host::load_fixture_at(
            &knobas_wasm_host::fixture_component_v1_10()
        ))
        .contains(&"entry".to_owned())
    );
}

/// The steps bar on *Changes* leads to that tab's steps (#2976): each step
/// and pass names `{"tab": ["changes"], "step": [..]}`, the value *Changes*
/// picks it by, so knobas marks the one the address stands on; every other
/// tab's bar leads to *Trace*. A loop says what it runs over: `Seal`, which
/// found nothing, with no pass, and `Lash`, which ran once, with its one.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn on_changes_the_steps_bar_leads_to_its_steps_and_says_its_loops() {
    let source = yard(&knobas_wasm_host::load_fixture(), at_noon());
    let (mut on_changes, mut elsewhere, mut found_nothing, mut ran_once) = (0, 0, 0, 0);
    for (address, view) in every_transfer_s_tabs(source.as_ref()).await {
        let tab = address
            .state
            .get("tab")
            .and_then(|tab| tab.first())
            .cloned();
        for block in view.every_block() {
            let Block::Steps { steps, .. } = block else {
                continue;
            };
            for step in steps {
                let opens = |state: &Option<knobas_source::page::ViewState>| {
                    state.as_ref().and_then(|state| state.get("tab")).cloned()
                };
                let leads = std::iter::once(opens(&step.state))
                    .chain(step.passes.iter().map(|pass| opens(&pass.state)));
                for to in leads {
                    if tab.as_deref() == Some("changes") {
                        on_changes += 1;
                        assert_eq!(
                            to,
                            Some(vec!["changes".to_owned()]),
                            "{address:?}: {step:?}"
                        );
                    } else {
                        elsewhere += 1;
                        assert_eq!(to, Some(vec!["trace".to_owned()]), "{address:?}: {step:?}");
                    }
                }
                match (step.name.as_str(), step.looped.as_deref()) {
                    ("Seal", Some("once for each customs hold")) => {
                        assert!(step.passes.is_empty(), "{step:?}");
                        found_nothing += 1;
                    }
                    ("Lash", Some("once for each lashing gang")) => {
                        assert_eq!(step.passes.len(), 1, "{step:?}");
                        ran_once += 1;
                    }
                    ("Seal" | "Lash", looped) => panic!("{} says no loop: {looped:?}", step.name),
                    _ => {}
                }
            }
        }
    }
    assert!(
        on_changes > 0 && elsewhere > 0,
        "{on_changes} on Changes, {elsewhere} elsewhere"
    );
    assert!(
        found_nothing > 0 && ran_once > 0,
        "Seal {found_nothing}, Lash {ran_once}"
    );
}

/// The `focus` of the *Timeline* at `address`, and its entries (#2810).
async fn focus_at(
    source: &dyn Source,
    address: &PageAddress,
) -> (Option<u64>, Vec<knobas_source::view::TimelineEntry>) {
    let view = source
        .page_view(address)
        .await
        .expect("the read crosses")
        .expect("the fixture has the page");
    view.every_block()
        .into_iter()
        .find_map(|block| match block {
            Block::Timeline { entries, focus, .. } => Some((*focus, entries.clone())),
            _ => None,
        })
        .unwrap_or_else(|| panic!("a timeline at {address:?}: {view:?}"))
}

/// A timeline's `focus` crosses typed (#2810, 1.11.0): a press on a step
/// opens the *Trace* tab at the view state the step names, and the
/// timeline there leads to that step's heading. The *Trace* tab opened
/// without an entry, or at one the trace does not hold, leads to none.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_step_s_view_state_leads_its_timeline_to_the_step_s_heading() {
    let source = movable_yard("2026-12-01T12:00:00Z");
    let row = first_in(source.as_ref(), "failed").await;
    let steps = steps_of(source.as_ref(), &row.key).await;
    assert!(
        steps.len() > 1,
        "a failed transfer passed a step first: {steps:?}"
    );
    for (name, _, state) in &steps {
        let mut address = PageAddress::new(PAGE, format!("transfer/{}", row.key));
        address.state = state.clone().expect("a step opens its entry");
        let (focus, entries) = focus_at(source.as_ref(), &address).await;
        let at =
            usize::try_from(focus.unwrap_or_else(|| panic!("{name}: a focus"))).expect("an index");
        assert_eq!(
            focus.map(|f| f.to_string()).as_deref(),
            address.state["entry"].first().map(String::as_str),
            "{name}: the entry its step names"
        );
        let entry = &entries[at];
        assert!(entry.heading, "{name}: a heading: {entry:?}");
        assert_eq!(entry.label, *name);
    }
    assert_eq!(
        focus_at(source.as_ref(), &trace_tab(&row.key)).await.0,
        None
    );
    for stray in ["999", "x", "-1"] {
        let mut address = trace_tab(&row.key);
        address.state.insert("entry".into(), vec![stray.into()]);
        assert_eq!(
            focus_at(source.as_ref(), &address).await.0,
            None,
            "entry {stray}"
        );
    }
}

/// A *Problem* block crosses typed (#2793, 1.11.0): a failed transfer's
/// *Overview* opens with one after its head, its steps and the *Model* copy
/// of its picture (#2949, drawn as a dialog, not inline), headed by the step it
/// failed at, the fixture's words as the detail, how many others of its
/// lane stopped there as the context, and *Retry…* naming the transfer in
/// the head. The way in (#2972, 1.17.0) holds no facts and no messages; an
/// older build, which draws no way in, follows the problem with its facts,
/// which end with when it started and how long it took, as its row says
/// (story 10, #2817). A running one has no problem and has taken its time
/// so far; nor has its *Trace* tab a problem.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stopped_transfer_s_overview_opens_with_its_problem_then_its_facts() {
    let source = movable_yard("2026-12-01T12:00:00Z");
    let read = |address: PageAddress| {
        let source = &source;
        async move {
            source
                .page_view(&address)
                .await
                .expect("the read crosses")
                .expect("the fixture has the page")
        }
    };
    let failed = first_in(source.as_ref(), "failed").await;
    let overview = PageAddress::new(PAGE, format!("transfer/{}", failed.key));
    let mut view = read(overview.clone()).await;
    let held = |view: &SourceView| {
        view.every_block()
            .iter()
            .any(|b| matches!(b, Block::Facts { .. } | Block::FileList { .. }))
    };
    assert!(
        !held(&view),
        "the way in holds no facts or messages: {view:?}"
    );
    // Its problem, out of the way in (#2972).
    as_before_1_17(&mut view);
    let blocks = &view.sections[0].blocks;
    let [
        Block::PageHead {
            facts: head_facts,
            actions: head_actions,
            ..
        },
        Block::Steps { .. },
        Block::Picture {
            dialog: Some(_), ..
        },
        Block::Problem {
            heading,
            detail,
            context,
            actions,
            ..
        },
    ] = &blocks[..]
    else {
        panic!("a head, its steps, its model, then a problem: {view:?}");
    };
    assert!(head_facts.is_empty(), "the head holds keys, not facts");
    // Headed by the step it failed at, by its number, and how long it ran (#2972).
    let step = word(&failed, 5);
    assert!(
        heading.starts_with("Step ") && heading.contains(&format!(", {step}, failed after ")),
        "the step it failed at: {heading}"
    );
    let detail = detail.as_deref().expect("the fixture's words");
    assert!(
        trace_of(source.as_ref(), &failed.key)
            .await
            .last()
            .is_some_and(|(.., what)| what.ends_with(detail)),
        "the words the trace ends with: {detail}"
    );
    let context = context.as_deref().expect("how many others stopped there");
    assert!(
        context.contains("of the ") && context.ends_with(&format!("at {step}.")),
        "{context}"
    );
    // Its *Retry…* stands in the head's toolbar, naming the transfer; the problem hands none (#2972).
    assert!(actions.is_empty(), "{actions:?}");
    let entity = failed.entity.clone().unwrap();
    assert!(
        head_actions
            .iter()
            .any(|a| a.label == "Retry…" && a.entity.as_deref() == Some(entity.as_str())),
        "{head_actions:?}"
    );

    let traced = read(trace_tab(&failed.key)).await;
    assert!(
        !traced
            .every_block()
            .iter()
            .any(|b| matches!(b, Block::Problem { .. })),
        "the Trace tab has no problem: {traced:?}"
    );
    let running = first_in(source.as_ref(), "running").await;
    let running_at = PageAddress::new(PAGE, format!("transfer/{}", running.key));
    let view = read(running_at.clone()).await;
    assert!(
        !held(&view),
        "the way in holds no facts or messages: {view:?}"
    );
    assert!(
        !view
            .every_block()
            .iter()
            .any(|b| matches!(b, Block::Problem { .. })),
        "a running one has no problem: {view:?}"
    );

    // An older build draws no way in: its problem, then its facts and its messages.
    let older = yard(
        &knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component_v1_14()),
        at_noon(),
    );
    let read_older = async |address: &PageAddress| {
        older
            .page_view(address)
            .await
            .expect("the read crosses")
            .expect("the fixture has the page")
    };
    let view = read_older(&overview).await;
    let after_problem: Vec<&Block> = view.sections[0]
        .blocks
        .iter()
        .skip_while(|b| !matches!(b, Block::Problem { .. }))
        .collect();
    let [
        Block::Problem { .. },
        Block::Facts { facts },
        Block::FileList { opens: Some(_), .. },
    ] = &after_problem[..]
    else {
        panic!("a problem, its facts, its messages short: {view:?}");
    };
    let labels: Vec<&str> = facts.iter().map(|f| f.label.as_str()).collect();
    assert_eq!(
        labels,
        ["Lane", "Flow", "Container", "Bay", "Started", "Took"]
    );
    let (started, took) = times_of(&failed);
    assert_eq!(facts[4].value, started, "Started as its row says");
    assert_eq!(facts[5].value, took, "Took as its row says");
    let view = read_older(&running_at).await;
    let facts = view.sections[0]
        .blocks
        .iter()
        .find_map(|b| match b {
            Block::Facts { facts } => Some(facts),
            _ => None,
        })
        .expect("its facts");
    let (started, took) = times_of(&running);
    let times: Vec<(&str, &str)> = facts[4..]
        .iter()
        .map(|f| (f.label.as_str(), f.value.as_str()))
        .collect();
    assert_eq!(
        times,
        [("Started", started.as_str()), ("Took", took.as_str())],
        "the clock stands still, so its time so far is its row's"
    );
    assert!(took.ends_with(" so far"), "{took}");
}

/// A transfer's *Overview* is its way in (#2972, 1.17.0), laid out as the
/// mockup's: its head names its keys on every tab; a failed one opens with
/// its problem, headed by the step that failed and handing no action or
/// link, and a done one with a lead of plain words; then the ways in, the
/// step that failed first with the problem's links after it. Then a main
/// column of the run, its call tree (#2982) and what the server logged,
/// beside a side column of the model (the dialog's upright copy) and the
/// lane; nothing under them. The run's table has a row a step that opens
/// *Trace* at that step, its number in the monospaced face, *Began* said
/// from the run's start, *Took* to the millisecond, the failed step in the
/// error's tone, a lift's two calls in one cell, and what each step set.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_transfer_s_overview_is_its_way_in() {
    use knobas_source::table::{ColumnKind, ViewValue};
    let source = movable_yard("2026-12-01T12:00:00Z");
    let read = |address: PageAddress| {
        let source = &source;
        async move {
            source
                .page_view(&address)
                .await
                .expect("the read crosses")
                .expect("the page")
        }
    };
    let failed = first_in(source.as_ref(), "failed").await;
    let path = format!("transfer/{}", failed.key);
    let view = read(PageAddress::new(PAGE, path.clone())).await;
    let keys_of = |view: &SourceView| match &view.sections[0].blocks[0] {
        Block::PageHead { keys, .. } => keys.iter().map(|k| k.name.clone()).collect::<Vec<_>>(),
        other => panic!("a head first: {other:?}"),
    };
    assert_eq!(keys_of(&view), ["Container", "Bay"]);
    assert_eq!(
        keys_of(&read(trace_tab(&failed.key)).await),
        ["Container", "Bay"],
        "on every tab"
    );
    let blocks = &view.sections[0].blocks;
    assert!(
        !blocks.iter().any(|b| matches!(b, Block::Lead { .. })),
        "its problem says what a lead would"
    );
    let links_at = blocks
        .iter()
        .position(|b| matches!(b, Block::Links { .. }))
        .expect("the ways in");
    let Block::Problem {
        heading,
        actions,
        links: moved,
        ..
    } = &blocks[links_at - 1]
    else {
        panic!("its problem opens the way in: {:?}", blocks[links_at - 1]);
    };
    assert!(
        heading.starts_with("Step ") && heading.contains(", failed after "),
        "{heading}"
    );
    assert!(
        actions.is_empty() && moved.is_empty(),
        "the head holds Retry…, the ways its links"
    );
    let Block::Links { links } = &blocks[links_at] else {
        unreachable!()
    };
    let words: Vec<&str> = links.iter().map(|l| l.label.as_str()).collect();
    assert_eq!(words.len(), 5, "{words:?}");
    assert_eq!(words[0], "Open the step that failed");
    assert!(
        words[1].starts_with("Message read: ") && words[2].starts_with("Answer: "),
        "the problem's links: {words:?}"
    );
    assert_eq!(words[3..], ["Step through it", "What it changed"]);
    let panels: Vec<&Block> = view
        .every_block()
        .into_iter()
        .filter(|b| matches!(b, Block::Panel { .. }))
        .collect();
    let headings: Vec<&str> = panels
        .iter()
        .map(|b| match b {
            Block::Panel { heading, .. } => heading.as_str(),
            _ => unreachable!(),
        })
        .collect();
    assert_eq!(
        headings,
        [
            "The run, step by step",
            "What started it and what it started",
            "What the server logged for it",
            headings[3],
            headings[4],
        ],
        "every block in a panel, each headed"
    );
    assert!(
        headings[3].starts_with("The ") && headings[3].ends_with(" flow"),
        "{headings:?}"
    );
    assert!(
        headings[4].starts_with("With the same lane, "),
        "{headings:?}"
    );
    // The two columns end the page: nothing stands under them, and the call
    // tree stands in its panel alone.
    assert!(
        matches!(view.sections[0].blocks.last(), Some(Block::Columns { .. })),
        "the columns last: {view:?}"
    );
    let trees: Vec<&Block> = view
        .every_block()
        .into_iter()
        .filter(|b| matches!(b, Block::CallTree { .. }))
        .collect();
    assert_eq!(trees.len(), 1, "one call tree");
    let named = |heading: &str| {
        panels.iter().find_map(|b| match b {
            Block::Panel {
                heading: h,
                sub,
                link,
                foot,
                block,
            } if h == heading => Some((sub, link, foot, block)),
            _ => None,
        })
    };
    let (sub, _, _, run) = named("The run, step by step").expect("the run's panel");
    assert_eq!(sub.as_deref(), Some("a row opens the step in the trace"));
    let Block::Table {
        id, columns, rows, ..
    } = &**run
    else {
        panic!("the run's table: {run:?}");
    };
    assert_eq!(id, "run");
    let kinds: Vec<ColumnKind> = columns.iter().map(|c| c.kind).collect();
    assert_eq!(
        kinds,
        [
            ColumnKind::Mono,
            ColumnKind::Text,
            ColumnKind::Instant,
            ColumnKind::Length,
            ColumnKind::Span,
            ColumnKind::Chip,
            ColumnKind::Mono
        ]
    );
    assert!(
        columns[2].since.is_some(),
        "Began is said from the run's start"
    );
    assert_eq!(columns[6].label, "It set");
    for row in rows {
        assert_eq!(row.path.as_deref(), Some(path.as_str()), "{row:?}");
        assert_eq!(
            row.state.get("tab").map(Vec::as_slice),
            Some(&["trace".to_owned()][..])
        );
        assert!(row.state.contains_key("entry"), "at its step: {row:?}");
        assert!(
            matches!(row.cells[3], Some(ViewValue::Length { .. })),
            "{row:?}"
        );
        assert!(
            matches!(&row.cells[6], Some(ViewValue::Mono { text }) if !text.is_empty()),
            "what it set: {row:?}"
        );
    }
    assert!(
        rows.iter()
            .any(|row| row.tone == Some(knobas_source::Tone::Err)),
        "the failed step in its tone: {rows:?}"
    );
    assert!(
        rows.iter().any(
            |row| matches!(&row.cells[5], Some(ViewValue::Chips { chips }) if chips.len() == 2)
        ),
        "a lift's two calls: {rows:?}"
    );
    let (_, link, foot, log) = named("What the server logged for it").expect("the log's panel");
    assert_eq!(link.as_ref().map(|l| l.label.as_str()), Some("every entry"));
    assert!(foot.is_none(), "knobas says its count line");
    let Block::Timeline { entries, .. } = &**log else {
        panic!("the log is a timeline: {log:?}");
    };
    assert!(!entries.is_empty() && entries.len() <= 12, "{entries:?}");
    assert!(
        entries.iter().all(|e| e.label.starts_with("step ")),
        "{entries:?}"
    );
    let dialog = view.every_block().into_iter().find_map(|b| match b {
        Block::Picture {
            dialog: Some(_),
            file,
            ..
        } => Some(file.key.clone()),
        _ => None,
    });
    let inline = view.every_block().into_iter().find_map(|b| match b {
        Block::Picture {
            dialog: None, file, ..
        } => Some(file.key.clone()),
        _ => None,
    });
    assert!(
        dialog.is_some() && dialog == inline,
        "the model inline, the dialog's copy: {dialog:?} {inline:?}"
    );
    assert!(
        dialog.is_some_and(|key| key.ends_with("-upright")),
        "the upright picture"
    );
    let (sub, link, foot, calls) =
        named("What started it and what it started").expect("the call tree's panel");
    assert!(sub.is_none() && link.is_none() && foot.is_none());
    assert!(
        matches!(&**calls, Block::CallTree { rows } if !rows.is_empty()),
        "{calls:?}"
    );
    let lane = view.every_block().into_iter().find_map(|b| match b {
        Block::Table {
            id, rows, columns, ..
        } if id == "lane" => Some((rows.clone(), columns.clone())),
        _ => None,
    });
    let (lane, columns) = lane.expect("the lane's table");
    // The step each stands at, at the row's end (#3014, 1.21.0).
    let step = columns.last().expect("its columns");
    assert_eq!(
        (step.kind, step.align.as_deref()),
        (knobas_source::table::ColumnKind::Text, Some("end"))
    );
    let page = source.descriptor().roles[0].page.clone();
    let keys = page.expect("the fixture has the page").state_keys;
    assert_eq!(view.check_table_cells(&keys), Ok(()));
    assert!(!lane.is_empty(), "other transfers of the lane");
    for row in &lane {
        assert_ne!(
            row.path.as_deref(),
            Some(path.as_str()),
            "each another transfer"
        );
        assert_eq!(
            row.state.get("tab").map(Vec::as_slice),
            Some(&["trace".to_owned()][..])
        );
    }

    // A done one opens with a lead of plain words.
    let done = first_in(source.as_ref(), "done").await;
    let view = read(PageAddress::new(PAGE, format!("transfer/{}", done.key))).await;
    let lead = view.sections[0].blocks.iter().find_map(|b| match b {
        Block::Lead { text } => Some(text.clone()),
        _ => None,
    });
    let lead = lead.expect("a lead");
    assert!(lead.ends_with("No step reported a problem."), "{lead}");
}

/// What a transfer's row says of its times (#2817): its *Started* instant,
/// and its *Took* in an *Overview*'s words, `so far` where it counts on.
fn times_of(row: &knobas_source::table::TableRow) -> (String, String) {
    use knobas_source::view::ViewValue;
    // From 1.16.0 the run's span stands where *Started* stood (#2941).
    let (Some(ViewValue::Instant { at }) | Some(ViewValue::Span { from: at, .. })) = &row.cells[8]
    else {
        panic!("Started: {row:?}");
    };
    let Some(ViewValue::Duration { seconds, since }) = &row.cells[9] else {
        panic!("Took: {row:?}");
    };
    let (m, s) = (seconds / 60, seconds % 60);
    assert!(m < 60, "under an hour at noon: {seconds}");
    let words = if m == 0 {
        format!("{s} s")
    } else {
        format!("{m} min {s} s")
    };
    let so_far = if since.is_some() { " so far" } else { "" };
    (at.clone(), format!("{words}{so_far}"))
}

/// A write moves the transfer on (#2790): a retried transfer walks its steps
/// by the clock from the write's instant and rests `done`, in the page, a
/// refresh and a run from the cursor alike; *Pause* holds a running one at
/// its step however the clock moves, and *Resume* lets it walk on to rest.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_written_transfer_walks_on_by_the_clock_and_comes_to_rest() {
    use knobas_source::WriteOp;
    let source = movable_yard("2026-12-01T12:00:00Z");
    let act = |entity: &str, id: &str| WriteOp::SourceAction {
        entity: entity.to_owned(),
        id: id.to_owned(),
        fields: std::collections::BTreeMap::new(),
    };
    let mut sink = knobas_source::contract::VecSink(Vec::new());
    let cursor = source.sync(None, &mut sink).await.expect("synced");

    // One that failed before its last step, so its walk has steps to take.
    let mut before_last = None;
    for row in yard_rows(source.as_ref()).await {
        let entity = row.entity.clone().unwrap();
        if word(&row, 0) != "failed" {
            continue;
        }
        let knobas_source::RefreshAnswer::Item(item) =
            source.refresh(&entity).await.expect("refreshed")
        else {
            continue;
        };
        if item.payload["step"].as_u64() < item.payload["steps"].as_u64() {
            before_last = Some(row);
            break;
        }
    }
    let failed = before_last.expect("a transfer that failed before its last step");
    let retried = failed.entity.clone().unwrap();
    let (_, stop, _) = refreshed_state(source.as_ref(), &retried).await;
    source
        .write(act(&retried, "retry_transfer"))
        .await
        .expect("it lands");
    assert_eq!(
        refreshed_state(source.as_ref(), &retried).await,
        ("running".to_owned(), stop, false),
        "it runs its failed step again"
    );
    let trace = trace_of(source.as_ref(), &failed.key).await;
    let tail: Vec<&str> = trace.iter().rev().take(2).map(|e| e.3.as_str()).collect();
    assert!(
        tail[1] == "Retried by the reader" && tail[0].starts_with("Step "),
        "{trace:?}"
    );

    let running = first_in(source.as_ref(), "running").await;
    let paused = running.entity.clone().unwrap();
    source
        .write(act(&paused, "pause_transfer"))
        .await
        .expect("it lands");
    let held = refreshed_state(source.as_ref(), &paused).await;

    ahead(source.as_ref(), 120).await;
    assert_eq!(
        refreshed_state(source.as_ref(), &retried).await.0,
        "done",
        "a retried transfer rests"
    );
    assert!(
        refreshed_state(source.as_ref(), &retried).await.2,
        "it finished"
    );
    let row = yard_rows(source.as_ref())
        .await
        .into_iter()
        .find(|r| r.key == failed.key)
        .expect("still held");
    assert_eq!(word(&row, 0), "done");
    let mut sink = knobas_source::contract::VecSink(Vec::new());
    source.sync(Some(cursor), &mut sink).await.expect("a run");
    let ran = sink
        .0
        .iter()
        .find(|item| item.entity.to_string() == retried)
        .expect("the run hands the retried transfer");
    assert_eq!(ran.payload["state"], "done");
    // It walked: after the write, a heading for its failed step and each
    // after it, in order, then the rest.
    let trace = trace_of(source.as_ref(), &failed.key).await;
    let after: Vec<&str> = trace
        .iter()
        .map(|e| e.3.as_str())
        .skip_while(|what| *what != "Retried by the reader")
        .skip(1)
        .collect();
    let (rest, headings) = after.split_last().expect("entries after the write");
    let steps = trace[0]
        .3
        .rsplit(' ')
        .next()
        .unwrap()
        .parse::<u64>()
        .unwrap();
    let walked: Vec<String> = (stop..=steps)
        .map(|n| format!("Step {n} of {steps}"))
        .collect();
    assert_eq!(
        headings,
        walked.iter().map(String::as_str).collect::<Vec<_>>(),
        "{trace:?}"
    );
    assert_eq!(*rest, "Done");
    assert_eq!(trace.last().unwrap().2, Tone::Ok);
    assert_eq!(
        refreshed_state(source.as_ref(), &paused).await,
        held,
        "a paused transfer stays where it was paused"
    );

    source
        .write(act(&paused, "resume_transfer"))
        .await
        .expect("it lands");
    assert_eq!(refreshed_state(source.as_ref(), &paused).await.0, "running");
    ahead(source.as_ref(), 240).await;
    assert_eq!(
        refreshed_state(source.as_ref(), &paused).await.0,
        "done",
        "a resumed transfer rests"
    );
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
    // From the 1.17.0 build the words read are those asked of the server, `ask` (#2974).
    let (rows, _, _) = narrowed(source.as_ref(), &[("ask", &[key.as_str()])]).await;
    assert_eq!(rows.iter().map(|r| &r.key).collect::<Vec<_>>(), [key]);

    let (rows, _, _) = narrowed(source.as_ref(), &[("range", &["5m"])]).await;
    assert!(
        !rows.is_empty() && rows.len() < all.len(),
        "{} of {}",
        rows.len(),
        all.len()
    );

    let (rows, no_match, _) = narrowed(source.as_ref(), &[("ask", &["no-such-transfer"])]).await;
    assert!(rows.is_empty());
    assert_eq!(
        no_match.as_deref(),
        Some("Searched every transfer of the last 30 minutes: none matches.")
    );
}

/// The yard's search offers its field from the 1.12.0 build on (#2824): a
/// choice on `in`, a key the page names, *Key* unset and *Container* on
/// `container`, which battery clause 41 passes. Chosen, the words typed are
/// matched against a transfer's container, not its key. The 1.11.0 build
/// offers no choice and names no `in`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_yard_s_search_offers_its_field_in_1_12_and_not_before() {
    use knobas_source::view::ViewValue;
    let keys = |adapter: &WasmAdapter| -> Vec<String> {
        adapter
            .template()
            .roles
            .into_iter()
            .find_map(|claim| claim.page)
            .expect("the page")
            .state_keys
    };
    let search_of = |filters: Block| {
        let Block::Filters { search, .. } = filters else {
            unreachable!()
        };
        search.expect("a search")
    };

    let adapter = knobas_wasm_host::load_fixture();
    let source = yard(&adapter, at_noon());
    let (all, _, filters) = narrowed(source.as_ref(), &[]).await;
    let page_keys = keys(&adapter);
    // The whole view: from 1.17.0 the search's `ask` stands beside the table's searched columns (#2974).
    let view = source
        .page_view(&PageAddress::new(PAGE, ""))
        .await
        .expect("the read crosses")
        .expect("the fixture has the page");
    view.check_search_fields(&page_keys)
        .expect("clause 41 passes the fixture's choice");
    let field = search_of(filters)
        .field
        .expect("a choice of field from 1.12.0");
    assert_eq!(field.key, "in");
    assert_eq!(
        field
            .options
            .iter()
            .map(|o| (o.label.as_str(), o.value.as_deref()))
            .collect::<Vec<_>>(),
        [("Key", None), ("Container", Some("container"))]
    );

    // A part of one row's container, lowercased: no key holds it.
    let Some(ViewValue::Mono { text }) = &all[5].cells[2] else {
        panic!("a container cell: {:?}", all[5].cells[2]);
    };
    let words = text[..7].to_lowercase();
    let (rows, _, _) = narrowed(
        source.as_ref(),
        &[("in", &["container"]), ("ask", &[words.as_str()])],
    )
    .await;
    assert!(
        rows.iter().any(|r| r.key == all[5].key),
        "{words:?} finds {} by its container: {rows:?}",
        all[5].key
    );
    let (rows, _, _) = narrowed(source.as_ref(), &[("ask", &[words.as_str()])]).await;
    assert!(rows.is_empty(), "{words:?} is in no key: {rows:?}");

    let older = knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component_v1_11());
    let (_, _, filters) = narrowed(yard(&older, at_noon()).as_ref(), &[]).await;
    assert_eq!(search_of(filters).field, None, "1.11.0 offers no choice");
    assert!(!keys(&older).contains(&"in".to_owned()));
}

/// The yard's list narrows as the reader types from the 1.17.0 build on
/// (#2974): *Transfer*, *Container*, *Lane and flow*, *At* and *Seal and
/// gang* are searched, the last a pairs cell of a transfer's seal and gang,
/// the gang empty while it waits; the search's key `q` is not a key the page
/// names, and its way on, `ask`, is, with its field beside it, and the words
/// asked narrow the table as `q`'s did. The table says how many rows the
/// yard and its log hold for the view state. Clauses 41 and 48 pass the
/// view. The 1.16.0 build narrows by a read, as before: `q` named, no `ask`,
/// no column searched, no total and no pairs.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_yard_s_list_narrows_as_the_reader_types_from_1_17() {
    use knobas_source::view::{ColumnKind, ViewValue};
    let keys = |adapter: &WasmAdapter| -> Vec<String> {
        adapter
            .template()
            .roles
            .into_iter()
            .find_map(|claim| claim.page)
            .expect("the page")
            .state_keys
    };
    let read = async |source: &dyn Source, state: &[(&str, &[&str])]| {
        let mut address = PageAddress::new(PAGE, "");
        for (key, values) in state {
            address.state.insert(
                (*key).to_owned(),
                values.iter().map(|v| (*v).to_owned()).collect(),
            );
        }
        source
            .page_view(&address)
            .await
            .expect("the read crosses")
            .expect("the fixture has the page")
    };
    let adapter = knobas_wasm_host::load_fixture();
    let page_keys = keys(&adapter);
    assert!(!page_keys.contains(&"q".to_owned()), "{page_keys:?}");
    assert!(page_keys.contains(&"ask".to_owned()), "{page_keys:?}");
    let source = yard(&adapter, at_noon());
    let view = read(source.as_ref(), &[]).await;
    assert!(view.narrowed_locally());
    assert_eq!(view.check_search_fields(&page_keys), Ok(()));
    assert_eq!(view.check_table_cells(&page_keys), Ok(()));
    let blocks = &view.sections[0].blocks;
    let Some(Block::Filters {
        search: Some(search),
        ..
    }) = blocks.iter().find(|b| matches!(b, Block::Filters { .. }))
    else {
        panic!("a search: {view:?}");
    };
    assert_eq!(search.key, "q");
    let ask = search.ask.as_ref().expect("the way on");
    assert_eq!(
        (ask.key.as_str(), ask.label.as_str()),
        ("ask", "Ask the server for a transfer")
    );
    assert_eq!(search.field.as_ref().map(|f| f.key.as_str()), Some("in"));
    let Some(Block::Table {
        columns,
        rows,
        total,
        ..
    }) = blocks.last()
    else {
        panic!("a table: {view:?}");
    };
    let searched: Vec<&str> = columns
        .iter()
        .filter(|c| c.searched)
        .map(|c| c.label.as_str())
        .collect();
    assert_eq!(
        searched,
        [
            "Transfer",
            "Container",
            "Lane and flow",
            "At",
            "Seal and gang"
        ]
    );
    // In *Manifest*'s place.
    let pairs_at = 7;
    assert_eq!(
        (columns[pairs_at].label.as_str(), columns[pairs_at].kind),
        ("Seal and gang", ColumnKind::Pairs)
    );
    let pairs = |row: &knobas_source::table::TableRow| match &row.cells[pairs_at] {
        Some(ViewValue::Pairs { pairs }) => pairs
            .iter()
            .map(|p| (p.name.clone(), p.value.clone()))
            .collect::<Vec<_>>(),
        other => panic!("a pairs cell: {other:?}"),
    };
    let waiting = rows
        .iter()
        .find(|row| word(row, 0) == "waiting")
        .expect("a waiting transfer at noon");
    let running = rows
        .iter()
        .find(|row| word(row, 0) == "running")
        .expect("a running transfer at noon");
    for (row, gang) in [(waiting, None), (running, Some(()))] {
        let said = pairs(row);
        assert_eq!(
            said.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(),
            ["seal", "gang"]
        );
        assert!(said[0].1.starts_with("SL-"), "{said:?}");
        assert_eq!(said[1].1.is_empty(), gang.is_none(), "{} {said:?}", row.key);
    }
    assert_eq!(
        *total,
        Some(rows.len() as u64),
        "the yard's range holds no log row"
    );
    // Read to the log's start, the rows held and those past them are the total, with words asked of the server and
    // without.
    for state in [
        &[("range", &["2h"][..])][..],
        &[("range", &["2h"][..]), ("ask", &["rail"][..])][..],
    ] {
        let longer = read(source.as_ref(), state).await;
        let Some(Block::Table { rows, total, .. }) = longer.sections[0].blocks.last() else {
            panic!("a table");
        };
        let mut address = PageAddress::new(PAGE, "");
        for (key, values) in state {
            address.state.insert(
                (*key).to_owned(),
                values.iter().map(|v| (*v).to_owned()).collect(),
            );
        }
        let last = rows.last().map_or("", |row| row.key.as_str());
        let past = source
            .page_older(&address, "", last, 10_000)
            .await
            .expect("the read crosses")
            .expect("the yard reads its log");
        assert!(!past.is_empty(), "two hours reach into the log: {state:?}");
        assert_eq!(
            *total,
            Some((rows.len() + past.len()) as u64),
            "the rows held and the log's past them: {state:?}"
        );
    }

    let key = &rows[5].key;
    let (asked, _, _) = narrowed(source.as_ref(), &[("ask", &[key.as_str()])]).await;
    assert_eq!(asked.iter().map(|r| &r.key).collect::<Vec<_>>(), [key]);

    let older = knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component_v1_16());
    let older_keys = keys(&older);
    assert!(older_keys.contains(&"q".to_owned()));
    assert!(!older_keys.contains(&"ask".to_owned()));
    let then = read(yard(&older, at_noon()).as_ref(), &[]).await;
    assert!(!then.narrowed_locally());
    let blocks = &then.sections[0].blocks;
    let Some(Block::Filters {
        search: Some(search),
        ..
    }) = blocks.iter().find(|b| matches!(b, Block::Filters { .. }))
    else {
        panic!("a search");
    };
    assert_eq!(search.ask, None);
    let Some(Block::Table { columns, total, .. }) = blocks.last() else {
        panic!("a table");
    };
    assert_eq!(*total, None);
    assert!(
        columns
            .iter()
            .all(|c| !c.searched && c.kind != ColumnKind::Pairs)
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
    let older = knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component_v1_8());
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
        let adapter = knobas_wasm_host::load_fixture_at(&path);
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

/// From 1.18.0 (#3019), an earlier settings version's row in the history
/// offers a *Preview* link (`version=<n>`), and opening it answers the form
/// with that version's differing values as `proposed`, a `proposal` naming
/// where they come from and its `dismiss` state, and any secret that changed
/// since in `unchanged_secrets`. A 1.17.0 component offers none of it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_earlier_version_s_preview_fills_proposed_values_and_names_changed_secrets() {
    use knobas_source::direct::{DirectAction, DirectField};
    use knobas_source::passwords::SecretText;
    use knobas_source::view::{FormKind, FormProposal};

    let settings_at = |version: Option<&str>| {
        let mut address = PageAddress::new(PAGE, "");
        address.state.insert("scope".into(), vec!["reefer".into()]);
        address.state.insert("tab".into(), vec!["settings".into()]);
        if let Some(version) = version {
            address
                .state
                .insert("version".into(), vec![version.to_owned()]);
        }
        address
    };

    let source = yard(&knobas_wasm_host::load_fixture(), at_noon());
    // Save a speed limit AND a new gate code via direct save so Version 1
    // differs in both a plain field and the secret.
    let answer = source
        .direct_action(DirectAction {
            id: "save_lane_settings".into(),
            entity: "yard:lane-reefer".into(),
            address: None,
            fields: vec![
                DirectField::Plain {
                    id: "speed".into(),
                    read: "25".into(),
                    edited: "30".into(),
                },
                DirectField::Secret {
                    id: "gate".into(),
                    set: true,
                    edited: Some(SecretText::new("new-code-99")),
                },
            ],
        })
        .await
        .expect("direct save lands");
    assert!(
        matches!(answer, knobas_source::direct::DirectAnswer::Done { .. }),
        "{answer:?}"
    );

    let plain = source.page_view(&settings_at(None)).await.unwrap().unwrap();
    let Some(Block::Table { rows, .. }) = plain
        .every_block()
        .into_iter()
        .find(|b| matches!(b, Block::Table { .. }))
    else {
        panic!("the history table: {plain:?}");
    };
    let v1 = rows.iter().find(|r| r.key == "Version 1").expect("v1 row");
    assert_eq!(v1.links.len(), 1, "Version 1 offers Preview: {v1:?}");
    assert_eq!(v1.links[0].label, "Preview");
    assert_eq!(
        v1.links[0].state.get("version"),
        Some(&vec!["1".to_owned()])
    );
    let v2 = rows.iter().find(|r| r.key == "Version 2").expect("v2 row");
    assert!(v2.links.is_empty(), "current version offers no Preview");

    // Opening Preview on Version 1 answers proposed speed 25 and unchanged secret gate.
    let preview = source
        .page_view(&settings_at(Some("1")))
        .await
        .unwrap()
        .unwrap();
    let keys: Vec<String> = source
        .descriptor()
        .roles
        .iter()
        .find_map(|r| r.page.as_ref().map(|p| p.state_keys.clone()))
        .unwrap_or_default();
    assert_eq!(preview.check_form_proposals(&keys), Ok(()));
    let Some(Block::Form {
        fields, proposal, ..
    }) = preview.every_block().last().copied()
    else {
        panic!("the tab ends in its form: {preview:?}");
    };
    assert_eq!(
        proposal.as_ref(),
        Some(&FormProposal {
            from: "The values of version 1.".into(),
            dismiss: Some(
                [
                    ("scope".to_owned(), vec!["reefer".to_owned()]),
                    ("tab".to_owned(), vec!["settings".to_owned()]),
                ]
                .into()
            ),
            unchanged_secrets: vec!["gate".into()],
        })
    );
    let speed = fields.iter().find(|f| f.id == "speed").unwrap();
    assert_eq!(
        speed.kind,
        FormKind::Number {
            value: "30".into(),
            proposed: Some("25".into()),
        }
    );
    let name = fields.iter().find(|f| f.id == "name").unwrap();
    assert!(
        !name.kind.has_proposed(),
        "unchanged field carries no proposed"
    );

    // The frozen 1.17.0 fixture offers no Preview link and no proposal.
    let older = yard(
        &knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component_v1_17()),
        at_noon(),
    );
    older
        .write(knobas_source::WriteOp::SourceAction {
            entity: "yard:lane-reefer".into(),
            id: "save_lane_settings".into(),
            fields: [("speed".into(), "30".into())].into(),
        })
        .await
        .expect("1.17 save");
    let older_view = older
        .page_view(&settings_at(Some("1")))
        .await
        .unwrap()
        .unwrap();
    let Some(Block::Table { rows: old_rows, .. }) = older_view
        .every_block()
        .into_iter()
        .find(|b| matches!(b, Block::Table { .. }))
    else {
        panic!("1.17 history table");
    };
    assert!(
        old_rows.iter().all(|r| r.links.is_empty()),
        "1.17 offers no Preview links"
    );
    let Some(Block::Form {
        fields: old_fields,
        proposal: old_proposal,
        ..
    }) = older_view.every_block().last().copied()
    else {
        panic!("1.17 form");
    };
    assert_eq!(*old_proposal, None);
    assert!(old_fields.iter().all(|f| !f.kind.has_proposed()));
}

/// From 1.19.0 (#3041), a yard table row whose own state is `done` (`ok`) over
/// a failed descendant carries `below` on its `state` cell in both `page_view`
/// and `page_rows`, while the frozen 1.18.0 build leaves `below` out.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_table_state_cell_carries_below_from_1_19() {
    use knobas_source::Tone;
    use knobas_source::call_tree::CallState;

    // At noon, rail-19956957 (done) -> feeder-39913915 (done) -> reefer-89806310 (failed);
    // feeder-39913914 (done) has only done reefers under it.
    const DONE_RAIL: &str = "rail-19956957";
    const BAD_FEEDER: &str = "feeder-39913915";
    const OK_FEEDER: &str = "feeder-39913914";

    let source = yard(&knobas_wasm_host::load_fixture(), at_noon());
    let view = source
        .page_view(&PageAddress::new(PAGE, ""))
        .await
        .expect("the read")
        .expect("a view");
    let descriptor = source.descriptor();
    let keys = &descriptor
        .roles
        .iter()
        .find(|claim| claim.role == PAGE)
        .unwrap()
        .page
        .as_ref()
        .unwrap()
        .state_keys;
    assert_eq!(view.check_table_cells(keys), Ok(()));
    let expected = Some(CallState {
        word: "1 failed under it".into(),
        tone: Tone::Err,
    });
    let state_of = |rows: &[knobas_source::table::TableRow], key: &str| {
        let row = rows
            .iter()
            .find(|r| r.key == key)
            .unwrap_or_else(|| panic!("row {key} in yard"));
        match &row.cells[0] {
            Some(knobas_source::view::ViewValue::State { word, tone, below }) => {
                (word.clone(), *tone, below.clone())
            }
            other => panic!("state cell on {key}: {other:?}"),
        }
    };
    let rows = rows_of(&view);
    assert_eq!(
        state_of(&rows, DONE_RAIL),
        ("done".into(), Tone::Ok, expected.clone())
    );
    assert_eq!(
        state_of(&rows, BAD_FEEDER),
        ("done".into(), Tone::Ok, expected.clone())
    );
    assert_eq!(state_of(&rows, OK_FEEDER), ("done".into(), Tone::Ok, None));

    // `page_rows` carries the same `below` on rows read by key.
    let by_key = source
        .page_rows(
            &PageAddress::new(PAGE, ""),
            "",
            &[DONE_RAIL.to_owned(), OK_FEEDER.to_owned()],
        )
        .await
        .expect("page_rows")
        .expect("some rows");
    assert_eq!(
        state_of(&by_key, DONE_RAIL),
        ("done".into(), Tone::Ok, expected)
    );
    assert_eq!(
        state_of(&by_key, OK_FEEDER),
        ("done".into(), Tone::Ok, None)
    );

    // The frozen 1.18.0 fixture omits `below` on every table row.
    let v1_18 = knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component_v1_18());
    let older = yard(&v1_18, at_noon());
    let older_view = older
        .page_view(&PageAddress::new(PAGE, ""))
        .await
        .expect("1.18 read")
        .expect("1.18 view");
    assert_eq!(
        state_of(&rows_of(&older_view), DONE_RAIL),
        ("done".into(), Tone::Ok, None)
    );
}
