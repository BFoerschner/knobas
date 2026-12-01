//! Pages, a family of `knobas:adapter@1.9.0` (spec #2719): the page *Survey desk* that the fixture's custom role brings.
//!
//! What the fixture does for this family. Its `Adapter` method in `lib.rs`
//! calls into here in one line, under a `cfg` for the current world; the
//! page itself is declared on the role's claim in every build
//! (`RoleClaim::with_page`), and the host drops it before 1.9.0.
//!
//! The page is about the yard (`lanes.rs`). Its first address, the empty
//! path, is the yard as a whole: a head with the count of transfers in
//! each state, a line on how it moves, and a table of every transfer it
//! holds, newest first, with a column of each kind a table draws. A
//! transfer's row opens its address, `transfer/<key>`: a head with its
//! state and step, and facts. Any other path is one the fixture does not
//! know, and it answers its own view saying so, with a fact for each key of
//! the view state it was handed.
//!
//! **The view state** (#2729): the page names one key, `tab`. The yard's
//! head has two tabs, *Transfers* (`tab` unset: the line and the table) and
//! *Lanes* (`tab=lanes`), which draws a line per lane (`PAGE_STATE_KEYS` in
//! `lib.rs`). The fixture keeps nothing between two reads: every answer is
//! the address's, read from the clock.

use knobas_adapter_sdk::SourceError;
use knobas_adapter_sdk::spi::page::PageAddress;
use knobas_adapter_sdk::spi::view::SourceView;
use serde_json::{Value, json};

use crate::{Fixture, ROLE, decoded, lanes};

/// The view of `address` (#2726): `None` for a page that is not the
/// fixture's, the yard for the empty path, and the fixture's own answer for
/// a path it does not know. A faulted fixture fails the read.
pub(crate) fn page_view(
    fixture: &Fixture,
    address: &PageAddress,
) -> Result<Option<SourceView>, SourceError> {
    if address.page != ROLE {
        return Ok(None);
    }
    fixture.healthy()?;
    let tab = address.state.get("tab").and_then(|values| values.first());
    let view = match (address.path.as_str(), address.path.strip_prefix(TRANSFER)) {
        ("", _) => yard(fixture.lanes, tab.map(String::as_str)),
        (_, Some(key)) => transfer(fixture.lanes, key),
        (_, None) => unknown(address),
    };
    Ok(Some(decoded(view)))
}

/// What a transfer's address starts with; its key follows (#2733).
const TRANSFER: &str = "transfer/";

/// One section holding `blocks`.
fn page(blocks: Vec<Value>) -> Value {
    json!({
        "sections": [{ "id": "page", "title": "Yard", "count": null, "deferred": false, "blocks": blocks }],
        "actions": [],
    })
}

/// The tone a state's chip and fact take, as the transfer kind's state map
/// declares them.
fn tone(state: &str) -> &'static str {
    match state {
        "running" => "info",
        "waiting" => "warn",
        "failed" => "err",
        "done" => "ok",
        _ => "muted",
    }
}

/// The yard's tabs: addresses on the key `tab`.
fn tabs() -> Value {
    json!([
        { "name": "Transfers", "key": "tab", "value": null },
        { "name": "Lanes", "key": "tab", "value": "lanes" },
    ])
}

/// The yard as a whole at `now` on tab `tab`, or the line that this source
/// has none.
fn yard(now: Option<i64>, tab: Option<&str>) -> Value {
    let Some(now) = now else {
        return page(vec![
            json!({
                "type": "page_head", "crumbs": [], "title": "Yard", "chip": "off", "tone": "muted",
                "sub": "This source has no yard.", "facts": [], "actions": [],
            }),
            table(
                Vec::new(),
                "Its config does not set \"lanes\": true, so it syncs no lanes and no transfers.",
            ),
        ]);
    };
    let counts = lanes::held_by_state(now);
    let held: usize = counts.iter().map(|(_, n)| n).sum();
    // The chip says what asks for a person first: a failed transfer, then one that waits.
    let held_in = |state: &str| counts.iter().any(|(s, n)| *s == state && *n > 0);
    let (chip, chip_tone) = match ["failed", "waiting"].into_iter().find(|s| held_in(s)) {
        Some(state) => (state, tone(state)),
        None => ("running", "info"),
    };
    let facts: Vec<Value> = counts
        .iter()
        .map(|(state, n)| {
            let quiet = *n == 0 || matches!(*state, "done" | "paused");
            json!({ "label": state, "value": n.to_string(), "tone": if quiet { Value::Null } else { json!(tone(state)) } })
        })
        .collect();
    let mut blocks = vec![json!({
        "type": "page_head", "crumbs": [], "title": "Yard", "chip": chip, "tone": chip_tone,
        "sub": format!("{held} transfers in {} lanes over the last {} minutes", lanes::LANES.len(), lanes::HELD_SECS / 60),
        "facts": facts,
        "actions": [{
            "write_op": "source_action", "label": "Book repair…", "fields": [], "confirm": null,
            "disabled": "Pick a transfer to book its repair.",
            "values": { "id": crate::BOOK_REPAIR },
        }],
        "tabs": tabs(),
    })];
    if tab == Some("lanes") {
        blocks.extend(lanes::LANES.iter().map(|(_, name, every)| {
            json!({ "type": "text", "markdown": false,
                    "text": format!("{name}: a transfer starts every {every} seconds.") })
        }));
    } else {
        blocks.push(json!({ "type": "text", "markdown": false,
                "text": "A transfer takes a step every 10 seconds. The yard keeps each for 30 minutes." }));
        blocks.push(table(
            lanes::held(now).iter().map(|t| row(t, now)).collect(),
            "No transfer started in the last 30 minutes.",
        ));
    }
    page(blocks)
}

