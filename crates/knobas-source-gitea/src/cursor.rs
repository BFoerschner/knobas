//! The incremental position: one watermark set per repository, in a versioned
//! envelope (interfaces §4.1 -- "an unrecognised version means full sync").

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};

/// Bump when the meaning of a field changes, or when what the adapter emits
/// for an unchanged record changes; an older knobas then reads the cursor as
/// unrecognised and syncs in full, which is the safe direction.
///
/// **2** since issue #595 changed what a branch and a commit store: the payload
/// gained a `repository: { full_name, name }` object, which `under:` reads, and
/// `body_text` lost the repository's name. No field of this envelope changed
/// meaning, but an incremental run re-emits only branches whose head moved and
/// commits past the watermark, so an install upgraded in place would keep the
/// old payload on every row it had already mirrored (issue #610). Bumping is
/// the whole upgrade plan, as it was for Jira's #345: a stored version-1 cursor
/// stops parsing, and each Gitea source does one backfill (a full sync), which
/// re-emits every branch and the commits inside `commits_per_repo` in the new
/// shape and comes back with a version-2 cursor. Commits beyond the newest
/// `commits_per_repo` are never fetched again, so they keep the old payload and
/// `under:` misses them. That limit comes from the budget (which is why ADR-0003
/// records `commit` as non-exhaustive), and rewriting those rows would need its
/// own ruling.
///
/// **3** since issue #718 added the repository's `default_branch` to that
/// `repository` object, which the Code tile reads off a branch, and
/// [`RepoCursor::default_branch`] beside it. Same upgrade plan: a version-2
/// cursor stops parsing and the first run is a backfill. A commit beyond the
/// budget keeps the version-2 object, which nothing reads a default off.
///
/// **4** since issue #2455 writes each comment's text under its author's line
/// in the `body_text` of a pull request and a ticket. Same upgrade plan: the
/// first run is a backfill, which rewrites each one it emits. A pull request
/// beyond `prs_per_repo` keeps its old text, whose excerpts name no place.
///
/// **5** since issue #2683 writes the thread and the accounts it mentions
/// into a pull request's and a ticket's `knobas` object, which the Inbox's
/// *mentioned* rule reads in place of a search of the text. Same upgrade
/// plan: the first run is a backfill, which rewrites each one it emits. A
/// pull request beyond `prs_per_repo` keeps its old payload, and its
/// mentions do not reach the Inbox until it moves.
///
/// **The next bump, if it changes only the payload**, also reads the previous
/// version's `pulls_updated_to` as what the first run owes
/// (`sync::PullsFrom::owed`, #3153), in the same pull request. A position of
/// another version is not read, because a bump says a field may mean
/// something else. So that run forgets the pull requests changed beyond
/// `prs_per_repo` since the last sync, and one merged there stays open in the
/// mirror. An update after weeks away is when that happens.
pub(crate) const CURSOR_VERSION: u32 = 5;

