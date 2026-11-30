//! The fixture's tickets (ADR-0054): three berth tickets of a ticket system,
//! synced when the config says `"tickets": true`, so every other test's
//! corpus stays as it was.
//!
//! * **Built against 1.5.0** (`--features v1_5`) it is an adapter from before
//!   ticket fields: its tickets move (it declares `transition`, which every
//!   1.x world carries in `write`), and it exports no `tickets`, so knobas
//!   reads their other fields as text.
//! * **Built against 1.6.0** it also declares `edit_ticket` and answers
//!   `tickets.ticket-fields` and `tickets.field-options`: a summary, an
//!   assignee searched among the harbour's people, a priority, labels from
//!   a list, and one field of its own, a due date.
//! * **A move** is `PATCH <base_url>/tickets/<key>` with `{"status": …}`,
//!   and **an edit** the same with the op's fields, so a stand-in server
//!   sees what reached it. A status the workflow does not offer from where
//!   the ticket stands is refused by name before anything is sent, as an
//!   edit with nothing in it and a field the answer does not list are.

use chrono::{TimeZone, Utc};
use knobas_adapter_sdk::spi::role::RoleClaim;
use knobas_adapter_sdk::spi::{
    AttachmentPath, EntityRef, KindInfo, KindPaths, ListPath, ParentPath, PayloadPath,
};
use knobas_adapter_sdk::{SourceError, SyncItem, WriteReceipt};

use crate::fetch;

/// The ticket kind, the ticket-system role's.
pub const KIND: &str = "ticket";

/// One ticket: `(key, summary, status, priority, assignee, labels)`.
pub type Ticket = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    Option<&'static str>,
    &'static [&'static str],
);

/// The fixture's tickets.
pub const TICKETS: [Ticket; 3] = [
    (
        "BERTH-1",
        "Fender panels cracked at berth 7",
        "To Do",
        "High",
        Some("harbourmaster"),
        &["fenders"],
    ),
    (
        "BERTH-2",
        "Reefer plug 12 trips under load",
        "In Progress",
        "Medium",
        None,
        &[],
    ),
    (
        "BERTH-3",
        "Quay 4 fender programme",
        "In Progress",
        "Medium",
        None,
        &[],
    ),
];

/// Whether this build declares where a ticket names its parent's key and
/// keeps its thread (#2682, #2684): the 1.8.0 build. Its tickets then say
/// both in the fixture's own words, on paths that share no key name with
/// Jira's record (its summary and status keep the names they had), so only the declaration can explain a read of either: the ticket's own
/// key at `ref`, its parent at `moored_under.ref`, its thread at `remarks`
/// (`by.handle`, `by.shown`, `stamped`, `says`), and whom an entry mentions
/// at `pinged[].handle`. It also records links between tickets at `ties`
/// (#2685: the other end at `to.ref` or `from.ref`, the type at
/// `sort.says` and `sort.named`), keeps BERTH-1's description as the HTML its
/// source stores, converted to Markdown by the SDK and declared so (#2687),
/// and lists the tickets on a board (#2686). An older build keeps the record
/// it always had.
const DECLARED: bool = cfg!(not(any(
    feature = "v1_0",
    feature = "v1_3",
    feature = "v1_5",
    feature = "v1_6",
    feature = "v1_7"
)));

/// The ticket's type: BERTH-3 is the epic BERTH-1 sits under.
fn sort(key: &str) -> &'static str {
    if key == "BERTH-3" { "Epic" } else { "Task" }
}

/// The ticket a ticket sits under, by key.
fn moored_under(key: &str) -> Option<&'static str> {
    (key == "BERTH-1").then_some("BERTH-3")
}

/// A ticket's thread, in the fixture's words. Ana's remark on BERTH-1 hands
/// the order to the harbourmaster in a spelling that is neither `@name` nor
/// `[~name]`; who it mentions is the list beside it, not its text.
fn remarks(key: &str) -> serde_json::Value {
    if key != "BERTH-1" {
        return serde_json::json!([]);
    }
    serde_json::json!([
        {
            "by": { "handle": "pilot-ana", "shown": "Ana Pilot" },
            "stamped": "2026-11-20T08:00:00Z",
            "says": "Panels 3 and 4 are split. Over to the harbourmaster for the order.",
            "pinged": [{ "handle": "harbourmaster" }]
        },
        {
            "by": { "handle": "harbourmaster", "shown": "Ines Harbourmaster" },
            "stamped": "2026-11-20T09:30:00Z",
            "says": "Ordered.",
            "pinged": []
        }
    ])
}

