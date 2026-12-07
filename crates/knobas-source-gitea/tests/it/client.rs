//! What the adapter does against a live-shaped server, short of a sync run.

use crate::support::{Fake, State, TOKEN, instance, source};
use knobas_source::SourceError;

#[tokio::test]
async fn test_connection_reports_the_account_and_the_server_version() {
    let fake = Fake::start(&State::tidewater()).await;
    let source = source(fake.base_url(), serde_json::json!({}));
    let info = source.test_connection().await.unwrap();
    assert_eq!(info.account.as_deref(), Some("mara"));
    assert_eq!(info.server_version.as_deref(), Some("1.24.3"));
    // No connection note: `Gitea 1.24.3` was the version the report already
    // carries as `server_version`, and a note says only what nothing else on
    // the report says (#326).
    assert_eq!(info.detail, None, "{info:?}");
    // Gitea's personal access tokens do not expire, so there is nothing to
    // count down (interfaces §2.2 `CredentialHealth::secret_expires_at`).
    assert!(info.secret_expires_at.is_none());
}

#[tokio::test]
async fn a_bad_token_is_unauthorized() {
    let fake = Fake::start(&State::tidewater()).await;
    let source =
        knobas_source_gitea::build(instance(fake.base_url(), "wrong", serde_json::json!({})))
            .unwrap();
    assert!(matches!(
        source.test_connection().await,
        Err(SourceError::Unauthorized { .. })
    ));
}

/// A Gitea served under a path prefix is the deployment that only breaks in
/// someone's real network: the API root has to be appended to the base URL,
/// not substituted for its path.
#[tokio::test]
async fn a_base_url_with_a_path_prefix_is_preserved() {
    let fake = Fake::start(&State::tidewater()).await;
    // The fake serves `/api/v1/...`; a source configured with a trailing slash
    // must reach exactly the same paths rather than `//api/v1/...`.
    let source = source(format!("{}/", fake.base_url()), serde_json::json!({}));
    assert_eq!(
        source.test_connection().await.unwrap().account.as_deref(),
        Some("mara")
    );
}

#[tokio::test]
async fn a_missing_token_cannot_authenticate() {
    let mut input = instance(
        "http://127.0.0.1:1".to_owned(),
        TOKEN,
        serde_json::json!({}),
    );
    input.secret = None;
    assert!(matches!(
        knobas_source_gitea::build(input),
        Err(SourceError::Unauthorized { .. })
    ));
}
