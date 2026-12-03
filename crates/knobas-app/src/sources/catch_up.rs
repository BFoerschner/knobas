//! **A watch brings the mirror up to date** (spec #2719, #2746, ADR-0067,
//! ADR-0031 as amended 2026-12-01).
//!
//! After a watch's read of an adapter page, the shell hands over the rows on
//! screen that name an item: the item's id, which the row says
//! (`TableRow::entity`; the shell derives none), and the state its state cell
//! shows. Each is compared with the mirror, and an item the mirror lacks, or
//! holds in another state than the row shows, is [refreshed](super::refresh)
//! so the launcher and the nav's counts are current while the reader looks.
//!
//! - **The background lane, never beside a run.** Every refresh goes behind
//!   (`knobas_http::behind`) under [`Lock::Try`]: a run of the source holding
//!   its lock stops the catch-up with nothing read, and the run brings the
//!   items. It never waits for a run and never makes one stand aside.
//! - **Only a kind the adapter reads one item of.** An item the mirror holds
//!   is judged by its kind ([`SourceDescriptor::refreshes_kind`]). One it
//!   lacks has no kind yet: it is asked for only where every kind the page
//!   draws from (`RolePage::draws`), else every kind the adapter declares, is
//!   read one at a time. Otherwise nothing is asked and the next run brings
//!   it.
//! - **Bounded.** At most [`CATCH_UP_MOST`] items a read, one after another,
//!   in the rows' order; the next read goes on where this one stopped. A
//!   failed refresh is only a failed read: it ends this catch-up and is
//!   tried again at the next read.
//! - **No loop.** A refresh that did not bring the item into the mirror as
//!   the row shows it (the source has it no longer, its keep time is past,
//!   or the row's word for its state is not the mirror's) is remembered with
//!   the state the row showed ([`Tried`]), and asked again only once the row
//!   shows another. An expired item (`knobas.entity.expired`, ADR-0068) is
//!   held: it is compared by its state as a live one is, so a row that still
//!   lists a finished item past its keep time asks nothing.
//!
//! The watch writes nothing itself: the refresh is the one path that puts a
//! single item into the mirror outside a run.

use std::collections::{HashMap, HashSet, VecDeque};

use knobas_core::entity::EntityRef;
use knobas_core::payload::{StatePath, at, resolve_state};
use knobas_source::SourceDescriptor;
use knobas_sync::refresh::{Lock, RefreshError, RefreshOutcome};

use super::SourcesState;

/// The most items one read's catch-up refreshes.
pub const CATCH_UP_MOST: usize = 4;

/// The most rows one read hands over: a screen's worth and more.
pub const SEEN_MOST: usize = 200;

/// How many items [`Tried`] remembers, oldest let go first.
const TRIED_MOST: usize = 4096;

/// A row on screen after a watch's read that names an item.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "sources.ts")]
pub struct SeenRow {
    /// The item the row is, as an entity id (`TableRow::entity`).
    pub entity: String,
    /// The word the row's state cell shows (`ViewValue::State::word`);
    /// `None` for a row with no state cell, which is compared only by
    /// whether the mirror holds the item.
    #[serde(default)]
    pub state: Option<String>,
}

/// What one catch-up did.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[ts(export_to = "sources.ts")]
pub struct CaughtUp {
    /// The items a refresh was asked for, in order, whatever each answered.
    pub asked: Vec<String>,
    /// A run of the source held its lock: nothing more was read.
    pub run_in_flight: bool,
}

/// The items a catch-up refreshed that the mirror still does not hold as
/// their rows show, with the state the row showed: not asked again while the
/// row shows it. Held in the app's [`LiveSources`](super::live::LiveSources),
/// dropped with its source.
#[derive(Debug, Default)]
pub struct Tried {
    states: HashMap<String, Option<String>>,
    order: VecDeque<String>,
}

impl Tried {
    fn holds(&self, entity: &str, state: Option<&String>) -> bool {
        self.states
            .get(entity)
            .is_some_and(|tried| tried.as_ref() == state)
    }

    fn remember(&mut self, entity: &str, state: Option<String>) {
        if self.states.insert(entity.to_owned(), state).is_none() {
            self.order.push_back(entity.to_owned());
        }
        while self.order.len() > TRIED_MOST {
            if let Some(oldest) = self.order.pop_front() {
                self.states.remove(&oldest);
            }
        }
    }

