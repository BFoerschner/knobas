//! Flat result rows into the launcher's groups, in an order that does not move.
//!
//! The query builder returns one flat row set: a header row per matching kind
//! carrying its true count, outer-joined to the page's detail rows. Folding
//! that into [`ResultGroup`]s is the only place the two halves meet, and it is
//! deliberately *not* in the SQL -- a kind with a count and no hits is a
//! perfectly ordinary row down there, and turning it into "a group with no
//! hits" is a display decision.

use chrono::{DateTime, Utc};

use crate::saturating_u32;
use crate::snippet;
use crate::types::{EntityRow, ResultGroup, SearchHit};
use crate::vocab::KindCatalog;

/// The order groups appear in, regardless of what ranked highest.
///
/// A launcher whose sections reshuffle per keystroke cannot be used by muscle
/// memory, so the order is fixed (spec §4 "results grouped by type") and taken
/// from the round-3 mockup, with one rule over it: **a parent kind always comes
/// before its child kinds** (ADR-0018, #593). So `repo` sits above the `pr`,
/// `commit` and `branch` it holds, `build_config` above `build`, and `asset`
/// above `route` -- the thing you navigate *to* above the things you scroll
/// *through*. Kinds not named here -- a source knobas has never seen -- sort
/// after it, alphabetically, so a new adapter's items appear in a stable place
/// without an entry being added anywhere (spec §3a).
pub(crate) const GROUP_ORDER: &[&str] = &[
    "view",
    "set",
    "ticket",
    "asset",
    "repo",
    "pr",
    "pipeline",
    "build_config",
    "build",
    "page",
    "note",
    "commit",
    "branch",
    "route",
    "monitor",
    "list",
];

/// One row of the generated statement, exactly as it is projected.
///
/// **Every column but the group and its count is `Option`**, and that is not
/// defensiveness: `totals left join detail` is what makes a kind the global
/// limit cut still report a true total, and such a row carries nulls for every
/// display column. A non-optional `rank: f32` here panics at runtime on the
/// *normal* case, not on an edge one.
///
/// Names the ten columns it reads and no more. `sync.live_item` carries a
/// `tsvector`; `select *` into a `FromRow` struct panics at runtime
/// (interfaces §1).
#[derive(Debug, sqlx::FromRow)]
pub struct RawHit {
    group_kind: String,
    kind_total: i64,
    entity_id: Option<String>,
    source_id: Option<String>,
    title: Option<String>,
    updated_at: Option<DateTime<Utc>>,
    synced_at: Option<DateTime<Utc>>,
    /// Where the row sits inside its source, joined by the statement (#284,
    /// #596). Null for a group header, and null for every record whose kind
    /// declares no parent or whose declared parent misses -- two absences that
    /// mean the same thing to a reader.
    path: Option<String>,
    /// The row's state chip (#666), `declared_state!`'s `jsonb`. Null for a
    /// group header, a kind that declares no state, and a corpus knobas owns.
    state: Option<sqlx::types::Json<knobas_core::payload::StateChip>>,
    /// The key cell (#2452). Null for a group header and a corpus knobas owns.
    cell: Option<String>,
    rank: Option<f32>,
    snippet: Option<String>,
    /// The text the excerpts are read from (#2431): null but under
    /// *Everything* with words.
    excerpt_text: Option<String>,
    /// The number of `excerpt_text`'s first line when it is a run log.
    excerpt_line: Option<i64>,
    /// The matched letters of the title (D9 of the fuzzy-search decisions):
    /// pairs of start and end in UTF-16 code units, set by [`mark`] after
    /// the picker's names joined the page, never read from a statement.
    #[sqlx(skip)]
    marks: Vec<u32>,
    /// What the files found of the row's repository (the everything-search
    /// decisions, 2026-11-20, D9 and D10): its counts and the excerpt of the
    /// file it is shown by. Set after the statements, never read from one.
    #[sqlx(skip)]
    pub(crate) in_files: Option<InFiles>,
}

/// A repository the files found ([`RawHit::in_files`]).
#[derive(Debug, Clone)]
pub(crate) struct InFiles {
    pub(crate) found: crate::types::FilesFound,
    /// The file it is shown by, as its first excerpt.
    pub(crate) excerpt: crate::types::Excerpt,
}

