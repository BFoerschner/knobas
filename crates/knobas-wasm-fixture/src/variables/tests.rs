//! What a trace carries from 1.14.0 on (#2859): the variables, the start
//! state, the loop, the long trace. Through the yard's reads, at a pinned
//! instant, with no host.

use std::collections::BTreeMap;

use super::*;
use crate::lanes::{self, Act, with_landed};

/// 2026-12-01T12:00:00Z, the instant the host's tests pin.
const NOON: i64 = 1_796_126_400;
/// The yard's four transfers that loop at noon: two that counted every bay,
/// one that failed in its third, and the long one.
const COUNTED: [&str; 2] = ["rail-19956941", "rail-19956951"];
const STOPPED: &str = "rail-19956946";
const LONG: &str = "rail-19956954";

fn trace(key: &str, now: i64) -> Vec<Entry> {
    with_landed(&[], || lanes::trace(key, now)).unwrap_or_else(|| panic!("the log holds {key}"))
}

fn held() -> Vec<lanes::Held> {
    with_landed(&[], || lanes::held(NOON))
}

/// The newest transfer of `flow` in `state` at noon.
fn one(flow: &str, state: &str) -> lanes::Held {
    let found = held()
        .into_iter()
        .find(|t| t.flow == flow && t.state == state);
    found.unwrap_or_else(|| panic!("the yard holds a {state} {flow}"))
}

fn about(key: &str) -> About {
    lanes::about(key).expect("a transfer's key")
}

fn words(value: Option<&Value>) -> String {
    match value {
        None => "-".into(),
        Some(Value::Text(text)) => text.clone(),
        Some(Value::Message(place)) => format!("m{place}"),
    }
}

/// Every write of `name` in `trace`: `(entry, before, after)`.
fn writes(trace: &[Entry], name: &str) -> Vec<(usize, String, String)> {
    let of = |(at, entry): (usize, &Entry)| {
        let changes = entry.changes.iter().filter(|change| change.name == name);
        let lines = changes.map(|c| (at, words(c.before.as_ref()), words(c.after.as_ref())));
        lines.collect::<Vec<_>>()
    };
    trace.iter().enumerate().flat_map(of).collect()
}

fn at(lines: &[(usize, &str, &str)]) -> Vec<(usize, String, String)> {
    let line = |(at, before, after): &(usize, &str, &str)| {
        (*at, (*before).to_owned(), (*after).to_owned())
    };
    lines.iter().map(line).collect()
}

/// In every transfer the yard holds, each write says what the name held just
/// before it, changes it, and keeps it own or local; every kind is there.
#[test]
fn every_write_follows_from_the_one_before_it() {
    let all = held();
    for flow in ["Discharge", "Load", "Restow", "Count", "Tally"] {
        assert!(all.iter().any(|t| t.flow == flow), "a {flow}");
    }
    for t in all {
        follows(&t.key, &trace(&t.key, NOON));
    }
}

/// Each write of `trace`, `key`'s, says what its name held just before it,
/// changes it, and keeps it own or local.
fn follows(key: &str, trace: &[Entry]) {
    let mut now: BTreeMap<&str, Value> = start(&about(key))
        .unwrap_or_default()
        .into_iter()
        .map(|v| (v.name, v.value))
        .collect();
    let mut scopes = BTreeMap::new();
    for entry in trace {
        for change in &entry.changes {
            let place = format!("{key} at {}: {}", entry.step_name, change.name);
            assert_eq!(now.remove(change.name), change.before, "{place}");
            assert_ne!(change.before, change.after, "{place}");
            let scope = *scopes.entry(change.name).or_insert(change.local);
            assert_eq!(scope, change.local, "{place}");
            if let Some(value) = change.after.clone() {
                now.insert(change.name, value);
            }
        }
    }
}

