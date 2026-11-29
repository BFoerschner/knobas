//! Follow-up calls, a family of `knobas:adapter@1.8.0` (spec #2638): work that outlives a call: the follow-up export, called with each note the component left during a call.
//!
//! The SDK's glue for `wit/follow-up.wit`, compiled only against the current
//! world. A function of this family puts here: the generated `Guest` impl
//! of its export, which calls the [`Adapter`](crate::Adapter) method, as
//! `glue.rs` does for `tickets`; and the safe wrapper of an import, as
//! [`Sink`](crate::Sink) wraps `sink`. The `Adapter` method itself goes
//! under this family's line in the trait, with a default.

use crate::bindings::knobas::adapter::types as wit;
use crate::{Adapter, convert};

/// Leave `note` for a follow-up call once this call returns: the host then
/// calls [`Adapter::follow_up`] with it in a fresh instance, and nobody waits
/// on it. `false` when the host dropped the note (see the WIT's
/// `follow-up-notes.leave`); the source's log says why.
pub fn leave(note: &str) -> bool {
    crate::bindings::knobas::adapter::follow_up_notes::leave(note)
}

/// `follow-up`: a fresh instance of the adapter, handed the note.
impl<A: Adapter> crate::bindings::exports::knobas::adapter::follow_up::Guest for A {
    fn follow_up(instance: wit::Instance, note: String) -> Result<(), wit::SourceError> {
        Adapter::follow_up(&A::new(convert::instance(instance)), &note)
            .map_err(convert::error_to_wit)
    }
}