/// Whether a names answer is **few**: it fills no kind (`per_group` rows of
/// one) and not the page (`limit` rows in all). Where two or three typed
/// characters name so little under *Everything*, the text is asked as well
/// ([`filled`]); names that fill a kind are the answer by themselves.
#[must_use]
pub(crate) fn few(names: &[RawHit], per_group: u32, limit: u32) -> bool {
    let mut of_kind: std::collections::HashMap<&str, u32> = std::collections::HashMap::new();
    let mut all = 0_u32;
    for row in names.iter().filter(|row| row.is_hit()) {
        let held = of_kind.entry(row.group_kind.as_str()).or_default();
        *held += 1;
        all += 1;
        if *held >= per_group {
            return false;
        }
    }
    all < limit
}

/// The page two or three typed characters are answered with where the names
/// are few (the two-letters pass, 2026-11-16;
/// `docs/decisions/2026-11-16-two-letters-by-names-and-keys-wait-for-their-answer.md`):
/// `names`, every row of them where it stood, and in the room they leave the
/// rows `text` found, the answer the words' ranking gives the same
/// characters.
///
/// * **A name is never displaced.** `names` holds fewer rows than `limit`,
///   so every one is on the page, first in its kind and in its own order.
/// * **A row is on the page once.** One `text` found that `names` holds is
///   the name.
/// * **A kind holds `per_group` rows at most**, its names and what follows
///   them.
/// * **The room is dealt a row a kind at a time**, as the names' page is: a
///   kind's rows of `text` count on from its names, so a kind that has no
///   row yet takes its first before another takes its fourth. Within a
///   round the higher rank first, then the newer, then the id.
/// * **A kind's total is the rows the page holds of it**, as a names answer
///   counts: no kind is a header alone.
///
/// The rows come back names first, then `text`'s in the order they arrived,
/// which is by kind and then as ranked, so [`group`] draws a kind's names
/// above what the text added.
#[must_use]
pub(crate) fn filled(
    names: Vec<RawHit>,
    text: Vec<RawHit>,
    per_group: u32,
    limit: u32,
) -> Vec<RawHit> {
    use std::cmp::Ordering;
    use std::collections::{HashMap, HashSet};

    let per_group = usize::try_from(per_group).unwrap_or(usize::MAX);
    let limit = usize::try_from(limit).unwrap_or(usize::MAX);
    let mut page: Vec<RawHit> = names.into_iter().filter(RawHit::is_hit).collect();
    let mut held: HashSet<(String, String)> = HashSet::new();
    let mut of_kind: HashMap<String, usize> = HashMap::new();
    for row in &page {
        held.insert((
            row.group_kind.clone(),
            row.entity_id.clone().unwrap_or_default(),
        ));
        *of_kind.entry(row.group_kind.clone()).or_default() += 1;
    }

    // Each row of the text that could join, with the place it would take in
    // its kind.
    let mut offered: Vec<(usize, usize)> = Vec::new();
    let mut next = of_kind.clone();
    for (index, row) in text.iter().enumerate() {
        let Some(id) = row.entity_id.as_ref().filter(|_| row.is_hit()) else {
            continue;
        };
        if held.contains(&(row.group_kind.clone(), id.clone())) {
            continue;
        }
        let place = next.entry(row.group_kind.clone()).or_default();
        if *place >= per_group {
            continue;
        }
        *place += 1;
        offered.push((*place, index));
    }
    // A row a kind at a time, the best of a round first.
    let best_first = |a: &RawHit, b: &RawHit| {
        b.rank
            .partial_cmp(&a.rank)
            .unwrap_or(Ordering::Equal)
            .then_with(|| match (a.updated_at, b.updated_at) {
                (Some(a), Some(b)) => b.cmp(&a),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => Ordering::Equal,
            })
            .then_with(|| a.entity_id.cmp(&b.entity_id))
    };
    offered.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| best_first(&text[a.1], &text[b.1]))
    });
    offered.truncate(limit.saturating_sub(page.len()));
    let taken: HashSet<usize> = offered.into_iter().map(|(_, index)| index).collect();
    for (index, row) in text.into_iter().enumerate() {
        if taken.contains(&index) {
            *of_kind.entry(row.group_kind.clone()).or_default() += 1;
            page.push(row);
        }
    }
    for row in &mut page {
        row.kind_total = i64::try_from(of_kind[&row.group_kind]).unwrap_or(i64::MAX);
    }
    page
}

