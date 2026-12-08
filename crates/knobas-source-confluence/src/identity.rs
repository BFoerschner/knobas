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
//!
//! *Test connection* holds the answer to the same rule, so a source that
//! tests green is one that syncs. Where the configured `username` names
//! another account it says so in words instead ([`another_account`]): the
//! fault a person can fix there is the field, not the credential.

use knobas_source::SourceError;

use crate::api::ConfluenceApi;
use crate::config::ConfluenceConfig;
use crate::model::CurrentUser;

/// `user/current`, when it answers as the account this source is
/// configured for.
///
/// # Errors
///
/// What `user/current` answers, classified as every call is, and
/// [`SourceError::Unauthorized`] with status 401 for an answer that is
/// anonymous ([`signed_in`]) or another account's ([`another_account`]).
pub(crate) async fn confirm(
    api: &(dyn ConfluenceApi + '_),
    cfg: &ConfluenceConfig,
) -> Result<CurrentUser, SourceError> {
    let (me, account) = signed_in(api.current_user().await?)?;
    match another_account(cfg, &account) {
        Some(_) => Err(refused()),
        None => Ok(me),
    }
}

/// `me` and its username, unless it is the anonymous user, which names no
/// username.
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
pub(crate) fn signed_in(me: CurrentUser) -> Result<(CurrentUser, String), SourceError> {
    let account = me
        .username
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .ok_or_else(refused)?
        .to_owned();
    Ok((me, account))
}

/// The configured `username`, when it names another account than
/// `answered`.
///
/// Compared without regard to case: Confluence Data Center's usernames are
/// case-blind. Against the username alone, not the display name, which two
/// accounts may share. A source saved with no `username` (a bearer token
/// needs none to sign in) has no account to compare, so it names none.
pub(crate) fn another_account<'c>(cfg: &'c ConfluenceConfig, answered: &str) -> Option<&'c str> {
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
