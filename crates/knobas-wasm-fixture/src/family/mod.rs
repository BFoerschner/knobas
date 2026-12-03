//! The families of `knobas:adapter@1.8.0` (spec #2638) and 1.9.0 (spec
//! #2719), one module each,
//! as the host's `wit/` has one file each.

use knobas_adapter_sdk::SourceDescriptor;

pub(crate) mod byte_reads;
pub(crate) mod code_reads;
pub(crate) mod credentials;
pub(crate) mod follow_up;
pub(crate) mod memory;
#[cfg(not(any(
    feature = "v1_0",
    feature = "v1_3",
    feature = "v1_5",
    feature = "v1_6",
    feature = "v1_7",
    feature = "v1_8"
)))]
pub(crate) mod pages;
pub(crate) mod passwords;
pub(crate) mod refusals;
pub(crate) mod sink_notes;

/// Every family's keys in the fixture's descriptor, in every build.
pub(crate) fn describe(descriptor: &mut SourceDescriptor) {
    refusals::describe(descriptor);
    sink_notes::describe(descriptor);
    byte_reads::describe(descriptor);
    code_reads::describe(descriptor);
    #[cfg(not(any(
        feature = "v1_0",
        feature = "v1_3",
        feature = "v1_5",
        feature = "v1_6",
        feature = "v1_7",
        feature = "v1_8"
    )))]
    pages::describe(descriptor);
    code_reads::mirror::describe(descriptor);
    passwords::describe(descriptor);
    credentials::describe(descriptor);
    memory::describe(descriptor);
    follow_up::describe(descriptor);
}
