//! A section of *Files* drawn from the tree the sync stored for its branch
//! (the stored-trees pass of PR #2479, 2026-11-14; migration `0085`,
//! ADR-0041 and ADR-0042 as amended that day).
//!
//! The adapter names what the section reads (`Source::tree_ask`): a branch,
//! the commit the section's id names, and a directory or every file. The
//! branch's stored row is drawn only where it stands at that commit, or,
//! where the section names none, at the commit the mirror holds for the
//! branch: a row behind the mirror is never drawn as current. The levels the
//! place needs are read by their shas (a directory's way down from the
//! root, or all of them for *Go to file*), and the adapter draws the section
//! from them as its own read at the same commit draws it
//! (`Source::tree_view`).

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use knobas_source::Source;
use knobas_source::tree::{StoredTree, TreeItem, TreePlace};
use knobas_source::view::SourceView;
use sqlx::PgPool;

/// What the store answers for a section.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Stored {
    /// The section drawn from the stored tree, and when the sync last
    /// confirmed the branch's head (what the held line says it is from).
    Drawn(SourceView, DateTime<Utc>),
    /// The branch's tree is past the cap: nothing is stored, and the section
    /// is the source's read. Its entries, at least.
    TooLarge(u64),
}

/// The branch's stored row, the mirror's head of the branch, when the sync
/// last saw it, and the repository's page.
#[derive(sqlx::FromRow)]
struct Row {
    source_id: String,
    commit_sha: String,
    root: Option<Vec<u8>>,
    entries: i64,
    synced_at: DateTime<Utc>,
    tip: Option<String>,
    repository_url: Option<String>,
}

/// `section` of `entity`'s view as the store holds it for `source`, or
/// `None` where it holds nothing for it (the adapter stores no tree, the
/// section is no tree's, the branch was not read yet or moved since).
pub(crate) async fn stored(
    pool: &PgPool,
    source: &dyn Source,
    entity: &str,
    section: Option<&str>,
) -> Option<Stored> {
    let shape = source.tree_shape()?;
    let payload: serde_json::Value =
        sqlx::query_scalar("select payload from sync.item where entity_id = $1")
            .bind(entity)
            .fetch_optional(pool)
            .await
            .ok()??;
    let ask = source.tree_ask(entity, section, &payload)?;
    let commit_path: Vec<String> = shape
        .branch_commit
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
    let row: Row = sqlx::query_as(
        "select bt.source_id, bt.commit_sha, bt.root, bt.entries, i.synced_at,
                i.payload #>> $2::text[] as tip, r.web_url as repository_url
           from sync.branch_tree bt
           join sync.item i on i.entity_id = bt.entity_id
           left join sync.item r on r.entity_id = bt.repository_id
          where bt.entity_id = $1",
    )
    .bind(&ask.branch)
    .bind(&commit_path)
    .fetch_optional(pool)
    .await
    .ok()??;
    let at = ask.commit.as_deref().or(row.tip.as_deref())?;
    if at != row.commit_sha {
        return None;
    }
    let Some(root) = row.root else {
        return Some(Stored::TooLarge(u64::try_from(row.entries).unwrap_or(0)));
    };
    let mut blobs = HashMap::new();
    let levels = match &ask.place {
        TreePlace::Dir(dir) => way_down(pool, &row.source_id, &root, dir).await?,
        TreePlace::Every => every_level(pool, &row.source_id, &root).await?,
        // A file: the levels down to its folder, and its bytes where the
        // store holds them (a default branch's README, `0090`); none, and
        // the section is the source's read.
        TreePlace::File(path) => {
            let (dir, name) = path.rsplit_once('/').unwrap_or(("", path.as_str()));
            let levels = way_down(pool, &row.source_id, &root, dir).await?;
            let tree = StoredTree {
                commit: String::new(),
                root: hex(&root),
                levels,
                repository_url: None,
                blobs: HashMap::new(),
            };
            let sha = tree
                .dir(dir)?
                .iter()
                .find(|item| item.name == name)?
                .sha
                .clone();
            let bytes: Vec<u8> = sqlx::query_scalar(
                "select bytes from sync.git_blob where source_id = $1 and sha = $2",
            )
            .bind(&row.source_id)
            .bind(unhex(&sha))
            .fetch_optional(pool)
            .await
            .ok()??;
            blobs.insert(sha, bytes);
            tree.levels
        }
    };
    let tree = StoredTree {
        commit: row.commit_sha,
        root: hex(&root),
        levels,
        repository_url: row.repository_url,
        blobs,
    };
    let view = source.tree_view(entity, section, &payload, &tree)?;
    Some(Stored::Drawn(view, row.synced_at))
}

