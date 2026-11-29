//! Code reads, a family of `knobas:adapter@1.8.0` (spec #2638): a code host's and a CI server's reads and drawing calls: the stored tree, the blob, the view at a tip, the refresh under a parent, the mirror views, the tree ask and the tip branch.
//!
//! The SDK's glue for `wit/code-reads.wit`, compiled only against the current
//! world. A function of this family puts here: the generated `Guest` impl
//! of its export, which calls the [`Adapter`](crate::Adapter) method, as
//! `glue.rs` does for `tickets`; and the safe wrapper of an import, as
//! [`Sink`](crate::Sink) wraps `sink`. The `Adapter` method itself goes
//! under this family's line in the trait, with a default.

use crate::Adapter;
use crate::bindings::exports::knobas::adapter::views::Guest;
use crate::bindings::knobas::adapter::types as wit;
use crate::convert::{self, error_to_wit, to_json};

/// `views.view-with-standing` (#2674): the adapter's view and its standing,
/// encoded as `WithStanding`'s JSON.
impl<A: Adapter> Guest for A {
    fn view_with_standing(
        instance: wit::Instance,
        entity: String,
        section: Option<String>,
    ) -> Result<String, wit::SourceError> {
        Adapter::view_with_standing(
            &A::new(convert::instance(instance)),
            &entity,
            section.as_deref(),
        )
        .map(|answer| to_json(&answer))
        .map_err(error_to_wit)
    }
}

mod mirror;
