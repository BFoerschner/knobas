//! The data half of a role check (ADR-0028, *The checks*; issue #1199): the
//! declared paths a claimed role requires, held to the records a sync
//! emitted.
//!
//! [`check`](super::check) is the static half: it reads the descriptor and
//! nothing else. This one reads records. It asks of each path a role's
//! [`Minimum`](super::Minimum) requires the two questions the contract
//! battery's clause 6 asks of every declared path, and asks them the same
//! way, over the corpus rather than one record:
//!
//! * **a wrong shape**: the path leads to a value of the wrong type (a status
//!   declared one segment short reaches the `{"name": …}` object). One record
//!   is enough to say so.
//! * **a missing key**: no record of the kind resolved the field, and some
//!   record has an object where the path's next key would sit without that
//!   key (see [`names_a_missing_key`]). An unassigned ticket's `null` is the
//!   source saying nothing, not a miss. Neither is an absent [`Field::Parent`]:
//!   Jira leaves `fields.parent` out of a ticket with no parent, so a project
//!   with no epics or sub-tasks would otherwise lose its Tickets surface. A
//!   parent's wrong shape is still a miss, and so is a missing
//!   [`Field::ParentOf`] (a branch always has its repo).
//!
//! The optional paths a claimed kind declares in place of the shell's old
//! fixed reads -- a thread and its entries (#2682), a parent's key (#2684),
//! the recorded links and their entries (#2685), a monitor's address and a
//! run's status text (#2686) -- are held the same way wherever they are
//! declared, inside the entries and the parent they sit in. The config key
//! naming a source's projects (#2686) is not in a record, so no record can
//! hold it.
//!
//! A kind the records hold none of is not judged: there is no evidence, and
//! the verdict says which kinds it saw so the caller can tell "passed" from
//! "not asked yet".
//!
//! Streaming: [`DataCheck::observe`] takes one record at a time, so a sync
//! engine can feed it from its sink without holding the corpus.

use std::collections::BTreeSet;

use knobas_spi_types::payload::{KindPaths, PayloadPath, at, names_a_missing_key};
use serde_json::Value;

use super::{Field, KindOf, minimum};
use crate::SourceDescriptor;

/// One declared path of a claimed role that missed on the records the
/// source's syncs emitted (#1199, ADR-0028), so the shell does not draw that
/// role for the source.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "sources.ts")]
pub struct RoleMiss {
    /// The role, as claimed (`ticket-system`).
    pub role: String,
    /// The kind whose records missed (`ticket`).
    pub kind: String,
    /// The [`KindPaths`] field (`priority`).
    pub field: String,
    /// The declared path that missed, its segments joined by `.`
    /// (`fields.priorityy.name`).
    pub path: String,
}

/// What the records said about one claimed built-in role.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoleVerdict {
    pub role: String,
    /// The first required path that missed, in the minimum's order.
    pub miss: Option<RoleMiss>,
    /// The required kinds with paths that some record was of.
    pub seen: BTreeSet<String>,
    /// Every required kind with paths was seen, so a verdict without a miss
    /// is a pass and not an absence of evidence.
    pub complete: bool,
}

#[derive(Debug, Clone, Copy)]
pub(super) enum Shape {
    Text,
    Instant,
    Flag,
    /// A JSON number (#1224): a monitor's response time.
    Number,
    /// A state: a string or a boolean.
    TextOrFlag,
    List,
    /// One object, or an array of objects.
    Parent,
    /// One JSON object (#2050): a saved view's sprint.
    Object,
    /// A string or a JSON number (#2709): a saved view's id.
    TextOrNumber,
}

impl Shape {
    fn fits(self, value: &Value) -> bool {
        match self {
            Shape::Text => value.is_string(),
            Shape::Instant => value
                .as_str()
                .is_some_and(|t| knobas_spi_types::payload::parse_instant(t).is_some()),
            Shape::Flag => value.is_boolean(),
            Shape::Number => value.is_number(),
            Shape::TextOrFlag => value.is_string() || value.is_boolean(),
            Shape::List => value.is_array(),
            Shape::Parent => {
                value.is_object()
                    || value
                        .as_array()
                        .is_some_and(|chain| chain.iter().all(Value::is_object))
            }
            Shape::Object => value.is_object(),
            Shape::TextOrNumber => value.is_string() || value.is_number(),
        }
    }
}

/// Where a need's candidates are read: on the record, or inside each
/// object a declared container holds (#2682, #2684).
#[derive(Debug, Clone)]
enum Within {
    /// The record itself.
    Record,
    /// Each object entry of the array at this path: a thread's comments.
    Entries(PayloadPath),
    /// The parent object at this path, or the last element of the array
    /// there: what a parent's key is read inside.
    Parent(PayloadPath),
}

