//! *Step by step*'s open step through the app's commands (spec #2939, #2942,
//! #2943), the fixture installed: the step is the page's to write in the
//! address, under the key the block names, and knobas asks the source nothing
//! for it. What knobas holds draws the transfer with any step open, the way
//! the page draws an address it comes back to (Back, a reload, a new window)
//! before the source answers, and the fixture counts no view asked of it.

use knobas_source::page::PageAddress;
use knobas_source::view::{Block, ValueColumn};

use crate::loose_files::{PAGE, Yard, yard};

/// Transfer `key`'s address on tab `tab`, with `step` open where given.
fn at(key: &str, tab: &str, step: Option<u64>) -> PageAddress {
    let mut address = PageAddress::new(PAGE, format!("transfer/{key}"));
    address.state.insert("tab".into(), vec![tab.into()]);
    if let Some(step) = step {
        address.state.insert("step".into(), vec![step.to_string()]);
    }
    address
}

/// The pick key and the columns of the *Variables* block of `view`.
fn steps_of(view: &knobas_source::view::SourceView) -> (Option<String>, Vec<ValueColumn>) {
    view.every_block()
        .into_iter()
        .find_map(|block| match block {
            Block::ValuesByStep { pick, columns, .. } => Some((pick.clone(), columns.clone())),
            _ => None,
        })
        .expect("Variables draws its values")
}

/// The keys of the yard's transfers, as its table draws them.
async fn transfers(y: &Yard) -> Vec<String> {
    let yard = y.view(&PageAddress::new(PAGE, "")).await;
    yard.every_block()
        .into_iter()
        .filter_map(|block| match block {
            Block::Table { rows, .. } => {
                Some(rows.iter().map(|row| row.key.clone()).collect::<Vec<_>>())
            }
            _ => None,
        })
        .flatten()
        .collect()
}

/// A transfer of the yard at noon whose *Variables* is a window of a longer
/// record, with the columns of the window it opens on, read once.
async fn a_windowed_run(y: &Yard) -> (String, Vec<ValueColumn>) {
    for key in transfers(y).await {
        let view = y.view(&at(&key, "variables", None)).await;
        let windowed = view.every_block().into_iter().any(|block| {
            matches!(
                block,
                Block::ValuesByStep {
                    window: Some(_),
                    ..
                }
            )
        });
        if windowed {
            return (key, steps_of(&view).1);
        }
    }
    panic!("the yard holds a long tally at noon");
}

/// A transfer of the yard at noon whose run has more than ten steps and
/// passes, with its columns, read once.
async fn a_long_run(y: &Yard) -> (String, Vec<ValueColumn>) {
    for key in transfers(y).await {
        let (pick, columns) = steps_of(&y.view(&at(&key, "variables", None)).await);
        assert_eq!(pick.as_deref(), Some("step"));
        if columns.len() > 10 {
            return (key, columns);
        }
    }
    panic!("the yard holds a count or a tally at noon");
}

/// The view knobas draws `address` with before the source answers, as the
/// page asks for it.
async fn held(y: &Yard, address: &PageAddress) -> Option<knobas_source::view::SourceView> {
    knobas_app::sources::crud::page_held(&y.pool, &y.secrets, &y.registry, &y.live, "yard", address)
        .await
        .expect("the draw runs")
        .map(|shown| shown.view)
}

