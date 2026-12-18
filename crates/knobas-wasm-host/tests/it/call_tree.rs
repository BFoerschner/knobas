//! A transfer's call tree over the fixture component (#2982, 1.17.0): what
//! started it, what it started, and a branch read when a row is opened.

use knobas_source::Source;
use knobas_source::call_tree::CallRow;
use knobas_source::page::PageAddress;
use knobas_source::view::{Block, SourceView};

use crate::pages::{at_noon, yard};

const PAGE: &str = "wasm-fixture:survey-desk";

/// Three levels down at noon: rail 19956958 started feeder 39913916, which
/// started reefer 89806311, three minutes before noon, all at one instant.
const RAIL: &str = "rail-19956958";
const FEEDER: &str = "feeder-39913916";
const REEFER: &str = "reefer-89806311";

fn the_tree(view: &SourceView) -> &[CallRow] {
    view.every_block()
        .into_iter()
        .find_map(|block| match block {
            Block::CallTree { rows } => Some(rows.as_slice()),
            _ => None,
        })
        .expect("a transfer's overview draws its call tree")
}

fn keys(rows: &[CallRow]) -> Vec<&str> {
    rows.iter().map(|row| row.key.as_str()).collect()
}

/// Criterion 1: a transfer three levels down shows the way from the top to
/// it, itself marked, and what it started; the rest is unsent, counted.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_transfer_three_levels_down_shows_the_way_to_it_and_what_it_started() {
    let source = yard(&knobas_wasm_host::load_fixture(), at_noon());
    let address = PageAddress::new(PAGE, format!("transfer/{REEFER}"));
    let view = source
        .page_view(&address)
        .await
        .expect("the read")
        .expect("a view");
    let tree = the_tree(&view);
    assert_eq!(view.check_call_trees(&["tab".to_owned()]), Ok(()));
    assert_eq!(keys(tree), [RAIL], "the top, nothing above it");
    let rail = &tree[0];
    assert_eq!(keys(&rail.rows), [FEEDER, "feeder-39913917"]);
    assert_eq!(
        rail.rows[1].unsent.as_ref().and_then(|u| u.count),
        Some(2),
        "the feeder off the way says its two reefers are not sent"
    );
    let feeder = &rail.rows[0];
    assert_eq!(
        keys(&feeder.rows),
        [REEFER, "reefer-89806312", "reefer-89806313"]
    );
    let reefer = &feeder.rows[0];
    assert!(reefer.here, "the item the page shows is marked");
    assert!(!rail.here && !feeder.here);
    let chip = reefer.chip.as_ref().expect("a chip");
    assert_eq!(
        (chip.context.as_str(), chip.path.as_deref()),
        ("Reefer lane", Some(format!("transfer/{REEFER}").as_str()))
    );
    assert_eq!(
        reefer.quiet.len(),
        2,
        "when it started and how long it took"
    );
    // What it started: its boxes, one row of 130, not sent.
    assert_eq!(keys(&reefer.rows), [format!("{REEFER}/boxes").as_str()]);
    let group = &reefer.rows[0];
    assert_eq!(group.chip.as_ref().and_then(|c| c.count), Some(130));
    assert_eq!(group.unsent.as_ref().and_then(|u| u.count), Some(130));
}

/// A branch read answers a row's children: the 130 boxes of the group, and a
/// feeder's reefers, each with what it started unsent.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn opening_a_row_reads_its_children() {
    let source = yard(&knobas_wasm_host::load_fixture(), at_noon());
    let address = PageAddress::new(PAGE, format!("transfer/{REEFER}"));
    let boxes = source
        .page_branch(&address, &format!("{REEFER}/boxes"))
        .await
        .expect("the read")
        .expect("the fixture reads branches");
    assert_eq!(boxes.len(), 130);
    assert_eq!(
        knobas_source::call_tree::check_rows("the boxes", &boxes, &[], false),
        Ok(())
    );
    let reefers = source
        .page_branch(&address, "feeder-39913917")
        .await
        .expect("the read")
        .expect("the fixture reads branches");
    assert_eq!(
        keys(&reefers),
        ["reefer-89806314", "reefer-89806315"],
        "reefers 314 and 315 start in feeder 39913917's 45 s, 316 at its end"
    );
    assert!(reefers.iter().all(|row| row.unsent.is_some() && !row.here));
}

/// A component built against 1.16.0 exports no `page-branches`: no branch
/// read, and no tree on its transfer's overview.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_component_before_1_17_reads_no_branch_and_draws_no_tree() {
    let adapter = knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component_v1_16());
    let source = yard(&adapter, at_noon());
    let address = PageAddress::new(PAGE, format!("transfer/{REEFER}"));
    assert_eq!(
        source
            .page_branch(&address, FEEDER)
            .await
            .expect("the default"),
        None
    );
    let view = source.page_view(&address).await.unwrap().unwrap();
    assert!(
        view.every_block()
            .iter()
            .all(|block| !matches!(block, Block::CallTree { .. }))
    );
}

