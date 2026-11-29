//! Credentials, a family of `knobas:adapter@1.8.0` (spec #2638): what the component may learn of the source's credential and the permissions it holds.
//!
//! The SDK's glue for `wit/credentials.wit`, compiled only against the current
//! world. A function of this family puts here: the generated `Guest` impl
//! of its export, which calls the [`Adapter`](crate::Adapter) method, as
//! `glue.rs` does for `tickets`; and the safe wrapper of an import, as
//! [`Sink`](crate::Sink) wraps `sink`. The `Adapter` method itself goes
//! under this family's line in the trait, with a default.

/// The id of the permission to see the source's credential (ADR-0065).
pub const CREDENTIAL: &str = "credential";

/// The id of the permission to fill the passwords role (ADR-0065).
pub const PASSWORDS: &str = "passwords";

/// The ids of the permissions the reader granted this adapter: of those its
/// manifest's `permissions` asks for, the ones it holds. Ask before offering
/// what a permission gates, so a denied one offers less; the host enforces a
/// denial either way.
#[must_use]
pub fn held() -> Vec<String> {
    crate::bindings::knobas::adapter::permissions::held()
}

/// Whether this adapter holds the permission of id `id` ([`CREDENTIAL`],
/// [`PASSWORDS`]).
#[must_use]
pub fn holds(id: &str) -> bool {
    held().iter().any(|held| held == id)
}
