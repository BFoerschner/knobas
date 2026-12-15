//! *Recover with changes…* (spec #2879, #2882, interface 1.16.0): a
//! waiting transfer recovered with its variables changed, sent once and
//! never queued.
//!
//! * **The link.** A waiting transfer's *Problem* block offers *Recover with
//!   changes…* ([`link`]), which opens the transfer's own address at
//!   `tab=recover`. That tab is no tab of the head: only the link opens it.
//! * **The form** ([`view`]): the step it waits at, read-only, then each of
//!   its variables that holds text as a text field, by its name. A value
//!   longer than a line is a long text. Each message it holds is a
//!   **loose-file field** (#2883), by the variable's name, naming the
//!   version it holds now: the EDIFACT `ordersOut`, in ISO 8859-1 with a
//!   `ü`, and the gzip `statusIn`, which the shell can't edit.
//!   *Save* is [`RECOVER_WITH_CHANGES`], declared **direct only**, its
//!   button *Recover* and its ask *Recover transfer <key>*; the form's
//!   **address after** is `{}`, the transfer's *Overview*.
//! * **A transfer that isn't waiting** answers the address with a note
//!   saying so ([`NOT_WAITING`]), the old link explaining itself.
//! * **The recovery** ([`recover`]): refused with the fixture's reason where
//!   the yard no longer holds the transfer, where it no longer waits, or
//!   where it waits at another step than the form was read at, or where a
//!   message's variable holds another version than the form was read with,
//!   or where the edited EDIFACT message no longer opens its interchange
//!   (its reason quoting the first segment, which the host takes out);
//!   done, it keeps a changed message as a new version
//!   (`messages::rewrite`), the new values in the kept memory under
//!   [`KEPT`], and lands a
//!   *Recover* (`lanes::land`), so the transfer walks on by the clock as
//!   after a queued *Recover*.

use knobas_adapter_sdk::log::{Level, log};
use knobas_adapter_sdk::spi::direct::{DirectAction, DirectAnswer, DirectField};
use knobas_adapter_sdk::{SourceError, memory};
use serde_json::{Value, json};

use crate::lanes;
use crate::variables::{self, Value as Held};

/// The source action *Recover* sends, declared direct only.
pub(crate) const RECOVER_WITH_CHANGES: &str = "recover_with_changes";

/// The value of key `tab` that opens the form.
pub(crate) const TAB: &str = "recover";

/// The form's field holding the step the transfer waits at, read-only: what
/// [`recover`] holds the transfer to.
pub(crate) const STEP_FIELD: &str = "waitsAt";

/// Where the kept memory keeps a done recovery's values, by transfer key.
pub(crate) const KEPT: &str = "recovered-";

/// What the form's address says of a transfer that isn't waiting.
pub(crate) const NOT_WAITING: &str =
    "is not waiting at a step, so there is nothing to recover with changes.";

/// The *Problem* block's link to the form of waiting transfer `key`.
pub(crate) fn link(key: &str) -> Value {
    json!({
        "label": "Recover with changes…",
        "path": format!("{}{key}", crate::family::pages::TRANSFER),
        "state": { "tab": [TAB] },
    })
}

/// The block `tab=recover` draws for transfer `t`, whose whole trace is
/// `trace`: the form while it waits and the yard holds it (`held`), else a
/// note saying it isn't waiting. `lines`, where the config's
/// `"form_message_lines"` sets it, makes its invoice a long one of that many
/// lines of goods (#2886, `messages::form_file`).
pub(crate) fn view(
    source: &str,
    t: &lanes::Held,
    trace: &[lanes::Entry],
    held: bool,
    lines: usize,
) -> Value {
    if t.state != "waiting" || !held {
        return json!({
            "type": "note", "tone": "info", "actions": [],
            "text": format!("{} {NOT_WAITING}", t.key),
        });
    }
    let about = lanes::about(&t.key);
    let flow = about.as_ref().map_or("", |about| about.flow);
    let now = about
        .map(|about| variables::held_before(&about, trace, trace.len()))
        .unwrap_or_default();
    let mut fields = vec![json!({
        "id": STEP_FIELD, "label": "Waits at", "read_only": true,
        "kind": { "type": "text", "value": t.step_name },
    })];
    fields.extend(now.iter().map(|variable| {
        let value = match &variable.value {
            Held::Text(value) => value,
            // A message, a loose-file field (#2883).
            Held::Message(place) => {
                return json!({
                    "id": variable.name, "label": variable.name,
                    "kind": { "type": "loose_file", "file": crate::messages::form_file(&t.key, flow, *place, lines) },
                });
            }
        };
        let kind = if value.len() > 80 || value.contains('\n') {
            "long_text"
        } else {
            "text"
        };
        json!({
            "id": variable.name, "label": variable.name,
            "description": variable.local.map(|step| format!("Local to {step}")),
            "kind": { "type": kind, "value": value },
        })
    }));
    json!({
        "type": "form", "item": format!("{source}:{}", t.key),
        "title": format!("Recover {} at {}", t.key, t.step_name),
        "fields": fields,
        "save": { "id": RECOVER_WITH_CHANGES, "label": "Recover…", "ask": format!("Recover transfer {}", t.key) },
        "after": {},
    })
}

