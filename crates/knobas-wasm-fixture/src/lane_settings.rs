//! A lane's settings (spec #2870, #2872, interface 1.15.0): what a lane's
//! *Settings* tab draws as a *form* block, and its *Save*.
//!
//! A lane, opened from its row in the rail (`scope=<lane key>`), has a third
//! head tab, *Settings* (`tab=settings`), read at a pace of `1m`. Its form
//! targets the lane's item and has one field of each kind but secret: the
//! lane's key (read-only), its name, a note, a speed limit (a number, in
//! km/h), a mode (a choice) and night shifts (on/off). *Save* is the source
//! action [`SAVE`], queued with the changed fields' new values by id. The
//! fixture keeps a lane's settings in its kept memory (the component's memory
//! alone) once a save lands, and until then each lane has its own first
//! settings ([`first`]). The lane's item carries its settings in its payload,
//! so a landed save changes the lane in the mirror, and a save queued before
//! it is held as one whose target changed. *Save* refuses a speed limit that
//! is no number (an empty one is none), a mode it has no option for, a blank
//! name and a field the form doesn't draw, with the fixture's reason.
//!
//! *Test* (#2874) is the source action [`TEST`], declared as a direct check:
//! sent at once with every field of the form, it refuses a speed limit over
//! [`FASTEST`] km/h with a reason, accepts anything else with a line, and
//! changes nothing. Where its config's `test_asks` names a yard it asks
//! there first, reading the lane (`GET <test_asks>/yard/<lane>`) and then
//! handing it the values (`PUT <test_asks>/yard/<lane>/test`), so a host test
//! can see each request sent once and its refusal's words redacted.

use crate::lanes;
use knobas_adapter_sdk::log::{Level, log};
use knobas_adapter_sdk::spi::Tone;
use knobas_adapter_sdk::spi::direct::{DirectAction, DirectAnswer, DirectLine};
use knobas_adapter_sdk::{SourceError, WriteReceipt, memory};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// The value of `tab` that opens a lane's *Settings* tab.
pub(crate) const TAB: &str = "settings";

/// The source action a lane's *Save* queues, declared in the descriptor.
pub(crate) const SAVE: &str = "save_lane_settings";

/// The source action a lane's *Test* sends directly, declared a check
/// (#2874).
pub(crate) const TEST: &str = "test_lane_settings";

/// The fastest a lane may be set to, in km/h: *Test* refuses a speed limit
/// over it.
const FASTEST: f64 = 40.0;

/// What the kept memory holds a lane's settings under, before its key.
const KEPT: &str = "lane-settings-";

/// A lane's modes: the value and the words of each option.
const MODES: [(&str, &str); 3] = [
    ("steady", "Steady"),
    ("rush", "Rush hours"),
    ("quiet", "Quiet"),
];

/// One lane's settings as the source holds them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Settings {
    name: String,
    note: String,
    /// A number, as text.
    speed: String,
    mode: String,
    night: bool,
}

impl Settings {
    /// Lane `key`'s settings (its bare key, `reefer`): what the last save
    /// that landed left, else its first ones. `None` for no lane of the yard.
    pub(crate) fn of(key: &str) -> Option<Self> {
        let first = first(key)?;
        Some(
            memory::get_text(&format!("{KEPT}{key}"))
                .and_then(|kept| serde_json::from_str::<Value>(&kept).ok())
                .and_then(|kept| Self::from_json(&kept))
                .unwrap_or(first),
        )
    }

    /// The settings a lane's payload carries, as [`Self::to_json`] wrote them.
    pub(crate) fn from_json(json: &Value) -> Option<Self> {
        Some(Self {
            name: json.get("name")?.as_str()?.to_owned(),
            note: json.get("note")?.as_str()?.to_owned(),
            speed: json.get("speed")?.as_str()?.to_owned(),
            mode: json.get("mode")?.as_str()?.to_owned(),
            night: json.get("night")?.as_bool()?,
        })
    }

    /// What a lane's payload carries of them, under `"settings"`.
    pub(crate) fn to_json(&self) -> Value {
        json!({ "name": self.name, "note": self.note, "speed": self.speed, "mode": self.mode, "night": self.night })
    }

    /// These settings with `fields`, a save's changed values by field id,
    /// set; the fixture's reason where one can't be.
    fn with(mut self, fields: &BTreeMap<String, String>) -> Result<Self, String> {
        for (id, value) in fields {
            match id.as_str() {
                "name" if value.trim().is_empty() => {
                    return Err("a lane's name can't be blank".to_owned());
                }
                "name" => self.name.clone_from(value),
                "note" => self.note.clone_from(value),
                // Empty is no limit, as a form's number holds none (clause 46).
                "speed"
                    if !value.trim().is_empty()
                        && !value.trim().parse::<f64>().is_ok_and(f64::is_finite) =>
                {
                    return Err(format!("the speed limit {value:?} is no number"));
                }
                "speed" => self.speed = value.trim().to_owned(),
                "mode" if MODES.iter().all(|(mode, _)| mode != value) => {
                    return Err(format!("a lane has no mode {value:?}"));
                }
                "mode" => self.mode.clone_from(value),
                "night" => {
                    self.night = match value.as_str() {
                        "true" => true,
                        "false" => false,
                        _ => {
                            return Err(format!(
                                "night shifts are \"true\" or \"false\", not {value:?}"
                            ));
                        }
                    };
                }
                other => return Err(format!("a lane's settings have no field {other:?}")),
            }
        }
        Ok(self)
    }
}

