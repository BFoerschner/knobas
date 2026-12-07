//! The entity-id grammar (interfaces §4.2, spec §5a).
//!
//! Five forms, all namespaced by the **instance** id -- `gitea:` for the
//! default instance, `gitea-eu:` for a second one (ruling P10), never the
//! literal adapter kind:
//!
//! | kind | key | example id |
//! | --- | --- | --- |
//! | repo | `owner/repo` | `gitea:tidewater/payout-service` |
//! | pr | `owner/repo#142` | `gitea:tidewater/payout-service#142` |
//! | ticket | `owner/repo/issues/7` | `gitea:tidewater/payout-service/issues/7` |
//! | commit | `owner/repo@<oid>` | `gitea:tidewater/payout-service@c90d11…` |
//! | branch | `owner/repo@refs/heads/<name>` | `gitea:tidewater/payout-service@refs/heads/feature/PAY-231-sepa-retry` |
//!
//! The `refs/heads/` prefix is load-bearing: a branch may legally be named
//! `deadbeef…` (40 hex characters), and without the prefix that branch and the
//! commit it points at would be the same entity. Ids are permanent -- links,
//! activity rows and contexts are written against them (spec §5a) -- so the
//! forms have to be unambiguous by construction, which is what [`parse_key`]
//! exists to prove.
//!
//! Owner and repository names cannot contain `/`, `#` or `@` in Gitea, so the
//! first of those characters after the repository name is always the separator.
//!
//! **An issue is not `#7`** (#1206), though Gitea numbers issues and pull
//! requests from one counter per repository and writes both as `#7`. The
//! number alone does not say which it is, and the views and writes here do
//! different things to each: a pull request's view reads `/pulls/7`, which an
//! issue answers 404. So an issue's key names it as an issue, in the path
//! Gitea's own web page for it has.

/// What separates a branch key from a commit key.
pub const BRANCH_PREFIX: &str = "refs/heads/";

/// `owner/repo`.
#[must_use]
pub fn repo_key(owner: &str, repo: &str) -> String {
    format!("{owner}/{repo}")
}

/// `owner/repo#142`.
#[must_use]
pub fn pr_key(owner: &str, repo: &str, number: u64) -> String {
    format!("{owner}/{repo}#{number}")
}

/// `owner/repo/issues/7`: an issue, which knobas mirrors as a `ticket`
/// (#1206).
#[must_use]
pub fn issue_key(owner: &str, repo: &str, number: u64) -> String {
    format!("{owner}/{repo}/{ISSUE_SEGMENT}/{number}")
}

/// What separates an issue key from a repository key.
const ISSUE_SEGMENT: &str = "issues";

/// `owner/repo@<oid>`.
///
/// The object id verbatim, as the server reports it: 40 hex characters for a
/// SHA-1 repository and 64 for a SHA-256 one (Gitea's `object_format_name`).
/// Interfaces §4.2 writes this form as `@<sha40>`; the length is the source's
/// to decide, and truncating would make two commits share an id.
#[must_use]
pub fn commit_key(owner: &str, repo: &str, oid: &str) -> String {
    format!("{owner}/{repo}@{oid}")
}

/// `owner/repo@refs/heads/<name>`.
#[must_use]
pub fn branch_key(owner: &str, repo: &str, branch: &str) -> String {
    format!("{owner}/{repo}@{BRANCH_PREFIX}{branch}")
}

/// One parsed key, the inverse of the five constructors above.
///
/// Nothing in M1 needed to go backwards -- but the forms are only unambiguous
/// if something can actually tell them apart, and this is what proves it (and
/// what M2's write-back resolves an entity id to an API path with:
/// `source::GiteaSource::key_of` dispatches every write through `parse_key`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GiteaKey {
    Repo {
        owner: String,
        repo: String,
    },
    Pr {
        owner: String,
        repo: String,
        number: u64,
    },
    Issue {
        owner: String,
        repo: String,
        number: u64,
    },
    Branch {
        owner: String,
        repo: String,
        branch: String,
    },
    Commit {
        owner: String,
        repo: String,
        sha: String,
    },
}

