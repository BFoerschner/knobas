//! The IPC surface as Tauri actually decodes it.
//!
//! Ruling P3 asks one thing to be verified before seven streams build on it:
//! does `Option<tauri::ipc::Channel<_>>` decode when the caller **omits** the
//! argument? The answer in Tauri 2.11 is **no, and not at runtime either** --
//! it does not compile. `Channel` implements `Serialize` and its own
//! `CommandArg`, but no `Deserialize`, and the only route from
//! `Option<Channel<_>>` to `CommandArg` is the blanket
//! `impl<'de, D: Deserialize<'de>, R> CommandArg<'de, R> for D`. rustc, handed
//! a `#[tauri::command]` with that argument, says so in as many words:
//!
//! ```text
//! error[E0277]: the trait bound `Channel<Progress>: serde::Deserialize<'de>` is not satisfied
//!   = note: required for `Option<Channel<Progress>>` to implement `Deserialize<'_>`
//!   = note: required for `Option<Channel<Progress>>` to implement `CommandArg<'_, _>`
//! ```
//!
//! So P3's documented escape hatch is the one in force: the surface is split
//! into `sync_now` (no channel) and a command whose channel is required
//! (`sync_now_with_progress` until ux31 retired it with the first-run wizard,
//! `watch_sync` today). A compile error cannot itself be a `#[test]`, so the verdict is
//! pinned here three ways that *can* run:
//!
//! 1. [`the_two_argument_shapes_decode_as_the_split_needs`] drives both shapes
//!    through the real IPC pipeline: `{ sourceId }` alone, and `{ sourceId }`
//!    with and without a channel where one is required.
//! 2. [`every_sources_command_is_registered_and_reachable`] checks that the
//!    app's own commands of both shapes are in the handler list and dispatch.
//!
//! Why (1) and (2) are separate: a `#[tauri::command]` resolves its arguments
//! in declaration order, and both real commands take `app: AppHandle<R>` and
//! then `State<'_, Lifecycle>` before they reach `source_id` or `progress`.
//! The handle always resolves; the state does not, because a mock app built
//! here manages nothing by default -- so every call to them stops there,
//! before `progress` is looked at. (2) therefore uses commands of the same two
//! *trailing* argument shapes with nothing in front of them, which is the only
//! way to watch the decoding itself happen.
//!
//! A fourth section rides along, for a different contract: ruling P13's demo
//! guard. Argument resolution runs to completion *before* any command body, so
//! reaching the guard means managing both the `Profile` and a `Lifecycle` with
//! an `AppState` in it -- the latter over a pool pointing at a closed port, so
//! that "the guard refused" and "the database was touched" cannot be confused
//! for one another.
//!
//! A fifth section covers what the asynchronous bring-up made reachable
//! (carry-over §10.6(a)): a command that arrives *before* the database is up
//! now answers `not_ready` with a code, and `app_status` answers at all.

use knobas_sync::{SyncPhase, SyncProgress};
use tauri::ipc::{CallbackFn, Channel};
use tauri::test::MockRuntime;
use tauri::{Listener, Manager};

// ---------------------------------------------------------------------------
// 2. The same verdict, through the real IPC pipeline.
// ---------------------------------------------------------------------------

/// The two argument shapes the split produces, with no `State` in front of
/// them so that argument decoding is the only thing that can fail.
///
/// They are not the app's commands -- those are exercised by
/// [`every_sources_command_is_registered_and_reachable`] -- but they are the
/// app's *signatures*, minus the state argument that would stop a mock call
/// before `progress` is reached.
mod shapes {
    use super::{SyncPhase, SyncProgress};

    /// `sync_now`'s shape: no channel at all.
    #[tauri::command]
    pub fn without_progress(source_id: String) -> Result<String, String> {
        Ok(source_id)
    }

    /// `watch_sync`'s shape: a channel, required.
    ///
    /// It sends on the channel rather than only accepting one, so the test
    /// covers the whole round trip -- a `SyncProgress` that decoded as an
    /// argument but could not be *sent* would be a channel in name only.
    #[tauri::command]
    pub fn with_progress(
        source_id: String,
        progress: tauri::ipc::Channel<SyncProgress>,
    ) -> Result<u32, String> {
        progress
            .send(SyncProgress {
                run_id: 1,
                source_id,
                phase: SyncPhase::Started,
                items: 0,
                elapsed_ms: 0,
                message: None,
                walked: None,
                of: None,
                unit: None,
            })
            .map_err(|error| error.to_string())?;
        Ok(progress.id())
    }
}

/// The origin an invoke has to come from for Tauri to treat it as the app's
/// own frontend rather than as remote content.
///
/// Load-bearing, and the reason it is spelled per-platform: a request Tauri
/// does not recognise as local is refused by the ACL *before* any argument is
/// decoded, and `mock_context` builds an app with an empty ACL. Point this at
/// the wrong scheme and every test below still "passes" -- against the
/// permission check, having never reached the command. [`invoke`] asserts that
/// this has not happened.
#[cfg(any(windows, target_os = "android"))]
const LOCAL_ORIGIN: &str = "http://tauri.localhost";
#[cfg(not(any(windows, target_os = "android")))]
const LOCAL_ORIGIN: &str = "tauri://localhost";

/// Invoke `cmd` on a mock app carrying both the app's sync commands and the
/// two shapes above, and return the outcome with the rejection stringified.
fn invoke(cmd: &str, body: serde_json::Value) -> Result<tauri::ipc::InvokeResponseBody, String> {
    invoke_managing(cmd, body, |_| {})
}

