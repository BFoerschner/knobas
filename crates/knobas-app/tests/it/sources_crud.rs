//! Add → test → save → re-enter → delete, which is the sources view's whole
//! job (§3), plus the ordering rules interfaces §3 lays down for the keychain.

use std::sync::Arc;

use knobas_app::sources::{self, NewSource, Registry, SecretInput, SourceDraft, SourcePatch};
use knobas_secrets::{KeychainAccount, MemoryStore, Secret, SecretStore};
use knobas_source::instance::SourceInstance;
use knobas_source::{AuthMethod, Source, SourceDescriptor, SourceError};
use knobas_sync::config::AuthState;
use knobas_sync::scheduler::AdapterRegistry;
use sqlx::PgPool;

/// A registry whose adapters refuse to connect.
///
/// The compiled-in ones cannot: the mock always connects, and driving Jira at a
/// dead port would wait out `knobas_http`'s retry budget and make an app test
/// depend on another stream's timing. Without this the whole *failed*
/// credential path in `set_secret` is unreachable — and a mutation that clears
/// the backoff after a rejected password survived the entire suite because of
/// it. `crud` takes the registry as a trait object so this can exist.
/// A function rather than a value: `SourceError` is not `Clone` (frozen SPI),
/// and each `build` needs its own.
struct RefusingRegistry(fn() -> SourceError);

impl AdapterRegistry for RefusingRegistry {
    fn descriptors(&self) -> Vec<SourceDescriptor> {
        Registry::for_process().descriptors()
    }
    fn build(&self, instance: SourceInstance) -> Result<Box<dyn Source>, SourceError> {
        Ok(Box::new(Refusing {
            id: instance.id,
            error: self.0,
        }))
    }
}

struct Refusing {
    id: String,
    error: fn() -> SourceError,
}

#[async_trait::async_trait]
impl Source for Refusing {
    /// Draws nothing: this fake has no source view (#661).
    async fn view(
        &self,
        _entity: &str,
        _section: Option<&str>,
    ) -> Result<Option<knobas_source::view::SourceView>, knobas_source::SourceError> {
        Ok(None)
    }

    fn descriptor(&self) -> SourceDescriptor {
        SourceDescriptor {
            id: self.id.clone(),
            ..knobas_source_mock::descriptor_template()
        }
    }
    async fn test_connection(&self) -> Result<knobas_source::ConnectionInfo, SourceError> {
        Err((self.error)())
    }
    async fn sync(
        &self,
        _cursor: Option<knobas_source::Cursor>,
        _sink: &mut (dyn knobas_source::Sink + Send),
    ) -> Result<knobas_source::Cursor, SourceError> {
        Err((self.error)())
    }
    async fn write(
        &self,
        _op: knobas_source::WriteOp,
    ) -> Result<knobas_source::WriteReceipt, SourceError> {
        Err(SourceError::protocol("read-only"))
    }

    /// No workflow: this fake declares no `transition` write op, which is the
    /// contract battery's rule for when the read is refused (#498).
    async fn reachable_transitions(
        &self,
        entity: &str,
    ) -> Result<Vec<String>, knobas_source::SourceError> {
        Err(knobas_source::SourceError::protocol(format!(
            "this fake has no workflow, so there are no reachable transitions for {entity:?}"
        )))
    }
}

/// An adapter that *discovers* something about its instance, so the pass-through
/// from `ConnectionInfo` to `ConnectionReport` has a witness (#297).
///
/// No shipped adapter can play this part in `just check`: Jira's discovery
/// needs a Jira answering `GET /rest/api/2/field`, and the compiled-in mock
/// reaches nothing and therefore learns nothing. Without this fake the map's
/// journey across the IPC boundary is asserted by the live suite alone, and a
/// `crud::test` that computed it and dropped it would pass the whole offline
/// gate.
struct DiscoveringRegistry;

impl AdapterRegistry for DiscoveringRegistry {
    fn descriptors(&self) -> Vec<SourceDescriptor> {
        Registry::for_process().descriptors()
    }
    fn build(&self, instance: SourceInstance) -> Result<Box<dyn Source>, SourceError> {
        Ok(Box::new(Discovering { id: instance.id }))
    }
}

struct Discovering {
    id: String,
}

#[async_trait::async_trait]
impl Source for Discovering {
    /// Draws nothing: this fake has no source view (#661).
    async fn view(
        &self,
        _entity: &str,
        _section: Option<&str>,
    ) -> Result<Option<knobas_source::view::SourceView>, knobas_source::SourceError> {
        Ok(None)
    }

    fn descriptor(&self) -> SourceDescriptor {
        SourceDescriptor {
            id: self.id.clone(),
            ..knobas_source_mock::descriptor_template()
        }
    }
    async fn test_connection(&self) -> Result<knobas_source::ConnectionInfo, SourceError> {
        Ok(knobas_source::ConnectionInfo {
            account: Some("mara".to_owned()),
            discovered: std::collections::BTreeMap::from([(
                "epic_link_field".to_owned(),
                "customfield_10101".to_owned(),
            )]),
            ..knobas_source::ConnectionInfo::default()
        })
    }
    async fn sync(
        &self,
        _cursor: Option<knobas_source::Cursor>,
        _sink: &mut (dyn knobas_source::Sink + Send),
    ) -> Result<knobas_source::Cursor, SourceError> {
        Err(SourceError::protocol("not a syncing fake"))
    }
    async fn write(
        &self,
        _op: knobas_source::WriteOp,
    ) -> Result<knobas_source::WriteReceipt, SourceError> {
        Err(SourceError::protocol("read-only"))
    }

    /// No workflow: this fake declares no `transition` write op, which is the
    /// contract battery's rule for when the read is refused (#498).
    async fn reachable_transitions(
        &self,
        entity: &str,
    ) -> Result<Vec<String>, knobas_source::SourceError> {
        Err(knobas_source::SourceError::protocol(format!(
            "this fake has no workflow, so there are no reachable transitions for {entity:?}"
        )))
    }
}

struct Fixture {
    pool: PgPool,
    secrets: Arc<dyn SecretStore>,
    registry: Registry,
    id: String,
}

/// The keychain account a source's credential is stored under, spelled here so
/// every assertion below reads the key `sources::crud` writes rather than a
/// bare id -- an absence asserted under the wrong account is a test that passes
/// against nothing (`knobas_secrets::KeychainAccount`).
fn account(source_id: &str) -> KeychainAccount {
    KeychainAccount::source(source_id)
}

async fn fixture() -> Fixture {
    let pool = knobas_db::test_util::test_pool().await;
    knobas_db::migrate::run(&pool).await.unwrap();
    Fixture {
        pool,
        secrets: Arc::new(MemoryStore::new()),
        registry: Registry::for_process(),
        // `crud-<hex>` -- lowercase, dashes, under 32 characters, which is what
        // `validate_instance_id` allows.
        id: format!("crud-{}", &uuid::Uuid::new_v4().simple().to_string()[..12]),
    }
}

