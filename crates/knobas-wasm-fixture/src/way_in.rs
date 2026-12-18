//! A transfer's *Overview* as the way in (#2972), from the 1.17.0 build on,
//! laid out as the mockup's: the lead, or where it failed the problem, then
//! the ways in, then a main column and a side column. The main column holds
//! the run, a table a row a step built from the same values by step block
//! the *Variables* tab draws (so every number in it is one the trace holds),
//! then what started it and what it started (#2982's call tree), then what
//! the server logged for it, the trace's first entries. The side column
//! holds the model, inline as the dialog's copy by one file key, and the
//! other transfers of the lane. Nothing stands under them.

use serde_json::{Value, json};

use crate::lanes::{Entry, Held};

/// How many of the trace's entries the server's log shows.
const LOGGED: usize = 12;

/// The side column's width, in pixels, as the mockup's.
const SIDE: u32 = 380;

/// An instant of RFC 3339 in ms since the epoch.
fn ms(at: &Value) -> Option<i64> {
    let at = chrono::DateTime::parse_from_rfc3339(at.as_str()?).ok()?;
    Some(at.timestamp_millis())
}

/// A length of time in the words a table says it in (`step-by-step.ts`'s
/// `lengthWords`): `8 ms` under a second, `1.26 s` under a minute, then `1 min 12 s`.
fn length_words(ms: i64) -> String {
    let at = ms.max(0);
    if at < 1_000 {
        return format!("{at} ms");
    }
    // Hundredths of a second, rounded half up as `Math.round` does, before
    // the unit is chosen: 59,996 ms is a minute.
    let hundredths = (at + 5) / 10;
    if hundredths < 6_000 {
        return format!("{}.{:02} s", hundredths / 100, hundredths % 100);
    }
    let s = (at + 500) / 1_000;
    let (m, rest) = (s / 60, s % 60);
    if m < 60 {
        return if rest == 0 {
            format!("{m} min")
        } else {
            format!("{m} min {rest} s")
        };
    }
    format!("{} h {} min", m / 60, m % 60)
}

/// A step's `began` and `ended` as a length in ms; `None` while it runs.
fn took(column: &Value) -> Option<i64> {
    Some((ms(&column["ended"])? - ms(&column["began"])?).max(0))
}

