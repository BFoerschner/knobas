//! One monitor, as the mirror holds it.
//!
//! The payload is the record a later reader resolves declared paths against
//! (#277, ADR-0007), so it carries the facts spec #427 names -- id, name, type,
//! URL, state, response time, uptime ratios, certificate days remaining -- and
//! carries them under keys of this adapter's own choosing, because `/metrics`
//! has no record shape to keep verbatim. It is a fold of four gauge families,
//! not a document Kuma would recognise, so there is nothing here to be faithful
//! *to* beyond the values themselves.
//!
//! # Every key is always present
//!
//! A field a monitor has nothing for is `null`, never absent. That is what
//! makes `payload_paths`' `state` declaration true of every item this adapter
//! emits (contract battery clause 3 reads an absent key as an adapter naming a
//! key its own records do not have), and it is what lets a reader tell "Kuma
//! said nothing" from "this payload predates the field".

use knobas_source::SyncItem;

use crate::model::{Monitor, state_word};

/// The path a monitor's own page sits at in Uptime Kuma's UI.
///
/// Read off the pinned image's own router (`path:"/dashboard/:id"` in the
/// served bundle, 2.5.3), not guessed: *Open in browser* renders from
/// `SyncItem::web_url` and nothing else (interfaces §8 P5), so a wrong path
/// here is a dead link with no second opinion anywhere downstream.
const MONITOR_PATH: &str = "dashboard";

/// The item the mirror stores for one live monitor.
///
/// `updated_at` is `None`, and deliberately: `/metrics` carries no timestamp of
/// any kind -- not the last check, not the last change -- so there is no
/// instant to report. Stamping the poll's own clock would make every monitor
/// look freshly modified on every run, which is a fact knobas would have made
/// up. The row's provenance is `synced_at`, which the engine writes.
pub(crate) fn to_sync_item(source_id: &str, base_url: &str, monitor: &Monitor) -> SyncItem {
    let name = monitor.name.clone().unwrap_or_else(|| monitor.id.clone());
    let state = monitor.state_code.and_then(state_word);
    SyncItem {
        entity: knobas_core::entity::EntityRef::new(source_id, &monitor.id),
        kind: crate::KIND_MONITOR.to_owned(),
        title: name.clone(),
        body_text: body_text(&name, state, monitor),
        // A monitor has no author: nobody wrote it, a machine reports it.
        author: None,
        updated_at: None,
        payload: payload(monitor, state),
        web_url: Some(format!("{base_url}/{MONITOR_PATH}/{}", monitor.id)),
        deleted: false,
    }
}

/// The item that says a monitor knobas held is no longer in `/metrics`.
///
/// `name` is what the last run recorded, because the monitor itself is gone and
/// there is nothing left to read a title off. No `web_url`: a monitor Kuma no
/// longer publishes has no page left to open.
pub(crate) fn tombstone(source_id: &str, id: &str, name: &str) -> SyncItem {
    SyncItem {
        entity: knobas_core::entity::EntityRef::new(source_id, id),
        kind: crate::KIND_MONITOR.to_owned(),
        title: name.to_owned(),
        body_text: String::new(),
        author: None,
        updated_at: None,
        payload: serde_json::json!({
            "id": id,
            "name": name,
            // Present and null, like every other key here: the declaration
            // says a monitor's state lives at `state`, and a tombstone is
            // still a monitor.
            "state": serde_json::Value::Null,
        }),
        web_url: None,
        deleted: true,
    }
}

/// What the full-text index holds, and therefore what the launcher searches
/// and shows under the title.
///
/// The name and the **state** first, because *the launcher finds a monitor and
/// its state* is what spec #427's story 52 asks for and a launcher row shows a
/// title and an excerpt of this. Then the type and the address, so that
/// searching for a host or a port finds the check watching it -- which is also
/// what makes `to_tsvector`'s lexing of a URL into host and path useful here.
///
/// **The state is here to be *shown*, not to be searched for**, and the
/// difference is worth knowing before somebody types `kuma down` and files a
/// bug. `websearch_to_tsquery('english', …)` drops `up` and `down` as
/// stopwords, so a query that is only a state lexes to the empty tsquery and
/// matches nothing. Measured, and pinned by
/// `crates/knobas-app/tests/it/adapter_to_mirror.rs`'s
/// `a_kuma_monitor_reaches_the_mirror_and_the_launcher_finds_it_by_name`. The
/// state still belongs in this string: it is the excerpt the launcher draws
/// under the title, which is the half of story 52 that is deliverable.
fn body_text(name: &str, state: Option<&str>, monitor: &Monitor) -> String {
    [
        Some(name),
        state,
        monitor.monitor_type.as_deref(),
        monitor.url.as_deref(),
        monitor.hostname.as_deref(),
        monitor.port.as_deref(),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" ")
}

fn payload(monitor: &Monitor, state: Option<&str>) -> serde_json::Value {
    serde_json::json!({
        "id": monitor.id,
        "name": monitor.name,
        "type": monitor.monitor_type,
        "url": monitor.url,
        "hostname": monitor.hostname,
        "port": monitor.port,
        // What it watches, as one string (#2686): what the asset proposals
        // and the Monitors roster read, at the descriptor's `address`.
        "address": address(monitor),
        // The word for the reader and the declaration, the code for the record.
        // A code this adapter has no word for leaves `state` null rather than
        // inventing one, and `state_code` is then the only thing that can say
        // what Kuma actually answered.
        "state": state,
        "state_code": monitor.state_code,
        "response_time_ms": monitor.response_time_ms,
        "uptime": monitor.uptime,
        "cert_days_remaining": monitor.cert_days_remaining,
    })
}

/// What a monitor watches, as one string (#2686): its URL where it has one,
/// else its hostname, with `:port` after it where it has a port. Kuma gives
/// an HTTP check a URL and no hostname, and a ping a hostname and no URL, so
/// the three keys are one fact. A blank value is none; `None` where all are.
fn address(monitor: &Monitor) -> Option<String> {
    let text = |value: &Option<String>| {
        value
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_owned)
    };
    text(&monitor.url).or_else(|| {
        let host = text(&monitor.hostname)?;
        Some(match text(&monitor.port) {
            Some(port) => format!("{host}:{port}"),
            None => host,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tombstone still has to render: the name comes from what the last run
    /// recorded, and there is no page left to open.
    #[test]
    fn a_tombstone_keeps_the_name_and_drops_the_link() {
        let gone = tombstone("kuma", "9", "knobas-live-scratch");
        assert!(gone.deleted);
        assert_eq!(gone.entity.to_string(), "kuma:9");
        assert_eq!(gone.title, "knobas-live-scratch");
        assert_eq!(gone.web_url, None);
        assert!(gone.payload.as_object().unwrap().contains_key("state"));
    }
}
