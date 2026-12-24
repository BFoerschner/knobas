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
    BOUND, FILES_ROW_CAP, ROW_CAP, bound_entity, forget, forget_entity, forget_source_prefix, get,
    put, recipe, row_cap, view_ask,
};

/// Held-read ask key for one `refused_writes` probe.
#[must_use]
pub fn write_ask(op: &str, field: Option<&str>) -> String {
    format!("write:{op}:{}", field.unwrap_or_default())
}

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
///
/// Both live in `knobas_sync::held_read` since #2749: the write queue names a
/// write to an address by the title of the answer held for it.
pub use knobas_sync::held_read::{PAGE_ASK, page_ask};

/// Prefix for cached call-tree branch reads (`page_branch`) in `sync.held_read`,
/// kept under the page's role entity without needing a schema migration.
pub const BRANCH_ASK: &str = "branch:";

/// Most call-tree branch reads held per page per source, oldest going first.
pub const BRANCH_HELD_COUNT: i64 = 256;

/// Most bytes of call-tree branch reads held per page per source.
pub const BRANCH_HELD_BYTES: i64 = 4 * 1024 * 1024;

/// Held-read ask key for `page_branch(address, key)`.
#[must_use]
pub fn branch_ask(address: &knobas_source::page::PageAddress, key: &str) -> String {
    format!("{BRANCH_ASK}{}\x1f{key}", page_ask(address))
}
