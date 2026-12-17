//! **Settings › Search** (the everything-search decisions, 2026-11-20, D13):
//! what *Everything* matches beyond names and keys, a box each, kept in
//! `knobas.setting` under [`EVERYTHING_KEY`] as one JSON object.
//!
//! A box filters what the next key matches and changes nothing kept: the
//! mirror syncs and indexes as before, so setting a box again is instant.
//! *Titles* matches names and keys whatever is set here. A key the object
//! lacks reads as on ([`knobas_search::EverythingMatches`]'s `serde`
//! default), and so does an object an older or a broken knobas wrote.

use knobas_search::EverythingMatches;
use sqlx::PgPool;

use crate::IpcError;

/// The `knobas.setting` key of what *Everything* matches.
pub const EVERYTHING_KEY: &str = "search.everything";

/// What Settings › Search draws: the boxes, and beside each how much of the
/// mirror it covers.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[ts(export_to = "search.ts")]
pub struct SearchSettings {
    /// The boxes.
    pub everything: EverythingMatches,
    /// The tickets whose description and comments the first box covers.
    pub tickets: u32,
    /// The pull requests the second covers.
    pub pull_requests: u32,
    /// The Docs pages the third covers.
    pub pages: u32,
    /// The pipelines whose last finished run's log the fourth covers.
    pub pipelines: u32,
    /// The files the index holds, found by their names.
    pub files: u32,
    /// The files whose text it holds.
    pub text_files: u32,
    /// *Keep at most*: the file text kept on this computer, in MB; `0` is
    /// *None* (`knobas_sync::code_files::FILES_KEPT_KEY`).
    pub kept_mb: u32,
    /// The file text kept now, in bytes.
    #[ts(type = "number")]
    pub text_bytes: u64,
    /// The mirrored repositories whose files stand at their head.
    pub repositories_read: u32,
    /// The mirrored repositories.
    pub repositories: u32,
    /// The files whose text is not read, by rule (`LeftOut::word`), over
    /// every repository.
    pub left_out: std::collections::BTreeMap<String, u32>,
    /// Each configured source whose adapter keeps kinds out of search
    /// (#3051, `KindInfo::searchable`), by its name; none for a source that
    /// keeps every kind in.
    pub kept_out: Vec<KeptOut>,
}

/// A source and the kinds its adapter keeps out of search (#3050, #3051):
/// their items are mirrored and opened as any other, and never found.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[ts(export_to = "search.ts")]
pub struct KeptOut {
    /// The source's display name.
    pub source: String,
    /// The kinds' plural labels, in the adapter's order.
    pub kinds: Vec<String>,
}

/// What every command's searcher is built with, in one read of
/// `knobas.setting` by its key: whether notes are shown (#940), and what
/// *Everything* matches (D13).
///
/// # Errors
///
/// [`Internal`](crate::IpcErrorCode::Internal) if the read fails.
pub async fn for_searcher(pool: &PgPool) -> Result<(bool, EverythingMatches), IpcError> {
    let rows: Vec<(String, serde_json::Value)> =
        sqlx::query_as("select key, value from knobas.setting where key = any($1)")
            .bind([crate::capture::SHOWN_KEY, EVERYTHING_KEY])
            .fetch_all(pool)
            .await
            .map_err(IpcError::internal)?;
    let mut shown = false;
    let mut matches = EverythingMatches::default();
    for (key, value) in rows {
        if key == crate::capture::SHOWN_KEY {
            // `capture::shown`'s rule: the string `true`, and nothing else.
            shown = value.as_str() == Some("true");
        } else {
            matches = read(value);
        }
    }
    Ok((shown, matches))
}

/// A stored object as the boxes; one that does not read as them is every box
/// on, the miss direction a person can see and fix on the page.
fn read(value: serde_json::Value) -> EverythingMatches {
    serde_json::from_value(value).unwrap_or_default()
}

/// The boxes as stored, every one on until set.
///
/// # Errors
///
/// [`Internal`](crate::IpcErrorCode::Internal) if the read fails.
pub async fn everything(pool: &PgPool) -> Result<EverythingMatches, IpcError> {
    Ok(crate::settings::read_value(pool, EVERYTHING_KEY)
        .await?
        .map(read)
        .unwrap_or_default())
}

/// Store the boxes.
///
/// # Errors
///
/// [`Internal`](crate::IpcErrorCode::Internal) if the write fails.
pub async fn set_everything(pool: &PgPool, matches: EverythingMatches) -> Result<(), IpcError> {
    let value = serde_json::to_value(matches).map_err(IpcError::internal)?;
    crate::settings::write_value(pool, EVERYTHING_KEY, &value).await
}