/// Where the next run resumes, per repository.
///
/// # Why per-branch head shas rather than one digest
///
/// Interfaces §4.2 sketches this envelope with a `branches_hash`. This adapter
/// stores the heads themselves instead -- `{"main": "<sha>", …}` -- because the
/// cursor is adapter-defined (§4.1, ruling B2) and the heads buy two things a
/// digest cannot:
///
/// * **Commits are fetched only for branches that moved.** Gitea's branch
///   listing has no incremental filter, so every run sees every head anyway; a
///   digest only says "something in this repository changed", which would mean
///   re-walking every branch's commits on every push. Twenty repositories with
///   eight branches each is 200 requests a run instead of about 40.
/// * **A deleted branch can be tombstoned mid-cycle.** A name that was in the
///   cursor and is not in the listing is gone, and `SyncItem { deleted: true }`
///   says so now rather than at the next full sync -- links point at branches
///   (spec §5a), and a dead link is worse than a missing one.
///
/// The cost is roughly 55 bytes per branch in `source_config.cursor`, bounded
/// by the `owners`/`repos` allowlist.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct GiteaCursor {
    pub v: u32,
    /// When the repository set in this cursor was last observed. Diagnostic in
    /// M1; reserved for skipping the listing on close-together runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repos_listed_at: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub repos: BTreeMap<String, RepoCursor>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct RepoCursor {
    /// The `updated_at` the repository entity was last emitted with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo_updated_at: Option<DateTime<Utc>>,
    /// [`knobas_source::fingerprint`] of the repository record last emitted (#764):
    /// an edit inside the second the previous run read it leaves
    /// `repo_updated_at` where it was, and this is what still sees it.
    /// Absent in a cursor from before #764, which re-emits the repository
    /// once rather than costing a version bump.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo_fingerprint: Option<String>,
    /// The newest pull-request `updated_at` delivered so far, with
    /// everything before it delivered too. While [`Self::pulls_catching_up`]
    /// is set, records between the two are still to read (#1624); this field
    /// does not move until they are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pulls_updated_to: Option<DateTime<Utc>>,
    /// The pull requests sitting exactly on that instant, already delivered:
    /// number -> [`crate::fingerprint::of_pull`] of the record as delivered.
    ///
    /// Gitea's timestamps have one-second resolution, so a strict `>` boundary
    /// would drop a pull request updated in the same second as the newest one.
    /// The walk therefore re-reads the watermark second, and this map is what
    /// keeps that re-read from re-delivering them on every idle run.
    ///
    /// **Keyed by number, valued by fingerprint (#764).** Until #764 this was
    /// `pulls_at_watermark`, a list of numbers, and a pull request merged in
    /// the same second the previous run read it matched its number and was
    /// never mirrored as merged. Renamed rather than retyped so that no version
    /// bump is needed: a stored cursor's `pulls_at_watermark` is an unknown
    /// field now and is ignored, so the run after the upgrade re-delivers the
    /// handful of pull requests on each watermark once, and every other
    /// position in the cursor stands.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub pulls_seen_at_watermark: BTreeMap<u64, String>,
    /// An incremental pull-request walk the budget (or the page cap) stopped
    /// before it reached its watermark (#1624), or a walk from the top that
    /// it stopped above the watermark of the position it replaced (#3153).
    /// Absent in every cursor from before #1624 and whenever no walk was cut
    /// short, so no version bump.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pulls_catching_up: Option<PullsCatchUp>,
    /// The newest issue `updated_at` delivered so far (#1206), and the issues
    /// on that instant as delivered: the pull requests' boundary, for the
    /// same one-second reason. Absent in a cursor from before #1206, whose
    /// next run reads every issue once: a ticket kind is new, so nothing it
    /// re-delivers was delivered before, and no version bump is needed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issues_updated_to: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub issues_seen_at_watermark: BTreeMap<u64, String>,
    /// An incremental commit walk the budget (or a page cap) stopped before
    /// reaching every moved branch's previous head (#1624, #3250, #3272).
    ///
    /// Commits have no date watermark (#3250): moved branches are walked by
    /// ancestry down to their previously synced head SHAs in [`Self::branches`].
    /// Legacy cursors written before #3250 may still carry `commits_since`,
    /// `commits_at_watermark`, or `commits_seen_ahead`, which serde ignores.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commits_catching_up: Option<CommitsCatchUp>,
    /// Branch name -> head object id, as of the last run that walked this
    /// repository. A backfill also keeps the ones it no longer found listed,
    /// as they stood, for the next run to hand as gone (#3144).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub branches: BTreeMap<String, String>,
    /// The repository's default branch as of the last run that walked it
    /// (#718). Every branch's stored `repository` names it, so when it
    /// changes every branch is re-emitted, though no head moved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_branch: Option<String>,
    /// The pull requests dated after the forge's clock when they were delivered,
    /// as [`Self::pulls_seen_at_watermark`] keeps its own (#3239). Their dates are
    /// no position, so nothing else would recognise one on the next run. Rebuilt
    /// by each walk from the top, at most
    /// [`AHEAD_CAP`](knobas_source::watermark::AHEAD_CAP) of them.
    ///
    /// This and the three fields below are left out of a position that no date past
    /// the forge's clock ever touched, so the version stayed 5. An older build drops
    /// them.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub pulls_seen_ahead: BTreeMap<u64, String>,
    /// The same of the issues, rebuilt by each run that reads them.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub issues_seen_ahead: BTreeMap<u64, String>,
    /// When a run last read a kind of this repository again because its position
    /// stood past the forge's clock (#3239), by knobas' clock. No run does so again
    /// for a day, or two proxies whose clocks differ would start the read over
    /// before it ends. Written only by a run that read one again, also where it
    /// handed nothing, and kept after that, though nothing is dated ahead any more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ahead_walked_at: Option<DateTime<Utc>>,
    /// The kinds such a read is owed for (#3227): a run found their position past
    /// the forge's clock and did not read them again, for whatever reason, or it did
    /// and had to leave the position there. The clock may pass it before the next
    /// read, and what changed until then would stay unread for good. Stored also by a
    /// run that handed nothing. A kind leaves once it was read again and its position
    /// is at or before the clock.
    #[serde(default, skip_serializing_if = "Kinds::is_none")]
    pub ahead_owed: Kinds,
}