/// A finished discharge: its own `status` walks with it, and the crane its
/// *Lift* took is local to that step and gone when *Stack* begins.
#[test]
fn a_step_s_local_variable_is_dropped_when_the_next_one_begins() {
    let t = one("Discharge", "done");
    let trace = trace(&t.key, NOON);
    assert_eq!(
        writes(&trace, "status"),
        at(&[
            (0, "-", "berthing"),
            (1, "berthing", "unlashing"),
            (2, "unlashing", "lifting"),
            (3, "lifting", "stacking"),
            (4, "stacking", "done"),
        ])
    );
    let crane = writes(&trace, "crane");
    let [(2, none, taken), (3, held, gone)] = &crane[..] else {
        panic!("taken at Lift and dropped at Stack: {crane:?}");
    };
    assert_eq!((none.as_str(), held, gone.as_str()), ("-", taken, "-"));
    assert!(taken.starts_with("STS-"), "{taken}");
    let lift = trace[2].changes.iter().find(|c| c.name == "crane");
    assert_eq!(lift.and_then(|c| c.local), Some("Lift"));
    // Its first step wrote both versions of `statusIn`, as its chips say.
    assert_eq!(
        writes(&trace, "statusIn"),
        at(&[(0, "-", "m1"), (0, "m1", "m5")])
    );
}

/// A load alone keeps what it started with, and its first step changes it.
#[test]
fn a_load_keeps_its_start_state_and_no_other_kind_does() {
    let t = one("Load", "done");
    let started = start(&about(&t.key)).expect("a load's start state");
    let names: Vec<&str> = started.iter().map(|v| v.name).collect();
    assert_eq!(names, ["carrier", "container", "instructions", "status"]);
    let trace = trace(&t.key, NOON);
    assert_eq!(
        writes(&trace, "status")[0],
        at(&[(0, "booked", "picking")])[0]
    );
    assert_eq!(writes(&trace, "container"), [], "it started with it");
    for flow in ["Discharge", "Restow", "Count", "Tally"] {
        let t = held().into_iter().find(|t| t.flow == flow).unwrap();
        assert_eq!(start(&about(&t.key)), None, "{flow}");
    }
}

/// A count walks three steps in each of twelve passes, between its first
/// step and its last, and the bay names the pass.
#[test]
fn a_count_loops_over_twelve_bays() {
    for key in COUNTED {
        let trace = trace(key, NOON);
        assert_eq!(trace.len(), 39, "38 steps and how it came to rest");
        let spans = spans(&trace, (0, 38));
        let labels: Vec<&str> = spans.iter().map(|s| s.label.as_str()).collect();
        assert_eq!(
            labels,
            [
                "Open", "B01", "B02", "B03", "B04", "B05", "B06", "B07", "B08", "B09", "B10",
                "B11", "B12", "Close"
            ]
        );
        assert_eq!(spans[0].pass, None);
        assert_eq!(spans[12].pass, Some(12));
        assert_eq!((spans[3].first, spans[3].last), (7, 9), "B03's entries");
        assert!(spans.iter().all(|s| s.tone == "ok"), "{spans:?}");
        let third: Vec<(&str, &str)> = trace[7..=9]
            .iter()
            .map(|e| (e.step_name, e.text.as_str()))
            .collect();
        assert_eq!(
            third,
            [
                ("Locate", "Step 2 of 5, pass 3"),
                ("Scan", "Step 3 of 5, pass 3"),
                ("Compare", "Step 4 of 5, pass 3")
            ]
        );
    }
}

/// One count stops in its third pass, at *Compare*, holding a text longer
/// than a block takes.
#[test]
fn a_count_stops_in_pass_3() {
    let trace = trace(STOPPED, NOON);
    let last = trace.last().unwrap();
    assert_eq!(
        (last.tone, last.step_name, last.pass),
        ("err", "Compare", Some(3))
    );
    assert!(last.text.starts_with("Compare failed. "), "{}", last.text);
    let spans = spans(&trace, (0, trace.len() - 1));
    let drawn: Vec<(&str, &str)> = spans.iter().map(|s| (s.label.as_str(), s.tone)).collect();
    assert_eq!(
        drawn,
        [("Open", "ok"), ("B01", "ok"), ("B02", "ok"), ("B03", "err")]
    );
    let (_, _, list) = &writes(&trace, "packingList")[0];
    assert_eq!(list.len(), 70_000);
    assert_eq!(writes(&trace, "differences")[1], at(&[(9, "0", "1")])[0]);
}