impl Within {
    /// The values the candidates are read inside, on one record.
    fn targets<'a>(&self, payload: &'a Value) -> Vec<&'a Value> {
        match self {
            Within::Record => vec![payload],
            Within::Entries(path) => at(payload, path)
                .and_then(Value::as_array)
                .map(|entries| entries.iter().filter(|e| e.is_object()).collect())
                .unwrap_or_default(),
            Within::Parent(path) => match at(payload, path) {
                Some(object @ Value::Object(_)) => vec![object],
                Some(Value::Array(chain)) => {
                    chain.last().filter(|e| e.is_object()).into_iter().collect()
                }
                _ => Vec::new(),
            },
        }
    }
}

/// One required path, and what the records showed of it.
#[derive(Debug, Clone)]
struct Need {
    role_at: usize,
    kind: String,
    field: &'static str,
    shape: Shape,
    within: Within,
    candidates: Vec<PayloadPath>,
    /// An absent key is the record having none (a ticket with no parent),
    /// never a misnamed path.
    absent_is_none: bool,
    resolved: bool,
    wrong: Option<String>,
    missing: Option<String>,
}

/// The data check of one descriptor's role claims, fed one record at a time.
#[derive(Debug, Clone)]
pub struct DataCheck {
    roles: Vec<(String, BTreeSet<String>)>,
    needs: Vec<Need>,
    seen: BTreeSet<String>,
}

fn dotted(path: &PayloadPath) -> String {
    path.segments().join(".")
}

/// Where `paths` declares `field`, and what it must lead to: the one map from
/// a [`Field`] to its [`KindPaths`] candidates, which
/// [`Field::declared_in`] reads too.
pub(super) fn needs_of(field: Field, paths: &KindPaths) -> (Shape, Vec<PayloadPath>) {
    let plain = |v: &Vec<PayloadPath>| v.clone();
    let lists =
        |v: &Vec<knobas_spi_types::payload::ListPath>| v.iter().map(|l| l.at.clone()).collect();
    match field {
        Field::StatusName => (Shape::Text, plain(&paths.status_name)),
        Field::Priority => (Shape::Text, plain(&paths.priority)),
        Field::Assignee => (Shape::Text, plain(&paths.assignee)),
        Field::IssueType => (Shape::Text, plain(&paths.issue_type)),
        Field::ProjectKey => (Shape::Text, plain(&paths.project_key)),
        Field::Head => (Shape::Text, plain(&paths.head)),
        Field::Base => (Shape::Text, plain(&paths.base)),
        Field::Commit => (Shape::Text, plain(&paths.commit)),
        Field::DefaultBranch => (Shape::Text, plain(&paths.default_branch)),
        Field::Name => (Shape::Text, plain(&paths.name)),
        Field::Pipeline => (Shape::Text, plain(&paths.pipeline)),
        Field::Number => (Shape::Text, plain(&paths.number)),
        Field::Branch => (Shape::Text, plain(&paths.branch)),
        Field::Started => (Shape::Instant, plain(&paths.started)),
        Field::Finished => (Shape::Instant, plain(&paths.finished)),
        Field::Merged => (Shape::Flag, plain(&paths.merged)),
        Field::ResponseTime => (Shape::Number, plain(&paths.response_time)),
        Field::SourceQuery => (Shape::Text, plain(&paths.source_query)),
        Field::BoardType => (Shape::Text, plain(&paths.board_type)),
        Field::SubQuery => (Shape::Text, plain(&paths.sub_query)),
        Field::Sprint => (Shape::Object, plain(&paths.sprint)),
        Field::Description => (Shape::Text, plain(&paths.description)),
        Field::State => (
            Shape::TextOrFlag,
            paths.state.iter().map(|s| s.at.clone()).collect(),
        ),
        Field::Labels => (Shape::List, lists(&paths.labels)),
        Field::Reviewers => (Shape::List, lists(&paths.reviewers)),
        Field::Parent => (
            Shape::Parent,
            paths.parent.iter().map(|p| p.at.clone()).collect(),
        ),
        Field::ParentOf(kind) => (
            Shape::Parent,
            paths
                .parent
                .iter()
                .filter(|p| p.kind == kind)
                .map(|p| p.at.clone())
                .collect(),
        ),
    }
}

