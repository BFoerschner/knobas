//! The families of `knobas:adapter@1.8.0` (spec #2638), 1.9.0 (spec
//! #2719) and 1.10.0 (#2778), one module each,
//! as `wit/` has one file each: a later function touches its family's
//! module, and this one only lists them.

use knobas_source::SourceDescriptor;
use wasmtime::component::Component;

use crate::{LoadError, Version};

pub(crate) mod byte_reads;
pub(crate) mod code_reads;
pub(crate) mod credentials;
pub(crate) mod follow_up;
pub(crate) mod memory;
pub(crate) mod pages;
pub(crate) mod passwords;
pub(crate) mod payloads;
pub(crate) mod refusals;
pub(crate) mod sink_notes;

/// Every family's optional exports, looked up once at load.
#[derive(Debug, Default)]
#[expect(
    dead_code,
    reason = "sink notes, credentials and memory export nothing yet: their fields \
              stay empty until a family's first export crosses (spec #2638)"
)]
pub(crate) struct Families {
    pub(crate) refusals: refusals::Exports,
    pub(crate) sink_notes: sink_notes::Exports,
    pub(crate) byte_reads: byte_reads::Exports,
    pub(crate) code_reads: code_reads::Exports,
    pub(crate) passwords: passwords::Exports,
    pub(crate) credentials: credentials::Exports,
    pub(crate) memory: memory::Exports,
    pub(crate) follow_up: follow_up::Exports,
    pub(crate) pages: pages::Exports,
    pub(crate) payloads: payloads::Exports,
}

impl Families {
    /// Each family's exports in `component`.
    pub(crate) fn lookup(component: &Component) -> Result<Self, LoadError> {
        Ok(Self {
            refusals: refusals::Exports::lookup(component)?,
            sink_notes: sink_notes::Exports::lookup(component)?,
            byte_reads: byte_reads::Exports::lookup(component)?,
            code_reads: code_reads::Exports::lookup(component)?,
            passwords: passwords::Exports::lookup(component)?,
            credentials: credentials::Exports::lookup(component)?,
            memory: memory::Exports::lookup(component)?,
            follow_up: follow_up::Exports::lookup(component)?,
            pages: pages::Exports::lookup(component)?,
            payloads: payloads::Exports::lookup(component)?,
        })
    }
}

/// Drop from `descriptor` each family's keys that a component built against
/// `version` could not have declared.
pub(crate) fn trim(version: Version, descriptor: &mut SourceDescriptor) {
    refusals::trim(version, descriptor);
    sink_notes::trim(version, descriptor);
    byte_reads::trim(version, descriptor);
    code_reads::trim(version, descriptor);
    passwords::trim(version, descriptor);
    credentials::trim(version, descriptor);
    memory::trim(version, descriptor);
    follow_up::trim(version, descriptor);
    pages::trim(version, descriptor);
    crate::declared_paths::trim(version, descriptor);
}
