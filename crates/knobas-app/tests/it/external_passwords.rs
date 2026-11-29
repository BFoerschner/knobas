//! **An external password manager on the Secrets page** (#2668, ADR-0056,
//! ADR-0065 *The two permissions*): the fixture patched into a vault
//! installs only from a manifest that asks for the `passwords` permission;
//! a source of it syncs and fills the role; and a reveal through the page's
//! commands is one live request to the vault, never sent again, held for 30
//! seconds, and copied on the Rust side. A password saved through it
//! reaches the vault once and is never queued, and its code keys reach the
//! keychain after a run commits and no row of the mirror (#2669).
//!
//! The vault is a local stand-in for the product, as the host's network
//! tests use.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use knobas_app::commands::passwords::{self as cmd, CodeAnswer, ReadAnswer, WriteAnswer};
use knobas_app::passwords::PasswordsState;
use knobas_app::passwords::clipboard::ClipboardPort;
use knobas_app::sources::install::{self, InstallError};
use knobas_app::sources::{Registry, SourcesState};
use knobas_source::passwords::{SecretRef, SecretText, Write};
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
        &[],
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
        // The edit the vault takes; a new password for the gate is the
        // read's path, answered the same.
        "/vault/pw-radio" => Some(""),
        // The gate's attachment, which the vault writes from its own copy.
        "/vault/pw-gate/attachments/gate-manual" => Some("ok"),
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
    pool: PgPool,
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
                sync_by_hand: false,
            },
        )
        .await
        .expect("the source row is written");

        let registry: Arc<dyn AdapterRegistry> = Arc::new(registry);
        let secrets: Arc<dyn knobas_secrets::SecretStore> =
            Arc::new(knobas_secrets::MemoryStore::new());
        let scheduler = knobas_sync::scheduler::Scheduler::start(SchedulerDeps {
            pool: pool.clone(),
            connections: Arc::new(Connections(connector.clone())),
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
        // The run the scheduler makes, so the run's code keys are kept as a
        // committed run's are.
        scheduler
            .sync_after_write("vault")
            .await
            .expect("the vault syncs")
            .expect("a run was made");
        let mut conn = connector.connect().await.unwrap();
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
        let app = tauri::test::mock_builder()
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .expect("a mock app");
        app.manage(SourcesState {
            live: Default::default(),
            pool: pool.clone(),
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
            pool,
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

/// How many writes wait in the write queue.
async fn queued(pool: &PgPool) -> i64 {
    sqlx::query_scalar("select count(*) from knobas.write_queue")
        .fetch_one(pool)
        .await
        .unwrap()
}

/// A password saved on the gate reaches the vault once and waits in no
/// queue.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_saved_password_reaches_the_vault_once_and_is_never_queued() {
    let vault = Vault::new("vault-write").await;
    let answer = cmd::passwords_write(
        vault.handle(),
        Write::SetPassword {
            entity: "vault:pw-gate".into(),
            password: SecretText::new("Spring-Tide-9"),
            comment: None,
            listed_in: None,
        },
    )
    .await
    .expect("the write answers");
    assert!(
        matches!(&answer, WriteAnswer::Written { entity_id, .. } if entity_id == "vault:pw-gate"),
        "{answer:?}"
    );
    assert_eq!(vault.sent(), ["PUT /vault/pw-gate/password"]);
    assert_eq!(queued(&vault.pool).await, 0);
}

/// A vault that hangs up on the write is sent it once: the page says it
/// went out unanswered, and nothing is queued or sent again.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_password_write_the_vault_hung_up_on_is_never_retried_or_queued() {
    let vault = Vault::new("vault-write-hangup").await;
    let answer = cmd::passwords_write(
        vault.handle(),
        Write::SetPassword {
            entity: "vault:pw-radio".into(),
            password: SecretText::new("Spring-Tide-9"),
            comment: None,
            listed_in: None,
        },
    )
    .await
    .expect("the write answers");
    assert!(
        matches!(answer, WriteAnswer::Unconfirmed { .. }),
        "{answer:?}"
    );
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(vault.sent(), ["PUT /vault/pw-radio/password"]);
    assert_eq!(queued(&vault.pool).await, 0);
}

/// RFC 6238's SHA-1 seed in Base32.
const SEED_KEY: &str = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";

/// A code key an edit returns goes to the keychain: the edited entry makes
/// codes at once.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_code_key_the_edit_returns_goes_to_the_keychain() {
    let vault = Vault::new("vault-edit-key").await;
    assert!(
        matches!(
            cmd::otp_code(vault.handle(), "vault:pw-radio".into())
                .await
                .unwrap(),
            CodeAnswer::NotOffered
        ),
        "no code before the edit"
    );
    let answer = cmd::passwords_write(
        vault.handle(),
        Write::EditEntry {
            entity: "vault:pw-radio".into(),
            title: None,
            username: None,
            address: None,
            notes: None,
            expires: None,
            folder: None,
            otp_key: Some(SecretText::new(SEED_KEY)),
            comment: None,
            listed_in: None,
        },
    )
    .await
    .expect("the edit answers");
    assert!(matches!(answer, WriteAnswer::Written { .. }), "{answer:?}");
    assert_eq!(vault.sent(), ["PUT /vault/pw-radio"]);
    let code = cmd::otp_code(vault.handle(), "vault:pw-radio".into())
        .await
        .unwrap();
    assert!(
        matches!(
            &code,
            CodeAnswer::Code {
                digits: 6,
                period: 30,
                ..
            }
        ),
        "{code:?}"
    );
    assert_eq!(queued(&vault.pool).await, 0);
}

/// The run's code key reached the keychain once the run committed: the gate
/// makes codes. No row of the mirror holds it, in its title, search text or
/// payload.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_synced_code_key_is_in_the_keychain_and_in_no_row() {
    let vault = Vault::new("vault-sync-key").await;
    let code = cmd::otp_code(vault.handle(), "vault:pw-gate".into())
        .await
        .unwrap();
    assert!(
        matches!(
            &code,
            CodeAnswer::Code {
                digits: 6,
                period: 30,
                ..
            }
        ),
        "{code:?}"
    );
    let rows: Vec<(String, String, String)> = sqlx::query_as(
        "select title, body_text, payload::text from sync.item where source_id = 'vault'",
    )
    .fetch_all(&vault.pool)
    .await
    .unwrap();
    assert!(!rows.is_empty());
    for (title, body, payload) in rows {
        let row = format!("{title}\n{body}\n{payload}").to_ascii_lowercase();
        assert!(!row.contains("jbswy3dpehpk3pxp"), "{row}");
    }
}