/// The long one's trace has 527 entries, two steps in each of 130 passes,
/// and reads from its newest end: the last 500 begin at entry 27, inside
/// pass 6.
#[test]
fn a_tally_s_trace_has_527_entries_and_130_passes() {
    let trace = trace(LONG, NOON);
    assert_eq!(trace.len(), 527);
    let whole = spans(&trace, (0, 526));
    let passes: Vec<&Span> = whole.iter().filter(|s| s.pass.is_some()).collect();
    assert_eq!(passes.len(), 130);
    assert_eq!((whole.len(), whole[1].label.as_str()), (132, "Zero"));
    assert_eq!(
        (passes[129].label.as_str(), passes[129].tone),
        ("130", "err")
    );

    let newest = spans(&trace, (27, 526));
    let first = &newest[0];
    assert_eq!(
        (first.label.as_str(), first.first, first.last),
        ("6", 27, 27)
    );
    assert_eq!(newest.len(), 125);
    let oldest = spans(&trace, (0, 499));
    assert_eq!(oldest.last().map(|s| s.last), Some(499));

    // What the window's edge found, and what the end still holds.
    let of = |at: usize, name: &str| {
        let held = held_before(&about(LONG), &trace, at);
        words(held.iter().find(|v| v.name == name).map(|v| &v.value))
    };
    assert_eq!(
        (of(27, "box"), of(27, "statusIn")),
        ("6".into(), "m1".into())
    );
    assert_eq!(
        (of(527, "attempt"), of(527, "statusIn")),
        ("3".into(), "m5".into())
    );
    assert_eq!(of(527, "status"), "stopped");
    assert_eq!(
        writes(&trace, "statusIn").len(),
        2,
        "written again near its end"
    );
}

/// A transfer that loops walks by the clock as the others do: each read adds
/// entries at the end and changes none before.
#[test]
fn a_loop_s_trace_only_grows() {
    for (key, number) in [(COUNTED[0], 19_956_941), (LONG, 19_956_954)] {
        let started = number * 90;
        let mut was = trace(key, started);
        for secs in [1, 45, 100, 250, 261, 262, 400] {
            let now = trace(key, started + secs);
            assert!(now.len() >= was.len(), "{key} +{secs}");
            assert_eq!(now[..was.len()], was[..], "{key} +{secs}");
            was = now;
        }
        assert_eq!(was, trace(key, NOON), "it has come to rest");
    }
    // 100 s on, a count is in its fourth pass, and its record says so.
    let payload = with_landed(&[], || lanes::read("yard", COUNTED[0], 1_796_124_690 + 100));
    let payload = payload.flatten().expect("the yard holds it").payload;
    assert_eq!((&payload["step"], &payload["pass"]), (&2.into(), &4.into()));
    let (kept, drawn) = lanes::as_kept(&payload).expect("a transfer's record");
    assert_eq!((kept.step_name, kept.pass), ("Locate", Some(4)));
    assert_eq!(drawn, trace(COUNTED[0], 1_796_124_690 + 100));
}

/// *Retry…* on the stopped count runs its step again in the same pass and
/// walks the nine left to its end, and the trace before it stands.
#[test]
fn a_retried_count_walks_on_through_its_passes() {
    let before = trace(STOPPED, NOON);
    let landed = [(STOPPED, Act::Retry, NOON)];
    let (after, t) = with_landed(&landed, || {
        let later = NOON + 600;
        (lanes::trace(STOPPED, later), lanes::logged(STOPPED, later))
    });
    let (after, t) = (after.unwrap(), t.unwrap());
    assert_eq!(t.state, "done");
    assert_eq!(after[..before.len()], before[..]);
    let spans = spans(&after, (0, after.len() - 1));
    assert_eq!(spans.len(), 14, "the retried pass is one: {spans:?}");
    assert_eq!(after.last().unwrap().text, "Done");
}

/// A loop aborted in its first pass and restarted begins that pass again
/// with the variable that names it unchanged: both passes keep the label.
#[test]
fn a_pass_walked_again_after_a_restart_keeps_its_label() {
    for (key, number, first) in [(COUNTED[0], 19_956_941, "B01"), (LONG, 19_956_954, "1")] {
        let started = number * 90;
        let first_pass = started + if key == LONG { 2 } else { 15 };
        let landed = [
            (key, Act::Abort, first_pass),
            (key, Act::Restart, first_pass + 5),
        ];
        let trace = with_landed(&landed, || lanes::trace(key, first_pass + 25)).unwrap();
        let labels = |pass| {
            let spans = spans(&trace, (0, trace.len() - 1));
            let passes = spans.into_iter().filter(|s| s.pass == Some(pass));
            passes.map(|s| s.label).collect::<Vec<_>>()
        };
        assert_eq!(labels(1), [first, first], "{key}");
    }
}

