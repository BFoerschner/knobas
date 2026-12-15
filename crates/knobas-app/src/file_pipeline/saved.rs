//! What the person saves for pipelines (#2265): their command steps and their
//! named pipelines. Each list is one `knobas.setting` row, as the command
//! renderers are (`crate::renderers`): a short list a person types once is
//! not a relation, and a row that does not parse reads as an empty list.
//!
//! - A **command step** ([`CommandStep`], [`STEPS_KEY`]) is a program run
//!   under ADR-0033's rules: the words the person typed, no shell, the input
//!   on stdin, its stdout the output, killed at its timeout, refused past the
//!   pipeline's size cap. A pipeline names it by id
//!   ([`PipeStep::Command`](super::PipeStep::Command)); the webview never
//!   sends a program.
//! - A **named pipeline** ([`NamedPipeline`], [`PIPELINES_KEY`]) is a list
//!   of steps with a name. A default per file pattern names it by id
//!   (`crate::renderers::RendererDefault::pipeline`), so editing it changes
//!   every pattern that uses it.
//! - A named pipeline may be **kept for fields** ([`KeptField`], the XML
//!   view's design, section 18; ADR-0059): every value whose names end as the
//!   field says, in the files its pattern takes, opens on it. It stays a named
//!   pipeline, so one kept for a field can also be picked as a file's. The
//!   row carries it, so a backup does; a share export holds no setting row.
//! - A named pipeline **ends in a renderer** (#2983): the steps and what
//!   draws their output are saved together, by a name alone, so *Open with ›*
//!   on any value, element or file draws it as it was saved.

use serde::{Deserialize, Serialize};
use sqlx::PgPool;

use super::PipeStep;
use crate::IpcError;
use crate::renderers::{DEFAULT_TIMEOUT_SECS, MAX_TIMEOUT_SECS};
use crate::settings::{read_value, write_value};

/// The `knobas.setting` key holding the command steps.
pub const STEPS_KEY: &str = "render.steps";
/// The `knobas.setting` key holding the named pipelines.
pub const PIPELINES_KEY: &str = "render.pipelines";

/// One saved command step, Settings › Renderers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export_to = "app.ts")]
pub struct CommandStep {
    /// Made from the name when first saved, kept through a rename.
    pub id: String,
    /// What the pipeline bar and a failure call it.
    pub name: String,
    /// The program and its arguments, as typed: quotes group words, no shell.
    pub command: String,
    /// Killed after this many seconds.
    pub timeout_secs: u32,
}

/// A command step as Settings sends it: a new one has no id yet, and no
/// timeout is the default.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, ts_rs::TS)]
#[ts(export_to = "app.ts")]
pub struct CommandStepDraft {
    #[serde(default)]
    pub id: Option<String>,
    pub name: String,
    pub command: String,
    #[serde(default)]
    pub timeout_secs: Option<u32>,
}

/// A field a named pipeline is kept for: how its names end, in which files,
/// and the renderer its output is drawn by.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export_to = "app.ts")]
pub struct KeptField {
    /// A file pattern, as a default per pattern has it: `*.xml`.
    pub files: String,
    /// How the value's names end, `/` between them and `@` for an attribute
    /// (`MIME_EMBEDDED/MIME_DATA`), or for JSON `.` and `[]`
    /// (`attachments[].content`). Positions are never part of it.
    pub field: String,
    /// The renderer the output is drawn by: `image`, `pdf`, `xml`, `text`, `hex`.
    pub end: String,
}

/// One named pipeline: steps a default per file pattern names by id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export_to = "app.ts")]
pub struct NamedPipeline {
    /// Made from the name when first saved, kept through a rename.
    pub id: String,
    pub name: String,
    pub steps: Vec<PipeStep>,
    /// The fields it is kept for; none for a pipeline only a file pattern names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub fields: Option<Vec<KeptField>>,
    /// The renderer its output is drawn by (#2983), as the value viewer names
    /// one (`json`, `xml`, `text`, `image`, `pdf`, `hex`) or a file renderer's
    /// id; none for one saved before, drawn as the bytes say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub end: Option<String>,
}

