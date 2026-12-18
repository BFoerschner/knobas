//! A transfer's **kept trace** (#2937, interface 1.16.0): an item of its
//! own under the transfer, as Orchestra keeps a process's trace, so the
//! transfer's address is drawn from the mirror once it has ended.
//!
//! * Synced with `"traces": true` beside `"lanes": true`: each transfer a
//!   run hands that has ended (`done`, `failed`, aborted or let go) is
//!   followed by the item `trace:<transfer key>` of the kind [`TRACE`],
//!   whose payload holds the transfer's trace as the yard's clock walked it
//!   at that run: `{"transfer": {"key"}, "entries": [...]}`.
//! * Its parent is the transfer, named and keyed by the transfer's key, and
//!   the transfer's `opens_at` names [`TRACE`] in `with`, so knobas hands
//!   the kept trace to a read and a draw of the transfer's address.
//! * An ended transfer handed its kept trace is drawn from the mirror alone:
//!   its head from the transfer's record, its trace, steps and variables
//!   from the kept entries, and the yard's health is never asked
//!   (`family::pages::page_view_with_items`).

use knobas_adapter_sdk::SyncItem;
use knobas_adapter_sdk::spi::{EntityRef, KindInfo, KindPaths, ParentPath, PayloadPath};
use serde_json::{Value, json};

use crate::lanes::{self, Entry, Told};

/// The kind.
pub const TRACE: &str = "trace";

/// The kind, for the descriptor.
pub fn kind() -> KindInfo {
    KindInfo {
        id: TRACE.into(),
        label: "Trace".into(),
        plural: "Traces".into(),
        monogram: "TR".into(),
        // Only the ended transfers a run hands have one.
        full_sync_exhaustive: false,
        refreshes: false,
        title_stays_in_mirror: false,
        // Opened and drawn under its transfer, never looked for (#3050), as
        // Orchestra's kept traces: the fixture's kind that is not searchable.
        searchable: false,
    }
}

/// Its parent: the transfer, named and keyed by its key at `transfer`.
pub fn payload_paths() -> KindPaths {
    KindPaths {
        kind: TRACE.into(),
        parent: vec![ParentPath {
            kind: lanes::TRANSFER.into(),
            at: PayloadPath::of(["transfer"]),
            names: vec![PayloadPath::of(["key"])],
            key: vec![PayloadPath::of(["key"])],
        }],
        ..KindPaths::default()
    }
}

/// The key of the kept trace of transfer `transfer`.
pub fn key_of(transfer: &str) -> String {
    format!("{TRACE}:{transfer}")
}

/// The kept trace of each transfer of `walk` that has ended, at `now`.
pub fn kept_items(source: &str, walk: &[SyncItem], now: i64) -> Vec<SyncItem> {
    walk.iter()
        .filter(|item| item.kind == lanes::TRANSFER && !item.deleted)
        .filter(|item| !item.payload["finished"].is_null())
        .filter_map(|item| {
            let transfer = item.entity.key.as_str();
            let entries = lanes::trace(transfer, now)?;
            Some(SyncItem {
                entity: EntityRef::new(source, &key_of(transfer)),
                kind: TRACE.into(),
                title: format!("Trace of {transfer}"),
                body_text: format!("The trace transfer {transfer} kept"),
                author: None,
                updated_at: item.updated_at,
                payload: payload(transfer, &entries),
                web_url: None,
                deleted: false,
            })
        })
        .collect()
}

/// The payload of `transfer`'s kept trace of `entries`.
pub fn payload(transfer: &str, entries: &[Entry]) -> Value {
    json!({
        "transfer": { "key": transfer },
        "entries": entries.iter().map(entry_json).collect::<Vec<_>>(),
    })
}

/// The kept trace in `children` of transfer `transfer`: the first child of
/// [`TRACE`] whose payload names it and decodes. `None` for none.
pub fn of(
    children: &[knobas_adapter_sdk::spi::page::PageRecord],
    transfer: &str,
) -> Option<Vec<Entry>> {
    children
        .iter()
        .filter(|child| child.kind == TRACE && child.payload["transfer"]["key"] == transfer)
        .find_map(|child| entries(transfer, &child.payload))
}

/// The entries a kept trace's `payload` holds, with what each changed
/// derived again from the transfer (#2859). `None` where one does not
/// decode.
fn entries(transfer: &str, payload: &Value) -> Option<Vec<Entry>> {
    let mut entries = payload["entries"]
        .as_array()?
        .iter()
        .map(entry_of)
        .collect::<Option<Vec<_>>>()?;
    crate::variables::fill(&lanes::about(transfer)?, &mut entries);
    Some(entries)
}

fn entry_json(entry: &Entry) -> Value {
    let told = match entry.told {
        Told::Began => "began".to_owned(),
        Told::Worked => "worked".to_owned(),
        Told::Tried(n) => format!("tried:{n}"),
        Told::Wrote => "wrote".to_owned(),
        Told::Rested => "rested".to_owned(),
    };
    json!({
        "at_ms": entry.at_ms, "tone": entry.tone, "heading": entry.heading,
        "step": entry.step, "pass": entry.pass, "step_name": entry.step_name,
        "text": entry.text, "told": told,
    })
}

fn entry_of(value: &Value) -> Option<Entry> {
    let tone = ["info", "ok", "warn", "err", "muted"]
        .into_iter()
        .find(|tone| value["tone"] == *tone)?;
    let step_name = lanes::FLOWS
        .iter()
        .flat_map(|(_, steps)| steps.iter().copied())
        .find(|name| value["step_name"] == *name)?;
    let told = match value["told"].as_str()? {
        "began" => Told::Began,
        "worked" => Told::Worked,
        "wrote" => Told::Wrote,
        "rested" => Told::Rested,
        tried => Told::Tried(tried.strip_prefix("tried:")?.parse().ok()?),
    };
    Some(Entry {
        at_ms: value["at_ms"].as_i64()?,
        tone,
        heading: value["heading"].as_bool()?,
        step: usize::try_from(value["step"].as_u64()?).ok()?,
        pass: match &value["pass"] {
            Value::Null => None,
            pass => Some(usize::try_from(pass.as_u64()?).ok()?),
        },
        step_name,
        text: value["text"].as_str()?.to_owned(),
        told,
        changes: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A kept trace's payload reads back as the trace it was made of.
    #[test]
    fn a_kept_trace_reads_back_as_the_trace_it_kept() {
        lanes::with_landed(&[], || {
            let now = 1_800_000_000;
            kept_trace_reads_back(now);
        });
    }

    fn kept_trace_reads_back(now: i64) {
        let key = lanes::held(now)
            .into_iter()
            .find(|t| t.finished.is_some())
            .expect("an ended transfer")
            .key;
        let trace = lanes::trace(&key, now).expect("its trace");
        let record = knobas_adapter_sdk::spi::page::PageRecord {
            id: format!("yard:{}", key_of(&key)),
            kind: TRACE.into(),
            payload: payload(&key, &trace),
        };
        assert_eq!(of(std::slice::from_ref(&record), &key), Some(trace));
        assert_eq!(of(&[record], "reefer-0"), None, "another transfer's");
    }
}