    fn forget(&mut self, entity: &str) {
        if self.states.remove(entity).is_some() {
            self.order.retain(|one| one != entity);
        }
    }

    /// Forget every item of source `source_id`.
    pub(crate) fn forget_source(&mut self, source_id: &str) {
        let prefix = format!("{source_id}:");
        self.states.retain(|entity, _| !entity.starts_with(&prefix));
        self.order.retain(|entity| !entity.starts_with(&prefix));
    }
}

/// The instant each item a catch-up refreshed was left stamped at in the
/// mirror (#2770): the read the catch-up followed already showed what that
/// refresh brought, so it is no change of the source's items after the read
/// ([`super::page_draw::changed_at`]). A later run or refresh stamps the item
/// anew, and from then it counts again. Held in the app's
/// [`LiveSources`](super::live::LiveSources), dropped with its source.
#[derive(Debug, Default)]
pub struct Caught {
    stamps: HashMap<String, chrono::DateTime<chrono::Utc>>,
    order: VecDeque<String>,
}

impl Caught {
    fn remember(&mut self, entity: &str, stamp: chrono::DateTime<chrono::Utc>) {
        if self.stamps.insert(entity.to_owned(), stamp).is_none() {
            self.order.push_back(entity.to_owned());
        }
        while self.order.len() > TRIED_MOST {
            if let Some(oldest) = self.order.pop_front() {
                self.stamps.remove(&oldest);
            }
        }
    }

    /// Each item of source `source_id` a catch-up refreshed, with the
    /// instant the refresh left it stamped at.
    pub(crate) fn of(&self, source_id: &str) -> Vec<(String, chrono::DateTime<chrono::Utc>)> {
        let prefix = format!("{source_id}:");
        self.stamps
            .iter()
            .filter(|(entity, _)| entity.starts_with(&prefix))
            .map(|(entity, stamp)| (entity.clone(), *stamp))
            .collect()
    }

    /// Forget every item of source `source_id`.
    pub(crate) fn forget_source(&mut self, source_id: &str) {
        let prefix = format!("{source_id}:");
        self.stamps.retain(|entity, _| !entity.starts_with(&prefix));
        self.order.retain(|entity| !entity.starts_with(&prefix));
    }
}

/// What the mirror holds of one item.
#[derive(Debug, Clone)]
pub(crate) struct Mirrored {
    pub(crate) kind: String,
    pub(crate) payload: serde_json::Value,
    /// Live, or tombstoned as expired: either way the mirror holds it.
    pub(crate) held: bool,
}

/// Whether `state`, the word a row shows, is the state the mirror's
/// `payload` holds: the chip's text or a value at one of the kind's state
/// paths, trimmed, in any case. A value no declared entry names still counts:
/// the mirror holding `queued` where the row shows `running` is another
/// state. A kind with no state, a row with none, or a payload with nothing at
/// its state paths compares equal: only a missing item is judged.
pub(crate) fn agrees(
    state: Option<&str>,
    payload: &serde_json::Value,
    candidates: &[StatePath],
) -> bool {
    let Some(word) = state.map(str::trim).filter(|word| !word.is_empty()) else {
        return true;
    };
    let same = |one: &str| one.trim().to_lowercase() == word.to_lowercase();
    let values: Vec<&str> = candidates
        .iter()
        .filter_map(|candidate| at(payload, &candidate.at)?.as_str())
        .filter(|value| !value.trim().is_empty())
        .collect();
    let chip = resolve_state(payload, candidates);
    if chip.is_none() && values.is_empty() {
        return true;
    }
    chip.is_some_and(|chip| same(&chip.text)) || values.into_iter().any(same)
}

