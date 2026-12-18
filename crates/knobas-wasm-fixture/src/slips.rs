//! A transfer's **slip** (#2855, interface 1.21.0): the paper the yard writes
//! for a transfer that has ended, an item with no life of its own, as a
//! message Orchestra keeps of a process is.
//!
//! * Synced with `"slips": true` beside `"lanes": true`: each transfer a run
//!   hands that has ended is followed by the item `slip:<transfer key>` of
//!   the kind [`SLIP`]. A run hands it once, when it hands the transfer, so
//!   one that left the mirror is not handed again by a later run.
//! * Its parent is the transfer, and it declares `leaves_with_parent` and no
//!   keep time: it leaves the mirror when its transfer does. The kept trace
//!   ([`crate::traces`]) stands under the same transfer, declares nothing,
//!   and stays.
//! * It waits to be signed (`unsigned`, `warn`), which counts on the page's
//!   nav entry, the launcher finds it, and the page is drawn from it: the
//!   three places an item is gone from once it left.

use knobas_adapter_sdk::SyncItem;
use knobas_adapter_sdk::spi::{
    EntityRef, KindInfo, KindPaths, ParentPath, PayloadPath, StatePath, StateValue, Tone,
};
use serde_json::json;

use crate::lanes;

/// The kind.
pub const SLIP: &str = "slip";

/// The kind, for the descriptor.
pub fn kind() -> KindInfo {
    KindInfo {
        id: SLIP.into(),
        label: "Slip".into(),
        plural: "Slips".into(),
        monogram: "SL".into(),
        // Only the ended transfers a run hands have one.
        full_sync_exhaustive: false,
        refreshes: false,
        title_stays_in_mirror: false,
        searchable: true,
    }
}

/// Its parent, the transfer keyed at `transfer`, which it leaves with, and
/// its state, which counts on the nav.
pub fn payload_paths() -> KindPaths {
    KindPaths {
        kind: SLIP.into(),
        parent: vec![ParentPath {
            kind: lanes::TRANSFER.into(),
            at: PayloadPath::of(["transfer"]),
            names: vec![PayloadPath::of(["key"])],
            key: vec![PayloadPath::of(["key"])],
        }],
        leaves_with_parent: true,
        state: vec![StatePath {
            at: PayloadPath::of(["state"]),
            open: false,
            text_at: None,
            values: vec![StateValue::of("unsigned", Tone::Warn)],
        }],
        nav_counts: vec![Tone::Warn],
        ..KindPaths::default()
    }
}

/// The slip of each transfer of `walk` that has ended.
pub fn items(source: &str, walk: &[SyncItem]) -> Vec<SyncItem> {
    walk.iter()
        .filter(|item| item.kind == lanes::TRANSFER && !item.deleted)
        .filter(|item| !item.payload["finished"].is_null())
        .map(|item| {
            let transfer = item.entity.key.as_str();
            SyncItem {
                entity: EntityRef::new(source, &format!("{SLIP}:{transfer}")),
                kind: SLIP.into(),
                title: format!("Slip of {transfer}"),
                body_text: format!("The unsigned slip of transfer {transfer}"),
                author: None,
                updated_at: item.updated_at,
                payload: json!({ "transfer": { "key": transfer }, "state": "unsigned" }),
                web_url: None,
                deleted: false,
            }
        })
        .collect()
}
