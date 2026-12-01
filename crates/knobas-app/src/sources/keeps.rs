//! The reader's keep times (#2752, #2753, ADR-0068): how long each resting
//! state of an expiring kind is kept, for a source and, on the adapter page,
//! for one parent and one group inside it. Stored by `knobas_sync::expiry`
//! in a settings row keyed by the source; the engine applies them at the
//! next run, and the adapter never sees them.

use knobas_source::Tone;
use knobas_source::expiry::Keep;
use knobas_sync::expiry::{KeepScope, KeepSettings};
use knobas_sync::scheduler::AdapterRegistry;
use sqlx::PgPool;

use super::SourcesError;

/// One expiring kind of a source, with each resting state's keep time: what
/// the source's page in Settings lists.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[ts(export_to = "sources.ts")]
pub struct KindKeeps {
    pub kind: String,
    /// The kind's plural, as the page names it: *Transfers*.
    pub plural: String,
    pub states: Vec<StateKeep>,
}

/// One resting state and its keep time at the source.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[ts(export_to = "sources.ts")]
pub struct StateKeep {
    /// The state's value, as its chip says it: `done`.
    pub value: String,
    /// The chip's tone.
    pub tone: Option<Tone>,
    /// What the adapter suggests: where the choice starts.
    pub suggested: Keep,
    /// What the reader set for the source; `None` keeps the suggestion.
    pub keep: Option<Keep>,
}

/// The template `source_id`'s adapter declares, with the source's row.
async fn template(
    pool: &PgPool,
    registry: &dyn AdapterRegistry,
    source_id: &str,
) -> Result<knobas_source::SourceDescriptor, SourcesError> {
    let row = knobas_sync::config::get(pool, source_id)
        .await?
        .ok_or_else(|| SourcesError::NotFound(source_id.to_owned()))?;
    Ok(registry
        .descriptors()
        .into_iter()
        .find(|t| t.adapter_kind == row.adapter_kind)
        .unwrap_or_else(|| empty_template(&row.adapter_kind)))
}

/// A template for an adapter no longer installed: it declares nothing.
fn empty_template(kind: &str) -> knobas_source::SourceDescriptor {
    serde_json::from_value(serde_json::json!({
        "id": kind, "adapter_kind": kind, "name": kind, "capabilities": [],
        "adapter_version": "0", "auth_methods": [], "write_ops": [],
        "entity_kinds": [], "config_schema": {}
    }))
    .expect("an empty descriptor reads")
}

/// The tone `value` is drawn in, by the kind's state map.
fn tone_of(paths: &knobas_source::KindPaths, value: &str) -> Option<Tone> {
    paths
        .state
        .iter()
        .flat_map(|c| &c.values)
        .find(|v| v.value == serde_json::Value::String(value.to_owned()))
        .and_then(|v| v.tone)
}

fn kind_keeps(template: &knobas_source::SourceDescriptor, kept: &KeepSettings) -> Vec<KindKeeps> {
    template
        .payload_paths
        .iter()
        .filter_map(|paths| {
            let expiry = paths.expiry.as_ref()?;
            let plural = template
                .entity_kinds
                .iter()
                .find(|k| k.id == paths.kind)
                .map_or_else(|| paths.kind.clone(), |k| k.plural.clone());
            Some(KindKeeps {
                kind: paths.kind.clone(),
                plural,
                states: expiry
                    .rest
                    .iter()
                    .map(|rest| StateKeep {
                        value: rest.value.clone(),
                        tone: tone_of(paths, &rest.value),
                        suggested: rest.keep,
                        keep: kept.at(&paths.kind, &KeepScope::Source, &rest.value),
                    })
                    .collect(),
            })
        })
        .collect()
}

/// The source's expiring kinds and their keep times; empty for a source of
/// an adapter with no expiring kind.
///
/// # Errors
///
/// [`SourcesError::NotFound`] for an unknown source; the database's.
pub async fn source_keeps(
    pool: &PgPool,
    registry: &dyn AdapterRegistry,
    source_id: &str,
) -> Result<Vec<KindKeeps>, SourcesError> {
    let template = template(pool, registry, source_id).await?;
    let kept = knobas_sync::expiry::settings(pool, source_id).await?;
    Ok(kind_keeps(&template, &kept))
}

/// Refuse a kind or state the source's adapter does not declare resting.
fn check_state(
    template: &knobas_source::SourceDescriptor,
    kind: &str,
    state: &str,
) -> Result<(), SourcesError> {
    let rests = template
        .payload_paths
        .iter()
        .filter(|paths| paths.kind == kind)
        .filter_map(|paths| paths.expiry.as_ref())
        .any(|expiry| expiry.suggested(state).is_some());
    if rests {
        Ok(())
    } else {
        Err(SourcesError::Invalid(format!(
            "{kind:?} has no resting state {state:?} whose items expire"
        )))
    }
}

/// Set how long the source keeps `state` of `kind` (`None`: the adapter's
/// suggestion), and answer its keep times after it. The next run applies
/// it; a longer time brings nothing back by itself.
///
/// # Errors
///
/// [`SourcesError::NotFound`] for an unknown source,
/// [`SourcesError::Invalid`] for a state that does not rest; the
/// database's.
pub async fn set_source_keep(
    pool: &PgPool,
    registry: &dyn AdapterRegistry,
    source_id: &str,
    kind: &str,
    state: &str,
    keep: Option<Keep>,
) -> Result<Vec<KindKeeps>, SourcesError> {
    let template = template(pool, registry, source_id).await?;
    check_state(&template, kind, state)?;
    let kept =
        knobas_sync::expiry::set_keep(pool, source_id, kind, &KeepScope::Source, state, keep)
            .await?;
    Ok(kind_keeps(&template, &kept))
}