/// The links a ticket's source records, in the fixture's words (#2685):
/// BERTH-2 waits on BERTH-1, recorded on both, outward on BERTH-1 and
/// inward on BERTH-2, as Jira records one link on both its issues.
fn ties(key: &str) -> serde_json::Value {
    let sort = serde_json::json!({ "says": "Waits on", "named": "Dependency" });
    match key {
        "BERTH-2" => serde_json::json!([{ "sort": sort, "to": { "ref": "BERTH-1" } }]),
        "BERTH-1" => serde_json::json!([{ "sort": sort, "from": { "ref": "BERTH-2" } }]),
        _ => serde_json::json!([]),
    }
}

/// BERTH-1's description as its source stores it, HTML (#2687): a heading,
/// a paragraph with emphasis and a link, a list with code, a quote, a table
/// and a code block. The sync writes it as Markdown.
pub const NOTES_HTML: &str = "<h2>Damage</h2><p>Panels <strong>3</strong> and <em>4</em> \
are split; see the <a href=\"https://quay.example/survey/7\">survey</a>.</p>\
<ul><li>Order panels</li><li>Fit them at <code>low tide</code></li></ul>\
<blockquote><p>Do not moor at berth 7.</p></blockquote>\
<table><tr><th>Panel</th><th>State</th></tr><tr><td>3</td><td>split</td></tr></table>\
<pre><code>torque 120 Nm</code></pre>";

/// A ticket's description, as Markdown (#2687): BERTH-1's stored HTML
/// converted by the SDK, inside the component; none for the others.
fn notes(key: &str) -> Option<String> {
    (key == "BERTH-1").then(|| knobas_adapter_sdk::markdown::from_html(NOTES_HTML))
}

/// The board kind (#2686): a saved view of the ticket system, whose board
/// lists tickets of two harbours, `BERTH` and `DOCK`. The source syncs the
/// harbours its config lists at `harbours`, which the kind declares as the
/// key naming its projects: the board's DOCK tickets are its *not synced*
/// warning.
pub const BOARD_KIND: &str = "berth_board";

pub fn board_kind() -> KindInfo {
    KindInfo {
        id: BOARD_KIND.into(),
        label: "Board".into(),
        plural: "Boards".into(),
        monogram: "BB".into(),
        full_sync_exhaustive: true,
        refreshes: true,
        title_stays_in_mirror: false,
    }
}

/// Where the board keeps its values, and the config key naming the harbours
/// the source syncs (#2686, #2709): no key name of Jira's.
pub fn board_paths() -> KindPaths {
    KindPaths {
        kind: BOARD_KIND.into(),
        frame: Some(knobas_adapter_sdk::spi::Frame::SavedView),
        system_name: Some("Quaywright".into()),
        source_query: vec![PayloadPath::of(["says"])],
        config_projects: Some("harbours".into()),
        view_kind: vec![PayloadPath::of(["shape"])],
        view_id: vec![PayloadPath::of(["code"])],
        view_query: vec![PayloadPath::of(["effective"])],
        view_columns: vec![PayloadPath::of(["lanes"])],
        view_keys: vec![ListPath {
            at: PayloadPath::of(["berths"]),
            entry: PayloadPath::of(["ref"]),
        }],
        ..KindPaths::default()
    }
}

/// The berth board: BERTH-1 and BERTH-2, which the source has, BERTH-9 of
/// the harbour it syncs but has not got yet, and DOCK-4 and DOCK-5 of a
/// harbour it does not sync.
pub fn board(source: &str) -> SyncItem {
    SyncItem {
        entity: EntityRef::new(source, "board-7"),
        kind: BOARD_KIND.into(),
        title: "Quay 4 works".into(),
        body_text: String::new(),
        author: None,
        updated_at: Utc.with_ymd_and_hms(2026, 11, 21, 9, 0, 0).single(),
        payload: serde_json::json!({
            "shape": "board",
            "code": "7",
            "says": "harbour in (BERTH, DOCK)",
            "effective": "harbour in (BERTH, DOCK)",
            "lanes": [
                { "name": "To Do", "statuses": ["To Do"], "limit": null },
                { "name": "Doing", "statuses": ["In Progress"], "limit": null },
            ],
            "berths": [
                { "ref": "BERTH-1" },
                { "ref": "DOCK-4" },
                { "ref": "BERTH-2" },
                { "ref": "BERTH-9" },
                { "ref": "DOCK-5" },
            ],
        }),
        web_url: None,
        deleted: false,
    }
}

