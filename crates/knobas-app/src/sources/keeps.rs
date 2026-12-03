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

/// One expiring kind under a parent, with a keep time per resting state for
/// the parent and for each group seen under it (#2753): what the adapter
/// page's *Keep finished…* dialog lists.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[ts(export_to = "sources.ts")]
pub struct ParentKindKeeps {
    pub kind: String,
    /// The kind's plural: *Transfers*.
    pub plural: String,
    /// What a group is called (*Flow*), where the kind declares groups.
    pub group_label: Option<String>,
    /// The parent itself first (`group` `null`), then each group by name.
    pub scopes: Vec<ScopeKeeps>,
}

/// The keep times set for one scope: the parent, or one group inside it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[ts(export_to = "sources.ts")]
pub struct ScopeKeeps {
    /// The group's name; `None` is the parent itself.
    pub group: Option<String>,
    /// One per resting state, in the declaration's order.
    pub states: Vec<LevelKeep>,
}

/// One resting state's keep time at a scope, and what it inherits.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[ts(export_to = "sources.ts")]
pub struct LevelKeep {
    pub value: String,
    pub tone: Option<Tone>,
    /// Set at this scope; `None` inherits.
    pub keep: Option<Keep>,
    /// What applies at this scope when nothing is set here.
    pub inherited: Keep,
    /// Where `inherited` comes from.
    pub from: knobas_sync::expiry::KeepFrom,
}

/// The parent `parent`'s kind, and the source's expiring kinds under it.
async fn under<'t>(
    pool: &PgPool,
    template: &'t knobas_source::SourceDescriptor,
    source_id: &str,
    parent: &str,
) -> Result<Vec<&'t knobas_source::KindPaths>, SourcesError> {
    let kind: Option<String> = sqlx::query_scalar(
        "select e.kind from knobas.entity e join sync.item i on i.entity_id = e.id
          where e.id = $1 and i.source_id = $2 and e.deleted_at is null",
    )
    .bind(parent)
    .bind(source_id)
    .fetch_optional(pool)
    .await?;
    let kind = kind.ok_or_else(|| SourcesError::NotFound(parent.to_owned()))?;
    Ok(template
        .payload_paths
        .iter()
        .filter(|paths| paths.expiry.is_some() && paths.parent.iter().any(|p| p.kind == kind))
        .collect())
}

/// The groups of `paths.kind` the mirror holds under `parent`, by name.
async fn groups_seen(
    pool: &PgPool,
    source_id: &str,
    paths: &knobas_source::KindPaths,
    parent: &str,
) -> Result<std::collections::BTreeSet<String>, SourcesError> {
    let Some(group) = paths.expiry.as_ref().and_then(|e| e.group.as_ref()) else {
        return Ok(std::collections::BTreeSet::new());
    };
    let payloads: Vec<serde_json::Value> =
        sqlx::query_scalar("select payload from sync.item where source_id = $1 and kind = $2")
            .bind(source_id)
            .bind(&paths.kind)
            .fetch_all(pool)
            .await?;
    let key = parent
        .strip_prefix(source_id)
        .and_then(|rest| rest.strip_prefix(':'))
        .unwrap_or(parent);
    Ok(payloads
        .iter()
        .filter(|payload| {
            knobas_core::payload::resolve_parent_key(payload, &paths.parent).as_deref() == Some(key)
        })
        .filter_map(|payload| knobas_core::payload::resolve_string(payload, &group.at))
        .collect())
}