/// Opening a step, then ten more with `J`, writes `step` each time and asks
/// the fixture nothing: every one is drawn from what knobas holds. A switch
/// to *Trace* keeps the step in the address, and back on *Variables* the same
/// step draws, again with no ask.
#[tokio::test]
async fn opening_a_step_and_walking_ten_with_j_ask_the_fixture_nothing() {
    let y = yard("step-by-step-walk").await;
    let (key, columns) = a_long_run(&y).await;
    let asked = y.counted("page-asks").await;
    assert!(asked > 0, "the fixture counts its views");

    for column in &columns[..11] {
        let view = held(&y, &at(&key, "variables", Some(column.first)))
            .await
            .unwrap_or_else(|| panic!("step {} draws from what knobas holds", column.first));
        assert_eq!(steps_of(&view).1.len(), columns.len());
    }
    assert_eq!(
        y.counted("page-asks").await,
        asked,
        "a walk of ten steps asks nothing"
    );

    // The tab keeps the step: *Trace* is read with it, and *Variables* draws
    // with it on the way back, asking nothing.
    let open = columns[4].first;
    let trace = y.view(&at(&key, "trace", Some(open))).await;
    assert!(
        trace
            .every_block()
            .iter()
            .any(|block| matches!(block, Block::Timeline { .. }))
    );
    let asked = y.counted("page-asks").await;
    let back = held(&y, &at(&key, "variables", Some(open))).await;
    assert_eq!(
        back.map(|view| steps_of(&view).0),
        Some(Some("step".to_owned()))
    );
    assert_eq!(y.counted("page-asks").await, asked);
}

/// Only a key the drawn block picks by is left out so: an address that
/// differs in any other key, such as another window's `from`, has nothing
/// held, and the page reads it.
#[tokio::test]
async fn an_address_that_differs_in_another_key_is_not_drawn_from_the_held_one() {
    let y = yard("step-by-step-other-key").await;
    let (key, _) = a_long_run(&y).await;
    let mut other = at(&key, "variables", None);
    other.state.insert("entry".into(), vec!["3".into()]);
    assert!(held(&y, &other).await.is_none());
}

/// A step the held answer has no column for, such as one in another window
/// of a long record, is not drawn from it: the page reads that address, and
/// the source answers the window that holds the step.
#[tokio::test]
async fn a_step_the_held_answer_has_no_column_for_is_not_drawn_from_it() {
    let y = yard("step-by-step-outside").await;
    let (key, columns) = a_long_run(&y).await;
    let past = columns
        .iter()
        .map(|column| column.last)
        .max()
        .unwrap_or_default()
        + 1_000;
    assert!(
        held(&y, &at(&key, "variables", Some(columns[0].first)))
            .await
            .is_some()
    );
    assert!(held(&y, &at(&key, "variables", Some(past))).await.is_none());
}

/// The write queue names a write to an address with a step open by the
/// title of the page head held without the step (#2749), as it names one
/// with none open.
#[tokio::test]
async fn a_write_with_a_step_open_is_named_by_the_held_page_head() {
    let y = yard("step-by-step-title").await;
    let (key, columns) = a_long_run(&y).await;
    let view = y.view(&at(&key, "variables", None)).await;
    let title = view
        .every_block()
        .into_iter()
        .find_map(|block| match block {
            Block::PageHead { title, .. } => Some(title.clone()),
            _ => None,
        });
    assert!(title.is_some(), "the transfer opens on a page head");
    let open = at(&key, "variables", Some(columns[3].first));
    assert_eq!(
        knobas_sync::held_read::page_title(&y.pool, "yard", &open).await,
        title
    );
    let past = columns
        .iter()
        .map(|column| column.last)
        .max()
        .unwrap_or_default()
        + 1_000;
    assert_eq!(
        knobas_sync::held_read::page_title(&y.pool, "yard", &at(&key, "variables", Some(past)))
            .await,
        None,
        "a step the held answer has no column for"
    );
}

/// A long record's window moves with the step it opens on: read with a step
/// open in another window, the answer is held for that address alone. The
/// address with no step open still draws the window it was read with, and
/// the step's address draws its own.
#[tokio::test]
async fn a_step_read_in_another_window_leaves_the_address_without_it_its_own() {
    let y = yard("step-by-step-window").await;
    let (key, plain) = a_windowed_run(&y).await;
    assert!(
        plain.iter().all(|column| column.first > 0),
        "the window opens past the first entry"
    );
    let (_, other) = steps_of(&y.view(&at(&key, "variables", Some(0))).await);
    assert_ne!(other, plain, "step 0 opens another window");
    let back = held(&y, &at(&key, "variables", None))
        .await
        .expect("the address without a step is held");
    assert_eq!(steps_of(&back).1, plain);
    let step = held(&y, &at(&key, "variables", Some(0)))
        .await
        .expect("the step's address is held");
    assert_eq!(steps_of(&step).1, other);
}