impl RawHit {
    /// Whether the row is a hit and not the header of a kind the page cut:
    /// the two columns [`hit`] asks for.
    pub(crate) fn is_hit(&self) -> bool {
        self.entity_id.is_some() && self.synced_at.is_some()
    }

    /// The header of a kind no row of which is on the page.
    fn header(kind: &str, total: i64) -> Self {
        Self {
            group_kind: kind.to_owned(),
            kind_total: total,
            entity_id: None,
            source_id: None,
            title: None,
            updated_at: None,
            synced_at: None,
            path: None,
            state: None,
            cell: None,
            rank: None,
            snippet: None,
            excerpt_text: None,
            excerpt_line: None,
            marks: Vec::new(),
            in_files: None,
        }
    }

    /// Whether the row is one the picker read loosely (D5): its rank is
    /// below zero, which no statement's rank ever is.
    fn picked_loosely(&self) -> bool {
        self.in_files.is_none() && self.rank.is_some_and(|rank| rank < 0.0)
    }

    /// The row's entity id, for a hit.
    pub(crate) fn id(&self) -> Option<&str> {
        self.entity_id.as_deref().filter(|_| self.is_hit())
    }
}

/// The higher rank first, then the newer row, then the id: how a kind's
/// rows are ordered and a round of the page dealt.
fn best_first(a: &RawHit, b: &RawHit) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    b.rank
        .partial_cmp(&a.rank)
        .unwrap_or(Ordering::Equal)
        .then_with(|| match (a.updated_at, b.updated_at) {
            (Some(a), Some(b)) => b.cmp(&a),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => Ordering::Equal,
        })
        .then_with(|| a.entity_id.cmp(&b.entity_id))
}

