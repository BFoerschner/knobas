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
    /// the good credential could not store (#3231), and what it left out and
    /// why (#2374): *boards unavailable: Jira Software is unlicensed or refuses
    /// this account (403)*.
    pub detail: Option<String>,
    /// When the credential expires, if the source says. Feeds §3's credential
    /// expiry countdown.
    pub secret_expires_at: Option<DateTime<Utc>>,
    /// The removal the engine held back ([`TombstoneHold`], #2702), until a run
    /// settles it: the one the reader's accept starts, or an ordinary one that
    /// commits. Absent when nothing is held.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub hold: Option<TombstoneHold>,
}

/// A run the engine rolled back because of how much it would have tombstoned
/// (#2702, the tombstone hold): more than half of a kind's live items and at
/// least [`crate::HOLD_AT_LEAST`] of them, or, where the run read the source
/// from the top under a hold (#3145), had no position to go on from
/// ([`no_position`](Self::no_position), #3232) or would have swept one the source
/// never handed ([`never_handed`](Self::never_handed), #3249), any item that no
/// accept covered.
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
    /// Of the kinds that were held back, the one of which the run would have
    /// tombstoned the most items, and the first by name of two with as many.
    /// The rest are in [`others`](Self::others).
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
    /// Every other kind that was held back, in the same order (#3137). Absent
    /// when there is none, and in a hold stored before the list was kept.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<HeldKind>>", optional)]
    pub others: Vec<HeldKind>,
    /// The run had no earlier sync to go on from, and the mirror already held
    /// items of the source (#3232), as where it was removed with its items kept
    /// and added again. The source may still have what the run did not find.
    /// Absent when false, and in a hold stored before it was kept.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(as = "Option<bool>", optional)]
    pub no_position: bool,
    /// The run would have swept an item the mirror held before the source was
    /// added, and that no run has handed since (#3249). The source may still have
    /// it. Absent when false, and in a hold stored before it was kept.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(as = "Option<bool>", optional)]
    pub never_handed: bool,
    /// What the adapter said the run left out (`Sink::left_out`, #3249). Some of
    /// what it would have removed may be in that part, and some of that part may be
    /// kept: the engine can't tell. Absent where it left nothing out, and in a hold
    /// stored before it was kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub left_out: Option<String>,
}

