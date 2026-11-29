//! The families of `knobas:adapter@1.8.0` (spec #2638), one module each,
//! as `wit/` has one file each. Compiled only against the current world:
//! a component built against 1.7.0 or earlier has none of them.

pub(crate) mod byte_reads;
pub(crate) mod code_reads;
pub(crate) mod credentials;
pub(crate) mod follow_up;
pub(crate) mod memory;
mod passwords;
mod refusals;
mod sink_notes;
