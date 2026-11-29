//! **An external password manager on the Secrets page** (#2668, ADR-0056,
//! ADR-0065 *The two permissions*): the fixture patched into a vault
//! installs only from a manifest that asks for the `passwords` permission;
//! a source of it syncs and fills the role; and a reveal through the page's
//! commands is one live request to the vault, never sent again, held for 30
//! seconds, and copied on the Rust side.
//!
//! The vault is a local stand-in for the product, as the host's network
//! tests use.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use knobas_app::commands::passwords::{self as cmd, ReadAnswer};
use knobas_app::passwords::PasswordsState;
use knobas_app::passwords::clipboard::ClipboardPort;
use knobas_app::sources::install::{self, InstallError};
use knobas_app::sources::{Registry, SourcesState};
use knobas_source::passwords::SecretRef;
use knobas_sync::role_check::Judged;
use knobas_sync::scheduler::{AdapterRegistry, RunConnections, SchedulerDeps, SyncEvents};
use sqlx::PgPool;
use tauri::Manager as _;
use tauri::test::MockRuntime;

use crate::external_adapter_install::{manifest_for, patched, release, scratch};

/// The fixture as a vault: its one literal flipped (`family::passwords`).
fn vault_bytes() -> Vec<u8> {
    patched(
        &crate::external_adapter_install::fixture_bytes(),
        "passwords-role:no!",
        "passwords-role:yes",
    )
}

const ASKS: &str = "No password of the vault shows or copies.";

/// The vault's manifest, asking for the passwords permission.
fn asking_for_passwords(artifact: &[u8]) -> serde_json::Value {
    let mut manifest = manifest_for(artifact);
    manifest["permissions"] =
        serde_json::json!([{ "id": "passwords", "required": true, "without": ASKS }]);
    manifest
}

/// Install the vault under `manifest` as the dialog does: the preview the
/// reader is shown, then the install that confirm grants.
async fn install(
    pool: &PgPool,
    registry: &Registry,
    store: &Path,
    manifest: &serde_json::Value,
) -> Result<install::InstalledAdapter, InstallError> {
    let artifact = vault_bytes();
    let (_dir, path) = release(&artifact, &manifest.to_string());
    let input = path.display().to_string();
    let endpoints = knobas_app::sources::remote::Endpoints::default();
    let shown = install::preview_install(registry, &endpoints, &input).await?;
    install::install_from(
        pool,
        registry,
        store,
        &endpoints,
        &input,
        Some(&shown.confirm_sha256),
    )
    .await
}

/// A component that claims the role is refused from a manifest that asks
/// for no passwords permission, and installs from one that asks for it.
#[tokio::test]
async fn a_vault_installs_only_under_the_passwords_permission() {
    let (pool, _connector) = scratch("vault-install").await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    let artifact = vault_bytes();
    let mut credential = manifest_for(&artifact);
    credential["permissions"] =
        serde_json::json!([{ "id": "credential", "required": true, "without": "No sign-in." }]);
    for unasked in [manifest_for(&artifact), credential] {
        let Err(error) = install(&pool, &registry, store.path(), &unasked).await else {
            panic!("a vault that asks for no passwords permission must not install");
        };
        assert_eq!(
            error.to_ipc().message,
            "install refused: the adapter claims the passwords role, and its manifest \
             does not ask for the passwords permission, without which knobas lets no adapter \
             read a password"
        );
    }
    // Asked, and not granted: an install no reader confirmed.
    let (_dir, path) = release(&artifact, &asking_for_passwords(&artifact).to_string());
    assert!(matches!(
        install::install(&pool, &registry, store.path(), &path).await,
        Err(InstallError::Unconfirmed(id)) if id == "passwords"
    ));
    let shown = install::preview_install(
        &registry,
        &knobas_app::sources::remote::Endpoints::default(),
        &path.display().to_string(),
    )
    .await
    .expect("the preview passes");
    assert_eq!(
        shown.permissions,
        [install::AdapterPermission {
            id: "passwords".to_owned(),
            required: true,
            without: ASKS.to_owned(),
        }],
        "the dialog says it reads passwords"
    );
    let installed = install(
        &pool,
        &registry,
        store.path(),
        &asking_for_passwords(&artifact),
    )
    .await
    .expect("the vault installs once the reader granted the permission");
    assert_eq!(installed.adapter_kind, "wasm-fixture");
}

