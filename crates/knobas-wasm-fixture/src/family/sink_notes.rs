//! Sink notes, a family of `knobas:adapter@1.8.0` (spec #2638): what a sync tells the host beside its items: a kind walked whole, what the source left out, a one-time-code key.
//!
//! What the fixture does for this family. Its `Adapter` methods in
//! `lib.rs` call into here in one line, under a `cfg` for the current
//! world. The descriptor keys it declares go in [`describe`], in every
//! build, so the host's tests see an older build's dropped.

use knobas_adapter_sdk::{SourceDescriptor, SyncItem};

/// This family's keys in the fixture's descriptor.
pub(crate) fn describe(descriptor: &mut SourceDescriptor) {
    let _ = descriptor;
}

/// What the config asks a sync to tell the sink beside its items (#2653),
/// in the current build only: an older build has no such import, so it
/// reads neither key and syncs as it always did.
#[derive(Debug, Default)]
pub(crate) struct Asks {
    /// `"walk_whole": "<kind>"`: a run handed a cursor walks that kind
    /// whole again, from its first item, before what lies past the cursor,
    /// and says so once its walk has ended (`sink.walked-whole`).
    walk_whole: Option<String>,
    /// `"left_out": ["<why>", ...]`: each line said after the walk, in
    /// order (`sink.left-out`), so the last is the run's.
    #[cfg_attr(
        any(
            feature = "v1_0",
            feature = "v1_3",
            feature = "v1_5",
            feature = "v1_6",
            feature = "v1_7"
        ),
        allow(dead_code)
    )]
    left_out: Vec<String>,
}

impl Asks {
    pub(crate) fn read(config: &serde_json::Value) -> Self {
        if cfg!(any(
            feature = "v1_0",
            feature = "v1_3",
            feature = "v1_5",
            feature = "v1_6",
            feature = "v1_7"
        )) {
            return Self::default();
        }
        Self {
            walk_whole: config
                .get("walk_whole")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned),
            left_out: config
                .get("left_out")
                .and_then(serde_json::Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|why| why.as_str().map(str::to_owned))
                .collect(),
        }
    }

    /// The items a run from `from` hands, in order: every item of the kind
    /// to walk whole that lies before the cursor, then all past it.
    pub(crate) fn walk(&self, corpus: Vec<SyncItem>, from: usize) -> Vec<SyncItem> {
        corpus
            .into_iter()
            .enumerate()
            .filter(|(at, item)| *at >= from || self.walk_whole.as_deref() == Some(&*item.kind))
            .map(|(_, item)| item)
            .collect()
    }

    /// Tell the sink what the run was asked to, once its walk has ended.
    #[cfg(not(any(
        feature = "v1_0",
        feature = "v1_3",
        feature = "v1_5",
        feature = "v1_6",
        feature = "v1_7"
    )))]
    pub(crate) fn tell(&self, sink: &mut knobas_adapter_sdk::Sink) {
        if let Some(kind) = &self.walk_whole {
            sink.walked_whole(kind);
        }
        for why in &self.left_out {
            sink.left_out(why);
        }
    }
}
