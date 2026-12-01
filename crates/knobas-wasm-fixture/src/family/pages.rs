//! Pages, a family of `knobas:adapter@1.9.0` (spec #2719): the page *Survey desk* that the fixture's custom role brings.
//!
//! What the fixture does for this family. Its `Adapter` method in `lib.rs`
//! calls into here in one line, under a `cfg` for the current world; the
//! page itself is declared on the role's claim in every build
//! (`RoleClaim::with_page`), and the host drops it before 1.9.0.
//!
//! The page is about the yard (`lanes.rs`). Its first address, the empty
//! path, is the yard as a whole: a head with the count of transfers in
//! each state, and a line on how it moves. Any other path is one the
//! fixture does not know, and it answers its own view saying so, with a
//! fact for each key of the view state it was handed.
//!
//! **The view state** (#2729): the page names one key, `tab`. The yard's
//! head has two tabs, *Transfers* (`tab` unset) and *Lanes*
//! (`tab=lanes`), which draws a line per lane (`PAGE_STATE_KEYS` in `lib.rs`). The fixture keeps nothing
//! between two reads: every answer is the address's, read from the clock.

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
    let view = if address.path.is_empty() {
        yard(fixture.lanes, tab.map(String::as_str))
    } else {
        unknown(address)
    };
    Ok(Some(decoded(view)))
}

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
            json!({ "type": "text", "markdown": false,
                    "text": "Its config does not set \"lanes\": true, so it syncs no lanes and no transfers." }),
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
    }
    page(blocks)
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