/// The workflow: from each status, where a ticket can go.
pub fn reach(status: &str) -> &'static [&'static str] {
    match status {
        "To Do" => &["In Progress"],
        "In Progress" => &["Done", "To Do"],
        "Done" => &["In Progress"],
        _ => &[],
    }
}

/// The harbour's people, `(account, name)`: who a ticket can be assigned to.
#[cfg(not(feature = "v1_5"))]
pub const PEOPLE: [(&str, &str); 3] = [
    ("harbourmaster", "Ines Harbourmaster"),
    ("pilot-ana", "Ana Pilot"),
    ("rigger-tom", "Tom Rigger"),
];

/// The labels a ticket may carry.
#[cfg(not(feature = "v1_5"))]
pub const LABELS: [&str; 3] = ["fenders", "reefers", "cranes"];

/// The priorities, in the source's order.
#[cfg(not(feature = "v1_5"))]
pub const PRIORITIES: [&str; 3] = ["High", "Medium", "Low"];

/// Whether this build reads attachments' bytes (1.8.0, #2673): only then
/// does a ticket list its attachments.
const ATTACHES: bool = cfg!(not(any(
    feature = "v1_5",
    feature = "v1_6",
    feature = "v1_7"
)));

/// The berth ticket's attachments, `(name, mime, bytes)`: the crane's photo
/// and the berth manual, the code host's own files (#2673).
const ATTACHMENTS: [(&str, &str, &[u8]); 2] = [
    (
        "crane-4.png",
        "image/png",
        include_bytes!("../assets/crane-4.png"),
    ),
    (
        "berth-manual.pdf",
        "application/pdf",
        include_bytes!("../assets/berth-manual.pdf"),
    ),
];

/// The ticket that has [`ATTACHMENTS`].
const ATTACHED_TO: &str = "BERTH-1";

/// The attachment of ticket `key` at `url`, its name and bytes: the
/// address its `content` names, `attachments/<key>/<name>` after the base
/// URL or alone. `None` for an address it does not list.
#[cfg_attr(
    any(feature = "v1_5", feature = "v1_6", feature = "v1_7"),
    allow(dead_code)
)]
pub fn attachment(key: &str, url: &str) -> Option<(&'static str, &'static [u8])> {
    let (at, name) = url.rsplit_once("attachments/")?.1.split_once('/')?;
    if !ATTACHES || at != key || key != ATTACHED_TO {
        return None;
    }
    ATTACHMENTS
        .iter()
        .find(|(file, ..)| *file == name)
        .map(|(file, _, bytes)| (*file, *bytes))
}

/// The attachments `key` lists, each with its `content` address: under
/// `base_url` where there is one, else an id the fixture resolves itself.
fn attachments_of(key: &str, base_url: &str) -> serde_json::Value {
    if key != ATTACHED_TO {
        return serde_json::json!([]);
    }
    let list: Vec<serde_json::Value> = ATTACHMENTS
        .iter()
        .map(|(name, mime, bytes)| {
            let path = format!("attachments/{key}/{name}");
            serde_json::json!({
                "id": format!("{key}-{name}"),
                "name": name,
                "mime": mime,
                "size": bytes.len(),
                "content": if base_url.is_empty() { path } else { format!("{base_url}/{path}") },
            })
        })
        .collect();
    serde_json::Value::Array(list)
}

/// The fixture's own field: a due date.
#[cfg(not(feature = "v1_5"))]
pub const DUE: &str = "due";

pub fn kind() -> KindInfo {
    KindInfo {
        id: KIND.into(),
        label: "Ticket".into(),
        plural: "Tickets".into(),
        monogram: "BT".into(),
        full_sync_exhaustive: true,
        refreshes: true,
        title_stays_in_mirror: false,
    }
}