/// A named pipeline as the viewer or Settings sends it: a new one has no id.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, ts_rs::TS)]
#[ts(export_to = "app.ts")]
pub struct NamedPipelineDraft {
    #[serde(default)]
    pub id: Option<String>,
    pub name: String,
    pub steps: Vec<PipeStep>,
    #[serde(default)]
    #[ts(optional)]
    pub fields: Option<Vec<KeptField>>,
    #[serde(default)]
    #[ts(optional)]
    pub end: Option<String>,
}

/// The saved command steps, in the person's order.
///
/// # Errors
///
/// [`Internal`](crate::IpcErrorCode::Internal) if the read fails.
pub async fn command_steps(pool: &PgPool) -> Result<Vec<CommandStep>, IpcError> {
    stored_command_steps(pool).await.map_err(IpcError::internal)
}

/// [`command_steps`] as a read error, for the pipeline over a file.
pub(super) async fn stored_command_steps(pool: &PgPool) -> Result<Vec<CommandStep>, sqlx::Error> {
    Ok(crate::settings::stored_value(pool, STEPS_KEY)
        .await?
        .and_then(|value| serde_json::from_value(value).ok())
        .unwrap_or_default())
}

/// Save the whole list of command steps, checked and trimmed, and answer it
/// as stored.
///
/// # Errors
///
/// [`Invalid`](crate::IpcErrorCode::Invalid) for a step with no name or a
/// command that cannot be run, naming it;
/// [`Internal`](crate::IpcErrorCode::Internal) if the write fails.
pub async fn save_command_steps(
    pool: &PgPool,
    drafts: &[CommandStepDraft],
) -> Result<Vec<CommandStep>, IpcError> {
    let mut out: Vec<CommandStep> = Vec::with_capacity(drafts.len());
    for (index, draft) in drafts.iter().enumerate() {
        let name = draft.name.trim();
        if name.is_empty() {
            return Err(IpcError::invalid(format!(
                "command step {} has no name",
                index + 1
            )));
        }
        let command = crate::settings::checked_command(name, &draft.command)?;
        let taken: Vec<&str> = out.iter().map(|step| step.id.as_str()).collect();
        let id = crate::slug::settled_id(draft.id.as_deref(), name, "step", &taken);
        out.push(CommandStep {
            id,
            name: name.to_owned(),
            command: command.to_owned(),
            timeout_secs: draft
                .timeout_secs
                .unwrap_or(DEFAULT_TIMEOUT_SECS)
                .clamp(1, MAX_TIMEOUT_SECS),
        });
    }
    let value = serde_json::to_value(&out).map_err(IpcError::internal)?;
    write_value(pool, STEPS_KEY, &value).await?;
    Ok(out)
}

/// The named pipelines, in the person's order.
///
/// # Errors
///
/// [`Internal`](crate::IpcErrorCode::Internal) if the read fails.
pub async fn named_pipelines(pool: &PgPool) -> Result<Vec<NamedPipeline>, IpcError> {
    Ok(read_value(pool, PIPELINES_KEY)
        .await?
        .and_then(|value| serde_json::from_value(value).ok())
        .unwrap_or_default())
}

/// Save the whole list of named pipelines and answer it as stored.
///
/// # Errors
///
/// [`Invalid`](crate::IpcErrorCode::Invalid) for a pipeline with no name or
/// no steps, or a name used twice;
/// [`Internal`](crate::IpcErrorCode::Internal) if the write fails.
pub async fn save_named_pipelines(
    pool: &PgPool,
    drafts: &[NamedPipelineDraft],
) -> Result<Vec<NamedPipeline>, IpcError> {
    let out = settled_pipelines(drafts)?;
    let value = serde_json::to_value(&out).map_err(IpcError::internal)?;
    write_value(pool, PIPELINES_KEY, &value).await?;
    Ok(out)
}

