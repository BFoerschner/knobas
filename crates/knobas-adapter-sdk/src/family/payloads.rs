//! Payloads, a family of `knobas:adapter@1.10.0` (#2778): the reads handed
//! the payload the mirror holds for an item.
//!
//! The SDK's glue for `wit/payloads.wit`, compiled only against the current
//! world (not 1.9.0 or earlier).

use crate::Adapter;
use crate::bindings::exports::knobas::adapter::payload_refresh::{Guest, RefreshAnswer};
use crate::bindings::knobas::adapter::types as wit;
use crate::convert::{self, error_to_wit, from_json};

/// `payload-refresh.refresh-with-payload`: the payload decoded, the
/// adapter's answer crossed as `refresh.refresh`'s is.
impl<A: Adapter> Guest for A {
    fn refresh_with_payload(
        instance: wit::Instance,
        entity: String,
        payload: String,
    ) -> Result<RefreshAnswer, wit::SourceError> {
        let payload: serde_json::Value =
            from_json(&payload, "mirror payload").map_err(error_to_wit)?;
        Adapter::refresh_with_payload(&A::new(convert::instance(instance)), &entity, &payload)
            .map(crate::glue::refresh_answer)
            .map_err(error_to_wit)
    }
}
