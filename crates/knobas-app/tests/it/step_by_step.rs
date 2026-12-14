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
    picked(key, tab, step.map(|step| step.to_string()))
}

/// Transfer `key`'s address on tab `tab`, with `step` open where given: a
/// step's first entry, or a pass's after its loop's (`9/27`, #2946).
fn picked(key: &str, tab: &str, step: Option<String>) -> PageAddress {
    let mut address = PageAddress::new(PAGE, format!("transfer/{key}"));
    address.state.insert("tab".into(), vec![tab.into()]);
    if let Some(step) = step {
        address.state.insert("step".into(), vec![step]);
    }
    address
}

/// What `step` holds for each row *Step by step* draws of `columns`, in
/// order: each step's first entry, and after a loop's, each of its passes'
/// as `9/27` (#2946).
fn keys_of(columns: &[ValueColumn]) -> Vec<String> {
    columns
        .iter()
        .flat_map(|column| {
            let passes = column
                .passes
                .iter()
                .map(|pass| format!("{}/{}", column.first, pass.first));
            std::iter::once(column.first.to_string()).chain(passes)
        })
        .collect()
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
        if keys_of(&columns).len() > 10 {
            return (key, columns);
        }
    }
    panic!("the yard holds a count or a tally at noon");
}

/// A transfer of the yard at noon whose record is whole and runs a loop of
/// passes, with its columns, read once.
async fn a_whole_loop(y: &Yard) -> (String, Vec<ValueColumn>) {
    for key in transfers(y).await {
        let view = y.view(&at(&key, "variables", None)).await;
        let whole = view
            .every_block()
            .into_iter()
            .any(|block| matches!(block, Block::ValuesByStep { window: None, .. }));
        let columns = steps_of(&view).1;
        if whole && columns.iter().any(|column| column.passes.len() > 1) {
            return (key, columns);
        }
    }
    panic!("the yard holds a whole count or tally at noon");
}

/// The view knobas draws `address` with before the source answers, as the
/// page asks for it.
async fn held(y: &Yard, address: &PageAddress) -> Option<knobas_source::view::SourceView> {
    knobas_app::sources::crud::page_held(&y.pool, &y.secrets, &y.registry, &y.live, "yard", address)
        .await
        .expect("the draw runs")
        .map(|shown| shown.view)
}

