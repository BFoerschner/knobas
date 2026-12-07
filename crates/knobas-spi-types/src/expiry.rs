//! A kind whose items **expire** (ADR-0068, #2751): what its adapter
//! declares, and how an item is read against it.
//!
//! An integration server runs a great many short-lived items, and its source
//! keeps them long after they finished. A kind of such items declares, on its
//! [`KindPaths`](crate::payload::KindPaths), where an item's finished instant
//! is, which values of its state chip rest with the keep time the adapter
//! suggests for each, and optionally a group with its label. The parent is
//! the one the kind already declares. knobas then removes an item that has
//! rested in a state longer than that state is kept for; the adapter never
//! sees the mirror nor the reader's keep times.
//!
//! Everything here is pure, so the engine, the install check and the
//! contract battery read an item the same way.

use serde::{Deserialize, Serialize};

use crate::payload::{KindPaths, PayloadPath, StatePath, at, parse_instant, resolve_string};

/// How long an item resting in a state is kept: the reader's six choices,
/// which are also what an adapter may suggest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[ts(export_to = "sources.ts")]
pub enum Keep {
    /// *Do not keep*: a finished item in this state is never written.
    #[serde(rename = "none")]
    DoNotKeep,
    #[serde(rename = "1d")]
    Day,
    #[serde(rename = "7d")]
    Week,
    #[serde(rename = "30d")]
    Month,
    #[serde(rename = "90d")]
    Quarter,
    /// *Forever*: an item in this state never expires.
    #[serde(rename = "forever")]
    Forever,
}

impl Keep {
    /// The six, shortest first: the order a choice lists them in.
    pub const ALL: [Keep; 6] = [
        Keep::DoNotKeep,
        Keep::Day,
        Keep::Week,
        Keep::Month,
        Keep::Quarter,
        Keep::Forever,
    ];

    /// How long an item rests before it expires: `None` for *forever*.
    #[must_use]
    pub fn duration(self) -> Option<chrono::Duration> {
        match self {
            Keep::DoNotKeep => Some(chrono::Duration::zero()),
            Keep::Day => Some(chrono::Duration::days(1)),
            Keep::Week => Some(chrono::Duration::days(7)),
            Keep::Month => Some(chrono::Duration::days(30)),
            Keep::Quarter => Some(chrono::Duration::days(90)),
            Keep::Forever => None,
        }
    }

    /// Whether an item that came to rest at `finished` is past this keep
    /// time at `now`. *Do not keep* holds nothing that finished, whenever.
    #[must_use]
    pub fn expired(
        self,
        finished: chrono::DateTime<chrono::Utc>,
        now: chrono::DateTime<chrono::Utc>,
    ) -> bool {
        match self {
            Keep::DoNotKeep => true,
            Keep::Forever => false,
            keep => keep.duration().is_some_and(|d| finished + d <= now),
        }
    }
}

/// That a kind's items expire (ADR-0068): declared on its
/// [`KindPaths`](crate::payload::KindPaths) as `expiry`, a constant of the
/// descriptor.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Expiry {
    /// Where an item's finished instant is, an ISO 8601 instant
    /// ([`parse_instant`]). Candidates, most specific first. Required: install
    /// refuses an expiring kind that declares none.
    #[serde(default)]
    pub finished: Vec<PayloadPath>,
    /// The values of the kind's state chip that rest, each with the keep
    /// time the adapter suggests. Each is a value the kind's `state` map
    /// names. An item in any other state never expires.
    #[serde(default)]
    pub rest: Vec<Rest>,
    /// What groups the kind's items inside a parent, where the reader may
    /// keep a group's items for a time of its own. `None`: no groups.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<ExpiryGroup>,
}

/// One resting state and the keep time the adapter suggests for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rest {
    /// The state's value, as the kind's state map names it (`done`).
    pub value: String,
    /// The adapter's suggestion: where the reader's choice starts.
    pub keep: Keep,
}

/// Where an expiring item's group is, and what a group is called.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExpiryGroup {
    /// What a reader calls one (`Flow`).
    pub label: String,
    /// Where the group's name is, a string. Candidates.
    #[serde(default)]
    pub at: Vec<PayloadPath>,
}

/// An item that rests, as expiry reads it off its record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resting {
    /// The resting state's value.
    pub value: String,
    /// When it came to rest.
    pub finished: chrono::DateTime<chrono::Utc>,
    /// Its group, where the kind declares one and the record names it.
    pub group: Option<String>,
}

/// The value of an item's state chip: the first candidate whose value its
/// own map names, as [`resolve_state`](crate::payload::resolve_state) picks
/// it, spelled as the map spells it. A boolean is spelled `true`/`false`.
#[must_use]
pub fn state_value(payload: &serde_json::Value, candidates: &[StatePath]) -> Option<String> {
    candidates.iter().find_map(|candidate| {
        let value = match at(payload, &candidate.at)? {
            serde_json::Value::String(text) if !text.trim().is_empty() => {
                serde_json::Value::String(text.trim().to_owned())
            }
            serde_json::Value::Bool(flag) => serde_json::Value::Bool(*flag),
            _ => return None,
        };
        candidate.values.iter().find(|v| v.value == value)?;
        Some(match value {
            serde_json::Value::String(text) => text,
            other => other.to_string(),
        })
    })
}

/// The first candidate that lands on an instant.
#[must_use]
pub fn resolve_instant(
    payload: &serde_json::Value,
    candidates: &[PayloadPath],
) -> Option<chrono::DateTime<chrono::Utc>> {
    candidates
        .iter()
        .find_map(|path| parse_instant(at(payload, path)?.as_str()?))
}

