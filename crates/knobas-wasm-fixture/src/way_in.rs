//! A transfer's *Overview* as the way in (#2972), from the 1.17.0 build on: a
//! lead, the ways in, and its blocks in panels, each under a heading. The run
//! is a table a row a step, built from the same values by step block the
//! *Variables* tab draws, so every number in it is one the trace holds: a row
//! opens *Trace* at its step on a press, *Began* is said from the run's start,
//! *Took* to the millisecond, a step that reported an error takes its tone,
//! and a step that lifted names the two things it called. The model stands
//! inline beside it as the dialog's copy, by one file key, and the other
//! transfers of the lane beside that, each opening its own *Trace*. The
//! variables are each name's life, the third view of the values by step
//! block.

use serde_json::{Value, json};

use crate::lanes::Held;

/// The words of a step's tone in its row's state cell; `None` for a step
/// that passed.
fn tone_word(tone: &str) -> Option<&'static str> {
    match tone {
        "err" => Some("failed"),
        "warn" => Some("warning"),
        "info" => Some("running"),
        _ => None,
    }
}

/// An instant of RFC 3339 in ms since the epoch.
fn ms(at: &Value) -> Option<i64> {
    let at = chrono::DateTime::parse_from_rfc3339(at.as_str()?).ok()?;
    Some(at.timestamp_millis())
}

/// The run as a table (`id` `run`), a row each column of `steps`, a values
/// by step block's: its number, its name and how often a loop ran, when it
/// began from the run's start, how long it took, its span on the run's
/// scale with a loop's passes as pieces, and what it called. A row opens
/// `path` at its step, *Trace* at its first entry.
pub(crate) fn run_table(steps: &Value, path: &str) -> Value {
    let columns = steps["columns"].as_array().map_or(&[][..], Vec::as_slice);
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
            let (began, ended) = (&column["began"], &column["ended"]);
            let took = match (ms(began), ms(ended)) {
                (Some(from), Some(to)) => json!({ "type": "length", "ms": (to - from).max(0) }),
                (Some(_), None) => json!({ "type": "length", "ms": 0, "since": began }),
                _ => Value::Null,
            };
            let span = if began.is_string() {
                let mut span = json!({ "type": "span", "from": began, "to": ended });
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
            let mut row = json!({
                "key": format!("step-{number}"),
                "path": path,
                "cells": [
                    tone_word(tone).map_or(Value::Null, |word| json!({ "type": "state", "word": word, "tone": tone })),
                    { "type": "text", "text": number },
                    { "type": "text", "text": name },
                    if began.is_string() { json!({ "type": "instant", "at": began }) } else { Value::Null },
                    took,
                    span,
                    called,
                ],
            });
            if tone_word(tone).is_some() {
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
            { "label": "", "kind": "state", "width": { "type": "pixels", "px": 26 } },
            { "label": "", "kind": "text", "width": { "type": "pixels", "px": 30 } },
            { "label": "Step", "kind": "text", "width": { "type": "between", "least": 120, "most": 220 } },
            began,
            { "label": "Took", "kind": "length", "width": { "type": "pixels", "px": 72 } },
            { "label": "Of the run", "kind": "span", "width": { "type": "fraction", "fr": 1 } },
            { "label": "It called", "kind": "chip", "width": { "type": "between", "least": 300, "most": 460 } },
        ],
        "rows": rows,
        "empty": "No step has run yet.",
        "no_match": null,
    })
}

/// The other transfers of `t`'s lane the yard holds, as a table (`id`
/// `lane`): each opens its own *Trace*, so `J` and `K` walk them there.
fn same_lane(t: &Held, yard: &[Held]) -> Value {
    let rows: Vec<Value> = yard
        .iter()
        .filter(|other| other.lane_key == t.lane_key && other.key != t.key)
        .map(|other| {
            json!({
                "key": other.key,
                "path": format!("transfer/{}", other.key),
                "state": { "tab": [crate::family::pages::TRACE_TAB] },
                "cells": [
                    { "type": "state", "word": other.state, "tone": crate::family::pages::tone(other.state) },
                    { "type": "key", "key": other.key, "second": other.flow },
                ],
            })
        })
        .collect();
    json!({
        "type": "table", "id": "lane",
        "columns": [
            { "label": "", "kind": "state", "width": { "type": "pixels", "px": 26 } },
            { "label": "Transfer", "kind": "key", "width": null },
        ],
        "rows": rows,
        "empty": "No other transfer of the lane is in the yard.",
        "no_match": null,
    })
}

