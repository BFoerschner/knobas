//! **Bring-up and shutdown, run** (#1632, spec #1619 ruling B4): the app's
//! own `bring_up` and `shutdown` on a `tauri::test` mock app over a scratch
//! database on the shared test server, in place of the `include_str!` scans
//! of `lib.rs` that pinned their order by byte offset.
//!
//! `bring_up` is `spawn_bring_up`'s body and `shutdown` is the exit handler's,
//! so what these assert is what a launch, a Retry and a Cmd-Q do: the order
//! is witnessed by what the next reader sees, never by where a word sits in
//! the source.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use knobas_app::sources::{Registry, SecretStoreKind, SourcesState, install};
use knobas_app::{AppState, DbState, Lifecycle, Profile};
use knobas_source::{
    AuthMethod, ConnectionInfo, Cursor, Sink, Source, SourceDescriptor, SourceError, WriteOp,
    WriteReceipt,
};
use knobas_sync::scheduler::{AdapterRegistry, RunConnections, SchedulerDeps, SyncEvents};
use sqlx::PgPool;
use tauri::test::MockRuntime;
use tauri::{Listener as _, Manager};

use crate::external_adapter_install::{install_fixture, scratch};

/// A mock app managing what `setup` manages before it spawns bring-up, over
/// `registry`.
pub(crate) fn mock_app(profile: &Profile, registry: &Registry) -> tauri::App<MockRuntime> {
    let app = tauri::test::mock_builder()
        .build(tauri::test::mock_context(tauri::test::noop_assets()))
        .expect("a mock app");
    app.manage(profile.clone());
    // Never the keychain: a test that reached it would read or write the
    // developer's real credentials.
    app.manage(SecretStoreKind::Memory);
    app.manage(Lifecycle::with_registry(Arc::new(registry.clone())));
    app.manage(knobas_app::capture::CaptureState::new());
    app
}

/// The app's bring-up of `app` onto `connector`'s database, to its end;
/// answers the state it ended in.
pub(crate) fn bring_up(
    app: &tauri::App<MockRuntime>,
    profile: &Profile,
    connector: &knobas_db::embedded::Connector,
    registry: &Registry,
) -> DbState {
    let handle = app.handle().clone();
    // `block_in_place` first: `block_on` from inside the test's runtime panics.
    tokio::task::block_in_place(|| {
        tauri::async_runtime::block_on(knobas_app::bring_up(
            &handle,
            profile,
            Some(connector.url()),
            registry.clone(),
        ));
    });
    app.state::<Lifecycle>().get()
}

/// The app's exit handler on `app`.
pub(crate) fn shutdown(app: &tauri::App<MockRuntime>) {
    tokio::task::block_in_place(|| knobas_app::shutdown(app.handle()));
}

