//! Who Jira answers as, checked before a run, a refresh or a view's walk
//! reads anything (#2704).
//!
//! A bearer token Jira cannot resolve is not a failed login: the request
//! goes on **anonymously** (measured on Jira 10.3.24,
//! `live_jira_seeded`'s `a_rejected_credential_is_a_real_401…`), and
//! `/search` answers 200 with whatever anonymous may see. On an instance that
//! lets anonymous users reach `/serverInfo` and browse a project, a whole
//! walk under a dead token would hand the engine anonymous's corpus to
//! reconcile against, and every ticket anonymous cannot see would be swept;
//! an incremental run would send every saved view as gone. A token that
//! belongs to another account reads that account's corpus, with the same
//! result.
//!
//! So `/myself` is asked first. A run asks it again before it says the tickets
//! were walked whole (#3186), and once a read of one ticket after the walk got no
//! answer or a 401, to tell a Jira that is gone from that ticket (#3220). So it
//! does once a read of a board or a filter got no answer (#3226). Jira answers it 401 for an anonymous request
//! whatever the instance lets anonymous do, which is already
//! [`SourceError::Unauthorized`]. An answer that names no account, or names
//! another than the configured `username`, fails the same way, with the 401
//! the credential stands for: it is not this source's credential any more.
//!
//! *Test connection* holds `/myself` to the same rule, so a source that
//! tests green is one that syncs. Where the configured `username` names
//! another account it says so in words instead ([`another_account`]): the
//! fault a person can fix there is the field, not the credential.

use knobas_source::SourceError;

use crate::JiraConfig;
use crate::api::JiraApi;
use crate::model::Myself;

/// `Ok` when Jira answers as the account this source is configured for.
///
/// # Errors
///
/// What `/myself` answers, classified as every call is, and
/// [`SourceError::Unauthorized`] with status 401 for an answer that names no
/// account ([`account_of`]) or another account ([`another_account`]).
pub(crate) async fn confirm(api: &(dyn JiraApi + '_), cfg: &JiraConfig) -> Result<(), SourceError> {
    let me = api.myself().await?;
    match another_account(cfg, account_of(&me)?) {
        Some(_) => Err(refused()),
        None => Ok(()),
    }
}

/// The account `/myself` names, as `test_connection` reports it: `name`, or
/// else `displayName` (Jira Data Center always gives a `name`).
///
/// # Errors
///
/// [`SourceError::Unauthorized`] with status 401 for an answer that names
/// none.
pub(crate) fn account_of(me: &Myself) -> Result<&str, SourceError> {
    me.name
        .as_deref()
        .or(me.display_name.as_deref())
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .ok_or_else(refused)
}

/// The configured `username`, when it names another account than
/// `answered`.
///
/// Compared without regard to case: Jira Data Center's usernames are
/// case-blind. Against the username alone, not the account's key or e-mail:
/// a renamed account's key can be another account's name, and Jira does not
/// hold e-mail addresses unique. A source saved with no `username` (a bearer
/// token needs none to sign in) has no account to compare, so it names
/// none.
pub(crate) fn another_account<'c>(cfg: &'c JiraConfig, answered: &str) -> Option<&'c str> {
    cfg.username.as_deref().map(str::trim).filter(|configured| {
        !configured.is_empty() && configured.to_lowercase() != answered.trim().to_lowercase()
    })
}

/// What *Test connection* says when the credential signs in as `answered`
/// and the configured `username` is another account.
pub(crate) fn not_the_configured_account(answered: &str, configured: &str) -> SourceError {
    SourceError::protocol(format!(
        "this credential signs in as {answered}, not as the configured username {configured}; \
         every sync is refused until Username names the account it signs in as"
    ))
}

fn refused() -> SourceError {
    SourceError::Unauthorized { status: Some(401) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn me(answer: serde_json::Value) -> Myself {
        serde_json::from_value(answer).unwrap()
    }

    fn configured(username: &str) -> JiraConfig {
        JiraConfig::from_json(&json!({ "username": username })).unwrap()
    }

    /// The configured username names the account in any letters; a display
    /// name or another account's name does not.
    #[test]
    fn only_the_username_in_any_letters_names_the_account() {
        let mara = me(json!({ "name": "mara.lindqvist", "displayName": "Mara Lindqvist" }));
        let account = account_of(&mara).unwrap();
        for same in ["mara.lindqvist", " MARA.LINDQVIST "] {
            assert_eq!(another_account(&configured(same), account), None, "{same}");
        }
        for other in [
            "Mara Lindqvist",
            "pia.berg",
            "mara.lindqvist@tidewater.example",
        ] {
            assert_eq!(
                another_account(&configured(other), account),
                Some(other),
                "{other}"
            );
        }
        let none = JiraConfig::from_json(&json!({})).unwrap();
        assert_eq!(another_account(&none, account), None);
    }

    /// An answer that names no account is refused as unauthorized.
    #[test]
    fn an_answer_naming_no_account_is_unauthorized() {
        assert!(matches!(
            account_of(&me(json!({ "displayName": " " }))),
            Err(SourceError::Unauthorized { status: Some(401) })
        ));
    }
}