/// The lead: how many steps ran and messages were written, and how it went.
fn lead(t: &Held, steps: &Value, messages: usize) -> Value {
    let columns = steps["columns"].as_array().map_or(&[][..], Vec::as_slice);
    let ran = columns.len();
    let failed = columns
        .iter()
        .find(|column| column["tone"] == "err")
        .map(|column| {
            format!(
                "Step {}, {}, reported an error.",
                column["number"].as_str().unwrap_or(""),
                column["label"].as_str().unwrap_or("")
            )
        });
    let steps = if ran == 1 { "step" } else { "steps" };
    let written = if messages == 1 { "message" } else { "messages" };
    let how = failed
        .clone()
        .unwrap_or_else(|| "No step reported a problem.".to_owned());
    let mut lead = json!({ "type": "lead", "text": format!("{ran} {steps}, {messages} {written} written. {how}") });
    if failed.is_some() {
        lead["tone"] = json!("err");
    } else if t.finished.is_none() {
        lead["tone"] = json!("info");
    }
    lead
}

/// What an *Overview* draws once its trace is read.
pub(crate) struct Parts {
    /// The values by step block of *Step by step*, with what each step called.
    pub steps: Value,
    /// The same block, fixed to each name's life.
    pub lives: Option<Value>,
    /// The picture as a dialog, whose inline copy stands beside the run.
    pub model: Option<Value>,
    pub problem: Option<Value>,
    pub facts: Value,
    pub messages: Option<Value>,
}

/// `t`'s *Overview* (#2972): the lead, the ways in, its problem where it
/// stopped, and its blocks in panels.
pub(crate) fn overview(t: &Held, yard: &[Held], parts: Parts) -> Vec<Value> {
    let path = format!("transfer/{}", t.key);
    let columns = parts.steps["columns"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let tab = |tab: &str| json!({ "tab": [tab] });
    let written = parts.messages.as_ref().map_or(0, |list| {
        list["total"].as_u64().map_or_else(
            || list["files"].as_array().map_or(0, Vec::len),
            |n| usize::try_from(n).unwrap_or(0),
        )
    });
    let mut ways = vec![json!({ "label": "Step through it", "path": path,
        "state": columns.first().map_or_else(|| tab(crate::family::pages::TRACE_TAB), |c| c["state"].clone()) })];
    if let Some(last) = columns.last() {
        let words = if t.finished.is_some() {
            "Where it ended"
        } else {
            "Where it stands"
        };
        ways.push(json!({ "label": words, "path": path, "state": last["state"] }));
    }
    ways.push(json!({ "label": "What it changed", "path": path, "state": tab(crate::variables::CHANGES_TAB) }));
    // A stopped transfer's problem answers the lead, and the ways on stand
    // after it.
    let mut blocks = vec![lead(t, &parts.steps, written)];
    blocks.extend(parts.problem);
    blocks.push(json!({ "type": "links", "links": ways }));
    blocks.push(json!({
        "type": "panel", "heading": "The run, step by step", "sub": "a row opens the step in the trace",
        "block": run_table(&parts.steps, &path),
    }));
    let lane = json!({ "type": "panel", "heading": format!("With the same lane, {}", t.lane),
        "block": same_lane(t, yard) });
    // The model inline, the dialog's copy by its one file key: its panel
    // names no link, so knobas offers *Larger*.
    let side = match parts.model {
        Some(mut model) => {
            if let Some(model) = model.as_object_mut() {
                model.remove("dialog");
                model.remove("heading");
            }
            json!({ "type": "columns", "columns": [
                { "width": { "type": "between", "least": 320, "most": 520 },
                  "block": { "type": "panel", "heading": format!("The {} flow", t.flow), "block": model } },
                { "width": { "type": "fraction", "fr": 1 }, "block": lane },
            ] })
        }
        None => lane,
    };
    blocks.push(side);
    if let Some(lives) = parts.lives {
        blocks.push(json!({
            "type": "panel", "heading": "Variables, from start to end",
            "sub": "each with the step that wrote it",
            "link": { "label": "every write", "path": path, "state": tab(crate::variables::CHANGES_TAB) },
            "foot": "From what the transfer started with to the last entry read.",
            "block": lives,
        }));
    }
    if let Some(messages) = parts.messages {
        // The list says itself how many of how many it shows.
        let panel = json!({
            "type": "panel", "heading": "Messages",
            "link": { "label": format!("all {written}, side by side"), "path": path,
                      "state": tab(crate::messages::TAB) },
            "block": messages,
        });
        blocks.push(panel);
    }
    blocks.push(json!({ "type": "panel", "heading": "Facts", "block": parts.facts }));
    blocks
}

/// The head's keys (#2972): the container and the bay it is stowed at.
pub(crate) fn keys(t: &Held) -> Value {
    json!([
        { "name": "Container", "value": t.container },
        { "name": "Bay", "value": t.bay.to_string() },
    ])
}
