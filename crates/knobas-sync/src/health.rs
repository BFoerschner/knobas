//! Credential health: what knobas last learned about a source's secret.
//!
//! One value each, one row per source -- `knobas.source_config` carries these
//! as columns (migration 0002), and this is their Rust spelling. Stream F
//! writes them; stream D's top strip and stream E's launcher board read them.

use std::collections::HashMap;

use chrono::{DateTime, Utc};

knobas_core::closed_vocabulary! {
    /// What the last attempt to use a source's credential established.
    ///
    /// - `ok`: the credential worked.
    /// - `unauthorized`: 401/403, the credential is wrong, expired, or locked
    ///   out. **No automatic retry** -- a human must act (interfaces §8 P7).
    ///   The one state the UI must act on: it is what puts *Re-enter
    ///   password* on the row rather than a shrug.
    /// - `unreachable`: the system could not be reached. Retried with
    ///   backoff.
    /// - `missing_secret`: the source is configured but the keychain has no
    ///   secret for it, so the scheduler skips it entirely rather than
    ///   churning backoff on a request it knows will fail (§3). A different
    ///   prompt from a secret that was rejected.
    /// - `unknown`: never tested, or not tested since something changed.
    ///
    /// The wire spellings are the same five literals
    /// `source_config_auth_state_chk` allows -- one list, two places, pinned
    /// by tests on both sides.
    ///
    /// The states are documented here and not on each variant because the
    /// generated TypeScript (`app/src/lib/ipc/generated/sources.ts`) carries a
    /// type's and a field's doc but not a variant's (#1325).
    #[derive(ts_rs::TS)]
    #[ts(export_to = "sources.ts")]
    pub enum AuthState {
        Ok => "ok",
        Unauthorized => "unauthorized",
        Unreachable => "unreachable",
        MissingSecret => "missing_secret",
        Unknown => "unknown",
    }
}

impl AuthState {
    /// Whether only a person can make this source answer again: the
    /// credential was refused, or there is none. The scheduler starts no
    /// sync of such a source on its own, and the write queue's tick skips it
    /// (#1628).
    #[must_use]
    pub fn needs_human(self) -> bool {
        matches!(self, AuthState::Unauthorized | AuthState::MissingSecret)
    }
}

/// One source's credential health -- the cheap poll the top strip's sync
/// monograms render from, the payload of the `source:health` event, and the
/// answer of `credential_health`.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "sources.ts")]
pub struct CredentialHealth {
    pub source_id: String,
    pub state: AuthState,
    /// When the credential was last checked; `None` if it never has been.
    pub checked_at: Option<DateTime<Utc>>,
    /// One line of detail for the sources view -- the server's own message
    /// where there is one. Never a secret. On `ok`, what the last sync on
    /// the good credential left out and why (#2374): *boards unavailable:
    /// Jira Software is unlicensed or refuses this account (403)*.
    pub detail: Option<String>,
    /// When the credential expires, if the source says. Feeds §3's credential
    /// expiry countdown.
    pub secret_expires_at: Option<DateTime<Utc>>,
    /// The removal the engine held back because it would have tombstoned most
    /// of a kind (#2702), until a run settles it: the one the reader's accept
    /// starts, or an ordinary one that commits. Absent when nothing is held.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub hold: Option<TombstoneHold>,
}