fn a_new_source(id: &str) -> NewSource {
    NewSource {
        id: id.to_owned(),
        adapter_kind: "mock".to_owned(),
        display_name: "Tidewater Jira".to_owned(),
        base_url: "https://jira.example.invalid".to_owned(),
        auth_kind: AuthMethod::Pat,
        // A key **this adapter's schema describes**. It was `{"flavor":
        // "datacenter"}` -- a Jira-shaped blob on a mock source, which the
        // Add-source form could never have produced, the mock declaring no
        // config properties at all. Harmless while `knobas_source_mock::build`
        // threw the config away; since #48 it reads it with
        // `deny_unknown_fields`, like every real adapter, and every path here
        // that *builds* the adapter refused the fixture.
        //
        // The store is still adapter-agnostic and this still proves it: nothing
        // in `crud` parses the blob. What validates it is the adapter, at build
        // time, which is where a configuration mistake is worth catching.
        config: serde_json::json!({ "tombstone": false }),
        secret: SecretInput::of("pat-one"),
        sync_interval_secs: 300,
        enabled: true,
        sync_by_hand: None,
    }
}

#[tokio::test]
async fn adding_a_source_writes_the_secret_first_and_returns_a_summary() {
    let f = fixture().await;
    let summary = sources::crud::add(&f.pool, &f.secrets, &f.registry, a_new_source(&f.id))
        .await
        .unwrap();

    assert_eq!(summary.id, f.id);
    assert_eq!(summary.adapter_kind, "mock");
    assert_eq!(summary.display_name, "Tidewater Jira");
    assert_eq!(summary.base_url, "https://jira.example.invalid");
    assert_eq!(summary.sync_interval_secs, 300);
    assert!(summary.enabled);
    assert_eq!(summary.config["tombstone"], false);
    assert_eq!(
        summary.health.state,
        AuthState::Unknown,
        "nothing has tested it yet"
    );
    assert!(summary.last_run.is_none());
    assert_eq!(summary.item_count, 0);
    assert!(
        !summary.kinds.is_empty(),
        "the summary carries the adapter's kind metadata"
    );
    assert!(summary.next_run_at.is_some(), "a new enabled source is due");

    assert_eq!(
        summary.auth_kind,
        Some(AuthMethod::Pat),
        "the summary names the credential kind the form submitted"
    );

    assert_eq!(
        f.secrets.get(&account(&f.id)).unwrap().unwrap().value,
        "pat-one"
    );
    assert_eq!(
        f.secrets.get(&account(&f.id)).unwrap().unwrap().kind,
        AuthMethod::Pat
    );
}