/// The optional paths a claimed kind declares in place of the shell's old
/// fixed reads (spec #2638, milestone 4), held as a required path is
/// wherever they are declared (#2682, #2684): a renamed key fails the check
/// rather than switching a feature off without a word. Each thread
/// candidate's list, and inside its entries the text, the author, the time
/// and the mentions list; the record's own mentions list (#2683); each
/// parent candidate's key, inside the parent; each links candidate's list,
/// and inside its entries the other end, the relation and the label
/// (#2685); a monitor's address and a run's status text (#2686). A thread,
/// a parent or a link list the record does not have is no evidence.
fn declared_needs(role_at: usize, paths: &KindPaths) -> Vec<Need> {
    let need =
        |field: &'static str, shape: Shape, within: Within, candidates: Vec<PayloadPath>| Need {
            role_at,
            kind: paths.kind.clone(),
            field,
            shape,
            within,
            candidates,
            absent_is_none: false,
            resolved: false,
            wrong: None,
            missing: None,
        };
    let mut needs = Vec::new();
    for thread in &paths.comments {
        needs.push(need(
            "comments",
            Shape::List,
            Within::Record,
            vec![thread.at.clone()],
        ));
        let entries = || Within::Entries(thread.at.clone());
        for (field, shape, candidates) in [
            ("comments.body", Shape::Text, thread.body.clone()),
            ("comments.author", Shape::Text, thread.author.clone()),
            (
                "comments.author_name",
                Shape::Text,
                thread.author_name.clone(),
            ),
            ("comments.created", Shape::Instant, thread.created.clone()),
            (
                "comments.mentions",
                Shape::List,
                thread.mentions.iter().map(|l| l.at.clone()).collect(),
            ),
        ] {
            if !candidates.is_empty() {
                needs.push(need(field, shape, entries(), candidates));
            }
        }
    }
    if !paths.mentions.is_empty() {
        needs.push(need(
            "mentions",
            Shape::List,
            Within::Record,
            paths.mentions.iter().map(|l| l.at.clone()).collect(),
        ));
    }
    for parent in paths.parent.iter().filter(|p| !p.key.is_empty()) {
        needs.push(need(
            "parent.key",
            Shape::Text,
            Within::Parent(parent.at.clone()),
            parent.key.clone(),
        ));
    }
    for links in &paths.links {
        needs.push(need(
            "links",
            Shape::List,
            Within::Record,
            vec![links.at.clone()],
        ));
        let entries = || Within::Entries(links.at.clone());
        // One need for the other end, `outward` and `inward` together: each
        // entry carries one of the two, so a corpus whose links all point
        // one way still resolves it.
        let target: Vec<PayloadPath> = links.outward.iter().chain(&links.inward).cloned().collect();
        for (field, candidates) in [
            ("links.target", target),
            ("links.relation", links.relation.clone()),
            ("links.label", links.label.clone()),
        ] {
            if !candidates.is_empty() {
                needs.push(need(field, Shape::Text, entries(), candidates));
            }
        }
    }
    // A monitor's address and a run's status text (#2686): a record without
    // the key says nothing (a queued build has no status text yet), as an
    // absent parent does, so only a wrong shape is a miss. Neither is a
    // role's minimum, and a renamed key here would otherwise take the whole
    // role off the source for a line of text; battery clause 6 still holds
    // the key to the adapter's own corpus.
    for (field, candidates) in [
        ("address", &paths.address),
        ("status_text", &paths.status_text),
    ] {
        if !candidates.is_empty() {
            needs.push(Need {
                absent_is_none: true,
                ..need(field, Shape::Text, Within::Record, candidates.clone())
            });
        }
    }
    needs
}

/// A saved-view kind's declared paths (#2709): its kind, id, query, columns
/// and keys, held for their shape only, as `address` is: a filter may omit
/// its columns, and a record without the key says nothing. Battery clause 6
/// holds each to the adapter's own corpus. Only these are held on a role's
/// optional kind: what else such a kind declares stays unchecked here, as it
/// was before #2709.
fn saved_view_needs(role_at: usize, paths: &KindPaths) -> Vec<Need> {
    let mut needs = Vec::new();
    for (field, shape, candidates) in [
        ("view_kind", Shape::Text, paths.view_kind.clone()),
        ("view_id", Shape::TextOrNumber, paths.view_id.clone()),
        ("view_query", Shape::Text, paths.view_query.clone()),
        ("view_columns", Shape::List, paths.view_columns.clone()),
        (
            "view_keys",
            Shape::List,
            paths.view_keys.iter().map(|l| l.at.clone()).collect(),
        ),
    ] {
        if !candidates.is_empty() {
            needs.push(Need {
                role_at,
                kind: paths.kind.clone(),
                field,
                shape,
                within: Within::Record,
                candidates,
                absent_is_none: true,
                resolved: false,
                wrong: None,
                missing: None,
            });
        }
    }
    needs
}