/// Lane `key`'s first settings, before any save: each lane its own.
fn first(key: &str) -> Option<Settings> {
    let (_, name, _) = lanes::LANES.iter().find(|lane| lane.0 == key)?;
    let (speed, mode, night) = match key {
        "reefer" => ("25", "steady", false),
        "feeder" => ("40", "rush", false),
        _ => ("15", "quiet", true),
    };
    Some(Settings {
        name: (*name).to_owned(),
        note: String::new(),
        speed: speed.to_owned(),
        mode: mode.to_owned(),
        night,
    })
}

/// The *form* of lane `key`'s `settings`, on `source`, targeting the lane's
/// item and saved by [`SAVE`].
pub(crate) fn form(source: &str, key: &str, settings: &Settings) -> Value {
    let options: Vec<Value> = MODES
        .iter()
        .map(|(value, label)| json!({ "value": value, "label": label }))
        .collect();
    json!({
        "type": "form",
        "item": format!("{source}:lane-{key}"),
        "title": "Lane settings",
        "fields": [
            { "id": "key", "label": "Key", "read_only": true, "description": "What the yard calls the lane; it never changes.",
              "kind": { "type": "text", "value": format!("lane-{key}") } },
            { "id": "name", "label": "Name", "kind": { "type": "text", "value": settings.name } },
            { "id": "note", "label": "Note", "description": "Shown to whoever works the lane.",
              "kind": { "type": "long_text", "value": settings.note } },
            { "id": "speed", "label": "Speed limit", "hint": "km/h",
              "kind": { "type": "number", "value": settings.speed } },
            { "id": "mode", "label": "Mode", "kind": { "type": "choice", "value": settings.mode, "options": options } },
            { "id": "night", "label": "Night shifts", "description": "The lane runs between 22:00 and 06:00 too.",
              "kind": { "type": "on_off", "value": settings.night } },
        ],
        "save": { "id": SAVE },
        "test": { "id": TEST },
    })
}

/// Perform [`SAVE`] on `key`, the lane's key in the source (`lane-reefer`),
/// with `fields`: the new settings kept in the kept memory, or the
/// fixture's reason for refusing them.
pub(crate) fn save(
    key: &str,
    fields: &BTreeMap<String, String>,
) -> Result<WriteReceipt, SourceError> {
    let lane = key.strip_prefix("lane-").unwrap_or(key);
    let Some(settings) = Settings::of(lane) else {
        return Err(SourceError::protocol(format!(
            "the yard has no lane {key:?}"
        )));
    };
    let saved = settings.with(fields).map_err(SourceError::protocol)?;
    memory::set_text(&format!("{KEPT}{lane}"), &saved.to_json().to_string())
        .map_err(SourceError::protocol)?;
    Ok(WriteReceipt { remote_id: None })
}

/// Send [`TEST`] for `action`, a direct check of a lane's settings (#2874):
/// a speed limit over [`FASTEST`] (or no number) is refused with a reason,
/// anything else accepted with a line; nothing is kept. It logs the values it
/// was handed, which the host drops while it runs. Where `asks` names a
/// yard, it asks there first: it reads the lane, then hands the yard every
/// edited value, each request once; a status the yard refuses with fails it
/// with the yard's words.
pub(crate) fn test(asks: &str, action: &DirectAction) -> Result<DirectAnswer, SourceError> {
    let key = action
        .entity
        .split_once(':')
        .map_or(action.entity.as_str(), |(_, key)| key);
    let lane = key.strip_prefix("lane-").unwrap_or(key);
    let Some(settings) = Settings::of(lane) else {
        return Err(SourceError::protocol(format!(
            "the yard has no lane {key:?}"
        )));
    };
    let edited: BTreeMap<&str, &str> = action
        .fields
        .iter()
        .map(|field| {
            let value = field
                .edited()
                .or_else(|| field.secret().map(|s| s.expose()))
                .unwrap_or_default();
            (field.id(), value)
        })
        .collect();
    log(
        Level::Info,
        &format!("testing the settings of lane {lane}: {edited:?}"),
    );
    if !asks.is_empty() {
        // First the lane as the yard holds it now, as an adapter checks
        // inside the action that its target has not moved: a read the host
        // sends once, and the SDK reads so (a hang-up is unconfirmed).
        let client = knobas_adapter_sdk::http::Client::new("");
        let now = client.exchange(client.get(&format!("{asks}/yard/{lane}")).sent_once())?;
        if !(200..300).contains(&now.status) {
            return Err(SourceError::Protocol {
                status: Some(now.status),
                message: now.text(),
            });
        }
        let url = format!("{asks}/yard/{lane}/test");
        let body = serde_json::to_vec(&edited).expect("the values serialize");
        let hop = crate::fetch::send(knobas_adapter_sdk::http::Method::Put, &url, &body)?;
        if !(200..300).contains(&hop.status) {
            return Err(SourceError::Protocol {
                status: Some(hop.status),
                message: hop.body,
            });
        }
    }
    let speed = edited
        .get("speed")
        .copied()
        .unwrap_or(settings.speed.as_str())
        .trim();
    let refused = |reason: String| Ok(DirectAnswer::Refused { reason });
    match speed.parse::<f64>() {
        _ if speed.is_empty() => {}
        Ok(limit) if limit.is_finite() && limit > FASTEST => {
            return refused(format!(
                "{} can't be set faster than {FASTEST} km/h: {speed} km/h is over it",
                settings.name
            ));
        }
        Ok(limit) if limit.is_finite() => {}
        _ => return refused(format!("the speed limit {speed:?} is no number")),
    }
    Ok(DirectAnswer::Done {
        line: Some(DirectLine {
            tone: Tone::Ok,
            text: "The yard would take these settings.".to_owned(),
        }),
    })
}
