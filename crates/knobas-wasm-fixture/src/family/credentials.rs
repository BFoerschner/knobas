//! Credentials, a family of `knobas:adapter@1.8.0` (spec #2638): what the component may learn of the source's credential and the permissions it holds.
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

/// What `test_connection` answers in `detail` when it fetches nothing
/// (#2659): `{"permissions": [<id>, ...]}`, what the host's `permissions`
/// import says this adapter holds, so a test reads it back. `None` from a
/// build against 1.7.0 or earlier, which has no such import.
pub(crate) fn detail() -> Option<String> {
    #[cfg(not(any(
        feature = "v1_0",
        feature = "v1_3",
        feature = "v1_5",
        feature = "v1_6",
        feature = "v1_7"
    )))]
    {
        let held = knobas_adapter_sdk::permissions::held();
        Some(serde_json::json!({ "permissions": held }).to_string())
    }
    #[cfg(any(
        feature = "v1_0",
        feature = "v1_3",
        feature = "v1_5",
        feature = "v1_6",
        feature = "v1_7"
    ))]
    None
}
