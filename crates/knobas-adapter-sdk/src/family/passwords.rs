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
/// encoded as `SecretAnswer`'s JSON; `passwords.passwords-write` (#2669):
/// the write decoded, the answer encoded as `Written`'s JSON.
impl<A: Adapter> Guest for A {
    fn read_secret(instance: wit::Instance, ask: String) -> Result<String, wit::SourceError> {
        let ask: knobas_source::passwords::SecretAsk =
            from_json(&ask, "secret ask").map_err(error_to_wit)?;
        Adapter::read_secret(&A::new(convert::instance(instance)), &ask)
            .map(|answer| to_json(&answer))
            .map_err(error_to_wit)
    }

    fn passwords_write(instance: wit::Instance, write: String) -> Result<String, wit::SourceError> {
        let write: knobas_source::passwords::Write =
            from_json(&write, "password write").map_err(error_to_wit)?;
        Adapter::passwords_write(&A::new(convert::instance(instance)), write)
            .map(|written| to_json(&written))
            .map_err(error_to_wit)
    }
}

/// `sink.otp-key` (#2669, ADR-0056).
impl crate::Sink {
    /// Hand the host the one-time-code key of the entry `entity`, beside its
    /// item and never in its payload: the one way a code key leaves an
    /// adapter. The host keeps it in the OS keychain once the run commits.
    /// It cannot fail the sync; a key the host may not keep is dropped.
    pub fn otp_key(
        &mut self,
        entity: &knobas_source::EntityRef,
        key: &knobas_source::passwords::OtpKey,
    ) {
        crate::bindings::knobas::adapter::sink::otp_key(&entity.to_string(), &to_json(key));
    }
}
