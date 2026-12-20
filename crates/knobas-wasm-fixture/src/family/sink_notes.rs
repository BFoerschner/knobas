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
/// from the 1.8.0 build on: an older build has no such import, so it
/// reads neither key and syncs as it always did.
#[derive(Debug, Default)]
pub(crate) struct Asks {
    /// `"walk_whole": "<kind>"`: a run handed a cursor walks that kind
    /// whole again, from its first item, before what lies past the cursor,
    /// and says so once its walk has ended (`sink.walked-whole`).
    walk_whole: Option<String>,
    /// `"left_out": ["<why>", ...]`: each line said after the walk, in
    /// order (`sink.left-out`), so the last is the run's.
    #[cfg_attr(not(since_1_8), allow(dead_code))]
    left_out: Vec<String>,
    /// `"refuses_position": "<why>"`: a sync handed a cursor can't go on
    /// from it (#3145).
    refuses_position: Option<String>,
}

impl Asks {
    pub(crate) fn read(config: &serde_json::Value) -> Self {
        if cfg!(not(since_1_8)) {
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
            refuses_position: config
                .get("refuses_position")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned),
        }
    }

    /// Fail a sync handed a cursor, where the config asks for it.
    pub(crate) fn refuse(
        &self,
        sink: &mut knobas_adapter_sdk::Sink,
    ) -> Result<(), knobas_adapter_sdk::SourceError> {
        match &self.refuses_position {
            Some(why) => Err(refused(sink, why)),
            None => Ok(()),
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
    #[cfg(since_1_8)]
    pub(crate) fn tell(&self, sink: &mut knobas_adapter_sdk::Sink) {
        if let Some(kind) = &self.walk_whole {
            sink.walked_whole(kind);
        }
        for why in &self.left_out {
            sink.left_out(why);
        }
    }
}

/// The failure of a sync that cannot go on from its cursor, as an adapter's
/// whose server no longer has it: said first where the build can
/// (`sink.position-refused`, 1.22.0, #3145).
#[cfg_attr(not(since_1_22), allow(unused_variables))]
pub(crate) fn refused(
    sink: &mut knobas_adapter_sdk::Sink,
    why: &str,
) -> knobas_adapter_sdk::SourceError {
    #[cfg(since_1_22)]
    sink.position_refused(why);
    knobas_adapter_sdk::SourceError::protocol(why)
}
