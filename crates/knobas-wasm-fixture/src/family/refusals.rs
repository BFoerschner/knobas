//! Refusals, a family of `knobas:adapter@1.8.0` (spec #2638): why a write op is refused: the refused-writes read and its standing, and the reason for an undeclared write.
//!
//! What the fixture does for this family. Its `Adapter` methods in
//! `lib.rs` call into here in one line, under a `cfg` for the current
//! world. The descriptor keys it declares go in [`describe`], in every
//! build, so the host's tests see an older build's dropped.

use knobas_adapter_sdk::spi::grants::{RefusedWrite, WriteAsk};
use knobas_adapter_sdk::spi::view::{Standing, WithStanding};
use knobas_adapter_sdk::{SourceDescriptor, SourceError};

use crate::{Fixture, fetch};

/// The page the fixture's login may not edit, and why.
const MASTERS_PAGE: &str = "page-rules";
const MASTERS_REASON: &str =
    "Only the harbour master may edit Berthing rules; this login is a deckhand's.";

/// The writes among `asks` the fixture's login cannot make (#2652): the
/// rules page's edit, from what it knows, and with a base URL, every other
/// page's edit the instance refuses an empty-bodied `PUT` of with `403`,
/// in the answer's words. Any other ask is no verdict. The answer stands at
/// what the config says.
///
/// # Errors
///
/// [`SourceError::Unreachable`] when a probe gets no answer: the answer is
/// kept, so a failed read is never one that refuses nothing.
#[cfg_attr(
    any(
        feature = "v1_0",
        feature = "v1_3",
        feature = "v1_5",
        feature = "v1_6",
        feature = "v1_7"
    ),
    allow(dead_code)
)]
pub(crate) fn refused_writes(
    fixture: &Fixture,
    asks: &[WriteAsk],
) -> Result<WithStanding<Vec<RefusedWrite>>, SourceError> {
    let mut refused = Vec::new();
    for ask in asks {
        if ask.op != "update_page" || ask.field.is_some() {
            continue;
        }
        let Some(key) = fixture.key(&ask.entity) else {
            continue;
        };
        if key == MASTERS_PAGE {
            refused.push(RefusedWrite::of(ask, MASTERS_REASON));
        } else if key.starts_with("page-") && !fixture.base_url.is_empty() {
            let url = format!("{}/pages/{key}", fixture.base_url);
            let hop = fetch::send(&wasip2::http::types::Method::Put, &url, b"")
                .map_err(SourceError::Unreachable)?;
            if hop.status == 403 {
                refused.push(RefusedWrite::of(ask, hop.body.trim()));
            }
        }
    }
    Ok(match fixture.refusal_standing.as_str() {
        "live" => WithStanding::at(refused, Standing::Live),
        "fixed" => WithStanding::at(refused, Standing::Fixed),
        "unsaid" => WithStanding::unsaid(refused),
        _ => WithStanding::at(refused, Standing::Moving),
    })
}

/// This family's keys in the fixture's descriptor.
pub(crate) fn describe(descriptor: &mut SourceDescriptor) {
    let _ = descriptor;
}
