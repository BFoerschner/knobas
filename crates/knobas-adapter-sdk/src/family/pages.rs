//! Pages, a family of `knobas:adapter@1.9.0` (spec #2719): a custom role's page, which the adapter composes from blocks and knobas draws.
//!
//! The SDK's glue for `wit/pages.wit`, compiled only against the current
//! world (not 1.8.0 or earlier). The page's declaration is a constant in the
//! descriptor (`RoleClaim::with_page`), so only its reads have glue here.

use crate::Adapter;
use crate::bindings::exports::knobas::adapter::page_draws::Guest as DrawsGuest;
use crate::bindings::exports::knobas::adapter::page_views::Guest;
use crate::bindings::knobas::adapter::types as wit;
use crate::convert::{self, error_to_wit, from_json, to_json};

/// `page-views.page-view` (#2726): the address decoded, the adapter's view
/// encoded as `SourceView`'s JSON, none for no page.
impl<A: Adapter> Guest for A {
    fn page_view(
        instance: wit::Instance,
        address: String,
    ) -> Result<Option<String>, wit::SourceError> {
        let address: knobas_source::page::PageAddress =
            from_json(&address, "page address").map_err(error_to_wit)?;
        Adapter::page_view(&A::new(convert::instance(instance)), &address)
            .map(|view| view.map(|view| to_json(&view)))
            .map_err(error_to_wit)
    }

    /// `page-views.page-older` (#2747): the address decoded, the adapter's
    /// items as the sync would have emitted them, none for no older rows.
    fn page_older(
        instance: wit::Instance,
        address: String,
        table: String,
        before: String,
        count: u32,
    ) -> Result<Option<Vec<wit::SyncItem>>, wit::SourceError> {
        let address: knobas_source::page::PageAddress =
            from_json(&address, "page address").map_err(error_to_wit)?;
        Adapter::page_older(
            &A::new(convert::instance(instance)),
            &address,
            &table,
            &before,
            count,
        )
        .map(|items| items.map(|items| items.into_iter().map(convert::item).collect()))
        .map_err(error_to_wit)
    }

    /// `page-views.page-rows` (#2766): the address decoded, the adapter's
    /// rows encoded as a JSON array of `TableRow`s, none for no rows by key.
    fn page_rows(
        instance: wit::Instance,
        address: String,
        table: String,
        keys: Vec<String>,
    ) -> Result<Option<String>, wit::SourceError> {
        let address: knobas_source::page::PageAddress =
            from_json(&address, "page address").map_err(error_to_wit)?;
        Adapter::page_rows(
            &A::new(convert::instance(instance)),
            &address,
            &table,
            &keys,
        )
        .map(|rows| rows.map(|rows| to_json(&rows)))
        .map_err(error_to_wit)
    }

    /// `page-views.page-rail` (#2735): the adapter's rail encoded as
    /// `PageRail`'s JSON, none for no rail.
    fn page_rail(
        instance: wit::Instance,
        page: String,
    ) -> Result<Option<String>, wit::SourceError> {
        Adapter::page_rail(&A::new(convert::instance(instance)), &page)
            .map(|rail| rail.map(|rail| to_json(&rail)))
            .map_err(error_to_wit)
    }
}

/// `page-draws.page-draw` (#2738): the address and the records decoded, the
/// adapter's draw encoded as `SourceView`'s JSON. A pure call: an address or
/// a record that does not decode draws nothing.
impl<A: Adapter> DrawsGuest for A {
    fn page_draw(instance: wit::Instance, address: String, records: Vec<String>) -> Option<String> {
        let address: knobas_source::page::PageAddress = serde_json::from_str(&address).ok()?;
        let records = page_records(&records)?;
        Adapter::page_draw(&A::new(convert::instance(instance)), &address, &records)
            .as_ref()
            .map(to_json)
    }

    /// `page-draws.rail-draw` (#2739): the records decoded, the adapter's
    /// rail encoded as `PageRail`'s JSON. A record that does not decode
    /// draws nothing.
    fn rail_draw(instance: wit::Instance, page: String, records: Vec<String>) -> Option<String> {
        let records = page_records(&records)?;
        Adapter::rail_draw(&A::new(convert::instance(instance)), &page, &records)
            .as_ref()
            .map(to_json)
    }
}

