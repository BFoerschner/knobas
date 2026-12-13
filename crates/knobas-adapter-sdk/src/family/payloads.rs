//! Payloads, a family of `knobas:adapter@1.10.0` (#2778): the reads handed
//! the payload the mirror holds for an item.
//!
//! The SDK's glue for `wit/payloads.wit`, compiled only against the current
//! world (not 1.9.0 or earlier). The backfill handed the position it
//! discards (`backfill`) joined in 1.12.0 (#2821), and the page view handed
//! the shown item's children (`payload-items`) in 1.16.0 (#2937).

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

/// `payload-views` (1.11.0, #2808): the views handed the payload, each the
/// adapter's answer crossed as its counterpart's is. Both entity views come
/// from [`Adapter::view_with_payload`], so an adapter draws a dropped item
/// once and says its standing with it; the page's from
/// [`Adapter::page_view_with_payload`].
#[cfg(since_1_11)]
mod views {
    use crate::Adapter;
    use crate::bindings::exports::knobas::adapter::payload_views::Guest;
    use crate::bindings::knobas::adapter::types as wit;
    use crate::convert::{self, error_to_wit, from_json, to_json};

    fn payload(payload: &str) -> Result<serde_json::Value, wit::SourceError> {
        from_json(payload, "mirror payload").map_err(error_to_wit)
    }

    impl<A: Adapter> Guest for A {
        fn view_with_payload(
            instance: wit::Instance,
            entity: String,
            section: Option<String>,
            payload: String,
        ) -> Result<Option<String>, wit::SourceError> {
            let payload = self::payload(&payload)?;
            Adapter::view_with_payload(
                &A::new(convert::instance(instance)),
                &entity,
                section.as_deref(),
                &payload,
            )
            .map(|answer| answer.answer.as_ref().map(to_json))
            .map_err(error_to_wit)
        }

        fn view_with_standing_and_payload(
            instance: wit::Instance,
            entity: String,
            section: Option<String>,
            payload: String,
        ) -> Result<String, wit::SourceError> {
            let payload = self::payload(&payload)?;
            Adapter::view_with_payload(
                &A::new(convert::instance(instance)),
                &entity,
                section.as_deref(),
                &payload,
            )
            .map(|answer| to_json(&answer))
            .map_err(error_to_wit)
        }

        fn page_view_with_payload(
            instance: wit::Instance,
            address: String,
            payload: String,
        ) -> Result<Option<String>, wit::SourceError> {
            let address: knobas_source::page::PageAddress =
                from_json(&address, "page address").map_err(error_to_wit)?;
            let payload = self::payload(&payload)?;
            Adapter::page_view_with_payload(
                &A::new(convert::instance(instance)),
                &address,
                &payload,
            )
            .map(|answer| answer.as_ref().map(to_json))
            .map_err(error_to_wit)
        }
    }
}

/// `backfill.sync-anew` (1.12.0, #2821): [`Adapter::sync_anew`], with the
/// host's sink as `source.sync` has it.
#[cfg(since_1_12)]
mod backfill {
    use crate::bindings::exports::knobas::adapter::backfill::Guest;
    use crate::bindings::knobas::adapter::types as wit;
    use crate::convert::{self, error_to_wit};
    use crate::{Adapter, Sink};

    impl<A: Adapter> Guest for A {
        fn sync_anew(
            instance: wit::Instance,
            discarded: String,
        ) -> Result<String, wit::SourceError> {
            Adapter::sync_anew(
                &A::new(convert::instance(instance)),
                discarded,
                &mut Sink { _host: () },
            )
            .map_err(error_to_wit)
        }
    }
}

/// `payload-items.page-view-with-items` (1.16.0, #2937):
/// [`Adapter::page_view_with_items`], its answer crossed as
/// `page-view-with-payload`'s is.
#[cfg(since_1_16)]
mod items {
    use crate::Adapter;
    use crate::bindings::exports::knobas::adapter::payload_items::Guest;
    use crate::bindings::knobas::adapter::types as wit;
    use crate::convert::{self, error_to_wit, from_json, to_json};

    impl<A: Adapter> Guest for A {
        fn page_view_with_items(
            instance: wit::Instance,
            address: String,
            payload: String,
            children: Vec<String>,
        ) -> Result<Option<String>, wit::SourceError> {
            let address: knobas_source::page::PageAddress =
                from_json(&address, "page address").map_err(error_to_wit)?;
            let payload: serde_json::Value =
                from_json(&payload, "mirror payload").map_err(error_to_wit)?;
            let children: Vec<knobas_source::page::PageRecord> = children
                .iter()
                .map(|child| from_json(child, "mirror record"))
                .collect::<Result<_, _>>()
                .map_err(error_to_wit)?;
            Adapter::page_view_with_items(
                &A::new(convert::instance(instance)),
                &address,
                &payload,
                &children,
            )
            .map(|answer| answer.as_ref().map(to_json))
            .map_err(error_to_wit)
        }
    }
}
