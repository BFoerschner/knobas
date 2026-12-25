//! A page drawn from the mirror (spec #2719, #2738, ADR-0042): what the
//! app hands an adapter's page draw, and how it tells a held read from one
//! the mirror has overtaken.
//!
//! The page names the kinds it draws from
//! ([`RolePage::draws`](knobas_source::role::RolePage::draws)); an address
//! is drawn from the live records of those kinds of its source, newest
//! first, at most [`PAGE_DRAW_RECORDS`] of each kind (#2823). The rail is
//! handed the mirror's [`counts`] of those kinds beside them (#2826), and
//! so is an address that names no item, a list (#3060). One read of the
//! records and one of the counts serve every draw of the same kinds that
//! asks at the same moment, as the rail and the list of a page's first
//! paint do ([`DrawReads`], #3064).
//! An address that shows an item (#3055) is handed that item, its
//! [`parent`], its [`children`] (the kinds its kind names to hand with
//! it, [`OpensAt::with`](knobas_source::page::OpensAt::with), #2937) and
//! the items its payload's keys name beside it
//! ([`OpensAt::beside`](knobas_source::page::OpensAt::beside), #3066) first,
//! whatever the cap and the page's kinds, and the newest of each other kind
//! the page draws after them: none of the item's own kind but itself, so a
//! process with a thousand siblings costs what one with none does.
//!
//! **When a held answer gives way** to the draw: for an address that shows
//! an item, when that item or one under it changed after the read
//! ([`item_changed_at`], #3055); for any other, when the source did
//! ([`changed_at`], #3054). Nothing here asks the source.

use std::sync::Arc;

use chrono::{DateTime, Utc};
use knobas_source::Source;
use knobas_source::page::{
    PAGE_DRAW_RECORDS, PageAddress, PageRecord, RecordCount, SHOWN_CHILDREN,
};
use knobas_source::view::SourceView;
use sqlx::PgPool;

/// The kinds the page `role` of `source` is drawn from: none for a page
/// that draws nothing from the mirror, or a role with no page.
pub(crate) fn kinds(source: &dyn Source, role: &str) -> Vec<String> {
    source
        .descriptor()
        .roles
        .into_iter()
        .find(|claim| claim.role == role)
        .and_then(|claim| claim.page)
        .map(|page| page.draws)
        .unwrap_or_default()
}

/// The kinds of `role` needed for rail and list draws: drops non-searchable
/// sidecar kinds that are only declared as `opens_at.beside` payloads for
/// individual item addresses (e.g. Orchestra's large BPMN `model` kind) and
/// carry no list state, nav counts, or own address.
fn rail_and_list_kinds(source: &dyn Source, role: &str) -> Vec<String> {
    let descriptor = source.descriptor();
    let mut drawn = descriptor
        .roles
        .iter()
        .find(|claim| claim.role == role)
        .and_then(|claim| claim.page.as_ref())
        .map(|page| page.draws.clone())
        .unwrap_or_default();
    if drawn.is_empty() {
        return drawn;
    }
    let beside_kinds: std::collections::HashSet<&str> = descriptor
        .payload_paths
        .iter()
        .filter_map(|p| p.opens_at.as_ref())
        .flat_map(|o| o.beside.iter().map(|b| b.kind.as_str()))
        .collect();
    if beside_kinds.is_empty() {
        return drawn;
    }
    drawn.retain(|kind| {
        if !beside_kinds.contains(kind.as_str()) {
            return true;
        }
        let searchable = descriptor
            .entity_kinds
            .iter()
            .find(|info| info.id == *kind)
            .is_none_or(|info| info.searchable);
        let has_own_surface = descriptor
            .payload_paths
            .iter()
            .find(|paths| paths.kind == *kind)
            .is_some_and(|paths| {
                paths.opens_at.is_some() || !paths.state.is_empty() || !paths.nav_counts.is_empty()
            });
        searchable || has_own_surface
    });
    drawn
}

/// The kinds handed to a rail draw of `role`: `RolePage::rail_draws` if
/// declared, else [`rail_and_list_kinds`].
fn rail_kinds(source: &dyn Source, role: &str) -> Vec<String> {
    if let Some(rail) = source
        .descriptor()
        .roles
        .into_iter()
        .find(|claim| claim.role == role)
        .and_then(|claim| claim.page)
        .map(|page| page.rail_draws)
        .filter(|kinds| !kinds.is_empty())
    {
        return rail;
    }
    rail_and_list_kinds(source, role)
}

/// The kinds handed to a list draw of `address`: `RolePage::tab_draws` for
/// the address's `"tab"` value (`""` when unset) if declared, else
/// [`rail_and_list_kinds`].
fn list_kinds(source: &dyn Source, address: &PageAddress) -> Vec<String> {
    let tab = address
        .state
        .get("tab")
        .and_then(|values| values.first())
        .map_or("", String::as_str);
    if let Some(kinds) = source
        .descriptor()
        .roles
        .into_iter()
        .find(|claim| claim.role == address.page)
        .and_then(|claim| claim.page)
        .and_then(|mut page| page.tab_draws.remove(tab))
    {
        return kinds;
    }
    rail_and_list_kinds(source, &address.page)
}

/// Extra kinds from `RolePage::item_draws` handed beside a shown item of
/// `item_kind`, when declared. `None` falls back to every other kind in
/// `RolePage::draws`.
fn item_extra_kinds(source: &dyn Source, role: &str, item_kind: &str) -> Option<Vec<String>> {
    source
        .descriptor()
        .roles
        .into_iter()
        .find(|claim| claim.role == role)
        .and_then(|claim| claim.page)
        .and_then(|mut page| page.item_draws.remove(item_kind))
}

/// When the items of source `source_id` last changed in the mirror: the
/// stamp the sync keeps per source (#3054,
/// [`knobas_sync::source_changed`]), moved by a run or a refresh that wrote,
/// tombstoned or expired one of them, and not by one that only saw what the
/// mirror holds. A held read older than that gives way to the draw, which
/// is never older than the read it replaces (as a held tree read gives way
/// to the sync that saw its head, ADR-0042's note of 2026-11-29). `None`
/// for a source never changed since the stamp was kept, or a failed read.
///
/// `caught` is what a watch's catch-up left the stamp at (#2770): what
/// such a refresh brought the read before it already showed, so while the
/// stamp is still the one it left, the stamp from before it is the change.
pub(crate) async fn changed_at(
    pool: &PgPool,
    source_id: &str,
    caught: Option<super::catch_up::SourceCaught>,
) -> Option<DateTime<Utc>> {
    super::catch_up::SourceCaught::effective_stamp(caught, source_stamp(pool, source_id).await)
}

/// Source `source_id`'s stamp ([`knobas_sync::source_changed::at`]): `None`
/// for a source never changed since the stamp was kept, and for a failed
/// read, which judges nothing changed by it.
pub(crate) async fn source_stamp(pool: &PgPool, source_id: &str) -> Option<DateTime<Utc>> {
    knobas_sync::source_changed::at(pool, source_id)
        .await
        .ok()
        .flatten()
}

/// When source `source_id` last synced: the end of its newest run that
/// ended well. `None` for a source that never did.
pub(crate) async fn synced_at(pool: &PgPool, source_id: &str) -> Option<DateTime<Utc>> {
    sqlx::query_scalar::<_, Option<DateTime<Utc>>>(
        "select max(finished_at) from knobas.sync_run where source_id = $1 and outcome = 'ok'",
    )
    .bind(source_id)
    .fetch_one(pool)
    .await
    .ok()
    .flatten()
}