/// Some of the two kinds whose position is a date (pull requests and issues).
/// One that is not among them is left out of the cursor.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Kinds {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pulls: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub issues: bool,
}

impl Kinds {
    /// `&self` because serde calls it on a reference.
    pub(crate) fn is_none(&self) -> bool {
        *self == Self::default()
    }
}

/// Where an incremental pull-request walk the budget stopped picks up
/// (#1624, spec #1618 ruling A6), and a walk from the top it stopped above
/// the watermark of the position it replaced (#3153).
///
/// The walk reads newest-updated first, so the records it did not reach are
/// the **older** ones, between the watermark it was heading for and the
/// oldest record it examined. Moving the watermark to that oldest record
/// would have the next walk stop exactly where the unread ones begin, and a
/// watermark only advances as work completes (`CONTEXT.md`). So the watermark
/// stays where it was, and this records the rest: `below`, the oldest record
/// examined, which the next run continues below, and `newest`, the newest
/// record examined, which becomes the watermark once the walk reaches it.
/// Each instant carries the records already delivered on it, as the
/// watermark does.
///
/// A run holding one walks only the window from `below` down to the
/// watermark, under the same budget: anything newer was delivered by the walk
/// that was cut short or changed since, and is read once the window closes,
/// in the same run when the budget allows. `page` is where the cut fell, so
/// that run does not re-read every page above it (see `sync::walk_pulls`).
/// `below` is `None` only where the cut walk examined nothing, and then the
/// window has no top.
///
/// One may stand beside no [`RepoCursor::pulls_updated_to`] (#3239): the position
/// was past the forge's clock, so what changed since is unread with no bound
/// known, and the window reaches to the end of the listing.
///
/// `newest` rises to a later record the window meets. Where it stands past the
/// forge's clock it is lowered (#3239): to the watermark, where that does not, and
/// beside none to `below`, or to the clock where `below` is later. Every run that
/// walks the repository stores that, whether or not it reads the pull requests.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct PullsCatchUp {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub below: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub seen_at_below: BTreeMap<u64, String>,
    pub newest: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub seen_at_newest: BTreeMap<u64, String>,
    pub page: u32,
}

/// Where an incremental commit walk the budget (or page cap) stopped picks up
/// (#1624, #3250, #3272, #3269): each unfinished branch leg, in walk order,
/// and the commit SHAs already delivered while this catch-up has been in
/// flight.
///
/// Every leg walks its branch by ancestry from its head (or after
/// [`BranchCatchUp::resume_after`], when cut mid-walk) down to
/// [`BranchCatchUp::stop`] (the branch's previously synced head SHA, or the
/// repository's default branch head for a newly pushed branch). When a branch
/// that is currently cut (`resume_after: Some(_)`) receives another push
/// before its cut finishes (#3272), a fresh unstarted leg (`resume_after: None`,
/// `stop: Some(previous_head)`) is queued behind the remaining legs so the new
/// push is never dropped.
///
/// `seen` carries the SHAs delivered across earlier runs of this catch-up so
/// that a waiting branch sharing commits with an earlier branch (whether an
/// interior commit or a still-pending branch's commits) skips them instead of
/// handing them a second time (#3269). Bounded by `sync::COMMIT_SEEN_CAP` and
/// dropped as soon as the catch-up finishes.
///
/// Both fields carry `#[serde(default)]` so a legacy date-based
/// `commits_catching_up` written before #3250 (or a pre-#3269 catch-up without
/// `seen`) still parses cleanly without discarding the rest of the version-5
/// cursor.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct CommitsCatchUp {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pending: Vec<BranchCatchUp>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub seen: Vec<String>,
}