/// The vault's entries and their one-time codes are on the page as a
/// built-in's are (#2670): its folders and entries, the gate's flagged as
/// coded, and the place it keeps code keys declared by the adapter, so
/// Settings' table lists the vault's own format, never one of Pleasant's,
/// with the one entry the sync found there.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_vault_s_entries_and_their_codes_are_on_the_page_and_in_settings() {
    let vault = Vault::new("vault-page").await;
    let held = cmd::passwords_held(vault.handle()).await.unwrap();
    assert_eq!(held.sources.len(), 1, "{:?}", held.sources);
    let source = &held.sources[0];
    assert_eq!(source.id, "vault");
    assert!(source.offers.one_time_codes);
    let formats: Vec<(&str, &str)> = source
        .offers
        .otp_formats
        .iter()
        .map(|f| (f.id.as_str(), f.keeper.as_str()))
        .collect();
    assert_eq!(formats, [("harbour_totp", "The vault's own")]);
    let flags = |id: &str| {
        held.entries
            .iter()
            .find(|row| row.0 == id)
            .unwrap_or_else(|| panic!("{id} is on the page: {:?}", held.entries))
            .7
    };
    use knobas_app::passwords::reads::HAS_CODE;
    assert_eq!(flags("vault:pw-gate") & HAS_CODE, HAS_CODE);
    assert_eq!(flags("vault:pw-radio") & HAS_CODE, 0);
    // The vault's one top folder is its shared root, left out as Pleasant's
    // is: the office is what the page lists.
    let folders: Vec<&str> = held.folders.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(folders, ["Harbour office"]);

    let facts = cmd::password_source_facts(vault.handle(), "vault".into())
        .await
        .unwrap();
    assert_eq!(facts.entries, 2);
    assert_eq!(facts.formats, [("harbour_totp".to_owned(), 1)]);
}

