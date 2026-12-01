//! The adapter pages' nav entries (spec #2719, #2727): a switch per page in
//! Settings that hides its entry.
//!
//! One `knobas.setting` row per hidden page, `page.hidden.<role>` holding
//! `true`: no migration, a backup carries it, and it goes with the adapter
//! that brings the page ([`forget_adapter`], from `installed::uninstall`).
//! No row is shown, the default. Hidden, the page keeps its section: its
//! addresses still open from the launcher and from a link; only the nav
//! draws no entry ([`InstalledPage::hidden`](super::InstalledPage::hidden)).

use std::collections::HashSet;

use knobas_sync::scheduler::AdapterRegistry;
use sqlx::PgPool;

use crate::IpcError;

/// Where every hidden page's row starts.
const HIDDEN: &str = "page.hidden.";

/// The `knobas.setting` key of the page of custom role `role`.
#[must_use]
pub fn hidden_key(role: &str) -> String {
    format!("{HIDDEN}{role}")
}

/// The roles whose page the reader hid.
///
/// # Errors
///
/// The database's error if the read fails.
pub async fn hidden_roles(pool: &PgPool) -> Result<HashSet<String>, sqlx::Error> {
    let keys: Vec<String> = sqlx::query_scalar(
        "select key from knobas.setting where starts_with(key, $1) and value = 'true'::jsonb",
    )
    .bind(HIDDEN)
    .fetch_all(pool)
    .await?;
    Ok(keys
        .into_iter()
        .filter_map(|key| key.strip_prefix(HIDDEN).map(str::to_owned))
        .collect())
}

/// Hide the nav entry of the page of `role`, or show it again, and answer
/// whether it is now hidden.
///
/// # Errors
///
/// [`NotFound`](crate::IpcErrorCode::NotFound) for a role no installed
/// adapter brings a page for: a row for it would outlive any uninstall.
/// [`Internal`](crate::IpcErrorCode::Internal) if the write fails.
pub async fn set_page_hidden(
    pool: &PgPool,
    registry: &dyn AdapterRegistry,
    role: &str,
    hidden: bool,
) -> Result<bool, IpcError> {
    let brought = registry
        .descriptors()
        .iter()
        .flat_map(|template| &template.roles)
        .any(|claim| claim.role == role && claim.page.is_some());
    if !brought {
        return Err(IpcError::not_found(format!(
            "no installed adapter brings a page for {role}"
        )));
    }
    if hidden {
        crate::settings::write_value(pool, &hidden_key(role), &serde_json::Value::Bool(true))
            .await?;
    } else {
        sqlx::query("delete from knobas.setting where key = $1")
            .bind(hidden_key(role))
            .execute(pool)
            .await
            .map_err(IpcError::internal)?;
    }
    Ok(hidden_roles(pool)
        .await
        .map_err(IpcError::internal)?
        .contains(role))
}

/// The installed external adapters, in the order they were first
/// installed: their pages' entries stand in it. An update keeps its
/// adapter's place (`installed::update` leaves `installed_at` alone).
///
/// # Errors
///
/// The database's error if the read fails.
pub async fn install_order(pool: &PgPool) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(
        "select adapter_kind from knobas.external_adapter order by installed_at, adapter_kind",
    )
    .fetch_all(pool)
    .await
}

/// Drop the switches of every page adapter `kind` brings, when it is
/// uninstalled: a custom role is namespaced to its adapter
/// (`<kind>:<name>`), so its rows are the ones under `page.hidden.<kind>:`.
///
/// # Errors
///
/// The database's error if the delete fails.
pub async fn forget_adapter(pool: &PgPool, kind: &str) -> Result<(), sqlx::Error> {
    sqlx::query("delete from knobas.setting where starts_with(key, $1)")
        .bind(format!("{HIDDEN}{kind}:"))
        .execute(pool)
        .await?;
    Ok(())
}