/// Whether a refresh is asked for `row`, given what the mirror holds of it:
/// the decision, apart from the lock and the bound.
pub(crate) fn wanted(
    row: &SeenRow,
    mirrored: Option<&Mirrored>,
    descriptor: &SourceDescriptor,
    page_kinds: &[String],
    tried: &mut Tried,
) -> bool {
    if let Some(held) = mirrored.filter(|one| one.held) {
        let candidates: &[StatePath] = descriptor
            .payload_paths
            .iter()
            .find(|paths| paths.kind == held.kind)
            .map_or(&[], |paths| paths.state.as_slice());
        if agrees(row.state.as_deref(), &held.payload, candidates) {
            tried.forget(&row.entity);
            return false;
        }
    }
    if tried.holds(&row.entity, row.state.as_ref()) {
        return false;
    }
    match mirrored {
        Some(known) => descriptor.refreshes_kind(&known.kind),
        None => lacking_refreshes(descriptor, page_kinds),
    }
}

/// Whether an item the mirror never held, whose kind is not known, may be
/// asked of the source: every kind it could be is read one at a time.
fn lacking_refreshes(descriptor: &SourceDescriptor, page_kinds: &[String]) -> bool {
    let kinds: Vec<&str> = if page_kinds.is_empty() {
        descriptor
            .entity_kinds
            .iter()
            .map(|info| info.id.as_str())
            .collect()
    } else {
        page_kinds.iter().map(String::as_str).collect()
    };
    !kinds.is_empty() && kinds.iter().all(|kind| descriptor.refreshes_kind(kind))
}

/// The catch-up after a watch's read of source `source_id`'s page `page`
/// (the custom role): `rows` are the rows on screen that name an item, top
/// first. See the module's notes.
///
/// # Errors
///
/// `not_found` for a source id no source is configured under, and the
/// build's failures, as a page's read answers them. A refresh that fails
/// ends the catch-up and is no error.
pub async fn catch_up(
    state: &SourcesState,
    source_id: &str,
    page: &str,
    rows: Vec<SeenRow>,
) -> Result<CaughtUp, crate::IpcError> {
    knobas_http::behind(catch_up_behind(state, source_id, page, rows)).await
}

async fn catch_up_behind(
    state: &SourcesState,
    source_id: &str,
    page: &str,
    rows: Vec<SeenRow>,
) -> Result<CaughtUp, crate::IpcError> {
    let mut seen = HashSet::new();
    let rows: Vec<SeenRow> = rows
        .into_iter()
        .filter(|row| {
            EntityRef::parse(&row.entity).is_ok_and(|entity| entity.namespace == source_id)
                && seen.insert(row.entity.clone())
        })
        .take(SEEN_MOST)
        .collect();
    let mut caught = CaughtUp::default();
    if rows.is_empty() {
        return Ok(caught);
    }
    let lent = state
        .live
        .source_of(
            &state.pool,
            &state.secrets,
            &state.registry,
            source_id.to_owned(),
        )
        .await
        .map_err(|error| super::to_ipc(&error, Some(source_id)))?;
    let descriptor = lent.source.descriptor();
    if !descriptor.refreshes() {
        return Ok(caught);
    }
    let page_kinds = super::page_draw::kinds(lent.source.as_ref(), page);
    let mirror = mirrored(&state.pool, source_id, &rows).await?;
    let asks: Vec<SeenRow> = {
        let mut tried = state.live.tried();
        rows.into_iter()
            .filter(|row| {
                wanted(
                    row,
                    mirror.get(&row.entity),
                    &descriptor,
                    &page_kinds,
                    &mut tried,
                )
            })
            .take(CATCH_UP_MOST)
            .collect()
    };
    for row in asks {
        let read = super::refresh::refresh(&state.scheduler, &row.entity, None, Lock::Try).await;
        match read {
            Ok(RefreshOutcome::RunInFlight) => {
                caught.run_in_flight = true;
                break;
            }
            Ok(_) => {
                caught.asked.push(row.entity.clone());
                if let Some(stamp) = stamped(&state.pool, &row.entity).await {
                    state.live.caught().remember(&row.entity, stamp);
                }
                state.live.tried().remember(&row.entity, row.state);
            }
            Err(RefreshError::Build(_) | RefreshError::Sync(_)) => {
                // A failed read: asked, nothing remembered, so the next
                // read tries it again; the rest wait for that read too.
                caught.asked.push(row.entity);
                break;
            }
            Err(_) => break,
        }
    }
    Ok(caught)
}

