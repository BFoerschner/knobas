//! Who Confluence answers as, checked before a run or a refresh reads
//! anything (#2705).
//!
//! Every run and refresh starts with `GET /rest/api/user/current`, as the
//! guard against an answer served to a dead credential. With anonymous
//! access on, Confluence Data Center answers that call for a request it
//! cannot authenticate with **200** and an anonymous user object
//! (`"type": "anonymous"`, no username, no key). Taken as an answer, it let a
//! dead token through: a whole walk (a first sync, a cursor version bump, a
//! changed space list) handed the engine anonymous's corpus to reconcile
//! against, and every page anonymous cannot see was swept; a refresh read a
//! page anonymous cannot see as gone. A token that belongs to another
//! account reads that account's corpus, with the same result.
//!
//! So the answer is checked: anonymous (no username), or naming another
//! account than the configured `username`, fails as
//! [`SourceError::Unauthorized`] with the 401 the credential stands for.

use knobas_source::SourceError;

use crate::api::ConfluenceApi;
use crate::config::ConfluenceConfig;
use crate::model::CurrentUser;

/// `user/current`, when it answers as the account this source is
/// configured for.
///
/// The username is compared without regard to case: Confluence Data
/// Center's usernames are case-blind. A source saved with no `username` (a
/// bearer token needs none to sign in) has no account to compare, so any
/// signed-in answer is taken.
///
/// # Errors
///
/// What `user/current` answers, classified as every call is, and
/// [`SourceError::Unauthorized`] with status 401 for an answer that is
/// anonymous or another account's.
pub(crate) async fn confirm(
    api: &(dyn ConfluenceApi + '_),
    cfg: &ConfluenceConfig,
) -> Result<CurrentUser, SourceError> {
    let me = signed_in(api.current_user().await?)?;
    let answered = me.username.as_deref().unwrap_or_default();
    match cfg.username.as_deref().map(str::trim) {
        Some(configured) if !configured.is_empty() && !same_account(configured, answered) => {
            Err(refused())
        }
        _ => Ok(me),
    }
}

/// `me`, unless it is the anonymous user, which names no username.
///
/// Measured on Confluence 9.2.21 with anonymous access on, for no
/// credential and for a dead bearer token alike: `200` and
/// `{"type":"anonymous","profilePicture":{…},"displayName":"Anonymous"}`.
/// Every signed-in account has a username, so its absence is the test,
/// whatever `type` says.
///
/// # Errors
///
/// [`SourceError::Unauthorized`] with status 401 for the anonymous user.
pub(crate) fn signed_in(me: CurrentUser) -> Result<CurrentUser, SourceError> {
    let anonymous = me
        .username
        .as_deref()
        .is_none_or(|name| name.trim().is_empty());
    if anonymous { Err(refused()) } else { Ok(me) }
}

/// Confluence Data Center matches usernames without regard to case.
fn same_account(configured: &str, answered: &str) -> bool {
    configured.to_lowercase() == answered.trim().to_lowercase()
}

fn refused() -> SourceError {
    SourceError::Unauthorized { status: Some(401) }
}