/// Recover transfer `key` at `now` with `action`'s values: refused with the
/// fixture's reason where the yard no longer holds it waiting at the step
/// the form was read at; done, its values kept and a *Recover* landed.
///
/// # Errors
///
/// The kept memory's refusal, as the host words it.
pub(crate) fn recover(
    key: &str,
    now: i64,
    action: &DirectAction,
) -> Result<DirectAnswer, SourceError> {
    let refused = |reason: String| Ok(DirectAnswer::Refused { reason });
    let read_at = action.fields.iter().find_map(|field| match field {
        DirectField::Plain { id, read, .. } if id == STEP_FIELD => Some(read.as_str()),
        _ => None,
    });
    let Some(t) = lanes::held(now).into_iter().find(|t| t.key == key) else {
        return refused(format!("The yard no longer holds {key}."));
    };
    if t.state != "waiting" {
        return refused(format!(
            "{key} is {} now, not waiting: it moved on since the form was read.",
            t.state
        ));
    }
    if read_at != Some(t.step_name) {
        return refused(format!(
            "{key} waits at {} now, not at {}: it moved on since the form was read.",
            t.step_name,
            read_at.unwrap_or("the step the form was read at")
        ));
    }
    // Each message as handed back (#2883): the version read is still the
    // one its variable holds, else the form is refused; and a changed one
    // is written again. Its text reaches the log, which the host drops
    // while the action runs.
    let mut messages = Vec::new();
    for field in &action.fields {
        if let DirectField::Bytes { id, read, edited } = field {
            let bytes = edited.as_ref().map(|bytes| bytes.bytes());
            log(
                Level::Info,
                &format!(
                    "recovering {key} with {id} as {}",
                    String::from_utf8_lossy(bytes.unwrap_or_default())
                ),
            );
            messages.push((id.as_str(), read.as_str(), bytes));
        }
    }
    for (id, read, edited) in &messages {
        if let Err(reason) = crate::messages::rewrite(key, id, read, None) {
            return refused(reason);
        }
        // An EDIFACT message must still open its interchange; refused, it
        // quotes the first segment in ISO 8859-1, as a server's reader of
        // it would, and the host takes the quote out (#2883).
        if let Some(bytes) = edited
            && crate::messages::is_edifact(id)
            && !bytes.starts_with(b"UNA")
            && !bytes.starts_with(b"UNB")
        {
            let first = bytes
                .split(|byte| *byte == b'\'')
                .next()
                .unwrap_or_default();
            let latin1: String = first.iter().copied().map(char::from).collect();
            return refused(format!(
                "{id} is no EDIFACT interchange: it starts with {latin1}"
            ));
        }
    }
    for (id, read, edited) in messages {
        crate::messages::rewrite(key, id, read, edited).map_err(SourceError::protocol)?;
    }
    let values: serde_json::Map<String, Value> = action
        .fields
        .iter()
        .filter(|field| field.id() != STEP_FIELD)
        .filter_map(|field| Some((field.id().to_owned(), json!(field.edited()?))))
        .collect();
    memory::set_text(&format!("{KEPT}{key}"), &Value::Object(values).to_string())
        .map_err(SourceError::protocol)?;
    lanes::land(key, lanes::Act::Recover, now).map_err(SourceError::protocol)?;
    Ok(DirectAnswer::Done { line: None })
}