/// One unfinished branch leg of a [`CommitsCatchUp`].
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct BranchCatchUp {
    pub branch: String,
    /// The last commit SHA already delivered on this leg; `None` if this leg
    /// has not been started yet (read from the branch's current head).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resume_after: Option<String>,
    /// The previously synced head SHA that ends this leg; `None` if the branch
    /// had no prior head and no default-branch head was recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop: Option<String>,
    /// The page of the branch's listing where `resume_after` sat, used as a
    /// starting hint so a deep catch-up does not re-read every page above the
    /// cut (#2039).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
}

impl GiteaCursor {
    /// A position that knows nothing: everything is fetched in full.
    pub(crate) fn empty() -> Self {
        Self {
            v: CURSOR_VERSION,
            repos_listed_at: None,
            repos: BTreeMap::new(),
        }
    }

    /// The envelope a run that emitted something writes.
    pub(crate) fn fresh() -> Self {
        Self {
            repos_listed_at: Some(Utc::now()),
            ..Self::empty()
        }
    }

    /// Read the cursor the engine handed us, or `None` if there is no usable
    /// position in it -- absent, unreadable, or written by another version.
    ///
    /// **`None` and not `empty()`.** An unusable cursor and a valid one that
    /// happens to know nothing are the same *value*, and `run` has to tell them
    /// apart: a run holding no recovered position is a full sync in the only
    /// sense that matters to ruling B4's extension (a skipped repository has no
    /// stored state to fall back on), even though the engine handed it a
    /// non-`None` cursor. Returning the distinction in the type is what stops
    /// that from being re-derived by comparing against `empty()`, which is a
    /// value coincidence rather than a fact about the parse.
    pub(crate) fn parse(raw: Option<&str>) -> Option<Self> {
        let raw = raw?;
        match serde_json::from_str::<Self>(raw) {
            Ok(cursor) if cursor.v == CURSOR_VERSION => Some(cursor),
            Ok(cursor) => {
                tracing::warn!(
                    version = cursor.v,
                    "gitea: unrecognised cursor version, syncing in full"
                );
                None
            }
            Err(error) => {
                tracing::warn!(%error, "gitea: unreadable cursor, syncing in full");
                None
            }
        }
    }

    /// This repository's position, or a blank one if it has never been synced.
    pub(crate) fn repo(&self, full_name: &str) -> RepoCursor {
        self.repos.get(full_name).cloned().unwrap_or_default()
    }

    /// The stored entry for `name`, matched the way the `repos[]` allowlist
    /// matches (case-insensitively), returned **under the key it is stored
    /// with**.
    ///
    /// The keys in this map are Gitea's own `full_name`; the names a skipped
    /// allowlist entry is known by are what the user typed. Carrying a skipped
    /// entry forward has to find it despite that difference and must not write
    /// it back under a second spelling, or one repository would occupy two
    /// entries and neither would be the one the walk looks up.
    pub(crate) fn entry_like(&self, name: &str) -> Option<(&String, &RepoCursor)> {
        self.repos
            .iter()
            .find(|(stored, _)| stored.eq_ignore_ascii_case(name))
    }