/// The page with **the picker's names joined to PostgreSQL's answer** (the
/// fuzzy-search decisions, 2026-11-19, D6). `text` is the statements' page
/// as it came back; `picked` the rows the picker chose, as
/// [`crate::sql::picked_sql`] read them, solid with a rank of zero and up,
/// loose below zero; `named` says whether the solid patterns match a title.
///
/// For each kind:
///
/// * **No row of `text` moves** relative to another.
/// * **A solid name goes in after the last row of `text` that is named or
///   whose rank is at least its own**: in front of the trailing rows only
///   the text found that rank below it, never in front of a named row or a
///   stronger one. Solid names among themselves best first.
/// * **Loose names go at the end**, best first.
/// * **A row is on the page once**, **ten a kind** (`per_group`), and the
///   kind's total is the statements' or the rows now held, whichever is
///   more.
///
/// Then the page is dealt as the statements deal it: every kind's first row,
/// then every kind's second, up to `limit`. A kind with a total and no row
/// on the page is a header.
#[must_use]
pub(crate) fn with_names(
    text: Vec<RawHit>,
    picked: Vec<RawHit>,
    named: &dyn Fn(&str) -> bool,
    per_group: u32,
    limit: u32,
) -> Vec<RawHit> {
    use std::collections::HashSet;

    struct Kind {
        name: String,
        total: i64,
        rows: Vec<RawHit>,
        solid: Vec<RawHit>,
        loose: Vec<RawHit>,
    }
    let per_group = usize::try_from(per_group).unwrap_or(usize::MAX);
    let limit = usize::try_from(limit).unwrap_or(usize::MAX);
    let mut kinds: Vec<Kind> = Vec::new();
    let at = |kinds: &mut Vec<Kind>, name: &str| -> usize {
        if let Some(index) = kinds.iter().position(|kind| kind.name == name) {
            return index;
        }
        kinds.push(Kind {
            name: name.to_owned(),
            total: 0,
            rows: Vec::new(),
            solid: Vec::new(),
            loose: Vec::new(),
        });
        kinds.len() - 1
    };
    let mut held: HashSet<String> = HashSet::new();
    for row in text {
        let index = at(&mut kinds, &row.group_kind);
        let kind = &mut kinds[index];
        kind.total = kind.total.max(row.kind_total);
        if let Some(id) = row.entity_id.as_ref().filter(|_| row.is_hit()) {
            held.insert(id.clone());
            kind.rows.push(row);
        }
    }
    for row in picked {
        let Some(id) = row.entity_id.as_ref().filter(|_| row.is_hit()) else {
            continue;
        };
        if !held.insert(id.clone()) {
            continue;
        }
        let index = at(&mut kinds, &row.group_kind);
        if row.picked_loosely() {
            kinds[index].loose.push(row);
        } else {
            kinds[index].solid.push(row);
        }
    }

    // Each kind's rows: the statements', the solid names placed among
    // them, the loose ones after, `per_group` at most.
    for kind in &mut kinds {
        kind.solid.sort_by(best_first);
        kind.loose.sort_by(best_first);
        let rows = std::mem::take(&mut kind.rows);
        let stands: Vec<(bool, Option<f32>)> = rows
            .iter()
            .map(|row| (row.title.as_deref().is_some_and(named), row.rank))
            .collect();
        let mut merged: Vec<RawHit> = Vec::with_capacity(rows.len() + kind.solid.len());
        let mut rows = rows.into_iter();
        let mut placed = 0_usize;
        for name in std::mem::take(&mut kind.solid) {
            // How many of the statements' rows stand above it.
            let above = stands
                .iter()
                .rposition(|(is_named, rank)| {
                    *is_named || rank.zip(name.rank).is_some_and(|(row, own)| row >= own)
                })
                .map_or(0, |last| last + 1);
            while placed < above {
                if let Some(row) = rows.next() {
                    merged.push(row);
                }
                placed += 1;
            }
            merged.push(name);
        }
        merged.extend(rows);
        merged.append(&mut kind.loose);
        merged.truncate(per_group);
        kind.total = kind
            .total
            .max(i64::try_from(merged.len()).unwrap_or(i64::MAX));
        kind.rows = merged;
    }

    deal(
        kinds
            .into_iter()
            .map(|kind| (kind.name, kind.total, kind.rows))
            .collect(),
        limit,
    )
}

/// `kinds`' rows (each `(kind, total, rows)`, its rows in their order)
/// dealt as the statements deal a page: every kind's first row, then every
/// kind's second, the best of a round first, up to `limit`. A kind with a
/// total and no row on the page is a header; each row carries its kind's
/// total.
fn deal(kinds: Vec<(String, i64, Vec<RawHit>)>, limit: usize) -> Vec<RawHit> {
    let mut dealt: Vec<(usize, usize, usize)> = Vec::new();
    for (index, (_, _, rows)) in kinds.iter().enumerate() {
        for nth in 0..rows.len() {
            dealt.push((nth, index, nth));
        }
    }
    dealt.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| best_first(&kinds[a.1].2[a.2], &kinds[b.1].2[b.2]))
    });
    dealt.truncate(limit);
    let mut kept: Vec<usize> = vec![0; kinds.len()];
    for (nth, index, _) in &dealt {
        kept[*index] = kept[*index].max(nth + 1);
    }
    let mut page: Vec<RawHit> = Vec::new();
    for (index, (name, total, rows)) in kinds.into_iter().enumerate() {
        if kept[index] == 0 {
            if total > 0 {
                page.push(RawHit::header(&name, total));
            }
            continue;
        }
        for mut row in rows.into_iter().take(kept[index]) {
            row.kind_total = total;
            page.push(row);
        }
    }
    page
}

