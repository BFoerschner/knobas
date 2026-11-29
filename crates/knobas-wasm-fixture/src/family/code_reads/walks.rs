//! What sits under a parent, walked (#2681, ADR-0047): the fixture's
//! `refresh_under`, only in the 1.8.0 build.
//!
//! With **`"walks": true`** a page is not read by id (its `refresh`
//! answers *not offered*) but walked: the page and the pages under it (by
//! their `ancestors`' titles). A landed `update_page` keeps what it moved
//! in the kept memory, under `moved:<key>`: the version it wrote and the
//! body. A walk brings each walked page with such a note, the note laid
//! over its payload, with the position it walked from; from a position
//! with nothing moved it emits nothing and leaves the position, as clause
//! 13 holds it. Without a position, or for any other kind, it is not
//! offered.

use knobas_adapter_sdk::spi::UnderAnswer;
use knobas_adapter_sdk::{SourceError, SyncItem, memory};

use crate::Fixture;

/// What a landed edit of page `<key>` moved is kept under `moved:<key>`.
const MOVED: &str = "moved:";

/// Whether `item` is walked rather than read by id.
pub(crate) fn walked(fixture: &Fixture, item: &SyncItem) -> bool {
    fixture.walks && item.kind == knobas_adapter_sdk::spi::docs::PAGE_KIND
}

/// Keep what a page edit that landed moved: `entity`'s page, written over
/// `base_version` with `body`. The fixture's `write` hands it the edit's
/// parts, so this module names no write op (the sync's write choke-point
/// guard).
pub(crate) fn landed(fixture: &Fixture, entity: &str, base_version: i64, body: &str) {
    if !fixture.walks {
        return;
    }
    if let Some(key) = fixture.key(entity) {
        let note = serde_json::json!({ "version": base_version + 1, "body": body });
        // A store that refuses it leaves the walk with nothing to bring:
        // the next run does.
        let _ = memory::set_text(&format!("{MOVED}{key}"), &note.to_string());
    }
}

/// `entity` and the pages under it, walked from `cursor`.
///
/// # Errors
///
/// The fixture's configured fault, as every read has.
pub(crate) fn refresh_under(
    fixture: &Fixture,
    entity: &str,
    cursor: Option<&str>,
) -> Result<UnderAnswer, SourceError> {
    fixture.healthy()?;
    let pages = crate::docs::pages(&fixture.id, fixture.docs_breach.as_deref());
    let Some(asked) = pages
        .iter()
        .find(|page| page.entity.to_string() == entity && walked(fixture, page))
        .cloned()
    else {
        return Ok(UnderAnswer::NotOffered);
    };
    let Some(cursor) = cursor else {
        return Ok(UnderAnswer::NotOffered);
    };
    let under = |page: &SyncItem| {
        page.entity == asked.entity
            || page.payload["ancestors"]
                .as_array()
                .is_some_and(|up| up.iter().any(|a| a["title"] == asked.title.as_str()))
    };
    let items: Vec<SyncItem> = pages
        .into_iter()
        .filter(under)
        .filter_map(|mut page| {
            let note = memory::get_text(&format!("{MOVED}{}", page.entity.key))?;
            let note: serde_json::Value = serde_json::from_str(&note).ok()?;
            page.payload["version"] = note["version"].clone();
            page.payload["body"] = note["body"].clone();
            Some(page)
        })
        .collect();
    let cursor = (!items.is_empty()).then(|| cursor.to_owned());
    Ok(UnderAnswer::Walked { items, cursor })
}
