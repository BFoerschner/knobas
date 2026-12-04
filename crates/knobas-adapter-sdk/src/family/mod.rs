//! The families of `knobas:adapter@1.8.0` (spec #2638), 1.9.0 (spec
//! #2719) and 1.10.0 (#2778), one module each,
//! as `wit/` has one file each. Compiled only against the current world:
//! a component built against 1.7.0 or earlier has none of them.

pub(crate) mod byte_reads;
pub(crate) mod code_reads;
pub(crate) mod credentials;
pub(crate) mod follow_up;
pub(crate) mod memory;
// 1.9.0 (spec #2719): not in the frozen 1.8.0 world.
#[cfg(not(feature = "v1_8"))]
mod pages;
mod passwords;
// 1.10.0 (#2778): not in the frozen 1.8.0 and 1.9.0 worlds.
#[cfg(not(any(feature = "v1_8", feature = "v1_9")))]
mod payloads;
mod refusals;
mod sink_notes;