    pub(crate) fn to_json(&self) -> String {
        // Every field is plain data and every map is ordered, so this cannot
        // fail and cannot vary between two calls.
        serde_json::to_string(self).expect("a GiteaCursor serialises")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> GiteaCursor {
        let mut cursor = GiteaCursor::empty();
        cursor.repos.insert(
            "tidewater/payout-service".to_owned(),
            RepoCursor {
                repo_updated_at: Some(at("2026-08-22T11:42:00Z")),
                repo_fingerprint: Some("00000000000000aa".to_owned()),
                pulls_updated_to: Some(at("2026-08-22T13:50:00Z")),
                pulls_seen_at_watermark: BTreeMap::from([(144, "00000000000000bb".to_owned())]),
                pulls_catching_up: Some(PullsCatchUp {
                    below: Some(at("2026-08-20T09:00:00Z")),
                    seen_at_below: BTreeMap::from([(120, "00000000000000dd".to_owned())]),
                    newest: at("2026-08-22T14:10:00Z"),
                    seen_at_newest: BTreeMap::from([(150, "00000000000000ee".to_owned())]),
                    page: 4,
                }),
                issues_updated_to: Some(at("2026-08-22T12:00:00Z")),
                issues_seen_at_watermark: BTreeMap::from([(7, "00000000000000cc".to_owned())]),
                commits_catching_up: Some(CommitsCatchUp {
                    pending: vec![
                        BranchCatchUp {
                            branch: "main".to_owned(),
                            resume_after: Some(
                                "2222222222222222222222222222222222222222".to_owned(),
                            ),
                            stop: Some("1111111111111111111111111111111111111111".to_owned()),
                            page: Some(7),
                        },
                        BranchCatchUp {
                            branch: "release/1.4".to_owned(),
                            resume_after: None,
                            stop: Some("3333333333333333333333333333333333333333".to_owned()),
                            page: None,
                        },
                    ],
                    seen: vec!["4444444444444444444444444444444444444444".to_owned()],
                }),
                branches: BTreeMap::from([(
                    "main".to_owned(),
                    "1111111111111111111111111111111111111111".to_owned(),
                )]),
                default_branch: Some("trunk".to_owned()),
                pulls_seen_ahead: BTreeMap::from([(160, "00000000000000ff".to_owned())]),
                issues_seen_ahead: BTreeMap::from([(9, "0000000000000011".to_owned())]),
                ahead_walked_at: Some(at("2026-08-22T15:00:00Z")),
                ahead_owed: Kinds {
                    issues: true,
                    ..Kinds::default()
                },
            },
        );
        cursor
    }

    fn at(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    /// #3239 and #3227 added fields that a position without a date ahead leaves out.
    #[test]
    fn a_position_that_owes_no_walk_encodes_as_it_did() {
        let raw = concat!(
            r#"{"v":5,"repos":{"tidewater/payout-service":{"#,
            r#""pulls_updated_to":"2026-08-22T13:50:00Z"}}}"#,
        );
        let cursor = GiteaCursor::parse(Some(raw)).expect("a position from before");
        assert!(cursor.repo("tidewater/payout-service").ahead_owed.is_none());
        assert_eq!(cursor.to_json(), raw);
    }

    /// Every watermark field has to survive the trip: a field dropped in
    /// serialisation reads back as "never seen", and the next run re-emits
    /// everything it covers. The sample carries a *distinct* value in each one
    /// so a field read into the wrong slot fails too.
    #[test]
    fn every_watermark_survives_the_round_trip() {
        let back = GiteaCursor::parse(Some(&sample().to_json())).expect("the sample is usable");
        let repo = back.repo("tidewater/payout-service");
        assert_eq!(repo.repo_updated_at, Some(at("2026-08-22T11:42:00Z")));
        assert_eq!(repo.pulls_updated_to, Some(at("2026-08-22T13:50:00Z")));
        assert_eq!(repo.repo_fingerprint.as_deref(), Some("00000000000000aa"));
        assert_eq!(
            repo.pulls_seen_at_watermark,
            BTreeMap::from([(144, "00000000000000bb".to_owned())])
        );
        assert_eq!(
            repo.branches.get("main").map(String::as_str),
            Some("1111111111111111111111111111111111111111")
        );
        assert_eq!(repo.default_branch.as_deref(), Some("trunk"));
        // #1624's catch-ups, each instant and set in its own slot.
        let pulls = repo.pulls_catching_up.expect("the pull catch-up survives");
        assert_eq!(
            (pulls.below, pulls.newest, pulls.page),
            (
                Some(at("2026-08-20T09:00:00Z")),
                at("2026-08-22T14:10:00Z"),
                4
            )
        );
        assert_eq!(pulls.seen_at_below.keys().collect::<Vec<_>>(), vec![&120]);
        assert_eq!(pulls.seen_at_newest.keys().collect::<Vec<_>>(), vec![&150]);
        let commits = repo
            .commits_catching_up
            .expect("the commit catch-up survives");
        assert_eq!(commits.pending.len(), 2);
        assert_eq!(commits.pending[0].branch, "main");
        assert_eq!(
            commits.pending[0].resume_after.as_deref(),
            Some("2222222222222222222222222222222222222222")
        );
        assert_eq!(
            commits.pending[0].stop.as_deref(),
            Some("1111111111111111111111111111111111111111")
        );
        assert_eq!(commits.pending[0].page, Some(7));
        assert_eq!(commits.pending[1].branch, "release/1.4");
        assert_eq!(commits.pending[1].resume_after, None);
        assert_eq!(
            commits.pending[1].stop.as_deref(),
            Some("3333333333333333333333333333333333333333")
        );
        assert_eq!(commits.pending[1].page, None);
        assert_eq!(
            commits.seen,
            vec!["4444444444444444444444444444444444444444"]
        );
        // #3239's, likewise.
        assert_eq!(repo.pulls_seen_ahead.keys().collect::<Vec<_>>(), [&160]);
        assert_eq!(repo.issues_seen_ahead.keys().collect::<Vec<_>>(), [&9]);
        assert_eq!(repo.ahead_walked_at, Some(at("2026-08-22T15:00:00Z")));
    }

    /// Nothing is dated ahead, so a stored position is the bytes it was (#3239).
    #[test]
    fn a_position_with_nothing_dated_ahead_encodes_as_it_did() {
        let raw = concat!(
            r#"{"v":5,"repos":{"tidewater/payout-service":{"#,
            r#""pulls_updated_to":"2026-08-22T13:50:00Z","#,
            r#""issues_updated_to":"2026-08-22T12:00:00Z","#,
            r#""branches":{"main":"1111111111111111111111111111111111111111"}}}}"#
        );
        let cursor = GiteaCursor::parse(Some(raw)).expect("a version-5 cursor is usable");
        assert_eq!(cursor.to_json(), raw);
    }

    /// A version-5 cursor written before #3250 may carry date-based commit
    /// fields (`commits_since`, `commits_at_watermark`, `commits_seen_ahead`,
    /// `ahead_owed.commits`) and a legacy `commits_catching_up`. It still
    /// parses cleanly, preserves every pull-request, issue, and branch
    /// position, and yields an empty catch-up list rather than triggering a
    /// full sync.
    #[test]
    fn a_legacy_date_based_commit_cursor_still_parses() {
        let raw = concat!(
            r#"{"v":5,"repos":{"tidewater/payout-service":{"#,
            r#""pulls_updated_to":"2026-08-22T13:50:00Z","#,
            r#""issues_updated_to":"2026-08-22T12:00:00Z","#,
            r#""commits_since":"2026-08-22T11:42:00Z","#,
            r#""commits_at_watermark":["c90d11a3f5e2b7c4d9018e6a2b3c4d5e6f708192"],"#,
            r#""commits_seen_ahead":{"4444444444444444444444444444444444444444":"2099-01-01T00:00:00Z"},"#,
            r#""commits_catching_up":{"below":"2026-08-21T08:00:00Z","newest":"2026-08-22T11:50:00Z","branches":["main"]},"#,
            r#""ahead_owed":{"commits":true,"issues":true},"#,
            r#""branches":{"main":"1111111111111111111111111111111111111111"}}}}"#,
        );
        let cursor = GiteaCursor::parse(Some(raw)).expect("a version-5 cursor is usable");
        let repo = cursor.repo("tidewater/payout-service");
        assert_eq!(repo.pulls_updated_to, Some(at("2026-08-22T13:50:00Z")));
        assert_eq!(repo.issues_updated_to, Some(at("2026-08-22T12:00:00Z")));
        assert_eq!(
            repo.branches.get("main").map(String::as_str),
            Some("1111111111111111111111111111111111111111")
        );
        assert_eq!(
            repo.ahead_owed,
            Kinds {
                pulls: false,
                issues: true,
            }
        );
        let catch_up = repo.commits_catching_up.expect("legacy catch-up parses");
        assert!(catch_up.pending.is_empty());
        assert!(catch_up.seen.is_empty());
    }

    /// A cursor written by a later shape, or by something else entirely, means
    /// "sync in full" -- never a half-understood position.
    ///
    /// `None`, not `empty()`: `sync::run` reads the absence to decide whether
    /// this run has any state to fall back on, and a value that merely *equals*
    /// `empty()` would not tell it that. See `parse`'s docs.
    #[test]
    fn an_unusable_cursor_means_full_sync() {
        for raw in [
            r#"{"v":6,"repos":{}}"#,
            // From before #2683's thread and mentions: the full sync that
            // writes them.
            r#"{"v":4,"repos":{}}"#,
            // From before #2455's comment lines: the full sync that writes them.
            r#"{"v":3,"repos":{}}"#,
            r#"{"v":2,"repos":{}}"#,
            "not json",
            "",
            "[]",
            r#"{"repos":{}}"#,
        ] {
            assert_eq!(GiteaCursor::parse(Some(raw)), None, "{raw:?}");
        }
        assert_eq!(GiteaCursor::parse(None), None);
        // And the version this knobas writes is still understood, so the guard
        // above is a version check rather than a blanket refusal.
        assert_eq!(
            GiteaCursor::parse(Some(&sample().to_json())),
            Some(sample())
        );
    }

    /// Issue #610: a cursor stored by a knobas from before #595's payload
    /// change -- a real position, every field readable -- is still no position
    /// at all, so the run after an upgrade is a full sync and re-emits every
    /// branch and the budgeted commits in the new shape.
    #[test]
    fn a_version_one_cursor_from_before_the_payload_change_means_full_sync() {
        let mut stored = sample();
        stored.v = 1;
        let raw = stored.to_json();
        assert!(raw.starts_with(r#"{"v":1,"#), "{raw}");
        assert_eq!(GiteaCursor::parse(Some(&raw)), None);
    }

    /// `entry_like` exists so a **refused `repos[]` entry keeps its position**
    /// (`sync::run`), and the allowlist is matched case-insensitively
    /// (`sync::push_selected`), so `Tidewater/Payout-Service` is a supported
    /// spelling of a repository Gitea calls `tidewater/payout-service`.
    ///
    /// Both halves of that doc are pinned here, because each fails differently
    /// and silently:
    ///
    /// * **matches case-insensitively** -- an exact-match lookup finds nothing
    ///   for a mixed-case entry, so the carry-forward writes nothing and the
    ///   repository loses its watermarks anyway. The fix for that would be
    ///   green in every end-to-end test, because every fixture's allowlist is
    ///   already exact-case.
    /// * **returns the *stored* spelling** -- re-inserting under the queried
    ///   spelling leaves one repository holding two cursor entries, and the
    ///   walk looks up neither of them by the name it has.
    ///
    /// A unit test and not a fixture: the wiremock fake matches request paths
    /// case-sensitively, so a mixed-case end-to-end run would be exercising the
    /// fake's routing rather than this lookup.
    #[test]
    fn a_refused_allowlist_entry_is_found_whatever_case_the_user_typed() {
        let cursor = sample();
        let stored = "tidewater/payout-service";

        for typed in [
            "tidewater/payout-service",
            "Tidewater/Payout-Service",
            "TIDEWATER/PAYOUT-SERVICE",
        ] {
            let (key, position) = cursor
                .entry_like(typed)
                .unwrap_or_else(|| panic!("{typed:?} must find the stored entry"));
            assert_eq!(
                key, stored,
                "{typed:?} must come back under the spelling the cursor stores, \
                 or the carry-forward writes a second entry for one repository"
            );
            // And it is the real position, not a blank one: this is the state
            // the whole carry-forward exists to preserve.
            assert_eq!(position, &cursor.repo(stored));
            assert!(position.repo_updated_at.is_some());
        }

        // Case-insensitivity is not case-blindness: a different repository is
        // still a different repository.
        assert!(cursor.entry_like("tidewater/payout-services").is_none());
        assert!(cursor.entry_like("elsewhere/unrelated").is_none());
    }

    /// A repository with no entry yet is fetched in full -- which is how a
    /// repository added upstream is picked up (interfaces §4.2).
    #[test]
    fn an_unknown_repository_starts_from_nothing() {
        assert_eq!(sample().repo("tidewater/ledger-api"), RepoCursor::default());
        assert!(
            sample()
                .repo("tidewater/payout-service")
                .pulls_updated_to
                .is_some()
        );
    }

    #[test]
    fn a_fresh_cursor_records_when_the_repository_set_was_seen() {
        assert!(GiteaCursor::fresh().repos_listed_at.is_some());
        assert_eq!(GiteaCursor::fresh().v, CURSOR_VERSION);
    }
}