/// Whether an item rests, by its state alone ([`rests`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rests {
    /// Its state is one of its kind's resting states.
    Rests,
    /// Its kind declares resting states, and its state is none of them, or
    /// it has no state its kind's map names.
    DoesNotRest,
    /// Its kind declares no resting states.
    Undeclared,
}

/// Whether `payload`, an item of `paths.kind`, rests: its state against the
/// kind's declared resting states. Unlike [`Expiry::resting`], it asks for no
/// finished instant, so an item that has just come to rest and does not say
/// when yet rests all the same.
#[must_use]
pub fn rests(paths: &KindPaths, payload: &serde_json::Value) -> Rests {
    let Some(expiry) = &paths.expiry else {
        return Rests::Undeclared;
    };
    match state_value(payload, &paths.state) {
        Some(value) if expiry.suggested(&value).is_some() => Rests::Rests,
        _ => Rests::DoesNotRest,
    }
}

impl Expiry {
    /// The keep time the adapter suggests for `value`, or `None` for a state
    /// that does not rest.
    #[must_use]
    pub fn suggested(&self, value: &str) -> Option<Keep> {
        self.rest.iter().find(|r| r.value == value).map(|r| r.keep)
    }

    /// `payload` as expiry reads it: `None` unless it is in a resting state
    /// and names when it came to rest. `state` is the kind's state
    /// declaration.
    #[must_use]
    pub fn resting(&self, state: &[StatePath], payload: &serde_json::Value) -> Option<Resting> {
        let value = state_value(payload, state)?;
        self.suggested(&value)?;
        let finished = resolve_instant(payload, &self.finished)?;
        let group = self
            .group
            .as_ref()
            .and_then(|group| resolve_string(payload, &group.at));
        Some(Resting {
            value,
            finished,
            group,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::payload::StateValue;

    fn state() -> Vec<StatePath> {
        vec![StatePath {
            at: PayloadPath::of(["state"]),
            values: ["running", "done", "failed"]
                .into_iter()
                .map(|v| StateValue {
                    value: serde_json::json!(v),
                    tone: None,
                    text: None,
                })
                .collect(),
            ..StatePath::default()
        }]
    }

    fn expiry() -> Expiry {
        Expiry {
            finished: vec![PayloadPath::of(["finished"])],
            rest: vec![
                Rest {
                    value: "done".into(),
                    keep: Keep::Day,
                },
                Rest {
                    value: "failed".into(),
                    keep: Keep::Week,
                },
            ],
            group: Some(ExpiryGroup {
                label: "Flow".into(),
                at: vec![PayloadPath::of(["flow"])],
            }),
        }
    }

    fn at_(raw: &str) -> chrono::DateTime<chrono::Utc> {
        parse_instant(raw).unwrap()
    }

    #[test]
    fn an_item_rests_in_a_declared_state_with_a_finished_instant() {
        let done = serde_json::json!({
            "state": "done", "finished": "2026-12-01T12:00:00Z", "flow": "Load"
        });
        assert_eq!(
            expiry().resting(&state(), &done),
            Some(Resting {
                value: "done".into(),
                finished: at_("2026-12-01T12:00:00Z"),
                group: Some("Load".into()),
            })
        );
        let running = serde_json::json!({ "state": "running", "finished": null });
        assert_eq!(expiry().resting(&state(), &running), None);
        let unfinished = serde_json::json!({ "state": "failed", "finished": null });
        assert_eq!(expiry().resting(&state(), &unfinished), None);
        // A value the state map does not name is no state at all.
        let unknown = serde_json::json!({ "state": "gone", "finished": "2026-12-01T12:00:00Z" });
        assert_eq!(expiry().resting(&state(), &unknown), None);
    }

    #[test]
    fn an_item_rests_by_its_state_alone_and_a_kind_may_declare_no_resting_states() {
        let paths = KindPaths {
            kind: "transfer".into(),
            state: state(),
            expiry: Some(expiry()),
            ..KindPaths::default()
        };
        // No finished instant, and still at rest: the state alone decides.
        let done = serde_json::json!({ "state": "done" });
        assert_eq!(rests(&paths, &done), Rests::Rests);
        let running = serde_json::json!({ "state": "running", "finished": "2026-12-01T12:00:00Z" });
        assert_eq!(rests(&paths, &running), Rests::DoesNotRest);
        // No state its map names is no resting state either.
        let unknown = serde_json::json!({ "state": "gone" });
        assert_eq!(rests(&paths, &unknown), Rests::DoesNotRest);
        let undeclared = KindPaths {
            expiry: None,
            ..paths
        };
        assert_eq!(rests(&undeclared, &done), Rests::Undeclared);
    }

    #[test]
    fn a_keep_time_holds_an_item_until_it_has_rested_that_long() {
        let finished = at_("2026-12-01T12:00:00Z");
        let day_later = at_("2026-12-02T12:00:00Z");
        let just_before = at_("2026-12-02T11:59:59Z");
        assert!(Keep::Day.expired(finished, day_later));
        assert!(!Keep::Day.expired(finished, just_before));
        assert!(!Keep::Week.expired(finished, day_later));
        assert!(Keep::DoNotKeep.expired(finished, finished));
        assert!(Keep::DoNotKeep.expired(day_later, finished));
        assert!(!Keep::Forever.expired(finished, at_("2126-12-01T12:00:00Z")));
        assert!(Keep::Quarter.expired(finished, at_("2027-03-01T12:00:00Z")));
        assert!(!Keep::Month.expired(finished, at_("2026-12-31T11:00:00Z")));
    }
}
