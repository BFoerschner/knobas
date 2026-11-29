//! Refusals, a family of `knobas:adapter@1.8.0` (spec #2638): why a write op is refused: the refused-writes read and its standing, and the reason for an undeclared write.
//!
//! The SDK's glue for `wit/refusals.wit`, compiled only against the current
//! world. A function of this family puts here: the generated `Guest` impl
//! of its export, which calls the [`Adapter`](crate::Adapter) method, as
//! `glue.rs` does for `tickets`; and the safe wrapper of an import, as
//! [`Sink`](crate::Sink) wraps `sink`. The `Adapter` method itself goes
//! under this family's line in the trait, with a default.

use crate::Adapter;
use crate::bindings::exports::knobas::adapter::refusals::Guest;
use crate::bindings::knobas::adapter::types as wit;
use crate::convert::{self, error_to_wit, from_json, to_json};

/// `refusals.refused-writes` (#2652): the asks decoded, the adapter's
/// answer and its standing encoded as `WithStanding`'s JSON.
impl<A: Adapter> Guest for A {
    fn refused_writes(instance: wit::Instance, asks: String) -> Result<String, wit::SourceError> {
        let asks: Vec<knobas_source::grants::WriteAsk> =
            from_json(&asks, "write asks").map_err(error_to_wit)?;
        Adapter::refused_writes(&A::new(convert::instance(instance)), &asks)
            .map(|answer| to_json(&answer))
            .map_err(error_to_wit)
    }

    /// `refusals.undeclared-reason` (#2663): the op decoded, the adapter's
    /// answer. An op that does not decode has no reason.
    fn undeclared_reason(instance: wit::Instance, op: String) -> Option<String> {
        // Typed by the trait's parameter: the op is only read, never sent.
        let op = from_json(&op, "write op").ok()?;
        Adapter::undeclared_reason(&A::new(convert::instance(instance)), &op)
    }
}
