//! The yard's channels (#2796, spec #2784): where a lane meets another
//! system, modelled on the channels of `mockups/orchestra/` with invented
//! names. A **channel** is an item of its own kind under its lane: it has a
//! state, a name with its reference, a type and a direction, the steps of
//! the yard's flows that use it, and its last error.
//!
//! Synced when the config says `"lanes": true`, in the 1.11.0 build on.
//! Nothing is stored but the writes that landed: every channel is a
//! function of the yard's clock ([`crate::lanes::now`]) and those writes.
//!
//! * **The channels** are [`CHANNELS`], two or three a lane.
//! * **Its state** is `running` (`ok`) or `stopped` (`err`). One channel,
//!   [`STOPS`], stops on a schedule: for the first [`STOPPED_FOR`] seconds
//!   of every [`STOP_EVERY`] (Unix seconds), so it is stopped at noon and
//!   runs again ten minutes on. The others run unless a write stops them.
//! * **Its last error**: one channel, [`ERRS`], fails a call every
//!   [`ERROR_EVERY`] seconds, [`ERROR_AT`] into the period; the others have
//!   none until one is written.
//! * **A write that lands** is kept in the kept memory as what it did and
//!   its instant ([`land`]), as a transfer's is: *Start* runs a stopped
//!   channel and *Stop…* stops a running one, each until the next write or
//!   the schedule's next turn, whichever comes later; *Reset* clears the
//!   last error (and the counters a server would keep), until the next
//!   failed call. The latest of the schedule's turn and a write wins.
//! * **A channel's item** is `channel-<reference>`; its refresh answers it
//!   as it stands, and every run hands each channel that changed since the
//!   cursor's instant, a full sync all of them: the kind is exhaustive.

use chrono::{TimeZone, Utc};
use knobas_adapter_sdk::spi::{
    EntityRef, KindInfo, KindPaths, ParentPath, PayloadPath, StatePath, StateValue, Tone,
};
use knobas_adapter_sdk::{SyncItem, memory};
use serde_json::{Value, json};

use crate::lanes;

/// The channel kind.
pub const CHANNEL: &str = "channel";

/// What a channel's item key starts with; its reference follows.
pub const PREFIX: &str = "channel-";

/// One channel of the yard.
#[derive(Clone, Copy, Debug)]
pub struct Channel {
    /// Its reference, which names it on the server: `REEFER_PLUG_OUT`.
    pub reference: &'static str,
    /// What the server calls it: `Reefer plugs`.
    pub name: &'static str,
    /// Its lane, by its place in [`lanes::LANES`].
    pub lane: usize,
    /// How it talks: `REST`, `MQTT`, `SFTP`, `AS2`, `JMS`.
    pub kind: &'static str,
    /// `inbound` or `outbound`.
    pub direction: &'static str,
    /// The steps of the yard's flows that use it, by name.
    pub steps: &'static [&'static str],
}

/// The yard's channels, by lane.
pub const CHANNELS: [Channel; 7] = [
    Channel {
        reference: "REEFER_GATE_IN",
        name: "Reefer gate events",
        lane: 0,
        kind: "AS2",
        direction: "inbound",
        steps: &["Berth"],
    },
    Channel {
        reference: "REEFER_CRANE_OUT",
        name: "Reefer cranes",
        lane: 0,
        kind: "REST",
        direction: "outbound",
        steps: &["Lift"],
    },
    Channel {
        reference: "REEFER_PLUG_OUT",
        name: "Reefer plugs",
        lane: 0,
        kind: "MQTT",
        direction: "outbound",
        steps: &["Stack"],
    },
    Channel {
        reference: "FEEDER_MANIFEST_IN",
        name: "Feeder manifests",
        lane: 1,
        kind: "SFTP",
        direction: "inbound",
        steps: &["Pick"],
    },
    Channel {
        reference: "FEEDER_LASH_OUT",
        name: "Lashing gangs",
        lane: 1,
        kind: "REST",
        direction: "outbound",
        steps: &["Unlash", "Lash"],
    },
    Channel {
        reference: "RAIL_CRANE_OUT",
        name: "Rail cranes",
        lane: 2,
        kind: "REST",
        direction: "outbound",
        steps: &["Lift"],
    },
    Channel {
        reference: "RAIL_SEAL_OUT",
        name: "Seal printers",
        lane: 2,
        kind: "JMS",
        direction: "outbound",
        steps: &["Seal", "Sail"],
    },
];

