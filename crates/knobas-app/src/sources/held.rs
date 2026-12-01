//! **What knobas last read, kept between sessions** (ADR-0042, the second
//! smoothness pass on PR #2479): `sync.held_read`, where a page's source read
//! waits for the next time the page opens, so the page shows it at once and
//! reads the source behind it ([`super::live::LiveSources::shown`]).
//!
//! The store itself is [`knobas_sync::held_read`], since the held-files pass
//! (2026-11-15) holds rows there too: each open pull request's *Files*, read
//! after a run, which a page draws as it draws its own earlier reads. A row a
//! page reads or holds here is a person's, and stays in the store before any
//! the sync held that no page drew.

pub use knobas_sync::held_read::{
    BOUND, FILES_ROW_CAP, ROW_CAP, bound_entity, forget, get, put, recipe, row_cap, view_ask,
};

/// The most addresses of one page held per source (#2730), the oldest read
/// going first: a reader's tabs, filters and places of a few days.
pub const PAGE_HELD_COUNT: i64 = 64;

/// The most bytes of one page's held answers per source (#2730), the oldest
/// going first. Each answer is also under [`ROW_CAP`].
pub const PAGE_HELD_BYTES: i64 = 8 * 1024 * 1024;

/// What an adapter page's answers are held under (#2730), in the store's
/// own key, so no migration was needed: the entity is the page's role, and
/// the ask is `page:` and the address's path and view state, as the adapter
/// was handed them ([`PageAddress::kept`]), so one screen has one row. No
/// view's ask starts `page:`.
///
/// [`PageAddress::kept`]: knobas_source::page::PageAddress::kept
pub const PAGE_ASK: &str = "page:";

/// The ask `address`'s answer is held under: [`PAGE_ASK`] and its path and
/// view state as JSON (its keys in order, its values as kept).
#[must_use]
pub fn page_ask(address: &knobas_source::page::PageAddress) -> String {
    let at = serde_json::json!({ "path": address.path, "state": address.state });
    format!("{PAGE_ASK}{at}")
}