/// What `parent_keeps` answers, built from what is read.
async fn parent_kinds(
    pool: &PgPool,
    template: &knobas_source::SourceDescriptor,
    source_id: &str,
    parent: &str,
    kept: &KeepSettings,
) -> Result<Vec<ParentKindKeeps>, SourcesError> {
    let keeps = knobas_sync::expiry::Keeps::new(source_id, kept.clone());
    let mut out = Vec::new();
    for paths in under(pool, template, source_id, parent).await? {
        let Some(expiry) = &paths.expiry else {
            continue;
        };
        let mut groups = groups_seen(pool, source_id, paths, parent).await?;
        if let Some(set) = kept
            .kinds
            .get(&paths.kind)
            .and_then(|kind| kind.parents.get(parent))
        {
            groups.extend(set.groups.keys().cloned());
        }
        let scope = |group: Option<&String>| ScopeKeeps {
            group: group.cloned(),
            states: expiry
                .rest
                .iter()
                .map(|rest| {
                    let (at, inherited) = match group {
                        None => (
                            KeepScope::Parent(parent.to_owned()),
                            keeps.resolve(paths, &rest.value, None, None),
                        ),
                        Some(group) => (
                            KeepScope::Group {
                                parent: parent.to_owned(),
                                group: group.clone(),
                            },
                            keeps.resolve(paths, &rest.value, Some(parent), None),
                        ),
                    };
                    let (inherited, from) =
                        inherited.unwrap_or((rest.keep, knobas_sync::expiry::KeepFrom::Adapter));
                    LevelKeep {
                        value: rest.value.clone(),
                        tone: tone_of(paths, &rest.value),
                        keep: kept.at(&paths.kind, &at, &rest.value),
                        inherited,
                        from,
                    }
                })
                .collect(),
        };
        let mut scopes = vec![scope(None)];
        scopes.extend(groups.iter().map(|g| scope(Some(g))));
        out.push(ParentKindKeeps {
            kind: paths.kind.clone(),
            plural: template
                .entity_kinds
                .iter()
                .find(|k| k.id == paths.kind)
                .map_or_else(|| paths.kind.clone(), |k| k.plural.clone()),
            group_label: expiry.group.as_ref().map(|g| g.label.clone()),
            scopes,
        });
    }
    Ok(out)
}

/// The keep times for parent `parent` (an entity id) of source `source_id`
/// and each group seen under it, per expiring kind under it (#2753).
///
/// # Errors
///
/// [`SourcesError::NotFound`] for an unknown source or a parent the source
/// does not hold live; the database's.
pub async fn parent_keeps(
    pool: &PgPool,
    registry: &dyn AdapterRegistry,
    source_id: &str,
    parent: &str,
) -> Result<Vec<ParentKindKeeps>, SourcesError> {
    let template = template(pool, registry, source_id).await?;
    let kept = knobas_sync::expiry::settings(pool, source_id).await?;
    parent_kinds(pool, &template, source_id, parent, &kept).await
}

/// The longest a group's name may be in a keep setting.
const GROUP_MAX: usize = 256;

/// Set how long `parent`, or the group `group` inside it, keeps `state` of
/// `kind` (`None`: inherit), and answer the parent's keep times after it.
/// The next run applies it.
///
/// # Errors
///
/// [`SourcesError::NotFound`] for an unknown source or parent,
/// [`SourcesError::Invalid`] for a kind not under the parent, a state that
/// does not rest or a blank or overlong group; the database's.
#[allow(clippy::too_many_arguments)]
pub async fn set_parent_keep(
    pool: &PgPool,
    registry: &dyn AdapterRegistry,
    source_id: &str,
    parent: &str,
    group: Option<&str>,
    kind: &str,
    state: &str,
    keep: Option<Keep>,
) -> Result<Vec<ParentKindKeeps>, SourcesError> {
    let template = template(pool, registry, source_id).await?;
    check_state(&template, kind, state)?;
    if !under(pool, &template, source_id, parent)
        .await?
        .iter()
        .any(|paths| paths.kind == kind)
    {
        return Err(SourcesError::Invalid(format!(
            "{kind:?} does not expire under {parent:?}"
        )));
    }
    let scope = match group {
        None => KeepScope::Parent(parent.to_owned()),
        Some(group) => {
            let group = group.trim();
            if group.is_empty() || group.chars().count() > GROUP_MAX {
                return Err(SourcesError::Invalid(format!(
                    "a group is named in 1 to {GROUP_MAX} characters"
                )));
            }
            KeepScope::Group {
                parent: parent.to_owned(),
                group: group.to_owned(),
            }
        }
    };
    let kept = knobas_sync::expiry::set_keep(pool, source_id, kind, &scope, state, keep).await?;
    parent_kinds(pool, &template, source_id, parent, &kept).await
}