/// From 1.19.0 (#3039), a row that ended well over a failed descendant
/// carries `below` in `err`, both on the open way and on an unsent row, and
/// across branch reads; a frozen 1.18.0 component leaves `below` out.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_row_that_ended_well_over_a_failed_descendant_carries_below_from_1_19() {
    use knobas_source::Tone;
    use knobas_source::call_tree::CallState;

    // At noon, rail-19956957 (done) -> feeder-39913915 (done) -> reefer-89806310 (failed).
    const DONE_RAIL: &str = "rail-19956957";
    const DONE_FEEDER: &str = "feeder-39913915";
    const FAILED_REEFER: &str = "reefer-89806310";

    let source = yard(&knobas_wasm_host::load_fixture(), at_noon());
    let view = source
        .page_view(&PageAddress::new(PAGE, format!("transfer/{DONE_RAIL}")))
        .await
        .expect("the read")
        .expect("a view");
    assert_eq!(view.check_call_trees(&["tab".to_owned()]), Ok(()));
    let tree = the_tree(&view);
    let rail = &tree[0];
    assert_eq!(rail.key, DONE_RAIL);
    assert_eq!(
        rail.state,
        Some(CallState {
            word: "done".into(),
            tone: Tone::Ok,
        })
    );
    let expected = Some(CallState {
        word: "1 failed under it".into(),
        tone: Tone::Err,
    });
    assert_eq!(
        rail.below, expected,
        "a top transfer that ended well says one failed under it"
    );
    let ok_feeder = rail
        .rows
        .iter()
        .find(|row| row.key == "feeder-39913914")
        .expect("sibling feeder");
    assert_eq!(ok_feeder.below, None, "nothing failed or waits under it");
    let bad_feeder = rail
        .rows
        .iter()
        .find(|row| row.key == DONE_FEEDER)
        .expect("feeder over the failed reefer");
    assert_eq!(
        bad_feeder.state,
        Some(CallState {
            word: "done".into(),
            tone: Tone::Ok,
        })
    );
    assert!(bad_feeder.unsent.is_some());
    assert_eq!(
        bad_feeder.below, expected,
        "an unsent row carries `below` without opening its branch"
    );

    // Reading the branch under the feeder finds the failed reefer itself (own state err, no below).
    let reefers = source
        .page_branch(
            &PageAddress::new(PAGE, format!("transfer/{DONE_RAIL}")),
            DONE_FEEDER,
        )
        .await
        .expect("branch read")
        .expect("the fixture reads branches");
    assert_eq!(
        knobas_source::call_tree::check_rows("the reefers", &reefers, &[], false),
        Ok(())
    );
    let failed = reefers
        .iter()
        .find(|row| row.key == FAILED_REEFER)
        .expect("failed reefer");
    assert_eq!(
        failed.state,
        Some(CallState {
            word: "failed".into(),
            tone: Tone::Err,
        })
    );
    assert_eq!(failed.below, None);

    // The frozen 1.18.0 fixture omits `below` on every row.
    let v1_18 = knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component_v1_18());
    let older = yard(&v1_18, at_noon());
    let older_view = older
        .page_view(&PageAddress::new(PAGE, format!("transfer/{DONE_RAIL}")))
        .await
        .expect("1.18 read")
        .expect("1.18 view");
    let older_tree = the_tree(&older_view);
    assert!(
        older_tree
            .iter()
            .flat_map(CallRow::every_row)
            .all(|row| row.below.is_none()),
        "a 1.18.0 component carries no `below`"
    );
}

/// From 1.21.0 (#3014) a row says how long it took to the millisecond: a
/// transfer's beside its start, a running one's counting on from it, and a
/// box's in a branch read. A 1.20.0 build's says whole seconds, and no box
/// says one.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_row_says_its_length_to_the_millisecond_from_1_21() {
    use knobas_source::view::ViewValue;
    let address = PageAddress::new(PAGE, format!("transfer/{REEFER}"));
    let quiet = async |source: &dyn Source| {
        let view = source.page_view(&address).await.expect("the read");
        let view = view.expect("a view");
        assert_eq!(view.check_call_trees(&["tab".to_owned()]), Ok(()));
        let reefer = the_tree(&view)[0].rows[0].rows[0].clone();
        assert!(reefer.here);
        let boxes = source
            .page_branch(&address, &format!("{REEFER}/boxes"))
            .await
            .expect("the read")
            .expect("the fixture reads branches");
        (reefer.quiet, boxes[9].quiet.clone())
    };
    let (took, weighed) = quiet(&*yard(&knobas_wasm_host::load_fixture(), at_noon())).await;
    assert!(
        matches!(took[1], ViewValue::Length { ms, .. } if ms > 0 && ms % 1_000 == 0),
        "{took:?}"
    );
    assert_eq!(
        weighed[1],
        ViewValue::Length {
            ms: 842,
            since: None
        }
    );
    let older = knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component_v1_20());
    let (took, weighed) = quiet(&*yard(&older, at_noon())).await;
    assert!(matches!(took[1], ViewValue::Duration { .. }), "{took:?}");
    assert_eq!(weighed.len(), 1, "{weighed:?}");
}
