//! The checks on a kind whose items expire (ADR-0068, #2751): the static one
//! install and the battery hold a descriptor to, and the data one a source's
//! first sync holds its records to. Beside them, the static one on a kind
//! whose items leave with their parent (#2855).
//!
//! The declaration itself is [`knobas_spi_types::expiry`]'s, on the kind's
//! [`KindPaths`](crate::KindPaths), so the engine and an adapter read it
//! from one place.

use std::collections::BTreeMap;

pub use knobas_spi_types::expiry::{
    Expiry, ExpiryGroup, Keep, Rest, Resting, resolve_instant, state_value,
};
use knobas_spi_types::payload::{KindPaths, PayloadPath, resolve_string};

use crate::SourceDescriptor;

/// The longest a group's label may be, as a page's name is.
pub const GROUP_LABEL_MAX: usize = 32;

/// Each expiring kind declares where its finished instant is, at least one
/// resting state, each a value its own state map names and none twice, and a
/// group, where it declares one, with a label and a path (ADR-0068). Static:
/// install holds it as its *expiry* rule, and the battery as clause 30.
///
/// # Errors
///
/// A sentence naming the kind and the fault.
pub fn check(descriptor: &SourceDescriptor) -> Result<(), String> {
    for paths in &descriptor.payload_paths {
        let Some(expiry) = &paths.expiry else {
            continue;
        };
        let kind = paths.kind.as_str();
        if !descriptor.entity_kinds.iter().any(|k| k.id == kind) {
            return Err(format!(
                "kind {kind:?} expires, and the descriptor declares no such kind"
            ));
        }
        if expiry.finished.is_empty() || expiry.finished.iter().any(blank) {
            return Err(format!(
                "kind {kind:?} expires, and declares no path to its finished instant"
            ));
        }
        if expiry.rest.is_empty() {
            return Err(format!(
                "kind {kind:?} expires, and declares no state that rests"
            ));
        }
        for (n, rest) in expiry.rest.iter().enumerate() {
            let value = rest.value.as_str();
            if expiry.rest[..n].iter().any(|r| r.value == value) {
                return Err(format!(
                    "kind {kind:?} names the resting state {value:?} twice"
                ));
            }
            let named = paths.state.iter().any(|candidate| {
                candidate
                    .values
                    .iter()
                    .any(|v| v.value == serde_json::Value::String(value.to_owned()))
            });
            if !named {
                return Err(format!(
                    "kind {kind:?} rests in {value:?}, which its state map does not name"
                ));
            }
        }
        if let Some(group) = &expiry.group {
            let label = group.label.trim();
            if label.is_empty() {
                return Err(format!("kind {kind:?} declares a group with a blank label"));
            }
            if label.chars().count() > GROUP_LABEL_MAX {
                return Err(format!(
                    "kind {kind:?} declares the group {label:?}, longer than \
                     {GROUP_LABEL_MAX} characters"
                ));
            }
            if group.at.is_empty() || group.at.iter().any(blank) {
                return Err(format!(
                    "kind {kind:?} declares the group {label:?} with no path to it"
                ));
            }
        }
    }
    Ok(())
}

/// Each kind whose items leave with their parent
/// ([`KindPaths::leaves_with_parent`]) is declared, and has a `parent` that
/// says where the parent is and its key: knobas finds the parent by that key
/// alone, so without one no item of the kind would ever leave (#2855).
/// Static: install holds it as its *leaves with parent* rule, and the
/// battery as clause 56.
///
/// # Errors
///
/// A sentence naming the kind and the fault.
pub fn check_leaves_with_parent(descriptor: &SourceDescriptor) -> Result<(), String> {
    for paths in &descriptor.payload_paths {
        if !paths.leaves_with_parent {
            continue;
        }
        let kind = paths.kind.as_str();
        if !descriptor.entity_kinds.iter().any(|k| k.id == kind) {
            return Err(format!(
                "kind {kind:?} leaves with its parent, and the descriptor declares no such kind"
            ));
        }
        let keyed = paths
            .parent
            .iter()
            .any(|parent| !blank(&parent.at) && parent.key.iter().any(|key| !blank(key)));
        if !keyed {
            return Err(format!(
                "kind {kind:?} leaves with its parent, and declares no path to its parent's key"
            ));
        }
    }
    Ok(())
}

fn blank(path: &PayloadPath) -> bool {
    path.segments().is_empty() || path.segments().iter().any(|s| s.trim().is_empty())
}

/// A declared path of an expiring kind that missed on the records (#2751):
/// expiry is off for the kind, and the health line names the path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpiryMiss {
    /// `finished` or `group`.
    pub field: String,
    /// The declared path, its segments joined by `.`.
    pub path: String,
}

/// What the records said of one expiring kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpiryVerdict {
    pub kind: String,
    pub miss: Option<ExpiryMiss>,
    /// Every declared path met a record that could say, so a verdict
    /// without a miss is a pass and not an absence of evidence.
    pub complete: bool,
}