/// The page with **the answer to a key typed with a space or none leading**
/// (ux25, [`crate::typed_key`]): `keyed` is the statements' answer to the
/// text read as the key (`PAY-123` for `pay 123`), `text` their answer to the
/// words as typed.
///
/// For each kind:
///
/// * **The key's rows first**, in their order: what typing `PAY-123` lists.
/// * **Then the words' rows**, in theirs, each not already on the page.
/// * **`per_group` at most**, and the kind's total the larger of the two
///   answers' or the rows now held.
///
/// Then dealt as the statements deal a page ([`deal`]).
#[must_use]
pub(crate) fn keyed_first(
    keyed: Vec<RawHit>,
    text: Vec<RawHit>,
    per_group: u32,
    limit: u32,
) -> Vec<RawHit> {
    use std::collections::HashSet;

    let per_group = usize::try_from(per_group).unwrap_or(usize::MAX);
    let limit = usize::try_from(limit).unwrap_or(usize::MAX);
    let mut kinds: Vec<(String, i64, Vec<RawHit>)> = Vec::new();
    let mut held: HashSet<(String, String)> = HashSet::new();
    for row in keyed.into_iter().chain(text) {
        let index = match kinds.iter().position(|(name, ..)| *name == row.group_kind) {
            Some(index) => index,
            None => {
                kinds.push((row.group_kind.clone(), 0, Vec::new()));
                kinds.len() - 1
            }
        };
        let (_, total, rows) = &mut kinds[index];
        *total = (*total).max(row.kind_total);
        let Some(id) = row.entity_id.as_ref().filter(|_| row.is_hit()) else {
            continue;
        };
        if rows.len() < per_group && held.insert((row.group_kind.clone(), id.clone())) {
            rows.push(row);
        }
    }
    for (_, total, rows) in &mut kinds {
        *total = (*total).max(i64::try_from(rows.len()).unwrap_or(i64::MAX));
    }
    deal(kinds, limit)
}

/// Mark each hit's title with the letters `typed` matched (D9): a loose
/// pick's as the loose rules placed them, any other row's where the solid
/// patterns match it, none where only the text found it.
pub(crate) fn mark(rows: &mut [RawHit], typed: &crate::picker::Typed) {
    for row in rows.iter_mut().filter(|row| row.is_hit()) {
        let loose = row.picked_loosely();
        if let Some(title) = &row.title {
            row.marks = typed.marks(title, loose);
        }
    }
}

/// Fold the flat rows into groups, ordered by [`GROUP_ORDER`].
///
/// The rows arrive ordered by kind and then by rank, so a group's hits keep
/// the statement's ordering and only the *groups* are re-sorted here.
#[must_use]
pub fn group(rows: Vec<RawHit>, kinds: &KindCatalog) -> Vec<ResultGroup> {
    grouped(rows, kinds, &[], &[])
}

/// [`group`], each hit carrying the places in its text that hold one of
/// `needles` (#2431, [`crate::excerpt`]).
#[must_use]
///
/// A kind of `names_only` (D13, a box of Settings › Search cleared) is
/// matched by its names alone, so its rows quote nothing.
pub fn with_excerpts(
    rows: Vec<RawHit>,
    kinds: &KindCatalog,
    needles: &[String],
    names_only: &[String],
) -> Vec<ResultGroup> {
    grouped(rows, kinds, needles, names_only)
}

fn grouped(
    rows: Vec<RawHit>,
    kinds: &KindCatalog,
    needles: &[String],
    names_only: &[String],
) -> Vec<ResultGroup> {
    let mut groups: Vec<ResultGroup> = Vec::new();
    for row in rows {
        let index = match groups.iter().position(|g| g.kind == row.group_kind) {
            Some(index) => index,
            None => {
                let info = kinds.info(&row.group_kind);
                groups.push(ResultGroup {
                    kind: row.group_kind.clone(),
                    label: info.label,
                    plural: info.plural,
                    monogram: info.monogram,
                    total: saturating_u32(row.kind_total),
                    hits: Vec::new(),
                });
                groups.len() - 1
            }
        };
        let quoted = if names_only.contains(&row.group_kind) {
            &[][..]
        } else {
            needles
        };
        if let Some(hit) = hit(row, quoted) {
            groups[index].hits.push(hit);
        }
    }

    groups.sort_by(|a, b| (order_index(&a.kind), &a.kind).cmp(&(order_index(&b.kind), &b.kind)));
    groups
}

