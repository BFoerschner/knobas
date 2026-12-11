//! The view of a *values by step* block the reader picked on an adapter page
//! (spec #2857, #2863): its grid, *At a step* or *Changes*, kept for the page
//! and drawn first on every item of it.
//!
//! One `knobas.setting` row per page, `page.values_view.<role>`, holding the
//! view's short word (`"at_step"`): no migration, a backup carries it, a share
//! export does not (`backup/share.rs`), and it goes with the adapter that
//! brings the page ([`forget_adapter`], from `installed::uninstall`), as its
//! hidden nav entry does ([`super::nav`]). A page is its custom role, so the
//! pick covers every source and item of it. No row is no pick: the block then
//! opens on the view that fits how many columns it has.

use knobas_sync::scheduler::AdapterRegistry;
use sqlx::PgPool;

use crate::IpcError;

/// Where every page's row starts.
const PICKED: &str = "page.values_view.";

/// A view of a *values by step* block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "sources.ts")]
pub enum ValuesView {
    /// A row a name, a column a step.
    Grid,
    /// Every name as one step left it.
    AtStep,
    /// Every write, in the order they happened.
    Changes,
}

/// The `knobas.setting` key of the page of custom role `role`.
#[must_use]
pub fn key(role: &str) -> String {
    format!("{PICKED}{role}")
}

/// The view the reader picked on the page of `role`, or `None` for none. A
/// row that names no view this knobas draws (a newer one's) reads as none.
///
/// # Errors
///
/// [`Internal`](crate::IpcErrorCode::Internal) if the read fails.
pub async fn picked(pool: &PgPool, role: &str) -> Result<Option<ValuesView>, IpcError> {
    Ok(crate::settings::read_value(pool, &key(role))
        .await?
        .and_then(|value| serde_json::from_value(value).ok()))
}

/// Keep `view` for the page of `role`, and answer what is now stored.
///
/// # Errors
///
/// [`NotFound`](crate::IpcErrorCode::NotFound) for a role no installed
/// adapter brings a page for: a row for it would outlive any uninstall.
/// [`Internal`](crate::IpcErrorCode::Internal) if the write fails.
pub async fn pick(
    pool: &PgPool,
    registry: &dyn AdapterRegistry,
    role: &str,
    view: ValuesView,
) -> Result<Option<ValuesView>, IpcError> {
    super::nav::brings_page(registry, role)?;
    let value = serde_json::to_value(view).map_err(IpcError::internal)?;
    crate::settings::write_value(pool, &key(role), &value).await?;
    picked(pool, role).await
}

/// Drop the picks of every page adapter `kind` brings, when it is
/// uninstalled: its roles are the ones under `<kind>:`.
///
/// # Errors
///
/// The database's error if the delete fails.
pub async fn forget_adapter(pool: &PgPool, kind: &str) -> Result<(), sqlx::Error> {
    sqlx::query("delete from knobas.setting where starts_with(key, $1)")
        .bind(format!("{PICKED}{kind}:"))
        .execute(pool)
        .await?;
    Ok(())
}