/// The channel that stops on a schedule.
pub const STOPS: &str = "REEFER_PLUG_OUT";
/// How often the scheduled channel stops, in seconds: every 20 minutes.
pub const STOP_EVERY: i64 = 1200;
/// How long it stays stopped from each turn: 10 minutes.
pub const STOPPED_FOR: i64 = 600;

/// The channel that fails a call on a schedule.
pub const ERRS: &str = "FEEDER_LASH_OUT";
/// How often it fails a call: every 15 minutes.
pub const ERROR_EVERY: i64 = 900;
/// How far into each period the call fails.
pub const ERROR_AT: i64 = 420;

/// The errors its failed calls answer, in turn.
const ERRORS: [&str; 2] = [
    "Lashing gang 3 did not answer within 30 s.",
    "HTTP 503 from lashing.example: Service Unavailable.",
];

/// The kind, for the descriptor.
pub fn kind() -> KindInfo {
    KindInfo {
        id: CHANNEL.into(),
        label: "Channel".into(),
        plural: "Channels".into(),
        monogram: "CH".into(),
        full_sync_exhaustive: true,
        refreshes: true,
        title_stays_in_mirror: false,
        searchable: true,
    }
}

/// Where a channel keeps its lane and its state. No expiry: a channel
/// never ends, so it rests in no state and a write's read-back does not
/// follow it.
pub fn payload_paths() -> KindPaths {
    KindPaths {
        kind: CHANNEL.into(),
        parent: vec![ParentPath {
            kind: lanes::LANE.into(),
            at: PayloadPath::of(["lane"]),
            names: vec![PayloadPath::of(["name"])],
            key: vec![PayloadPath::of(["key"])],
        }],
        state: vec![StatePath {
            at: PayloadPath::of(["state"]),
            open: false,
            text_at: None,
            values: vec![
                StateValue::of("running", Tone::Ok),
                StateValue::of("stopped", Tone::Err),
            ],
        }],
        ..KindPaths::default()
    }
}

/// What a write that landed on a channel did (#2796).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// *Start*: runs a stopped channel.
    Start,
    /// *Stop…*: stops a running one.
    Stop,
    /// *Reset*: clears a running one's last error.
    Reset,
}

impl Act {
    const ALL: [(Act, &'static str); 3] = [
        (Act::Start, "start"),
        (Act::Stop, "stop"),
        (Act::Reset, "reset"),
    ];

    fn word(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(act, _)| *act == self)
            .map_or("", |(_, word)| word)
    }

    fn of(word: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .find(|(_, w)| *w == word)
            .map(|(act, _)| *act)
    }
}

/// What the kept memory holds the landed channel writes under: a line per
/// write, `<reference> <act>@<unix seconds>`, oldest first.
const LANDED: &str = "yard-channels";

/// Every landed channel write as the kept memory holds it (#2802): read
/// once for a whole walk, since a read is a host call.
pub fn kept() -> String {
    memory::get_text(LANDED).unwrap_or_default()
}

/// The writes that landed on channel `reference` by `now`, oldest first.
fn landed(reference: &str, now: i64) -> Vec<(Act, i64)> {
    landed_in(&kept(), reference, now)
}

/// [`landed`] in `kept`, the writes [`kept`] read.
fn landed_in(kept: &str, reference: &str, now: i64) -> Vec<(Act, i64)> {
    let mut of_it: Vec<(Act, i64)> = kept
        .lines()
        .filter_map(|line| {
            let (key, rest) = line.split_once(' ')?;
            let (act, at) = rest.split_once('@')?;
            (key == reference).then_some((Act::of(act)?, at.parse().ok()?))
        })
        .filter(|(_, at)| *at <= now)
        .collect();
    of_it.sort_by_key(|(_, at)| *at);
    of_it
}

/// Keep that `act` landed on channel `reference` at `at`.
///
/// # Errors
///
/// The kept memory's refusal, as the host words it.
pub fn land(reference: &str, act: Act, at: i64) -> Result<(), String> {
    let mut kept = memory::get_text(LANDED).unwrap_or_default();
    kept.push_str(&format!("{reference} {}@{at}\n", act.word()));
    memory::set_text(LANDED, &kept)
}

/// Where a channel stands at an instant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Standing {
    /// `running` or `stopped`.
    pub state: &'static str,
    /// When it came to that state, `None` for one that always ran.
    pub since: Option<i64>,
    /// Its last error and when, `None` for none since its last *Reset*.
    pub last_error: Option<(i64, &'static str)>,
}

impl Channel {
    /// Its lane's key and name.
    pub fn lane(&self) -> (&'static str, &'static str) {
        let (key, name, _) = lanes::LANES[self.lane];
        (key, name)
    }

