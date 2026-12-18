//! The fixture's monitor (#2686): one lamp on the quay, synced when the
//! config says `"monitor": true`, in the 1.8.0 build only. What it watches is
//! at `beam.on`, which its kind declares as its `address`: no key name of
//! Uptime Kuma's (`url`, `hostname`, `address`), so only the declaration can
//! explain an asset proposal or a roster target read off it.

use chrono::{TimeZone, Utc};
use knobas_adapter_sdk::SyncItem;
use knobas_adapter_sdk::spi::{EntityRef, KindInfo, KindPaths, PayloadPath};

/// The monitor kind, the name the asset proposals read.
pub const KIND: &str = "monitor";

/// What the lamp watches.
pub const WATCHES: &str = "https://quay.example:8443/health";

pub fn kind() -> KindInfo {
    KindInfo {
        id: KIND.into(),
        label: "Lamp".into(),
        plural: "Lamps".into(),
        monogram: "LP".into(),
        full_sync_exhaustive: true,
        refreshes: true,
        title_stays_in_mirror: false,
        searchable: true,
    }
}

/// Where a lamp keeps what it watches.
pub fn payload_paths() -> KindPaths {
    KindPaths {
        kind: KIND.into(),
        address: vec![PayloadPath::of(["beam", "on"])],
        ..KindPaths::default()
    }
}

/// The quay lamp.
pub fn item(source: &str) -> SyncItem {
    SyncItem {
        entity: EntityRef::new(source, "lamp-1"),
        kind: KIND.into(),
        title: "Quay lamp".into(),
        body_text: "quaywright lamp".into(),
        author: None,
        updated_at: Utc.with_ymd_and_hms(2026, 11, 21, 9, 0, 0).single(),
        payload: serde_json::json!({ "lamp": "lamp-1", "beam": { "on": WATCHES } }),
        web_url: None,
        deleted: false,
    }
}