/// The yard's table (#2732): a column of each kind the table draws, over
/// `rows`, and the line it draws with none.
fn table(rows: Vec<Value>, empty: &str) -> Value {
    let px = |px: u32| json!({ "type": "pixels", "px": px });
    json!({
        "type": "table",
        "columns": [
            { "label": "", "kind": "state", "width": px(26) },
            { "label": "Transfer", "kind": "key", "width": { "type": "between", "least": 150, "most": 210 } },
            { "label": "Container", "kind": "mono", "width": px(128) },
            { "label": "Flow", "kind": "text", "width": { "type": "fraction", "fr": 1 } },
            { "label": "Step", "kind": "steps", "width": px(84) },
            { "label": "At", "kind": "text", "width": { "type": "fraction", "fr": 1 } },
            { "label": "Bay", "kind": "number", "width": px(56) },
            { "label": "Manifest", "kind": "size", "width": px(84) },
            { "label": "Started", "kind": "instant", "width": px(84) },
            { "label": "Took", "kind": "duration", "width": px(84) },
        ],
        "rows": rows,
        "empty": empty,
        "no_match": null,
    })
}

/// One transfer's row at `now`. A transfer that has not ended counts its
/// time on from its start.
fn row(t: &lanes::Held, now: i64) -> Value {
    let tone = tone(t.state);
    let (step, took, since) = match t.finished {
        Some(end) => (t.step, end - t.started, Value::Null),
        None => (t.step, now - t.started, json!(lanes::spelled(t.started))),
    };
    json!({
        "key": t.key,
        "path": format!("{TRANSFER}{}", t.key),
        "cells": [
            { "type": "state", "word": t.state, "tone": tone },
            { "type": "key", "key": t.key, "second": t.lane },
            { "type": "mono", "text": t.container },
            { "type": "text", "text": t.flow },
            { "type": "steps", "step": step, "of": t.steps, "tone": tone },
            { "type": "text", "text": t.step_name },
            { "type": "number", "number": t.bay },
            { "type": "size", "bytes": t.manifest },
            { "type": "instant", "at": lanes::spelled(t.started) },
            { "type": "duration", "seconds": took.max(0), "since": since },
        ],
    })
}

/// One transfer's address (#2733): a head with its state and step, and
/// facts. A transfer the yard no longer holds, or a key of none, says so.
/// A transfer's address names a pace of its own (#2743): every 2 seconds, a
/// running thing followed closely, over the reader's choice for the source.
fn transfer(now: Option<i64>, key: &str) -> Value {
    let Some(t) = now.and_then(|now| lanes::held(now).into_iter().find(|t| t.key == key)) else {
        return page(vec![json!({
            "type": "page_head", "crumbs": [{ "name": key, "path": null }], "title": "No such transfer",
            "chip": null, "tone": null, "sub": format!("The yard holds no transfer \"{key}\"."),
            "facts": [], "actions": [],
        })]);
    };
    let fact = |label: &str, value: String| json!({ "label": label, "value": value, "tone": null });
    page(vec![json!({
        "type": "page_head", "crumbs": [{ "name": t.key, "path": null }],
        "title": format!("{} {}", t.flow, t.container), "chip": t.state, "tone": tone(t.state),
        "sub": format!("At {}, step {} of {}", t.step_name, t.step, t.steps),
        "facts": [
            fact("Lane", t.lane.to_owned()),
            fact("Flow", t.flow.to_owned()),
            fact("Container", t.container.clone()),
            fact("Bay", t.bay.to_string()),
        ],
        "actions": [],
        "pace": "2s",
    })])
}

/// A path the fixture does not know: its own answer, naming it and, as a
/// fact per key, the view state it was handed.
fn unknown(address: &PageAddress) -> Value {
    let path = &address.path;
    let facts: Vec<Value> = address
        .state
        .iter()
        .map(|(key, values)| json!({ "label": key, "value": values.join(", "), "tone": null }))
        .collect();
    page(vec![
        json!({
            "type": "page_head", "crumbs": [{ "name": path, "path": null }], "title": "No such place",
            "chip": null, "tone": null, "sub": format!("The yard has nothing at \"{path}\"."),
            "facts": facts, "actions": [],
        }),
        json!({ "type": "text", "markdown": false, "text": "Go back to the yard to see its lanes." }),
    ])
}