/// The names step `column` wrote, in the order it first wrote each, out of
/// the block's `writes`.
fn wrote<'a>(column: &Value, writes: &'a [Value]) -> Vec<&'a str> {
    let (Some(first), Some(last)) = (column["first"].as_u64(), column["last"].as_u64()) else {
        return Vec::new();
    };
    let mut names: Vec<&str> = Vec::new();
    for write in writes {
        let (Some(entry), Some(name)) = (write["entry"].as_u64(), write["name"].as_str()) else {
            continue;
        };
        if (first..=last).contains(&entry) && !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

/// The run as a table (`id` `run`), a row each column of `steps`, a values
/// by step block's: its number, its name and how often a loop ran, when it
/// began from the run's start, how long it took, its span on the run's
/// scale with a loop's passes as pieces, what it called, and the names it
/// set. A row opens `path` at its step, *Trace* at its first entry; a step
/// that reported an error or runs takes its tone, which draws its rule,
/// its number and its span.
pub(crate) fn run_table(steps: &Value, path: &str) -> Value {
    let columns = steps["columns"].as_array().map_or(&[][..], Vec::as_slice);
    let writes = steps["writes"].as_array().map_or(&[][..], Vec::as_slice);
    let start = columns.first().map(|column| column["began"].clone());
    let rows: Vec<Value> = columns
        .iter()
        .map(|column| {
            let tone = column["tone"].as_str().unwrap_or("ok");
            let number = column["number"].as_str().unwrap_or("").to_owned();
            let passes = column.get("passes").and_then(Value::as_array);
            let name = column["label"].as_str().unwrap_or("");
            let name = match passes {
                Some(passes) => format!("{name} ×{}", passes.len()),
                None => name.to_owned(),
            };
            let began = &column["began"];
            let length = match took(column) {
                Some(ms) => json!({ "type": "length", "ms": ms }),
                None if began.is_string() => json!({ "type": "length", "ms": 0, "since": began }),
                None => Value::Null,
            };
            let span = if began.is_string() {
                let mut span = json!({ "type": "span", "from": began, "to": column["ended"] });
                let pieces: Vec<Value> = passes
                    .into_iter()
                    .flatten()
                    .filter(|pass| pass["began"].is_string() && pass["ended"].is_string())
                    .map(|pass| json!({ "from": pass["began"], "to": pass["ended"] }))
                    .collect();
                if !pieces.is_empty() {
                    span["pieces"] = json!(pieces);
                }
                span
            } else {
                Value::Null
            };
            // A step that lifted called its lane's *Restow* and the crane's
            // channel: two chips in one cell.
            let mut called: Vec<Value> = column
                .get("called")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            if !called.is_empty() {
                called.push(json!({ "context": "Channel", "name": "CRANE_LIFT" }));
            }
            let called = match called.len() {
                0 => Value::Null,
                _ => json!({ "type": "chips", "chips": called }),
            };
            let set = wrote(column, writes);
            let set = match set.len() {
                0 => Value::Null,
                _ => json!({ "type": "mono", "text": set.join(", ") }),
            };
            let mut row = json!({
                "key": format!("step-{number}"),
                "path": path,
                "cells": [
                    { "type": "mono", "text": number },
                    { "type": "text", "text": name },
                    if began.is_string() { json!({ "type": "instant", "at": began }) } else { Value::Null },
                    length,
                    span,
                    called,
                    set,
                ],
            });
            if matches!(tone, "err" | "warn" | "info") {
                row["tone"] = json!(tone);
            }
            // `get`, not an index: a column without a state would hand `null`.
            if let Some(state) = column.get("state").filter(|state| state.is_object()) {
                row["state"] = state.clone();
            }
            row
        })
        .collect();
    let mut began =
        json!({ "label": "Began", "kind": "instant", "width": { "type": "pixels", "px": 84 } });
    if let Some(start) = start.filter(Value::is_string) {
        began["since"] = start;
    }
    json!({
        "type": "table", "id": "run",
        "columns": [
            { "label": "", "kind": "mono", "width": { "type": "pixels", "px": 34 } },
            { "label": "Step", "kind": "text", "width": { "type": "between", "least": 120, "most": 220 } },
            began,
            { "label": "Took", "kind": "length", "width": { "type": "pixels", "px": 72 } },
            { "label": "Of the run", "kind": "span", "width": { "type": "fraction", "fr": 1 } },
            { "label": "It called", "kind": "chip", "width": { "type": "between", "least": 320, "most": 400 } },
            { "label": "It set", "kind": "mono", "width": { "type": "between", "least": 120, "most": 200 } },
        ],
        "rows": rows,
        "empty": "No step has run yet.",
        "no_match": null,
    })
}

/// What the server logged for the run: the trace's first [`LOGGED`]
/// entries as a timeline, each its time, a dot in its tone, its words and
/// the step it was made in, in a panel that says how many there are and
/// links to *Trace*. knobas says the count line as the panel's foot. `None`
/// for an empty trace.
pub(crate) fn server_log(trace: &[Entry], path: &str) -> Option<Value> {
    if trace.is_empty() {
        return None;
    }
    let entries: Vec<Value> = trace
        .iter()
        .take(LOGGED)
        .map(|entry| {
            let step = match entry.pass {
                Some(pass) => format!("step {}, {}, pass {pass}", entry.step, entry.step_name),
                None => format!("step {}, {}", entry.step, entry.step_name),
            };
            json!({
                "at": crate::lanes::spelled_ms(entry.at_ms), "tone": entry.tone,
                "label": step, "text": entry.text,
            })
        })
        .collect();
    let mut log = json!({ "type": "timeline", "entries": entries });
    if trace.len() > LOGGED {
        log["total"] = json!(trace.len());
    }
    Some(json!({
        "type": "panel", "heading": "What the server logged for it",
        "sub": format!("{} {} of its trace", trace.len(), if trace.len() == 1 { "entry" } else { "entries" }),
        "link": { "label": "every entry", "path": path, "state": { "tab": [crate::family::pages::TRACE_TAB] } },
        "block": log,
    }))
}

/// The other transfers of `t`'s lane the yard holds, as a table (`id`
/// `lane`), one line each: when it started, its state, its flow and key,
/// and from the 1.21.0 build on the step it stands at, at the row's end
/// (#3014); each opens its own *Trace*, so `J` and `K` walk them there.
fn same_lane(t: &Held, yard: &[Held]) -> Value {
    let rows: Vec<Value> = yard
        .iter()
        .filter(|other| other.lane_key == t.lane_key && other.key != t.key)
        .map(|other| {
            let mut cells = vec![
                json!({ "type": "instant", "at": crate::lanes::spelled(other.started) }),
                json!({ "type": "state", "word": other.state, "tone": crate::family::pages::tone(other.state) }),
                // No address of its own: a press is the row's, so `J` and `K` walk the lane.
                json!({ "type": "chip", "context": other.flow, "name": other.key }),
            ];
            if cfg!(since_1_21) {
                cells.push(json!({ "type": "text", "text": other.step_name }));
            }
            json!({
                "key": other.key,
                "path": format!("transfer/{}", other.key),
                "state": { "tab": [crate::family::pages::TRACE_TAB] },
                "cells": cells,
            })
        })
        .collect();
    let count = rows.len();
    let mut columns = vec![
        json!({ "label": "", "kind": "instant", "grain": "second", "width": { "type": "pixels", "px": 72 } }),
        json!({ "label": "", "kind": "state", "width": { "type": "pixels", "px": 26 } }),
        json!({ "label": "", "kind": "chip", "width": null }),
    ];
    if cfg!(since_1_21) {
        columns.push(json!({ "label": "", "kind": "text", "align": "end", "width": { "type": "pixels", "px": 72 } }));
    }
    json!({
        "type": "panel", "heading": format!("With the same lane, {}", t.lane),
        "sub": format!("{count} {}", if count == 1 { "transfer" } else { "transfers" }),
        "foot": format!("The other transfers of the {} the yard holds.", t.lane),
        "block": {
            "type": "table", "id": "lane",
            "columns": columns,
            "rows": rows,
            "empty": "No other transfer of the lane is in the yard.",
            "no_match": null,
        },
    })
}

/// The lead: how many steps ran and messages were written, and that no
/// step reported a problem, or where a loop ran, how often.
fn lead(steps: &Value, messages: usize) -> Value {
    let columns = steps["columns"].as_array().map_or(&[][..], Vec::as_slice);
    let ran = columns.len();
    let steps = if ran == 1 { "step" } else { "steps" };
    let written = if messages == 1 { "message" } else { "messages" };
    let looped = columns
        .iter()
        .find_map(|column| {
            let passes = column.get("passes")?.as_array()?.len();
            Some(format!(
                " Step {}, {}, ran {passes} times.",
                column["number"].as_str().unwrap_or(""),
                column["label"].as_str().unwrap_or("")
            ))
        })
        .unwrap_or_default();
    json!({ "type": "lead",
        "text": format!("{ran} {steps}, {messages} {written} written.{looped} No step reported a problem.") })
}

/// The ways in: where it failed, the step that failed first and the
/// problem's own links (`moved`) after it; else stepping
/// through it, then its loop and its slowest pass, or its slowest step
/// where it ended; then where it ended or stands, and what it changed.
fn ways(t: &Held, columns: &[Value], path: &str, moved: Vec<Value>) -> Value {
    let tab = |tab: &str| json!({ "tab": [tab] });
    let state = |column: &Value| {
        column
            .get("state")
            .filter(|state| state.is_object())
            .cloned()
            .unwrap_or_else(|| tab(crate::family::pages::TRACE_TAB))
    };
    let way = |label: String, state: Value| json!({ "label": label, "path": path, "state": state });
    let through = way(
        "Step through it".to_owned(),
        columns
            .first()
            .map_or_else(|| tab(crate::family::pages::TRACE_TAB), state),
    );
    let mut ways = Vec::new();
    if let Some(failed) = columns.iter().find(|column| column["tone"] == "err") {
        ways.push(way("Open the step that failed".to_owned(), state(failed)));
        ways.extend(moved);
        ways.push(through);
    } else {
        ways.push(through);
        let looped = columns.iter().find_map(|column| {
            let passes = column.get("passes")?.as_array()?;
            Some((column, passes))
        });
        if let Some((column, passes)) = looped {
            let label = column["label"].as_str().unwrap_or("");
            ways.push(way(
                format!("The loop: {label}, {} passes", passes.len()),
                state(column),
            ));
            let slowest = passes
                .iter()
                .enumerate()
                .filter_map(|(n, pass)| Some((n, pass, took(pass)?)))
                .max_by_key(|(_, _, ms)| *ms);
            if let Some((n, pass, ms)) = slowest {
                ways.push(way(
                    format!(
                        "The slowest pass: {} of {}, {}",
                        n + 1,
                        passes.len(),
                        length_words(ms)
                    ),
                    state(pass),
                ));
            }
        } else if t.finished.is_some() {
            let lengths: Vec<(&Value, i64)> = columns
                .iter()
                .filter_map(|column| Some((column, took(column)?)))
                .collect();
            let whole: i64 = lengths.iter().map(|(_, ms)| ms).sum();
            if let Some((column, ms)) = lengths.iter().max_by_key(|(_, ms)| *ms)
                && whole > 0
                && lengths.len() > 1
            {
                ways.push(way(
                    format!(
                        "The slowest step: {}, {} % of the time",
                        column["label"].as_str().unwrap_or(""),
                        (ms * 100 + whole / 2) / whole
                    ),
                    state(column),
                ));
            }
        }
    }
    if let Some(last) = columns.last()
        && columns.iter().all(|column| column["tone"] != "err")
    {
        let words = if t.finished.is_some() {
            "Where it ended"
        } else {
            "Where it stands"
        };
        ways.push(way(words.to_owned(), state(last)));
    }
    ways.push(way(
        "What it changed".to_owned(),
        tab(crate::variables::CHANGES_TAB),
    ));
    json!({ "type": "links", "links": ways })
}

/// A failed transfer's problem headed as the mockup's: the step that failed
/// by its number and name, and how long it ran before it did. It hands no
/// actions, which the head's toolbar holds, and no links, which stand among
/// the ways in: they are handed back.
fn headed(mut problem: Value, columns: &[Value]) -> (Value, Vec<Value>) {
    let Some(failed) = columns.iter().find(|column| column["tone"] == "err") else {
        return (problem, Vec::new());
    };
    problem["actions"] = json!([]);
    let links = problem
        .as_object_mut()
        .and_then(|problem| problem.remove("links"))
        .and_then(|links| links.as_array().cloned())
        .unwrap_or_default();
    let number = failed["number"].as_str().unwrap_or("");
    let name = failed["label"].as_str().unwrap_or("");
    problem["heading"] = json!(match took(failed) {
        Some(ms) => format!("Step {number}, {name}, failed after {}:", length_words(ms)),
        None => format!("Step {number}, {name}, failed:"),
    });
    (problem, links)
}

/// What an *Overview* draws once its trace is read.
pub(crate) struct Parts {
    /// The values by step block of *Step by step*, with what each step called.
    pub steps: Value,
    /// The picture as a dialog, whose inline copy stands in the side column.
    pub model: Option<Value>,
    pub problem: Option<Value>,
    /// How many messages it wrote, which the lead says.
    pub written: usize,
    /// What started it and what it started, a call tree (#2982).
    pub calls: Option<Value>,
    /// What the server logged for it, a panel ([`server_log`]).
    pub log: Option<Value>,
}

/// The call tree's panel heading on the way in.
pub(crate) const CALLS: &str = "What started it and what it started";

/// `t`'s *Overview* (#2972): the lead or its problem, the ways in, then the
/// run, its call tree and its log beside the model and its lane.
pub(crate) fn overview(t: &Held, yard: &[Held], parts: Parts) -> Vec<Value> {
    let path = format!("transfer/{}", t.key);
    let columns = parts.steps["columns"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    // A stopped transfer opens with its problem, which says what the lead
    // would; any other with the lead.
    let (mut blocks, moved) = match parts.problem {
        Some(problem) => {
            let (problem, links) = headed(problem, &columns);
            (vec![problem], links)
        }
        None => (vec![lead(&parts.steps, parts.written)], Vec::new()),
    };
    blocks.push(ways(t, &columns, &path, moved));
    let mut main = vec![json!({
        "type": "panel", "heading": "The run, step by step", "sub": "a row opens the step in the trace",
        "block": run_table(&parts.steps, &path),
    })];
    main.extend(
        parts
            .calls
            .map(|tree| json!({ "type": "panel", "heading": CALLS, "block": tree })),
    );
    main.extend(parts.log);
    // The model inline, the dialog's copy by its one file key: its panel
    // names no link, so knobas offers *Larger*.
    let mut side: Vec<Value> = parts
        .model
        .map(|mut model| {
            if let Some(model) = model.as_object_mut() {
                model.remove("dialog");
                model.remove("heading");
            }
            json!({ "type": "panel", "heading": format!("The {} flow", t.flow), "block": model })
        })
        .into_iter()
        .collect();
    side.push(same_lane(t, yard));
    blocks.push(json!({ "type": "columns", "columns": [
        { "width": { "type": "fraction", "fr": 1 }, "block": { "type": "stack", "blocks": main } },
        { "width": { "type": "pixels", "px": SIDE }, "block": { "type": "stack", "blocks": side } },
    ] }));
    blocks
}

/// The head's keys (#2972): the container and the bay it is stowed at.
pub(crate) fn keys(t: &Held) -> Value {
    json!([
        { "name": "Container", "value": t.container },
        { "name": "Bay", "value": t.bay.to_string() },
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_length_is_said_as_the_table_says_it() {
        assert_eq!(length_words(8), "8 ms");
        assert_eq!(length_words(2_444), "2.44 s");
        assert_eq!(length_words(2_445), "2.45 s");
        assert_eq!(length_words(6_000), "6.00 s");
        assert_eq!(length_words(11_330), "11.33 s");
        assert_eq!(length_words(59_996), "1 min");
        assert_eq!(length_words(72_000), "1 min 12 s");
        assert_eq!(length_words(120_000), "2 min");
        assert_eq!(length_words(3_720_000), "1 h 2 min");
    }
}