/// The detail half of a row, if it has one.
///
/// `entity_id` and `synced_at` are the two columns that are non-null for every
/// real row of the mirror, so their presence is what tells a detail row from
/// the header of a kind the limit cut. Requiring **both** rather than one is
/// what keeps a half-decoded row from becoming a hit with an invented
/// timestamp.
fn hit(row: RawHit, needles: &[String]) -> Option<SearchHit> {
    let (entity_id, synced_at) = row.entity_id.zip(row.synced_at)?;
    let title = row.title.unwrap_or_default();
    // A ticket's or a pull request's own text is its description (D10).
    let lead = matches!(row.group_kind.as_str(), "ticket" | "pr").then_some("Description");
    // A password entry's text (its notes, its fields' values) finds it and is
    // never quoted: the preview draws its username and address from the
    // Passwords page's own read (ADR-0056, the decisions' section 26).
    let quotes = !knobas_source::passwords::is_password_kind(&row.group_kind);
    let mut excerpts = match &row.excerpt_text {
        Some(text) if quotes && !needles.is_empty() => {
            crate::excerpt::excerpts(&title, text, row.excerpt_line, needles, lead)
        }
        _ => Vec::new(),
    };
    // A repository the files found is shown by its file first (D10).
    let files = row.in_files.map(|found| {
        excerpts.insert(0, found.excerpt);
        excerpts.truncate(crate::excerpt::MAX);
        found.found
    });
    Some(SearchHit {
        row: EntityRow {
            entity_id,
            kind: row.group_kind,
            source_id: row.source_id.unwrap_or_default(),
            title,
            updated_at: row.updated_at,
            synced_at,
            path: row.path,
            state: row.state.map(|chip| chip.0),
            cell: row.cell,
        },
        rank: row.rank.unwrap_or_default(),
        snippet: row
            .snippet
            .as_deref()
            .filter(|_| quotes)
            .map(snippet::segments)
            .unwrap_or_default(),
        excerpts,
        marks: row.marks,
        files,
    })
}

