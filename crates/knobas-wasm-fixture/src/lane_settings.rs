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
//! Beside the form stands the lane's history (#2876, [`tab`]): a *table* of
//! its versions in a *side panel*, one row a version, newest first, the
//! newest marked current. Each earlier version offers *Revert…*, the source
//! action [`REVERT`] on the lane's item, which asks in the fixture's
//! sentence and is queued. A landed save or revert keeps its settings as a
//! new version ([`keep`]); the lane's item carries the versions in its
//! payload too, so a draw from the mirror shows the history the source
//! last handed.

use crate::lanes;
use knobas_adapter_sdk::{SourceError, WriteReceipt, memory};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// The value of `tab` that opens a lane's *Settings* tab.
pub(crate) const TAB: &str = "settings";

/// The source action a lane's *Save* queues, declared in the descriptor.
pub(crate) const SAVE: &str = "save_lane_settings";

/// The source action an earlier version's *Revert…* queues (#2876),
/// declared in the descriptor, with the version's number as `version`.
pub(crate) const REVERT: &str = "revert_lane_settings";

/// What the kept memory holds a lane's settings under, before its key.
const KEPT: &str = "lane-settings-";

/// What the kept memory holds a lane's versions under, before its key.
const VERSIONS: &str = "lane-versions-";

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

/// A field's value in a lane's settings, in words, as the form says it.
type Say = fn(&Settings) -> String;

/// Field by field, in the form's order: its label, and its value in words.
const SAID: [(&str, Say); 5] = [
    ("Name", |s| s.name.clone()),
    ("Note", |s| s.note.clone()),
    ("Speed limit", |s| s.speed.clone()),
    ("Mode", |s| {
        MODES
            .iter()
            .find(|(mode, _)| *mode == s.mode)
            .map_or_else(|| s.mode.clone(), |(_, label)| (*label).to_owned())
    }),
    ("Night shifts", |s| {
        if s.night { "on" } else { "off" }.to_owned()
    }),
];

/// What changed from `before` to `after`: each changed field as `Label
/// value`, the value it took (the version before holds what it was, and a
/// table cell is cut, not wrapped); `First settings` where there is no
/// version before.
fn changes(before: Option<&Settings>, after: &Settings) -> String {
    let Some(before) = before else {
        return "First settings".to_owned();
    };
    let said: Vec<String> = SAID
        .iter()
        .filter_map(|(label, say)| {
            let (was, is) = (say(before), say(after));
            let changed = was != is;
            let word = |value: String| {
                if value.is_empty() {
                    "nothing".to_owned()
                } else {
                    value
                }
            };
            changed.then(|| format!("{label} {}", word(is)))
        })
        .collect();
    if said.is_empty() {
        "Nothing changed".to_owned()
    } else {
        said.join("; ")
    }
}

/// One version of a lane's settings (#2876).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Version {
    /// From 1, the lane's first settings.
    number: u32,
    /// When it was kept, on the yard's clock; `None` for the first settings
    /// and for a change the fixture didn't make.
    at: Option<i64>,
    /// The version a revert went back to.
    from: Option<u32>,
    settings: Settings,
}

/// A lane's versions, oldest first, never empty (#2876).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct History(Vec<Version>);

impl History {
    /// Lane `key`'s versions: those kept, else its first settings as
    /// version 1; and where its kept settings changed past the newest kept
    /// version outside the fixture's writes (a test's `kept:set`, standing
    /// in for a change another client saved, which a source keeps as a
    /// version), those as the newest version, so the newest is always the
    /// settings the lane holds. The next landed write keeps it under that
    /// number. `None` for no lane of the yard.
    pub(crate) fn of(key: &str) -> Option<Self> {
        let settings = Settings::of(key)?;
        let mut versions = memory::get_text(&format!("{VERSIONS}{key}"))
            .and_then(|kept| serde_json::from_str::<Value>(&kept).ok())
            .and_then(|kept| Self::from_json(&kept))
            .unwrap_or_else(|| {
                Self(vec![Version {
                    number: 1,
                    at: None,
                    from: None,
                    settings: first(key).unwrap_or_else(|| settings.clone()),
                }])
            });
        if versions.newest().settings != settings {
            let number = versions.newest().number + 1;
            versions.0.push(Version {
                number,
                at: None,
                from: None,
                settings,
            });
        }
        Some(versions)
    }

    /// `settings` alone, as version 1: the history of a lane whose record
    /// was mirrored before its payload carried versions.
    pub(crate) fn only(settings: Settings) -> Self {
        Self(vec![Version {
            number: 1,
            at: None,
            from: None,
            settings,
        }])
    }

    /// The versions a lane's payload carries, as [`Self::to_json`] wrote
    /// them; `None` for none.
    pub(crate) fn from_json(json: &Value) -> Option<Self> {
        let versions = json
            .as_array()?
            .iter()
            .map(|one| {
                Some(Version {
                    number: u32::try_from(one.get("number")?.as_u64()?).ok()?,
                    at: one.get("at").and_then(Value::as_i64),
                    from: one
                        .get("from")
                        .and_then(Value::as_u64)
                        .and_then(|n| u32::try_from(n).ok()),
                    settings: Settings::from_json(one.get("settings")?)?,
                })
            })
            .collect::<Option<Vec<_>>>()?;
        (!versions.is_empty()).then_some(Self(versions))
    }