/// Every path the ticket-system role needs, each landing on [`item`]'s
/// payload.
pub fn payload_paths() -> KindPaths {
    let at = |key: &str| vec![PayloadPath::of([key])];
    KindPaths {
        kind: KIND.into(),
        status_name: at("status"),
        priority: at("priority"),
        assignee: at("assignee"),
        issue_type: at("type"),
        labels: vec![ListPath {
            at: PayloadPath::of(["labels"]),
            entry: PayloadPath::default(),
        }],
        parent: vec![if DECLARED {
            ParentPath {
                kind: KIND.into(),
                at: PayloadPath::of(["moored_under"]),
                names: vec![PayloadPath::of(["ref"])],
                key: vec![PayloadPath::of(["ref"])],
            }
        } else {
            ParentPath {
                kind: KIND.into(),
                at: PayloadPath::of(["parent"]),
                names: vec![PayloadPath::of(["key"])],
                key: Vec::new(),
            }
        }],
        comments: if DECLARED {
            vec![knobas_adapter_sdk::spi::CommentPath {
                at: PayloadPath::of(["remarks"]),
                author: vec![PayloadPath::of(["by", "handle"])],
                author_name: vec![PayloadPath::of(["by", "shown"])],
                created: vec![PayloadPath::of(["stamped"])],
                body: vec![PayloadPath::of(["says"])],
                mentions: vec![ListPath {
                    at: PayloadPath::of(["pinged"]),
                    entry: PayloadPath::of(["handle"]),
                }],
            }]
        } else {
            Vec::new()
        },
        project_key: at("project"),
        links: if DECLARED {
            vec![knobas_adapter_sdk::spi::LinkPath {
                at: PayloadPath::of(["ties"]),
                outward: vec![PayloadPath::of(["to", "ref"])],
                inward: vec![PayloadPath::of(["from", "ref"])],
                relation: vec![PayloadPath::of(["sort", "says"])],
                label: vec![PayloadPath::of(["sort", "named"])],
            }]
        } else {
            Vec::new()
        },
        description: if DECLARED { at("notes") } else { Vec::new() },
        markup: if DECLARED {
            knobas_adapter_sdk::spi::Markup::Markdown
        } else {
            knobas_adapter_sdk::spi::Markup::Text
        },
        attachments: if ATTACHES {
            vec![AttachmentPath {
                at: PayloadPath::of(["attachments"]),
                id: at("id"),
                name: at("name"),
                mime: at("mime"),
                size: at("size"),
                content: at("content"),
                ..AttachmentPath::default()
            }]
        } else {
            Vec::new()
        },
        ..KindPaths::default()
    }
}

/// The ticket-system claim: the workflow read, and in the 1.6.0 build the
/// fields read that goes with `edit_ticket`.
pub fn role() -> RoleClaim {
    let mut reads = vec!["reachable_transitions".to_owned()];
    if cfg!(not(feature = "v1_5")) {
        reads.push(knobas_adapter_sdk::spi::role::TICKET_FIELDS.to_owned());
    }
    RoleClaim {
        role: knobas_adapter_sdk::spi::role::TICKET_SYSTEM.into(),
        reads,
        page: None,
    }
}

/// The writes the tickets add.
pub fn write_ops() -> Vec<String> {
    let mut ops = vec!["transition".to_owned()];
    if cfg!(not(feature = "v1_5")) {
        ops.push("edit_ticket".to_owned());
    }
    ops
}

pub fn item(source: &str, base_url: &str, ticket: &Ticket) -> SyncItem {
    let (key, summary, status, priority, assignee, labels) = *ticket;
    let mut item = SyncItem {
        entity: EntityRef::new(source, key),
        kind: KIND.into(),
        title: summary.into(),
        body_text: format!("quaywright ticket: {summary}"),
        author: Some("harbourmaster".into()),
        updated_at: Utc.with_ymd_and_hms(2026, 11, 21, 9, 0, 0).single(),
        payload: if DECLARED {
            serde_json::json!({
                "ref": key,
                "summary": summary,
                "status": status,
                "priority": priority,
                "assignee": assignee,
                "labels": labels,
                "type": sort(key),
                "project": "BERTH",
                "moored_under": moored_under(key).map(|up| serde_json::json!({ "ref": up })),
                "remarks": remarks(key),
                "ties": ties(key),
                "notes": notes(key),
            })
        } else {
            serde_json::json!({
                "key": key,
                "summary": summary,
                "status": status,
                "priority": priority,
                "assignee": assignee,
                "labels": labels,
                "type": sort(key),
                "project": "BERTH",
                "parent": null,
            })
        },
        web_url: None,
        deleted: false,
    };
    if ATTACHES {
        item.payload["attachments"] = attachments_of(key, base_url);
    }
    item
}

/// The ticket whose key `key` is.
pub fn find(key: &str) -> Option<&'static Ticket> {
    TICKETS.iter().find(|t| t.0 == key)
}