/// Where a kind sits in the fixed order; unknown kinds sort after all of it.
fn order_index(kind: &str) -> usize {
    GROUP_ORDER
        .iter()
        .position(|known| *known == kind)
        .unwrap_or(GROUP_ORDER.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(kind: &str, total: i64) -> RawHit {
        RawHit {
            group_kind: kind.to_owned(),
            kind_total: total,
            entity_id: None,
            source_id: None,
            title: None,
            updated_at: None,
            synced_at: None,
            path: None,
            state: None,
            cell: None,
            rank: None,
            snippet: None,
            excerpt_text: None,
            excerpt_line: None,
            marks: Vec::new(),
            in_files: None,
        }
    }

    fn detail(kind: &str, total: i64, id: &str, rank: f32) -> RawHit {
        RawHit {
            group_kind: kind.to_owned(),
            kind_total: total,
            entity_id: Some(id.to_owned()),
            source_id: Some("jira".to_owned()),
            title: Some(id.to_owned()),
            updated_at: None,
            synced_at: Some(
                "2026-12-01T12:00:00Z"
                    .parse::<chrono::DateTime<chrono::Utc>>()
                    .unwrap(),
            ),
            path: None,
            state: None,
            cell: None,
            rank: Some(rank),
            snippet: Some(format!(
                "{}sepa{} batch",
                snippet::HIT_START,
                snippet::HIT_STOP
            )),
            excerpt_text: None,
            excerpt_line: None,
            marks: Vec::new(),
            in_files: None,
        }
    }

    #[test]
    fn a_password_entry_is_found_by_its_notes_and_quotes_none_of_them() {
        let needles = vec!["rotated".to_owned()];
        let mut entry = detail("password_entry", 1, "pw:e1", 0.9);
        entry.excerpt_text =
            Some("payout_svc\nhttps://pay.example\nRotated quarterly by Priya.".into());
        let mut page = detail("page", 1, "cf:1", 0.8);
        page.excerpt_text = Some("The keys are rotated quarterly.".into());
        let groups = with_excerpts(vec![entry, page], &KindCatalog::default(), &needles, &[]);
        let hit_of = |kind: &str| {
            groups
                .iter()
                .find(|g| g.kind == kind)
                .and_then(|g| g.hits.first())
                .unwrap()
        };
        let pw = hit_of("password_entry");
        assert!(pw.excerpts.is_empty(), "{:?}", pw.excerpts);
        assert!(pw.snippet.is_empty(), "{:?}", pw.snippet);
        // Another kind still quotes the same words.
        assert!(!hit_of("page").excerpts.is_empty());
        assert!(!hit_of("page").snippet.is_empty());
    }

    /// The outer join's whole purpose: a kind whose rows the limit cut is a
    /// header with a true count and no hits, never a missing group.
    #[test]
    fn a_header_row_becomes_a_group_with_a_total_and_no_hits() {
        let rows = vec![
            detail("ticket", 12, "ji:1", 0.9),
            detail("ticket", 12, "ji:2", 0.8),
            header("pr", 7),
        ];
        let groups = group(rows, &KindCatalog::default());
        let pr = groups.iter().find(|g| g.kind == "pr").expect("a pr group");
        assert_eq!((pr.total, pr.hits.len()), (7, 0));
        let ticket = groups.iter().find(|g| g.kind == "ticket").expect("tickets");
        assert_eq!((ticket.total, ticket.hits.len()), (12, 2));
        // Hits keep the statement's order; only the groups are re-sorted.
        assert_eq!(ticket.hits[0].row.entity_id, "ji:1");
    }

    /// What a page holds, as `(kind, total, ids)` in the rows' own order.
    fn page(rows: &[RawHit]) -> Vec<(String, i64, String)> {
        rows.iter()
            .map(|row| {
                (
                    row.group_kind.clone(),
                    row.kind_total,
                    row.entity_id.clone().unwrap_or_default(),
                )
            })
            .collect()
    }

    fn of(rows: &[(&str, i64, &str)]) -> Vec<(String, i64, String)> {
        rows.iter()
            .map(|(kind, total, id)| ((*kind).to_owned(), *total, (*id).to_owned()))
            .collect()
    }

    /// **The text fills the room the names leave** (`filled`): every name
    /// stays where it stood, a row both found is the name, a kind holds its
    /// cap and no more, and each kind's total is the rows the page holds.
    #[test]
    fn the_text_fills_the_room_the_names_leave() {
        let names = || {
            vec![
                detail("ticket", 2, "ji:1", 1.0),
                detail("ticket", 2, "ji:2", 0.0),
                detail("repo", 1, "gt:r", 1.0),
            ]
        };
        // As the words' statement gives them: by kind, then as ranked, with
        // the header of a kind its page cut.
        let text = || {
            vec![
                detail("page", 9, "cf:1", 0.6),
                detail("page", 9, "cf:2", 0.2),
                header("pr", 4),
                detail("ticket", 30, "ji:9", 0.9),
                detail("ticket", 30, "ji:2", 0.8),
                detail("ticket", 30, "ji:8", 0.7),
                detail("ticket", 30, "ji:7", 0.1),
            ]
        };
        // Room for all of it: names first, each kind's text after its names,
        // `ji:2` once, and no header.
        assert_eq!(
            page(&filled(names(), text(), 10, 40)),
            of(&[
                ("ticket", 5, "ji:1"),
                ("ticket", 5, "ji:2"),
                ("repo", 1, "gt:r"),
                ("page", 2, "cf:1"),
                ("page", 2, "cf:2"),
                ("ticket", 5, "ji:9"),
                ("ticket", 5, "ji:8"),
                ("ticket", 5, "ji:7"),
            ]),
        );
        // Three rows a kind: the tickets take one more after their two
        // names, the best of the text's.
        assert_eq!(
            page(&filled(names(), text(), 3, 40)),
            of(&[
                ("ticket", 3, "ji:1"),
                ("ticket", 3, "ji:2"),
                ("repo", 1, "gt:r"),
                ("page", 2, "cf:1"),
                ("page", 2, "cf:2"),
                ("ticket", 3, "ji:9"),
            ]),
        );
        // No text: the names as they were.
        assert_eq!(
            page(&filled(names(), Vec::new(), 10, 40)),
            of(&[
                ("ticket", 2, "ji:1"),
                ("ticket", 2, "ji:2"),
                ("repo", 1, "gt:r"),
            ]),
        );
    }

    /// A row whose title says `title`.
    fn titled(mut row: RawHit, title: &str) -> RawHit {
        row.title = Some(title.to_owned());
        row
    }

    /// What `with_names` makes of `text` and `picked`, the solid patterns
    /// naming a title that says `named`.
    fn joined(
        text: Vec<RawHit>,
        picked: Vec<RawHit>,
        per_group: u32,
        limit: u32,
    ) -> Vec<(String, i64, String)> {
        page(&with_names(
            text,
            picked,
            &|title| title.contains("named"),
            per_group,
            limit,
        ))
    }

    /// **D6: a solid name goes in front of the trailing rows only the text
    /// found that rank below it**, never in front of a named row or a
    /// stronger one; loose names last; no row of the text moves.
    #[test]
    fn a_solid_name_goes_in_front_of_weak_text_rows() {
        let text = || {
            vec![
                detail("ticket", 5, "ji:body", 1.6),
                titled(detail("ticket", 5, "ji:named", 0.2), "named here"),
                detail("ticket", 5, "ji:weak", 0.4),
                detail("ticket", 5, "ji:weaker", 0.1),
                header("pr", 3),
            ]
        };
        let picked = || {
            vec![
                detail("ticket", 3, "ji:loose", -0.2),
                detail("ticket", 3, "ji:solid", 0.9),
                detail("ticket", 3, "ji:solid2", 0.3),
            ]
        };
        assert_eq!(
            joined(text(), picked(), 10, 40),
            of(&[
                ("ticket", 7, "ji:body"),
                ("ticket", 7, "ji:named"),
                ("ticket", 7, "ji:solid"),
                ("ticket", 7, "ji:weak"),
                ("ticket", 7, "ji:solid2"),
                ("ticket", 7, "ji:weaker"),
                ("ticket", 7, "ji:loose"),
                ("pr", 3, ""),
            ]),
        );
        // No picked row: the text as it was.
        assert_eq!(
            joined(text(), Vec::new(), 10, 40),
            of(&[
                ("ticket", 5, "ji:body"),
                ("ticket", 5, "ji:named"),
                ("ticket", 5, "ji:weak"),
                ("ticket", 5, "ji:weaker"),
                ("pr", 3, ""),
            ]),
        );
    }

    /// **A row once, ten a kind, the totals, and the page dealt.**
    #[test]
    fn names_join_once_ten_a_kind_and_the_page_is_dealt() {
        // A row both found is the text's, where the text put it; the name
        // the text did not find outranks both and leads.
        let text = vec![
            detail("repo", 2, "gt:a", 0.5),
            detail("repo", 2, "gt:b", 0.1),
        ];
        let picked = vec![
            detail("repo", 2, "gt:b", 0.9),
            detail("repo", 2, "gt:c", 0.9),
        ];
        assert_eq!(
            joined(text, picked, 10, 40),
            of(&[
                ("repo", 3, "gt:c"),
                ("repo", 3, "gt:a"),
                ("repo", 3, "gt:b")
            ]),
        );
        // Ten a kind: the text's ten stand, a weaker name is cut.
        let text: Vec<RawHit> = (0..10)
            .map(|n| detail("repo", 30, &format!("gt:{n}"), 1.0))
            .collect();
        let picked = vec![detail("repo", 1, "gt:name", 0.9)];
        let page_of = joined(text, picked, 10, 40);
        assert_eq!(page_of.len(), 10);
        assert!(
            page_of
                .iter()
                .all(|(_, total, id)| *total == 30 && id != "gt:name")
        );
        // A kind only the picker found, and the page dealt a row a kind at a
        // time up to the limit: the tickets' second row waits for the round.
        let text = vec![
            detail("ticket", 2, "ji:1", 0.9),
            detail("ticket", 2, "ji:2", 0.8),
        ];
        let picked = vec![detail("repo", 1, "gt:x", 0.5)];
        assert_eq!(
            joined(text, picked, 10, 2),
            of(&[("ticket", 2, "ji:1"), ("repo", 1, "gt:x")]),
        );
    }
}
