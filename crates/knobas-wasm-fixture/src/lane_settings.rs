//! A lane's settings (spec #2870, #2872, interface 1.15.0): what a lane's
//! *Settings* tab draws as a *form* block, and its *Save*.
//!
//! A lane, opened from its row in the rail (`scope=<lane key>`), has a third
//! head tab, *Settings* (`tab=settings`), read at a pace of `1m`. Its form
//! targets the lane's item and has one field of each kind: the lane's key
//! (read-only), its name, a note, a speed limit (a number, in km/h), a mode
//! (a choice), night shifts (on/off) and a gate code (a secret, #2875). *Save* is the source
//! action [`SAVE`], queued with the changed fields' new values by id. The
//! fixture keeps a lane's settings in its kept memory (the component's memory
//! alone) once a save lands, and until then each lane has its own first
//! settings ([`first`]). The lane's item carries its settings in its payload,
//! so a landed save changes the lane in the mirror. From 1.17.0 (#2935) a
//! queued *Save* carries each changed field's value as read too, and one made
//! against a value the lane no longer holds, neither the one read nor the
//! one to store, is refused as moved, naming the setting as it is now. From
//! 1.21.0 (#2966) knobas leaves the hold on such a *Save* to that refusal
//! (`compares_read`). One without its values as read, or sent by an older
//! build, is held where the lane changed in the mirror since it was queued.
//! *Save* refuses a speed limit that is no number (an empty one is none), a
//! mode it has no option for, a blank name and a field the form doesn't
//! draw, with the fixture's reason.
//!
//! *Test* (#2874) is the source action [`TEST`], declared as a direct check:
//! sent at once with every field of the form, it refuses a speed limit over
//! [`FASTEST`] km/h with a reason, accepts anything else with a line, and
//! changes nothing. Where its config's `test_asks` names a yard it asks
//! there first, reading the lane (`GET <test_asks>/yard/<lane>`) and then
//! handing it the values (`PUT <test_asks>/yard/<lane>/test`), so a host test
//! can see each request sent once and its refusal's words redacted.
//!
//! **The gate code** (#2875) is a secret: the form says only whether one is
//! set, and a *Save* that changes it is sent directly ([`save`], the same
//! source action [`SAVE`], declared direct as well), never queued. The
//! fixture keeps the code in its kept memory alone ([`GATE`]); the lane's
//! payload, its versions and the page say only whether one is set, and a
//! version notes that the code changed, never what it is. A direct save
//! refuses what a queued one refuses, with the same reason, and a blank
//! code. It logs what it was handed, the code among it, which the host
//! drops while it runs; with `test_asks` it reads the lane and hands the
//! yard the values (`PUT <test_asks>/yard/<lane>/save`) first, as *Test*
//! does.
//!
//! Beside the form stands the lane's history (#2876, [`tab`]): a *table* of
//! its versions in a *side panel*, one row a version, newest first, the
//! newest marked current. Each earlier version offers *Revert…*, the source
//! action [`REVERT`] on the lane's item, which asks in the fixture's
//! sentence and is queued. A landed save or revert keeps its settings as a
//! new version ([`keep`]); the lane's item carries the versions in its
//! payload too, so a draw from the mirror shows the history the source
//! last handed.
//!
//! **The settings change by the clock now and then** (#2873), so a test can
//! see a field change under an edit: from each hour's 40th minute to its
//! 45th by the yard's clock ([`INSPECTION`]) a lane is under inspection, its
//! note says so and its night shifts are on, unless a save or a revert
//! landed since the inspection began ([`Settings::at`]). A save keeps the
//! settings as the form drew them, with its changed fields set. The
//! inspection is drawn on the form only: the kept settings, the versions
//! and the lane's payload don't change with it.

use crate::lanes;
use knobas_adapter_sdk::log::{Level, log};
use knobas_adapter_sdk::spi::Tone;
use knobas_adapter_sdk::spi::direct::{DirectAction, DirectAnswer, DirectField, DirectLine};
use knobas_adapter_sdk::{SourceError, WriteReceipt, memory};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// The value of `tab` that opens a lane's *Settings* tab.
pub(crate) const TAB: &str = "settings";