/// The data check of the expiring kinds (ADR-0068, *The declaration*), fed
/// one record at a time, as the role data check is: the finished instant
/// must resolve on some record resting in a declared state, and the group,
/// where declared, on some record of the kind.
#[derive(Debug, Clone, Default)]
pub struct ExpiryCheck {
    kinds: BTreeMap<String, Seen>,
}

#[derive(Debug, Clone)]
struct Seen {
    paths: KindPaths,
    /// Records resting in a declared state, and of them those whose finished
    /// instant resolved.
    resting: u64,
    finished: u64,
    /// Records of the kind, and of them those whose group resolved.
    records: u64,
    grouped: u64,
}

impl ExpiryCheck {
    /// A check of `descriptor`'s expiring kinds.
    #[must_use]
    pub fn new(descriptor: &SourceDescriptor) -> Self {
        let kinds = descriptor
            .payload_paths
            .iter()
            .filter(|paths| paths.expiry.is_some())
            .map(|paths| {
                (
                    paths.kind.clone(),
                    Seen {
                        paths: paths.clone(),
                        resting: 0,
                        finished: 0,
                        records: 0,
                        grouped: 0,
                    },
                )
            })
            .collect();
        Self { kinds }
    }

    /// Whether any kind expires at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.kinds.is_empty()
    }

    /// The expiring kinds.
    pub fn kinds(&self) -> impl Iterator<Item = &str> {
        self.kinds.keys().map(String::as_str)
    }

    /// One record of `kind`.
    pub fn observe(&mut self, kind: &str, payload: &serde_json::Value) {
        let Some(seen) = self.kinds.get_mut(kind) else {
            return;
        };
        let Some(expiry) = &seen.paths.expiry else {
            return;
        };
        seen.records += 1;
        if let Some(group) = &expiry.group
            && resolve_string(payload, &group.at).is_some()
        {
            seen.grouped += 1;
        }
        let Some(value) = state_value(payload, &seen.paths.state) else {
            return;
        };
        if expiry.suggested(&value).is_none() {
            return;
        }
        seen.resting += 1;
        if resolve_instant(payload, &expiry.finished).is_some() {
            seen.finished += 1;
        }
    }

    /// The verdict on each expiring kind, in kind order.
    #[must_use]
    pub fn finish(&self) -> Vec<ExpiryVerdict> {
        self.kinds
            .iter()
            .map(|(kind, seen)| {
                let expiry = seen
                    .paths
                    .expiry
                    .as_ref()
                    .expect("only expiring kinds are kept");
                let first = |paths: &[PayloadPath]| {
                    paths
                        .first()
                        .map(|p| p.segments().join("."))
                        .unwrap_or_default()
                };
                let finished_miss = (seen.resting > 0 && seen.finished == 0).then(|| ExpiryMiss {
                    field: "finished".to_owned(),
                    path: first(&expiry.finished),
                });
                let group_miss = expiry.group.as_ref().and_then(|group| {
                    (seen.records > 0 && seen.grouped == 0).then(|| ExpiryMiss {
                        field: "group".to_owned(),
                        path: first(&group.at),
                    })
                });
                let complete = seen.resting > 0 && (expiry.group.is_none() || seen.records > 0);
                ExpiryVerdict {
                    kind: kind.clone(),
                    miss: finished_miss.or(group_miss),
                    complete,
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{KindInfo, ParentPath, StatePath, StateValue};

    fn kind_info(id: &str) -> KindInfo {
        KindInfo {
            id: id.into(),
            label: "Run".into(),
            plural: "Runs".into(),
            monogram: "RN".into(),
            full_sync_exhaustive: false,
            refreshes: false,
            title_stays_in_mirror: false,
            searchable: true,
        }
    }

    fn paths(expiry: Expiry) -> KindPaths {
        KindPaths {
            kind: "run".into(),
            state: vec![StatePath {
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
            }],
            expiry: Some(expiry),
            ..KindPaths::default()
        }
    }

    fn good() -> Expiry {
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

    fn descriptor(expiry: Expiry) -> SourceDescriptor {
        let mut d: SourceDescriptor = serde_json::from_value(serde_json::json!({
            "id": "runs", "adapter_kind": "runs", "name": "Runs", "capabilities": [],
            "adapter_version": "1.0.0", "auth_methods": [], "write_ops": [],
            "entity_kinds": [], "config_schema": {}
        }))
        .unwrap();
        d.entity_kinds = vec![kind_info("run")];
        d.payload_paths = vec![paths(expiry)];
        d
    }

    #[test]
    fn a_whole_declaration_passes() {
        assert_eq!(check(&descriptor(good())), Ok(()));
        assert_eq!(
            check(&descriptor(Expiry {
                group: None,
                ..good()
            })),
            Ok(())
        );
    }

    #[test]
    fn each_fault_of_a_declaration_is_named() {
        let refused = |expiry: Expiry| check(&descriptor(expiry)).unwrap_err();
        assert_eq!(
            refused(Expiry {
                finished: Vec::new(),
                ..good()
            }),
            "kind \"run\" expires, and declares no path to its finished instant"
        );
        assert_eq!(
            refused(Expiry {
                rest: Vec::new(),
                ..good()
            }),
            "kind \"run\" expires, and declares no state that rests"
        );
        let mut twice = good();
        twice.rest[1].value = "done".into();
        assert_eq!(
            refused(twice),
            "kind \"run\" names the resting state \"done\" twice"
        );
        let mut unnamed = good();
        unnamed.rest[1].value = "gone".into();
        assert_eq!(
            refused(unnamed),
            "kind \"run\" rests in \"gone\", which its state map does not name"
        );
        let mut blank_label = good();
        blank_label.group.as_mut().unwrap().label = " ".into();
        assert_eq!(
            refused(blank_label),
            "kind \"run\" declares a group with a blank label"
        );
        let mut no_path = good();
        no_path.group.as_mut().unwrap().at = Vec::new();
        assert_eq!(
            refused(no_path),
            "kind \"run\" declares the group \"Flow\" with no path to it"
        );
        let mut d = descriptor(good());
        d.entity_kinds.clear();
        assert_eq!(
            check(&d).unwrap_err(),
            "kind \"run\" expires, and the descriptor declares no such kind"
        );
    }

    #[test]
    fn a_kind_that_leaves_with_its_parent_says_where_its_parent_s_key_is() {
        let keyed = ParentPath {
            kind: "lane".into(),
            at: PayloadPath::of(["lane"]),
            names: vec![PayloadPath::of(["name"])],
            key: vec![PayloadPath::of(["key"])],
        };
        let declaring = |leaves_with_parent: bool, parent: Vec<ParentPath>| {
            let mut d = descriptor(good());
            d.payload_paths = vec![KindPaths {
                kind: "run".into(),
                parent,
                leaves_with_parent,
                ..KindPaths::default()
            }];
            d
        };
        // With no keep times of its own.
        assert_eq!(
            check_leaves_with_parent(&declaring(true, vec![keyed.clone()])),
            Ok(())
        );
        assert_eq!(
            check_leaves_with_parent(&declaring(false, Vec::new())),
            Ok(())
        );

        let keyless = ParentPath {
            key: Vec::new(),
            ..keyed.clone()
        };
        let blank_key = ParentPath {
            key: vec![PayloadPath::of([" "])],
            ..keyed.clone()
        };
        // The empty `at` addresses the record itself, never its own parent.
        let nowhere = ParentPath {
            at: PayloadPath::default(),
            ..keyed.clone()
        };
        for parent in [Vec::new(), vec![keyless, blank_key, nowhere]] {
            assert_eq!(
                check_leaves_with_parent(&declaring(true, parent)).unwrap_err(),
                "kind \"run\" leaves with its parent, and declares no path to its parent's key"
            );
        }
        let mut undeclared = declaring(true, vec![keyed]);
        undeclared.entity_kinds.clear();
        assert_eq!(
            check_leaves_with_parent(&undeclared).unwrap_err(),
            "kind \"run\" leaves with its parent, and the descriptor declares no such kind"
        );
    }

    #[test]
    fn the_records_must_resolve_the_finished_instant_and_the_group() {
        let d = descriptor(good());
        let mut fine = ExpiryCheck::new(&d);
        fine.observe(
            "run",
            &serde_json::json!({ "state": "running", "flow": "Load" }),
        );
        // Nothing rested yet: no evidence about the finished instant.
        assert_eq!(fine.finish()[0].miss, None);
        assert!(!fine.finish()[0].complete);
        fine.observe(
            "run",
            &serde_json::json!({ "state": "done", "finished": "2026-12-01T12:00:00Z" }),
        );
        assert_eq!(
            fine.finish(),
            [ExpiryVerdict {
                kind: "run".into(),
                miss: None,
                complete: true
            }]
        );

        let mut unfinished = ExpiryCheck::new(&d);
        unfinished.observe(
            "run",
            &serde_json::json!({ "state": "done", "ended": "2026-12-01T12:00:00Z", "flow": "x" }),
        );
        assert_eq!(
            unfinished.finish()[0].miss,
            Some(ExpiryMiss {
                field: "finished".into(),
                path: "finished".into()
            })
        );

        let mut ungrouped = ExpiryCheck::new(&d);
        ungrouped.observe(
            "run",
            &serde_json::json!({ "state": "done", "finished": "2026-12-01T12:00:00Z" }),
        );
        assert_eq!(
            ungrouped.finish()[0].miss,
            Some(ExpiryMiss {
                field: "group".into(),
                path: "flow".into()
            })
        );
    }
}