/// Opening a step, then ten more with `J`, into a loop's passes (`9/27`,
/// #2946), writes `step` each time and asks the fixture nothing: every one
/// is drawn from what knobas holds. A switch
/// to *Trace* keeps the step in the address, and back on *Variables* the same
/// step draws, again with no ask.
#[tokio::test]
async fn opening_a_step_and_walking_ten_with_j_ask_the_fixture_nothing() {
    let y = yard("step-by-step-walk").await;
    let (key, columns) = a_long_run(&y).await;
    let asked = y.counted("page-asks").await;
    assert!(asked > 0, "the fixture counts its views");

    let walked = keys_of(&columns);
    assert!(
        walked[..11].iter().any(|key| key.contains('/')),
        "{walked:?}"
    );
    for step in &walked[..11] {
        let view = held(&y, &picked(&key, "variables", Some(step.clone())))
            .await
            .unwrap_or_else(|| panic!("step {step} draws from what knobas holds"));
        assert_eq!(steps_of(&view).1.len(), columns.len());
    }
    assert_eq!(
        y.counted("page-asks").await,
        asked,
        "a walk of ten steps asks nothing"
    );

    // The tab keeps the step: *Trace* is read with it, and *Variables* draws
    // with it on the way back, asking nothing.
    let open = walked[4].clone();
    let trace = y.view(&picked(&key, "trace", Some(open.clone()))).await;
    assert!(
        trace
            .every_block()
            .iter()
            .any(|block| matches!(block, Block::Timeline { .. }))
    );
    let asked = y.counted("page-asks").await;
    let back = held(&y, &picked(&key, "variables", Some(open))).await;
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
    let open = picked(&key, "variables", keys_of(&columns).get(3).cloned());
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

/// An address naming a pass outside the newest window, by its loop's entry
/// and its own (`9/27`, spec #2939, #2946), answers the window that holds
/// it: the fixture reads the part before `/` as an entry, and the loop drawn
/// there holds the pass, however the newest window cuts that loop.
#[tokio::test]
async fn a_pass_outside_the_newest_window_answers_the_window_that_holds_it() {
    let y = yard("step-by-step-pass").await;
    let (key, newest) = a_windowed_run(&y).await;
    let cut = newest.iter().find(|column| !column.passes.is_empty());
    let cut = cut.expect("the newest window cuts the long tally's loop");
    let (_, older) = steps_of(&y.view(&at(&key, "variables", Some(0))).await);
    let whole = older.iter().find(|column| !column.passes.is_empty());
    let whole = whole.expect("the window before holds the loop's start");
    assert!(
        whole.first < cut.first,
        "the loop began before the newest window"
    );
    let pass = &whole.passes[2];
    assert!(
        pass.last < cut.first,
        "the pass is outside the newest window"
    );

    let address = picked(
        &key,
        "variables",
        Some(format!("{}/{}", whole.first, pass.first)),
    );
    let view = y.view(&address).await;
    let window = view
        .every_block()
        .into_iter()
        .find_map(|block| match block {
            Block::ValuesByStep { window, .. } => *window,
            _ => None,
        });
    assert_eq!(
        window.map(|w| w.first),
        Some(0),
        "the window that holds the pass"
    );
    let (_, columns) = steps_of(&view);
    let drawn = columns.iter().find(|column| column.first == whole.first);
    let drawn = drawn.expect("the loop is drawn there at its own entry");
    assert!(drawn.passes.iter().any(|one| one == pass));
    assert!(
        held(&y, &address).await.is_some(),
        "knobas holds it for the address"
    );
}

/// A switch from *Variables* to *Changes* (spec #2939, #2948) keeps the open
/// step: the address keeps `step`, *Changes* names the same pick over the
/// same columns, and the fixture answers the window that holds the step, a
/// pass outside the newest window too. Walking *Changes* and going back to
/// *Variables* then ask the fixture nothing: both draw from what knobas
/// holds.
#[tokio::test]
async fn a_switch_from_variables_to_changes_keeps_the_open_step() {
    let y = yard("changes-switch").await;
    let (key, newest) = a_windowed_run(&y).await;
    let drawn = |view: &knobas_source::view::SourceView| {
        view.every_block()
            .into_iter()
            .find_map(|block| match block {
                Block::ValuesByStep {
                    view, pick, window, ..
                } => Some((view.clone(), pick.clone(), window.map(|w| w.first))),
                _ => None,
            })
    };

    // A pass outside the newest window: *Changes* is read for the window
    // that holds it, as *Variables* is.
    let cut = newest.iter().find(|column| !column.passes.is_empty());
    let cut = cut.expect("the newest window cuts the long tally's loop");
    let (_, older) = steps_of(&y.view(&at(&key, "variables", Some(0))).await);
    let whole = older.iter().find(|column| !column.passes.is_empty());
    let whole = whole.expect("the window before holds the loop's start");
    let pass = &whole.passes[2];
    assert!(
        pass.last < cut.first,
        "the pass is outside the newest window"
    );
    let open = format!("{}/{}", whole.first, pass.first);
    let changes = y.view(&picked(&key, "changes", Some(open))).await;
    assert_eq!(
        drawn(&changes),
        Some((Some("changes".to_owned()), Some("step".to_owned()), Some(0))),
        "Changes draws the same block, picked by the same key, in the window that holds the pass"
    );
    assert_eq!(steps_of(&changes).1, older);

    // A transfer whose record is whole: the switch reads *Changes* once,
    // and a walk on it into a loop's passes and the way back to *Variables*
    // ask nothing.
    let (key, columns) = a_whole_loop(&y).await;
    let walked = keys_of(&columns);
    let open = walked[1].clone();
    let variables = y.view(&picked(&key, "variables", Some(open.clone()))).await;
    let changes = y.view(&picked(&key, "changes", Some(open.clone()))).await;
    assert_eq!(
        drawn(&changes).map(|(view, ..)| view),
        Some(Some("changes".to_owned()))
    );
    assert_eq!(steps_of(&changes).1, steps_of(&variables).1);
    let asked = y.counted("page-asks").await;
    for step in walked.iter().take(6) {
        let view = held(&y, &picked(&key, "changes", Some(step.clone()))).await;
        assert!(
            view.is_some(),
            "step {step} draws on Changes from what knobas holds"
        );
    }
    let back = held(&y, &picked(&key, "variables", Some(open))).await;
    assert_eq!(
        back.map(|view| steps_of(&view).0),
        Some(Some("step".to_owned()))
    );
    assert_eq!(
        y.counted("page-asks").await,
        asked,
        "a walk on Changes and the way back ask nothing"
    );
}