/// #2774: bring-up loads the installed adapters (#1202) **before** it stores
/// the declarations, and before the scheduler starts over them: a bring-up
/// that skipped the load would leave an installed adapter missing after
/// every restart. It stored the declarations first, without the installed
/// ones, and the first command after `Ready` stored them again with them:
/// two changes at every start, each recomputing what the declarations reach
/// (22 and 27 s on Björn's scale), and the second dropping every ticket's
/// card after the fill had written them, where an installed adapter
/// declares tickets as the fixture does. The Tickets board then read every ticket's payload until
/// the next start, which did the same again.
#[tokio::test(flavor = "multi_thread")]
async fn bring_up_loads_the_installed_adapters_before_it_stores_the_declarations() {
    let (pool, connector) = scratch("bring-up-declares-installed").await;
    let data = tempfile::tempdir().unwrap();
    let profile = Profile::new(false, data.path());
    install_fixture(
        &pool,
        &Registry::default(),
        &install::store_dir(&profile.dir),
    )
    .await;
    let jira = crate::item_card::source(&pool, "jira").await;
    crate::item_card::upsert(&pool, &jira, &crate::item_card::jira_tickets()).await;

    let registry = Registry::default();
    let app = mock_app(&profile, &registry);
    assert_eq!(
        bring_up(&app, &profile, &connector, &registry),
        DbState::Ready
    );
    let stored: Vec<String> =
        sqlx::query_scalar("select adapter_kind from sync.parent_declaration")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert!(
        stored.contains(&"wasm-fixture".to_owned()),
        "at Ready the stored declarations are the registry's, the installed adapter's \
         included: {stored:?}"
    );
    let built =
        app.state::<SourcesState>()
            .registry
            .build(knobas_source::instance::SourceInstance {
                id: "surveys".to_owned(),
                kind: "wasm-fixture".to_owned(),
                display_name: "Harbour surveys".to_owned(),
                base_url: "https://surveys.example".to_owned(),
                auth: Some(AuthMethod::Pat),
                secret: None,
                account: None,
                config: serde_json::json!({ "fault": "none" }),
            });
    if let Err(error) = built {
        panic!("the scheduler's registry must hold the installed fixture: {error}");
    }

    // Bring-up's fill, then a command's own store of the declarations.
    let whole = async || -> bool {
        sqlx::query_scalar("select exists (select from sync.card_whole where source_id = $1)")
            .bind(&jira)
            .fetch_one(&pool)
            .await
            .unwrap()
    };
    tokio::time::timeout(Duration::from_secs(30), async {
        while !whole().await {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("bring-up's fill makes the Jira tickets' cards whole");
    knobas_app::commands::search::declare(&pool, &registry)
        .await
        .unwrap();
    assert!(
        whole().await,
        "a command after Ready changes no declaration, so no card is dropped"
    );
    shutdown(&app);
}

// -- shutdown ---------------------------------------------------------------

const PARKED: &str = "parked";

/// Whether the application pool was closed at the moment the scheduler
/// stopped the run, once per stopped run.
type Stops = Arc<Mutex<Vec<bool>>>;

/// A registry of one adapter whose sync parks until the scheduler drops it,
/// recording the application pool's state as it goes.
struct Recording {
    entered: Arc<tokio::sync::Notify>,
    stops: Stops,
    app_pool: PgPool,
}

impl AdapterRegistry for Recording {
    fn descriptors(&self) -> Vec<SourceDescriptor> {
        vec![descriptor()]
    }

    fn build(
        &self,
        _instance: knobas_source::instance::SourceInstance,
    ) -> Result<Box<dyn Source>, SourceError> {
        Ok(Box::new(Parked {
            entered: Arc::clone(&self.entered),
            stops: Arc::clone(&self.stops),
            app_pool: self.app_pool.clone(),
        }))
    }
}

struct Parked {
    entered: Arc<tokio::sync::Notify>,
    stops: Stops,
    app_pool: PgPool,
}

/// Dropped with the run's future: when the scheduler stops the run.
struct OnStop {
    stops: Stops,
    app_pool: PgPool,
}

impl Drop for OnStop {
    fn drop(&mut self) {
        self.stops.lock().unwrap().push(self.app_pool.is_closed());
    }
}

#[async_trait]
impl Source for Parked {
    async fn view(
        &self,
        _entity: &str,
        _section: Option<&str>,
    ) -> Result<Option<knobas_source::view::SourceView>, SourceError> {
        Ok(None)
    }

    fn descriptor(&self) -> SourceDescriptor {
        descriptor()
    }

    async fn test_connection(&self) -> Result<ConnectionInfo, SourceError> {
        Ok(ConnectionInfo::default())
    }

    async fn sync(
        &self,
        _cursor: Option<Cursor>,
        _sink: &mut (dyn Sink + Send),
    ) -> Result<Cursor, SourceError> {
        let _on_stop = OnStop {
            stops: Arc::clone(&self.stops),
            app_pool: self.app_pool.clone(),
        };
        self.entered.notify_one();
        std::future::pending().await
    }

    async fn write(&self, _op: WriteOp) -> Result<WriteReceipt, SourceError> {
        Err(SourceError::protocol("this adapter writes nothing"))
    }

    async fn reachable_transitions(&self, entity: &str) -> Result<Vec<String>, SourceError> {
        Err(SourceError::protocol(format!("no workflow for {entity:?}")))
    }
}

fn descriptor() -> SourceDescriptor {
    SourceDescriptor {
        id: PARKED.to_owned(),
        adapter_kind: PARKED.to_owned(),
        name: "Parked".to_owned(),
        capabilities: Vec::new(),
        adapter_version: "0".to_owned(),
        auth_methods: vec![AuthMethod::Pat],
        accepts_account: false,
        min_sync_interval_secs: 60,
        roles: Vec::new(),
        source_actions: Vec::new(),
        clone_from: Vec::new(),
        url_forms: Vec::new(),
        mirror_listings: Vec::new(),
        web_sign_in: None,
        web_links: None,
        tree_shape: None,
        tree_sections: None,
        held_shape: None,
        direct_actions: Vec::new(),
        compares_read: Vec::new(),
        credential_spelling: None,
        undeclared_reasons: Default::default(),
        code_pages: None,
        by_hand_by_default: false,
        search_aliases: Vec::new(),
        passwords: None,
        write_ops: Vec::new(),
        entity_kinds: Vec::new(),
        config_schema: serde_json::json!({"type": "object", "properties": {}}),
        payload_paths: Vec::new(),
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

/// Cmd-Q with a sync run in flight: the exit handler stops the scheduler, and
/// with it the run, **while the database is still open**, then stops the
/// database. The other order closes the pool under runs that hold
/// transactions, which is the stall the M0 carry-over describes. Both exit
/// events reach the handler, so the second call must do nothing.
///
/// The scheduler is the real one over a recording adapter: the run's future
/// is dropped when the scheduler stops it, and the drop records whether the
/// application pool -- the one `shutdown_database` closes -- was closed yet.
#[tokio::test(flavor = "multi_thread")]
async fn shutdown_stops_the_scheduler_before_the_database_and_a_second_does_nothing() {
    let connector = knobas_db::test_util::scratch_database("shutdown-order").await;
    let root = tempfile::tempdir().unwrap();
    let db = knobas_db::EmbeddedDb::start(knobas_db::DbConfig {
        root_dir: root.path().to_path_buf(),
        existing_url: Some(connector.url()),
    })
    .await
    .expect("the scratch database");
    let app_pool = db.pool().clone();

    knobas_sync::config::insert(
        &app_pool,
        &knobas_sync::config::InsertConfig {
            id: PARKED.to_owned(),
            adapter_kind: PARKED.to_owned(),
            display_name: "Parked".to_owned(),
            base_url: "https://parked.example".to_owned(),
            auth_kind: knobas_sync::config::AuthKind::Method(AuthMethod::Pat),
            config: serde_json::json!({}),
            sync_interval_secs: 86_400,
            enabled: true,
            sync_by_hand: false,
        },
    )
    .await
    .expect("the source row");
    let secrets: Arc<dyn knobas_secrets::SecretStore> =
        Arc::new(knobas_secrets::MemoryStore::new());
    knobas_secrets::spawn::put(
        &secrets,
        &knobas_secrets::KeychainAccount::source(PARKED),
        knobas_secrets::Secret::just(AuthMethod::Pat, "a token"),
    )
    .await
    .unwrap();

    let entered = Arc::new(tokio::sync::Notify::new());
    let stops: Stops = Arc::default();
    let registry: Arc<dyn AdapterRegistry> = Arc::new(Recording {
        entered: Arc::clone(&entered),
        stops: Arc::clone(&stops),
        app_pool: app_pool.clone(),
    });
    let scheduler = knobas_sync::scheduler::Scheduler::start(SchedulerDeps {
        pool: connector.pool(2).await.unwrap(),
        connections: Arc::new(Connections(connector)),
        registry: Arc::clone(&registry),
        secrets: Arc::clone(&secrets),
        events: Arc::new(Quiet),
        // No tick of its own: the one run is the test's.
        timing: knobas_sync::scheduler::SchedulerTiming {
            startup_delay: Duration::from_secs(3600),
            tick: Duration::from_secs(3600),
            ..Default::default()
        },
        quit: knobas_sync::scheduler::Quit::default(),
    })
    .await
    .expect("a scheduler");

    let app = tauri::test::mock_builder()
        .build(tauri::test::mock_context(tauri::test::noop_assets()))
        .expect("a mock app");
    let lifecycle = Lifecycle::with_registry(Arc::clone(&registry));
    lifecycle.hold_server(db);
    lifecycle.install(AppState::over_pool(app_pool.clone()));
    app.manage(lifecycle);
    app.manage(SourcesState {
        live: Default::default(),
        pool: app_pool.clone(),
        scheduler,
        secrets,
        registry,
    });

    app.state::<SourcesState>()
        .scheduler
        .trigger(PARKED, knobas_sync::SyncTrigger::Manual, None)
        .await
        .expect("the run starts");
    tokio::time::timeout(Duration::from_secs(30), entered.notified())
        .await
        .expect("the run reaches the adapter");

    shutdown(&app);
    assert_eq!(
        *stops.lock().unwrap(),
        [false],
        "the run was stopped once, with the database still open"
    );
    assert!(app_pool.is_closed(), "shutdown closed the database's pool");

    shutdown(&app);
    assert_eq!(
        *stops.lock().unwrap(),
        [false],
        "a second shutdown stopped something again"
    );
}

/// The port the server serving `root_dir` recorded in `postmaster.pid` (line 4).
fn port_of(root_dir: &std::path::Path) -> u16 {
    let pid_file = std::fs::read_to_string(root_dir.join("data").join("postmaster.pid"))
        .expect("a running server's postmaster.pid");
    pid_file.lines().nth(3).unwrap().trim().parse().unwrap()
}

fn port_answers(port: u16) -> bool {
    std::net::TcpStream::connect_timeout(
        &std::net::SocketAddr::from(([127, 0, 0, 1], port)),
        Duration::from_millis(500),
    )
    .is_ok()
}

/// `profile`'s own server, started, migrated and left as `then` says.
async fn provisioned(
    profile: &Profile,
    then: impl AsyncFnOnce(&knobas_db::EmbeddedDb),
) -> knobas_db::EmbeddedDb {
    let db = knobas_db::EmbeddedDb::start(profile.db_config(None))
        .await
        .expect("the profile's server starts");
    knobas_db::migrate::run(db.pool())
        .await
        .expect("the schema is applied");
    then(&db).await;
    db
}

/// LIFE-5 (spec #1619): Cmd-Q while bring-up is migrating stops the server.
/// Until the shared state is installed the server lived in the bring-up task
/// alone, so the exit handler found nothing to stop and the postmaster
/// outlived the quit, against `docs/development.md`'s *Shutting down*.
///
/// The migration waits on a signal: the migrations table, locked by a
/// connection of the test's. The server is the profile's own, orphaned the
/// way a `kill -9` leaves it, so bring-up adopts it and takes ownership: the
/// one way a test holds a connection on it before bring-up's migration runs.
#[tokio::test(flavor = "multi_thread")]
async fn a_quit_while_migrating_stops_the_server() {
    let data = tempfile::tempdir().unwrap();
    let profile = Profile::new(false, data.path());
    let root = profile.db_config(None).root_dir;
    let orphan = provisioned(&profile, async |_| {}).await;
    let connector = orphan.connector();
    orphan.abandon();
    let port = port_of(&root);

    let mut holder = connector
        .connect()
        .await
        .expect("a connection of the test's");
    sqlx::query("begin").execute(&mut holder).await.unwrap();
    sqlx::query("lock table _sqlx_migrations in access exclusive mode")
        .execute(&mut holder)
        .await
        .expect("the migrations table is locked");

    let registry = Registry::default();
    let app = mock_app(&profile, &registry);
    let bringing = tokio::spawn({
        let handle = app.handle().clone();
        let profile = profile.clone();
        async move { knobas_app::bring_up(&handle, &profile, None, registry).await }
    });
    tokio::time::timeout(Duration::from_secs(60), async {
        while app.state::<Lifecycle>().get() != DbState::migrating() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("bring-up reaches the migration");
    // The migration is parked on the lock: the server lists its request for
    // the migrations table, not granted (#1927). Before, a 500 ms margin stood
    // for this, and a migration slower to reach the lock was quit before it
    // got there.
    crate::support::await_lock_waiter(&mut holder, "_sqlx_migrations").await;

    shutdown(&app);
    let still_up = port_answers(port);

    // Whatever happened: the lock goes, bring-up ends, and a second quit
    // stops a server a red run left behind.
    drop(holder);
    tokio::time::timeout(Duration::from_secs(60), bringing)
        .await
        .expect("bring-up ends")
        .unwrap();
    shutdown(&app);

    assert!(
        !still_up,
        "the server answered on its port after a quit during the migration"
    );
    assert!(
        matches!(app.state::<Lifecycle>().get(), DbState::Failed { .. }),
        "a bring-up whose server was stopped under it ends failed, not ready"
    );
}

/// Runs the app's exit handler when dropped, so a failed assertion still
/// stops the server the mock app holds. A second run is a no-op.
struct QuitsOnDrop<'a>(&'a tauri::App<MockRuntime>);

impl Drop for QuitsOnDrop<'_> {
    fn drop(&mut self) {
        shutdown(self.0);
    }
}

/// How long the window may take to notice: the watch looks every few seconds.
const NOTICED_WITHIN: Duration = Duration::from_secs(30);

/// Wait until `app`'s lifecycle satisfies `done`, or panic naming `what`.
async fn until(
    app: &tauri::App<MockRuntime>,
    what: &str,
    done: impl Fn(&DbState) -> bool,
) -> DbState {
    tokio::time::timeout(NOTICED_WITHIN, async {
        loop {
            let state = app.state::<Lifecycle>().get();
            if done(&state) {
                return state;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap_or_else(|_| {
        panic!(
            "{what}: still {:?} after {NOTICED_WITHIN:?}",
            app.state::<Lifecycle>().get()
        )
    })
}

/// #1779: the window's own postmaster dies after bring-up reached `ready`.
/// The window used to stay `ready` over a port that no longer answered, and
/// *Retry* is only offered from `failed`, so a quit was the only way out.
/// Now the window notices and moves to `failed`, a second launch is still
/// refused because the window still owns the profile, and *Retry* starts
/// the server again on the same data directory and port, where the pool the
/// commands use reaches it.
#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_dies_after_ready_fails_the_window_and_retry_restarts_it() {
    let data = tempfile::tempdir().unwrap();
    let profile = Profile::new(false, data.path());
    let root = profile.db_config(None).root_dir;
    let registry = Registry::default();
    let app = mock_app(&profile, &registry);
    let _quits = QuitsOnDrop(&app);
    knobas_app::bring_up(app.handle(), &profile, None, registry).await;
    assert_eq!(app.state::<Lifecycle>().get(), DbState::Ready);
    let port = port_of(&root);

    knobas_db::test_util::kill_server(&root);
    let failed = until(&app, "the window notices its server died", |state| {
        matches!(state, DbState::Failed { .. })
    })
    .await;
    let DbState::Failed { message, .. } = failed else {
        unreachable!()
    };
    assert!(
        message.contains("stopped"),
        "the message says the server stopped: {message}"
    );
    let refused = app
        .state::<Lifecycle>()
        .pool()
        .expect_err("no pool while the server is down");
    assert_eq!(
        refused.message, message,
        "a command is told the server stopped, not that it never started"
    );

    match knobas_db::EmbeddedDb::start(profile.db_config(None)).await {
        Err(knobas_db::DbError::AlreadyRunning { reason, .. }) => assert!(
            reason.contains(&format!("knobas process {} ", std::process::id())),
            "the refusal names the failed window: {reason}"
        ),
        Err(other) => panic!("a second launch is refused while the window is failed, not {other}"),
        Ok(_) => panic!("a second launch was let in beside the failed window"),
    }

    knobas_app::commands::app::retry_database(app.handle().clone()).expect("retry");
    until(&app, "retry brings the server back", |state| {
        *state == DbState::Ready
    })
    .await;
    assert_eq!(port_of(&root), port, "on the same port");
    let pool = app
        .state::<Lifecycle>()
        .pool()
        .expect("the commands' pool is back");
    let (serving,): (String,) = sqlx::query_as("show data_directory")
        .fetch_one(&pool)
        .await
        .expect("the commands' pool reaches the restarted server");
    assert_eq!(
        std::fs::canonicalize(serving).unwrap(),
        std::fs::canonicalize(root.join("data")).unwrap(),
        "on the same data directory"
    );

    shutdown(&app);
    assert!(!port_answers(port), "the quit stops the restarted server");
}

/// Every `db:state` the window is sent from here on, in order.
fn states_sent(app: &tauri::App<MockRuntime>) -> Arc<Mutex<Vec<serde_json::Value>>> {
    let sent = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&sent);
    app.listen(knobas_app::events::DB_STATE, move |event| {
        seen.lock()
            .unwrap()
            .push(serde_json::from_str(event.payload()).unwrap());
    });
    sent
}

/// #3004: a first start says its setup is long, then counts the migrations,
/// naming each. The next start of the same profile has nothing to set up and
/// nothing pending, and sends what it always sent.
#[tokio::test(flavor = "multi_thread")]
async fn a_first_start_counts_its_migrations_and_the_next_start_counts_none() {
    let data = tempfile::tempdir().unwrap();
    let profile = Profile::new(false, data.path());

    let app = mock_app(&profile, &Registry::default());
    let quits = QuitsOnDrop(&app);
    let sent = states_sent(&app);
    knobas_app::bring_up(app.handle(), &profile, None, Registry::default()).await;
    assert_eq!(app.state::<Lifecycle>().get(), DbState::Ready);
    let first = sent.lock().unwrap().clone();
    assert_eq!(
        first[0]["long"], true,
        "the setup is known to be long: {}",
        first[0]
    );
    assert!(
        first[0].get("progress").is_none(),
        "and nobody counts it: {}",
        first[0]
    );
    let files = std::fs::read_dir(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../knobas-db/migrations"
    ))
    .unwrap()
    .count();
    let counted: Vec<_> = first.iter().filter(|s| s.get("name").is_some()).collect();
    assert_eq!(counted.len(), files, "one state a migration");
    for (done, state) in counted.iter().enumerate() {
        assert_eq!(state["state"], "migrating");
        assert_eq!(
            state["progress"],
            serde_json::json!({ "done": done, "total": files }),
            "each counts the ones before it, of all of them"
        );
    }
    assert_eq!(counted[0]["name"], "init");
    assert_eq!(counted[2]["name"], "link origin");
    drop(quits);

    let app = mock_app(&profile, &Registry::default());
    let _quits = QuitsOnDrop(&app);
    let sent = states_sent(&app);
    knobas_app::bring_up(app.handle(), &profile, None, Registry::default()).await;
    assert_eq!(app.state::<Lifecycle>().get(), DbState::Ready);
    let next = sent.lock().unwrap().clone();
    assert_eq!(
        next[..2],
        [
            serde_json::json!({ "state": "starting", "detail": null }),
            serde_json::json!({ "state": "migrating" })
        ]
    );
    assert!(
        next.iter()
            .all(|s| s.get("progress").is_none() && s.get("long").is_none()),
        "nothing to set up and nothing pending is no bar: {next:?}"
    );
}

// -- a trigger racing the quit (#1633) --------------------------------------

/// Events that hold the first `running` announcement -- the one a trigger
/// makes after it has opened the run's row and before it spawns the run --
/// until the test lets it go.
struct HoldsTheStart {
    entered: std::sync::mpsc::SyncSender<()>,
    release: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
}

impl SyncEvents for HoldsTheStart {
    fn sync_state(&self, status: knobas_sync::SourceSyncStatus) {
        if !status.running {
            return;
        }
        let Some(release) = self.release.lock().unwrap().take() else {
            return;
        };
        let _ = self.entered.send(());
        let _ = release.recv_timeout(Duration::from_secs(30));
    }
    fn source_health(&self, _health: knobas_sync::CredentialHealth) {}
    fn activity_new(&self, _row: knobas_core::activity::ActivityRow) {}
}

/// SYNC-5 (#1633, spec #1619): *Sync now* is being processed when Cmd-Q
/// arrives. The trigger opened the run's row before the quit began and
/// reaches the spawn after it: it answers `ShuttingDown` and ends the row,
/// with the database still open for it. Before, it spawned a run the quit had
/// already stopped waiting for, which settled on a closed pool and left the
/// row open until the next start reconciled it.
#[tokio::test(flavor = "multi_thread")]
async fn a_trigger_that_reaches_the_spawn_after_the_quit_ends_its_row() {
    let connector = knobas_db::test_util::scratch_database("trigger-racing-quit").await;
    let app_pool = connector.pool(2).await.unwrap();
    knobas_sync::config::insert(
        &app_pool,
        &knobas_sync::config::InsertConfig {
            id: PARKED.to_owned(),
            adapter_kind: PARKED.to_owned(),
            display_name: "Parked".to_owned(),
            base_url: "https://parked.example".to_owned(),
            auth_kind: knobas_sync::config::AuthKind::Method(AuthMethod::Pat),
            config: serde_json::json!({}),
            sync_interval_secs: 86_400,
            enabled: true,
            sync_by_hand: false,
        },
    )
    .await
    .expect("the source row");
    let secrets: Arc<dyn knobas_secrets::SecretStore> =
        Arc::new(knobas_secrets::MemoryStore::new());
    knobas_secrets::spawn::put(
        &secrets,
        &knobas_secrets::KeychainAccount::source(PARKED),
        knobas_secrets::Secret::just(AuthMethod::Pat, "a token"),
    )
    .await
    .unwrap();
    let registry: Arc<dyn AdapterRegistry> = Arc::new(Recording {
        entered: Arc::new(tokio::sync::Notify::new()),
        stops: Stops::default(),
        app_pool: app_pool.clone(),
    });
    let (entered, held) = std::sync::mpsc::sync_channel(1);
    let (release, released) = std::sync::mpsc::channel();
    let scheduler = knobas_sync::scheduler::Scheduler::start(SchedulerDeps {
        pool: connector.pool(2).await.unwrap(),
        connections: Arc::new(Connections(connector.clone())),
        registry: Arc::clone(&registry),
        secrets: Arc::clone(&secrets),
        events: Arc::new(HoldsTheStart {
            entered,
            release: Mutex::new(Some(released)),
        }),
        timing: knobas_sync::scheduler::SchedulerTiming {
            startup_delay: Duration::from_secs(3600),
            tick: Duration::from_secs(3600),
            // A quit that waits at the door waits for the trigger, not for
            // its grace to run out under a loaded machine.
            shutdown_grace: Duration::from_secs(3600),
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
        pool: app_pool,
        scheduler: scheduler.clone(),
        secrets,
        registry,
    });

    let triggered = tokio::spawn({
        let scheduler = scheduler.clone();
        async move {
            scheduler
                .trigger(PARKED, knobas_sync::SyncTrigger::Manual, None)
                .await
        }
    });
    tokio::task::block_in_place(|| held.recv_timeout(Duration::from_secs(30)))
        .expect("the trigger opens its row and announces it");

    let quitting = std::thread::spawn({
        let handle = app.handle().clone();
        move || knobas_app::shutdown(&handle)
    });
    tokio::time::timeout(Duration::from_secs(30), async {
        while !scheduler.is_shutting_down() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the quit begins");
    // The trigger is let go once the quit waits at the scheduler's door for
    // it, or once a quit that does not wait is over (#1927). Before, a 300 ms
    // margin stood for the second, and a quit that did not wait but took
    // longer than that to close the pool passed.
    tokio::time::timeout(Duration::from_secs(30), async {
        while !quitting.is_finished() && !quit_waits_at_the_door(&scheduler) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the quit neither waits at the door nor ends");
    release.send(()).unwrap();

    let answered = tokio::time::timeout(Duration::from_secs(30), triggered)
        .await
        .expect("the trigger answers")
        .unwrap();
    quitting.join().expect("the quit finishes");

    let mut reader = connector.connect().await.unwrap();
    let open: i64 = sqlx::query_scalar(
        "select count(*) from knobas.sync_run where source_id = $1 and finished_at is null",
    )
    .bind(PARKED)
    .fetch_one(&mut reader)
    .await
    .unwrap();
    assert_eq!(open, 0, "the trigger left its run row open");
    assert!(
        matches!(
            answered,
            Err(knobas_sync::scheduler::TriggerError::ShuttingDown)
        ),
        "a trigger that reached the spawn after the quit answered {answered:?}"
    );
}

/// Whether the quit is queued at the scheduler's door, behind a trigger that
/// holds it.
///
/// A trigger takes the door for reading before anything else, and the quit
/// takes it for writing. Tokio's `RwLock` is fair: a reader asking while a
/// writer is queued waits behind it. So a probe trigger that does not answer
/// on its first poll is the quit waiting at the door; with nobody queued it
/// answers at once, `ShuttingDown`, having opened nothing. Unconstrained, so
/// tokio's cooperative budget cannot make the poll pending for its own
/// reasons. The probe is dropped either way, and a dropped wait leaves the
/// lock's queue.
fn quit_waits_at_the_door(scheduler: &knobas_sync::scheduler::Scheduler) -> bool {
    use std::future::Future as _;

    let probe = tokio::task::unconstrained(scheduler.trigger(
        PARKED,
        knobas_sync::SyncTrigger::Manual,
        None,
    ));
    let mut probe = std::pin::pin!(probe);
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    match probe.as_mut().poll(&mut cx) {
        std::task::Poll::Pending => true,
        std::task::Poll::Ready(answer) => {
            assert!(
                matches!(
                    answer,
                    Err(knobas_sync::scheduler::TriggerError::ShuttingDown)
                ),
                "a trigger during the quit answered {answer:?}"
            );
            false
        }
    }
}
