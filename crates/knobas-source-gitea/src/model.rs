//! Partial serde projections of the records this adapter reads.
//!
//! Deliberately partial, and deliberately **not** `deny_unknown_fields`: Gitea
//! adds fields between releases, and the raw record is kept verbatim in
//! `SyncItem::payload` (spec §3a "raw payload kept"), so a field this file does
//! not name is never lost -- it is simply not one the mapping reads. Field
//! names come from Gitea's own OpenAPI document (`Repository`, `Branch`,
//! `PayloadCommit`, `PullRequest`, `Commit`, `Comment`).

use chrono::{DateTime, Utc};

#[derive(Debug, Clone, serde::Deserialize)]
pub(crate) struct UserRef {
    #[serde(default)]
    pub login: Option<String>,
    /// The profile's display name; blank on an account that never set one.
    #[serde(default)]
    pub full_name: Option<String>,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub(crate) struct Repo {
    pub full_name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub owner: Option<UserRef>,
    #[serde(default)]
    pub updated_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub html_url: Option<String>,
    #[serde(default)]
    pub default_branch: Option<String>,
    /// A repository with no commits at all. Gitea answers `/commits` on one of
    /// these with 409, which Task 7's walk uses this field to avoid asking for.
    #[serde(default)]
    pub empty: bool,
    /// A pull mirror. Gitea refuses `/pulls` on one with a bare 404.
    #[serde(default)]
    pub mirror: bool,
    /// Whether the pull-request unit is switched on. With it off, `/pulls` is
    /// the same bare 404. Absent reads as on, which is Gitea's default.
    #[serde(default = "enabled")]
    pub has_pull_requests: bool,
    /// Whether the issue unit is switched on (#1206). With it off, `/issues`
    /// is a 404. Absent reads as on, which is Gitea's default.
    #[serde(default = "enabled")]
    pub has_issues: bool,
}

fn enabled() -> bool {
    true
}

impl Repo {
    /// `full_name` split into its two halves, or `None` if the server sent
    /// something this adapter cannot address.
    /// Whether `/pulls` can answer anything but 404 here. Gitea's own test is
    /// `CanEnablePulls() = !IsMirror && !IsEmpty` plus read access to the
    /// unit, and on a cursor-less run that 404 would end the whole sync.
    pub(crate) fn can_have_pulls(&self) -> bool {
        self.has_pull_requests && !self.mirror && !self.empty
    }

