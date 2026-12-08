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
//! So `/myself` is asked first. Jira answers it 401 for an anonymous request
//! whatever the instance lets anonymous do, which is already
//! [`SourceError::Unauthorized`]. An answer that names no account, or names
//! another than the configured `username`, fails the same way, with the 401
//! the credential stands for: it is not this source's credential any more.

use knobas_source::SourceError;

use crate::JiraConfig;
use crate::api::JiraApi;

/// `Ok` when Jira answers as the account this source is configured for.
///
/// The account is compared as `test_connection` reports it, `name` or else
/// `displayName`, and without regard to case: Jira Data Center's usernames
/// are case-blind. A source saved with no `username` (a bearer token needs
/// none to sign in) has no account to compare, so any signed-in answer is
/// taken.
///
/// # Errors
///
/// What `/myself` answers, classified as every call is, and
/// [`SourceError::Unauthorized`] with status 401 for an answer that is
/// anonymous or another account's.
pub(crate) async fn confirm(api: &(dyn JiraApi + '_), cfg: &JiraConfig) -> Result<(), SourceError> {
    let me = api.myself().await?;
    let Some(account) = me.name.or(me.display_name) else {
        return Err(refused());
    };
    match cfg.username.as_deref().map(str::trim) {
        Some(configured) if !configured.is_empty() && !same_account(configured, &account) => {
            Err(refused())
        }
        _ => Ok(()),
    }
}

/// Jira Data Center matches usernames without regard to case.
fn same_account(configured: &str, answered: &str) -> bool {
    configured.to_lowercase() == answered.trim().to_lowercase()
}

fn refused() -> SourceError {
    SourceError::Unauthorized { status: Some(401) }
}