/// The live records of `kinds` of source `source_id`, newest first (by
/// the item's own instant, else when the sync last wrote it), at most
/// [`PAGE_DRAW_RECORDS`] of each kind: what a page draw is handed. Capped
/// per kind (#2823), so a kind of few items, such as the scenarios a busy
/// server's processes run under, is handed whole however many newer items
/// another kind has. Empty on a failed read, which draws nothing.
///
/// One query per kind, the kinds read at once, merged here (#3054). Each is
/// read through `item_kind_newest_idx` (migration `0113`) in the order it
/// is handed, so a kind of 300,000 items costs its newest 1,000 rows and
/// their entities, with no sort. The fallback instant is `changed_at`, when
/// the sync last wrote the row, not `synced_at`, which every run moves and
/// no index holds (migration `0064`).
/// Fetch the newest live records of one `kind` of `source_id`, with their
/// ordering instant.
async fn records_for_kind(
    pool: &PgPool,
    source_id: &str,
    kind: &str,
) -> Result<Vec<(DateTime<Utc>, PageRecord)>, sqlx::Error> {
    let limit = i64::try_from(PAGE_DRAW_RECORDS).unwrap_or(i64::MAX);
    let rows = sqlx::query_as::<_, (String, String, serde_json::Value, DateTime<Utc>)>(
        "select i.entity_id, i.kind, i.payload,
                coalesce(i.item_updated_at, i.changed_at) as newest
           from sync.item i
           join knobas.entity e on e.id = i.entity_id and e.deleted_at is null
          where i.source_id = $1 and i.kind = $2
          order by coalesce(i.item_updated_at, i.changed_at) desc, i.entity_id
          limit $3",
    )
    .bind(source_id)
    .bind(kind)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, kind, payload, newest)| (newest, PageRecord { id, kind, payload }))
        .collect())
}

/// Merge per-kind `(newest, PageRecord)` lists newest first, ties by id.
fn merge_records(mut drawn: Vec<(DateTime<Utc>, PageRecord)>) -> Vec<PageRecord> {
    drawn.sort_by(|(a_at, a), (b_at, b)| b_at.cmp(a_at).then_with(|| a.id.cmp(&b.id)));
    drawn.into_iter().map(|(_, record)| record).collect()
}

pub(crate) async fn records(pool: &PgPool, source_id: &str, kinds: &[String]) -> Vec<PageRecord> {
    let mut once: Vec<&String> = Vec::with_capacity(kinds.len());
    for kind in kinds {
        if !once.contains(&kind) {
            once.push(kind);
        }
    }
    let read = once
        .into_iter()
        .map(|kind| records_for_kind(pool, source_id, kind));
    let Ok(read) = futures_util::future::try_join_all(read).await else {
        return Vec::new();
    };
    merge_records(read.into_iter().flatten().collect())
}

/// The item a page address shows (#2808, #2937): the item whose kind opens
/// at the address's path on its page
/// ([`KindPaths::opens_at`](knobas_source::KindPaths::opens_at)), its key in
/// place of `{key}`, as the mirror holds it live.
#[derive(Debug, Clone)]
pub(crate) struct Shown {
    /// Its record: its id, its kind and the payload the mirror holds.
    pub(crate) record: PageRecord,
    /// Its key at its source.
    pub(crate) key: String,
    /// The kinds of its children handed beside it
    /// ([`OpensAt::with`](knobas_source::page::OpensAt::with)); empty for a
    /// kind handed its own payload alone.
    pub(crate) with: Vec<String>,
    /// Its [`children`] of those kinds; empty where `with` is.
    pub(crate) children: Vec<PageRecord>,
    /// The items handed beside it by a key ([`Beside`], #3066).
    pub(crate) beside: Beside,
}

/// The items a shown item's kind declares handed beside it, each by a key
/// its payload builds
/// ([`OpensAt::beside`](knobas_source::page::OpensAt::beside), #3066).
#[derive(Debug, Clone, Default)]
pub(crate) struct Beside {
    /// Whether its kind declares any.
    pub(crate) declared: bool,
    /// The ids its payload's keys name, live or not: what a change to sets
    /// a held answer aside ([`item_changed_at`]).
    pub(crate) ids: Vec<String>,
    /// Those items the mirror holds live, each as a record of its kind.
    pub(crate) records: Vec<PageRecord>,
}

impl Shown {
    /// Whether a read of its address is handed items beside its payload
    /// ([`Source::page_view_with_items`]): its kind names children to hand
    /// with it, or items beside it, whether or not the mirror holds any.
    pub(crate) fn hands_items(&self) -> bool {
        !self.with.is_empty() || self.beside.declared
    }

    /// What a read of its address is handed beside its payload: its
    /// children, then the items beside it, each once.
    pub(crate) fn items(&self) -> Vec<PageRecord> {
        let mut handed = std::collections::HashSet::new();
        self.children
            .iter()
            .chain(&self.beside.records)
            .filter(|record| handed.insert(record.id.as_str()))
            .cloned()
            .collect()
    }
}

/// The kind whose item `address` names: the first kind that opens on its
/// page at a path its own matches with a key in place of `{key}`
/// ([`OpensAt::key_of`](knobas_source::page::OpensAt::key_of)), whether or
/// not the mirror holds that item. `None` for a list.
pub(crate) fn names_item<'p>(
    paths: &'p [knobas_source::KindPaths],
    address: &PageAddress,
) -> Option<&'p str> {
    paths.iter().find_map(|paths| {
        let opens = paths.opens_at.as_ref()?;
        (opens.page == address.page && opens.key_of(&address.path).is_some())
            .then_some(paths.kind.as_str())
    })
}

/// The item `address` shows on source `source_id` ([`Shown`]), with its
/// [`children`] where its kind names kinds to hand with it: `None` where
/// the address shows no item, or the mirror holds nothing live of the one
/// it shows. What a read of the address is handed, and a draw of it first.
pub(crate) async fn shown(
    pool: &PgPool,
    source: &dyn Source,
    source_id: &str,
    address: &PageAddress,
) -> Option<Shown> {
    let declared = source.descriptor().payload_paths;
    for paths in &declared {
        let Some(opens) = paths
            .opens_at
            .as_ref()
            .filter(|opens| opens.page == address.page)
        else {
            continue;
        };
        let Some(key) = opens.key_of(&address.path) else {
            continue;
        };
        let id = knobas_core::entity::EntityRef::new(source_id, key).to_string();
        if let Some(payload) =
            super::live::live_payload(pool, source_id, &id, Some(&paths.kind)).await
        {
            let beside_keys: Vec<(&str, String)> = opens
                .beside
                .iter()
                .filter_map(|item| Some((item.kind.as_str(), item.key_in(&payload)?)))
                .collect();
            let mut shown = Shown {
                record: PageRecord {
                    id,
                    kind: paths.kind.clone(),
                    payload,
                },
                key: key.to_owned(),
                with: opens.with.clone(),
                children: Vec::new(),
                beside: Beside {
                    declared: !opens.beside.is_empty(),
                    ..Beside::default()
                },
            };
            if !shown.with.is_empty() {
                shown.children = children(pool, source_id, &declared, &shown).await;
            }
            for (kind, key) in beside_keys {
                let id = knobas_core::entity::EntityRef::new(source_id, &key).to_string();
                if let Some(payload) =
                    super::live::live_payload(pool, source_id, &id, Some(kind)).await
                {
                    shown.beside.records.push(PageRecord {
                        id: id.clone(),
                        kind: kind.to_owned(),
                        payload,
                    });
                }
                shown.beside.ids.push(id);
            }
            return Some(shown);
        }
    }
    None
}

