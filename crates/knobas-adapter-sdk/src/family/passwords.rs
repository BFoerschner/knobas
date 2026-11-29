//! Passwords, a family of `knobas:adapter@1.8.0` (spec #2638): the passwords role: the secret read and the passwords write.
//!
//! The SDK's glue for `wit/passwords.wit`, compiled only against the current
//! world. A function of this family puts here: the generated `Guest` impl
//! of its export, which calls the [`Adapter`](crate::Adapter) method, as
//! `glue.rs` does for `tickets`; and the safe wrapper of an import, as
//! [`Sink`](crate::Sink) wraps `sink`. The `Adapter` method itself goes
//! under this family's line in the trait, with a default.

use crate::Adapter;
use crate::bindings::exports::knobas::adapter::passwords::Guest;
use crate::bindings::knobas::adapter::types as wit;
use crate::convert::{self, error_to_wit, from_json, to_json};

/// `passwords.read-secret` (#2668): the ask decoded, the adapter's answer
/// encoded as `SecretAnswer`'s JSON.
impl<A: Adapter> Guest for A {
    fn read_secret(instance: wit::Instance, ask: String) -> Result<String, wit::SourceError> {
        let ask: knobas_source::passwords::SecretAsk =
            from_json(&ask, "secret ask").map_err(error_to_wit)?;
        Adapter::read_secret(&A::new(convert::instance(instance)), &ask)
            .map(|answer| to_json(&answer))
            .map_err(error_to_wit)
    }
}