/// The page's answer: the boxes, and the mirror's live tickets, pull
/// requests and pages and its stored run logs, counted in one statement;
/// and the kinds each configured source keeps out of search, which
/// `templates`, the adapters' declarations, say.
///
/// # Errors
///
/// [`Internal`](crate::IpcErrorCode::Internal) if a read fails.
pub async fn settings(
    pool: &PgPool,
    templates: &[knobas_source::SourceDescriptor],
) -> Result<SearchSettings, IpcError> {
    let everything = everything(pool).await?;
    let (tickets, pull_requests, pages, pipelines): (i64, i64, i64, i64) =
        sqlx::query_as(COUNTS_SQL)
            .fetch_one(pool)
            .await
            .map_err(IpcError::internal)?;
    let (files, text_files, text_bytes, read, repositories, left_out): (
        i64,
        i64,
        i64,
        i64,
        i64,
        serde_json::Value,
    ) = sqlx::query_as(FILES_SQL)
        .fetch_one(pool)
        .await
        .map_err(IpcError::internal)?;
    let kept = knobas_sync::code_files::kept_bytes(pool)
        .await
        .map_err(IpcError::internal)?;
    let count = |n: i64| u32::try_from(n).unwrap_or(u32::MAX);
    let left_out = left_out
        .as_object()
        .map(|by| {
            by.iter()
                .map(|(word, n)| {
                    (
                        word.clone(),
                        n.as_u64().and_then(|n| u32::try_from(n).ok()).unwrap_or(0),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(SearchSettings {
        everything,
        tickets: count(tickets),
        pull_requests: count(pull_requests),
        pages: count(pages),
        pipelines: count(pipelines),
        files: count(files),
        text_files: count(text_files),
        kept_mb: u32::try_from(kept >> 20).unwrap_or(u32::MAX),
        text_bytes: u64::try_from(text_bytes).unwrap_or(0),
        repositories_read: count(read),
        repositories: count(repositories),
        left_out,
        kept_out: kept_out(pool, templates).await?,
    })
}

/// Each configured source whose adapter, among `templates`, declares kinds
/// not searchable, with those kinds' plural labels: in the order of the
/// sources' names. A source of an adapter this knobas does not have keeps
/// nothing out it can name.
async fn kept_out(
    pool: &PgPool,
    templates: &[knobas_source::SourceDescriptor],
) -> Result<Vec<KeptOut>, IpcError> {
    let sources: Vec<(String, String)> = sqlx::query_as(
        "select display_name, kind from knobas.source_config order by display_name, id",
    )
    .fetch_all(pool)
    .await
    .map_err(IpcError::internal)?;
    Ok(sources
        .into_iter()
        .filter_map(|(source, adapter)| {
            let kinds: Vec<String> = templates
                .iter()
                .find(|template| template.adapter_kind == adapter)?
                .entity_kinds
                .iter()
                .filter(|kind| !kind.searchable)
                .map(|kind| kind.plural.clone())
                .collect();
            (!kinds.is_empty()).then_some(KeptOut { source, kinds })
        })
        .collect())
}

/// What the files half of the page says (D13): the index's files and text,
/// the repositories read of the mirror's, and the files left out by rule.
/// Read when Settings › Search opens, never on a key.
pub const FILES_SQL: &str = "\
select coalesce(sum(files), 0)::bigint,
       coalesce(sum(text_files), 0)::bigint,
       coalesce(sum(text_bytes), 0)::bigint,
       count(*) filter (where commit_sha is not null),
       (select count(*) from sync.item i
          join knobas.entity e on e.id = i.entity_id and e.deleted_at is null
         where i.kind = 'repo'),
       coalesce((select jsonb_object_agg(word, n)
                   from (select l.key as word, sum(l.value::bigint) as n
                           from sync.code_repo r, jsonb_each_text(r.left_out) l
                          group by l.key) w), '{}'::jsonb)
  from sync.code_repo";

/// Store *Keep at most* (D13), `mb` of file text, `0` for *None*. Lowering
/// it changes nothing at once: the next pass rewrites the largest
/// repositories with names only until what is kept fits. Raising it reads
/// again the repositories the bound left with names only.
///
/// # Errors
///
/// [`Internal`](crate::IpcErrorCode::Internal) if the write fails.
pub async fn set_files_kept(pool: &PgPool, mb: u32) -> Result<(), IpcError> {
    let before = knobas_sync::code_files::kept_bytes(pool)
        .await
        .map_err(IpcError::internal)?;
    crate::settings::write(
        pool,
        knobas_sync::code_files::FILES_KEPT_KEY,
        Some(&mb.to_string()),
    )
    .await?;
    if (u64::from(mb) << 20) > before {
        sqlx::query(
            "with again as (
               update sync.code_repo set commit_sha = null where left_out ? 'bound' returning repository_id
             )
             delete from sync.code_file where repository_id in (select repository_id from again)",
        )
        .execute(pool)
        .await
        .map_err(IpcError::internal)?;
    }
    Ok(())
}

/// *Read every repository again* (D13): every repository's documents owed a
/// removal and every row read whole by the next pass.
///
/// # Errors
///
/// [`Internal`](crate::IpcErrorCode::Internal) if the write fails.
pub async fn reread_files(pool: &PgPool) -> Result<(), IpcError> {
    let mut tx = pool.begin().await.map_err(IpcError::internal)?;
    sqlx::query(
        "insert into sync.code_gone (no) select no from sync.code_repo on conflict do nothing",
    )
    .execute(&mut *tx)
    .await
    .map_err(IpcError::internal)?;
    sqlx::query("delete from sync.code_file")
        .execute(&mut *tx)
        .await
        .map_err(IpcError::internal)?;
    sqlx::query(
        "update sync.code_repo
            set commit_sha = null, files = 0, text_files = 0, text_bytes = 0, left_out = '{}'",
    )
    .execute(&mut *tx)
    .await
    .map_err(IpcError::internal)?;
    tx.commit().await.map_err(IpcError::internal)
}

/// What each box covers: the mirror's live rows of the three kinds, and its
/// stored run logs. Read when Settings › Search opens, never on a key.
pub const COUNTS_SQL: &str = "\
select count(*) filter (where i.kind = 'ticket'),
       count(*) filter (where i.kind = 'pr'),
       count(*) filter (where i.kind = 'page'),
       (select count(*) from sync.pipeline_log)
  from sync.item i
  join knobas.entity e on e.id = i.entity_id and e.deleted_at is null
 where i.kind in ('ticket', 'pr', 'page')";