/// Which items of a source stand under an item, as [`children`] finds
/// them: `$1` the source, `$2` the shown item's kind, `$3` the names it
/// answers to, `$4` where each child kind keeps its parent and that
/// parent's key, `$5` the shown item's key. Over `sync.item i`.
macro_rules! under {
    () => {
        "i.entity_id in (select p.entity_id from sync.item_parent p
                          where p.source_id = $1 and p.arm = 'child' and p.kind = $2
                            and lower(p.name) = any($3))
            and i.source_id = $1
            and exists (
                  select 1
                    from jsonb_array_elements($4::jsonb) d
                   cross join lateral (
                         select case jsonb_typeof(i.payload #> array(select jsonb_array_elements_text(d->'at')))
                                  when 'object' then i.payload #> array(select jsonb_array_elements_text(d->'at'))
                                  when 'array' then (i.payload #> array(select jsonb_array_elements_text(d->'at'))) -> -1
                                end as obj) o
                   cross join lateral jsonb_array_elements(d->'key') k
                   where d->>'kind' = i.kind
                     and btrim(o.obj #>> array(select jsonb_array_elements_text(k.value))) = $5)"
    };
}

/// The children of `shown` handed beside it (#2937): the live items of
/// source `source_id` of the kinds its kind names in `with` whose parent is
/// `shown`, newest first (by the item's own instant, else when the sync
/// wrote it), at most [`SHOWN_CHILDREN`]. Empty for a kind that names none,
/// and on a failed read, which hands none.
///
/// A child is found as `under:` finds an item's parent: by the names
/// `sync.item_parent` keeps of the parent its kind's `parent` declaration
/// reads (`names`), which the shown item answers to at the same paths, one
/// index probe a name. Of those, only one whose parent's key at that
/// declaration's `key` is the shown item's is taken, before the bound, so
/// many items under another parent of the same name crowd none out; the
/// key is then read again by [`resolve_parent_key`](knobas_core::payload::resolve_parent_key)'s
/// rule, the first of the declaration's candidates that reads. `paths` are
/// the source's declarations.
pub(crate) async fn children(
    pool: &PgPool,
    source_id: &str,
    paths: &[knobas_source::KindPaths],
    shown: &Shown,
) -> Vec<PageRecord> {
    let Some(under) = Under::of(paths, shown) else {
        return Vec::new();
    };
    let limit = i64::try_from(SHOWN_CHILDREN).unwrap_or(i64::MAX);
    let Ok(rows) = sqlx::query_as::<_, (String, String, serde_json::Value)>(concat!(
        "select i.entity_id, i.kind, i.payload
           from sync.item i
           join knobas.entity e on e.id = i.entity_id and e.deleted_at is null
          where ",
        under!(),
        " order by coalesce(i.item_updated_at, i.changed_at) desc, i.entity_id
          limit $6"
    ))
    .bind(source_id)
    .bind(&under.parent)
    .bind(&under.names)
    .bind(&under.keyed)
    .bind(&shown.key)
    .bind(limit)
    .fetch_all(pool)
    .await
    else {
        return Vec::new();
    };
    rows.into_iter()
        .map(|(id, kind, payload)| PageRecord { id, kind, payload })
        .filter(|child| under.holds(child, &shown.key))
        .collect()
}

/// What [`under!`] is bound to for one shown item.
struct Under<'a> {
    parent: String,
    /// Each child kind's declarations of a parent of the shown item's kind.
    declared: Vec<(&'a str, &'a knobas_source::ParentPath)>,
    names: Vec<String>,
    keyed: serde_json::Value,
}

impl<'a> Under<'a> {
    /// `None` where `shown`'s kind hands no children, or names none of
    /// them by a name the shown item answers to.
    fn of(paths: &'a [knobas_source::KindPaths], shown: &Shown) -> Option<Self> {
        let parent = shown.record.kind.as_str();
        let declared: Vec<(&str, &knobas_source::ParentPath)> = paths
            .iter()
            .filter(|paths| shown.with.contains(&paths.kind))
            .flat_map(|paths| {
                paths
                    .parent
                    .iter()
                    .filter(|p| p.kind == parent)
                    .map(|p| (paths.kind.as_str(), p))
            })
            .collect();
        let mut names: Vec<String> = declared
            .iter()
            .flat_map(|(_, p)| &p.names)
            .filter_map(|path| {
                knobas_core::payload::resolve_string(
                    &shown.record.payload,
                    std::slice::from_ref(path),
                )
            })
            .map(|name| name.to_lowercase())
            .collect();
        names.sort();
        names.dedup();
        if names.is_empty() {
            return None;
        }
        // Where each child kind keeps its parent and that parent's key.
        let keyed = serde_json::Value::Array(
            declared
                .iter()
                .map(|(kind, p)| serde_json::json!({ "kind": kind, "at": p.at, "key": p.key }))
                .collect(),
        );
        Some(Self {
            parent: parent.to_owned(),
            declared,
            names,
            keyed,
        })
    }

    /// Whether `child` names the item of key `key` as its parent, by
    /// [`resolve_parent_key`](knobas_core::payload::resolve_parent_key)'s
    /// rule: the first of its declaration's candidates that reads.
    fn holds(&self, child: &PageRecord, key: &str) -> bool {
        self.declared.iter().any(|(kind, p)| {
            *kind == child.kind
                && knobas_core::payload::resolve_parent_key(
                    &child.payload,
                    std::slice::from_ref(*p),
                )
                .as_deref()
                    == Some(key)
        })
    }
}

/// The item `shown` stands under (#3055): the first of its kind's parent
/// declarations whose key it names and whose item the mirror holds live, as
/// a record of that parent's kind. `None` where its kind declares no
/// parent, it names none, or the mirror holds none of it. `paths` are the
/// source's declarations.
pub(crate) async fn parent(
    pool: &PgPool,
    source_id: &str,
    paths: &[knobas_source::KindPaths],
    shown: &Shown,
) -> Option<PageRecord> {
    let declared = paths.iter().find(|paths| paths.kind == shown.record.kind)?;
    for candidate in &declared.parent {
        let Some(key) = knobas_core::payload::resolve_parent_key(
            &shown.record.payload,
            std::slice::from_ref(candidate),
        ) else {
            continue;
        };
        let id = knobas_core::entity::EntityRef::new(source_id, &key).to_string();
        if let Some(payload) =
            super::live::live_payload(pool, source_id, &id, Some(&candidate.kind)).await
        {
            return Some(PageRecord {
                id,
                kind: candidate.kind.clone(),
                payload,
            });
        }
    }
    None
}

/// When what an address that shows `shown` draws last changed in the
/// mirror (#3055): the item itself, each item under it of the kinds its
/// kind hands with it ([`children`], tombstoned ones and those past the
/// bound among them), and each item its keys name beside it (#3066,
/// tombstoned or not), written or tombstoned (`sync.item.changed_at`,
/// migration `0113`, or its entity's tombstone). A run that only stamps
/// them, or changes any other item of the source, does not move it. `None`
/// on a failed read. `paths` are the source's declarations.
///
/// `caught` are the items a watch's catch-up refreshed, each with the
/// instant it left it changed at (#2770): what such a refresh brought the
/// read before it already showed, so an item still at that instant is no
/// change after the read.
pub(crate) async fn item_changed_at(
    pool: &PgPool,
    source_id: &str,
    paths: &[knobas_source::KindPaths],
    shown: &Shown,
    caught: &[(String, DateTime<Utc>)],
) -> Option<DateTime<Utc>> {
    let under = Under::of(paths, shown);
    let (names, keyed) = under
        .as_ref()
        .map_or((Vec::new(), serde_json::json!([])), |under| {
            (under.names.clone(), under.keyed.clone())
        });
    let (ids, stamps): (Vec<&str>, Vec<DateTime<Utc>>) = caught
        .iter()
        .map(|(entity, stamp)| (entity.as_str(), *stamp))
        .unzip();
    sqlx::query_scalar::<_, Option<DateTime<Utc>>>(concat!(
        "with drawn as (
              select i.entity_id, greatest(i.changed_at, e.deleted_at) as at
                from sync.item i join knobas.entity e on e.id = i.entity_id
               where i.entity_id = any($6)
              union all
              select i.entity_id, greatest(i.changed_at, e.deleted_at)
                from sync.item i join knobas.entity e on e.id = i.entity_id
               where ",
        under!(),
        ")
         select max(d.at) from drawn d
          where not exists (select 1 from unnest($7::text[], $8::timestamptz[]) c(id, at)
                             where c.id = d.entity_id and c.at = d.at)"
    ))
    .bind(source_id)
    .bind(&shown.record.kind)
    .bind(&names)
    .bind(&keyed)
    .bind(&shown.key)
    .bind(
        std::iter::once(&shown.record.id)
            .chain(&shown.beside.ids)
            .collect::<Vec<_>>(),
    )
    .bind(&ids)
    .bind(&stamps)
    .fetch_one(pool)
    .await
    .ok()
    .flatten()
}

/// The most rows one read past the mirror asks for (#2747).
pub(crate) const OLDER_ROWS_MAX: u32 = 200;

/// The rows of table `table` (its `id`, #2773) that `address` draws from
/// `items`, the source's items past the mirror as its sync would have
/// emitted them (#2747): drawn with the page's own draw, stored nowhere.
/// Empty where the adapter draws nothing of them, or draws no table of that
/// `id`. Off the async workers, as [`draw`].
pub(crate) async fn older_rows(
    source: &Arc<dyn Source>,
    address: &PageAddress,
    table: &str,
    items: Vec<knobas_source::SyncItem>,
) -> Vec<knobas_source::view::TableRow> {
    let records: Vec<PageRecord> = items
        .into_iter()
        .filter(|item| !item.deleted)
        .map(|item| PageRecord {
            id: item.entity.to_string(),
            kind: item.kind,
            payload: item.payload,
        })
        .collect();
    if records.is_empty() {
        return Vec::new();
    }
    let (source, address) = (Arc::clone(source), address.clone());
    let view = tokio::task::spawn_blocking(move || source.page_draw(&address, &records))
        .await
        .ok()
        .flatten();
    // The table of that `id`, wherever an arrangement holds it (#2731).
    view.iter()
        .flat_map(knobas_source::view::SourceView::every_block)
        .find_map(|block| match block {
            knobas_source::view::Block::Table { id, rows, .. } if id == table => Some(rows.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

/// The live items of `kinds` of source `source_id` counted by kind, by the
/// parent they name and by the tone of their state chip (#2826,
/// [`RecordCount`]): every one the mirror holds, not only the newest
/// [`PAGE_DRAW_RECORDS`] [`records`] hands. Tones as `paths` (the kinds'
/// payload paths) say them with the reader's tone for a word over them,
/// as the nav counts them ([`super::nav::page_counts`]). `None` on a failed
/// read.
///
/// Read from the counts the mirror keeps ([`knobas_sync::kind_count`],
/// #2828): per kind, one stored row per combination of values at its state
/// candidates and at its parent's key paths, kept by the runs and refreshes
/// that change them. Each row's parent and tone are resolved here, by the
/// rules the records are read by ([`knobas_core::payload::resolve_state`]
/// and [`resolve_parent_key`](knobas_core::payload::resolve_parent_key)'s).
pub(crate) async fn counts(
    pool: &PgPool,
    source_id: &str,
    kinds: &[String],
    paths: &[knobas_source::KindPaths],
) -> Option<Vec<RecordCount>> {
    let overrides = knobas_core::state_colours::overrides(pool).await.ok()?;
    let declared: Vec<knobas_source::KindPaths> = paths
        .iter()
        .filter(|paths| kinds.contains(&paths.kind))
        .cloned()
        .collect();
    let declared = knobas_core::state_colours::merged(declared, &overrides);
    let mut counts = Vec::new();
    for (at, kind) in kinds.iter().enumerate() {
        if kinds[..at].contains(kind) {
            continue;
        }
        let paths = declared.iter().find(|paths| &paths.kind == kind);
        let by = knobas_sync::kind_count::paths_of(paths);
        let rows = knobas_sync::kind_count::read(pool, &[source_id], kind, &by)
            .await
            .ok()?;
        for row in rows {
            let resolved = row.resolve(paths);
            let parent = resolved.parent_key.map(|key| format!("{source_id}:{key}"));
            RecordCount::add(&mut counts, kind, parent, resolved.tone, row.items);
        }
    }
    RecordCount::sort(&mut counts, kinds);
    Some(counts)
}

/// The newest records of a source's kinds ([`records`]) and when it last
/// synced ([`synced_at`]), as one read of them answers every draw that asks.
pub(crate) type Newest = (Arc<Vec<PageRecord>>, Option<DateTime<Utc>>);

/// Maximum per-kind record slices kept in [`DrawCaches`].
const MAX_CACHED_KINDS: usize = 512;
/// Maximum drawn rails kept in [`DrawCaches`].
const MAX_CACHED_RAILS: usize = 128;
/// Maximum drawn views kept in [`DrawCaches`].
const MAX_CACHED_VIEWS: usize = 512;
/// How long a cached list view stands while `now`-based relative filters move.
const LIST_VIEW_TTL: std::time::Duration = std::time::Duration::from_secs(60);

type ViewCacheKey = (
    String,
    String,
    String,
    std::collections::BTreeMap<String, Vec<String>>,
);

fn view_cache_key(source_id: &str, address: &PageAddress) -> ViewCacheKey {
    (
        source_id.to_owned(),
        address.page.clone(),
        address.path.clone(),
        address.state.clone(),
    )
}

type KindRows = Arc<Vec<(DateTime<Utc>, PageRecord)>>;

#[derive(Clone)]
struct StampRecords {
    stamp: DateTime<Utc>,
    rows: KindRows,
}

#[derive(Clone, Copy)]
struct StampSynced {
    stamp: DateTime<Utc>,
    synced: Option<DateTime<Utc>>,
}

#[derive(Clone)]
struct StampRail {
    stamp: DateTime<Utc>,
    overrides: Vec<knobas_core::state_colours::ToneOverride>,
    rail: Option<knobas_source::page::PageRail>,
}

#[derive(Clone)]
struct StampView {
    source_stamp: DateTime<Utc>,
    changed: Option<DateTime<Utc>>,
    at: DateTime<Utc>,
    drawn_at: std::time::Instant,
    view: SourceView,
}

#[derive(Default)]
struct DrawCaches {
    kinds: std::sync::Mutex<std::collections::HashMap<(String, String), StampRecords>>,
    synced: std::sync::Mutex<std::collections::HashMap<String, StampSynced>>,
    rails: std::sync::Mutex<std::collections::HashMap<(String, String), StampRail>>,
    views: std::sync::Mutex<std::collections::HashMap<ViewCacheKey, StampView>>,
}

impl DrawCaches {
    fn forget_source(&self, source_id: &str) {
        self.kinds
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .retain(|(src, _), _| src != source_id);
        self.synced
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(source_id);
        self.rails
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .retain(|(src, _), _| src != source_id);
        self.views
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .retain(|(src, _, _, _), _| src != source_id);
    }

    fn cached_rail(
        &self,
        source_id: &str,
        role: &str,
        stamp: DateTime<Utc>,
        overrides: &[knobas_core::state_colours::ToneOverride],
    ) -> Option<Option<knobas_source::page::PageRail>> {
        let guard = self
            .rails
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let entry = guard.get(&(source_id.to_owned(), role.to_owned()))?;
        (entry.stamp == stamp && entry.overrides.as_slice() == overrides)
            .then(|| entry.rail.clone())
    }

    fn store_rail(&self, source_id: &str, role: &str, entry: StampRail) {
        let mut guard = self
            .rails
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if guard.len() >= MAX_CACHED_RAILS {
            guard.clear();
        }
        guard.insert((source_id.to_owned(), role.to_owned()), entry);
    }

    fn cached_view(
        &self,
        source_id: &str,
        address: &PageAddress,
        source_stamp: DateTime<Utc>,
        changed: Option<DateTime<Utc>>,
        is_list: bool,
    ) -> Option<(SourceView, DateTime<Utc>)> {
        let key = view_cache_key(source_id, address);
        let guard = self
            .views
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let entry = guard.get(&key)?;
        if entry.source_stamp != source_stamp || entry.changed != changed {
            return None;
        }
        if is_list && entry.drawn_at.elapsed() >= LIST_VIEW_TTL {
            return None;
        }
        Some((entry.view.clone(), entry.at))
    }

    fn store_view(&self, source_id: &str, address: &PageAddress, entry: StampView) {
        let key = view_cache_key(source_id, address);
        let mut guard = self
            .views
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if guard.len() >= MAX_CACHED_VIEWS
            && let Some(oldest) = guard
                .iter()
                .min_by_key(|(_, v)| v.drawn_at)
                .map(|(k, _)| k.clone())
        {
            guard.remove(&oldest);
        }
        guard.insert(key, entry);
    }
}

/// The mirror's reads a draw of a source's kinds makes, under way, by
/// source and kinds (#3060, #3064), plus stamp-validated caches of per-kind
/// records, drawn rails, and drawn views so repeat draws between syncs skip
/// Postgres bulk reads and WASM roundtrips.
#[derive(Default)]
pub(crate) struct DrawReads {
    newest: UnderWay<Newest>,
    counts: UnderWay<Option<Arc<Vec<RecordCount>>>>,
    caches: Arc<DrawCaches>,
}

impl DrawReads {
    /// Drop all cached records, rails, and drawn views for `source_id`.
    pub(crate) fn forget_source(&self, source_id: &str) {
        self.caches.forget_source(source_id);
    }

    /// [`records`] and [`synced_at`] of `kinds` of source `source_id`, from
    /// the read under way for them where there is one, or from the
    /// stamp-validated per-kind cache when `source_stamp` has not moved.
    pub(crate) async fn newest(&self, pool: &PgPool, source_id: &str, kinds: &[String]) -> Newest {
        let (pool, source, owned, caches) = (
            pool.clone(),
            source_id.to_owned(),
            kinds.to_vec(),
            Arc::clone(&self.caches),
        );
        self.newest
            .read(source_id, kinds, async move {
                let Some(stamp) = source_stamp(&pool, &source).await else {
                    let (records, synced) =
                        tokio::join!(records(&pool, &source, &owned), synced_at(&pool, &source));
                    return (Arc::new(records), synced);
                };
                let mut once: Vec<String> = Vec::with_capacity(owned.len());
                for kind in &owned {
                    if !once.contains(kind) {
                        once.push(kind.clone());
                    }
                }
                let mut cached_slices: Vec<KindRows> = Vec::with_capacity(once.len());
                let mut missing: Vec<String> = Vec::new();
                {
                    let guard = caches
                        .kinds
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    for kind in &once {
                        if let Some(entry) = guard
                            .get(&(source.clone(), kind.clone()))
                            .filter(|entry| entry.stamp == stamp)
                        {
                            cached_slices.push(Arc::clone(&entry.rows));
                        } else {
                            missing.push(kind.clone());
                        }
                    }
                }
                let cached_synced = caches
                    .synced
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .get(&source)
                    .filter(|entry| entry.stamp == stamp)
                    .map(|entry| entry.synced);
                let missing_fut = async {
                    if missing.is_empty() {
                        return Ok(Vec::new());
                    }
                    let futs = missing
                        .iter()
                        .map(|kind| records_for_kind(&pool, &source, kind));
                    futures_util::future::try_join_all(futs).await
                };
                let synced_fut = async {
                    match cached_synced {
                        Some(synced) => synced,
                        None => {
                            let synced = synced_at(&pool, &source).await;
                            caches
                                .synced
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner)
                                .insert(source.clone(), StampSynced { stamp, synced });
                            synced
                        }
                    }
                };
                let (fetched, synced) = tokio::join!(missing_fut, synced_fut);
                let Ok(fetched) = fetched else {
                    return (Arc::new(Vec::new()), synced);
                };
                if !fetched.is_empty() {
                    let mut guard = caches
                        .kinds
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    if guard.len() + fetched.len() > MAX_CACHED_KINDS {
                        guard.clear();
                    }
                    for (kind, rows) in missing.into_iter().zip(fetched) {
                        let rows = Arc::new(rows);
                        cached_slices.push(Arc::clone(&rows));
                        guard.insert((source.clone(), kind), StampRecords { stamp, rows });
                    }
                }
                let total: usize = cached_slices.iter().map(|s| s.len()).sum();
                let mut combined = Vec::with_capacity(total);
                for slice in cached_slices {
                    combined.extend(slice.iter().cloned());
                }
                (Arc::new(merge_records(combined)), synced)
            })
            .await
    }

    /// [`counts`] of `kinds` of source `source_id`, from the read under way
    /// for them where there is one.
    pub(crate) async fn counts(
        &self,
        pool: &PgPool,
        source_id: &str,
        kinds: &[String],
        paths: &[knobas_source::KindPaths],
    ) -> Option<Arc<Vec<RecordCount>>> {
        let (pool, source, owned, paths) = (
            pool.clone(),
            source_id.to_owned(),
            kinds.to_vec(),
            paths.to_vec(),
        );
        self.counts
            .read(source_id, kinds, async move {
                counts(&pool, &source, &owned, &paths).await.map(Arc::new)
            })
            .await
    }
}

/// One read under way, which every asker awaits.
type Read<T> = futures_util::future::Shared<futures_util::future::BoxFuture<'static, T>>;

/// The reads of one kind under way, by source and kinds.
type Reads<T> = std::collections::HashMap<(String, Vec<String>), Read<T>>;

/// One kind of read under way, by source and kinds: the first asker's read,
/// which every later asker awaits until it lands.
struct UnderWay<T: Clone>(std::sync::Mutex<Reads<T>>);

impl<T: Clone> Default for UnderWay<T> {
    fn default() -> Self {
        Self(std::sync::Mutex::default())
    }
}

impl<T: Clone> UnderWay<T> {
    fn reads(&self) -> std::sync::MutexGuard<'_, Reads<T>> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl<T: Clone + Send + Sync + 'static> UnderWay<T> {
    /// The answer of the read of `kinds` of `source_id` under way, else of
    /// `read`, which then is.
    async fn read(
        &self,
        source_id: &str,
        kinds: &[String],
        read: impl std::future::Future<Output = T> + Send + 'static,
    ) -> T {
        use futures_util::FutureExt as _;
        let key = (source_id.to_owned(), kinds.to_vec());
        let under = self
            .reads()
            .entry(key.clone())
            .or_insert_with(|| read.boxed().shared())
            .clone();
        let _asking = Asking {
            reads: self,
            key,
            under: under.clone(),
        };
        under.await
    }
}

/// An asker of a read under way. Dropped, when the read has answered it or
/// it stopped asking (its future dropped or unwinding), it takes the read
/// out of those under way: a later asker reads anew, and never awaits a
/// read nobody polls any more nor is handed an answer read before it asked.
struct Asking<'a, T: Clone> {
    reads: &'a UnderWay<T>,
    key: (String, Vec<String>),
    under: Read<T>,
}

impl<T: Clone> Drop for Asking<'_, T> {
    fn drop(&mut self) {
        let mut reads = self.reads.reads();
        if reads
            .get(&self.key)
            .is_some_and(|read| read.ptr_eq(&self.under))
        {
            reads.remove(&self.key);
        }
    }
}

/// The rail of page `role` of source `source_id` drawn from the mirror's
/// records of the page's kinds and their [`counts`] (#2739, #2826): `None`
/// where the page draws from no kind, the source never synced and the
/// mirror holds none of its records, or the adapter draws nothing; the
/// source's row then stands alone. Where the counts cannot be read, the
/// rail is drawn from the records alone, as a component built against
/// 1.11.0 or earlier draws it. Off the async workers, as [`draw`].
pub(crate) async fn rail(
    pool: &PgPool,
    reads: &DrawReads,
    source: &Arc<dyn Source>,
    source_id: &str,
    role: &str,
) -> Option<knobas_source::page::PageRail> {
    let kinds = rail_kinds(source.as_ref(), role);
    if kinds.is_empty() {
        return None;
    }
    let (stamp, overrides) = tokio::join!(
        source_stamp(pool, source_id),
        knobas_core::state_colours::overrides(pool)
    );
    let overrides = overrides.ok();
    if let (Some(stamp), Some(overrides)) = (stamp, overrides.as_deref())
        && let Some(cached) = reads.caches.cached_rail(source_id, role, stamp, overrides)
    {
        return cached;
    }
    let paths = source.descriptor().payload_paths;
    let ((records, synced), counts) = tokio::join!(
        reads.newest(pool, source_id, &kinds),
        reads.counts(pool, source_id, &kinds, &paths)
    );
    if records.is_empty() && synced.is_none() {
        return None;
    }
    let (source, role_owned) = (Arc::clone(source), role.to_owned());
    let drawn = tokio::task::spawn_blocking(move || match counts {
        Some(counts) => source.rail_draw_with_counts(&role_owned, &records, &counts),
        None => source.rail_draw(&role_owned, &records),
    })
    .await
    .ok()?;
    if let (Some(stamp), Some(overrides)) = (stamp, overrides) {
        reads.caches.store_rail(
            source_id,
            role,
            StampRail {
                stamp,
                overrides,
                rail: drawn.clone(),
            },
        );
    }
    drawn
}

/// `address` drawn from the mirror's records of the page's kinds, and the
/// instant it is as of: the source's last sync, else `changed` (the change
/// instant the caller has read). Where the address shows an item (`shown`,
/// as [`shown`] read it, #3055), that item's record, its [`parent`] and its
/// [`children`] come first, whatever [`PAGE_DRAW_RECORDS`] and the page's
/// kinds, and the newest of each other kind the page draws after them, each
/// once: none of the item's own kind but itself. `None` where the page
/// draws from no kind, the source never synced and the mirror holds none
/// of its records, or the adapter draws nothing. The draw runs off the
/// async workers: it blocks on its own instance until it answers or its
/// deadline passes.
///
/// An address that names no item, a list, is drawn handed the mirror's
/// [`counts`] of the page's kinds beside its records (#3060,
/// [`Source::page_draw_with_counts`]), read beside them, as the rail's are,
/// and from the records alone where they cannot be read. One that names an
/// item draws no pills and reads no counts, whether or not the mirror holds
/// the item ([`names_item`]): one not synced yet, or gone, is handed the
/// other kinds' records as one it holds is, with none of its own kind.
pub(crate) async fn draw(
    pool: &PgPool,
    reads: &DrawReads,
    source: &Arc<dyn Source>,
    source_id: &str,
    address: &PageAddress,
    shown: Option<Shown>,
    changed: Option<DateTime<Utc>>,
) -> Option<(SourceView, DateTime<Utc>)> {
    let mut kinds = kinds(source.as_ref(), &address.page);
    if kinds.is_empty() {
        return None;
    }
    let paths = source.descriptor().payload_paths;
    let is_list = shown.is_none() && names_item(&paths, address).is_none();
    let is_item = shown.is_some();
    let src_stamp = if is_list || is_item {
        source_stamp(pool, source_id).await
    } else {
        None
    };
    if let Some(src_stamp) = src_stamp
        && let Some(cached) = reads
            .caches
            .cached_view(source_id, address, src_stamp, changed, is_list)
    {
        return Some(cached);
    }
    let (records, synced, counts) = match (shown, names_item(&paths, address)) {
        // An item the mirror does not hold: no counts, no kind of its own.
        (None, Some(own)) => {
            if let Some(extra) = item_extra_kinds(source.as_ref(), &address.page, own) {
                kinds = extra;
            }
            kinds.retain(|kind| kind != own);
            let (records, synced) = reads.newest(pool, source_id, &kinds).await;
            (records, synced, None)
        }
        // A list: the records, when the source synced and the counts, each
        // read once with a rail drawn beside it.
        (None, None) => {
            let list_kinds = list_kinds(source.as_ref(), address);
            let ((records, synced), counts) = tokio::join!(
                reads.newest(pool, source_id, &list_kinds),
                reads.counts(pool, source_id, &list_kinds, &paths)
            );
            (records, synced, counts)
        }
        (Some(shown), _) => {
            // Skip the shown item's own kind AND any `beside` kind already
            // resolved for this item (e.g. an Orchestra process's own BPMN
            // model) so unrelated large records of that kind are not copied
            // across WASM on every item draw. When `item_draws` names the
            // extra kinds for this item kind, fetch only those.
            let resolved_beside: std::collections::HashSet<&str> = shown
                .beside
                .records
                .iter()
                .map(|record| record.kind.as_str())
                .collect();
            if let Some(extra) =
                item_extra_kinds(source.as_ref(), &address.page, &shown.record.kind)
            {
                kinds = extra;
            }
            kinds.retain(|kind| {
                *kind != shown.record.kind && !resolved_beside.contains(kind.as_str())
            });
            // When the shown item's `opens_at.with` children overlap the draw's
            // kinds (e.g. a scenario address listing its child processes), also
            // pass mirror counts so list filter pills stay accurate on large
            // mirrors where `newest` is capped at PAGE_DRAW_RECORDS.
            let want_counts = shown.with.iter().any(|kind| kinds.contains(kind));
            let (parent, (newest, synced), counts) = tokio::join!(
                parent(pool, source_id, &paths, &shown),
                reads.newest(pool, source_id, &kinds),
                async {
                    if want_counts {
                        reads.counts(pool, source_id, &kinds, &paths).await
                    } else {
                        None
                    }
                }
            );
            let mut handed: std::collections::HashSet<String> = std::collections::HashSet::new();
            let records: Vec<PageRecord> = std::iter::once(shown.record)
                .chain(parent)
                .chain(shown.children)
                .chain(shown.beside.records)
                .chain(newest.iter().cloned())
                .filter(|record| handed.insert(record.id.clone()))
                .collect();
            (Arc::new(records), synced, counts)
        }
    };
    let at = synced.or(if records.is_empty() { None } else { changed })?;
    let (source, address_owned) = (Arc::clone(source), address.clone());
    let view = tokio::task::spawn_blocking(move || match counts {
        Some(counts) => source.page_draw_with_counts(&address_owned, &records, &counts),
        None => source.page_draw(&address_owned, &records),
    })
    .await
    .ok()??;
    if let Some(src_stamp) = src_stamp {
        reads.caches.store_view(
            source_id,
            address,
            StampView {
                source_stamp: src_stamp,
                changed,
                at,
                drawn_at: std::time::Instant::now(),
                view: view.clone(),
            },
        );
    }
    Some((view, at))
}

/// The list `address` drawn from the mirror as [`draw`] draws it, the
/// records of `list`'s kind its unread items alone (#3020), with the
/// instant it is as of. `None` where the page draws from no kind, nothing of
/// the kind can be read, the mirror never held anything of the source, or the
/// adapter draws nothing.
///
/// # Errors
///
/// The database's, where the unread items cannot be read.
pub(crate) async fn draw_unread(
    pool: &PgPool,
    reads: &DrawReads,
    source: &Arc<dyn Source>,
    source_id: &str,
    address: &PageAddress,
    list: &super::item_read::UnreadList,
) -> Result<Option<(SourceView, DateTime<Utc>)>, sqlx::Error> {
    let all_kinds = kinds(source.as_ref(), &address.page);
    if !all_kinds.contains(&list.of.kind) {
        return Ok(None);
    }
    let tab_kinds = list_kinds(source.as_ref(), address);
    let kinds = if tab_kinds.contains(&list.of.kind) {
        tab_kinds
    } else {
        all_kinds
    };
    let paths = source.descriptor().payload_paths;
    let others: Vec<String> = kinds
        .iter()
        .filter(|kind| **kind != list.of.kind)
        .cloned()
        .collect();
    let (unread, others, synced, changed, counts) = tokio::join!(
        super::item_read::records(pool, source.as_ref(), source_id, list),
        records(pool, source_id, &others),
        synced_at(pool, source_id),
        source_stamp(pool, source_id),
        reads.counts(pool, source_id, &kinds, &paths)
    );
    // As of the last sync, else of the mirror's last change, as [`draw`].
    let (Some(unread), Some(at)) = (unread?, synced.or(changed)) else {
        return Ok(None);
    };
    // The narrowed kind first: the others are what its rows stand under.
    let records: Vec<PageRecord> = unread.into_iter().chain(others).collect();
    let (source, address) = (Arc::clone(source), address.clone());
    let view = tokio::task::spawn_blocking(move || match counts {
        Some(counts) => source.page_draw_with_counts(&address, &records, &counts),
        None => source.page_draw(&address, &records),
    })
    .await
    .ok()
    .flatten();
    Ok(view.map(|view| (view, at)))
}

#[cfg(test)]
mod tests {
    /// The mirror's counts (#2826) are every live item of the kinds, by
    /// the key of the parent each names (an object, or the last of a chain)
    /// and by its chip's tone with the reader's tone for a word over it; a
    /// tombstone is left out, and an item naming no parent or drawing no
    /// tone is counted under none. Counted as the records are by the rule in
    /// `RecordCount::of`.
    #[tokio::test]
    async fn the_mirror_s_counts_are_by_parent_and_tone_with_the_reader_s_tones() {
        use knobas_source::page::RecordCount;
        use knobas_source::{KindPaths, ParentPath, PayloadPath, StatePath, StateValue, Tone};
        let pool = knobas_db::test_util::test_pool().await;
        knobas_db::migrate::run(&pool).await.expect("migrations");
        let pid = std::process::id();
        let (source, kind) = (format!("draw-count-{pid}"), format!("job-{pid}"));
        let payloads = [
            (
                serde_json::json!({"lane": {"key": "a"}, "state": "failed"}),
                false,
            ),
            (
                serde_json::json!({"lane": [{"key": "b"}, {"key": "a"}], "state": "failed"}),
                false,
            ),
            (
                serde_json::json!({"lane": {"key": "a"}, "state": "waiting"}),
                false,
            ),
            (
                serde_json::json!({"lane": {"key": "b"}, "state": "running"}),
                false,
            ),
            (
                serde_json::json!({"lane": {"key": " "}, "state": "lost"}),
                false,
            ),
            (
                serde_json::json!({"lane": {"key": "a"}, "state": "failed"}),
                true,
            ),
        ];
        for (n, (payload, tombstoned)) in payloads.iter().enumerate() {
            let id = format!("{source}:{n}");
            sqlx::query(
                "insert into knobas.entity (id, kind, deleted_at)
                 values ($1, $2, case when $3 then now() end)",
            )
            .bind(&id)
            .bind(&kind)
            .bind(tombstoned)
            .execute(&pool)
            .await
            .unwrap();
            sqlx::query(
                "insert into sync.item (entity_id, source_id, kind, payload) values ($1, $2, $3, $4)",
            )
            .bind(&id)
            .bind(&source)
            .bind(&kind)
            .bind(payload)
            .execute(&pool)
            .await
            .unwrap();
        }
        // The reader draws `waiting` as an error.
        sqlx::query(
            "insert into knobas.state_tone (kind, word, tone) values ($1, 'waiting', 'err')",
        )
        .bind(&kind)
        .execute(&pool)
        .await
        .unwrap();
        let paths = [KindPaths {
            kind: kind.clone(),
            parent: vec![ParentPath {
                kind: "lane".into(),
                at: PayloadPath::of(["lane"]),
                names: Vec::new(),
                key: vec![PayloadPath::of(["key"])],
            }],
            state: vec![StatePath {
                at: PayloadPath::of(["state"]),
                open: false,
                text_at: None,
                values: vec![
                    StateValue::of("running", Tone::Info),
                    StateValue::of("waiting", Tone::Warn),
                    StateValue::of("failed", Tone::Err),
                ],
            }],
            ..KindPaths::default()
        }];
        let kinds = [kind.clone(), "nothing".to_owned()];
        let counted = super::counts(&pool, &source, &kinds, &paths).await;
        sqlx::query("delete from knobas.state_tone where kind = $1")
            .bind(&kind)
            .execute(&pool)
            .await
            .unwrap();
        let count = |parent: Option<&str>, tone, count| RecordCount {
            kind: kind.clone(),
            parent: parent.map(|key| format!("{source}:{key}")),
            tone,
            count,
        };
        assert_eq!(
            counted.expect("counted"),
            [
                count(None, None, 1),
                count(Some("a"), Some(Tone::Err), 3),
                count(Some("b"), Some(Tone::Info), 1),
            ]
        );
    }

    /// The counts are kept, not read from the payloads (#2828): a reader's
    /// tone for a word moves the kept count at once, with no recount, and
    /// a change written past the engine stays out of them until the kind is
    /// counted again, as a run that changed the mirror counts it.
    #[tokio::test]
    async fn the_kept_counts_take_the_reader_s_tones_without_a_recount() {
        use knobas_source::page::RecordCount;
        use knobas_source::{KindPaths, PayloadPath, StatePath, StateValue, Tone};
        let pool = knobas_db::test_util::test_pool().await;
        knobas_db::migrate::run(&pool).await.expect("migrations");
        let pid = std::process::id();
        let (source, kind) = (format!("kept-count-{pid}"), format!("kept-{pid}"));
        for (n, state) in ["waiting", "waiting", "failed"].iter().enumerate() {
            let id = format!("{source}:{n}");
            sqlx::query("insert into knobas.entity (id, kind) values ($1, $2)")
                .bind(&id)
                .bind(&kind)
                .execute(&pool)
                .await
                .unwrap();
            sqlx::query(
                "insert into sync.item (entity_id, source_id, kind, payload) values ($1, $2, $3, $4)",
            )
            .bind(&id)
            .bind(&source)
            .bind(&kind)
            .bind(serde_json::json!({ "state": state }))
            .execute(&pool)
            .await
            .unwrap();
        }
        let paths = [KindPaths {
            kind: kind.clone(),
            state: vec![StatePath {
                at: PayloadPath::of(["state"]),
                open: false,
                text_at: None,
                values: vec![
                    StateValue::of("waiting", Tone::Warn),
                    StateValue::of("failed", Tone::Err),
                ],
            }],
            ..KindPaths::default()
        }];
        let kinds = [kind.clone()];
        let count = |tone, count| RecordCount {
            kind: kind.clone(),
            parent: None,
            tone: Some(tone),
            count,
        };
        assert_eq!(
            super::counts(&pool, &source, &kinds, &paths).await,
            Some(vec![count(Tone::Warn, 2), count(Tone::Err, 1)]),
            "the first read counts the kind"
        );

        // Written past the engine: no run, no refresh, so no recount.
        sqlx::query("update knobas.entity set deleted_at = now() where id = $1")
            .bind(format!("{source}:0"))
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(
            "insert into knobas.state_tone (kind, word, tone) values ($1, 'waiting', 'err')",
        )
        .bind(&kind)
        .execute(&pool)
        .await
        .unwrap();
        let overridden = super::counts(&pool, &source, &kinds, &paths).await;
        knobas_sync::kind_count::recount(&pool, &source)
            .await
            .unwrap();
        let recounted = super::counts(&pool, &source, &kinds, &paths).await;
        sqlx::query("delete from knobas.state_tone where kind = $1")
            .bind(&kind)
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(
            overridden,
            Some(vec![count(Tone::Err, 3)]),
            "the reader's red moves the kept count, as it stood"
        );
        assert_eq!(
            recounted,
            Some(vec![count(Tone::Err, 2)]),
            "counted again, the tombstone is left out"
        );
    }

    /// The kinds' records are merged newest first, by the item's own
    /// instant else when the sync last wrote it (#3054), ties by id, with no
    /// tombstone among them and a kind named twice handed once (#2823). When
    /// a run last saw an item (`synced_at`) orders nothing.
    #[tokio::test]
    async fn the_kinds_records_are_handed_newest_first_and_live_only() {
        let pool = knobas_db::test_util::test_pool().await;
        knobas_db::migrate::run(&pool).await.expect("migrations");
        let source = format!("draw-merge-{}", std::process::id());
        // (key, kind, item instant in hours before noon, written hours
        // before noon, tombstoned): `p3` and `s2` stand at the same instant,
        // so the id breaks their tie. Every one was last seen at noon.
        let items: [(&str, &str, Option<i32>, i32, bool); 6] = [
            ("p1", "process", Some(1), 9, false),
            ("s1", "scenario", Some(2), 9, false),
            ("p2", "process", None, 3, false),
            ("s2", "scenario", Some(4), 9, false),
            ("p3", "process", Some(4), 9, false),
            ("p0", "process", Some(0), 9, true),
        ];
        for (key, kind, at, written, tombstoned) in items {
            let id = format!("{source}:{key}");
            sqlx::query(
                "insert into knobas.entity (id, kind, deleted_at)
                 values ($1, $2, case when $3 then now() end)",
            )
            .bind(&id)
            .bind(kind)
            .bind(tombstoned)
            .execute(&pool)
            .await
            .unwrap();
            sqlx::query(
                "insert into sync.item
                        (entity_id, source_id, kind, payload, item_updated_at, changed_at, synced_at)
                 values ($1, $2, $3, '{}',
                         timestamptz '2026-12-01T12:00:00Z' - make_interval(hours => $4),
                         timestamptz '2026-12-01T12:00:00Z' - make_interval(hours => $5),
                         timestamptz '2026-12-01T12:00:00Z')",
            )
            .bind(&id)
            .bind(&source)
            .bind(kind)
            .bind(at)
            .bind(written)
            .execute(&pool)
            .await
            .unwrap();
        }
        let kinds = ["scenario", "process", "scenario"].map(String::from);
        let handed: Vec<String> = super::records(&pool, &source, &kinds)
            .await
            .into_iter()
            .map(|record| {
                record
                    .id
                    .trim_start_matches(&format!("{source}:"))
                    .to_owned()
            })
            .collect();
        assert_eq!(handed, ["p1", "s1", "p2", "p3", "s2"]);
    }

    /// Askers of one source and kinds at once share the first one's read
    /// (#3060, #3064), and once it lands it is no longer under way.
    #[tokio::test]
    async fn askers_at_once_share_one_read_which_goes_when_it_lands() {
        let reads = super::UnderWay::<u32>::default();
        let kinds = ["transfer".to_owned()];
        let (answer, answered) = tokio::sync::oneshot::channel::<u32>();
        let first = reads.read("yard", &kinds, async move { answered.await.unwrap() });
        let second = reads.read("yard", &kinds, async { 2 });
        let lands = async move {
            tokio::task::yield_now().await;
            answer.send(1).unwrap();
        };
        let (first, second, ()) = tokio::join!(first, second, lands);
        assert_eq!(
            (first, second),
            (1, 1),
            "the second asker awaits the first's read"
        );
        assert!(reads.reads().is_empty(), "nothing is kept past the read");
        assert_eq!(reads.read("yard", &kinds, async { 3 }).await, 3);
    }

    /// An asker that stops asking before its read lands, as a cancelled
    /// call does, takes the read out of those under way: a later asker reads
    /// anew rather than awaiting a read nobody polls.
    #[tokio::test]
    async fn a_read_whose_asker_stops_asking_is_no_longer_under_way() {
        let reads = super::UnderWay::<u32>::default();
        let kinds = ["transfer".to_owned()];
        let (_never, pending) = tokio::sync::oneshot::channel::<u32>();
        let asked = reads.read("yard", &kinds, async move { pending.await.unwrap_or(1) });
        let short = std::time::Duration::from_millis(20);
        assert!(
            tokio::time::timeout(short, asked).await.is_err(),
            "still reading"
        );
        assert!(reads.reads().is_empty(), "the read went with its asker");
        let later = reads.read("yard", &kinds, async { 2 });
        assert_eq!(
            tokio::time::timeout(std::time::Duration::from_secs(5), later).await,
            Ok(2),
            "a later asker reads anew"
        );
    }
}