    /// Where it stands at `now`, the writes that landed by then folded in.
    pub fn standing(&self, now: i64) -> Standing {
        self.standing_in(&kept(), now)
    }

    /// [`Self::standing`] with `kept`, the landed writes [`kept`] read.
    pub fn standing_in(&self, kept: &str, now: i64) -> Standing {
        let writes = landed_in(kept, self.reference, now);
        // The schedule's latest turn, for the channel that stops on one.
        let turn = (self.reference == STOPS).then(|| {
            let start = now.div_euclid(STOP_EVERY) * STOP_EVERY;
            if now - start < STOPPED_FOR {
                (start, "stopped")
            } else {
                (start + STOPPED_FOR, "running")
            }
        });
        let written = writes.iter().rev().find_map(|(act, at)| match act {
            Act::Start => Some((*at, "running")),
            Act::Stop => Some((*at, "stopped")),
            Act::Reset => None,
        });
        let (since, state) = match (turn, written) {
            (Some(turn), Some(write)) if write.0 >= turn.0 => (Some(write.0), write.1),
            (Some(turn), _) => (Some(turn.0), turn.1),
            (None, Some(write)) => (Some(write.0), write.1),
            (None, None) => (None, "running"),
        };
        let failed = (self.reference == ERRS).then(|| {
            let mut at = now.div_euclid(ERROR_EVERY) * ERROR_EVERY + ERROR_AT;
            if at > now {
                at -= ERROR_EVERY;
            }
            let turn = usize::try_from(at.div_euclid(ERROR_EVERY).rem_euclid(2)).unwrap_or(0);
            (at, ERRORS[turn])
        });
        let reset = writes
            .iter()
            .rev()
            .find(|(act, _)| *act == Act::Reset)
            .map(|(_, at)| *at);
        let last_error = failed.filter(|(at, _)| reset.is_none_or(|reset| reset < *at));
        Standing {
            state,
            since,
            last_error,
        }
    }

    /// Its item key, `channel-<reference>`.
    pub fn key(&self) -> String {
        format!("{PREFIX}{}", self.reference)
    }

    /// Its item at `now`, as a sync and a refresh hand it.
    pub fn item(&self, source: &str, now: i64) -> SyncItem {
        let standing = self.standing(now);
        let (lane_key, lane_name) = self.lane();
        let updated = [standing.since, standing.last_error.map(|(at, _)| at)]
            .into_iter()
            .flatten()
            .max();
        SyncItem {
            entity: EntityRef::new(source, &self.key()),
            kind: CHANNEL.into(),
            title: format!("{} {}", self.name, self.reference),
            body_text: format!(
                "{} {}: {} {} channel of the {lane_name}, {}, used by {}",
                self.name,
                self.reference,
                self.direction,
                self.kind,
                standing.state,
                self.steps.join(" and ")
            ),
            author: None,
            updated_at: updated.and_then(|at| Utc.timestamp_opt(at, 0).single()),
            payload: payload(self, &standing, (lane_key, lane_name)),
            web_url: None,
            deleted: false,
        }
    }
}

/// A channel's payload: where it stands and what it is.
fn payload(c: &Channel, standing: &Standing, (lane_key, lane_name): (&str, &str)) -> Value {
    json!({
        "key": c.key(),
        "reference": c.reference,
        "name": c.name,
        "lane": { "key": format!("lane-{lane_key}"), "name": lane_name },
        "type": c.kind,
        "direction": c.direction,
        "steps": c.steps,
        "state": standing.state,
        "since": standing.since.map(lanes::spelled),
        "last_error": standing.last_error.map(|(_, text)| text),
        "last_error_at": standing.last_error.map(|(at, _)| lanes::spelled(at)),
    })
}

/// The channel a transfer at step `step` of lane `lane` (its place in
/// [`lanes::LANES`]) uses (#2802): the lane's channel whose steps name it,
/// `None` for a step that uses none. A lane has at most one for a step.
pub fn of(lane: usize, step: &str) -> Option<&'static Channel> {
    CHANNELS
        .iter()
        .find(|c| c.lane == lane && c.steps.contains(&step))
}

/// The channel whose reference is `reference`, `None` for none.
pub fn by_reference(reference: &str) -> Option<&'static Channel> {
    CHANNELS.iter().find(|c| c.reference == reference)
}

/// The channel whose item key is `key`, `None` for a key of none.
pub fn by_key(key: &str) -> Option<&'static Channel> {
    let reference = key.strip_prefix(PREFIX)?;
    CHANNELS.iter().find(|c| c.reference == reference)
}