impl GiteaKey {
    /// The repository this entity is in, as `(owner, repo)`.
    #[must_use]
    pub fn repository(&self) -> (&str, &str) {
        match self {
            Self::Repo { owner, repo }
            | Self::Pr { owner, repo, .. }
            | Self::Issue { owner, repo, .. }
            | Self::Branch { owner, repo, .. }
            | Self::Commit { owner, repo, .. } => (owner, repo),
        }
    }
}

/// Parse the key half of an entity id (everything after the instance id).
#[must_use]
pub fn parse_key(key: &str) -> Option<GiteaKey> {
    let (owner, rest) = key.split_once('/')?;
    if owner.is_empty() || rest.is_empty() {
        return None;
    }
    // Neither an owner nor a repository name may contain `/`, `#` or `@`, so
    // the first one that appears is always the separator.
    let Some(cut) = rest.find(['/', '#', '@']) else {
        return Some(GiteaKey::Repo {
            owner: owner.to_owned(),
            repo: rest.to_owned(),
        });
    };
    let (repo, tail) = rest.split_at(cut);
    if let Some(issue) = tail.strip_prefix('/') {
        let number = issue.strip_prefix(ISSUE_SEGMENT)?.strip_prefix('/')?;
        if repo.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        return number.parse().ok().map(|number| GiteaKey::Issue {
            owner: owner.to_owned(),
            repo: repo.to_owned(),
            number,
        });
    }
    let (marker, value) = tail.split_at(1);
    if repo.is_empty() || value.is_empty() {
        return None;
    }
    let (owner, repo) = (owner.to_owned(), repo.to_owned());
    if marker == "#" {
        return value.parse().ok().map(|number| GiteaKey::Pr {
            owner,
            repo,
            number,
        });
    }
    match value.strip_prefix(BRANCH_PREFIX) {
        Some("") => None,
        Some(branch) => Some(GiteaKey::Branch {
            owner,
            repo,
            branch: branch.to_owned(),
        }),
        None => Some(GiteaKey::Commit {
            owner,
            repo,
            sha: value.to_owned(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The collision the `refs/heads/` prefix exists to prevent.
    #[test]
    fn a_branch_named_like_a_sha_is_still_a_branch() {
        let sha = "deadbeefdeadbeefdeadbeefdeadbeefdeadbeef";
        let branch = branch_key("tidewater", "payout-service", sha);
        let commit = commit_key("tidewater", "payout-service", sha);
        assert_ne!(branch, commit);
        assert!(matches!(parse_key(&branch), Some(GiteaKey::Branch { .. })));
        assert!(matches!(parse_key(&commit), Some(GiteaKey::Commit { .. })));
    }

    /// An issue and a pull request of one repository never share a number in
    /// Gitea, and still never share a key: the key says which it is (#1206).
    #[test]
    fn an_issue_is_never_read_as_a_pull_request() {
        let issue = issue_key("tidewater", "payout-service", 142);
        assert_ne!(issue, pr_key("tidewater", "payout-service", 142));
        assert!(matches!(parse_key(&issue), Some(GiteaKey::Issue { .. })));
        // A branch named like an issue path is still a branch.
        let branch = branch_key("tidewater", "payout-service", "fix/issues/7");
        assert!(matches!(parse_key(&branch), Some(GiteaKey::Branch { .. })));
    }

    #[test]
    fn malformed_keys_are_rejected() {
        for bad in [
            "",
            "noslash",
            "/payout-service",
            "tidewater/",
            "tidewater/repo#",
            "tidewater/repo#abc",
            "tidewater/repo@",
            "tidewater/repo@refs/heads/",
            "tidewater/repo/",
            "tidewater/repo/issues",
            "tidewater/repo/issues/",
            "tidewater/repo/issues/7a",
            "tidewater/repo/issues/+7",
            "tidewater/repo/pulls/7",
            "tidewater/repo/issues/7/comments",
        ] {
            assert_eq!(parse_key(bad), None, "{bad:?} should not parse");
        }
    }
}