/// `auth_kind` comes off the **row**, and `list` and `add` agree about it.
///
/// The two summaries are built by different functions (`crud::list`'s loop and
/// `summarize`), so a field wired into one and forgotten in the other is a
/// column that is right on the screen a user reaches by adding a source and
/// wrong on the one they reach by reopening the view. Every method is walked
/// rather than one: `AuthKind::from_db` maps everything it does not recognise
/// to `None`, so a stored spelling that never round-trips would read as "needs
/// no credential" instead of failing.
#[tokio::test]
async fn every_stored_auth_kind_reaches_the_summary_on_both_read_paths() {
    let f = fixture().await;
    for method in [
        AuthMethod::UserPassword,
        AuthMethod::Pat,
        AuthMethod::ApiToken,
        AuthMethod::OAuth,
    ] {
        let id = format!("crud-{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
        let added = sources::crud::add(
            &f.pool,
            &f.secrets,
            &f.registry,
            NewSource {
                id: id.clone(),
                auth_kind: method,
                ..a_new_source(&id)
            },
        )
        .await
        .unwrap();
        assert_eq!(added.auth_kind, Some(method), "add returned the wrong kind");

        let listed = sources::crud::list(&f.pool, &f.registry).await.unwrap();
        let mine = listed.iter().find(|s| s.id == id).unwrap();
        assert_eq!(
            mine.auth_kind,
            Some(method),
            "{method:?} did not survive the round trip through the column"
        );
    }
}

/// A source that needs no credential says `None`, not a method it does not use.
///
/// `AuthKind::None` is what the compiled-in mock stores, and the sources view
/// has to be able to tell "authenticates with a PAT" from "authenticates with
/// nothing" -- naming a method for the second would be a column that invents a
/// credential.
#[tokio::test]
async fn a_source_that_needs_no_credential_names_no_auth_kind() {
    let f = fixture().await;
    knobas_sync::config::insert(
        &f.pool,
        &knobas_sync::config::InsertConfig {
            id: f.id.clone(),
            adapter_kind: "mock".to_owned(),
            display_name: "no credential".to_owned(),
            base_url: String::new(),
            auth_kind: knobas_sync::config::AuthKind::None,
            config: serde_json::json!({}),
            sync_interval_secs: 300,
            enabled: true,
            sync_by_hand: false,
        },
    )
    .await
    .unwrap();

    let listed = sources::crud::list(&f.pool, &f.registry).await.unwrap();
    let mine = listed.iter().find(|s| s.id == f.id).unwrap();
    assert_eq!(mine.auth_kind, None);
}

/// interfaces §3, Create: `put` the secret, then insert. If the insert fails,
/// delete the secret -- "never the other way round: a config row with no secret
/// is a source that silently 401s".
#[tokio::test]
async fn a_failed_insert_leaves_no_orphaned_keychain_item() {
    let f = fixture().await;
    sources::crud::add(&f.pool, &f.secrets, &f.registry, a_new_source(&f.id))
        .await
        .unwrap();

    // Same id again: the primary key refuses it.
    let err = sources::crud::add(&f.pool, &f.secrets, &f.registry, {
        let mut second = a_new_source(&f.id);
        second.secret = SecretInput::of("pat-two");
        second
    })
    .await
    .expect_err("a duplicate id is a conflict");
    assert!(matches!(err, sources::SourcesError::Conflict(_)), "{err:?}");

    assert_eq!(
        f.secrets.get(&account(&f.id)).unwrap().unwrap().value,
        "pat-one",
        "the failed attempt must not have overwritten or deleted the live secret"
    );
}

/// The other half of the rule: a *fresh* id whose insert fails leaves nothing
/// in the keychain either. `a_failed_insert_leaves_no_orphaned_keychain_item`
/// only shows the live secret survived a conflict; this shows the rollback
/// happens at all.
///
/// The insert is made to fail by closing the pool under it -- a database
/// failure that is *not* a unique violation, which is exactly the branch that
/// must clean up. A malformed row would not do: everything the form can get
/// wrong is refused by validation before the keychain is touched.
#[tokio::test]
async fn a_failed_insert_for_a_new_id_removes_the_secret_it_just_wrote() {
    let f = fixture().await;
    f.pool.close().await;

    let err = sources::crud::add(&f.pool, &f.secrets, &f.registry, a_new_source(&f.id))
        .await
        .expect_err("a closed pool cannot insert");
    assert!(matches!(err, sources::SourcesError::Db(_)), "{err:?}");
    assert!(
        f.secrets.get(&account(&f.id)).unwrap().is_none(),
        "the secret written before the failed insert was not removed"
    );
}

#[tokio::test]
async fn an_unknown_adapter_kind_is_refused_before_anything_is_written() {
    let f = fixture().await;
    let mut input = a_new_source(&f.id);
    input.adapter_kind = "nosuch".into();

    let err = sources::crud::add(&f.pool, &f.secrets, &f.registry, input)
        .await
        .unwrap_err();
    assert!(
        matches!(err, sources::SourcesError::UnknownAdapter(_)),
        "{err:?}"
    );
    assert!(
        f.secrets.get(&account(&f.id)).unwrap().is_none(),
        "nothing reached the keychain"
    );
    assert!(
        knobas_sync::config::get(&f.pool, &f.id)
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn an_invalid_id_or_interval_is_refused_with_a_reason() {
    let f = fixture().await;
    for bad in ["", "Jira", "jira:eu", "note", "with space", &"a".repeat(33)] {
        let mut input = a_new_source(&f.id);
        input.id = bad.to_owned();
        let err = sources::crud::add(&f.pool, &f.secrets, &f.registry, input)
            .await
            .unwrap_err();
        assert!(
            matches!(err, sources::SourcesError::Invalid(_)),
            "{bad:?} produced {err:?}"
        );
        assert!(
            f.secrets.get(&account(bad)).unwrap().is_none(),
            "{bad:?} reached the keychain"
        );
    }
    let mut input = a_new_source(&f.id);
    input.sync_interval_secs = 5;
    assert!(matches!(
        sources::crud::add(&f.pool, &f.secrets, &f.registry, input)
            .await
            .unwrap_err(),
        sources::SourcesError::Invalid(_)
    ));
}

/// SPI-10 (#1640): a base URL carrying a username or a password is refused
/// at the save with `invalid` and a reason the Add-source dialog shows, before
/// the keychain or the table is touched, and the reason does not repeat the
/// password. An edit to one is refused the same way and leaves the stored
/// address alone.
#[tokio::test]
async fn a_base_url_with_a_password_in_it_is_refused_at_the_save() {
    const PASSWORD: &str = "pw-from-a-browser-form";
    let f = fixture().await;
    let with_password = format!("https://me:{PASSWORD}@jira.example.invalid");

    let mut input = a_new_source(&f.id);
    input.base_url = with_password.clone();
    let err = sources::crud::add(&f.pool, &f.secrets, &f.registry, input)
        .await
        .unwrap_err();
    let ipc = sources::to_ipc(&err, Some(&f.id));
    assert_eq!(ipc.code, knobas_app::IpcErrorCode::Invalid, "{err:?}");
    assert!(
        ipc.message.contains("username or password"),
        "{}",
        ipc.message
    );
    assert!(!ipc.message.contains(PASSWORD), "{}", ipc.message);
    assert!(f.secrets.get(&account(&f.id)).unwrap().is_none());
    assert!(
        knobas_sync::config::get(&f.pool, &f.id)
            .await
            .unwrap()
            .is_none()
    );

    sources::crud::add(&f.pool, &f.secrets, &f.registry, a_new_source(&f.id))
        .await
        .unwrap();
    for refused in [with_password, "https://me@jira.example.invalid".to_owned()] {
        let err = sources::crud::update(
            &f.pool,
            &f.registry,
            &f.id,
            SourcePatch {
                base_url: Some(refused.clone()),
                ..SourcePatch::default()
            },
        )
        .await
        .unwrap_err();
        assert!(
            matches!(err, sources::SourcesError::Invalid(_)),
            "{refused}: {err:?}"
        );
    }
    assert_eq!(stored(&f).await.base_url, "https://jira.example.invalid");
}

/// interfaces §3, Re-enter: `put` (overwrite) → `test_connection` → write
/// `auth_state` + `auth_checked_at` → clear `backoff_until`.
#[tokio::test]
async fn re_entering_a_secret_overwrites_it_tests_it_and_releases_the_backoff() {
    let f = fixture().await;
    sources::crud::add(&f.pool, &f.secrets, &f.registry, a_new_source(&f.id))
        .await
        .unwrap();
    knobas_sync::config::set_health(&f.pool, &f.id, AuthState::Unauthorized, Some("401"), None)
        .await
        .unwrap();
    knobas_sync::config::set_backoff(
        &f.pool,
        &f.id,
        chrono::Utc::now() + chrono::Duration::hours(1),
    )
    .await
    .unwrap();

    let health = sources::crud::set_secret(
        &f.pool,
        &f.secrets,
        &crate::support::shared(f.registry.clone()),
        &knobas_app::sources::live::LiveSources::default(),
        &f.id,
        SecretInput::of("pat-two"),
    )
    .await
    .unwrap();

    assert_eq!(
        health.state,
        AuthState::Ok,
        "the mock connects, so the credential is good"
    );
    assert!(health.checked_at.is_some());
    // A good check records no detail: the adapter's connection note is not
    // credential health, and this is the one path that used to write it
    // there (#326). The mock *does* return a note, so an empty detail here is
    // the path dropping it and not the adapter having none.
    assert!(
        health.detail.is_none(),
        "a successful re-entry must not store the connection note: {health:?}"
    );
    assert_eq!(
        f.secrets.get(&account(&f.id)).unwrap().unwrap().value,
        "pat-two",
        "one item, overwritten"
    );
    let cfg = knobas_sync::config::get(&f.pool, &f.id)
        .await
        .unwrap()
        .unwrap();
    assert!(
        cfg.health.detail.is_none(),
        "the stored credential health carries no note either: {:?}",
        cfg.health
    );
    assert!(
        cfg.backoff_until.is_none(),
        "a fresh credential earns an immediate retry"
    );
    assert!(
        knobas_sync::config::due(&f.pool)
            .await
            .unwrap()
            .iter()
            .any(|d| d.id == f.id),
        "and the source is schedulable again"
    );
}

/// interfaces §3, Test (draft): the typed secret is held **in memory only**;
/// nothing is written until Save.
#[tokio::test]
async fn testing_a_draft_writes_nothing_at_all() {
    let f = fixture().await;
    let report = sources::crud::test(
        &f.pool,
        &f.secrets,
        &crate::support::shared(f.registry.clone()),
        SourceDraft {
            source_id: None,
            adapter_kind: "mock".into(),
            base_url: "https://jira.example.invalid".into(),
            auth_kind: AuthMethod::Pat,
            config: serde_json::json!({}),
            secret: Some(SecretInput::of("typed-but-not-saved")),
        },
    )
    .await
    .unwrap();

    assert!(report.ok);
    assert!(report.error.is_none());
    assert!(report.elapsed_ms < 60_000);
    // The adapter's connection note rides on the report (#326): the mock's is
    // a fixed sentence, so this pins the copy-through and not the mock.
    assert_eq!(
        report.detail.as_deref(),
        Some("compiled-in fixture; nothing was contacted"),
        "{report:?}"
    );
    assert!(
        knobas_sync::config::list(&f.pool)
            .await
            .unwrap()
            .iter()
            .all(|c| c.id != f.id)
    );
    assert!(
        f.secrets.get(&account(&f.id)).unwrap().is_none(),
        "a draft never reaches the keychain"
    );
    // ...and nothing at all was written under the *draft's* own name either.
    assert!(f.secrets.get(&account("")).unwrap().is_none());
    assert!(f.secrets.get(&account("mock")).unwrap().is_none());
}

/// A draft for a saved source with `secret: None` re-tests the stored one --
/// which is how *Test connection* works on the sources view without asking the
/// user to retype a PAT.
#[tokio::test]
async fn a_draft_for_a_saved_source_re_tests_the_stored_secret() {
    let f = fixture().await;
    sources::crud::add(&f.pool, &f.secrets, &f.registry, a_new_source(&f.id))
        .await
        .unwrap();

    let report = sources::crud::test(
        &f.pool,
        &f.secrets,
        &crate::support::shared(f.registry.clone()),
        SourceDraft {
            source_id: Some(f.id.clone()),
            adapter_kind: "mock".into(),
            base_url: "https://jira.example.invalid".into(),
            auth_kind: AuthMethod::Pat,
            config: serde_json::json!({}),
            secret: None,
        },
    )
    .await
    .unwrap();
    assert!(report.ok);

    // A saved source whose secret has been removed reports that rather than
    // pretending it tested something: `missing_secret` is a different offer
    // from "your credential was rejected" (interfaces §3, "Missing").
    f.secrets.delete(&account(&f.id)).unwrap();
    let err = sources::crud::test(
        &f.pool,
        &f.secrets,
        &crate::support::shared(f.registry.clone()),
        SourceDraft {
            source_id: Some(f.id.clone()),
            adapter_kind: "mock".into(),
            base_url: "https://jira.example.invalid".into(),
            auth_kind: AuthMethod::Pat,
            config: serde_json::json!({}),
            secret: None,
        },
    )
    .await
    .unwrap_err();
    assert!(
        matches!(
            err,
            sources::SourcesError::Secret(knobas_secrets::SecretError::NotFound)
        ),
        "{err:?}"
    );
}

/// interfaces §3, Delete: config row, then the secret, ignoring absence.
#[tokio::test]
async fn deleting_a_source_removes_its_secret_and_can_purge_its_items() {
    let f = fixture().await;
    sources::crud::add(&f.pool, &f.secrets, &f.registry, a_new_source(&f.id))
        .await
        .unwrap();
    // Code keys kept for it (ADR-0056) go with the credential.
    let key = knobas_source::passwords::OtpKey {
        secret: knobas_source::passwords::SecretText::new("JBSWY3DPEHPK3PXP"),
        digits: 6,
        period: 30,
        algorithm: knobas_source::passwords::OtpAlgorithm::Sha1,
    };
    knobas_secrets::otp::replace(
        f.secrets.as_ref(),
        &f.id,
        &[(format!("{}:e1", f.id), key)].into_iter().collect(),
    )
    .unwrap();

    sources::crud::delete(&f.pool, &f.secrets, &Default::default(), &f.id, false)
        .await
        .unwrap();
    assert!(
        knobas_secrets::otp::read(f.secrets.as_ref(), &f.id)
            .unwrap()
            .is_empty(),
        "the code keys go with it"
    );

    assert!(
        knobas_sync::config::get(&f.pool, &f.id)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        f.secrets.get(&account(&f.id)).unwrap().is_none(),
        "the keychain item goes with it"
    );

    let err = sources::crud::delete(&f.pool, &f.secrets, &Default::default(), &f.id, false)
        .await
        .unwrap_err();
    assert!(matches!(err, sources::SourcesError::NotFound(_)), "{err:?}");
}

/// ADR-0056: a source added by hand says so on both read paths and has no
/// next run, and *Syncs* sets it back to its interval and out again. Both
/// summary builders are walked, `add`'s and `list`'s, for the reason the
/// auth-kind test above gives.
#[tokio::test]
async fn a_source_added_by_hand_has_no_next_run_until_it_is_put_on_a_schedule() {
    let f = fixture().await;
    let added = sources::crud::add(
        &f.pool,
        &f.secrets,
        &f.registry,
        NewSource {
            sync_by_hand: Some(true),
            ..a_new_source(&f.id)
        },
    )
    .await
    .unwrap();
    assert!(added.sync_by_hand);
    assert!(
        added.next_run_at.is_none(),
        "a source by hand has no next run"
    );
    let listed = sources::crud::list(&f.pool, &f.registry)
        .await
        .unwrap()
        .into_iter()
        .find(|s| s.id == f.id)
        .expect("listed");
    assert!(listed.sync_by_hand, "list reads the column too");
    assert!(listed.next_run_at.is_none());

    let scheduled = sources::crud::update(
        &f.pool,
        &f.registry,
        &f.id,
        SourcePatch {
            sync_by_hand: Some(false),
            ..SourcePatch::default()
        },
    )
    .await
    .unwrap();
    assert!(!scheduled.sync_by_hand);
    assert_eq!(scheduled.sync_interval_secs, 300, "the interval it had");
    assert!(scheduled.next_run_at.is_some());

    let by_hand = sources::crud::update(
        &f.pool,
        &f.registry,
        &f.id,
        SourcePatch {
            sync_by_hand: Some(true),
            ..SourcePatch::default()
        },
    )
    .await
    .unwrap();
    assert!(by_hand.sync_by_hand);
    assert!(by_hand.next_run_at.is_none());
}

#[tokio::test]
async fn updating_a_source_cannot_change_its_id_or_its_kind() {
    let f = fixture().await;
    sources::crud::add(&f.pool, &f.secrets, &f.registry, a_new_source(&f.id))
        .await
        .unwrap();

    let summary = sources::crud::update(
        &f.pool,
        &f.registry,
        &f.id,
        SourcePatch {
            display_name: Some("Renamed".into()),
            base_url: None,
            config: None,
            sync_interval_secs: Some(600),
            enabled: Some(false),
            sync_by_hand: None,
        },
    )
    .await
    .unwrap();

    assert_eq!(summary.display_name, "Renamed");
    assert_eq!(summary.sync_interval_secs, 600);
    assert!(!summary.enabled);
    assert_eq!(
        summary.base_url, "https://jira.example.invalid",
        "an absent field is left as it was"
    );
    assert_eq!(
        summary.id, f.id,
        "the id is the entity namespace: immutable (P10)"
    );
    assert_eq!(summary.adapter_kind, "mock");
    assert!(
        summary.next_run_at.is_none(),
        "a disabled source has no next run"
    );

    assert!(matches!(
        sources::crud::update(&f.pool, &f.registry, "nope", SourcePatch::default())
            .await
            .unwrap_err(),
        sources::SourcesError::NotFound(_)
    ));
    // An interval below the floor is refused on update too, not only on add.
    assert!(matches!(
        sources::crud::update(
            &f.pool,
            &f.registry,
            &f.id,
            SourcePatch {
                sync_interval_secs: Some(5),
                ..SourcePatch::default()
            },
        )
        .await
        .unwrap_err(),
        sources::SourcesError::Invalid(_)
    ));
}

#[tokio::test]
async fn the_summary_counts_the_items_a_source_actually_mirrors() {
    let f = fixture().await;
    sources::crud::add(&f.pool, &f.secrets, &f.registry, a_new_source(&f.id))
        .await
        .unwrap();
    let entity = format!("{}:X-1", f.id);
    sqlx::query("insert into knobas.entity (id, kind, title) values ($1, 'ticket', 't')")
        .bind(&entity)
        .execute(&f.pool)
        .await
        .unwrap();
    sqlx::query(
        "insert into sync.item (entity_id, source_id, kind, title, payload)
         values ($1, $2, 'ticket', 't', '{}'::jsonb)",
    )
    .bind(&entity)
    .bind(&f.id)
    .execute(&f.pool)
    .await
    .unwrap();

    let all = sources::crud::list(&f.pool, &f.registry).await.unwrap();
    let mine = all.iter().find(|s| s.id == f.id).unwrap();
    assert_eq!(mine.item_count, 1);

    // Every other source's count is its own -- a `count(*)` with no grouping
    // would give all of them this one's.
    let other = all.iter().find(|s| s.id != f.id);
    if let Some(other) = other {
        assert_ne!(
            (other.id.as_str(), other.item_count),
            (f.id.as_str(), 1),
            "the counts are per source"
        );
    }
    assert!(
        all.windows(2).all(|w| w[0].id <= w[1].id),
        "id order, so the sources view does not reshuffle between polls"
    );
}

/// The one rule with no exceptions: no path in knobas hands a stored secret
/// back. `SecretInput` also has to redact in `Debug`, or the first
/// `tracing::debug!(?input)` anybody writes puts a PAT in a log file.
#[test]
fn nothing_in_the_ipc_surface_reads_a_secret_back() {
    let source = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/commands/sources.rs"
    ))
    .unwrap();
    assert!(
        !source.contains("secrets.get") && !source.contains("spawn::get"),
        "a command that reads a secret must not exist"
    );

    let shown = format!("{:?}", SecretInput::of("hunter2"));
    assert!(
        !shown.contains("hunter2"),
        "SecretInput leaked in Debug: {shown}"
    );

    // And the summary the sources view *does* get back carries no secret field
    // at all -- checked on the serialized shape, because that is what crosses
    // the bridge.
    let summary = serde_json::to_value(sources::SourceSummary {
        id: "s".into(),
        adapter_kind: "mock".into(),
        display_name: "S".into(),
        base_url: String::new(),
        enabled: true,
        sync_by_hand: false,
        sync_interval_secs: 300,
        config: serde_json::json!({}),
        health: knobas_sync::config::CredentialHealth {
            source_id: "s".into(),
            state: AuthState::Ok,
            checked_at: None,
            detail: None,
            secret_expires_at: None,
            hold: None,
        },
        last_run: None,
        next_run_at: None,
        item_count: 0,
        auth_kind: Some(AuthMethod::Pat),
        kinds: Vec::new(),
        roles: Vec::new(),
        role_misses: Vec::new(),
        write_ops: Vec::new(),
    })
    .unwrap();
    let keys: Vec<&str> = summary
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert!(
        !keys.iter().any(|k| k.contains("secret")),
        "SourceSummary grew a secret-shaped field: {keys:?}"
    );
}

/// **P7, on the path a user actually reaches.** Retyping a password that is
/// still wrong must not release the backoff.
///
/// Clearing it would put the source straight back in front of a system that
/// just refused it, on a timer — which for a Jira DC is how an account earns a
/// CAPTCHA lockout. The credential is still stored (the user asked for that,
/// and a stored-but-rejected secret is what `unauthorized` means), the health
/// says so, and the schedule stays held off.
#[tokio::test]
async fn a_credential_that_is_still_wrong_does_not_release_the_backoff() {
    let f = fixture().await;
    sources::crud::add(&f.pool, &f.secrets, &f.registry, a_new_source(&f.id))
        .await
        .unwrap();

    let held_until = chrono::Utc::now() + chrono::Duration::hours(1);
    knobas_sync::config::set_backoff(&f.pool, &f.id, held_until)
        .await
        .unwrap();

    let refusing = RefusingRegistry(SourceError::unauthorized);
    let health = sources::crud::set_secret(
        &f.pool,
        &f.secrets,
        &crate::support::shared(refusing),
        &knobas_app::sources::live::LiveSources::default(),
        &f.id,
        SecretInput::of("still-wrong"),
    )
    .await
    .unwrap();

    assert_eq!(health.state, AuthState::Unauthorized);
    // A failed check keeps recording what went wrong -- that half of the
    // column is credential health proper (#326).
    assert_eq!(
        health.detail.as_deref(),
        Some("unauthorized"),
        "the error text is what a rejected re-entry records: {health:?}"
    );
    let cfg = knobas_sync::config::get(&f.pool, &f.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        cfg.health.detail.as_deref(),
        Some("unauthorized"),
        "and it is what the row holds afterwards"
    );
    assert_eq!(
        cfg.backoff_until.map(|t| t.timestamp()),
        Some(held_until.timestamp()),
        "a rejected credential must leave the backoff exactly where it was"
    );
    assert!(
        knobas_sync::config::due(&f.pool)
            .await
            .unwrap()
            .iter()
            .all(|d| d.id != f.id),
        "and the source must not be schedulable again"
    );
    assert_eq!(
        f.secrets.get(&account(&f.id)).unwrap().unwrap().value,
        "still-wrong",
        "the user asked for it to be stored; `unauthorized` means stored and rejected"
    );
}

/// The same path with a source that could not be *reached*: the credential is
/// not accused, and the backoff still stands.
#[tokio::test]
async fn an_unreachable_source_does_not_blame_the_credential_or_release_the_backoff() {
    let f = fixture().await;
    sources::crud::add(&f.pool, &f.secrets, &f.registry, a_new_source(&f.id))
        .await
        .unwrap();
    let held_until = chrono::Utc::now() + chrono::Duration::hours(1);
    knobas_sync::config::set_backoff(&f.pool, &f.id, held_until)
        .await
        .unwrap();

    let refusing = RefusingRegistry(|| SourceError::Unreachable("dns".to_owned()));
    let health = sources::crud::set_secret(
        &f.pool,
        &f.secrets,
        &crate::support::shared(refusing),
        &knobas_app::sources::live::LiveSources::default(),
        &f.id,
        SecretInput::of("probably-fine"),
    )
    .await
    .unwrap();

    assert_eq!(
        health.state,
        AuthState::Unreachable,
        "a network failure says nothing about the PAT"
    );
    assert!(
        knobas_sync::config::get(&f.pool, &f.id)
            .await
            .unwrap()
            .unwrap()
            .backoff_until
            .is_some()
    );
}

/// *Test connection* on a **saved** source uses the source's stored
/// configuration, not the draft's.
///
/// The draft describes the form on screen. Building from it would let a green
/// tick stand over a configuration no scheduled run ever attempts — the
/// divergence the widened `auth_kind` opened. Shown by giving the draft an
/// adapter kind that does not exist: if the draft decided, this would be
/// `UnknownAdapter`; because the stored row decides, it succeeds.
#[tokio::test]
async fn testing_a_saved_source_uses_its_stored_configuration() {
    let f = fixture().await;
    sources::crud::add(&f.pool, &f.secrets, &f.registry, a_new_source(&f.id))
        .await
        .unwrap();

    let report = sources::crud::test(
        &f.pool,
        &f.secrets,
        &crate::support::shared(f.registry.clone()),
        SourceDraft {
            source_id: Some(f.id.clone()),
            adapter_kind: "nosuch".into(),
            base_url: "https://somewhere-else.invalid".into(),
            auth_kind: AuthMethod::OAuth,
            config: serde_json::json!({ "flavor": "cloud" }),
            secret: None,
        },
    )
    .await
    .expect("the stored row decides, and it names a kind that exists");
    assert!(report.ok);

    // ...and a draft for a source that is not saved at all is refused rather
    // than tested against nothing.
    let gone = format!("gone-{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
    let err = sources::crud::test(
        &f.pool,
        &f.secrets,
        &crate::support::shared(f.registry.clone()),
        SourceDraft {
            source_id: Some(gone.clone()),
            adapter_kind: "mock".into(),
            base_url: String::new(),
            auth_kind: AuthMethod::Pat,
            config: serde_json::json!({}),
            secret: Some(SecretInput::of("x")),
        },
    )
    .await
    .unwrap_err();
    assert!(
        matches!(&err, sources::SourcesError::NotFound(id) if *id == gone),
        "{err:?}"
    );
}

/// What an adapter learned about its own instance reaches the form (#297).
///
/// `ConnectionInfo::discovered` -> `ConnectionReport::discovered`, unchanged
/// and unfiltered: this layer does not know what any key means, and the
/// dialog is what acts on it.
///
/// That *Test connection* writes nothing is
/// [`testing_a_draft_writes_nothing_at_all`]'s claim and is not restated
/// here: this fixture shares its database with every other test in the
/// file, so "no source rows exist" is a claim about the neighbours rather
/// than about this call -- which is the shape #300 had just finished fixing
/// elsewhere. Nothing in the discovery path writes, and the code that would
/// is the same code that test already covers.
#[tokio::test]
async fn a_discovered_config_value_reaches_the_report() {
    let f = fixture().await;
    let report = sources::crud::test(
        &f.pool,
        &f.secrets,
        &crate::support::shared(DiscoveringRegistry),
        SourceDraft {
            source_id: None,
            adapter_kind: "mock".into(),
            base_url: "https://jira.example.invalid".into(),
            auth_kind: AuthMethod::Pat,
            config: serde_json::json!({}),
            secret: Some(SecretInput::of("typed-but-not-saved")),
        },
    )
    .await
    .unwrap();

    assert!(report.ok, "{report:?}");
    assert_eq!(
        report.discovered.get("epic_link_field").map(String::as_str),
        Some("customfield_10101"),
        "what the adapter learned must reach the dialog: {report:?}"
    );
}

/// …and a test that **failed** reports an empty map, so one server's ids can
/// never be offered for another.
#[tokio::test]
async fn a_failed_test_discovers_nothing() {
    let f = fixture().await;
    let report = sources::crud::test(
        &f.pool,
        &f.secrets,
        &crate::support::shared(RefusingRegistry(SourceError::unauthorized)),
        SourceDraft {
            source_id: None,
            adapter_kind: "mock".into(),
            base_url: "https://jira.example.invalid".into(),
            auth_kind: AuthMethod::Pat,
            config: serde_json::json!({}),
            secret: Some(SecretInput::of("refused")),
        },
    )
    .await
    .unwrap();

    assert!(!report.ok, "{report:?}");
    assert!(report.discovered.is_empty(), "{report:?}");
    // And no note: a test that did not connect has nothing to say about the
    // far end, and `error` already carries what went wrong (#326).
    assert!(report.detail.is_none(), "{report:?}");
}

// -- The optional account (issue #452) ----------------------------------------

/// A Kuma source, which is the one adapter kind whose write ops depend on a
/// credential. `mock` cannot stand in for it here: what is being asserted is
/// that an *instance* declares differently from its kind, and only this
/// adapter does.
fn a_kuma_source(id: &str, account: Option<(&str, &str)>) -> NewSource {
    NewSource {
        id: id.to_owned(),
        adapter_kind: knobas_source_kuma::ADAPTER_KIND.to_owned(),
        display_name: "Uptime Kuma".to_owned(),
        base_url: "http://127.0.0.1:3001".to_owned(),
        auth_kind: AuthMethod::ApiToken,
        config: serde_json::json!({}),
        secret: SecretInput {
            value: Some("uk1_metrics".to_owned()),
            account: account.map(|(username, password)| sources::AccountInput {
                username: username.to_owned(),
                password: password.to_owned(),
            }),
        },
        sync_interval_secs: 300,
        enabled: true,
        sync_by_hand: None,
    }
}

async fn stored(f: &Fixture) -> knobas_sync::config::SourceConfigRow {
    knobas_sync::config::get(&f.pool, &f.id)
        .await
        .unwrap()
        .expect("the source row")
}

/// **Issue #452's first criterion, at the seam the app decides it on.**
///
/// The same key, the same base URL, the same adapter: a source added with only
/// the key offers nothing to write, and one added with the account offers both
/// ops. Nothing else about the source differs, which is what makes this a fact
/// about the credential rather than about the configuration.
#[tokio::test]
async fn only_a_source_with_an_account_offers_write_ops() {
    let f = fixture().await;
    sources::crud::add(&f.pool, &f.secrets, &f.registry, a_kuma_source(&f.id, None))
        .await
        .unwrap();
    assert_eq!(
        sources::crud::instance_write_ops(
            &f.secrets,
            &crate::support::shared(f.registry.clone()),
            &stored(&f).await
        )
        .await,
        Vec::<String>::new()
    );

    let g = fixture().await;
    sources::crud::add(
        &g.pool,
        &g.secrets,
        &g.registry,
        a_kuma_source(&g.id, Some(("knobas", "knobas-dev"))),
    )
    .await
    .unwrap();
    assert_eq!(
        sources::crud::instance_write_ops(
            &g.secrets,
            &crate::support::shared(g.registry.clone()),
            &stored(&g).await
        )
        .await,
        ["pause_monitor", "resume_monitor", "create_monitor"]
    );
}

/// **The other half of that criterion: "without re-entering the key".**
///
/// The account is added through the ordinary re-enter path with `value: None`,
/// and both the stored key and the new account are in the item afterwards. The
/// key assertion is the one that matters: knobas may never read a credential
/// back, so a reader adding an account has no way to retype an API key Uptime
/// Kuma showed them once — if absent meant *clear*, adding the account would
/// silently stop the source reading, and the roster would go on drawing the
/// last sync's monitors while nothing polled them.
#[tokio::test]
async fn adding_an_account_keeps_the_stored_key_and_turns_the_write_ops_on() {
    let f = fixture().await;
    sources::crud::add(&f.pool, &f.secrets, &f.registry, a_kuma_source(&f.id, None))
        .await
        .unwrap();
    assert!(
        sources::crud::instance_write_ops(
            &f.secrets,
            &crate::support::shared(f.registry.clone()),
            &stored(&f).await
        )
        .await
        .is_empty()
    );

    sources::crud::set_secret(
        &f.pool,
        &f.secrets,
        &crate::support::shared(f.registry.clone()),
        &knobas_app::sources::live::LiveSources::default(),
        &f.id,
        SecretInput {
            value: None,
            account: Some(sources::AccountInput {
                username: "knobas".to_owned(),
                password: "knobas-dev".to_owned(),
            }),
        },
    )
    .await
    .unwrap();

    let kept = f
        .secrets
        .get(&account(&f.id))
        .unwrap()
        .expect("the credential");
    assert_eq!(kept.value, "uk1_metrics", "the key was kept, not cleared");
    assert_eq!(kept.kind, AuthMethod::ApiToken);
    let account = kept.account.expect("the account was added");
    assert_eq!(account.username, "knobas");
    assert_eq!(account.password, "knobas-dev");

    assert_eq!(
        sources::crud::instance_write_ops(
            &f.secrets,
            &crate::support::shared(f.registry.clone()),
            &stored(&f).await
        )
        .await,
        ["pause_monitor", "resume_monitor", "create_monitor"],
        "the write ops flipped on with no other change"
    );
}

/// The same rule read the other way: replacing the key does not throw away the
/// account beside it.
///
/// This is the direction a reader meets when a Kuma API key is rotated. Losing
/// the account there would take the Pause and Resume buttons off the Monitors
/// tab, and nothing on screen would say why.
#[tokio::test]
async fn re_entering_the_key_keeps_the_stored_account() {
    let f = fixture().await;
    sources::crud::add(
        &f.pool,
        &f.secrets,
        &f.registry,
        a_kuma_source(&f.id, Some(("knobas", "knobas-dev"))),
    )
    .await
    .unwrap();

    sources::crud::set_secret(
        &f.pool,
        &f.secrets,
        &crate::support::shared(f.registry.clone()),
        &knobas_app::sources::live::LiveSources::default(),
        &f.id,
        SecretInput::of("uk1_rotated"),
    )
    .await
    .unwrap();

    let kept = f
        .secrets
        .get(&account(&f.id))
        .unwrap()
        .expect("the credential");
    assert_eq!(kept.value, "uk1_rotated");
    assert_eq!(
        kept.account.expect("the account survived").username,
        "knobas"
    );
}

/// A keychain that refuses to answer is asked which buttons to draw, not
/// whether the app may run.
///
/// Absence is `Ok(None)` and is covered above; the refusals a person actually
/// meets are not absence. A locked keychain, `errSecAuthFailed` and a *Deny*
/// on the prompt all arrive as `SecretError::Backend`, and this asks what the
/// two surfaces reading this function do with one. Both must survive it: the
/// Monitors tab reads its roster out of the database and needs the keychain
/// only to decide whether to draw Pause and Resume, and `submit_write` checks
/// the union of the kind's ops and the instance's -- so a propagated refusal
/// would refuse a Jira `comment`, an op the *kind* declares and no credential
/// gates, because a keychain that write never had to open would not open.
///
/// `backup_ipc`'s `a_keychain_that_refuses_one_source_still_settles_the_others`
/// is this same failure met from the other side, which is why it is worth a
/// test of its own here rather than a comment.
#[tokio::test]
async fn a_keychain_that_refuses_to_answer_offers_nothing_rather_than_failing() {
    struct Refuses;

    impl SecretStore for Refuses {
        fn get(
            &self,
            _account: &knobas_secrets::KeychainAccount,
        ) -> Result<Option<Secret>, knobas_secrets::SecretError> {
            Err(knobas_secrets::SecretError::Backend(
                "the keychain is locked".to_owned(),
            ))
        }

        fn put(
            &self,
            _: &knobas_secrets::KeychainAccount,
            _: &Secret,
        ) -> Result<(), knobas_secrets::SecretError> {
            unreachable!("this test only reads")
        }

        fn delete(
            &self,
            _: &knobas_secrets::KeychainAccount,
        ) -> Result<(), knobas_secrets::SecretError> {
            unreachable!("this test only reads")
        }
    }

    let f = fixture().await;
    sources::crud::add(
        &f.pool,
        &f.secrets,
        &f.registry,
        a_kuma_source(&f.id, Some(("knobas", "knobas-dev"))),
    )
    .await
    .unwrap();
    // The account really is stored, so the empty answer below is the refusal
    // and not a source that never had one.
    assert_eq!(
        sources::crud::instance_write_ops(
            &f.secrets,
            &crate::support::shared(f.registry.clone()),
            &stored(&f).await
        )
        .await,
        ["pause_monitor", "resume_monitor", "create_monitor"]
    );

    let locked: Arc<dyn SecretStore> = Arc::new(Refuses);
    assert_eq!(
        sources::crud::instance_write_ops(
            &locked,
            &crate::support::shared(f.registry.clone()),
            &stored(&f).await
        )
        .await,
        Vec::<String>::new(),
        "a refused keychain offers nothing; it does not take the surface down with it"
    );
}

/// A source that has never had a credential cannot *keep* one, and says so
/// rather than storing an empty string.
#[tokio::test]
async fn a_re_enter_with_nothing_typed_and_nothing_stored_is_refused() {
    let f = fixture().await;
    sources::crud::add(&f.pool, &f.secrets, &f.registry, a_kuma_source(&f.id, None))
        .await
        .unwrap();
    f.secrets.delete(&account(&f.id)).unwrap();

    let refused = sources::crud::set_secret(
        &f.pool,
        &f.secrets,
        &crate::support::shared(f.registry.clone()),
        &knobas_app::sources::live::LiveSources::default(),
        &f.id,
        SecretInput::default(),
    )
    .await;
    assert!(
        matches!(refused, Err(sources::SourcesError::Invalid(_))),
        "got {refused:?}"
    );
    assert!(
        f.secrets.get(&account(&f.id)).unwrap().is_none(),
        "a refused re-enter stores nothing"
    );
}

/// And a brand-new source cannot *keep* one either: there is nothing stored
/// for a source that does not exist yet.
#[tokio::test]
async fn adding_a_source_with_no_typed_credential_is_refused_by_name() {
    let f = fixture().await;
    let mut input = a_kuma_source(&f.id, Some(("knobas", "knobas-dev")));
    input.secret.value = None;
    let refused = sources::crud::add(&f.pool, &f.secrets, &f.registry, input).await;
    assert!(
        matches!(refused, Err(sources::SourcesError::Invalid(_))),
        "got {refused:?}"
    );
    assert!(
        knobas_sync::config::get(&f.pool, &f.id)
            .await
            .unwrap()
            .is_none(),
        "a refused add writes no row"
    );
    assert!(f.secrets.get(&account(&f.id)).unwrap().is_none());
}

/// Each adapter declares its own sync-interval floor (#1187): Uptime Kuma 45 s,
/// TeamCity 20 s, the rest 60 s. The numbers are the ticket's, written out,
/// not read from the descriptors: a test that read the floor back from the
/// template would pass through any edit to it.
///
/// An interval one second under the floor is refused on create **and** on
/// edit, and the refusal names that floor; the floor itself is accepted on
/// both paths.
#[tokio::test]
async fn each_adapter_refuses_an_interval_under_its_own_floor_and_names_it() {
    let f = fixture().await;
    for (kind, floor) in [
        ("kuma", 45_u32),
        ("teamcity", 20),
        ("jira", 60),
        ("confluence", 60),
        ("gitea", 60),
    ] {
        let template = f
            .registry
            .templates()
            .into_iter()
            .find(|t| t.adapter_kind == kind)
            .unwrap();
        let id = format!("{}-{kind}", &f.id[..17]);
        let source = |secs: u32| NewSource {
            id: id.clone(),
            adapter_kind: kind.to_owned(),
            display_name: kind.to_owned(),
            base_url: "https://example.invalid".to_owned(),
            auth_kind: template.auth_methods[0],
            config: serde_json::json!({}),
            secret: SecretInput::of("token"),
            sync_interval_secs: secs,
            enabled: true,
            sync_by_hand: None,
        };
        let floor_named = |err: &sources::SourcesError| match err {
            sources::SourcesError::Invalid(why) => why.contains(&format!("{floor} seconds")),
            _ => false,
        };

        let err = sources::crud::add(&f.pool, &f.secrets, &f.registry, source(floor - 1))
            .await
            .unwrap_err();
        assert!(
            floor_named(&err),
            "{kind} at {}s on add: {err:?}",
            floor - 1
        );

        let added = sources::crud::add(&f.pool, &f.secrets, &f.registry, source(floor))
            .await
            .unwrap_or_else(|e| panic!("{kind} at its {floor}s floor on add: {e:?}"));
        assert_eq!(added.sync_interval_secs, floor);

        let edit = |secs: u32| SourcePatch {
            sync_interval_secs: Some(secs),
            ..SourcePatch::default()
        };
        let err = sources::crud::update(&f.pool, &f.registry, &id, edit(floor - 1))
            .await
            .unwrap_err();
        assert!(
            floor_named(&err),
            "{kind} at {}s on edit: {err:?}",
            floor - 1
        );
        let stored = knobas_sync::config::get(&f.pool, &id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            stored.sync_interval_secs, floor,
            "a refused edit wrote nothing"
        );

        sources::crud::update(&f.pool, &f.registry, &id, edit(floor + 1))
            .await
            .unwrap();
        let back = sources::crud::update(&f.pool, &f.registry, &id, edit(floor))
            .await
            .unwrap_or_else(|e| panic!("{kind} at its {floor}s floor on edit: {e:?}"));
        assert_eq!(back.sync_interval_secs, floor);
    }
}

/// A registry whose mock template claims a role, as a built-in adapter's does.
struct ClaimingRegistry;

/// The claim `ClaimingRegistry`'s template makes: a custom role, the one kind
/// of claim the mock can make without filling a built-in role's minimum.
fn the_claim() -> knobas_source::role::RoleClaim {
    knobas_source::role::RoleClaim::new("mock:demo-host", [])
}

impl AdapterRegistry for ClaimingRegistry {
    fn descriptors(&self) -> Vec<SourceDescriptor> {
        Registry::for_process()
            .descriptors()
            .into_iter()
            .map(|template| {
                if template.adapter_kind == "mock" {
                    SourceDescriptor {
                        roles: vec![the_claim()],
                        ..template
                    }
                } else {
                    template
                }
            })
            .collect()
    }
    fn build(&self, instance: SourceInstance) -> Result<Box<dyn Source>, SourceError> {
        Registry::for_process().build(instance)
    }
}

/// The source list carries each source's role claims, read from its adapter's
/// template like its kinds (#1196): the shell picks each surface's sources by
/// them, never by adapter kind.
#[tokio::test]
async fn the_source_list_carries_the_role_claims_of_each_sources_adapter() {
    let f = fixture().await;
    let added = sources::crud::add(&f.pool, &f.secrets, &ClaimingRegistry, a_new_source(&f.id))
        .await
        .unwrap();
    assert_eq!(added.roles, [the_claim()], "add answers the claims too");

    let listed = sources::crud::list(&f.pool, &ClaimingRegistry)
        .await
        .unwrap();
    let row = listed.iter().find(|row| row.id == f.id).unwrap();
    assert_eq!(row.roles, [the_claim()]);

    let builtin = sources::crud::list(&f.pool, &f.registry).await.unwrap();
    let row = builtin.iter().find(|row| row.id == f.id).unwrap();
    let claimed: Vec<&str> = row.roles.iter().map(|c| c.role.as_str()).collect();
    assert_eq!(
        claimed,
        ["code-host", "ticket-system", "ci", "wiki", "monitoring"],
        "the built-in mock claims the roles its corpus fills (#1229, #1240)"
    );
}

/// The source list carries each standing role miss the sync engine kept
/// (#1199), for the roles the adapter still claims: a miss of a role it no
/// longer claims is drawn for nobody and is left out.
#[tokio::test]
async fn the_source_list_carries_the_misses_of_the_roles_still_claimed() {
    let f = fixture().await;
    sources::crud::add(&f.pool, &f.secrets, &ClaimingRegistry, a_new_source(&f.id))
        .await
        .unwrap();
    for role in [the_claim().role.as_str(), "ticket-system"] {
        crate::support::role_miss(
            &f.pool,
            &f.id,
            role,
            "demo",
            "status_name",
            "fields.statuss.name",
        )
        .await;
    }

    let listed = sources::crud::list(&f.pool, &ClaimingRegistry)
        .await
        .unwrap();
    let row = listed.iter().find(|row| row.id == f.id).unwrap();
    assert_eq!(
        row.role_misses,
        [knobas_source::role::data::RoleMiss {
            role: the_claim().role,
            kind: "demo".into(),
            field: "status_name".into(),
            path: "fields.statuss.name".into(),
        }]
    );
    let updated = sources::crud::update(
        &f.pool,
        &ClaimingRegistry,
        &f.id,
        sources::SourcePatch::default(),
    )
    .await
    .unwrap();
    assert_eq!(
        updated.role_misses, row.role_misses,
        "update answers them too"
    );
}