    pub(crate) fn owner_repo(&self) -> Option<(&str, &str)> {
        let (owner, name) = self.full_name.split_once('/')?;
        (!owner.is_empty() && !name.is_empty() && !name.contains('/')).then_some((owner, name))
    }
}

#[derive(Debug, Clone, serde::Deserialize)]
pub(crate) struct Branch {
    pub name: String,
    #[serde(default)]
    pub commit: Option<PayloadCommit>,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub(crate) struct PayloadCommit {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default)]
    pub timestamp: Option<DateTime<Utc>>,
    #[serde(default)]
    pub author: Option<PayloadUser>,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub(crate) struct PayloadUser {
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub(crate) struct PullRequest {
    pub number: u64,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub user: Option<UserRef>,
    #[serde(default)]
    pub html_url: Option<String>,
    #[serde(default)]
    pub created_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub updated_at: Option<DateTime<Utc>>,
    /// How many comments the discussion has; `0` saves a request.
    #[serde(default)]
    pub comments: u64,
}

/// One issue as Gitea's `/issues` listing serves it (#1206).
#[derive(Debug, Clone, serde::Deserialize)]
pub(crate) struct Issue {
    pub number: u64,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub user: Option<UserRef>,
    #[serde(default)]
    pub html_url: Option<String>,
    #[serde(default)]
    pub created_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub updated_at: Option<DateTime<Utc>>,
    /// How many comments the discussion has; `0` saves a request.
    #[serde(default)]
    pub comments: u64,
    #[serde(default)]
    pub labels: Option<Vec<Label>>,
    /// Set on a pull request, which the listing serves too unless asked for
    /// `type=issues`; `null` on an issue.
    #[serde(default)]
    pub pull_request: Option<serde_json::Value>,
}

/// The two states an issue has, which are its whole workflow: from either,
/// the other is the one move.
pub(crate) const ISSUE_STATES: [&str; 2] = ["open", "closed"];

/// The state `status` names, as Gitea spells it, matched case-insensitively;
/// `None` for anything else.
pub(crate) fn issue_state(status: &str) -> Option<&'static str> {
    ISSUE_STATES
        .into_iter()
        .find(|state| state.eq_ignore_ascii_case(status.trim()))
}

#[derive(Debug, Clone, serde::Deserialize)]
pub(crate) struct Label {
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub(crate) struct Comment {
    #[serde(default)]
    pub body: Option<String>,
    /// Who wrote it: what `body_text`'s comment line names (#2455).
    #[serde(default)]
    pub user: Option<UserRef>,
    /// When it was written, as Gitea stamps it: the thread's entry time
    /// (#2683), kept as the text Gitea sent.
    #[serde(default)]
    pub created_at: Option<String>,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub(crate) struct Commit {
    pub sha: String,
    #[serde(default)]
    pub created: Option<DateTime<Utc>>,
    #[serde(default)]
    pub html_url: Option<String>,
    #[serde(default)]
    pub author: Option<UserRef>,
    #[serde(default)]
    pub commit: Option<RepoCommit>,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub(crate) struct RepoCommit {
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default)]
    pub author: Option<CommitUser>,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub(crate) struct CommitUser {
    #[serde(default)]
    pub name: Option<String>,
    /// Gitea types this as a plain string, not a `date-time`.
    #[serde(default)]
    pub date: Option<String>,
}

/// One commit as `GET /repos/{o}/{r}/git/commits/{sha}` answers it, for its
/// source view (#661): the listing record plus the committer and the parents.
#[derive(Debug, Clone, serde::Deserialize)]
pub(crate) struct CommitDetail {
    pub sha: String,
    #[serde(default)]
    pub html_url: Option<String>,
    #[serde(default)]
    pub author: Option<UserRef>,
    #[serde(default)]
    pub commit: Option<CommitDetailInner>,
    #[serde(default)]
    pub parents: Vec<ParentRef>,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub(crate) struct CommitDetailInner {
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default)]
    pub author: Option<Signature>,
    #[serde(default)]
    pub committer: Option<Signature>,
}

/// Who and when, as git records it on a commit.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub(crate) struct Signature {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
    /// Gitea types this as a plain string, not a `date-time`.
    #[serde(default)]
    pub date: Option<String>,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub(crate) struct ParentRef {
    pub sha: String,
}

impl Commit {
    /// When this commit happened, preferring the list record's own field and
    /// falling back to the embedded author date.
    pub(crate) fn happened_at(&self) -> Option<DateTime<Utc>> {
        self.created.or_else(|| {
            let raw = self.commit.as_ref()?.author.as_ref()?.date.as_deref()?;
            DateTime::parse_from_rfc3339(raw)
                .ok()
                .map(|t| t.with_timezone(&Utc))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A record whose `full_name` this adapter cannot split into a key is
    /// skipped rather than turned into an entity id nothing can address.
    #[test]
    fn only_an_addressable_full_name_yields_an_owner_and_a_repository() {
        let repo = |full_name: &str| Repo {
            full_name: full_name.to_owned(),
            description: None,
            owner: None,
            updated_at: None,
            html_url: None,
            default_branch: None,
            empty: false,
            mirror: false,
            has_pull_requests: true,
            has_issues: true,
        };
        assert_eq!(
            repo("tidewater/payout-service").owner_repo(),
            Some(("tidewater", "payout-service"))
        );
        for bad in [
            "",
            "payout-service",
            "tidewater/",
            "/payout-service",
            "a/b/c",
        ] {
            assert_eq!(repo(bad).owner_repo(), None, "{bad:?}");
        }
    }

    /// The list record's own `created` wins; the embedded author date is the
    /// fallback for the endpoints that omit it. Both are real timestamps here,
    /// and they differ, so a mapping that read the wrong one is visible.
    #[test]
    fn a_commit_prefers_its_own_timestamp_over_the_authors() {
        let raw = serde_json::json!({
            "sha": "c90d11",
            "created": "2026-08-22T11:42:00Z",
            "commit": { "author": { "name": "Mara", "date": "2026-08-20T08:00:00Z" } }
        });
        let commit: Commit = serde_json::from_value(raw).unwrap();
        assert_eq!(
            commit.happened_at().map(|t| t.to_rfc3339()),
            Some("2026-08-22T11:42:00+00:00".to_owned())
        );

        let raw = serde_json::json!({
            "sha": "c90d11",
            "commit": { "author": { "name": "Mara", "date": "2026-08-20T08:00:00Z" } }
        });
        let commit: Commit = serde_json::from_value(raw).unwrap();
        assert_eq!(
            commit.happened_at().map(|t| t.to_rfc3339()),
            Some("2026-08-20T08:00:00+00:00".to_owned())
        );

        // Gitea types the author date as a plain string, so it may be anything.
        let raw =
            serde_json::json!({ "sha": "c90d11", "commit": { "author": { "date": "never" } } });
        let commit: Commit = serde_json::from_value(raw).unwrap();
        assert_eq!(commit.happened_at(), None);
    }

    /// The steering fields parse from minimal records: `empty`, `mirror` and
    /// `has_pull_requests` decide whether `sync::pulls` may ask at all,
    /// `empty` and `default_branch` steer the commit walk (`sync::commits` avoids the 409
    /// an empty repository answers, and `sync::walk_order` spends the budget
    /// on the default branch first), and `comments` is the count that saves
    /// `sync::fetch_comments` a request per pull request that has no
    /// discussion.
    #[test]
    fn the_fields_the_later_passes_steer_on_are_parsed_now() {
        let repo: Repo = serde_json::from_value(serde_json::json!({
            "full_name": "tidewater/fresh", "default_branch": "trunk", "empty": true
        }))
        .unwrap();
        assert_eq!(repo.default_branch.as_deref(), Some("trunk"));
        assert!(repo.empty);
        assert!(
            !repo.can_have_pulls(),
            "an empty repository answers /pulls with 404"
        );

        // A record that does not say reads as Gitea's default: pull requests on.
        let plain: Repo =
            serde_json::from_value(serde_json::json!({ "full_name": "tidewater/plain" })).unwrap();
        assert!(plain.can_have_pulls());
        for (field, value) in [("has_pull_requests", false), ("mirror", true)] {
            let repo: Repo = serde_json::from_value(
                serde_json::json!({ "full_name": "tidewater/off", field: value }),
            )
            .unwrap();
            assert!(!repo.can_have_pulls(), "{field}={value}");
        }

        let pr: PullRequest =
            serde_json::from_value(serde_json::json!({ "number": 142, "comments": 2 })).unwrap();
        assert_eq!(pr.comments, 2);
        // Absent means none, not a parse failure: Gitea omits it on some
        // endpoints, and a default of "some" would cost a request per pull
        // request.
        let pr: PullRequest = serde_json::from_value(serde_json::json!({ "number": 7 })).unwrap();
        assert_eq!(pr.comments, 0);
    }

    /// The projection is partial on purpose: a field Gitea adds tomorrow must
    /// not stop the record deserialising, because the record is what
    /// `SyncItem::payload` keeps verbatim.
    #[test]
    fn an_unknown_field_does_not_stop_a_record_being_read() {
        let repo: Repo = serde_json::from_value(serde_json::json!({
            "full_name": "tidewater/payout-service",
            "something_gitea_1_30_added": 42
        }))
        .expect("unknown fields are ignored");
        assert_eq!(repo.full_name, "tidewater/payout-service");
    }
}
