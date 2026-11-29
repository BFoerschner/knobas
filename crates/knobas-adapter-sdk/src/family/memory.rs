//! Memory, a family of `knobas:adapter@1.8.0` (spec #2638): the store of named values kept per built source between calls.
//!
//! The SDK's glue for `wit/memory.wit`, compiled only against the current
//! world. A function of this family puts here: the generated `Guest` impl
//! of its export, which calls the [`Adapter`](crate::Adapter) method, as
//! `glue.rs` does for `tickets`; and the safe wrapper of an import, as
//! [`Sink`](crate::Sink) wraps `sink`. The `Adapter` method itself goes
//! under this family's line in the trait, with a default.

use crate::bindings::knobas::adapter::memory;

/// The value kept under `name` for this source, or `None` when nothing is.
#[must_use]
pub fn get(name: &str) -> Option<Vec<u8>> {
    memory::get(name)
}

/// The value kept under `name`, read as UTF-8 text; `None` when nothing is
/// kept there, or what is kept is not text.
#[must_use]
pub fn get_text(name: &str) -> Option<String> {
    get(name).and_then(|bytes| String::from_utf8(bytes).ok())
}

/// Keep `value` under `name` for this source's later calls, in place of
/// what was kept there. `Err`, naming why, when the source's kept memory
/// would pass the bound its manifest declares (`limits.kept_kib`), when the
/// source was built again since the call began, or when the call runs for
/// no source; nothing is kept then.
pub fn set(name: &str, value: &[u8]) -> Result<(), String> {
    memory::set(name, value)
}

/// [`set`] with text.
pub fn set_text(name: &str, value: &str) -> Result<(), String> {
    set(name, value.as_bytes())
}

/// Forget what is kept under `name`, if anything is.
pub fn remove(name: &str) {
    memory::remove(name);
}
