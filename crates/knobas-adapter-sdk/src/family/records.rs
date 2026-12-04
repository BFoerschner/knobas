//! Records, a family of `knobas:adapter@1.10.0` (#2778): the reads handed
//! the record the mirror holds for an item.
//!
//! The SDK's glue for `wit/records.wit`, compiled only against the current
//! world (not 1.9.0 or earlier).

use crate::Adapter;
use crate::bindings::exports::knobas::adapter::record_refresh::{Guest, RefreshAnswer as Wit};
use crate::bindings::knobas::adapter::types as wit;
use crate::convert::{self, error_to_wit, from_json};

/// `record-refresh.refresh-with-record`: the record decoded, the adapter's
/// answer crossed as `refresh.refresh`'s is.
impl<A: Adapter> Guest for A {
    fn refresh_with_record(
        instance: wit::Instance,
        entity: String,
        payload: String,
    ) -> Result<Wit, wit::SourceError> {
        use knobas_source::RefreshAnswer;
        let record: serde_json::Value =
            from_json(&payload, "mirror record").map_err(error_to_wit)?;
        match Adapter::refresh_with_record(&A::new(convert::instance(instance)), &entity, &record)
            .map_err(error_to_wit)?
        {
            RefreshAnswer::Item(item) => Ok(Wit::Item(convert::item(item))),
            RefreshAnswer::Gone => Ok(Wit::Gone),
            RefreshAnswer::NotOffered => Ok(Wit::NotOffered),
        }
    }
}
