//! Refusals, a family of `knobas:adapter@1.8.0` (spec #2638): why a write op is refused: the refused-writes read and its standing, and the reason for an undeclared write.
//!
//! The SDK's glue for `wit/refusals.wit`, compiled only against the current
//! world. A function of this family puts here: the generated `Guest` impl
//! of its export, which calls the [`Adapter`](crate::Adapter) method, as
//! `glue.rs` does for `tickets`; and the safe wrapper of an import, as
//! [`Sink`](crate::Sink) wraps `sink`. The `Adapter` method itself goes
//! under this family's line in the trait, with a default.