/// [`invoke`], with `manage` given the app first.
///
/// A `#[tauri::command]` resolves *every* argument before its body runs, so a
/// command guarding on managed state is unreachable until that state exists --
/// which is why the demo tests below hand this a `Profile` and an `AppState`
/// rather than asserting against "state not managed".
fn invoke_managing(
    cmd: &str,
    body: serde_json::Value,
    manage: impl FnOnce(&tauri::App<MockRuntime>),
) -> Result<tauri::ipc::InvokeResponseBody, String> {
    let app = tauri::test::mock_builder()
        .invoke_handler(tauri::generate_handler![
            knobas_app::commands::app::app_status,
            knobas_app::commands::app::frontend_ready,
            knobas_app::commands::entity::create_link,
            knobas_app::commands::entity::list_contexts,
            knobas_app::commands::entity::unlink,
            knobas_app::commands::entity::submit_write,
            knobas_app::commands::sources::demo_load,
            knobas_app::commands::sources::list_adapters,
            knobas_app::commands::sources::list_sources,
            knobas_app::commands::sources::add_source,
            knobas_app::commands::sources::update_source,
            knobas_app::commands::sources::delete_source,
            knobas_app::commands::sources::set_source_secret,
            knobas_app::commands::sources::test_source,
            knobas_app::commands::sources::credential_health,
            knobas_app::commands::sources::sync_now,
            knobas_app::commands::sources::backfill_source,
            knobas_app::commands::sources::accept_tombstones,
            knobas_app::commands::sources::source_keeps,
            knobas_app::commands::sources::set_source_keep,
            knobas_app::commands::sources::parent_keeps,
            knobas_app::commands::sources::set_parent_keep,
            knobas_app::commands::sources::sync_all,
            knobas_app::commands::sources::sync_status,
            knobas_app::commands::sources::list_sync_runs,
            knobas_app::commands::sources::db_stats,
            knobas_app::commands::sources::reindex_fts,
            knobas_app::commands::sources::watch_sync,
            knobas_app::commands::sources::sync_role,
            knobas_app::commands::sources::refresh_entity,
            knobas_app::commands::sources::state_colours,
            knobas_app::commands::sources::set_tone_override,
            knobas_app::commands::sources::clear_tone_overrides,
            shapes::without_progress,
            shapes::with_progress
        ])
        .build(tauri::test::mock_context(tauri::test::noop_assets()))
        .expect("mock app");
    manage(&app);
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", tauri::WebviewUrl::default())
        .build()
        .expect("mock webview");

    let outcome = tauri::test::get_ipc_response(
        &webview,
        tauri::webview::InvokeRequest {
            cmd: cmd.to_owned(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: LOCAL_ORIGIN.parse().expect("url"),
            body: body.into(),
            headers: Default::default(),
            invoke_key: tauri::test::INVOKE_KEY.to_string(),
        },
    )
    .map_err(|error| format!("{error:?}"));

    if let Err(rejection) = &outcome {
        assert!(
            !rejection.contains("not allowed"),
            "the permission check refused {cmd} before its arguments were decoded, \
             so this harness proves nothing about decoding: {rejection}"
        );
    }
    outcome
}

/// The split surface, decoded by Tauri itself: an argument list without a
/// channel is complete, and one with a required channel is not complete
/// without it.
///
/// All three directions, because only the set is evidence. The middle case is
/// what a caller that *forgot* the channel gets, and it is the failure the
/// first case must not produce.
#[test]
fn the_two_argument_shapes_decode_as_the_split_needs() {
    let plain = invoke(
        "without_progress",
        serde_json::json!({ "sourceId": "mock" }),
    )
    .expect("`sourceId` alone is a complete argument list")
    .deserialize::<String>()
    .expect("a string came back");
    assert_eq!(plain, "mock");

    let omitted = invoke("with_progress", serde_json::json!({ "sourceId": "mock" }))
        .expect_err("a required channel cannot be omitted");
    assert!(
        omitted.contains("progress"),
        "an omitted channel must be refused by name: {omitted}"
    );

    // `__CHANNEL__:` is Tauri's own wire form for a channel handle
    // (`tauri::ipc::channel::IPC_PAYLOAD_PREFIX`). Supplied, it decodes into a
    // channel bound to this webview, and a `SyncProgress` goes down it.
    let supplied = invoke(
        "with_progress",
        serde_json::json!({ "sourceId": "mock", "progress": "__CHANNEL__:7" }),
    )
    .expect("a supplied channel must decode and send")
    .deserialize::<u32>()
    .expect("a channel id came back");
    assert_eq!(
        supplied, 7,
        "the decoded channel is the one the caller named"
    );
}

// ---------------------------------------------------------------------------
// 3. The app's own commands, in the handler list.
// ---------------------------------------------------------------------------

/// Tauri's own refusal when a command declares state that is not managed.
///
/// Not an `IpcError`: no code, nothing the frontend can branch on. Carry-over
/// §10.6(a) is that this must never be what a call during bring-up gets, which
/// is why no command declares `State<'_, AppState>` or `State<'_, SourcesState>`.
const TAURI_STATE_REFUSAL: &str = "state not managed";

/// What a stream-F command answers when the sync engine has not started.
///
/// A real `IpcErrorCode::NotReady`, produced by the command's own body after
/// `crate::sources::state(&app)` found nothing -- which is only possible
/// because those commands take an `AppHandle` (always resolvable) rather than
/// declaring the state as an argument. It is therefore the marker for "this
/// command is registered and its body ran", as distinct from "no such command".
const SOURCES_NOT_READY: &str = "not_ready";

/// Every stream-F command is registered under the name the TypeScript mirror
/// invokes, and dispatches.
///
/// The mistake this catches is the one an append-only handler list invites:
/// adding a command and forgetting the list, which is a frontend failing at run
/// time with "command not found" and a Rust side that compiles perfectly.
/// Seventeen commands is well past the point where that is noticed by hand.
#[test]
fn every_sources_command_is_registered_and_reachable() {
    // A complete argument list per command, in the camelCase spelling Tauri
    // renames arguments to -- which is the spelling `app/src/lib/ipc/sources.ts`
    // sends. A missing or misspelled key fails here as an argument-resolution
    // error rather than as `not_ready`, so this covers the mirror's call sites
    // as well as the handler list.
    let draft = serde_json::json!({
        "source_id": null, "adapter_kind": "mock", "base_url": "",
        "auth_kind": "Pat", "config": {}, "secret": null
    });
    let new_source = serde_json::json!({
        "id": "mock2", "adapter_kind": "mock", "display_name": "M", "base_url": "",
        "auth_kind": "Pat", "config": {}, "secret": { "value": "x" },
        "sync_interval_secs": 300, "enabled": true
    });
    for (cmd, args) in [
        ("list_sources", serde_json::json!({})),
        ("add_source", serde_json::json!({ "input": new_source })),
        (
            "update_source",
            serde_json::json!({ "id": "mock", "patch": {} }),
        ),
        (
            "delete_source",
            serde_json::json!({ "id": "mock", "purgeItems": false }),
        ),
        (
            "set_source_secret",
            serde_json::json!({ "id": "mock", "secret": { "value": "x" } }),
        ),
        ("test_source", serde_json::json!({ "draft": draft })),
        ("credential_health", serde_json::json!({})),
        ("sync_now", serde_json::json!({ "sourceId": "mock" })),
        ("backfill_source", serde_json::json!({ "sourceId": "mock" })),
        (
            "accept_tombstones",
            serde_json::json!({ "sourceId": "mock", "shown": shown("page", 15, &[]) }),
        ),
        ("sync_all", serde_json::json!({})),
        ("sync_status", serde_json::json!({})),
        (
            "list_sync_runs",
            serde_json::json!({ "sourceId": null, "limit": 5 }),
        ),
        ("db_stats", serde_json::json!({})),
        ("reindex_fts", serde_json::json!({})),
        (
            "watch_sync",
            serde_json::json!({ "sourceId": "mock", "progress": "__CHANNEL__:1" }),
        ),
        ("sync_role", serde_json::json!({ "role": "wiki" })),
        (
            "refresh_entity",
            serde_json::json!({ "entityId": "mock:PAY-231" }),
        ),
        // A source's, a parent's and a group's keep times (#2752, #2753).
        ("source_keeps", serde_json::json!({ "sourceId": "yard" })),
        (
            "set_source_keep",
            serde_json::json!({ "sourceId": "yard", "kind": "transfer", "state": "done", "keep": "7d" }),
        ),
        (
            "parent_keeps",
            serde_json::json!({ "sourceId": "yard", "parent": "yard:lane-reefer" }),
        ),
        (
            "set_parent_keep",
            serde_json::json!({ "sourceId": "yard", "parent": "yard:lane-reefer", "group": null,
                                "kind": "transfer", "state": "done", "keep": null }),
        ),
    ] {
        let rejection = invoke(cmd, args).expect_err("no SourcesState is managed");
        assert!(
            rejection.contains(SOURCES_NOT_READY),
            "{cmd} was not dispatched, or its arguments do not decode: {rejection}"
        );
        assert!(
            !rejection.contains(TAURI_STATE_REFUSAL),
            "{cmd} declares managed state as an argument -- carry-over §10.6(a): \
             {rejection}"
        );
    }

    // `list_adapters` is the exception, deliberately: it touches neither the
    // database nor the keychain, so it answers on a cold start -- which is what
    // lets the Add-source form be drawn before bring-up finishes. It reads the
    // lifecycle's registry, and the lifecycle is managed at the start of `setup`.
    let adapters = invoke_managing("list_adapters", serde_json::json!({}), |app| {
        app.manage(knobas_app::Lifecycle::new());
    })
    .expect("list_adapters must answer before bring-up")
    .deserialize::<serde_json::Value>()
    .expect("a descriptor list came back");
    assert!(
        adapters.as_array().is_some_and(|a| !a.is_empty()),
        "list_adapters returned nothing: {adapters}"
    );
}

// ---------------------------------------------------------------------------
// 4. The demo profile's guard, through the same pipeline (ruling P13).
// ---------------------------------------------------------------------------

/// A pool over a port nothing listens on.
///
/// `connect_lazy` opens no connection, so this costs nothing while the guard
/// holds -- and *fails* the moment a command gets past the guard and tries to
/// query, which is exactly the signal the second test below reads. The timeout
/// bounds that failure: nothing is listening on port 1, so the only question is
/// how long the pool retries before saying so.
///
/// Built inside Tauri's runtime because sqlx spawns the pool's reaper on the
/// ambient one, and this is the runtime the command bodies will run on anyway.
fn unreachable_pool() -> sqlx::PgPool {
    tauri::async_runtime::block_on(async {
        sqlx::postgres::PgPoolOptions::new()
            .acquire_timeout(std::time::Duration::from_secs(1))
            .connect_lazy("postgres://knobas@127.0.0.1:1/knobas")
            .expect("a lazy pool needs no server")
    })
}

/// A lifecycle holding a live-looking pool, the way bring-up leaves one.
/// A real, running `SourcesState` over `pool` -- the state the sync commands
/// ask the `AppHandle` for.
///
/// Built by the same `sources::start`-shaped call the app makes, so this test
/// drives the scheduler rather than a stand-in: the run it triggers is a real
/// run on a real dedicated connection.
///
/// `db` is where those dedicated connections come from, and it has to be the
/// database `pool` is on: a caller on the file's shared database passes
/// [`test_connector`](knobas_db::test_util::test_connector), and one on a
/// database of its own passes that (#300).
fn sources_state(
    app: &tauri::App<MockRuntime>,
    db: knobas_db::embedded::Connector,
    pool: sqlx::PgPool,
) -> knobas_app::sources::SourcesState {
    use std::sync::Arc;
    let handle = app.handle().clone();
    let registry: Arc<dyn knobas_sync::scheduler::AdapterRegistry> =
        Arc::new(knobas_app::sources::Registry::for_process());
    // `block_in_place` first: this runs inside the test's multi-thread runtime,
    // and `block_on` from within one panics.
    tokio::task::block_in_place(|| {
        tauri::async_runtime::block_on(async move {
            knobas_app::sources::SourcesState {
                live: Default::default(),
                scheduler: knobas_app::sources::test_scheduler(
                    &handle,
                    db,
                    pool.clone(),
                    Arc::clone(&registry),
                )
                .await
                .expect("a scheduler over the test pool"),
                pool,
                secrets: Arc::new(knobas_secrets::MemoryStore::new()),
                registry,
            }
        })
    })
}

fn ready_over(pool: sqlx::PgPool) -> knobas_app::Lifecycle {
    let lifecycle = knobas_app::Lifecycle::new();
    lifecycle.install(knobas_app::AppState::over_pool(pool));
    lifecycle.set(knobas_app::DbState::Ready);
    lifecycle
}

/// Invoke `demo_load` with `profile` and a database nothing is listening on.
fn invoke_demo_load(profile: knobas_app::Profile) -> Result<(), String> {
    invoke_managing("demo_load", serde_json::json!({}), move |app| {
        app.manage(profile);
        app.manage(ready_over(unreachable_pool()));
    })
    .map(|_| ())
}

/// The fixture is refused outside the demo profile -- and refused *before* the
/// database is touched, which is what the unreachable pool proves: a guard that
/// ran after the first query would surface a connection error instead.
#[test]
fn demo_load_is_refused_outside_the_demo_profile() {
    let real = knobas_app::Profile::from_args(
        Vec::<String>::new(),
        std::path::Path::new("/tmp/knobas-test"),
    );
    assert!(!real.demo, "the control profile is not the demo one");

    let rejection = invoke_demo_load(real).expect_err("demo data belongs to the demo profile");
    assert!(
        rejection.contains(knobas_app::DEMO_FLAG),
        "the refusal must name the flag that fixes it: {rejection}"
    );
    assert!(
        rejection.contains("invalid"),
        "the refusal carries IpcErrorCode::Invalid: {rejection}"
    );
    assert!(
        !rejection.contains(TAURI_STATE_REFUSAL),
        "the command was never dispatched, so this proves nothing: {rejection}"
    );
}

/// A demo load ends with the terminal `sync:state` its run owes (#240).
///
/// The contract's event table says `sync:state` fires on every run transition
/// and P3 was granted as "all runs emit coarse `sync:state`". The demo load
/// syncs through the bare `run_once`, which emits nothing, so it was the one
/// run whose ending nothing in the window could hear -- and the projects
/// store, which re-lists the census only on a terminal `sync:state`, never
/// learned about the two projects the fixture exists for unless *Finish* was
/// pressed. This pins the command end to end: the real handler, the real
/// `TauriEvents`, the real event name, listened for the way the window does.
///
/// The command awaits its run, so the event is already there when it returns;
/// no polling. `run_id` is null because the demo load writes no `sync_run`
/// row (out of scope by ruling), and the store only needs `running: false`.
#[tokio::test(flavor = "multi_thread")]
async fn demo_load_ends_with_a_terminal_sync_state_for_the_mock() {
    // A database of its own, not the file's shared one: `sync_now_answers_..`
    // opens a real `mock` run on the shared database, and `status_for` reads
    // whatever run is open for the source -- so on the shared database this
    // emit came back `running: true, run_id: <the sibling's run>` in one gate
    // run out of three, which is the packaged-app edge the PR records (the
    // scheduler's own run open while the demo's is in flight), reproduced by
    // a neighbour. The isolation keeps the assertion about *this* command's
    // emit rather than about which test won a race.
    let pool = knobas_db::test_util::scratch_database("demo_load_sync_state")
        .await
        .pool(4)
        .await
        .expect("a pool onto this test's own database");
    // A scheduled run of the mock that finished having written nothing: the
    // source-level status says `last_changed: false` for it, and the load's
    // emit must not repeat that for a load that wrote the corpus (#759).
    sqlx::query(
        "insert into knobas.sync_run (source_id, trigger, finished_at, outcome)
         values ('mock', 'schedule', now(), 'ok')",
    )
    .execute(&pool)
    .await
    .expect("an earlier run of the mock that wrote nothing");
    let demo = knobas_app::Profile::from_args(
        vec![knobas_app::DEMO_FLAG.to_owned()],
        std::path::Path::new("/tmp/knobas-test"),
    );

    let seen: std::sync::Arc<std::sync::Mutex<Vec<serde_json::Value>>> = Default::default();
    let recorder = std::sync::Arc::clone(&seen);

    let report = invoke_managing("demo_load", serde_json::json!({}), move |app| {
        app.manage(demo);
        app.manage(ready_over(pool));
        app.listen("sync:state", move |event| {
            if let Ok(value) = serde_json::from_str::<serde_json::Value>(event.payload()) {
                recorder.lock().unwrap().push(value);
            }
        });
    })
    .expect("the demo profile loads its fixture")
    .deserialize::<serde_json::Value>()
    .expect("a report came back");
    assert_eq!(report["source_id"], serde_json::json!("mock"));

    let seen = seen.lock().unwrap();
    let terminal = seen
        .iter()
        .find(|status| status["running"] == serde_json::json!(false))
        .unwrap_or_else(|| {
            panic!(
                "a demo load must end with a terminal sync:state -- the projects store \
                 re-lists the census on nothing else; saw {seen:?}"
            )
        });
    assert_eq!(terminal["source_id"], serde_json::json!("mock"));
    assert_eq!(
        terminal["last_changed"],
        serde_json::json!(true),
        "the load's own counts, not the earlier run's zeros -- the projects store \
         skips a `false` (#759): {terminal:?}"
    );
    assert_eq!(
        seen.iter()
            .filter(|s| s["running"] == serde_json::json!(true))
            .count(),
        0,
        "the demo load has no open run row, so it must not claim to be running: {seen:?}"
    );
}

/// Issue #43: `submit_write` queues the write, the queue delivers it, and the
/// mirror is re-read for the source **without waiting for the next scheduled
/// sync** (story 15).
///
/// Three claims, and each is asserted where it actually happens:
///
/// * the command answers with the write **as queued**, before the attempt --
///   which is why the state it comes back with is `pending` and not `sent`;
/// * the queue then delivers it in the background (#752), so the row settles
///   as `sent` shortly after the answer;
/// * a sync run for that source follows, one that **began after the write
///   reached `sent`** (#2094): what follows every landed write, from every send
///   path, is decided in one place (`write_queue::after_landing`), and the
///   scheduler this command's state was started with
///   (`sources::test_scheduler`, through `sources::start_scheduler`) is the one
///   that carries it there. `after_landing.rs` holds the other send paths.
///
/// The mock adapter declares `comment` and accepts it, so the write really
/// goes; nothing here stubs the queue.
#[tokio::test(flavor = "multi_thread")]
async fn a_submitted_write_is_queued_delivered_and_followed_by_a_re_read() {
    let pool = knobas_db::test_util::test_pool().await;
    knobas_db::migrate::run(&pool).await.unwrap();

    // A **second instance** of the mock adapter, not the demo's `mock`:
    // `sync_now_answers_before_the_run_and_reports_it_on_the_event` drives that
    // one, this test triggers a run of its own, and the scheduler's in-flight
    // dedupe would hand the two the same run. Two sources never wait on one
    // another (story 21), which is exactly what makes them safe to run in
    // parallel here.
    let source_id = "mock-write";
    knobas_app::sources::demo::demo_load_inner(&pool)
        .await
        .unwrap();
    sqlx::query(
        "insert into knobas.source_config
                (id, kind, display_name, base_url, auth_kind, config,
                 sync_interval_secs, enabled)
         values ($1, 'mock', 'Mock (writes)', '', 'none', '{}'::jsonb, 86400, true)
         on conflict (id) do nothing",
    )
    .bind(source_id)
    .execute(&pool)
    .await
    .unwrap();

    // **A run this source has already had**, recorded as finished now. Without
    // it the scheduler's own tick syncs `mock-write` immediately -- a source
    // with no run behind it is due at once -- and the assertion below would
    // pass with the write-triggered re-read deleted. Found by mutation: it did.
    // With a day's interval and a run a moment ago, the *only* thing that can
    // start another run here is the write landing.
    sqlx::query(
        "insert into knobas.sync_run (source_id, trigger, started_at, finished_at, outcome)
         values ($1, 'schedule', now(), now(), 'ok')",
    )
    .bind(source_id)
    .execute(&pool)
    .await
    .unwrap();

    let pool_for_state = pool.clone();
    // The shared database `pool` is on, which is where this test's sources are.
    let db = knobas_db::test_util::test_connector().await;
    let queued = invoke_managing(
        "submit_write",
        serde_json::json!({
            "payload": { "Comment": { "entity": "mock-write:PAY-231", "body": "on it" } }
        }),
        move |app| {
            app.manage(ready_over(pool_for_state.clone()));
            app.manage(sources_state(app, db, pool_for_state));
        },
    )
    .expect("submit_write must answer")
    .deserialize::<serde_json::Value>()
    .expect("the queued write came back");

    assert_eq!(queued["source_id"], serde_json::json!(source_id));
    assert_eq!(queued["op"], serde_json::json!("comment"));
    assert_eq!(
        queued["state"],
        serde_json::json!("pending"),
        "the row is the write *as queued*, before the attempt -- reporting `sent` \
         from it would be reporting a hope"
    );
    let id = queued["id"].as_i64().expect("a queue id");

    // Delivered **after** the command answered, since #752: the send runs in
    // the background, so the row settles a moment later rather than before
    // the answer.
    let mut settled: Option<String> = None;
    for _ in 0..200 {
        settled = sqlx::query_scalar("select state from knobas.write_queue where id = $1")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
        if settled.as_deref() != Some("pending") {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    assert_eq!(
        settled.as_deref(),
        Some("sent"),
        "the queue delivers a write a source can take, in the background"
    );

    // The re-read is asked for after the write lands and runs on its own task.
    // A run counts only if it **started after** the write was `sent`: one
    // already going began before the write and cannot hold it.
    let mut after: Option<i64> = None;
    for _ in 0..200 {
        after = sqlx::query_scalar(
            "select r.id from knobas.sync_run r, knobas.write_queue w
              where w.id = $2 and r.source_id = $1 and r.started_at > w.settled_at
              limit 1",
        )
        .bind(source_id)
        .bind(id)
        .fetch_optional(&pool)
        .await
        .unwrap();
        if after.is_some() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    assert!(
        after.is_some(),
        "a write that landed must be followed by a run that began after it, or the \
         app disagrees with itself until the next scheduled sync (story 15)"
    );
}

// ---------------------------------------------------------------------------
// 6. The window can now call before the database is up (carry-over §10.6(a)).
// ---------------------------------------------------------------------------

/// A command that needs the pool, called during bring-up, answers `not_ready`.
///
/// This is the carry-over the asynchronous bring-up turned from latent into
/// live, and the reason every such command takes `State<'_, Lifecycle>` rather
/// than `State<'_, AppState>`. With the old shape the call never reaches a
/// command body at all: Tauri refuses it while resolving arguments and the
/// frontend gets the bare string `"state not managed"`, which carries no code,
/// which means the shell cannot tell "still starting" from "broken".
///
/// A `Lifecycle` is managed here and no `AppState` is installed -- exactly the
/// window between `setup` and a live pool.
#[test]
fn a_command_that_beats_the_database_is_told_to_try_again() {
    let rejection = invoke_managing("list_contexts", serde_json::json!({}), |app| {
        app.manage(knobas_app::Lifecycle::new());
    })
    .expect_err("there is no pool yet");

    assert!(
        rejection.contains("not_ready"),
        "the refusal must carry IpcErrorCode::NotReady, or the shell cannot \
         tell a starting database from a broken one: {rejection}"
    );
    assert!(
        !rejection.contains(TAURI_STATE_REFUSAL),
        "Tauri refused this while resolving arguments, so the command's own \
         answer was never reached: {rejection}"
    );
}

/// `app_status` answers while the database is still coming up -- which is the
/// entire point of it (interfaces §2.1) and impossible for any command taking
/// `State<'_, AppState>`.
#[test]
fn app_status_answers_before_the_database_does() {
    let lifecycle = knobas_app::Lifecycle::new();
    lifecycle.set(knobas_app::DbState::starting(Some(
        "first run: downloading and initialising PostgreSQL".to_owned(),
    )));

    let status = invoke_managing("app_status", serde_json::json!({}), move |app| {
        app.manage(lifecycle);
        app.manage(knobas_app::Profile::from_args(
            vec![knobas_app::DEMO_FLAG.to_owned()],
            std::path::Path::new("/tmp/knobas-test"),
        ));
        app.manage(knobas_app::sources::SecretStoreKind::Keychain);
    })
    .expect("app_status must answer with no database at all")
    .deserialize::<serde_json::Value>()
    .expect("an AppStatus came back");

    assert_eq!(
        status["db"],
        serde_json::json!({
            "state": "starting",
            "detail": "first run: downloading and initialising PostgreSQL",
        }),
        "the boot screen renders this verbatim"
    );
    assert_eq!(status["demo"], serde_json::json!(true));
    assert_eq!(status["secrets_in_memory"], serde_json::json!(false));
    // Nothing has been counted yet, so the count says zero and the shell's
    // pages read their own lists once the database is up.
    assert_eq!(status["source_count"], serde_json::json!(0));
    // The first-run wizard and its flag went in ux31: no key to branch on.
    assert!(status.get("first_run").is_none(), "{status}");
    assert!(
        status["app_version"]
            .as_str()
            .is_some_and(|v| !v.is_empty()),
        "the failure screen offers this line to copy: {status}"
    );
}

// ---------------------------------------------------------------------------
// 7. The two link commands, through the real IPC pipeline (#52).
// ---------------------------------------------------------------------------

/// Both link commands are registered under the name the TypeScript mirror
/// invokes, and both argument shapes decode.
///
/// The mistake this catches is the one an append-only handler list invites:
/// adding a command and forgetting the list, which is a frontend failing at run
/// time with "command not found" against a Rust side that compiles perfectly.
/// The argument names are the camelCase spellings Tauri renames to, which is
/// what `app/src/lib/ipc/entity.ts` sends -- so a misspelled key fails here as
/// an argument-resolution error rather than as `not_ready`.
///
/// `not_ready` is the marker for "dispatched, arguments resolved, body ran":
/// only a `Lifecycle` is managed, so `lifecycle.pool()` is the first thing that
/// can refuse.
#[test]
fn both_link_commands_are_registered_and_their_arguments_decode() {
    for (cmd, args) in [
        // `createLink` with everything, and with only the two ends -- the
        // "costs no extra decisions" call. An omitted `Option` argument
        // decodes as `None`, and the second case is what proves it: a
        // `relation` declared as `String` would be refused by name here.
        (
            "create_link",
            serde_json::json!({
                "fromId": "mock:PAY-231", "toId": "mock:PAY-228",
                "relation": "documents", "note": "why"
            }),
        ),
        (
            "create_link",
            serde_json::json!({ "fromId": "mock:PAY-231", "toId": "mock:PAY-228" }),
        ),
        (
            "unlink",
            serde_json::json!({ "linkId": "00000000-0000-0000-0000-000000000000" }),
        ),
    ] {
        let rejection = invoke_managing(cmd, args.clone(), |app| {
            app.manage(knobas_app::Lifecycle::new());
        })
        .expect_err("there is no pool yet");

        assert!(
            rejection.contains("not_ready"),
            "{cmd} was not dispatched, or {args} does not decode: {rejection}"
        );
        assert!(
            !rejection.contains(TAURI_STATE_REFUSAL),
            "{cmd} declares managed state as an argument -- carry-over §10.6(a): \
             {rejection}"
        );
    }

    // The control: without it the loop above would pass just as happily
    // against a harness that answered `not_ready` to anything at all. A
    // required argument left out is refused *by name*, before any body runs.
    let omitted = invoke_managing(
        "create_link",
        serde_json::json!({ "fromId": "mock:PAY-231" }),
        |app| {
            app.manage(knobas_app::Lifecycle::new());
        },
    )
    .expect_err("`toId` is not optional");
    assert!(
        omitted.contains("toId") || omitted.contains("to_id"),
        "a missing endpoint must be refused by name: {omitted}"
    );
    assert!(
        !omitted.contains("not_ready"),
        "the body ran despite an incomplete argument list: {omitted}"
    );
}

/// `create_link` puts its activity line on `activity:new`, and the payload is
/// the row that was written.
///
/// The event is what makes the status bar's "latest change" tick when the user
/// links something (story 19), and it is the half of the acceptance criterion
/// no store test can see: the command emits it *itself*, from the row the write
/// handed back, rather than re-reading the log the way the scheduler does.
///
/// Driven through the whole pipeline -- a mock app, a real migrated pool, a
/// listener -- so what is asserted is what a window would receive.
#[tokio::test(flavor = "multi_thread")]
async fn creating_a_link_announces_its_activity_line_on_the_event() {
    let pool = knobas_db::test_util::test_pool().await;
    knobas_db::migrate::run(&pool).await.unwrap();

    // Two entities of this test's own: the database is shared by every test in
    // this file, and a link is refused if either end has no entity row.
    let run = uuid::Uuid::new_v4();
    let from = format!("links-{run}:TICKET-1");
    let to = format!("links-{run}:PAGE-1");
    for id in [&from, &to] {
        sqlx::query("insert into knobas.entity (id, kind, title) values ($1, 'ticket', 'x')")
            .bind(id)
            .execute(&pool)
            .await
            .unwrap();
    }

    let seen: std::sync::Arc<std::sync::Mutex<Vec<serde_json::Value>>> = Default::default();
    let recorder = std::sync::Arc::clone(&seen);
    let pool_for_state = pool.clone();
    let (from_arg, to_arg) = (from.clone(), to.clone());

    let created = invoke_managing(
        "create_link",
        serde_json::json!({ "fromId": from_arg, "toId": to_arg, "relation": "documents" }),
        move |app| {
            app.manage(ready_over(pool_for_state));
            app.listen("activity:new", move |event| {
                if let Ok(value) = serde_json::from_str::<serde_json::Value>(event.payload()) {
                    recorder.lock().unwrap().push(value);
                }
            });
        },
    )
    .expect("create_link must answer")
    .deserialize::<serde_json::Value>()
    .expect("a LinkRow came back");

    assert_eq!(created["from_id"], serde_json::json!(from));
    assert_eq!(created["to_id"], serde_json::json!(to));
    assert_eq!(created["origin"], serde_json::json!("manual"));

    // Emitted before the command returns, so it is already there -- no polling,
    // and therefore no way for this to pass by waiting long enough.
    let lines = seen.lock().unwrap().clone();
    assert_eq!(lines.len(), 1, "one line per mutation: {lines:?}");
    let line = &lines[0];
    assert_eq!(line["verb"], serde_json::json!("linked"));
    assert_eq!(line["actor"], serde_json::json!("user"));
    assert_eq!(
        line["entity_id"],
        serde_json::json!(from),
        "the line is named on the end the link was drawn from"
    );
    assert_eq!(line["detail"]["to_id"], serde_json::json!(to));
    assert_eq!(line["detail"]["relation"], serde_json::json!("documents"));
    assert_eq!(line["detail"]["link_id"], created["id"]);

    // The announced row is the row in the log, not one the command invented:
    // `id` and `at` are the database's to choose.
    let stored: (String, serde_json::Value) =
        sqlx::query_as("select verb, detail from knobas.activity where id = $1 and entity_id = $2")
            .bind(line["id"].as_i64().expect("the line carries its id"))
            .bind(&from)
            .fetch_one(&pool)
            .await
            .expect("the announced line is in the log");
    assert_eq!(stored.0, "linked");
    assert_eq!(stored.1, line["detail"]);
}

/// `unlink` announces its own line, and an already-withdrawn link announces
/// nothing.
///
/// The sibling above covers `linked` only, which left the other half of the
/// acceptance criterion -- "each mutation ... emits the activity event" --
/// resting on nobody: `unlink`'s `announce` could be deleted outright and the
/// whole `knobas-app` suite still passed. The second half is the one the
/// `Option` the store hands back exists for: an unlink that withdrew nothing is
/// not a mutation, so it writes no line and emits none.
#[tokio::test(flavor = "multi_thread")]
async fn unlinking_announces_its_line_and_an_already_withdrawn_link_announces_nothing() {
    let pool = knobas_db::test_util::test_pool().await;
    knobas_db::migrate::run(&pool).await.unwrap();

    // Two entities of this test's own: the database is shared by every test in
    // this file, and a link is refused if either end has no entity row.
    let run = uuid::Uuid::new_v4();
    let from = format!("unlinks-{run}:TICKET-1");
    let to = format!("unlinks-{run}:PAGE-1");
    for id in [&from, &to] {
        sqlx::query("insert into knobas.entity (id, kind, title) values ($1, 'ticket', 'x')")
            .bind(id)
            .execute(&pool)
            .await
            .unwrap();
    }

    let created = {
        let pool_for_state = pool.clone();
        invoke_managing(
            "create_link",
            serde_json::json!({ "fromId": &from, "toId": &to, "relation": "blocks" }),
            move |app| {
                app.manage(ready_over(pool_for_state));
            },
        )
        .expect("create_link must answer")
        .deserialize::<serde_json::Value>()
        .expect("a LinkRow came back")
    };
    let link_id = created["id"].as_str().expect("the link carries its id");

    /// Invoke `unlink` over the bridge and collect every `activity:new` a
    /// window would have received.
    fn unlink_watching(pool: &sqlx::PgPool, link_id: &str) -> Vec<serde_json::Value> {
        let seen: std::sync::Arc<std::sync::Mutex<Vec<serde_json::Value>>> = Default::default();
        let recorder = std::sync::Arc::clone(&seen);
        let pool_for_state = pool.clone();
        invoke_managing(
            "unlink",
            serde_json::json!({ "linkId": link_id }),
            move |app| {
                app.manage(ready_over(pool_for_state));
                app.listen("activity:new", move |event| {
                    if let Ok(value) = serde_json::from_str::<serde_json::Value>(event.payload()) {
                        recorder.lock().unwrap().push(value);
                    }
                });
            },
        )
        .expect("unlink must answer");
        // Emitted before the command returns, so it is already there -- no
        // polling, and therefore no way for this to pass by waiting.
        seen.lock().unwrap().clone()
    }

    let announced = unlink_watching(&pool, link_id);
    assert_eq!(announced.len(), 1, "one line per mutation: {announced:?}");
    let line = &announced[0];
    assert_eq!(line["verb"], serde_json::json!("unlinked"));
    assert_eq!(line["actor"], serde_json::json!("user"));
    assert_eq!(
        line["entity_id"],
        serde_json::json!(from),
        "the line is named on the end the link was drawn from"
    );
    assert_eq!(line["detail"]["to_id"], serde_json::json!(to));
    assert_eq!(line["detail"]["relation"], serde_json::json!("blocks"));
    assert_eq!(line["detail"]["link_id"], created["id"]);

    // The announced row is the row in the log, not one the command invented.
    let stored: (String, serde_json::Value) =
        sqlx::query_as("select verb, detail from knobas.activity where id = $1 and entity_id = $2")
            .bind(line["id"].as_i64().expect("the line carries its id"))
            .bind(&from)
            .fetch_one(&pool)
            .await
            .expect("the announced line is in the log");
    assert_eq!(stored.0, "unlinked");
    assert_eq!(stored.1, line["detail"]);

    // Withdrawing it again mutates nothing, so it announces nothing.
    assert!(
        unlink_watching(&pool, link_id).is_empty(),
        "an already-withdrawn link is not a mutation and must announce nothing"
    );
    let (lines_written,): (i64,) = sqlx::query_as(
        "select count(*) from knobas.activity where entity_id = $1 and verb = 'unlinked'",
    )
    .bind(&from)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(lines_written, 1, "the second unlink wrote a second line");
}

/// The mock source behind a managed app, its runs stalled before they read: by
/// the source's lock, the way
/// [`watch_sync_joins_the_run_in_flight_and_hears_its_ending`] stalls its run.
struct Stalled {
    app: tauri::App<MockRuntime>,
    pool: sqlx::PgPool,
    scheduler: knobas_sync::scheduler::Scheduler,
    holder: sqlx::Transaction<'static, sqlx::Postgres>,
}

impl Stalled {
    /// `hold`: a removal was held back and waits for the reader (#2702).
    async fn new(label: &str, hold: bool) -> Stalled {
        let db = knobas_db::test_util::scratch_database(label).await;
        let pool = db
            .pool(5)
            .await
            .expect("a pool onto this test's own database");
        knobas_app::sources::demo::demo_load_inner(&pool)
            .await
            .unwrap();
        if hold {
            sqlx::query(
                "update knobas.source_config
                    set auth_state = 'unauthorized',
                        tombstone_hold = jsonb_build_object(
                            'kind', 'page', 'plural', 'pages',
                            'tombstones', 15, 'live', 20, 'accepted', false)
                  where id = 'mock'",
            )
            .execute(&pool)
            .await
            .unwrap();
        }
        let app = tauri::test::mock_builder()
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .expect("mock app");
        app.manage(ready_over(pool.clone()));
        let state = sources_state(&app, db, pool.clone());
        let scheduler = state.scheduler.clone();
        app.manage(state);
        let mut holder = pool.begin().await.unwrap();
        sqlx::query("select pg_advisory_xact_lock(hashtext($1::text))")
            .bind("mock")
            .execute(&mut *holder)
            .await
            .unwrap();
        Stalled {
            app,
            pool,
            scheduler,
            holder,
        }
    }

    async fn newest(&self) -> Option<i64> {
        knobas_sync::run_log::list(&self.pool, Some("mock"), 1)
            .await
            .unwrap()
            .first()
            .map(|run| run.id)
    }

    async fn sync(&self) -> i64 {
        self.scheduler
            .trigger("mock", knobas_sync::SyncTrigger::Manual, None)
            .await
            .expect("a sync starts")
    }

    async fn done(self) {
        self.holder.rollback().await.unwrap();
        self.scheduler.shutdown().await;
    }
}

/// What a refusal of one of `mock`'s commands looks like on the wire.
#[track_caller]
fn refused(answer: Result<i64, knobas_app::IpcError>, code: &str, message: &str) {
    let refused = answer.expect_err("answered with a run");
    assert_eq!(
        serde_json::to_value(&refused).unwrap(),
        serde_json::json!({ "code": code, "message": message, "source_id": "mock" })
    );
}

/// A *Backfill* pressed while an ordinary sync reads is answered `conflict`,
/// in words the page prints as they are, and starts nothing (#3135). Answered
/// with the sync's id, the page said that everything is read again.
#[tokio::test(flavor = "multi_thread")]
async fn a_backfill_pressed_while_a_sync_reads_is_a_conflict() {
    let t = Stalled::new("backfill_conflict", false).await;
    let sync = t.sync().await;
    refused(
        knobas_app::commands::sources::backfill_source(t.app.handle().clone(), "mock".to_owned())
            .await,
        "conflict",
        "a sync is running. Press Backfill again when it has ended.",
    );
    assert_eq!(t.newest().await, Some(sync), "the refusal started a run");
    t.done().await;
}

/// A *Backfill* of a source with a held removal is answered `unauthorized`, as
/// a held run is, and not `conflict`, which the page reads as "a sync is
/// running" (#3137).
#[tokio::test(flavor = "multi_thread")]
async fn a_backfill_of_a_held_source_is_unauthorized() {
    let t = Stalled::new("backfill_held", true).await;
    let before = t.newest().await;
    refused(
        knobas_app::commands::sources::backfill_source(t.app.handle().clone(), "mock".to_owned())
            .await,
        "unauthorized",
        "a removal on this source waits for your answer. Accept it, or re-enter the credential \
         and press Sync now. When that sync has ended, press Backfill again.",
    );
    assert_eq!(t.newest().await, before, "the refusal started a run");
    t.done().await;
}

/// A hold as the page has it off the wire, and as it hands it back.
fn shown(kind: &str, tombstones: u64, others: &[(&str, u64)]) -> serde_json::Value {
    let mut hold = serde_json::json!({
        "kind": kind, "plural": format!("{kind}s"), "tombstones": tombstones, "live": 20,
        "accepted": false,
    });
    if !others.is_empty() {
        hold["others"] = others
            .iter()
            .map(|(kind, tombstones)| {
                serde_json::json!({
                    "kind": kind, "plural": format!("{kind}s"), "tombstones": tombstones, "live": 20,
                })
            })
            .collect();
    }
    hold
}

/// A hold of one kind is on the wire what it was before holds listed every
/// kind, byte for byte (#3137).
#[test]
fn a_hold_of_one_kind_is_on_the_wire_as_before() {
    let wire = r#"{"kind":"page","plural":"pages","tombstones":15,"live":20,"accepted":false}"#;
    let hold: knobas_sync::TombstoneHold = serde_json::from_str(wire).unwrap();
    assert_eq!(serde_json::to_string(&hold).unwrap(), wire);
}

/// One of several lists the rest under `others`, each with its own numbers.
#[test]
fn a_hold_of_several_kinds_lists_the_others() {
    let wire = shown("page", 15, &[("space", 12), ("file", 11)]);
    let hold: knobas_sync::TombstoneHold = serde_json::from_value(wire.clone()).unwrap();
    let kinds: Vec<_> = hold
        .kinds()
        .map(|held| (held.kind, held.tombstones))
        .collect();
    assert_eq!(
        kinds,
        [("page", 15), ("space", 12), ("file", 11)].map(|(kind, n)| (kind.to_owned(), n))
    );
    assert_eq!(serde_json::to_value(&hold).unwrap(), wire);
}

/// *Accept removal* takes the hold the page showed, and one that stands in its
/// place is not accepted unseen (#3137). That the arguments decode by their
/// wire names is [`every_sources_command_is_registered_and_reachable`]'s.
#[tokio::test(flavor = "multi_thread")]
async fn accept_tombstones_takes_the_hold_the_page_showed() {
    let t = Stalled::new("accept_another", true).await;
    let before = t.newest().await;
    for hold in [shown("page", 14, &[]), shown("ticket", 15, &[("file", 12)])] {
        refused(
            knobas_app::commands::sources::accept_tombstones(
                t.app.handle().clone(),
                "mock".to_owned(),
                serde_json::from_value(hold).unwrap(),
            )
            .await,
            "not_found",
            "what would be removed has changed since this page showed it. Look at the new \
             numbers and press Accept removal again.",
        );
    }
    assert_eq!(t.newest().await, before, "the refusal started a run");
    let run = knobas_app::commands::sources::accept_tombstones(
        t.app.handle().clone(),
        "mock".to_owned(),
        serde_json::from_value(shown("page", 15, &[])).unwrap(),
    )
    .await
    .expect("the one that stands is accepted");
    assert_ne!(Some(run), before);
    assert_eq!(t.newest().await, Some(run));
    t.done().await;
}

/// *Accept removal* pressed while a sync reads is answered `conflict`, and
/// nothing is accepted (#3137).
#[tokio::test(flavor = "multi_thread")]
async fn an_accept_pressed_while_a_sync_reads_is_a_conflict() {
    let t = Stalled::new("accept_conflict", true).await;
    let sync = t.sync().await;
    refused(
        knobas_app::commands::sources::accept_tombstones(
            t.app.handle().clone(),
            "mock".to_owned(),
            serde_json::from_value(shown("page", 15, &[])).unwrap(),
        )
        .await,
        "conflict",
        "a sync is running. Press Accept removal again when it has ended.",
    );
    assert_eq!(t.newest().await, Some(sync), "the refusal started a run");
    let accepted: bool = sqlx::query_scalar(
        "select (tombstone_hold->>'accepted')::boolean
           from knobas.source_config where id = 'mock'",
    )
    .fetch_one(&t.pool)
    .await
    .unwrap();
    assert!(!accepted, "stored for a run that will not carry it out");
    t.done().await;
}

/// The source's settings page joins a run it did not start: `watch_sync`
/// enrols the page's channel in the run in flight and answers its id, and the
/// channel then hears the run out, ending included. On an idle source it
/// answers nothing and enrols nothing.
///
/// The run is held in flight by the test itself: the source's advisory lock,
/// taken on a connection of the test's own, is what every run of `mock` waits
/// on before it reads a thing. So "in flight" is a fact here, not a race the
/// fast mock adapter would win. The run says Started before it reaches that
/// lock, so whether the join hears the Started is a race, and the test allows
/// either (#2117).
///
/// The command is called as the function `generate_handler!` dispatches to,
/// with a `Channel` whose far end is this test: a mock webview has no
/// JavaScript to hear a channel sent through the pipeline. That the name is
/// registered and its arguments decode is
/// [`every_sources_command_is_registered_and_reachable`]'s.
#[tokio::test(flavor = "multi_thread")]
async fn watch_sync_joins_the_run_in_flight_and_hears_its_ending() {
    let db = knobas_db::test_util::scratch_database("watch_sync_joins").await;
    let pool = db
        .pool(5)
        .await
        .expect("a pool onto this test's own database");
    knobas_app::sources::demo::demo_load_inner(&pool)
        .await
        .unwrap();

    let app = tauri::test::mock_builder()
        .build(tauri::test::mock_context(tauri::test::noop_assets()))
        .expect("mock app");
    app.manage(ready_over(pool.clone()));
    let state = sources_state(&app, db, pool.clone());
    let scheduler = state.scheduler.clone();
    app.manage(state);

    let heard: std::sync::Arc<std::sync::Mutex<Vec<SyncProgress>>> = Default::default();
    let channel = {
        let heard = std::sync::Arc::clone(&heard);
        Channel::<SyncProgress>::new(move |body| {
            heard
                .lock()
                .unwrap()
                .push(body.deserialize().expect("a SyncProgress"));
            Ok(())
        })
    };
    let ended = |heard: &[SyncProgress]| {
        heard
            .iter()
            .any(|message| matches!(message.phase, SyncPhase::Finished | SyncPhase::Failed))
    };

    // Idle: nothing to join, nothing enrolled.
    let idle = knobas_app::commands::sources::watch_sync(
        app.handle().clone(),
        "mock".to_owned(),
        channel.clone(),
    )
    .await
    .expect("watch_sync answers on an idle source");
    assert_eq!(idle, None, "an idle source has no run to join");
    // Read off the scheduler, not the channel: a run the idle call started
    // with the channel would have it enrolled now, before it says a thing.
    assert_eq!(
        scheduler.watching("mock").await,
        0,
        "the idle call enrolled the channel"
    );

    // Hold the run before it reads anything.
    let mut holder = pool.begin().await.unwrap();
    sqlx::query("select pg_advisory_xact_lock(hashtext($1::text))")
        .bind("mock")
        .execute(&mut *holder)
        .await
        .unwrap();
    // A backfill, so the mock walks its whole fixture again: an incremental
    // run after the demo load finds nothing past the cursor and reports no
    // walk, which would leave the progress half of the claim unwitnessed.
    let run_id = scheduler.backfill("mock").await.expect("a run starts");

    let joined = knobas_app::commands::sources::watch_sync(
        app.handle().clone(),
        "mock".to_owned(),
        channel.clone(),
    )
    .await
    .expect("watch_sync answers while a run goes");
    assert_eq!(joined, Some(run_id), "the page joins the run in flight");
    assert_eq!(
        scheduler.watching("mock").await,
        1,
        "the join enrolled the channel once, and only the join did"
    );
    // So far the channel may have heard the joined run's Started and nothing
    // else: `execute_run` reports Started before the run reaches the advisory
    // lock, so a join that lands first hears it (#2117).
    {
        let heard = heard.lock().unwrap();
        assert!(
            match heard.as_slice() {
                [] => true,
                [only] => only.run_id == run_id && only.phase == SyncPhase::Started,
                _ => false,
            },
            "the channel heard more than the held run's Started: {heard:?}"
        );
    }

    holder.rollback().await.unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !ended(&heard.lock().unwrap()) {
        assert!(
            std::time::Instant::now() < deadline,
            "no ending reached the channel: {:?}",
            heard.lock().unwrap()
        );
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }

    let heard = heard.lock().unwrap().clone();
    assert!(
        heard.iter().all(|message| message.run_id == run_id),
        "a message about another run reached the channel: {heard:?}"
    );
    assert!(
        heard
            .iter()
            .any(|message| message.phase == SyncPhase::Fetching && message.walked.is_some()),
        "the run's own progress, the mock's walk, did not reach the channel: {heard:?}"
    );
    assert_eq!(
        heard.last().map(|message| message.phase),
        Some(SyncPhase::Finished),
        "the ending is the last thing the channel hears: {heard:?}"
    );

    // Over: idle again, and the ending is not served a second time.
    let after =
        knobas_app::commands::sources::watch_sync(app.handle().clone(), "mock".to_owned(), channel)
            .await
            .expect("watch_sync answers after the run");
    assert_eq!(after, None, "a run that has ended is not joined");
}

/// A tone override's set and clear announce themselves on `activity:new`,
/// the event the open surfaces already re-read on (#2465): a set redraws
/// what is open with no resync. Driven through the commands on a mock app
/// over a database of its own, since an override colours the whole kind.
#[tokio::test(flavor = "multi_thread")]
async fn a_tone_override_is_announced_on_the_activity_event() {
    let pool = knobas_db::test_util::scratch_database("tone_override_event")
        .await
        .pool(4)
        .await
        .expect("a pool onto this test's own database");
    sqlx::query(
        "insert into knobas.source_config (id, kind, display_name, base_url, auth_kind)
         values ('tc', 'teamcity', 'TeamCity', 'http://x', 'Pat')",
    )
    .execute(&pool)
    .await
    .unwrap();

    let invoke_watching = |cmd: &str, body: serde_json::Value| {
        let seen: std::sync::Arc<std::sync::Mutex<Vec<serde_json::Value>>> = Default::default();
        let recorder = std::sync::Arc::clone(&seen);
        let pool = pool.clone();
        let answer = invoke_managing(cmd, body, move |app| {
            app.manage(ready_over(pool));
            app.listen("activity:new", move |event| {
                if let Ok(value) = serde_json::from_str::<serde_json::Value>(event.payload()) {
                    recorder.lock().unwrap().push(value);
                }
            });
        })
        .unwrap_or_else(|error| panic!("{error}"))
        .deserialize::<serde_json::Value>()
        .expect("the state colours came back");
        let lines = seen.lock().unwrap().clone();
        (answer, lines)
    };
    let failure = |answer: &serde_json::Value| {
        answer
            .as_array()
            .and_then(|kinds| kinds.iter().find(|k| k["kind"] == "build"))
            .and_then(|k| k["words"].as_array())
            .and_then(|words| words.iter().find(|w| w["word"] == "FAILURE"))
            .cloned()
            .unwrap_or_else(|| panic!("no build FAILURE in {answer}"))
    };

    let (answer, lines) = invoke_watching(
        "set_tone_override",
        serde_json::json!({ "kind": "build", "word": "FAILURE", "tone": "warn" }),
    );
    assert_eq!(failure(&answer)["tone"], "warn", "{answer}");
    assert_eq!(failure(&answer)["origin"], "yours", "{answer}");
    assert_eq!(lines.len(), 1, "one line per set: {lines:?}");
    assert_eq!(lines[0]["verb"], "state_tone_set");
    assert_eq!(
        lines[0]["detail"],
        serde_json::json!({ "kind": "build", "word": "FAILURE", "tone": "warn" })
    );

    let (answer, lines) = invoke_watching(
        "clear_tone_overrides",
        serde_json::json!({ "kind": "build", "word": null }),
    );
    assert_eq!(failure(&answer)["tone"], "err", "{answer}");
    assert_eq!(lines.len(), 1, "one line per clear: {lines:?}");
    assert_eq!(lines[0]["verb"], "state_tone_cleared");

    let (_, lines) = invoke_watching(
        "clear_tone_overrides",
        serde_json::json!({ "kind": "build", "word": "FAILURE" }),
    );
    assert!(
        lines.is_empty(),
        "a clear that forgot nothing announces nothing: {lines:?}"
    );

    let (answer, lines) = invoke_watching("state_colours", serde_json::json!({}));
    assert_eq!(failure(&answer)["origin"], "adapter", "{answer}");
    assert!(lines.is_empty(), "a read announces nothing");
}