/// How the stand-in vault answers a path.
fn answer(path: &str) -> Option<&'static str> {
    match path {
        "/vault/pw-gate/password" => Some("Tide-Gauge-7"),
        "/vault/pw-gate/field/PIN" => Some("4412"),
        // Hung up on before it answers.
        _ => None,
    }
}

/// A stand-in vault on a local port; the request lines it was sent.
async fn stand_in() -> (String, Arc<Mutex<Vec<String>>>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let received: Arc<Mutex<Vec<String>>> = Arc::default();
    let log = Arc::clone(&received);
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let log = Arc::clone(&log);
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 1024];
                while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
                    match socket.read(&mut chunk).await {
                        Ok(0) | Err(_) => return,
                        Ok(n) => buf.extend_from_slice(&chunk[..n]),
                    }
                }
                let head = String::from_utf8_lossy(&buf).into_owned();
                let line: Vec<&str> = head.split_whitespace().take(2).collect();
                let path = line.get(1).copied().unwrap_or_default().to_owned();
                log.lock().unwrap().push(line.join(" "));
                if let Some(body) = answer(&path) {
                    let reply = format!(
                        "HTTP/1.1 200 OK\r\ncontent-length: {}\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = socket.write_all(reply.as_bytes()).await;
                }
                let _ = socket.shutdown().await;
            });
        }
    });
    (url, received)
}

#[derive(Clone, Default)]
struct Board(Arc<Mutex<Option<String>>>);

impl ClipboardPort for Board {
    fn set_secret(&mut self, text: &str) -> Result<(), String> {
        *self.0.lock().unwrap() = Some(text.to_owned());
        Ok(())
    }
    fn text(&mut self) -> Result<Option<String>, String> {
        Ok(self.0.lock().unwrap().clone())
    }
    fn clear(&mut self) -> Result<(), String> {
        *self.0.lock().unwrap() = None;
        Ok(())
    }
}

struct Connections(knobas_db::embedded::Connector);

#[async_trait]
impl RunConnections for Connections {
    async fn open(&self) -> Result<sqlx::PgConnection, sqlx::Error> {
        self.0.connect().await
    }
}

struct Quiet;

impl SyncEvents for Quiet {
    fn sync_state(&self, _status: knobas_sync::SourceSyncStatus) {}
    fn source_health(&self, _health: knobas_sync::CredentialHealth) {}
    fn activity_new(&self, _row: knobas_core::activity::ActivityRow) {}
}

/// The vault installed under the permission, a source `vault` of it at the
/// stand-in synced, and the page's state over them.
struct Vault {
    app: tauri::App<MockRuntime>,
    board: Board,
    received: Arc<Mutex<Vec<String>>>,
    _store: tempfile::TempDir,
}

impl Vault {
    async fn new(label: &str) -> Self {
        let (pool, connector) = scratch(label).await;
        let store = tempfile::tempdir().unwrap();
        let registry = Registry::default();
        let artifact = vault_bytes();
        install(
            &pool,
            &registry,
            store.path(),
            &asking_for_passwords(&artifact),
        )
        .await
        .expect("the vault installs");
        let (url, received) = stand_in().await;
        knobas_sync::config::insert(
            &pool,
            &knobas_sync::config::InsertConfig {
                id: "vault".to_owned(),
                adapter_kind: "wasm-fixture".to_owned(),
                display_name: "Harbour vault".to_owned(),
                base_url: url.clone(),
                auth_kind: knobas_sync::config::AuthKind::None,
                config: serde_json::json!({}),
                sync_interval_secs: 86_400,
                enabled: true,
                sync_by_hand: true,
            },
        )
        .await
        .expect("the source row is written");
        let source = registry
            .build(knobas_source::instance::SourceInstance {
                id: "vault".to_owned(),
                kind: "wasm-fixture".to_owned(),
                display_name: "Harbour vault".to_owned(),
                base_url: url,
                auth: None,
                secret: None,
                account: None,
                config: serde_json::json!({}),
            })
            .expect("the vault builds");
        let mut conn = connector.connect().await.unwrap();
        knobas_sync::run_from_stored_cursor(&mut conn, &pool, source.as_ref())
            .await
            .expect("the vault syncs");
        let judged = knobas_sync::role_check::load(&mut conn, "vault")
            .await
            .unwrap();
        assert_eq!(
            judged.get(knobas_source::role::PASSWORDS),
            Some(&Judged::Filled),
            "the first sync's data check filled the role: {judged:?}"
        );
        drop(conn);
        assert!(
            received.lock().unwrap().is_empty(),
            "a sync reads no secret"
        );

        let registry: Arc<dyn AdapterRegistry> = Arc::new(registry);
        let secrets: Arc<dyn knobas_secrets::SecretStore> =
            Arc::new(knobas_secrets::MemoryStore::new());
        let scheduler = knobas_sync::scheduler::Scheduler::start(SchedulerDeps {
            pool: pool.clone(),
            connections: Arc::new(Connections(connector)),
            registry: Arc::clone(&registry),
            secrets: secrets.clone(),
            events: Arc::new(Quiet),
            timing: knobas_sync::scheduler::SchedulerTiming {
                startup_delay: Duration::from_secs(3600),
                tick: Duration::from_secs(3600),
                shutdown_grace: knobas_sync::scheduler::SHUTDOWN_GRACE,
            },
            quit: knobas_sync::scheduler::Quit::default(),
        })
        .await
        .expect("a scheduler");
        let app = tauri::test::mock_builder()
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .expect("a mock app");
        app.manage(SourcesState {
            live: Default::default(),
            pool,
            scheduler,
            secrets,
            registry,
        });
        let board = Board::default();
        app.manage(PasswordsState::new(
            Box::new(board.clone()),
            Arc::new(|_| {}),
        ));
        Self {
            app,
            board,
            received,
            _store: store,
        }
    }