/// Every channel's item at `now`: a full sync's.
pub fn full(source: &str, now: i64) -> Vec<SyncItem> {
    CHANNELS.iter().map(|c| c.item(source, now)).collect()
}

/// The channels that changed between `since`, a cursor's instant, and
/// `now`: a run's. One written within the cursor's own second, which the
/// run before may not have seen, is handed too: a channel handed twice as it
/// stands changes nothing. The schedule turns on the clock alone, so the
/// run at the turn's own second saw it.
pub fn since(source: &str, since: i64, now: i64) -> Vec<SyncItem> {
    if now <= since {
        return Vec::new();
    }
    CHANNELS
        .iter()
        .filter(|c| {
            c.standing(since) != c.standing(now)
                || landed(c.reference, now).iter().any(|(_, at)| *at >= since)
        })
        .map(|c| c.item(source, now))
        .collect()
}

/// The channel keyed `key` at `now`, `None` for a key of none.
pub fn read(source: &str, key: &str, now: i64) -> Option<SyncItem> {
    by_key(key).map(|c| c.item(source, now))
}

/// One channel as the page's *Channels* table lists it: its record, read
/// live or from the mirror.
#[derive(Clone, Debug)]
pub struct Shown {
    pub channel: &'static Channel,
    /// `running` or `stopped`.
    pub state: &'static str,
    /// Its last error's text, and when it came (RFC 3339).
    pub last_error: Option<String>,
    pub last_error_at: Option<String>,
}

/// Every channel at `now`, as the table lists them.
pub fn shown(now: i64) -> Vec<Shown> {
    CHANNELS
        .iter()
        .map(|c| {
            let standing = c.standing(now);
            Shown {
                channel: c,
                state: standing.state,
                last_error: standing.last_error.map(|(_, text)| text.to_owned()),
                last_error_at: standing.last_error.map(|(at, _)| lanes::spelled(at)),
            }
        })
        .collect()
}

/// The channels of `payloads`, the records the mirror holds of the channel
/// kind, each as the sync wrote it: what a draw from the mirror lists. A
/// payload that is no channel's is left out; in [`CHANNELS`]' order.
pub fn recorded<'a>(payloads: impl IntoIterator<Item = &'a Value>) -> Vec<Shown> {
    let mut all: Vec<Shown> = payloads
        .into_iter()
        .filter_map(|payload| {
            let channel = by_key(payload.get("key")?.as_str()?)?;
            let state = ["running", "stopped"]
                .into_iter()
                .find(|s| payload.get("state").and_then(Value::as_str) == Some(*s))?;
            let text = |key: &str| payload.get(key).and_then(Value::as_str).map(str::to_owned);
            Some(Shown {
                channel,
                state,
                last_error: text("last_error"),
                last_error_at: text("last_error_at"),
            })
        })
        .collect();
    all.sort_by_key(|s| {
        CHANNELS
            .iter()
            .position(|c| c.reference == s.channel.reference)
    });
    all
}

/// The writes on a channel (#2796), declared in the descriptor beside the
/// transfers' row actions: each targets the channel's item, so the queue
/// holds it on a changed channel and reads the channel back.
pub(crate) const START: &str = "start_channel";
pub(crate) const STOP: &str = "stop_channel";
pub(crate) const RESET: &str = "reset_channel";
/// Each write: its id, the state it is taken in, what it does, and its
/// label: the one table the rows and the write path both read.
const WRITES: [(&str, &str, Act, &str); 3] = [
    (START, "stopped", Act::Start, "Start"),
    (STOP, "running", Act::Stop, "Stop…"),
    (RESET, "running", Act::Reset, "Reset"),
];

/// This module's keys in the fixture's descriptor: the channel writes.
pub(crate) fn describe(descriptor: &mut knobas_adapter_sdk::SourceDescriptor) {
    descriptor
        .source_actions
        .extend(WRITES.iter().map(|(id, ..)| (*id).to_owned()));
}