/// A move or an edit sent to the stand-in: `PATCH <base>/tickets/<key>`.
pub fn send(
    base_url: &str,
    key: &str,
    body: &serde_json::Value,
) -> Result<WriteReceipt, SourceError> {
    let url = format!("{base_url}/tickets/{key}");
    let hop = fetch::send(
        knobas_adapter_sdk::http::Method::Patch,
        &url,
        body.to_string().as_bytes(),
    )?;
    if !(200..300).contains(&hop.status) {
        return Err(SourceError::protocol(format!(
            "{url} answered {}: {}",
            hop.status, hop.body
        )));
    }
    Ok(WriteReceipt { remote_id: None })
}

/// A move of `key` to `status`, refused by name where the workflow does not
/// offer it from where the ticket stands.
pub fn transition(base_url: &str, key: &str, status: &str) -> Result<WriteReceipt, SourceError> {
    let ticket = find(key).ok_or_else(|| SourceError::protocol(format!("no ticket {key}")))?;
    let offered = reach(ticket.2);
    if !offered
        .iter()
        .any(|s| s.eq_ignore_ascii_case(status.trim()))
    {
        return Err(SourceError::protocol(format!(
            "{key} cannot move to {status:?} from {:?}: this workflow offers {offered:?}",
            ticket.2
        )));
    }
    send(base_url, key, &serde_json::json!({ "status": status }))
}

/// An edit of `key`, its `EditTicket` fields as JSON: refused before
/// anything is sent when it carries nothing, or a field of its own other
/// than [`DUE`]; otherwise sent whole.
#[cfg(not(feature = "v1_5"))]
pub fn edit(
    base_url: &str,
    key: &str,
    op: &serde_json::Value,
) -> Result<WriteReceipt, SourceError> {
    if find(key).is_none() {
        return Err(SourceError::protocol(format!("no ticket {key}")));
    }
    let set = |name: &str| !op[name].is_null();
    let labels = &op["labels"];
    let labelled = labels.is_object()
        && (labels["add"].as_array().is_some_and(|a| !a.is_empty())
            || labels["remove"].as_array().is_some_and(|a| !a.is_empty()));
    let own = op["fields"].as_object().cloned().unwrap_or_default();
    if !set("title") && !set("assignee") && !set("priority") && !labelled && own.is_empty() {
        return Err(SourceError::protocol(format!(
            "an edit of {key} with nothing to change"
        )));
    }
    if let Some(id) = own.keys().find(|id| id.as_str() != DUE) {
        return Err(SourceError::protocol(format!(
            "{id:?} is not a field of a berth ticket"
        )));
    }
    send(base_url, key, op)
}

/// What a person may change on `key`.
#[cfg(not(feature = "v1_5"))]
pub fn fields(key: &str) -> Option<serde_json::Value> {
    let (_, summary, _, priority, assignee, labels) = *find(key)?;
    let shown = assignee
        .and_then(|a| PEOPLE.iter().find(|p| p.0 == a))
        .map(|p| p.1);
    Some(serde_json::json!({ "fields": [
        { "id": "title", "label": "Summary", "kind": { "type": "text" }, "value": summary, "required": true },
        { "id": "assignee", "label": "Assignee", "kind": { "type": "search", "scope": "BERTH", "person": true },
          "value": assignee, "shown": shown },
        { "id": "priority", "label": "Priority",
          "kind": { "type": "choice", "options": PRIORITIES.iter().map(|p| serde_json::json!({ "value": p, "label": p })).collect::<Vec<_>>() },
          "value": priority },
        { "id": "labels", "label": "Labels", "kind": { "type": "labels", "scope": "BERTH", "create": false }, "value": labels },
        { "id": DUE, "label": "Due date", "kind": { "type": "date" }, "value": null },
    ] }))
}

/// The choices of `field` matching `typed`: the harbour's people, or its
/// labels. Each list is whole.
#[cfg(not(feature = "v1_5"))]
pub fn options(key: &str, field: &str, typed: &str) -> Option<serde_json::Value> {
    find(key)?;
    let typed = typed.trim().to_lowercase();
    let keep = |text: &str| typed.is_empty() || text.to_lowercase().contains(&typed);
    let options: Vec<serde_json::Value> = match field {
        "assignee" => PEOPLE
            .iter()
            .filter(|(account, name)| keep(account) || keep(name))
            .map(|(account, name)| serde_json::json!({ "value": account, "label": name, "hint": account }))
            .collect(),
        "labels" => LABELS
            .iter()
            .filter(|l| keep(l))
            .map(|l| serde_json::json!({ "value": l, "label": l }))
            .collect(),
        _ => return None,
    };
    Some(serde_json::json!({ "options": options, "complete": true }))
}