/// The drafts checked and trimmed, as [`save_named_pipelines`] stores them.
fn settled_pipelines(drafts: &[NamedPipelineDraft]) -> Result<Vec<NamedPipeline>, IpcError> {
    let mut out: Vec<NamedPipeline> = Vec::with_capacity(drafts.len());
    for (index, draft) in drafts.iter().enumerate() {
        let name = draft.name.trim();
        if name.is_empty() {
            return Err(IpcError::invalid(format!(
                "pipeline {} has no name",
                index + 1
            )));
        }
        let fields: Vec<KeptField> = draft
            .fields
            .iter()
            .flatten()
            .filter(|kept| !kept.field.trim().is_empty() && !kept.files.trim().is_empty())
            .map(|kept| KeptField {
                files: kept.files.trim().to_owned(),
                field: kept.field.trim().to_owned(),
                end: kept.end.trim().to_owned(),
            })
            .collect();
        let end = draft
            .end
            .as_deref()
            .map(str::trim)
            .filter(|end| !end.is_empty())
            .map(str::to_owned);
        // A chain kept for a field may be no step at all: an XML string is drawn by the XML view as it is. So may one
        // saved by its name with a renderer (#2983): *JSON view* alone opens a value as JSON.
        if draft.steps.is_empty() && fields.is_empty() && end.is_none() {
            return Err(IpcError::invalid(format!("{name} has no steps")));
        }
        if out
            .iter()
            .any(|pipeline| pipeline.name.to_lowercase() == name.to_lowercase())
        {
            return Err(IpcError::invalid(format!(
                "there is a pipeline called {name} already"
            )));
        }
        let taken: Vec<&str> = out.iter().map(|pipeline| pipeline.id.as_str()).collect();
        let id = crate::slug::settled_id(draft.id.as_deref(), name, "pipeline", &taken);
        out.push(NamedPipeline {
            id,
            name: name.to_owned(),
            steps: draft.steps.clone(),
            fields: if fields.is_empty() {
                None
            } else {
                Some(fields)
            },
            end,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(name: &str, steps: Vec<PipeStep>, end: Option<&str>) -> NamedPipelineDraft {
        NamedPipelineDraft {
            id: None,
            name: name.to_owned(),
            steps,
            fields: None,
            end: end.map(str::to_owned),
        }
    }

    #[test]
    fn a_pipeline_saved_by_its_name_keeps_the_renderer_it_ends_in() {
        let out = settled_pipelines(&[draft(
            " Decode payload ",
            vec![PipeStep::Base64Decode],
            Some(" json "),
        )])
        .expect("saved");
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].name, "Decode payload");
        assert_eq!(out[0].id, "decode-payload");
        assert_eq!(out[0].end.as_deref(), Some("json"));
        assert_eq!(out[0].fields, None);
    }

    #[test]
    fn a_renderer_alone_is_a_pipeline_but_nothing_at_all_is_not() {
        let out = settled_pipelines(&[draft("As JSON", vec![], Some("json"))]).expect("saved");
        assert_eq!(out[0].end.as_deref(), Some("json"));
        let empty = settled_pipelines(&[draft("Nothing", vec![], Some("  "))]);
        assert!(empty.is_err(), "{empty:?}");
    }

    #[test]
    fn one_saved_before_reads_with_no_renderer_and_is_stored_without_one() {
        let stored =
            serde_json::json!([{ "id": "p", "name": "P", "steps": [{ "step": "base64_decode" }] }]);
        let read: Vec<NamedPipeline> = serde_json::from_value(stored).expect("reads");
        assert_eq!(read[0].end, None);
        let written = serde_json::to_value(&read).expect("writes");
        assert!(written[0].get("end").is_none(), "{written}");
    }
}