/// One kind of a [`TombstoneHold`], and how much of it was held back.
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
    /// The unaccepted hold of `kinds`, all of them to be held back; `None`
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
            no_position: false,
            never_handed: false,
            left_out: None,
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

    /// The source's health line for it: the counts, the kinds, and the ways on.
    #[must_use]
    pub fn sentence(&self) -> String {
        let kinds: Vec<String> = self
            .kinds()
            .map(|held| format!("{} of {} {}", held.tombstones, held.live, held.plural))
            .collect();
        let kinds = in_a_sentence(&kinds);
        let why = if self.no_position {
            format!(
                "this run had no earlier sync to go on from, and the mirror already held items \
                 of the source. It would have removed {kinds} that it did not find, so nothing \
                 was changed. If they were removed at the source, accept the removal once; if \
                 the source may not list them yet, sync again later; if the credential is \
                 wrong, re-enter it"
            )
        } else if self.never_handed {
            format!(
                "this run would have removed {kinds} from the mirror, so nothing was changed. \
                 The mirror held some of them before the source was added, and no sync since \
                 has found them. If they were removed at the source, accept the removal once; \
                 if the source may not list them yet, sync again later; if the credential is \
                 wrong, re-enter it"
            )
        } else {
            format!(
                "this run would have removed {kinds} from the mirror, so nothing was changed. \
                 If the source's credential changed or stopped working, re-enter it; if they \
                 were removed at the source, accept the removal once"
            )
        };
        match &self.left_out {
            Some(line) => format!(
                "{why}. The run did not read everything ({}). If the items it would have \
                 removed may be in the part it did not read, sync again later",
                line.trim().trim_end_matches('.')
            ),
            None => why,
        }
    }

    /// The kinds of which a run that read the source from the top (#3145)
    /// removed fewer than this hold names, with both numbers, in the hold's
    /// order; `None` where none did. `removed` is how many items of each kind
    /// that run tombstoned. Counts and no items: the hold keeps no ids, and a
    /// refresh may have tombstoned some of them since.
    #[must_use]
    pub fn fewer_went(&self, removed: &HashMap<String, u64>) -> Option<String> {
        let fewer: Vec<String> = self
            .kinds()
            .filter_map(|held| {
                let removed = removed.get(&held.kind).copied().unwrap_or(0);
                (removed < held.tombstones)
                    .then(|| format!("{removed} of {} {}", held.tombstones, held.plural))
            })
            .collect();
        (!fewer.is_empty()).then(|| in_a_sentence(&fewer))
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

    /// Each kind for itself (#3145): one of which more went than was held makes
    /// up for no other, and one the hold doesn't name is no matter.
    #[test]
    fn the_kinds_of_which_fewer_went_are_named_with_both_numbers() {
        let held = hold(&[("page", 12), ("space", 15)]);
        for (removed, says) in [
            (&[("page", 12), ("space", 15)][..], None),
            (&[("page", 40), ("space", 15), ("ticket", 3)], None),
            (&[("page", 40), ("space", 11)], Some("11 of 15 spaces")),
            (
                &[("ticket", 30), ("page", 3)],
                Some("0 of 15 spaces and 3 of 12 pages"),
            ),
        ] {
            let went = removed.iter().map(|(kind, n)| ((*kind).to_owned(), *n));
            let fewer = held.fewer_went(&went.collect());
            assert_eq!(fewer.as_deref(), says, "{removed:?}");
        }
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

    /// A hold stored before the reason was kept has none, and says nothing new on
    /// the wire. An accept is for the items, whatever the reason.
    #[test]
    fn a_hold_says_that_its_run_had_no_position() {
        let plain = hold(&[("ticket", 3)]);
        let stored = serde_json::to_value(&plain).unwrap();
        assert!(stored.get("no_position").is_none(), "{stored}");
        assert_eq!(
            serde_json::from_value::<TombstoneHold>(stored).unwrap(),
            plain
        );

        let first = TombstoneHold {
            no_position: true,
            ..plain.clone()
        };
        let stored = serde_json::to_value(&first).unwrap();
        assert_eq!(stored["no_position"], true);
        assert_eq!(
            serde_json::from_value::<TombstoneHold>(stored).unwrap(),
            first
        );
        assert!(accepted(&[("ticket", 3)]).covers(&first));
        assert_eq!(
            first.sentence(),
            "this run had no earlier sync to go on from, and the mirror already held items of \
             the source. It would have removed 3 of 20 tickets that it did not find, so nothing \
             was changed. If they were removed at the source, accept the removal once; if the \
             source may not list them yet, sync again later; if the credential is wrong, \
             re-enter it"
        );
    }

    /// What #3249 added is read as none where an older hold lacks it, and written
    /// only where it says something. An accept is for the items all the same.
    #[test]
    fn a_hold_says_what_no_run_handed_and_what_this_one_left_out() {
        let plain = hold(&[("page", 1)]);
        let stored = serde_json::to_value(&plain).unwrap();
        for key in ["never_handed", "left_out"] {
            assert!(stored.get(key).is_none(), "{stored}");
        }
        assert_eq!(
            serde_json::from_value::<TombstoneHold>(stored).unwrap(),
            plain
        );

        let said = TombstoneHold {
            never_handed: true,
            left_out: Some("boards not read: board-21.".to_owned()),
            ..plain.clone()
        };
        let stored = serde_json::to_value(&said).unwrap();
        assert_eq!(
            serde_json::from_value::<TombstoneHold>(stored).unwrap(),
            said
        );
        assert!(accepted(&[("page", 1)]).covers(&said));
        assert_eq!(
            said.sentence(),
            "this run would have removed 1 of 20 pages from the mirror, so nothing was changed. \
             The mirror held some of them before the source was added, and no sync since has \
             found them. If they were removed at the source, accept the removal once; if the \
             source may not list them yet, sync again later; if the credential is wrong, \
             re-enter it. The run did not read everything (boards not read: board-21). If the \
             items it would have removed may be in the part it did not read, sync again later"
        );
        let line = ". The run did not read everything (boards not read: board-21). If the items \
                    it would have removed may be in the part it did not read, sync again later";
        for no_position in [false, true] {
            let other = TombstoneHold {
                never_handed: false,
                no_position,
                ..said.clone()
            };
            assert!(other.sentence().ends_with(line), "{}", other.sentence());
        }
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