/// A run the engine rolled back because it would have tombstoned more than
/// half of a kind's live items, at least [`crate::HOLD_AT_LEAST`] of them
/// (#2702, the tombstone hold).
///
/// The case it is for: a credential that stopped working, answered by the
/// product as an anonymous guest with a `200` and a smaller listing. Nothing
/// is tombstoned and the cursor does not move; the source's health line says
/// what the run would have done, and the reader either fixes the credential
/// or accepts the removal once (`Scheduler::accept_tombstones`), which starts
/// the one run that may carry it out. Stored as `knobas.source_config.tombstone_hold` (`0108`).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "sources.ts")]
pub struct TombstoneHold {
    /// The kind most of which the run would have tombstoned: of the kinds
    /// past the threshold, the one with the most, and the first by name of two
    /// with as many. The rest are in [`others`](Self::others).
    pub kind: String,
    /// The kind's plural as its descriptor spells it, for the health line:
    /// "pages".
    pub plural: String,
    /// How many of the kind's live items the run would have tombstoned.
    pub tombstones: u64,
    /// How many of the kind's items were live before the run.
    pub live: u64,
    /// The reader accepted it, and the run started for that is in flight: it
    /// may commit what this hold [`covers`](Self::covers). Gone when that run
    /// is over, however it ended (#3137).
    #[serde(default)]
    pub accepted: bool,
    /// Every other kind past the threshold, in the same order (#3137). Absent
    /// when there is none, and in a hold stored before the list was kept.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<HeldKind>>", optional)]
    pub others: Vec<HeldKind>,
}

/// One kind of a [`TombstoneHold`]: most of it would have been tombstoned.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "sources.ts")]
pub struct HeldKind {
    pub kind: String,
    /// The kind's plural as its descriptor spells it: "pages".
    pub plural: String,
    /// How many of the kind's live items the run would have tombstoned.
    pub tombstones: u64,
    /// How many of the kind's items were live before the run.
    pub live: u64,
}

impl TombstoneHold {
    /// The unaccepted hold of `kinds`, all of them past the threshold; `None`
    /// for none. Most tombstones first, then by name, so that a run that finds
    /// the same again says the same.
    #[must_use]
    pub fn of(mut kinds: Vec<HeldKind>) -> Option<TombstoneHold> {
        kinds.sort_by(|a, b| (b.tombstones, &a.kind).cmp(&(a.tombstones, &b.kind)));
        let mut kinds = kinds.into_iter();
        let first = kinds.next()?;
        Some(TombstoneHold {
            kind: first.kind,
            plural: first.plural,
            tombstones: first.tombstones,
            live: first.live,
            accepted: false,
            others: kinds.collect(),
        })
    }

    /// Every kind of the hold, as the reader is shown them.
    pub fn kinds(&self) -> impl Iterator<Item = HeldKind> + '_ {
        std::iter::once(HeldKind {
            kind: self.kind.clone(),
            plural: self.plural.clone(),
            tombstones: self.tombstones,
            live: self.live,
        })
        .chain(self.others.iter().cloned())
    }

    /// Whether the reader's accept of this hold lets `now` through, the hold a
    /// run would earn: every kind in it was shown to them, with no fewer items
    /// than would go now (#3137). Kinds are matched by name. They accept
    /// counts, so fewer is covered, and a kind that no longer goes is no
    /// matter. How many are live is not compared: every write moves that.
    #[must_use]
    pub fn covers(&self, now: &TombstoneHold) -> bool {
        self.accepted
            && now.kinds().all(|goes| {
                self.kinds()
                    .any(|shown| shown.kind == goes.kind && goes.tombstones <= shown.tombstones)
            })
    }

    /// The source's health line for it: the counts, the kinds, and the two
    /// ways on.
    #[must_use]
    pub fn sentence(&self) -> String {
        let kinds: Vec<String> = self
            .kinds()
            .map(|held| format!("{} of {} {}", held.tombstones, held.live, held.plural))
            .collect();
        format!(
            "this run would have removed {} from the mirror, so nothing was changed. \
             If the source's credential changed or stopped working, re-enter it; if they \
             were removed at the source, accept the removal once",
            in_a_sentence(&kinds)
        )
    }

    /// What of this hold a run that read the source from the top did not find
    /// gone (#3145), for the source's row: `removed` is how many items of each
    /// kind that run tombstoned. `None` where it found all of it.
    #[must_use]
    pub fn not_found_again(&self, removed: &HashMap<String, u64>) -> Option<String> {
        let missing: Vec<String> = self
            .kinds()
            .filter_map(|held| {
                let found = removed.get(&held.kind).copied().unwrap_or(0);
                let missing = held.tombstones.saturating_sub(found);
                (missing > 0).then(|| format!("{missing} of {} {}", held.tombstones, held.plural))
            })
            .collect();
        (!missing.is_empty()).then(|| {
            format!(
                "{} the held sync would have removed were not found gone and stay in the mirror",
                in_a_sentence(&missing)
            )
        })
    }
}

