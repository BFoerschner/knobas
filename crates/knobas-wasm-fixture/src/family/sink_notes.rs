//! Sink notes, a family of `knobas:adapter@1.8.0` (spec #2638): what a sync tells the host beside its items: a kind walked whole, what the source left out, a one-time-code key.
//!
//! What the fixture does for this family. Its `Adapter` methods in
//! `lib.rs` call into here in one line, under a `cfg` for the current
//! world. The descriptor keys it declares go in [`describe`], in every
//! build, so the host's tests see an older build's dropped.

use knobas_adapter_sdk::SourceDescriptor;

/// This family's keys in the fixture's descriptor.
pub(crate) fn describe(descriptor: &mut SourceDescriptor) {
    let _ = descriptor;
}