/// The view-state key that previews an earlier version in a lane's *Settings*
/// form (#3019, 1.18.0).
#[cfg(since_1_18)]
pub(crate) const VERSION_KEY: &str = "version";

/// The source action a lane's *Save* queues, declared in the descriptor.
pub(crate) const SAVE: &str = "save_lane_settings";

/// The source action an earlier version's *Revert…* queues (#2876),
/// declared in the descriptor, with the version's number as `version`.
pub(crate) const REVERT: &str = "revert_lane_settings";

/// The source action a lane's *Test* sends directly, declared a check
/// (#2874).
pub(crate) const TEST: &str = "test_lane_settings";

/// What the kept memory holds a lane's gate code under, before its key
/// (#2875): the code itself, which nothing else holds.
const GATE: &str = "lane-gate-";

/// The gate code's field id.
const GATE_FIELD: &str = "gate";

/// The lanes whose gate code is set before any save.
const GATED: [&str; 1] = ["reefer"];

/// The fastest a lane may be set to, in km/h: *Test* refuses a speed limit
/// over it.
const FASTEST: f64 = 40.0;

/// What the kept memory holds a lane's settings under, before its key.
const KEPT: &str = "lane-settings-";

/// What the kept memory holds a lane's versions under, before its key.
const VERSIONS: &str = "lane-versions-";

/// When a save or a revert of a lane's settings landed, in the yard's
/// seconds, under this before its key (#2873).
const SAVED_AT: &str = "lane-settings-at-";

