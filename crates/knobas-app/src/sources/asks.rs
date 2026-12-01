//! *Ask before every write*, per source (spec #2719, #2750, ADR-0066):
//! whether every write from an adapter page to the source asks first, also
//! one whose action declares no dialog. Production asks and development
//! does not, so it is the reader's switch per source, off by default, on the
//! source's page in Settings. It applies to an adapter page's actions alone;
//! the built-in surfaces ask as they did.
//!
//! One `knobas.setting` row per source, `page.ask.<source id>`, holding
//! `true` while it is on: no migration, a backup carries it, a share export
//! does not (`backup/share.rs`), and it goes with its source ([`forget`], from
//! `crud::delete`). No row is off, as [`super::pace`]'s no row is the
//! source's default.

use sqlx::PgPool;

use crate::IpcError;

/// The `knobas.setting` key of `source_id`'s switch.
#[must_use]
pub fn key(source_id: &str) -> String {
    format!("page.ask.{source_id}")
}

/// Whether every write from an adapter page to `source_id` asks first. A
/// row that holds anything but `true` reads as off, the default.
///
/// # Errors
///
/// [`Internal`](crate::IpcErrorCode::Internal) if the read fails.
pub async fn asks_first(pool: &PgPool, source_id: &str) -> Result<bool, IpcError> {
    Ok(crate::settings::read_value(pool, &key(source_id))
        .await?
        .is_some_and(|value| value == serde_json::Value::Bool(true)))
}

/// Turn the switch for `source_id` on (a row) or off (none), and answer
/// what is now stored.
///
/// # Errors
///
/// [`Internal`](crate::IpcErrorCode::Internal) if the write fails.
pub async fn set_asks_first(pool: &PgPool, source_id: &str, on: bool) -> Result<bool, IpcError> {
    if on {
        crate::settings::write_value(pool, &key(source_id), &serde_json::Value::Bool(true)).await?;
    } else {
        forget(pool, source_id).await.map_err(IpcError::internal)?;
    }
    asks_first(pool, source_id).await
}

/// Drop `source_id`'s row, when the source is deleted: a source added again
/// under its id starts off.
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
