//! Byte reads, a family of `knobas:adapter@1.8.0` (spec #2638): file, artifact and attachment bytes, an attachment download and the archive read, each written into a host-owned sink.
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