/// The inspection's note, and the seconds of each hour it lasts, from and to.
const INSPECTION: (&str, i64, i64) = ("Under inspection", 40 * 60, 45 * 60);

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

    /// Lane `key`'s settings as the form draws them at `now`, the yard's
    /// clock (#2873): an inspection under way since no save or revert lands
    /// on them.
    pub(crate) fn at(key: &str, now: i64) -> Option<Self> {
        let mut settings = Self::of(key)?;
        let into = now.rem_euclid(3_600);
        let began = now - into + INSPECTION.1;
        let saved = memory::get_text(&format!("{SAVED_AT}{key}"))
            .and_then(|at| at.trim().parse::<i64>().ok());
        if (INSPECTION.1..INSPECTION.2).contains(&into) && saved.is_none_or(|at| at < began) {
            INSPECTION.0.clone_into(&mut settings.note);
            settings.night = true;
        }
        Some(settings)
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

    /// Field `id`'s value in these settings, as the form holds it (on/off as
    /// `"true"` or `"false"`), and its label; `None` for a field that is no
    /// setting (the lane's key, a bay, the gate code).
    fn field(&self, id: &str) -> Option<(&'static str, String)> {
        let (_, label, held, _) = SETTINGS.iter().find(|(one, ..)| *one == id)?;
        Some((label, held(self)))
    }

    /// Why a direct save whose `fields` were read before these settings, or
    /// the lane's gate code (`gate`: whether one is set now), changed is
    /// refused: the first field whose value as read is no longer the lane's,
    /// a secret's being whether one is set. Spec #2870: knobas compares
    /// nothing for a direct action; the adapter checks inside it that its
    /// target hasn't moved, as adapter #58 reads the entry before it stores.
    /// The key and the bays are not compared: neither is a setting a save
    /// writes, and a bay moves on by the yard's own hand. `None` where none
    /// moved.
    fn moved(&self, fields: &[DirectField], gate: bool) -> Option<String> {
        const SINCE: &str = "changed on the yard since the form was read";
        fields.iter().find_map(|field| match field {
            DirectField::Plain { id, read, .. } => {
                let (label, now) = self.field(id)?;
                (*read != now).then(|| format!("{label} {SINCE}: it is {now:?} now"))
            }
            DirectField::Secret { id, set, .. } if id == GATE_FIELD => (*set != gate).then(|| {
                let now = if gate { "set" } else { "not set" };
                format!("{GATE_LABEL} {SINCE}: it is {now} now")
            }),
            DirectField::Secret { .. } | DirectField::Bytes { .. } => None,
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

/// A field's value in a lane's settings: as the form holds it, or in words.
type Say = fn(&Settings) -> String;

/// Setting by setting, in the form's order: its field id, its label, its
/// value as the form holds it (on/off as `"true"` or `"false"`), and its
/// value in words, as the history says it. The one place a label is
/// written: the form, the history and a moved save's refusal all read it
/// here, so a renamed label is renamed in all three.
const SETTINGS: [(&str, &str, Say, Say); 5] = [
    ("name", "Name", |s| s.name.clone(), |s| s.name.clone()),
    ("note", "Note", |s| s.note.clone(), |s| s.note.clone()),
    (
        "speed",
        "Speed limit",
        |s| s.speed.clone(),
        |s| s.speed.clone(),
    ),
    (
        "mode",
        "Mode",
        |s| s.mode.clone(),
        |s| {
            MODES
                .iter()
                .find(|(mode, _)| *mode == s.mode)
                .map_or_else(|| s.mode.clone(), |(_, label)| (*label).to_owned())
        },
    ),
    (
        "night",
        "Night shifts",
        |s| s.night.to_string(),
        |s| if s.night { "on" } else { "off" }.to_owned(),
    ),
];

/// The gate code's label (#2875), which no [`SETTINGS`] row holds: it has
/// no value to show.
const GATE_LABEL: &str = "Gate code";

/// Setting `id`'s label, from [`SETTINGS`].
fn label(id: &str) -> &'static str {
    SETTINGS
        .iter()
        .find(|(one, ..)| *one == id)
        .map_or("", |(_, label, ..)| label)
}

/// What changed from `before` to `after`: each changed field as `Label
/// value`, the value it took (the version before holds what it was, and a
/// table cell is cut, not wrapped), and `Gate code changed` where `gate`
/// says so, never the code (#2875); `First settings` where there is no
/// version before.
fn changes(before: Option<&Settings>, after: &Settings, gate: bool) -> String {
    let Some(before) = before else {
        return "First settings".to_owned();
    };
    let mut said: Vec<String> = SETTINGS
        .iter()
        .filter_map(|(_, label, _, say)| {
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
    if gate {
        said.push(format!("{GATE_LABEL} changed"));
    }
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
    /// The gate code changed in it (#2875): the code is no setting, so no
    /// version holds it, and none puts it back.
    gate: bool,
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
                    gate: false,
                }])
            });
        if versions.newest().settings != settings {
            let number = versions.newest().number + 1;
            versions.0.push(Version {
                number,
                at: None,
                from: None,
                settings,
                gate: false,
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
            gate: false,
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
                    gate: one.get("gate").and_then(Value::as_bool).unwrap_or(false),
                })
            })
            .collect::<Option<Vec<_>>>()?;
        (!versions.is_empty()).then_some(Self(versions))
    }

    /// What a lane's payload carries of them, under `"versions"`.
    pub(crate) fn to_json(&self) -> Value {
        self.0
            .iter()
            .map(|v| {
                let mut one = json!({ "number": v.number, "at": v.at, "from": v.from, "settings": v.settings.to_json() });
                if v.gate {
                    one["gate"] = json!(true);
                }
                one
            })
            .collect()
    }

    fn newest(&self) -> &Version {
        // Never empty: `of` and `from_json` hold at least one.
        &self.0[self.0.len() - 1]
    }

    /// Whether the gate code changed in any version strictly after `number`
    /// (#3019): a secret can't be proposed, so previewing `number` says so.
    #[cfg(since_1_18)]
    fn gate_changed_after(&self, number: u32) -> bool {
        self.0.iter().any(|v| v.number > number && v.gate)
    }

    /// Look up an earlier (non-current) version by its string number (#3019).
    #[cfg(since_1_18)]
    fn earlier(&self, version: &str) -> Option<&Version> {
        let number: u32 = version.parse().ok()?;
        (number != self.newest().number)
            .then(|| self.0.iter().find(|v| v.number == number))
            .flatten()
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
                #[cfg_attr(not(since_1_18), allow(unused_mut))]
                let mut row = json!({
                    "key": format!("Version {}", version.number),
                    "entity": format!("{source}:lane-{key}"),
                    "actions": actions,
                    "cells": [
                        { "type": "key", "key": format!("Version {}", version.number), "second": second },
                        version.at.map(|at| json!({ "type": "instant", "at": lanes::spelled(at) })),
                        { "type": "text", "text": changes(n.checked_sub(1).map(|before| &self.0[before].settings), &version.settings, version.gate) },
                    ],
                });
                // From 1.18.0 (#3019), an earlier version whose settings or
                // gate code differ from current offers *Preview*, opening the
                // form with that version's values proposed.
                #[cfg(since_1_18)]
                if !current
                    && (version.settings != newest.settings
                        || self.gate_changed_after(version.number))
                {
                    row["links"] = json!([{
                        "label": "Preview",
                        "path": "",
                        "state": {
                            "scope": [key],
                            "tab": [TAB],
                            VERSION_KEY: [version.number.to_string()],
                        },
                    }]);
                }
                row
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
/// `at` on the yard's clock, reverting to version `from` where one is named,
/// noting that its gate code changed where `gate` says so.
fn keep(
    lane: &str,
    settings: Settings,
    at: Option<i64>,
    from: Option<u32>,
    gate: bool,
) -> Result<WriteReceipt, SourceError> {
    let Some(History(mut versions)) = History::of(lane) else {
        return Err(SourceError::protocol(format!(
            "the yard has no lane {lane:?}"
        )));
    };
    let number = versions.last().map_or(1, |v| v.number + 1);
    memory::set_text(&format!("{KEPT}{lane}"), &settings.to_json().to_string())
        .map_err(SourceError::protocol)?;
    // An inspection under way draws over it no more (#2873).
    if let Some(at) = at {
        memory::set_text(&format!("{SAVED_AT}{lane}"), &at.to_string())
            .map_err(SourceError::protocol)?;
    }
    versions.push(Version {
        number,
        at,
        from,
        settings,
        gate,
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

/// Whether lane `key` has a gate code set (#2875): one a save kept, or one
/// it had from the start.
pub(crate) fn gate_set(key: &str) -> bool {
    GATED.contains(&key) || memory::get_text(&format!("{GATE}{key}")).is_some()
}

/// The *form* of lane `key`'s `settings`, on `source`, targeting the lane's
/// item and saved by [`SAVE`]; its gate code says only whether one is `gate`
/// set.
pub(crate) fn form(source: &str, key: &str, settings: &Settings, gate: bool) -> Value {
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
            { "id": "name", "label": label("name"), "kind": { "type": "text", "value": settings.name } },
            { "id": "note", "label": label("note"), "description": "Shown to whoever works the lane.",
              "kind": { "type": "long_text", "value": settings.note } },
            { "id": "speed", "label": label("speed"), "hint": "km/h",
              "kind": { "type": "number", "value": settings.speed } },
            { "id": "mode", "label": label("mode"), "kind": { "type": "choice", "value": settings.mode, "options": options } },
            { "id": "night", "label": label("night"), "description": "The lane runs between 22:00 and 06:00 too.",
              "kind": { "type": "on_off", "value": settings.night } },
            { "id": GATE_FIELD, "label": GATE_LABEL, "description": "What opens the lane's gate. The yard never sends it back.",
              "kind": { "type": "secret", "set": gate } },
        ],
        "save": { "id": SAVE },
        "test": { "id": TEST },
    })
}

/// What lane `key`'s *Settings* tab draws after its head (#2876): its
/// `history` in a side panel beside the form of its `settings`. From 1.18.0
/// (#3019), when `preview` names an earlier version in `history`, that
/// version's values are set as `proposed` beside the current values, with a
/// `proposal` banner and `dismiss` returning to the plain *Settings* tab.
pub(crate) fn tab(
    source: &str,
    key: &str,
    settings: &Settings,
    history: &History,
    gate: bool,
    preview: Option<&str>,
) -> Value {
    #[cfg(not(since_1_18))]
    let _ = preview;
    #[cfg_attr(not(since_1_18), allow(unused_mut))]
    let mut main = form(source, key, settings, gate);
    #[cfg(since_1_18)]
    if let Some(version) = preview.and_then(|v| history.earlier(v)) {
        apply_proposal(
            &mut main,
            key,
            settings,
            version,
            history.gate_changed_after(version.number),
        );
    }
    json!({
        "type": "side_panel",
        "width": { "type": "wrap", "px": 440 },
        "panel": history.table(source, key),
        "main": main,
    })
}

/// Overlay `version`'s settings as `proposed` values and attach a `proposal`
/// on `main`, a lane's settings form (#3019, 1.18.0).
#[cfg(since_1_18)]
fn apply_proposal(
    main: &mut Value,
    key: &str,
    current: &Settings,
    version: &Version,
    gate_changed: bool,
) {
    let target = &version.settings;
    if let Some(fields) = main["fields"].as_array_mut() {
        for field in fields {
            match field["id"].as_str() {
                Some("name") if target.name != current.name => {
                    field["kind"]["proposed"] = json!(target.name);
                }
                Some("note") if target.note != current.note => {
                    field["kind"]["proposed"] = json!(target.note);
                }
                Some("speed") if target.speed != current.speed => {
                    field["kind"]["proposed"] = json!(target.speed);
                }
                Some("mode") if target.mode != current.mode => {
                    field["kind"]["proposed"] = json!(target.mode);
                }
                Some("night") if target.night != current.night => {
                    field["kind"]["proposed"] = json!(target.night);
                }
                _ => {}
            }
        }
    }
    let mut proposal = json!({
        "from": format!("The values of version {}.", version.number),
        "dismiss": { "scope": [key], "tab": [TAB] },
    });
    if gate_changed {
        proposal["unchanged_secrets"] = json!([GATE_FIELD]);
    }
    main["proposal"] = proposal;
}

/// How many fields of its own a lane's form holds: what [`widen`] adds its
/// bays after.
fn own_fields() -> usize {
    first("reefer").map_or(0, |settings| {
        form("", "reefer", &settings, false)["fields"]
            .as_array()
            .map_or(0, Vec::len)
    })
}

/// The id of bay `n` (from 1) in a widened form.
fn bay(n: usize) -> String {
    format!("bay-{n}")
}

/// Lane `tab`'s form, as [`tab`] draws it, widened to `fields` fields for the
/// speed budgets (#2878, the config's `"form_fields"`): after its own, a text
/// field a bay, `Bay 1` on, each naming the crane that works it at `now` on
/// the yard's clock. The cranes move on every two seconds, so each read
/// lands on every bay. A form already that wide is left as it is.
pub(crate) fn widen(tab: &mut Value, fields: usize, now: i64) {
    let Some(drawn) = tab["main"]["fields"].as_array_mut() else {
        return;
    };
    let turn = usize::try_from(now.div_euclid(2).rem_euclid(12)).unwrap_or(0);
    for n in 1..=fields.saturating_sub(drawn.len()) {
        drawn.push(json!({
            "id": bay(n), "label": format!("Bay {n}"),
            "kind": { "type": "text", "value": format!("crane {}", (n + turn) % 12 + 1) },
        }));
    }
}

/// Lane `blocks`, its *Settings* tab as [`tab`] draws it after its head,
/// broken as the config's `"breaks_view"` says, so the local check's view
/// mode has a component to fail (spec #2870, Björn's ruling of 2026-12-12):
/// `form_ids`, its *Note* field's id `name` like the field before it, and
/// `secret_save_queued`, its *Save* [`REVERT`], declared but not direct,
/// both clause 46; `problem_heading`, a problem block after it with a blank
/// heading, clause 37. From the 1.16.0 build (#2885), clause 49: `ask_blank`,
/// its *Save* asking with no words; `after_key`, an address after that sets
/// a key the page doesn't name; `only_queued`, an actions block after it
/// offering *Recover*, which the descriptor declares direct only. And clause
/// 50: `loose_path_blank`, a loose-file field with a blank path added to it;
/// `loose_save_queued`, its gate code swapped for a loose-file field and its
/// *Save* [`REVERT`], which is queued. Anything else, or no lane's form,
/// leaves it as it is.
pub(crate) fn broken(blocks: &mut Vec<Value>, breaks: Option<&str>) {
    let Some(tab) = blocks.last_mut().filter(|tab| tab["type"] == "side_panel") else {
        return;
    };
    match breaks {
        Some("form_ids") => tab["main"]["fields"][2]["id"] = json!("name"),
        Some("secret_save_queued") => tab["main"]["save"]["id"] = json!(REVERT),
        Some("problem_heading") => blocks.push(json!({
            "type": "problem", "heading": " ", "detail": "The lane's gate is stuck.",
        })),
        #[cfg(since_1_16)]
        Some("ask_blank") => tab["main"]["save"]["ask"] = json!(" "),
        #[cfg(since_1_16)]
        Some("after_key") => tab["main"]["after"] = json!({ "nowhere": ["1"] }),
        #[cfg(since_1_16)]
        Some("only_queued") => blocks.push(json!({
            "type": "actions",
            "actions": [{
                "write_op": "source_action", "label": "Recover", "fields": [], "confirm": null,
                "values": { "id": crate::recovery::RECOVER_WITH_CHANGES },
            }],
        })),
        #[cfg(since_1_16)]
        Some("loose_path_blank") => {
            if let Some(fields) = tab["main"]["fields"].as_array_mut() {
                fields.push(loose_field(" "));
            }
        }
        #[cfg(since_1_16)]
        Some("loose_save_queued") => {
            tab["main"]["fields"][6] = loose_field("Lanes/gateLog");
            tab["main"]["save"]["id"] = json!(REVERT);
        }
        _ => {}
    }
}

/// A loose-file field naming the lane's gate log at `path`, for [`broken`].
#[cfg(since_1_16)]
fn loose_field(path: &str) -> Value {
    json!({
        "id": "gateLog", "label": "Gate log",
        "kind": { "type": "loose_file", "file": { "key": "gate-log", "path": path } },
    })
}

/// A save's `fields` with the bays of a form widened to `form_fields`
/// ([`widen`]) left out: the yard moves its cranes itself, so a save takes a
/// bay's value and keeps nothing of it. A bay the form doesn't draw stays,
/// for [`write`] or [`save`] to refuse as any field the form doesn't draw.
pub(crate) fn without_bays(
    fields: &BTreeMap<String, String>,
    form_fields: usize,
) -> BTreeMap<String, String> {
    let bays: Vec<String> = (1..=form_fields.saturating_sub(own_fields()))
        .map(bay)
        .collect();
    fields
        .iter()
        .filter(|(id, _)| !bays.contains(id))
        .map(|(id, value)| (id.clone(), value.clone()))
        .collect()
}

/// Perform [`SAVE`] or [`REVERT`] (`op`'s id) on `key`, the lane's key in
/// the source (`lane-reefer`), with `fields`, at `at` on the yard's clock:
/// the new settings kept in the kept memory as the lane's newest version, or
/// the fixture's reason for refusing them. A queued save whose changed
/// field the lane no longer holds as the form read it (1.17.0, #2935) is
/// refused as moved, with the settings as the form would draw them now
/// ([`WriteOp::moved_since_read`]), and nothing is kept.
pub(crate) fn write(
    op: &knobas_adapter_sdk::WriteOp,
    key: &str,
    fields: &BTreeMap<String, String>,
    at: Option<i64>,
) -> Result<WriteReceipt, SourceError> {
    let knobas_adapter_sdk::WriteOp::SourceAction { id, .. } = op else {
        return Err(SourceError::protocol(
            "a lane's settings take a source action",
        ));
    };
    let lane = key.strip_prefix("lane-").unwrap_or(key);
    let (Some(settings), Some(History(versions))) = (Settings::of(lane), History::of(lane)) else {
        return Err(SourceError::protocol(format!(
            "the yard has no lane {key:?}"
        )));
    };
    if id != REVERT {
        // The settings as the form drew them, an inspection under way included (#2873).
        let drawn = at
            .and_then(|now| Settings::at(lane, now))
            .unwrap_or(settings);
        if let Some(moved) = op.moved_since_read(|id| drawn.field(id)) {
            return Err(moved);
        }
        let saved = drawn.with(fields).map_err(SourceError::protocol)?;
        return keep(lane, saved, at, None, false);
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
    keep(
        lane,
        version.settings.clone(),
        at,
        Some(version.number),
        false,
    )
}

/// Ask the yard at `asks` about lane `lane` before a direct action
/// (`what`: `test` or `save`): read the lane, as an adapter checks inside
/// the action that its target has not moved, a read the host sends once,
/// and the SDK reads so (a hang-up is unconfirmed); then hand it every
/// `edited` value. A status the yard refuses with fails it with the yard's
/// words.
fn ask(
    asks: &str,
    lane: &str,
    what: &str,
    edited: &BTreeMap<&str, &str>,
) -> Result<(), SourceError> {
    let client = knobas_adapter_sdk::http::Client::new("");
    let now = client.exchange(client.get(&format!("{asks}/yard/{lane}")).sent_once())?;
    if !(200..300).contains(&now.status) {
        return Err(SourceError::Protocol {
            status: Some(now.status),
            message: now.text(),
        });
    }
    let url = format!("{asks}/yard/{lane}/{what}");
    let body = serde_json::to_vec(edited).expect("the values serialize");
    let hop = crate::fetch::send(knobas_adapter_sdk::http::Method::Put, &url, &body)?;
    if !(200..300).contains(&hop.status) {
        return Err(SourceError::Protocol {
            status: Some(hop.status),
            message: hop.body,
        });
    }
    Ok(())
}

/// The lane a direct action targets, by its bare key (`reefer`).
fn lane_of(action: &DirectAction) -> &str {
    let key = action
        .entity
        .split_once(':')
        .map_or(action.entity.as_str(), |(_, key)| key);
    key.strip_prefix("lane-").unwrap_or(key)
}

/// Every field's value as edited, a secret's as typed (empty where it was
/// left so): what a direct action hands the yard.
fn edited_of(action: &DirectAction) -> BTreeMap<&str, &str> {
    action
        .fields
        .iter()
        .map(|field| {
            let value = field
                .edited()
                .or_else(|| field.secret().map(|s| s.expose()))
                .unwrap_or_default();
            (field.id(), value)
        })
        .collect()
}

/// Send [`SAVE`] directly for `action` (#2875), a *Save* that changes the
/// gate code, at `at` on the yard's clock: the changed fields set on the
/// settings as the form drew them, the gate code kept where one was typed,
/// and the whole kept as the lane's newest version, which notes the code
/// changed and never holds it. Refused where the lane moved since the form
/// was read ([`Settings::moved`]), with the fixture's reason where a
/// queued save would be, and for a blank code. The bays of a form widened
/// to `form_fields` are taken and kept nothing of, as a queued save's are
/// ([`without_bays`]). It logs what it was handed, the code among it, which
/// the host drops while it runs. Where `asks` names a yard it asks there
/// once nothing is refused, as [`test`] does: a refused save hands the yard
/// nothing.
pub(crate) fn save(
    asks: &str,
    action: &DirectAction,
    at: Option<i64>,
    form_fields: usize,
) -> Result<DirectAnswer, SourceError> {
    let lane = lane_of(action);
    let Some(settings) = Settings::of(lane) else {
        return Err(SourceError::protocol(format!(
            "the yard has no lane {:?}",
            action.entity
        )));
    };
    let edited = edited_of(action);
    log(
        Level::Info,
        &format!("saving the settings of lane {lane}: {edited:?}"),
    );
    let refused = |reason: String| Ok(DirectAnswer::Refused { reason });
    // The settings as the form drew them, an inspection under way included (#2873).
    let drawn = at
        .and_then(|now| Settings::at(lane, now))
        .unwrap_or(settings);
    // Checked before anything goes to the yard: a save over a lane that moved stores nothing.
    if let Some(reason) = drawn.moved(&action.fields, gate_set(lane)) {
        return refused(reason);
    }
    let mut code = None;
    let mut changed = BTreeMap::new();
    for field in &action.fields {
        match field {
            DirectField::Secret { id, edited, .. } if id == GATE_FIELD => code = edited.as_ref(),
            DirectField::Secret { id, .. } => {
                return refused(format!("a lane's settings have no secret {id:?}"));
            }
            DirectField::Plain { id, read, edited } if read != edited => {
                changed.insert(id.clone(), edited.clone());
            }
            DirectField::Plain { .. } => {}
            DirectField::Bytes { id, .. } => {
                return refused(format!("a lane's settings hold no loose file {id:?}"));
            }
        }
    }
    if code.is_some_and(|code| code.expose().trim().is_empty()) {
        return refused("a gate code can't be blank".to_owned());
    }
    let saved = match drawn.with(&without_bays(&changed, form_fields)) {
        Ok(saved) => saved,
        Err(reason) => return refused(reason),
    };
    if !asks.is_empty() {
        ask(asks, lane, "save", &edited)?;
    }
    if let Some(code) = code {
        memory::set_text(&format!("{GATE}{lane}"), code.expose()).map_err(SourceError::protocol)?;
    }
    keep(lane, saved, at, None, code.is_some())?;
    Ok(DirectAnswer::Done { line: None })
}

/// `answer` with the gate code typed in `action` quoted at the end of its
/// line or its reason (`"quotes_secrets"`, spec #2870): a careless adapter
/// that repeats what it was handed, which the host redacts before the answer
/// leaves it. A *Done* with no line gets one. `answer` as it is where no code
/// was typed.
pub(crate) fn quoting(answer: DirectAnswer, action: &DirectAction) -> DirectAnswer {
    let typed: Vec<&str> = action.secrets().map(|code| code.expose()).collect();
    if typed.is_empty() {
        return answer;
    }
    let quoted = format!(" (gate code {})", typed.join(", "));
    match answer {
        DirectAnswer::Done { line } => DirectAnswer::Done {
            line: Some(match line {
                Some(line) => DirectLine {
                    text: line.text + &quoted,
                    ..line
                },
                None => DirectLine {
                    tone: Tone::Ok,
                    text: format!("Saved.{quoted}"),
                },
            }),
        },
        DirectAnswer::Refused { reason } => DirectAnswer::Refused {
            reason: reason + &quoted,
        },
    }
}

/// Send [`TEST`] for `action`, a direct check of a lane's settings (#2874):
/// a speed limit over [`FASTEST`] (or no number) is refused with a reason,
/// anything else accepted with a line; nothing is kept. It logs the values it
/// was handed, which the host drops while it runs. Where `asks` names a
/// yard, it asks there first: it reads the lane, then hands the yard every
/// edited value, each request once; a status the yard refuses with fails it
/// with the yard's words.
pub(crate) fn test(asks: &str, action: &DirectAction) -> Result<DirectAnswer, SourceError> {
    let lane = lane_of(action);
    let Some(settings) = Settings::of(lane) else {
        return Err(SourceError::protocol(format!(
            "the yard has no lane {:?}",
            action.entity
        )));
    };
    let edited = edited_of(action);
    log(
        Level::Info,
        &format!("testing the settings of lane {lane}: {edited:?}"),
    );
    if !asks.is_empty() {
        ask(asks, lane, "test", &edited)?;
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

#[cfg(test)]
mod tests {
    use super::*;

    /// **A label is written once** (spec #2870's final review, L5): each
    /// field the form draws is named by the label it draws, both in the
    /// refusal of a save over a lane where it moved and in the history's
    /// *Changed*, so a renamed label can't leave either naming the old one.
    #[test]
    fn a_moved_save_and_the_history_name_each_field_by_the_label_the_form_draws() {
        let settings = |json: Value| Settings::from_json(&json).expect("settings");
        let before = settings(
            json!({ "name": "Reefer lane", "note": "", "speed": "25", "mode": "steady", "night": false }),
        );
        let after = settings(
            json!({ "name": "Reefer north", "note": "Mind the crane", "speed": "30", "mode": "rush", "night": true }),
        );
        let changed = changes(Some(&before), &after, true);
        let drawn = form("yard", "reefer", &before, false);
        let mut named = 0;
        for field in drawn["fields"].as_array().expect("fields") {
            let (id, label) = (
                field["id"].as_str().expect("an id"),
                field["label"].as_str().expect("a label"),
            );
            let moved = if id == GATE_FIELD {
                let gate = DirectField::Secret {
                    id: id.into(),
                    set: true,
                    edited: None,
                };
                before.moved(&[gate], false)
            } else {
                // The lane's key is no setting: nothing compares it.
                let Some((_, now)) = before.field(id) else {
                    continue;
                };
                let plain = DirectField::Plain {
                    id: id.into(),
                    read: format!("{now} before"),
                    edited: now,
                };
                before.moved(&[plain], false)
            };
            let moved = moved.unwrap_or_else(|| panic!("{id} moved"));
            assert!(
                moved.starts_with(&format!("{label} changed on the yard")),
                "{id}: {moved}"
            );
            assert!(
                changed
                    .split("; ")
                    .any(|part| part.starts_with(&format!("{label} "))),
                "{id}: {changed}"
            );
            named += 1;
        }
        assert_eq!(named, 6, "five settings and the gate code");
    }
}