/// The kind a minimum's [`KindOf`] names on this descriptor, and its paths:
/// by id, or the first emitted kind declaring the frame, as
/// [`check`](super::check) picks it.
fn kind_paths(d: &SourceDescriptor, of: KindOf) -> Option<&KindPaths> {
    let emitted = |id: &str| d.entity_kinds.iter().any(|k| k.id == id);
    match of {
        KindOf::Id(id) => d.payload_paths.iter().find(|p| p.kind == id),
        KindOf::Frame(frame) => d
            .payload_paths
            .iter()
            .find(|p| p.frame == Some(frame) && emitted(&p.kind)),
    }
}

impl DataCheck {
    /// The check of every built-in role `descriptor` claims. A custom role has
    /// no minimum and nothing to check; a claim the static check would refuse
    /// (a kind with no declared paths) checks what it can.
    #[must_use]
    pub fn new(descriptor: &SourceDescriptor) -> Self {
        let mut roles = Vec::new();
        let mut needs = Vec::new();
        for claim in &descriptor.roles {
            let Some(min) = minimum(&claim.role) else {
                continue;
            };
            let role_at = roles.len();
            let mut kinds = BTreeSet::new();
            for need in min.kinds.iter().filter(|n| !n.paths.is_empty()) {
                let Some(paths) = kind_paths(descriptor, need.kind) else {
                    continue;
                };
                kinds.insert(paths.kind.clone());
                for field in need.paths {
                    let (shape, candidates) = needs_of(*field, paths);
                    needs.push(Need {
                        role_at,
                        kind: paths.kind.clone(),
                        field: field.name(),
                        shape,
                        within: Within::Record,
                        candidates,
                        absent_is_none: matches!(field, Field::Parent),
                        resolved: false,
                        wrong: None,
                        missing: None,
                    });
                }
                needs.extend(declared_needs(role_at, paths));
            }
            for opt in min.optional_kinds {
                let Some(paths) = kind_paths(descriptor, opt.kind) else {
                    continue;
                };
                needs.extend(saved_view_needs(role_at, paths));
            }
            roles.push((claim.role.clone(), kinds));
        }
        Self {
            roles,
            needs,
            seen: BTreeSet::new(),
        }
    }

