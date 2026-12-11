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

use crate::lanes;
use knobas_adapter_sdk::{SourceError, WriteReceipt, memory};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// The value of `tab` that opens a lane's *Settings* tab.
pub(crate) const TAB: &str = "settings";

/// The source action a lane's *Save* queues, declared in the descriptor.
pub(crate) const SAVE: &str = "save_lane_settings";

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
