//! `mirrors` (#2677): a page drawn from the mirror before the source
//! answers, the adapter's [`mirror_view`](crate::Adapter::mirror_view) and
//! [`mirror_listing`](crate::Adapter::mirror_listing) encoded as a
//! `SourceView`'s JSON. A payload that is not JSON draws nothing.

use crate::Adapter;
use crate::bindings::exports::knobas::adapter::mirrors::Guest;
use crate::bindings::knobas::adapter::types as wit;
use crate::convert::{self, to_json};

impl<A: Adapter> Guest for A {
    fn mirror_view(
        instance: wit::Instance,
        entity: String,
        section: Option<String>,
        payload: String,
    ) -> Option<String> {
        let payload: serde_json::Value = serde_json::from_str(&payload).ok()?;
        Adapter::mirror_view(
            &A::new(convert::instance(instance)),
            &entity,
            section.as_deref(),
            &payload,
        )
        .as_ref()
        .map(to_json)
    }

    fn mirror_listing(
        instance: wit::Instance,
        entity: String,
        section: Option<String>,
        payload: String,
        under: Vec<String>,
    ) -> Option<String> {
        let payload: serde_json::Value = serde_json::from_str(&payload).ok()?;
        let under: Vec<serde_json::Value> = under
            .iter()
            .map(|record| serde_json::from_str(record))
            .collect::<Result<_, _>>()
            .ok()?;
        Adapter::mirror_listing(
            &A::new(convert::instance(instance)),
            &entity,
            section.as_deref(),
            &payload,
            &under,
        )
        .as_ref()
        .map(to_json)
    }
}