    /// Whether there is anything to check: some claimed role is built in.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.roles.is_empty()
    }

    /// The roles this check judges, in claim order.
    pub fn roles(&self) -> impl Iterator<Item = &str> {
        self.roles.iter().map(|(role, _)| role.as_str())
    }

    /// Weigh one record of `kind`.
    pub fn observe(&mut self, kind: &str, payload: &Value) {
        let mut any = false;
        for need in self.needs.iter_mut().filter(|n| n.kind == kind) {
            any = true;
            for target in need.within.targets(payload) {
                for path in &need.candidates {
                    if let Some(value) = at(target, path) {
                        if need.shape.fits(value) {
                            need.resolved = true;
                        } else if need.wrong.is_none() {
                            need.wrong = Some(dotted(path));
                        }
                    } else if !need.absent_is_none
                        && need.missing.is_none()
                        && names_a_missing_key(target, path)
                    {
                        need.missing = Some(dotted(path));
                    }
                }
            }
        }
        if any {
            self.seen.insert(kind.to_owned());
        }
    }

    /// One verdict per claimed built-in role, in claim order.
    #[must_use]
    pub fn finish(self) -> Vec<RoleVerdict> {
        self.roles
            .iter()
            .enumerate()
            .map(|(i, (role, kinds))| {
                let miss = self
                    .needs
                    .iter()
                    .filter(|n| n.role_at == i && self.seen.contains(&n.kind))
                    .find_map(|n| {
                        let path = n
                            .wrong
                            .clone()
                            .or_else(|| (!n.resolved).then(|| n.missing.clone()).flatten())?;
                        Some(RoleMiss {
                            role: role.clone(),
                            kind: n.kind.clone(),
                            field: n.field.to_owned(),
                            path,
                        })
                    });
                let seen: BTreeSet<String> = kinds.intersection(&self.seen).cloned().collect();
                RoleVerdict {
                    role: role.clone(),
                    complete: seen.len() == kinds.len(),
                    miss,
                    seen,
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::role::{RoleClaim, TICKET_SYSTEM};
    use crate::{KindInfo, ParentPath};
    use knobas_spi_types::payload::ListPath;
    use serde_json::json;

    /// A Jira-shaped ticket system whose priority sits at `priority_at`.
    fn tickets(priority_at: &[&str]) -> SourceDescriptor {
        let at = |segments: &[&str]| vec![PayloadPath::of(segments.iter().copied())];
        SourceDescriptor {
            id: "jira".into(),
            adapter_kind: "jira".into(),
            name: "Jira".into(),
            capabilities: vec![],
            adapter_version: "0.1.0".into(),
            auth_methods: vec![],
            accepts_account: false,
            min_sync_interval_secs: 60,
            write_ops: vec![],
            entity_kinds: vec![KindInfo {
                id: "ticket".into(),
                label: "Ticket".into(),
                plural: "Tickets".into(),
                monogram: "JI".into(),
                full_sync_exhaustive: true,
                refreshes: true,
                title_stays_in_mirror: false,
                searchable: true,
            }],
            config_schema: json!({}),
            payload_paths: vec![KindPaths {
                kind: "ticket".into(),
                status_name: at(&["fields", "status", "name"]),
                priority: at(priority_at),
                assignee: at(&["fields", "assignee", "name"]),
                issue_type: at(&["fields", "issuetype", "name"]),
                project_key: at(&["fields", "project", "key"]),
                labels: vec![ListPath {
                    at: PayloadPath::of(["fields", "labels"]),
                    entry: PayloadPath::default(),
                }],
                parent: vec![ParentPath {
                    kind: "ticket".into(),
                    at: PayloadPath::of(["fields", "parent"]),
                    names: vec![PayloadPath::of(["key"])],
                    key: Vec::new(),
                }],
                ..KindPaths::default()
            }],
            roles: vec![RoleClaim::new(TICKET_SYSTEM, ["reachable_transitions"])],
            source_actions: Vec::new(),
            clone_from: Vec::new(),
            url_forms: Vec::new(),
            mirror_listings: Vec::new(),
            web_sign_in: None,
            web_links: None,
            tree_shape: None,
            tree_sections: None,
            held_shape: None,
            direct_actions: Vec::new(),
            compares_read: Vec::new(),
            credential_spelling: None,
            undeclared_reasons: Default::default(),
            code_pages: None,
            by_hand_by_default: false,
            search_aliases: Vec::new(),
            passwords: None,
        }
    }

    fn ticket(assignee: Value) -> Value {
        json!({ "fields": {
            "status": { "name": "Open" },
            "priority": { "name": "High" },
            "assignee": assignee,
            "issuetype": { "name": "Bug" },
            "project": { "key": "PAY" },
            "labels": [],
            "parent": { "key": "PAY-1" },
        }})
    }

    fn verdicts(d: &SourceDescriptor, records: &[Value]) -> Vec<RoleVerdict> {
        let mut check = DataCheck::new(d);
        for record in records {
            check.observe("ticket", record);
        }
        check.finish()
    }

    #[test]
    fn records_that_resolve_every_required_path_fill_the_role() {
        let d = tickets(&["fields", "priority", "name"]);
        let [v] = verdicts(&d, &[ticket(json!({ "name": "mara" }))])
            .try_into()
            .unwrap();
        assert_eq!(v.role, TICKET_SYSTEM);
        assert_eq!(v.miss, None);
        assert!(v.complete);
        assert_eq!(v.seen, BTreeSet::from(["ticket".to_owned()]));
    }

    #[test]
    fn a_misspelled_key_no_record_resolves_is_a_miss_naming_the_path() {
        let d = tickets(&["fields", "priorityy", "name"]);
        let [v] = verdicts(&d, &[ticket(Value::Null)]).try_into().unwrap();
        assert_eq!(
            v.miss,
            Some(RoleMiss {
                role: TICKET_SYSTEM.into(),
                kind: "ticket".into(),
                field: "priority".into(),
                path: "fields.priorityy.name".into(),
            })
        );
    }

    /// An unassigned ticket's `null` is the source saying nothing: a corpus of
    /// them resolves no assignee and still fills the role.
    #[test]
    fn a_field_every_record_leaves_null_is_not_a_miss() {
        let d = tickets(&["fields", "priority", "name"]);
        let [v] = verdicts(&d, &[ticket(Value::Null), ticket(Value::Null)])
            .try_into()
            .unwrap();
        assert_eq!(v.miss, None);
    }

    #[test]
    fn one_record_that_resolves_settles_the_kind() {
        let d = tickets(&["fields", "priority", "name"]);
        let mut untyped = ticket(Value::Null);
        untyped["fields"]
            .as_object_mut()
            .unwrap()
            .remove("issuetype");
        let [v] = verdicts(&d, &[untyped.clone(), ticket(Value::Null)])
            .try_into()
            .unwrap();
        assert_eq!(v.miss, None);
        let [alone] = verdicts(&d, &[untyped]).try_into().unwrap();
        assert_eq!(
            alone.miss.map(|m| m.path),
            Some("fields.issuetype.name".to_owned())
        );
    }

    /// Jira leaves `fields.parent` out of a ticket with no parent: a project
    /// with no epics or sub-tasks still fills the role. A parent of the wrong
    /// shape is still a miss.
    #[test]
    fn a_parent_no_record_has_is_not_a_miss_but_a_wrong_one_is() {
        let d = tickets(&["fields", "priority", "name"]);
        let mut parentless = ticket(Value::Null);
        parentless["fields"]
            .as_object_mut()
            .unwrap()
            .remove("parent");
        let [v] = verdicts(&d, &[parentless.clone(), parentless])
            .try_into()
            .unwrap();
        assert_eq!(v.miss, None);
        assert!(v.complete);
        let mut wrong = ticket(Value::Null);
        wrong["fields"]["parent"] = json!("PAY-1");
        let [w] = verdicts(&d, &[wrong]).try_into().unwrap();
        assert_eq!(w.miss.map(|m| m.path), Some("fields.parent".to_owned()));
    }

    #[test]
    fn a_path_one_segment_short_is_a_wrong_shape_and_a_miss() {
        let d = tickets(&["fields", "priority"]);
        let [v] = verdicts(&d, &[ticket(Value::Null)]).try_into().unwrap();
        assert_eq!(v.miss.map(|m| m.path), Some("fields.priority".to_owned()));
    }

    /// A monitor's response time is a number (#1224): one written as a
    /// string is a wrong shape, and Kuma's `null` for a check that did not
    /// answer is the source saying nothing.
    #[test]
    fn a_response_time_that_is_no_number_is_a_miss_and_a_null_is_not() {
        let mut d = tickets(&["fields", "priority", "name"]);
        d.roles = vec![RoleClaim::new(crate::role::MONITORING, [])];
        d.entity_kinds[0].id = "monitor".into();
        d.payload_paths = vec![KindPaths {
            kind: "monitor".into(),
            status_name: vec![PayloadPath::of(["state"])],
            response_time: vec![PayloadPath::of(["response_time_ms"])],
            ..KindPaths::default()
        }];
        let judge = |records: &[Value]| {
            let mut check = DataCheck::new(&d);
            for record in records {
                check.observe("monitor", record);
            }
            let [v] = check.finish().try_into().unwrap();
            v.miss.map(|m| m.path)
        };
        let up = json!({ "state": "up", "response_time_ms": 13.0 });
        let silent = json!({ "state": "down", "response_time_ms": null });
        let spelled = json!({ "state": "up", "response_time_ms": "13" });
        assert_eq!(judge(&[up, silent.clone()]), None);
        assert_eq!(judge(&[silent]), None);
        assert_eq!(judge(&[spelled]), Some("response_time_ms".to_owned()));
    }

    #[test]
    fn records_of_no_required_kind_are_no_evidence() {
        let d = tickets(&["fields", "priorityy", "name"]);
        let mut check = DataCheck::new(&d);
        check.observe("board", &json!({}));
        let [v] = check.finish().try_into().unwrap();
        assert_eq!(v.miss, None);
        assert!(!v.complete);
        assert!(v.seen.is_empty());
    }

    #[test]
    fn a_custom_role_and_no_claim_check_nothing() {
        let mut d = tickets(&["fields", "priorityy", "name"]);
        d.roles = vec![RoleClaim::new("jira:dashboard-host", [])];
        assert!(DataCheck::new(&d).is_empty());
        assert!(verdicts(&d, &[ticket(Value::Null)]).is_empty());
    }

    /// The tickets of [`tickets`] declaring a thread and a parent key
    /// (#2682, #2684), the thread's text at `body_at` and the key at `key`.
    fn threaded(body_at: &str, key: &str) -> SourceDescriptor {
        let mut d = tickets(&["fields", "priority", "name"]);
        let paths = &mut d.payload_paths[0];
        paths.parent[0].key = vec![PayloadPath::of([key])];
        paths.comments = vec![crate::CommentPath {
            at: PayloadPath::of(["fields", "comment", "comments"]),
            author: vec![PayloadPath::of(["author", "name"])],
            author_name: Vec::new(),
            created: vec![PayloadPath::of(["created"])],
            body: vec![PayloadPath::of([body_at])],
            mentions: vec![ListPath {
                at: PayloadPath::of(["mentions"]),
                entry: PayloadPath::default(),
            }],
        }];
        d
    }

    fn with_thread(comments: Value) -> Value {
        let mut record = ticket(Value::Null);
        record["fields"]["comment"] = json!({ "comments": comments });
        record
    }

    /// The thread and the parent key are held at first sync as a required
    /// path is (#2682, #2684): where they read, the role is filled.
    #[test]
    fn a_declared_thread_and_parent_key_that_read_fill_the_role() {
        let d = threaded("body", "key");
        let record = with_thread(json!([
            { "author": { "name": "priya" }, "created": "2026-08-12T09:40:00.000+0200",
              "body": "Yes.", "mentions": ["mara"] }
        ]));
        let [v] = verdicts(&d, &[record]).try_into().unwrap();
        assert_eq!(v.miss, None);
        let [quiet] = verdicts(&d, &[with_thread(json!([]))]).try_into().unwrap();
        assert_eq!(
            quiet.miss, None,
            "a ticket nobody commented on says nothing"
        );
    }

    /// A renamed key fails the check rather than switching the conversation
    /// or the epic's children off without a word (spec #2638, story 67).
    #[test]
    fn a_misnamed_thread_entry_or_parent_key_is_a_miss_naming_it() {
        let record = with_thread(json!([{ "author": { "name": "priya" },
                                          "created": "2026-08-12T09:40:00.000+0200",
                                          "body": "Yes.", "mentions": [] }]));
        let [text] = verdicts(&threaded("bodyy", "key"), std::slice::from_ref(&record))
            .try_into()
            .unwrap();
        assert_eq!(
            text.miss,
            Some(RoleMiss {
                role: TICKET_SYSTEM.into(),
                kind: "ticket".into(),
                field: "comments.body".into(),
                path: "bodyy".into(),
            })
        );
        let [key] = verdicts(&threaded("body", "kee"), &[record])
            .try_into()
            .unwrap();
        let key = key.miss.expect("a miss");
        assert_eq!(
            (key.field.as_str(), key.path.as_str()),
            ("parent.key", "kee")
        );

        let mut moved = ticket(Value::Null);
        moved["fields"]["comment"] = json!({ "entries": [] });
        let [list] = verdicts(&threaded("body", "key"), &[moved])
            .try_into()
            .unwrap();
        let list = list.miss.expect("a miss");
        assert_eq!(
            (list.field.as_str(), list.path.as_str()),
            ("comments", "fields.comment.comments")
        );
    }

    /// The accounts a record mentions outside its thread (#2683) are held
    /// as the thread is: a list where declared fills the role, and a
    /// misnamed one is a miss naming it rather than mentions that stop.
    #[test]
    fn a_declared_record_mentions_list_is_held_at_first_sync() {
        let declaring = |at: &str| {
            let mut d = threaded("body", "key");
            d.payload_paths[0].mentions = vec![ListPath {
                at: PayloadPath::of([at]),
                entry: PayloadPath::default(),
            }];
            d
        };
        let mut record = with_thread(json!([]));
        record["mentions"] = json!(["mara"]);
        let [v] = verdicts(&declaring("mentions"), std::slice::from_ref(&record))
            .try_into()
            .unwrap();
        assert_eq!(v.miss, None);
        let [miss] = verdicts(&declaring("mentionz"), &[record])
            .try_into()
            .unwrap();
        let miss = miss.miss.expect("a miss");
        assert_eq!(
            (miss.field.as_str(), miss.path.as_str()),
            ("mentions", "mentionz")
        );
    }

    /// The tickets of [`tickets`] declaring recorded links (#2685), the other
    /// end at `target` inside an outward entry.
    fn linked(target: &str) -> SourceDescriptor {
        let mut d = tickets(&["fields", "priority", "name"]);
        d.payload_paths[0].links = vec![crate::LinkPath {
            at: PayloadPath::of(["fields", "issuelinks"]),
            outward: vec![PayloadPath::of(["outwardIssue", target])],
            inward: vec![PayloadPath::of(["inwardIssue", "key"])],
            relation: vec![PayloadPath::of(["type", "outward"])],
            label: vec![PayloadPath::of(["type", "name"])],
        }];
        d
    }

    fn with_links(links: Value) -> Value {
        let mut record = ticket(Value::Null);
        record["fields"]["issuelinks"] = links;
        record
    }

    /// The recorded links are held at first sync (#2685): a corpus whose
    /// links all point one way fills the role, and a renamed key inside the
    /// entries is a miss naming it.
    #[test]
    fn declared_links_that_read_fill_the_role_and_a_misnamed_end_is_a_miss() {
        let inward_only = with_links(json!([
            { "type": { "name": "Blocks", "outward": "blocks" },
              "inwardIssue": { "key": "PAY-2" } }
        ]));
        let [v] = verdicts(&linked("key"), std::slice::from_ref(&inward_only))
            .try_into()
            .unwrap();
        assert_eq!(v.miss, None, "an inward link resolves the other end");

        let outward = with_links(json!([
            { "type": { "name": "Blocks", "outward": "blocks" },
              "outwardIssue": { "key": "PAY-2" } }
        ]));
        let [miss] = verdicts(&linked("kee"), &[outward]).try_into().unwrap();
        let miss = miss.miss.expect("a miss");
        assert_eq!(
            (miss.field.as_str(), miss.path.as_str()),
            ("links.target", "outwardIssue.kee")
        );

        let mut moved = ticket(Value::Null);
        moved["fields"]["links"] = json!([]);
        let [list] = verdicts(&linked("key"), &[moved]).try_into().unwrap();
        let list = list.miss.expect("a miss");
        assert_eq!(
            (list.field.as_str(), list.path.as_str()),
            ("links", "fields.issuelinks")
        );
    }

    /// A status text (#2686) a record does not carry is the record saying
    /// nothing, as a queued build does; one that is not a text is a miss.
    #[test]
    fn an_absent_status_text_is_no_miss_but_a_wrong_one_is() {
        let mut d = tickets(&["fields", "priority", "name"]);
        d.payload_paths[0].status_text = vec![PayloadPath::of(["statusText"])];
        let [quiet] = verdicts(&d, &[ticket(Value::Null)]).try_into().unwrap();
        assert_eq!(quiet.miss, None);
        let mut wrong = ticket(Value::Null);
        wrong["statusText"] = json!({ "text": "Tests failed" });
        let [v] = verdicts(&d, &[wrong]).try_into().unwrap();
        let miss = v.miss.expect("a miss");
        assert_eq!(
            (miss.field.as_str(), miss.path.as_str()),
            ("status_text", "statusText")
        );
    }

    /// A saved-view kind's declared paths (#2709) are held for their shape on
    /// observed views: `view_id` accepts a number or a string, an omitted
    /// field is no miss, and a wrong shape fails the role. Nothing else the
    /// optional kind declares is held: its thread, at a key no view has, is
    /// no miss.
    #[test]
    fn saved_view_paths_accept_string_or_number_id_and_catch_a_wrong_shape() {
        let mut d = tickets(&["fields", "priority", "name"]);
        d.entity_kinds.push(crate::KindInfo {
            id: "board".into(),
            label: "Board".into(),
            plural: "Boards".into(),
            monogram: "BD".into(),
            full_sync_exhaustive: true,
            refreshes: true,
            title_stays_in_mirror: false,
            searchable: true,
        });
        d.payload_paths.push(KindPaths {
            kind: "board".into(),
            frame: Some(knobas_spi_types::payload::Frame::SavedView),
            source_query: vec![PayloadPath::of(["jql"])],
            view_kind: vec![PayloadPath::of(["shape"])],
            view_id: vec![PayloadPath::of(["code"])],
            view_query: vec![PayloadPath::of(["effective"])],
            view_columns: vec![PayloadPath::of(["lanes"])],
            view_keys: vec![knobas_spi_types::payload::ListPath {
                at: PayloadPath::of(["items"]),
                entry: PayloadPath::default(),
            }],
            comments: vec![knobas_spi_types::payload::CommentPath {
                at: PayloadPath::of(["thread"]),
                ..Default::default()
            }],
            ..KindPaths::default()
        });
        let mut ok = DataCheck::new(&d);
        ok.observe("ticket", &ticket(Value::Null));
        ok.observe(
            "board",
            &json!({ "shape": "board", "code": 42, "effective": "p = 1", "lanes": [], "items": ["A-1"] }),
        );
        ok.observe("board", &json!({ "shape": "filter", "code": "f-9" }));
        let [v] = ok.finish().try_into().unwrap();
        assert_eq!(v.miss, None);

        let mut bad = DataCheck::new(&d);
        bad.observe("ticket", &ticket(Value::Null));
        bad.observe("board", &json!({ "lanes": "not-an-array" }));
        let [v] = bad.finish().try_into().unwrap();
        let miss = v.miss.expect("wrong shape on view_columns");
        assert_eq!(
            (miss.kind.as_str(), miss.field.as_str(), miss.path.as_str()),
            ("board", "view_columns", "lanes")
        );
    }
}
