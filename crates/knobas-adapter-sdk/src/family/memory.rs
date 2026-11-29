//! Memory, a family of `knobas:adapter@1.8.0` (spec #2638): the store of named values kept per built source between calls.
//!
//! The SDK's glue for `wit/memory.wit`, compiled only against the current
//! world. A function of this family puts here: the generated `Guest` impl
//! of its export, which calls the [`Adapter`](crate::Adapter) method, as
//! `glue.rs` does for `tickets`; and the safe wrapper of an import, as
//! [`Sink`](crate::Sink) wraps `sink`. The `Adapter` method itself goes
//! under this family's line in the trait, with a default.
