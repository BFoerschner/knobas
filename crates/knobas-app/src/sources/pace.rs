//! The reader's pace for a source's adapter page (spec #2719, #2743,
//! ADR-0067): how often the watch reads the page again while it is shown,
//! chosen in the page's *Live* control and shown on the source's page in
//! Settings.
//!
//! One `knobas.setting` row per source, `page.pace.<source id>`, holding the
//! pace's short word (`"2s"`, `"press"`): no migration, a backup carries it,
//! a share export does not (`backup/share.rs`), and it goes with its source
//! ([`forget`], from `crud::delete`). A row per source, as *Run embedded
//! HTML*'s, so a choice is one write and never a read-modify-write of a list.
//! No row is the source's default, the page's descriptor's
//! ([`InstalledPage::pace`](super::InstalledPage::pace)).

use knobas_source::page::Pace;
use sqlx::PgPool;

use crate::IpcError;

/// The `knobas.setting` key of `source_id`'s chosen pace.
#[must_use]
pub fn key(source_id: &str) -> String {
    format!("page.pace.{source_id}")
}

/// The pace the reader chose for `source_id`'s page, or `None` for the
/// source's default. A row that names no pace the menu offers (an older or
/// a newer knobas's) reads as none, the default being the safe side.
///
/// # Errors
///
/// [`Internal`](crate::IpcErrorCode::Internal) if the read fails.
pub async fn page_pace(pool: &PgPool, source_id: &str) -> Result<Option<Pace>, IpcError> {
    Ok(crate::settings::read_value(pool, &key(source_id))
        .await?
        .and_then(|value| serde_json::from_value(value).ok()))
}

/// Store the reader's pace for `source_id`'s page, or delete it for `None`,
/// and answer what is now stored.
///
/// # Errors
///
/// [`Internal`](crate::IpcErrorCode::Internal) if the write fails.
pub async fn set_page_pace(
    pool: &PgPool,
    source_id: &str,
    pace: Option<Pace>,
) -> Result<Option<Pace>, IpcError> {
    match pace {
        Some(pace) => {
            let value = serde_json::to_value(pace).map_err(IpcError::internal)?;
            crate::settings::write_value(pool, &key(source_id), &value).await?;
        }
        None => forget(pool, source_id).await.map_err(IpcError::internal)?,
    }
    page_pace(pool, source_id).await
}

/// Drop `source_id`'s row, when the source is deleted: a source added again
/// under its id starts at its default.
///
/// # Errors
///
/// The database's error if the delete fails.
pub async fn forget(pool: &PgPool, source_id: &str) -> Result<(), sqlx::Error> {
    sqlx::query("delete from knobas.setting where key = $1")
        .bind(key(source_id))
        .execute(pool)
        .await?;
    Ok(())
}