    /// What a lane's payload carries of them, under `"versions"`.
    pub(crate) fn to_json(&self) -> Value {
        self.0
            .iter()
            .map(|v| json!({ "number": v.number, "at": v.at, "from": v.from, "settings": v.settings.to_json() }))
            .collect()
    }

    fn newest(&self) -> &Version {
        // Never empty: `of` and `from_json` hold at least one.
        &self.0[self.0.len() - 1]
    }

    /// The table of these versions of lane `key` on `source`, newest first.
    fn table(&self, source: &str, key: &str) -> Value {
        let newest = self.newest();
        let rows: Vec<Value> = self
            .0
            .iter()
            .enumerate()
            .rev()
            .map(|(n, version)| {
                let current = version.number == newest.number;
                let back = version.from.map(|from| format!("back to version {from}"));
                let second = match (current, back) {
                    (true, Some(back)) => Some(format!("current, {back}")),
                    (true, None) => Some("current".to_owned()),
                    (false, back) => back,
                };
                let actions = if current {
                    json!([])
                } else {
                    let mut revert = json!({
                        "write_op": "source_action", "label": "Revert…", "fields": [],
                        "confirm": format!(
                            "Revert {} to version {}? Its settings are set as they were then and kept as version {}. Version {} stays in the history.",
                            newest.settings.name, version.number, newest.number + 1, newest.number
                        ),
                        "values": { "id": REVERT, "version": version.number.to_string() },
                    });
                    // A version the lane holds again (a revert went back to
                    // it) has nothing to put back.
                    if version.settings == newest.settings {
                        revert["disabled"] = json!("The lane holds these settings now.");
                    }
                    json!([revert])
                };
                json!({
                    "key": format!("Version {}", version.number),
                    "entity": format!("{source}:lane-{key}"),
                    "actions": actions,
                    "cells": [
                        { "type": "key", "key": format!("Version {}", version.number), "second": second },
                        version.at.map(|at| json!({ "type": "instant", "at": lanes::spelled(at) })),
                        { "type": "text", "text": changes(n.checked_sub(1).map(|before| &self.0[before].settings), &version.settings) },
                    ],
                })
            })
            .collect();
        json!({
            "type": "table",
            "columns": [
                { "label": "Version", "kind": "key", "width": { "type": "pixels", "px": 92 } },
                { "label": "Saved", "kind": "instant", "width": { "type": "pixels", "px": 64 } },
                { "label": "Changed", "kind": "text", "width": { "type": "wrap", "px": 120 } },
            ],
            "rows": rows,
            "empty": "No version kept.",
            "no_match": null,
        })
    }
}

/// Keeps `settings` as lane `lane`'s settings and its newest version, at
/// `at` on the yard's clock, reverting to version `from` where one is named.
fn keep(
    lane: &str,
    settings: Settings,
    at: Option<i64>,
    from: Option<u32>,
) -> Result<WriteReceipt, SourceError> {
    let Some(History(mut versions)) = History::of(lane) else {
        return Err(SourceError::protocol(format!(
            "the yard has no lane {lane:?}"
        )));
    };
    let number = versions.last().map_or(1, |v| v.number + 1);
    memory::set_text(&format!("{KEPT}{lane}"), &settings.to_json().to_string())
        .map_err(SourceError::protocol)?;
    versions.push(Version {
        number,
        at,
        from,
        settings,
    });
    memory::set_text(
        &format!("{VERSIONS}{lane}"),
        &History(versions).to_json().to_string(),
    )
    .map_err(SourceError::protocol)?;
    Ok(WriteReceipt { remote_id: None })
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

/// What lane `key`'s *Settings* tab draws after its head (#2876): its
/// `history` in a side panel beside the form of its `settings`. The panel
/// holds every column's least and the row actions' 156 px, and shares
/// the rest of the room with the form, so a narrower window narrows both.
pub(crate) fn tab(source: &str, key: &str, settings: &Settings, history: &History) -> Value {
    json!({
        "type": "side_panel",
        "width": { "type": "wrap", "px": 440 },
        "panel": history.table(source, key),
        "main": form(source, key, settings),
    })
}

/// Perform [`SAVE`] or [`REVERT`] (`id`) on `key`, the lane's key in the
/// source (`lane-reefer`), with `fields`, at `at` on the yard's clock: the
/// new settings kept in the kept memory as the lane's newest version, or
/// the fixture's reason for refusing them.
pub(crate) fn write(
    id: &str,
    key: &str,
    fields: &BTreeMap<String, String>,
    at: Option<i64>,
) -> Result<WriteReceipt, SourceError> {
    let lane = key.strip_prefix("lane-").unwrap_or(key);
    let (Some(settings), Some(History(versions))) = (Settings::of(lane), History::of(lane)) else {
        return Err(SourceError::protocol(format!(
            "the yard has no lane {key:?}"
        )));
    };
    if id != REVERT {
        let saved = settings.with(fields).map_err(SourceError::protocol)?;
        return keep(lane, saved, at, None);
    }
    let asked = fields.get("version").map_or("", String::as_str);
    let Some(version) = versions.iter().find(|v| v.number.to_string() == asked) else {
        return Err(SourceError::protocol(format!(
            "lane {lane} keeps no version {asked:?}"
        )));
    };
    if version.settings == settings {
        return Err(SourceError::protocol(format!(
            "version {asked} is lane {lane}'s settings already"
        )));
    }
    keep(lane, version.settings.clone(), at, Some(version.number))
}