    fn handle(&self) -> tauri::AppHandle<MockRuntime> {
        self.app.handle().clone()
    }

    fn sent(&self) -> Vec<String> {
        self.received.lock().unwrap().clone()
    }
}

/// `at` is about `secs` from now.
fn about_from_now(at: &str, secs: i64) {
    let at = chrono::DateTime::parse_from_rfc3339(at).unwrap().to_utc();
    let off = (at - chrono::Utc::now()).num_seconds() - secs;
    assert!(off.abs() <= 2, "{at} is not {secs} s from now");
}

/// A show is one live request to the vault and is held for 30 seconds: a
/// second show answers from the hold and sends nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_reveal_is_one_live_request_held_for_thirty_seconds() {
    let vault = Vault::new("vault-show").await;
    let ReadAnswer::Shown { value, until, .. } = cmd::password_show(
        vault.handle(),
        "vault:pw-gate".into(),
        SecretRef::Password,
        None,
    )
    .await
    .expect("the show answers") else {
        panic!("not shown");
    };
    assert_eq!(value.expose(), "Tide-Gauge-7");
    about_from_now(&until, 30);
    assert_eq!(vault.sent(), ["GET /vault/pw-gate/password"]);
    let ReadAnswer::Shown { value, .. } = cmd::password_show(
        vault.handle(),
        "vault:pw-gate".into(),
        SecretRef::Password,
        None,
    )
    .await
    .unwrap() else {
        panic!("not shown again");
    };
    assert_eq!(value.expose(), "Tide-Gauge-7");
    assert_eq!(vault.sent().len(), 1, "the hold answered");
}

/// A copy reads the field once and puts it on the clipboard on the Rust
/// side: the answer carries no value, and the clipboard holds it for 30
/// seconds.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_copy_never_passes_through_the_window() {
    let vault = Vault::new("vault-copy").await;
    let pin = SecretRef::Field { name: "PIN".into() };
    let answer = cmd::password_copy(vault.handle(), "vault:pw-gate".into(), pin, None)
        .await
        .expect("the copy answers");
    let ReadAnswer::Copied { until, .. } = &answer else {
        panic!("not copied: {answer:?}");
    };
    about_from_now(until, 30);
    assert!(
        !serde_json::to_string(&answer).unwrap().contains("4412"),
        "what the window is sent holds no value"
    );
    assert_eq!(vault.board.0.lock().unwrap().as_deref(), Some("4412"));
    assert_eq!(vault.sent(), ["GET /vault/pw-gate/field/PIN"]);
}

/// A vault that hangs up on the read is asked once: the page says it did
/// not answer, and no second request follows.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_reveal_the_vault_hung_up_on_is_never_retried() {
    let vault = Vault::new("vault-hangup").await;
    let answer = cmd::password_show(
        vault.handle(),
        "vault:pw-radio".into(),
        SecretRef::Password,
        None,
    )
    .await
    .expect("the show answers");
    assert!(
        matches!(answer, ReadAnswer::Unreachable { .. }),
        "{answer:?}"
    );
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(vault.sent(), ["GET /vault/pw-radio/password"]);
}
