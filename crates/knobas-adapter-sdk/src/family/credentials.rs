//! Credentials, a family of `knobas:adapter@1.8.0` (spec #2638): what the component may learn of the source's credential and the permissions it holds.
//!
//! The SDK's glue for `wit/credentials.wit`, compiled only against the current
//! world. A function of this family puts here: the generated `Guest` impl
//! of its export, which calls the [`Adapter`](crate::Adapter) method, as
//! `glue.rs` does for `tickets`; and the safe wrapper of an import, as
//! [`Sink`](crate::Sink) wraps `sink`. The `Adapter` method itself goes
//! under this family's line in the trait, with a default.