/// The commit the mirror holds at the head of the branch `section` of
/// `entity`'s view reads (the forge-rounds pass, 2026-11-15), with the
/// entity's record and when the sync last saw that head: what
/// [`at_mirror_tip`] reads at, and what a held read of the section is
/// weighed against (#2695). `None` where the adapter reads no section so
/// (`Source::tip_branch`) or the mirror holds no tip for the branch.
pub(crate) async fn mirror_tip(
    pool: &PgPool,
    source: &dyn Source,
    entity: &str,
    section: Option<&str>,
) -> Option<MirrorTip> {
    let shape = source.tree_shape()?;
    let payload: serde_json::Value =
        sqlx::query_scalar("select payload from sync.live_item where entity_id = $1")
            .bind(entity)
            .fetch_optional(pool)
            .await
            .ok()??;
    let branch = source.tip_branch(entity, section, &payload)?;
    let commit_path: Vec<String> = shape
        .branch_commit
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
    let (tip, synced_at): (Option<String>, DateTime<Utc>) = sqlx::query_as(
        "select payload #>> $2::text[], synced_at from sync.live_item where entity_id = $1",
    )
    .bind(&branch)
    .bind(&commit_path)
    .fetch_optional(pool)
    .await
    .ok()??;
    Some(MirrorTip {
        payload,
        tip: tip?,
        synced_at,
    })
}

/// The commit the mirror holds at a branch's head, for one section
/// ([`mirror_tip`]).
pub(crate) struct MirrorTip {
    /// The asked entity's mirror record.
    payload: serde_json::Value,
    /// The commit at the branch's head.
    tip: String,
    /// When the sync last saw that head.
    pub(crate) synced_at: DateTime<Utc>,
}

/// `section` of `entity`'s view read at `tip`, the commit the mirror holds
/// at the head of the branch it reads, and when the sync last saw that head:
/// a folder or a file by its path, which the source otherwise reads only
/// after asking it for the repository and the branch's tip, two rounds of a
/// forge before the place's own. `None` where the read fails or the source
/// does not read the section so: the page then waits for the source's own
/// read, as before.
pub(crate) async fn at_mirror_tip(
    source: &dyn Source,
    entity: &str,
    section: Option<&str>,
    tip: &MirrorTip,
) -> Option<(SourceView, DateTime<Utc>)> {
    let view = source
        .view_at_tip(entity, section, &tip.payload, &tip.tip)
        .await
        .ok()??;
    Some((view, tip.synced_at))
}

/// One stored level as the database holds it.
type LevelRow = (Vec<u8>, Vec<String>, Vec<i32>, Vec<i64>, Vec<Vec<u8>>);

fn level_of((_, names, modes, sizes, shas): LevelRow) -> Vec<TreeItem> {
    names
        .into_iter()
        .zip(modes)
        .zip(sizes)
        .zip(shas)
        .map(|(((name, mode), size), sha)| TreeItem {
            name,
            mode: u32::try_from(mode).unwrap_or(0),
            size: u64::try_from(size).unwrap_or(0),
            sha: hex(&sha),
        })
        .collect()
}

/// The levels from the root down to `dir`, one read a level.
async fn way_down(
    pool: &PgPool,
    source_id: &str,
    root: &[u8],
    dir: &str,
) -> Option<HashMap<String, Vec<TreeItem>>> {
    let mut levels = HashMap::new();
    let mut sha = root.to_vec();
    let mut parts = dir.split('/').filter(|part| !part.is_empty());
    loop {
        let row: LevelRow = sqlx::query_as(
            "select sha, names, modes, sizes, shas from sync.git_tree
              where source_id = $1 and sha = $2",
        )
        .bind(source_id)
        .bind(&sha)
        .fetch_optional(pool)
        .await
        .ok()??;
        let level = level_of(row);
        let next = match parts.next() {
            None => None,
            Some(part) => Some(
                level
                    .iter()
                    .find(|item| item.name == part && item.is_tree())
                    .map(|item| unhex(&item.sha))?,
            ),
        };
        levels.insert(hex(&sha), level);
        match next {
            None => return Some(levels),
            Some(below) => sha = below,
        }
    }
}

/// Every level the root reaches, in one read.
async fn every_level(
    pool: &PgPool,
    source_id: &str,
    root: &[u8],
) -> Option<HashMap<String, Vec<TreeItem>>> {
    let rows: Vec<LevelRow> = sqlx::query_as(
        "with recursive reached(sha) as (
           select $2::bytea
           union
           select u.sha
             from reached r
             join sync.git_tree t on t.source_id = $1 and t.sha = r.sha
             cross join lateral unnest(t.shas, t.modes) as u(sha, mode)
            where u.mode = 16384
         )
         select t.sha, t.names, t.modes, t.sizes, t.shas
           from reached r
           join sync.git_tree t on t.source_id = $1 and t.sha = r.sha",
    )
    .bind(source_id)
    .bind(root)
    .fetch_all(pool)
    .await
    .ok()?;
    Some(
        rows.into_iter()
            .map(|row| (hex(&row.0), level_of(row)))
            .collect(),
    )
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut out, b| {
            let _ = write!(out, "{b:02x}");
            out
        })
}

fn unhex(sha: &str) -> Vec<u8> {
    let bytes = sha.as_bytes();
    if !bytes.len().is_multiple_of(2) || !bytes.iter().all(u8::is_ascii_hexdigit) {
        return bytes.to_vec();
    }
    bytes
        .chunks(2)
        .map(|pair| {
            let digit = |b: u8| (b as char).to_digit(16).unwrap_or(0) as u8;
            digit(pair[0]) << 4 | digit(pair[1])
        })
        .collect()
}
