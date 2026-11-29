//! Code reads, a family of `knobas:adapter@1.8.0` (spec #2638): a code host's and a CI server's reads and drawing calls: the stored tree, the blob, the view at a tip, the refresh under a parent, the mirror views, the tree ask and the tip branch.
//!
//! What the fixture does for this family. Its `Adapter` methods in
//! `lib.rs` call into here in one line, under a `cfg` for the current
//! world. The descriptor keys it declares go in [`describe`], in every
//! build, so the host's tests see an older build's dropped.

use knobas_adapter_sdk::spi::view::{SourceView, Standing, WithStanding};
use knobas_adapter_sdk::{Adapter, SourceDescriptor, SourceError};

use crate::{Fixture, fetch};

/// Every view of the fixture's, and what it says it stands at (#2674): what
/// the config's **`"view_standing"`** says, `"live"`, `"fixed"`,
/// `"moving"`, or `"unsaid"` for no standing, which is also what a config
/// without it says. With a base URL and the key set, it first asks the
/// instance for the view (`GET <base_url>/views/<key>`): how a test counts
/// the reads.
///
/// # Errors
///
/// The view's own; [`SourceError::Unreachable`] when the instance does not
/// answer.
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
pub(crate) fn view_with_standing(
    fixture: &Fixture,
    entity: &str,
    section: Option<&str>,
) -> Result<WithStanding<Option<SourceView>>, SourceError> {
    let standing = match fixture.view_standing.as_str() {
        "live" => Some(Standing::Live),
        "fixed" => Some(Standing::Fixed),
        "moving" => Some(Standing::Moving),
        _ => None,
    };
    if !fixture.view_standing.is_empty() && !fixture.base_url.is_empty() {
        let key = fixture.key(entity).unwrap_or(entity);
        let url = format!("{}/views/{key}", fixture.base_url);
        fetch::send(&wasip2::http::types::Method::Get, &url, b"")
            .map_err(SourceError::Unreachable)?;
    }
    Ok(WithStanding {
        answer: fixture.view(entity, section)?,
        standing,
    })
}

/// This family's keys in the fixture's descriptor.
pub(crate) fn describe(descriptor: &mut SourceDescriptor) {
    let _ = descriptor;
}

pub(crate) mod mirror;