/// Perform channel write `id` on `entity`: `None` for an action that is no
/// channel's, so the caller goes on. A channel the yard has not, or one not
/// in the state the write is taken in, is refused with the fixture's
/// reason; a landed one is kept with its instant.
pub(crate) fn write(
    fixture: &crate::Fixture,
    entity: &str,
    id: &str,
) -> Option<Result<knobas_adapter_sdk::WriteReceipt, knobas_adapter_sdk::SourceError>> {
    use knobas_adapter_sdk::SourceError;
    let (_, from, act, _) = WRITES.iter().find(|(name, ..)| *name == id)?;
    Some((|| {
        fixture.healthy()?;
        let key = fixture.key(entity).unwrap_or_default();
        let (Some(now), Some(channel)) = (fixture.lanes, by_key(key)) else {
            return Err(SourceError::protocol(format!(
                "the yard has no channel {entity:?}"
            )));
        };
        let state = channel.standing(now).state;
        if state != *from {
            return Err(SourceError::protocol(format!(
                "{id} takes a {from} channel, and {} is {state}",
                channel.reference
            )));
        }
        land(channel.reference, *act, now).map_err(SourceError::protocol)?;
        Ok(knobas_adapter_sdk::WriteReceipt { remote_id: None })
    })())
}

/// The value of the yard's key `tab` that opens its *Channels* tab.
pub const TAB: &str = "channels";

/// The *Channels* tab's table (#2796) over `shown`, in `scope`, a lane's
/// key, or the whole yard (`None`): a row per channel, its state, its
/// reference with its name under it, its lane (only where the scope is
/// wider than one lane), its type, direction, the steps that use it and its
/// last error, and the writes its state allows. Each row names the
/// channel's item: *Start* a stopped one, which asks nothing; *Stop…* a
/// running one, which asks in a sentence, or *Reset* it, which asks nothing.
pub fn table(source: &str, shown: &[Shown], scope: Option<&str>) -> Value {
    let px = |px: u32| json!({ "type": "pixels", "px": px });
    let fr = |fr: u32| json!({ "type": "fraction", "fr": fr });
    let mut columns = vec![
        json!({ "label": "", "kind": "state", "width": px(26) }),
        json!({ "label": "Channel", "kind": "key", "width": { "type": "between", "least": 170, "most": 230 } }),
    ];
    if scope.is_none() {
        columns.push(json!({ "label": "Lane", "kind": "text", "width": px(110) }));
    }
    columns.extend([
        json!({ "label": "Type", "kind": "text", "width": px(64) }),
        json!({ "label": "Direction", "kind": "text", "width": px(84) }),
        json!({ "label": "Steps", "kind": "text", "width": px(120) }),
        json!({ "label": "Last error", "kind": "text", "width": fr(1) }),
        json!({ "label": "Failed at", "kind": "instant", "width": px(84) }),
    ]);
    let rows: Vec<Value> = shown
        .iter()
        .filter(|s| scope.is_none_or(|lane| s.channel.lane().0 == lane))
        .map(|s| {
            let c = s.channel;
            let tone = if s.state == "running" { "ok" } else { "err" };
            let mut cells = vec![
                json!({ "type": "state", "word": s.state, "tone": tone }),
                json!({ "type": "key", "key": c.reference, "second": c.name }),
            ];
            if scope.is_none() {
                cells.push(json!({ "type": "text", "text": c.lane().1 }));
            }
            cells.extend([
                json!({ "type": "text", "text": c.kind }),
                json!({ "type": "text", "text": c.direction }),
                json!({ "type": "text", "text": c.steps.join(", ") }),
                s.last_error
                    .as_ref()
                    .map_or(Value::Null, |text| json!({ "type": "text", "text": text })),
                s.last_error_at
                    .as_ref()
                    .map_or(Value::Null, |at| json!({ "type": "instant", "at": at })),
            ]);
            json!({
                "key": c.reference,
                "entity": format!("{source}:{}", c.key()),
                "actions": actions(c, s.state),
                "cells": cells,
            })
        })
        .collect();
    json!({
        "type": "table",
        "columns": columns,
        "rows": rows,
        "empty": "This lane has no channels.",
        "no_match": null,
    })
}

/// The writes a channel in `state` allows ([`WRITES`]): *Start* a stopped
/// one; *Stop…*, which asks in a sentence and is drawn as a danger, and
/// *Reset* a running one.
fn actions(c: &Channel, state: &str) -> Value {
    let allowed = WRITES.iter().filter(|(_, from, ..)| *from == state);
    let all: Vec<Value> = allowed
        .map(|(id, _, act, label)| {
            let mut action = json!({ "write_op": "source_action", "label": label, "fields": [], "confirm": null, "values": { "id": id } });
            if *act == Act::Stop {
                action["confirm"] = json!(format!(
                    "Stop {}? Nothing goes through it until it is started again: a transfer that reaches {} waits for it.",
                    c.reference,
                    c.steps.join(" or ")
                ));
                action["danger"] = json!(true);
            }
            action
        })
        .collect();
    Value::Array(all)
}