/// The instant the mirror's copy of `entity` was last stamped or
/// tombstoned, as [`super::page_draw::changed_at`] reads it.
async fn stamped(pool: &sqlx::PgPool, entity: &str) -> Option<chrono::DateTime<chrono::Utc>> {
    sqlx::query_scalar::<_, Option<chrono::DateTime<chrono::Utc>>>(
        "select greatest(i.synced_at, e.deleted_at)
           from sync.item i join knobas.entity e on e.id = i.entity_id
          where i.entity_id = $1",
    )
    .bind(entity)
    .fetch_optional(pool)
    .await
    .ok()
    .flatten()
    .flatten()
}

/// What the mirror holds of `rows`' items, by entity id.
async fn mirrored(
    pool: &sqlx::PgPool,
    source_id: &str,
    rows: &[SeenRow],
) -> Result<HashMap<String, Mirrored>, crate::IpcError> {
    let ids: Vec<&str> = rows.iter().map(|row| row.entity.as_str()).collect();
    let found: Vec<(String, String, serde_json::Value, bool)> = sqlx::query_as(
        "select i.entity_id, i.kind, i.payload, e.deleted_at is null or e.expired
           from sync.item i join knobas.entity e on e.id = i.entity_id
          where i.source_id = $1 and i.entity_id = any($2)",
    )
    .bind(source_id)
    .bind(&ids)
    .fetch_all(pool)
    .await
    .map_err(|error| crate::IpcError::internal(error.to_string()))?;
    Ok(found
        .into_iter()
        .map(|(id, kind, payload, held)| {
            (
                id,
                Mirrored {
                    kind,
                    payload,
                    held,
                },
            )
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use knobas_source::{Capability, KindInfo, KindPaths, PayloadPath, StateValue};
    use knobas_sync::scheduler::AdapterRegistry;
    use serde_json::json;

    fn kind(id: &str, refreshes: bool) -> KindInfo {
        KindInfo {
            id: id.into(),
            label: id.into(),
            plural: id.into(),
            monogram: "XX".into(),
            full_sync_exhaustive: false,
            refreshes,
            title_stays_in_mirror: false,
        }
    }

    /// A source of `transfer` (read one at a time) and `lane` as `lane`
    /// says, whose transfer's state is at `state`.
    fn descriptor(lane: bool) -> SourceDescriptor {
        let mut descriptor = bare();
        descriptor.capabilities = vec![Capability::Refresh];
        descriptor.entity_kinds = vec![kind("transfer", true), kind("lane", lane)];
        descriptor.payload_paths = vec![KindPaths {
            kind: "transfer".into(),
            state: vec![StatePath {
                at: PayloadPath::of(["state"]),
                values: ["running", "done"]
                    .into_iter()
                    .map(|value| StateValue {
                        value: json!(value),
                        text: (value == "done").then(|| "Done and dusted".to_owned()),
                        tone: None,
                    })
                    .collect(),
                ..StatePath::default()
            }],
            ..KindPaths::default()
        }];
        descriptor
    }

    /// The mock's template with nothing of its own: no capability, kind or
    /// path.
    fn bare() -> SourceDescriptor {
        let mut descriptor = crate::sources::Registry::for_process()
            .descriptors()
            .into_iter()
            .find(|d| d.adapter_kind == "mock")
            .expect("the mock is compiled in");
        descriptor.capabilities.clear();
        descriptor.entity_kinds.clear();
        descriptor.payload_paths.clear();
        descriptor.roles.clear();
        descriptor
    }

    fn row(entity: &str, state: Option<&str>) -> SeenRow {
        SeenRow {
            entity: entity.into(),
            state: state.map(str::to_owned),
        }
    }

    fn held(kind: &str, state: &str) -> Mirrored {
        Mirrored {
            kind: kind.into(),
            payload: json!({ "state": state }),
            held: true,
        }
    }

    #[test]
    fn a_row_agrees_with_the_mirror_by_the_value_or_the_chips_word_in_any_case() {
        let d = descriptor(true);
        let paths = &d.payload_paths[0].state;
        let payload = json!({ "state": "done" });
        assert!(agrees(Some("done"), &payload, paths));
        assert!(agrees(Some(" Done and dusted "), &payload, paths));
        assert!(agrees(Some("DONE"), &payload, paths));
        assert!(!agrees(Some("running"), &payload, paths));
        assert!(agrees(None, &payload, paths), "a row with no state");
        assert!(
            agrees(Some("running"), &payload, &[]),
            "a kind with no state"
        );
        let undeclared = json!({ "state": "queued" });
        assert!(
            !agrees(Some("running"), &undeclared, paths),
            "a value no entry names is still another state"
        );
        assert!(agrees(Some("Queued"), &undeclared, paths));
        assert!(
            agrees(Some("running"), &json!({ "title": "x" }), paths),
            "nothing at the state path"
        );
    }

    #[test]
    fn a_held_item_in_the_rows_state_is_asked_nothing_and_another_state_is_asked() {
        let d = descriptor(true);
        let mut tried = Tried::default();
        let same = held("transfer", "running");
        assert!(!wanted(
            &row("y:t1", Some("running")),
            Some(&same),
            &d,
            &[],
            &mut tried
        ));
        assert!(wanted(
            &row("y:t1", Some("done")),
            Some(&same),
            &d,
            &[],
            &mut tried
        ));
        let expired = Mirrored {
            held: true,
            ..held("transfer", "done")
        };
        assert!(!wanted(
            &row("y:t1", Some("done")),
            Some(&expired),
            &d,
            &[],
            &mut tried
        ));
        let gone = Mirrored {
            held: false,
            ..held("transfer", "done")
        };
        assert!(
            wanted(&row("y:t1", Some("done")), Some(&gone), &d, &[], &mut tried),
            "a tombstone is lacked"
        );
    }

    #[test]
    fn only_a_kind_the_adapter_reads_one_item_of_is_asked() {
        let mut tried = Tried::default();
        // A lane has no state, so only one the mirror holds no live copy of is
        // judged: by its kind.
        let lane = Mirrored {
            held: false,
            ..held("lane", "x")
        };
        assert!(!wanted(
            &row("y:l1", Some("y")),
            Some(&held("lane", "x")),
            &descriptor(true),
            &[],
            &mut tried
        ));
        let no_lanes = descriptor(false);
        assert!(!wanted(
            &row("y:l1", Some("y")),
            Some(&lane),
            &no_lanes,
            &[],
            &mut tried
        ));
        assert!(wanted(
            &row("y:l1", Some("y")),
            Some(&lane),
            &descriptor(true),
            &[],
            &mut tried
        ));
        // One the mirror lacks has no kind: the page's kinds say, else all.
        assert!(
            !wanted(&row("y:t9", None), None, &no_lanes, &[], &mut tried),
            "a lane may not be read"
        );
        assert!(wanted(
            &row("y:t9", None),
            None,
            &no_lanes,
            &["transfer".into()],
            &mut tried
        ));
        assert!(!wanted(
            &row("y:t9", None),
            None,
            &no_lanes,
            &["lane".into()],
            &mut tried
        ));
        let mut none = bare();
        none.entity_kinds = vec![kind("transfer", true)];
        assert!(
            !wanted(&row("y:t9", None), None, &none, &[], &mut tried),
            "no refresh at all"
        );
    }

    #[test]
    fn a_tried_item_waits_for_its_row_to_show_another_state() {
        let d = descriptor(true);
        let mut tried = Tried::default();
        tried.remember("y:t9", Some("running".into()));
        assert!(!wanted(
            &row("y:t9", Some("running")),
            None,
            &d,
            &[],
            &mut tried
        ));
        assert!(wanted(
            &row("y:t9", Some("done")),
            None,
            &d,
            &[],
            &mut tried
        ));
        // The mirror catching up forgets it, so a later move is asked again.
        tried.remember("y:t1", Some("done".into()));
        assert!(!wanted(
            &row("y:t1", Some("running")),
            Some(&held("transfer", "running")),
            &d,
            &[],
            &mut tried
        ));
        assert!(!tried.holds("y:t1", Some(&"done".to_owned())));
        tried.forget_source("y");
        assert!(!tried.holds("y:t9", Some(&"running".to_owned())));
    }

    #[test]
    fn the_memory_is_bounded() {
        let mut tried = Tried::default();
        for n in 0..=TRIED_MOST {
            tried.remember(&format!("y:{n}"), None);
        }
        assert!(!tried.holds("y:0", None), "the oldest went");
        assert!(tried.holds(&format!("y:{TRIED_MOST}"), None));
        assert_eq!(tried.states.len(), TRIED_MOST);
    }
}
