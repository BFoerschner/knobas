//! A mirror sample written into a source's mirror (#2930): `--mirror-sample <id>
//! <dir>`, the way `just orchestra-demo` fills its Orchestra source from the
//! sample the Orchestra adapter ships (`testenv/orchestra-sample.sh`).
//!
//! **A run of the source, from files.** Each `*.jsonl` file of the folder
//! holds one item a line, in knobas' item form: `entity`, the adapter's key
//! with no source id before it, then `kind`, `title`, `body_text`, `author`,
//! `updated_at`, `payload` and `web_url`. They go through
//! [`knobas_sync::run_once`] as a source's run would emit them, under the
//! descriptor the registry holds for the source's adapter: an installed
//! adapter's is its component's. So kinds, state chips, parents and expiry
//! are the adapter's declaration, and nothing here knows a kind or a field.
//!
//! **Demo data, never a witness.** It reaches the demo profile only (P13,
//! [`super::run`]), and it certifies no behaviour of the adapter or of the
//! system it reads (ADR-0013): it shows lengths, nesting and volume. The
//! source keeps no server, so every read its adapter makes of one fails.
//!
//! The whole folder is read before anything is written: a line that does not
//! read refuses the sample, naming its file and line, and writes nothing.

use std::path::{Path, PathBuf};

use async_trait::async_trait;
use knobas_source::{
    ConnectionInfo, Cursor, Sink, Source, SourceDescriptor, SourceError, SyncItem, WriteOp,
    WriteReceipt,
};
use knobas_sync::SyncReport;
use knobas_sync::scheduler::AdapterRegistry;
use sqlx::PgPool;

/// One line of a sample file, as the sample writes it.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Line {
    entity: String,
    kind: String,
    title: String,
    body_text: String,
    author: Option<String>,
    updated_at: Option<chrono::DateTime<chrono::Utc>>,
    payload: serde_json::Value,
    web_url: Option<String>,
}

/// Fill the mirror of the source `id` with the sample in `dir`, as one
/// cursor-less run of it.
///
/// # Errors
/// A sentence naming what refused it: no such source, an adapter the
/// registry does not hold, a folder with no `.jsonl` file, a line that does
/// not read (its file and line), or the run's own failure.
pub async fn load_mirror_sample(
    pool: &PgPool,
    registry: &dyn AdapterRegistry,
    id: &str,
    dir: &Path,
) -> Result<SyncReport, String> {
    let row = knobas_sync::config::get(pool, id)
        .await
        .map_err(|e| format!("reading source {id:?}: {e}"))?
        .ok_or_else(|| format!("no source {id:?}: add it before loading a sample into it"))?;
    let mut descriptor = registry
        .descriptors()
        .into_iter()
        .find(|template| template.adapter_kind == row.adapter_kind)
        .ok_or_else(|| {
            format!(
                "source {id:?} is of the adapter {:?}, which is not installed",
                row.adapter_kind
            )
        })?;
    descriptor.id = id.to_owned();
    let items = read_dir(id, dir)?;
    let sample = MirrorSample { descriptor, items };
    knobas_sync::run_once(pool, &sample, None)
        .await
        .map_err(|e| format!("writing the sample into {id:?}: {e}"))
}

/// Every item of the `*.jsonl` files in `dir`, by file name and then line,
/// each under the source `id`.
fn read_dir(id: &str, dir: &Path) -> Result<Vec<SyncItem>, String> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|path| path.extension().is_some_and(|ext| ext == "jsonl"))
        .collect();
    if files.is_empty() {
        return Err(format!("{}: no .jsonl file to load", dir.display()));
    }
    files.sort();
    let mut items = Vec::new();
    for file in files {
        let text =
            std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        for (at, line) in text.lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let line: Line = serde_json::from_str(line)
                .map_err(|e| format!("{}:{}: {e}", file.display(), at + 1))?;
            items.push(SyncItem {
                entity: knobas_core::entity::EntityRef::new(id, &line.entity),
                kind: line.kind,
                title: line.title,
                body_text: line.body_text,
                author: line.author,
                updated_at: line.updated_at,
                payload: line.payload,
                web_url: line.web_url,
                deleted: false,
            });
        }
    }
    Ok(items)
}

/// The sample as a source: the adapter's descriptor, and a run that emits
/// the sample's items. It writes nothing and reaches nothing.
struct MirrorSample {
    descriptor: SourceDescriptor,
    items: Vec<SyncItem>,
}

#[async_trait]
impl Source for MirrorSample {
    fn descriptor(&self) -> SourceDescriptor {
        self.descriptor.clone()
    }

    async fn test_connection(&self) -> Result<ConnectionInfo, SourceError> {
        Ok(ConnectionInfo::default())
    }

    /// Every item, then the cursor it was handed back, or none: the next run
    /// is the adapter's own, which reads from the top.
    async fn sync(
        &self,
        cursor: Option<Cursor>,
        sink: &mut (dyn Sink + Send),
    ) -> Result<Cursor, SourceError> {
        for item in &self.items {
            sink.item(item.clone()).await?;
        }
        Ok(cursor.unwrap_or_default())
    }

    async fn write(&self, _op: WriteOp) -> Result<WriteReceipt, SourceError> {
        Err(SourceError::protocol("a sample writes nothing"))
    }

    async fn view(
        &self,
        _entity: &str,
        _section: Option<&str>,
    ) -> Result<Option<knobas_source::view::SourceView>, SourceError> {
        Ok(None)
    }

    async fn reachable_transitions(&self, _entity: &str) -> Result<Vec<String>, SourceError> {
        Ok(Vec::new())
    }
}