/// "A", "A and B", "A, B and C".
fn in_a_sentence(parts: &[String]) -> String {
    match parts {
        [] => String::new(),
        [only] => only.clone(),
        [before @ .., last] => format!("{} and {last}", before.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hold(kinds: &[(&str, u64)]) -> TombstoneHold {
        let kinds = kinds.iter().map(|(kind, tombstones)| HeldKind {
            kind: (*kind).to_owned(),
            plural: format!("{kind}s"),
            tombstones: *tombstones,
            live: 20,
        });
        TombstoneHold::of(kinds.collect()).expect("a kind")
    }

    fn accepted(kinds: &[(&str, u64)]) -> TombstoneHold {
        TombstoneHold {
            accepted: true,
            ..hold(kinds)
        }
    }

    #[test]
    fn the_sentence_names_every_kind_that_was_held() {
        for (kinds, words) in [
            (&[("page", 15)][..], "removed 15 of 20 pages from"),
            (
                &[("page", 12), ("space", 15)],
                "removed 15 of 20 spaces and 12 of 20 pages from",
            ),
            (
                &[("a", 11), ("b", 12), ("c", 11)],
                "removed 12 of 20 bs, 11 of 20 as and 11 of 20 cs from",
            ),
        ] {
            let sentence = hold(kinds).sentence();
            assert!(sentence.contains(words), "{sentence}");
        }
    }

    /// What a walk from the top did not find gone (#3145), each kind for
    /// itself: one that found more than was held makes up for no other.
    #[test]
    fn what_was_not_found_again_is_named_by_kind() {
        let held = hold(&[("page", 12), ("space", 15)]);
        let removed = |kinds: &[(&str, u64)]| {
            let kinds = kinds.iter().map(|(kind, n)| ((*kind).to_owned(), *n));
            held.not_found_again(&kinds.collect())
        };
        let tail = "the held sync would have removed were not found gone and stay in the mirror";
        assert_eq!(removed(&[("page", 12), ("space", 15)]), None);
        assert_eq!(
            removed(&[("page", 40), ("space", 11)]),
            Some(format!("4 of 15 spaces {tail}"))
        );
        assert_eq!(
            removed(&[("ticket", 30)]),
            Some(format!("15 of 15 spaces and 12 of 12 pages {tail}"))
        );
    }

    /// Both lists are sorted by how much goes, so the same kinds can stand in
    /// another order in the two.
    #[test]
    fn an_accept_covers_the_same_kinds_in_another_order() {
        let shown = accepted(&[("ticket", 15), ("branch", 12)]);
        assert!(shown.covers(&hold(&[("ticket", 11), ("branch", 12)])));
        assert!(shown.covers(&hold(&[("branch", 12)])), "one went no more");
        assert!(!shown.covers(&hold(&[("ticket", 12), ("branch", 13)])));
        assert!(!shown.covers(&hold(&[("ticket", 15), ("repo", 10)])));
        assert!(!hold(&[("ticket", 15)]).covers(&hold(&[("ticket", 15)])));
    }

    /// A hold stored before the list was kept names its one kind.
    #[test]
    fn a_hold_without_the_list_covers_its_one_kind() {
        let stored = serde_json::json!({
            "kind": "ticket", "plural": "tickets", "tombstones": 15, "live": 20, "accepted": true,
        });
        let shown: TombstoneHold = serde_json::from_value(stored.clone()).unwrap();
        assert!(shown.covers(&hold(&[("ticket", 15)])));
        assert!(!shown.covers(&hold(&[("ticket", 15), ("branch", 12)])));
        assert_eq!(serde_json::to_value(&shown).unwrap(), stored);
    }
}