/// A vault installed with its optional passwords permission declined fills
/// nothing of the role (#2670, ruling): the Secrets page lists none of its
/// sources and offers nothing of it, whatever its component's template
/// claims, as its built sources fill nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_vault_without_the_permission_is_on_no_page() {
    let (pool, connector) = scratch("vault-declined").await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    let artifact = vault_bytes();
    let mut manifest = manifest_for(&artifact);
    manifest["permissions"] =
        serde_json::json!([{ "id": "passwords", "required": false, "without": ASKS }]);
    let (_dir, path) = release(&artifact, &manifest.to_string());
    let input = path.display().to_string();
    let endpoints = knobas_app::sources::remote::Endpoints::default();
    let shown = install::preview_install(&registry, &endpoints, &input)
        .await
        .expect("the preview passes");
    install::install_from(
        &pool,
        &registry,
        store.path(),
        &endpoints,
        &input,
        Some(&shown.confirm_sha256),
        &[knobas_wasm_host::permission::Permission::Passwords],
    )
    .await
    .expect("the vault installs without the permission");
    knobas_sync::config::insert(
        &pool,
        &knobas_sync::config::InsertConfig {
            id: "vault".to_owned(),
            adapter_kind: "wasm-fixture".to_owned(),
            display_name: "Harbour vault".to_owned(),
            base_url: "http://127.0.0.1:9".to_owned(),
            auth_kind: knobas_sync::config::AuthKind::None,
            config: serde_json::json!({}),
            sync_interval_secs: 86_400,
            enabled: true,
            sync_by_hand: true,
        },
    )
    .await
    .expect("the source row is written");
    let registry: Arc<dyn AdapterRegistry> = Arc::new(registry);
    let scheduler = knobas_sync::scheduler::Scheduler::start(SchedulerDeps {
        pool: pool.clone(),
        connections: Arc::new(Connections(connector.clone())),
        registry: Arc::clone(&registry),
        secrets: Arc::new(knobas_secrets::MemoryStore::new()),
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
        pool: pool.clone(),
        scheduler,
        secrets: Arc::new(knobas_secrets::MemoryStore::new()),
        registry,
    });
    app.manage(PasswordsState::new(
        Box::new(Board::default()),
        Arc::new(|_| {}),
    ));
    let held = cmd::passwords_held(app.handle().clone()).await.unwrap();
    assert!(held.sources.is_empty(), "{:?}", held.sources);
}

/// The gate's attachment previews through the Secrets page's command and
/// saves to a file (#2673): one live request each, the bytes the vault
/// holds, nothing kept between them.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_vault_entry_s_attachment_previews_and_saves() {
    use base64::Engine as _;
    const BERTH_PDF: &[u8] = include_bytes!("../../../knobas-wasm-fixture/assets/berth-manual.pdf");
    let vault = Vault::new("vault-attachment").await;
    let answer =
        cmd::password_attachment(vault.handle(), "vault:pw-gate".into(), "gate-manual".into())
            .await
            .unwrap();
    let knobas_app::commands::passwords::AttachmentAnswer::Read {
        name, size, data, ..
    } = answer
    else {
        panic!("not read: {answer:?}");
    };
    assert_eq!(name, "berth-manual.pdf");
    assert_eq!(size, BERTH_PDF.len() as u64);
    assert_eq!(
        data,
        base64::engine::general_purpose::STANDARD.encode(BERTH_PDF)
    );
    assert_eq!(vault.sent(), ["GET /vault/pw-gate/attachments/gate-manual"]);

    // *Save*, as `password_attachment_save` streams it, into a folder of
    // the test's own rather than the Downloads folder.
    let handle = vault.handle();
    let sources = knobas_app::sources::state(&handle).unwrap();
    let source = knobas_app::sources::crud::run_source(
        &sources.pool,
        &sources.secrets,
        &sources.registry,
        &sources.live,
        "vault:pw-gate",
    )
    .await
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut sink = knobas_app::downloads::FileSink::new(dir.path());
    assert!(
        source
            .download_attachment(
                "vault:pw-gate",
                "gate-manual",
                "berth-manual.pdf",
                &mut sink
            )
            .await
            .expect("the attachment saves")
    );
    let saved = sink.finish().await.unwrap();
    assert_eq!(saved.file_name().unwrap(), "berth-manual.pdf");
    assert_eq!(std::fs::read(&saved).unwrap(), BERTH_PDF);
    assert_eq!(
        vault.sent().len(),
        2,
        "one request each: {:?}",
        vault.sent()
    );
}