/// `rail-counts.rail-draw-with-counts` (1.12.0, #2826): the records and
/// the counts decoded, the adapter's rail encoded as `PageRail`'s JSON. A
/// record or a count that does not decode draws nothing.
#[cfg(since_1_12)]
mod rail_counts {
    use crate::Adapter;
    use crate::bindings::exports::knobas::adapter::rail_counts::Guest;
    use crate::bindings::knobas::adapter::types as wit;
    use crate::convert::{self, to_json};

    impl<A: Adapter> Guest for A {
        fn rail_draw_with_counts(
            instance: wit::Instance,
            page: String,
            records: Vec<String>,
            counts: Vec<String>,
        ) -> Option<String> {
            let records = super::page_records(&records)?;
            let counts: Vec<knobas_source::page::RecordCount> = counts
                .iter()
                .map(|count| serde_json::from_str(count))
                .collect::<Result<_, _>>()
                .ok()?;
            Adapter::rail_draw_with_counts(
                &A::new(convert::instance(instance)),
                &page,
                &records,
                &counts,
            )
            .as_ref()
            .map(to_json)
        }
    }
}

/// `direct-actions.direct-action` (1.15.0, #2874): the action decoded, the
/// adapter's answer encoded as `DirectAnswer`'s JSON.
#[cfg(since_1_15)]
mod direct_actions {
    use crate::Adapter;
    use crate::bindings::exports::knobas::adapter::direct_actions::Guest;
    use crate::bindings::knobas::adapter::types as wit;
    use crate::convert::{self, error_to_wit, from_json, to_json};

    impl<A: Adapter> Guest for A {
        fn direct_action(
            instance: wit::Instance,
            action: String,
        ) -> Result<String, wit::SourceError> {
            let action: knobas_source::direct::DirectAction =
                from_json(&action, "direct action").map_err(error_to_wit)?;
            Adapter::direct_action(&A::new(convert::instance(instance)), action)
                .map(|answer| to_json(&answer))
                .map_err(error_to_wit)
        }
    }
}

/// `page-branches.page-branch` (1.17.0, #2982): the address decoded, the
/// adapter's rows encoded as a JSON array of `CallRow`s, none for no branch
/// read.
#[cfg(since_1_17)]
mod page_branches {
    use crate::Adapter;
    use crate::bindings::exports::knobas::adapter::page_branches::Guest;
    use crate::bindings::knobas::adapter::types as wit;
    use crate::convert::{self, error_to_wit, from_json, to_json};

    impl<A: Adapter> Guest for A {
        fn page_branch(
            instance: wit::Instance,
            address: String,
            key: String,
        ) -> Result<Option<String>, wit::SourceError> {
            let address: knobas_source::page::PageAddress =
                from_json(&address, "page address").map_err(error_to_wit)?;
            Adapter::page_branch(&A::new(convert::instance(instance)), &address, &key)
                .map(|rows| rows.map(|rows| to_json(&rows)))
                .map_err(error_to_wit)
        }
    }
}

/// `page-counts.page-draw-with-counts` (1.20.0, #3060): the address, the
/// records and the counts decoded, the adapter's draw encoded as
/// `SourceView`'s JSON. An address, a record or a count that does not
/// decode draws nothing.
#[cfg(since_1_20)]
mod page_counts {
    use crate::Adapter;
    use crate::bindings::exports::knobas::adapter::page_counts::Guest;
    use crate::bindings::knobas::adapter::types as wit;
    use crate::convert::{self, to_json};

    impl<A: Adapter> Guest for A {
        fn page_draw_with_counts(
            instance: wit::Instance,
            address: String,
            records: Vec<String>,
            counts: Vec<String>,
        ) -> Option<String> {
            let address: knobas_source::page::PageAddress = serde_json::from_str(&address).ok()?;
            let records = super::page_records(&records)?;
            let counts: Vec<knobas_source::page::RecordCount> = counts
                .iter()
                .map(|count| serde_json::from_str(count))
                .collect::<Result<_, _>>()
                .ok()?;
            Adapter::page_draw_with_counts(
                &A::new(convert::instance(instance)),
                &address,
                &records,
                &counts,
            )
            .as_ref()
            .map(to_json)
        }
    }
}

/// The mirror's records a draw is handed, each `PageRecord`'s JSON: none
/// where one does not decode, which draws nothing.
fn page_records(records: &[String]) -> Option<Vec<knobas_source::page::PageRecord>> {
    records
        .iter()
        .map(|record| serde_json::from_str(record))
        .collect::<Result<_, _>>()
        .ok()
}