/// Whatever a reader writes on a transfer that loops, each change still
/// follows from the one before it and a name stays own or local.
#[test]
fn every_write_of_the_reader_s_keeps_a_loop_s_changes_in_step() {
    for key in [COUNTED[0], STOPPED, LONG] {
        let ended = NOON;
        for acts in [
            &[Act::Retry][..],
            &[Act::Skip],
            &[Act::Abort, Act::Restart],
            &[Act::Retry, Act::Pause, Act::Resume],
            &[Act::Skip, Act::Pause, Act::Abort, Act::Restart],
        ] {
            let landed: Vec<(&str, Act, i64)> = acts
                .iter()
                .zip(0..)
                .map(|(act, n)| (key, *act, ended + 25 * n))
                .collect();
            let after = with_landed(&landed, || lanes::trace(key, ended + 900)).unwrap();
            assert_eq!(after.last().map(|e| e.tone), Some("ok"), "{key} {acts:?}");
            follows(key, &after);
        }
    }
}

/// The long one's record draws its 527 entries while it says *failed* and,
/// but for its last, once the yard let it go.
#[test]
fn a_tally_the_yard_let_go_still_failed_its_last_step() {
    let live = trace(LONG, NOON);
    let payload = with_landed(&[], || lanes::read("yard", LONG, NOON));
    let payload = payload.flatten().expect("the yard holds it").payload;
    assert_eq!(lanes::as_kept(&payload).expect("a record").1, live);
    let gone = with_landed(&[], || lanes::let_go("yard", &payload, NOON + 1800));
    let (held, kept) = lanes::as_kept(&gone.expect("let go").payload).expect("a record");
    assert_eq!((held.state, kept.len()), (lanes::REMOVED, 527));
    assert_eq!(kept[..526], live[..526]);
}

/// The transfer of the yard whose two paths run at once at noon (#2964).
#[cfg(since_1_17)]
const PAIRED_AT_NOON: &str = "rail-19956957";

/// A transfer whose two paths run at once (#2964, the 1.17.0 build on): a
/// `Discharge` whose `Lift` begins while its `Unlash` runs, so their entries
/// interleave and each step's span is two runs. `Unlash`'s gang is not let
/// go when `Lift` begins, only when `Stack` does.
#[cfg(since_1_17)]
#[test]
fn a_paired_discharge_unlashes_and_lifts_at_once() {
    assert_eq!(about(PAIRED_AT_NOON).flow, "Discharge");
    let trace = trace(PAIRED_AT_NOON, NOON);
    let steps: Vec<&str> = trace.iter().map(|entry| entry.step_name).collect();
    assert_eq!(
        steps[..8],
        [
            "Berth", "Unlash", "Unlash", "Lift", "Lift", "Unlash", "Lift", "Stack"
        ],
        "{:?}",
        trace
            .iter()
            .map(|e| (e.step_name, &e.text))
            .collect::<Vec<_>>()
    );
    let whole = spans(&trace, (0, trace.len() - 1));
    /// A span: its label, first and last entry, and its runs.
    type Said<'a> = (&'a str, usize, usize, Vec<(usize, usize)>);
    let runs: Vec<Said> = whole
        .iter()
        .map(|s| (s.label.as_str(), s.first, s.last, s.runs.clone()))
        .collect();
    assert_eq!(
        runs[..4],
        [
            ("Berth", 0, 0, vec![]),
            ("Unlash", 1, 5, vec![(1, 2), (5, 5)]),
            ("Lift", 3, 6, vec![(3, 4), (6, 6)]),
            ("Stack", 7, 8, vec![]),
        ]
    );
    // A window that begins inside the pair cuts each to the runs it holds.
    let cut = spans(&trace, (5, trace.len() - 1));
    assert_eq!(
        (
            cut[0].label.as_str(),
            cut[0].first,
            cut[0].last,
            cut[0].runs.clone()
        ),
        ("Unlash", 5, 5, vec![])
    );
    assert_eq!(
        (
            cut[1].label.as_str(),
            cut[1].first,
            cut[1].last,
            cut[1].runs.clone()
        ),
        ("Lift", 6, 6, vec![])
    );
    let gang = writes(&trace, "gang");
    assert!(
        matches!(&gang[..], [(1, none, _), (7, _, gone)] if none == "-" && gone == "-"),
        "taken at Unlash and dropped at Stack, not at Lift: {gang:?}"
    );
}
