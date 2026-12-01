//! The knobas desktop shell: the Tauri application, the state its commands
//! share, and the database lifecycle bolted to the window's.
//!
//! The crate is a library with a one-line binary in front of it so the command
//! bodies stay reachable from `tests/`; a binary target cannot be linked
//! against by an integration test.
//!
//! ## The CSP in `tauri.conf.json`
//!
//! Recorded here because JSON has no comments. **`app.security.csp` governs
//! production only.** Tauri attaches it in `Asset::csp_header`, on the
//! `tauri://` asset protocol; `tauri dev` on desktop navigates straight to
//! `devUrl` (`PROXY_DEV_SERVER = cfg!(all(dev, mobile))` is false off mobile),
//! so a dev window is served by Vite over `http://` with no CSP header at all.
//! Nothing about the policy can therefore be verified by running `just dev` --
//! only a bundle built with `custom-protocol` exercises it.
//!
//! What the directives are for: `default-src 'self'` covers the extracted
//! `assets/index-*.js`; `style-src 'self'` covers `assets/index-*.css`, and
//! carries no `'unsafe-inline'` because `vite build` extracts every Svelte
//! component style into that file and the emitted `dist/index.html` has no
//! inline `<style>` or `style="..."` anywhere. `connect-src ipc:
//! http://ipc.localhost` is what the IPC needs: Tauri's `ipc-protocol.js`
//! reaches the backend with a `fetch`, and without it every command call is
//! blocked in a release build while working perfectly in dev.
//!
//! Tauri sends the policy with `.html` assets only, so the module workers
//! (the highlighters, Graphviz, pdf.js) run under no CSP at all and rely on
//! it. A test below pins that and names the policy they would need (#2312).

pub mod api;
pub mod archive;
pub mod assets;
pub mod backup;
mod boot_report;
pub mod bundle;
pub mod capture;
pub mod checkout;
pub mod code_font;
pub mod commands;
pub mod conversation;
pub mod docs;
pub mod downloads;
mod error;
pub mod file_pipeline;
pub mod folder_render;
pub mod frame_rate;
pub mod inbox;
#[cfg(test)]
mod ipc_mirror;
pub mod link_handoff;
pub mod link_sets;
pub mod live_sources;
pub mod logging;
pub mod notes_export;
pub mod notify;
pub mod oneoff;
pub mod passwords;
mod postgres;
mod profile;
pub mod protocol;
pub mod reads;
pub mod renderers;
pub mod run_presets;
pub mod search_settings;
pub mod settings;
pub mod site;
mod slug;
pub mod sources;
pub mod standup;
pub mod start_work;
pub mod stop_signals;
pub mod suggestion_pass;
pub mod ticket_views;
pub mod time;
pub mod try_on;
pub mod update;
pub mod webview_menu;
#[cfg(windows)]
mod win_registry;
pub mod window_look;

pub use commands::app::{DbState, Lifecycle};
pub use error::{IpcError, IpcErrorCode};
pub use profile::{APP_IDENTIFIER, DEMO_FLAG, Profile};

/// Tauri event names, mirrored in `app/src/lib/ipc/index.ts` as `EVENTS`.
///
/// Orchestrator-owned and append-only: a stream that needs a new event asks
/// for the constant. Tauri 2 permits `:` in event names, and the prefix is the
/// subject -- `db:`, `sync:`, `source:` -- so a listener reads as what it is
/// listening to.
///
/// Rule (roadmap §4: events are not for throughput): these carry **coarse
/// state**, at most a handful per run. Per-item progress goes on an
/// `ipc::Channel` and nowhere else.
pub mod events {
    /// Payload: `DbState` (stream D). Fired during bring-up, replayed by
    /// `frontend_ready` -- the webview cannot listen before it says it can
    /// (roadmap §4 gotcha 9).
    pub const DB_STATE: &str = "db:state";
    /// Payload: `SourceSyncStatus` (stream F), on every run transition.
    pub const SYNC_STATE: &str = "sync:state";
    /// Payload: `CredentialHealth` (stream F), on a health *change* only.
    pub const SOURCE_HEALTH: &str = "source:health";
    /// Payload: `ActivityRow`, coalesced to at most one per second.
    pub const ACTIVITY_NEW: &str = "activity:new";
    /// Payload: `ContextRow` -- the context that was created or promoted
    /// (#47). The switcher re-lists on it rather than splicing.
    pub const CONTEXTS_CHANGED: &str = "contexts:changed";
    /// Payload: `notify::NotificationClicked` -- a desktop notification's
    /// body was clicked (#339). The first event added after #290's entry
    /// said nothing new crosses the bridge; its §10.8 entry says why.
    pub const NOTIFICATION_CLICKED: &str = "notification:clicked";
    /// Payload: the note's entity id, as a bare string -- the capture window
    /// asked for its note to be opened in the main window (#503). Sent to the
    /// `main` window by label and not broadcast: the capture window is closing
    /// and has no use for it.
    pub const CAPTURE_OPEN_NOTE: &str = "capture:open-note";
    /// Payload: `checkout::clone::CloneEvent` -- a clone's step and share
    /// done, at most one per second besides one per change of step, and how
    /// it ended (#823, ADR-0023). Broadcast: every view that shows the
    /// repository draws the same button.
    pub const CLONE_PROGRESS: &str = "clone:progress";
    /// Payload: `knobas_sync::scheduler::RefreshEnded` -- a refresh of one
    /// item ended (#2095, ADR-0031): the item, the write it followed if any,
    /// and whether it was refreshed, gone or failed. Broadcast: every view
    /// that shows the item re-reads it, and a write's echo settles on it.
    pub const ITEM_REFRESHED: &str = "item:refreshed";
    /// Payload: `knobas_sync::scheduler::LookingAgain` -- a scope's bounded
    /// schedule after a branch moved (ADR-0064 rule 2, #2585) or after any
    /// landed write (#2595) started, one of its sides stopped, or it ended:
    /// what it still looks for. Broadcast: the repository's Builds tab says
    /// *Looking for new builds…* while its builds are looked for.
    pub const LOOKING_AGAIN: &str = "looking:again";
    /// Payload: `knobas_sync::scheduler::WriteUnread` -- what a landed write
    /// moved that knobas could not read back (ADR-0064 rule 3, #2596), told
    /// once per landed write before the run that follows it. Broadcast: the
    /// shell says it in one toast, which goes once it arrives.
    pub const WRITE_UNREAD: &str = "write:unread";
    /// Payload: `sources::live::ViewFresh` -- a source view the shell was
    /// answered from memory was read again behind the answer, and the
    /// answer moved (#2242, ADR-0032): the entity and the section. Broadcast:
    /// every page showing that view reads it again.
    pub const VIEW_FRESH: &str = "view:fresh";
    /// The files pass's progress (the everything-search decisions, D7), at
    /// each repository's end: `knobas_sync::code_files::FilesProgress`.
    pub const CODE_FILES: &str = "code:files";
    /// Payload: `passwords::clipboard::ClipState` -- what the clipboard holds
    /// for knobas now: a secret it put there, whose and until when, or
    /// nothing once it was cleared or the person copied something else
    /// (ADR-0056). Broadcast: the status bar draws it on every page.
    pub const CLIPBOARD_STATE: &str = "clipboard:state";
    /// Payload: `checkout::fetch::Fetched` -- a branch's tip, fetched into
    /// its checkout behind a read that found it missing, landed (ADR-0041):
    /// the page showing that tree reads it again at the checkout. Broadcast.
    pub const CHECKOUT_FETCHED: &str = "checkout:fetched";
    /// Payload: `checkout::clone_all::State` -- where *Clone all* is: each
    /// clone's start and end, and the run's (the smoothness pass, PR #2479).
    /// Broadcast: Code and Settings › Checkouts draw the same run.
    pub const CLONE_ALL: &str = "clone:all";
    /// Payload: `folder_render::runs::FolderRenderMoved` -- a folder
    /// renderer's run on a folder moved (queued, copying, running) or ended
    /// (ADR-0044): the page showing that folder asks again. Broadcast.
    pub const FOLDER_RENDER: &str = "folder-render:moved";
    /// Payload: `oneoff::history::RunRow` -- a command's run started or
    /// ended (ADR-0060): the status bar's chip, the menus' last-run words and
    /// a closed dialog's toast. Broadcast.
    pub const ONEOFF_MOVED: &str = "oneoff:moved";
    /// Payload: `SiteStatus` -- a live site's state changed (ADR-0050). To
    /// the main window by label, as every site event.
    pub const SITE_STATUS: &str = "site:status";
    /// Payload: `SiteKey` -- a key knobas took from a site, by name.
    pub const SITE_KEY: &str = "site:key";
    /// Payload: `SiteRouted` -- a navigation a site may not show went to the
    /// browser, to another source's site, or nowhere.
    pub const SITE_ROUTED: &str = "site:routed";
    /// Payload: `SiteDownload` -- a site's download started, saved or failed.
    pub const SITE_DOWNLOAD: &str = "site:download";
    /// Payload: `SiteClosed` -- a site's view closed, and why.
    pub const SITE_CLOSED: &str = "site:closed";
    /// Payload: `SiteStatus[]` -- knobas was asked to quit and these sites
    /// hold changes: the page asks the person.
    pub const SITE_QUIT: &str = "site:quit";
    /// Payload: `update::UpdateState` -- what the updater knows changed: a
    /// check, the channel, a download's progress (at most four a second), an
    /// install's step (ADR-0052). Broadcast: the cog's dot and Settings ›
    /// Updates draw it.
    pub const UPDATE_STATE: &str = "update:state";
    /// Payload: `link_handoff::LinkHandoffTarget` -- an external URL handed off
    /// via `knobas://open?url=...` or the Firefox Native Messaging host
    /// (ADR-0061). Sent to the `main` window by label.
    pub const LINK_HANDOFF_OPEN: &str = "link-handoff:open";

    /// Send `payload` to the frontend as `name` -- to every window, or to the
    /// one labelled `target` -- from the main thread, whichever thread asks.
    ///
    /// Every emit in this crate goes through here; the test
    /// `only_events_emit_names_the_emitter` keeps it that way.
    ///
    /// Why the hop: with Tauri's `tracing` feature on (#747), an `emit` holds
    /// Tauri's webview-list lock while it evaluates its script *synchronously*
    /// -- it posts the script to the main thread and waits for the answer. An
    /// IPC request the main thread is serving in that moment wants the same
    /// lock first. Neither moves, and the window freezes for good: on
    /// 2026-10-14 a gitea sync finishing seven seconds after launch did exactly
    /// that, mid-burst of the frontend's first invokes. On the main thread the
    /// same `emit` runs its script inline and has nobody to wait for.
    ///
    /// Best effort, like every emit here always was: the payload is serialized
    /// on the caller's thread, and a failure at either end is logged and
    /// dropped -- an event nobody hears does not fail an operation that already
    /// landed. Order is kept: the event loop runs queued tasks first in, first
    /// out.
    pub(crate) fn emit<R: tauri::Runtime>(
        app: &tauri::AppHandle<R>,
        target: Option<&'static str>,
        name: &'static str,
        payload: impl serde::Serialize,
    ) {
        let payload = match serde_json::to_value(payload) {
            Ok(payload) => payload,
            Err(error) => {
                tracing::warn!(event = name, %error, "an event payload did not serialize");
                return;
            }
        };
        let handle = app.clone();
        let sent = app.run_on_main_thread(move || {
            use tauri::Emitter;
            let emitted = match target {
                Some(label) => handle.emit_to(label, name, payload),
                None => handle.emit(name, payload),
            };
            if let Err(error) = emitted {
                tracing::debug!(event = name, %error, "nothing was listening for this event");
            }
        });
        if let Err(error) = sent {
            tracing::debug!(event = name, %error, "the event loop has gone; event dropped");
        }
    }
}

use sqlx::PgPool;
use tauri::Manager;

/// Points knobas at an already-running PostgreSQL instead of starting its own.
///
/// The escape hatch for development against a server with real data in it, and
/// for any environment where downloading and running an embedded server is not
/// wanted. An empty value counts as unset.
pub const DB_URL_ENV: &str = "KNOBAS_DB_URL";

/// Everything a command needs, managed by Tauri and shared by every window.
pub struct AppState {
    /// The pool commands run their queries on: the server's, which
    /// [`Lifecycle`] holds from the moment it starts (#1634) so a quit at any
    /// stage of bring-up stops it.
    pub pool: PgPool,
}

impl AppState {
    /// The shared state bring-up installs, over the migrated server's pool.
    fn over(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[cfg(feature = "test-util")]
impl AppState {
    /// The shared state over a pool, **for tests**.
    ///
    /// It exists because a [`tauri::State`] cannot be built by hand, so a
    /// command body is unreachable from a mock app until its state is managed
    /// -- see `tests/it/ipc.rs`, where `demo_load`'s profile guard is checked
    /// against a pool pointing at nothing (the guard has to refuse before any
    /// query, and that is what makes the test say so). Streams D, E and F test
    /// their commands through this one blessed path rather than each inventing
    /// a way in.
    ///
    /// The server is not here: [`Lifecycle::hold_server`] is what makes
    /// [`shutdown`] stop one, and a test that wants that holds its server
    /// there (#1634).
    ///
    /// Behind `test-util` and not merely `#[doc(hidden)]`: the one production
    /// caller is bring-up, which installs only a pool it has migrated, and a
    /// second would hand commands a pool nothing migrated and nothing
    /// stops. Hidden-but-present makes that a review catch; absent from the
    /// shipping build makes it a compile error. `cargo build`, `tauri build`
    /// and the `clippy --lib` half of `just check` all see the crate without
    /// this feature, so a stream that reaches for it outside `tests/` cannot
    /// get the gate green.
    #[must_use]
    pub fn over_pool(pool: PgPool) -> Self {
        Self::over(pool)
    }
}

/// Build the application, bring the database up, and run the event loop.
///
/// Returns when the last window has closed and the database has been stopped.
///
/// # Panics
///
/// Panics if the Tauri context is invalid or the database cannot be started --
/// neither leaves a usable window to report the failure in.
pub fn run() {
    let log_sink = logging::init();
    install_panic_hook();

    // The flag half of the profile, read **once** (LIFE-8, spec #1619): the
    // single-instance exemption below and `setup`'s profile are one decision,
    // so a flag that changed in one place cannot leave the other keyed to the
    // old one.
    let demo = Profile::demo_in(std::env::args());
    // `knobas --default-theme`: this run draws knobas's own themes (ADR-0055), read where `--demo` is.
    let default_theme = window_look::default_theme_in(
        std::env::args(),
        std::env::var(window_look::DEFAULT_THEME_ENV)
            .ok()
            .as_deref(),
    );

    // A command renderer's HTML frame is served from its own origin under its
    // own policy (#2304, `renderers::frame_response`), and so is D2's frame,
    // from the app's assets (#2381).
    // A path the bundle does not have answers 404, not the app's page
    // (#2390): the same assets are behind Tauri's `tauri://` protocol and the
    // handler every window's webview is built with.
    let mut context = tauri::generate_context!();
    let bundle = bundle::share(&mut context);

    let builder = tauri::Builder::default().register_uri_scheme_protocol(
        renderers::FRAME_SCHEME,
        |context, request| {
            renderers::frame_response(request.uri().path(), |path| {
                let asset = context.app_handle().asset_resolver().get(path.to_owned())?;
                Some((asset.bytes, asset.mime_type))
            })
        },
    );
    // The single-instance guard (#748), registered **first**: its setup runs
    // before the builder's `setup` closure, so a second launch exits before it
    // can start the database or the scheduler (whose startup closes every
    // unfinished run row, the first instance's live runs included). The demo
    // profile (`--demo`, its own data dir and database) is left out: the
    // plugin keys its lock by the bundle identifier, which cannot differ per
    // profile without moving `app_data_dir`, so guarding it would stop a demo
    // from running beside a real instance, which it does today. A second
    // `--demo` launch gets past this and is refused by the embedded lifecycle
    // instead, before the scheduler starts (ruling B6, spec #1619): the boot
    // screen names the demo profile and the window holding it.
    let builder = if demo {
        builder
    } else {
        builder.plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            capture::focus_main_window(app);
            link_handoff::handle_args(app, &args);
        }))
    };
    builder
        // `knobas://open?url=...` deep links (ADR-0061): Rust-only, no npm half,
        // no capability grant. Delivers macOS AppleEvent open-URL events here.
        .plugin(tauri_plugin_deep_link::init())
        // *Open in browser*. Its permission is granted in
        // `capabilities/default.json`; without that entry the command is
        // registered and every call is denied at run time.
        .plugin(tauri_plugin_opener::init())
        // Desktop notifications for inbox items (#290): the two permission
        // commands, granted one by one in `capabilities/default.json`; without
        // those entries the commands are registered and every call is denied
        // at run time, with nothing failing in the build. The send itself is
        // knobas' own `notify` since #339 (`notify.rs`).
        .plugin(tauri_plugin_notification::init())
        // *Try it on*'s native picker (#2562): `dialog:allow-open` only, in
        // `capabilities/default.json`.
        .plugin(tauri_plugin_dialog::init())
        // The capture window's global shortcut (#503). Nothing is registered
        // here: the accelerator is a setting, empty by default, and
        // `capture::register_stored` applies it once the database is up. What
        // this line installs is the *handler* -- one for every shortcut this
        // application ever holds, of which there is exactly one -- and the
        // plugin's own four commands, which no capability grants to any
        // window, so the webview cannot reach them.
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    // The press only. A shortcut fires twice -- down and up --
                    // and a handler that did not say which would open the
                    // window and then focus it again on the release.
                    if event.state() == tauri_plugin_global_shortcut::ShortcutState::Pressed {
                        capture::open_window(app);
                    }
                })
                .build(),
        )
        .manage(bundle.clone())
        .setup(move |app| {
            start_before_the_window(
                || {
                    start_app(app, demo, &log_sink)?;
                    Ok(())
                },
                || {
                    // Made after the database's bring-up is on its way: on
                    // Windows the WebView2 window took 0.3 to 0.75 s to
                    // make, and bring-up waited for it (the ux12 Windows
                    // pass, 2026-11-15). Timed, so a user's log says what
                    // it cost.
                    let started = std::time::Instant::now();
                    bundle::open_main_window(app, &bundle, demo, default_theme)?;
                    // The sites ride on the main window (ADR-0050).
                    if let Some(profile) = app.try_state::<Profile>() {
                        site::start(app, &profile);
                    }
                    // `knobas://open?url=...` deep links (ADR-0061): warm macOS
                    // AppleEvents arrive via `on_open_url`; cold-start argv URLs
                    // are queued until both DB and webview are ready.
                    {
                        use tauri_plugin_deep_link::DeepLinkExt as _;
                        let handle = app.handle().clone();
                        app.deep_link().on_open_url(move |event| {
                            for url in event.urls() {
                                link_handoff::handle_deep_link(&handle, url.as_str());
                            }
                        });
                        // An open-URL event macOS sent before the listener
                        // above existed is not replayed to it; the plugin
                        // keeps it as the current link. Windows and Linux
                        // carry theirs in argv, read below.
                        #[cfg(target_os = "macos")]
                        if let Ok(Some(urls)) = app.deep_link().get_current() {
                            for url in urls {
                                link_handoff::handle_deep_link(app.handle(), url.as_str());
                            }
                        }
                        #[cfg(any(target_os = "windows", target_os = "linux"))]
                        {
                            let _ = app.deep_link().register_all();
                        }
                        let cold_args: Vec<String> = std::env::args().skip(1).collect();
                        link_handoff::handle_args(app.handle(), &cold_args);
                    }
                    tracing::info!(
                        ms = started.elapsed().as_millis(),
                        "the main window is made"
                    );
                    Ok(())
                },
            )
        })
        .invoke_handler(invoke_handler())
        .build(context)
        .expect("build the tauri application")
        .run(|app, event| on_run_event(app, &event));
}

/// The event loop's exit handler.
///
/// Both exits, because they are different. Closing the last window raises
/// `ExitRequested`; quitting the application (Cmd-Q on macOS) goes straight
/// to `Exit` without ever raising it, and measurably leaves the server
/// running if only the first is handled. `shutdown_database` takes the
/// handle, so whichever arrives first does the work and the other is a no-op.
///
/// On `Exit`, after that: the installer an update handed over (Windows,
/// ADR-0052), which so starts only once PostgreSQL has stopped.
fn on_run_event<R: tauri::Runtime>(app: &tauri::AppHandle<R>, event: &tauri::RunEvent) {
    if matches!(
        event,
        tauri::RunEvent::ExitRequested { .. } | tauri::RunEvent::Exit
    ) {
        shutdown_app(app);
    }
    if matches!(event, tauri::RunEvent::Exit) {
        update::at_exit(app);
    }
}

/// [`on_run_event`], for a test on a `tauri::test` mock app. **Tests only**,
/// for [`shutdown`]'s reason.
#[cfg(feature = "test-util")]
pub fn run_event<R: tauri::Runtime>(app: &tauri::AppHandle<R>, event: &tauri::RunEvent) {
    on_run_event(app, event);
}

/// What `run`'s setup manages before anything can call in, over `profile`
/// and the desktop notification `backend`: the same state the headless
/// backend (`examples/headless_ipc.rs`) manages on a mock runtime, with a
/// backend that shows nothing.
///
/// Both [`Profile`] and [`Lifecycle`] are managed synchronously, before
/// anything can call in, and for the same reason: they are what a command
/// asks when the database is *not* up yet. `Lifecycle` is the shared state's
/// only door (see `commands::app::Lifecycle`), so managing it here rather
/// than after bring-up is what makes `not_ready` reachable instead of
/// Tauri's bare "state not managed".
pub fn manage_app_state<R: tauri::Runtime>(
    handle: &tauri::AppHandle<R>,
    profile: Profile,
    backend: std::sync::Arc<dyn notify::Backend>,
) {
    handle.manage(profile);
    // The file manager behind *Open the backup folder* (#1704), next
    // to the profile whose folder it opens.
    handle.manage(backup::FolderOpener::platform());
    handle.manage(sources::SecretStoreKind::from_env());
    handle.manage(Lifecycle::new());
    // The Docs tree as last read, read again only when the pages moved
    // (the instant-open pass, 2026-11-12, `docs::TreeCache`).
    handle.manage(docs::TreeCache::default());
    handle.manage(file_pipeline::session::JqSessions::default());
    // The desktop notification sender and its waiter registry (#339),
    // over `backend` and the real event bridge. Managed here
    // for the same reason as `Lifecycle`: the command that reaches for
    // it must never see "state not managed".
    let events = std::sync::Arc::new(sources::events::TauriEvents::new(handle.clone()));
    handle.manage(std::sync::Arc::new(notify::Notifier::new(backend, events)));
    // What the main window records about where the reader is, and why
    // the stored capture shortcut is not registered (#503). Managed
    // here for `Lifecycle`'s reason: the capture window can call in
    // before the database is up, and "state not managed" is not an
    // answer anything can branch on.
    handle.manage(capture::CaptureState::new());
    // Per-source external link handoff, one-shot *Open in browser* bypasses,
    // cold-start deep-link queue, and the local Native Messaging bridge (ADR-0061).
    handle.manage(link_handoff::LinkHandoffState::new());
    // The clones running in this process, which `clone_repo` starts
    // and stops and the quit stops with their folders (#1633).
    handle.manage(checkout::clone::Clones::global());
    // The Passwords page's hold and clipboard (ADR-0056), managed here so
    // the quit can take back a copied secret however far bring-up got.
    let clipped_to = handle.clone();
    handle.manage(passwords::PasswordsState::new(
        Box::new(passwords::clipboard::SystemClipboard::default()),
        std::sync::Arc::new(move |clip| {
            events::emit(&clipped_to, None, events::CLIPBOARD_STATE, clip);
        }),
    ));
    // A fetch behind a local read that landed (ADR-0041): the page
    // showing that tree reads it again, now at the checkout.
    let fetched_to = handle.clone();
    checkout::fetch::Fetches::global().on_fetched(move |fetched| {
        events::emit(&fetched_to, None, events::CHECKOUT_FETCHED, fetched);
    });
    // A folder render moved or ended (ADR-0044); what it drew is kept on
    // disk beside the profile, never in the database a backup dumps.
    let moved_to = handle.clone();
    let runs = folder_render::runs::Runs::global();
    runs.on_moved(move |moved| {
        events::emit(&moved_to, None, events::FOLDER_RENDER, moved);
    });
    if let Some(profile) = handle.try_state::<Profile>() {
        runs.keep_on_disk(profile.dir.join("folder-renders"));
    }
    // A try's folder renders (#2562) move the same way; what an earlier
    // session's tries left is removed, and nothing of theirs is kept.
    let tried_to = handle.clone();
    try_on::runs().on_moved(move |moved| {
        events::emit(&tried_to, None, events::FOLDER_RENDER, moved);
    });
    std::thread::spawn(try_on::sweep_left);
    // A command's run started or ended (ADR-0060); its files and the list of
    // runs are in a folder of the profile no backup carries.
    let oneoff_to = handle.clone();
    let oneoffs = oneoff::runs::Runs::global();
    oneoffs.hear(std::sync::Arc::new(OneOffEvents(
        move |row: &oneoff::history::RunRow| {
            events::emit(&oneoff_to, None, events::ONEOFF_MOVED, row);
        },
    )));
    if let Some(profile) = handle.try_state::<Profile>() {
        oneoffs.place(oneoff::runs_dir(&profile.dir));
    }
}

/// A closure as the commands' events.
struct OneOffEvents<F>(F);

impl<F: Fn(&oneoff::history::RunRow) + Send + Sync> oneoff::runs::Events for OneOffEvents<F> {
    fn moved(&self, row: &oneoff::history::RunRow) {
        (self.0)(row);
    }
}

/// Every command the webview can call, as `run` registers them: here so the
/// headless backend (`examples/headless_ipc.rs`, the still-rows pass of PR
/// #2479) answers the same list on a mock runtime.
pub fn invoke_handler<R: tauri::Runtime>()
-> impl Fn(tauri::ipc::Invoke<R>) -> bool + Send + Sync + 'static {
    // Append-only, orchestrator-owned, grouped by owning module so a
    // stream adding a command touches one line in one group.
    tauri::generate_handler![
        commands::app::ping,
        commands::app::app_status,
        commands::app::frontend_ready,
        commands::app::retry_database,
        commands::app::pages_kept_open,
        commands::app::set_pages_kept_open,
        commands::backup::backup_status,
        commands::backup::backup_now,
        commands::backup::share_export,
        commands::backup::set_backup_schedule,
        commands::backup::restore_backup,
        commands::backup::open_backup_folder,
        commands::entity::list_contexts,
        commands::entity::promote_context,
        commands::entity::mini_board,
        commands::entity::create_link,
        commands::entity::create_note,
        commands::entity::delete_note,
        commands::entity::get_entity,
        commands::entity::get_note,
        commands::entity::list_entities,
        commands::entity::save_note,
        commands::entity::unlink,
        commands::entity::room_suggestions,
        commands::entity::accept_suggestion,
        commands::entity::dismiss_suggestion,
        commands::entity::start_work_flow,
        commands::entity::start_work_run,
        commands::entity::start_work_retry,
        commands::entity::start_work_skip,
        commands::entity::start_work_amend,
        commands::entity::follow_merges,
        commands::entity::submit_write,
        commands::entity::reachable_transitions,
        commands::entity::entity_view,
        commands::entity::inbox_items,
        commands::entity::inbox_count,
        commands::entity::snooze_inbox_item,
        commands::entity::complete_inbox_item,
        commands::entity::list_projects,
        commands::entity::docs_tree,
        commands::entity::docs_page,
        commands::entity::docs_search,
        commands::entity::docs_export_markdown,
        commands::entity::docs_edit_section,
        commands::entity::docs_create_page,
        commands::entity::set_clones_root,
        commands::entity::entity_checkout,
        commands::entity::set_checkout_override,
        commands::entity::open_checkout,
        commands::entity::open_object,
        commands::entity::open_folder,
        commands::entity::open_try,
        commands::entity::object_page,
        commands::entity::diff_tool,
        commands::entity::open_diff_tool,
        commands::entity::pull_request_worktrees,
        commands::entity::remove_pull_request_worktree,
        commands::search::search,
        commands::search::search_settings,
        commands::search::search_files,
        commands::search::set_search_files_kept,
        commands::search::reread_files,
        commands::search::set_search_everything,
        commands::search::launcher_home,
        commands::search::smart_lists,
        commands::search::create_smart_list,
        commands::search::rename_smart_list,
        commands::search::delete_smart_list,
        commands::sources::demo_load,
        commands::sources::list_adapters,
        commands::sources::state_colours,
        commands::sources::set_tone_override,
        commands::sources::clear_tone_overrides,
        commands::sources::list_sources,
        commands::sources::add_source,
        commands::sources::update_source,
        commands::sources::run_embedded_html,
        commands::sources::set_run_embedded_html,
        commands::sources::delete_source,
        commands::sources::set_source_secret,
        commands::sources::test_source,
        commands::sources::credential_health,
        commands::sources::sync_now,
        commands::passwords::passwords_held,
        commands::passwords::passwords_entry,
        commands::passwords::password_show,
        commands::passwords::password_copy,
        commands::passwords::password_hide,
        commands::passwords::otp_code,
        commands::passwords::otp_copy,
        commands::passwords::clipboard_copy_secret,
        commands::passwords::clipboard_clear,
        commands::passwords::clipboard_forget,
        commands::passwords::clipboard_state,
        commands::passwords::password_source_facts,
        commands::passwords::passwords_write,
        commands::passwords::password_attachment,
        commands::passwords::password_attachment_save,
        commands::sources::backfill_source,
        commands::sources::sync_all,
        commands::sources::sync_status,
        commands::sources::pending_writes,
        commands::sources::write_queue_counts,
        commands::sources::flush_writes,
        commands::sources::apply_held_write,
        commands::sources::amend_write,
        commands::sources::discard_write,
        commands::sources::list_sync_runs,
        commands::sources::db_stats,
        commands::sources::reindex_fts,
        commands::time::current_timer,
        commands::time::start_timer,
        commands::time::stop_timer,
        commands::time::timer_heartbeat,
        commands::time::day_blocks,
        commands::time::update_block,
        commands::time::delete_block,
        commands::time::dismiss_block,
        commands::time::create_block,
        commands::time::passive_attribution,
        commands::time::set_passive_attribution,
        commands::time::worklog_draft,
        commands::time::log_work,
        commands::time::ad_hoc_block,
        commands::time::week_timesheet,
        commands::time::log_all_preview,
        // Appended at the foot of the list rather than beside the other
        // `commands::entity::` lines: the barrel is append-only (§10.8),
        // and #288 was appending to it in the same week.
        commands::entity::notification_kinds,
        commands::entity::set_notification_kinds,
        commands::entity::standup_digest,
        commands::entity::standup_protocol,
        commands::entity::publish_standup_protocol,
        commands::entity::standup_publish_target,
        commands::entity::set_standup_publish_target,
        commands::entity::create_action_item_ticket,
        commands::entity::notify,
        // Appended at the foot of the list, after #288's group: the barrel
        // is append-only (§10.8), and this is M4.0's first group.
        commands::assets::asset_tree,
        commands::assets::get_asset,
        commands::assets::create_asset,
        commands::assets::edit_asset,
        commands::assets::move_asset,
        commands::assets::delete_asset,
        commands::assets::asset_types,
        // #432's routes, appended after those. (#434's `context_assets`
        // stood here until #1578 retired it.)
        commands::assets::get_route,
        commands::assets::create_route,
        commands::assets::edit_route,
        commands::assets::delete_route,
        // (#435's `source_assets` stood here until #1578 retired it.)
        // #439's Import, appended after those for the same reason.
        commands::assets::preview_estate_import,
        commands::assets::apply_estate_import,
        // #443's monitoring settings, appended after those for the same
        // reason: the list is append-only (§10.8) and never re-sorted.
        commands::assets::monitoring_settings,
        commands::assets::set_monitoring_settings,
        // #448's Monitors tab, appended after those for the same reason.
        commands::assets::monitor_roster,
        // #444's open-alert read, appended after those: one read, and the
        // top strip's count is its length.
        commands::assets::open_alerts,
        // #446's ack, appended after that: the one write on this surface
        // that leaves its subject open on purpose.
        commands::assets::ack_alert,
        // Hiding a monitor from the Monitors tab and from the inbox,
        // beside the ack it is the quieter cousin of.
        commands::assets::set_monitor_hidden,
        // #449's *Not monitored* roster, appended after that: the other
        // list the Monitors tab draws, and a list of assets rather than
        // of monitors.
        commands::assets::unmonitored_assets,
        // #496's URL resolver, appended after those for the same
        // reason: it is stream E's read but the list is one list,
        // append-only (§10.8) and never re-sorted.
        commands::entity::resolve_url,
        // #505's *Depends on this* panel, appended after that: an assets
        // read arriving after an entity one, because the list is in merge
        // order and never re-sorted (§10.8).
        commands::assets::depends_on_this,
        // #503's capture window, appended after that for the same reason.
        // Five: two for the shortcut setting, two for the pair the main
        // window records and the capture window reads, and one for the
        // button that brings the note into the main window.
        commands::entity::capture_shortcut,
        commands::entity::set_capture_shortcut,
        commands::entity::record_capture_context,
        commands::entity::capture_context,
        commands::entity::reveal_note,
        // #509's hcloud importer, appended at the foot: the list is
        // append-only (§10.8). The Import commands above are what consume
        // what this answers with.
        commands::assets::produce_estate_file,
        // #601's query-box suggestions, appended at the foot: a read on
        // the search module, and the list is append-only (§10.8).
        commands::search::filter_suggestions,
        // #779's read of an action item's ticket, appended at the foot:
        // the list is append-only (§10.8).
        commands::entity::action_item_ticket,
        // #823's clone, appended at the foot: the list is append-only
        // (§10.8).
        commands::entity::clone_repo,
        // #824's uncommitted diff at a checkout, appended at the foot:
        // the list is append-only (§10.8).
        commands::entity::entity_checkout_diff,
        commands::entity::entity_range_diff,
        // #819's two conversation reads, appended at the foot: the list
        // is append-only (§10.8).
        commands::entity::visit_entity,
        commands::entity::entity_thread,
        // #817's job-reach read and R-7.3's switch, appended at the foot:
        // the list is append-only (§10.8).
        commands::entity::job_reach,
        commands::entity::parent_links,
        commands::entity::set_parent_links,
        // #832's notes and capture setting and the notes export,
        // appended at the foot: the list is append-only (§10.8).
        commands::entity::set_notes_shown,
        commands::entity::export_notes_markdown,
        // #812's ticket views, appended at the foot: the list is
        // append-only (§10.8).
        commands::search::ticket_views,
        commands::search::save_ticket_view,
        commands::search::delete_ticket_view,
        commands::search::hide_saved_view,
        commands::search::open_saved_view,
        commands::search::translate_ticket_view,
        // #848's two Builds reads, appended at the foot: the list is
        // append-only (§10.8).
        commands::entity::pipelines,
        commands::entity::pipeline_runs,
        // #871's Dependencies read, appended at the foot: the list is
        // append-only (§10.8).
        commands::assets::dependencies,
        // #836's proposal evidence, appended at the foot: the list is
        // append-only (§10.8).
        commands::entity::proposal_evidence,
        // #849's pin and #850's *This job* read, appended at the foot:
        // the list is append-only (§10.8).
        commands::entity::set_pipeline_pinned,
        commands::entity::job_pipelines,
        // #851's two pipeline reads, appended at the foot: the list is
        // append-only (§10.8).
        commands::entity::older_pipeline_runs,
        commands::entity::pipeline_settings,
        // #844's *Open in…* applications, appended at the foot: the list
        // is append-only (§10.8).
        commands::entity::checkout_settings,
        commands::entity::set_checkout_applications,
        // #852's Run… presets, appended at the foot: the list is
        // append-only (§10.8).
        commands::entity::run_presets,
        commands::entity::save_run_preset,
        // #842's *Viewed* on a pull request's files, appended at the
        // foot: the list is append-only (§10.8).
        commands::entity::pr_viewed_files,
        commands::entity::set_pr_file_viewed,
        // #873's layer writes and saved views, appended at the foot: the list is
        // append-only (§10.8).
        commands::assets::create_dep_layer,
        commands::assets::rename_dep_layer,
        commands::assets::delete_dep_layer,
        commands::assets::order_dep_layers,
        commands::assets::place_dep_kind,
        commands::assets::dep_views,
        commands::assets::save_dep_view,
        commands::assets::delete_dep_view,
        commands::assets::set_dep_view_defaults,
        // Taking an ack back, appended after those.
        commands::assets::unack_alert,
        // #866's link sets, appended at the foot: the list is append-only
        // (§10.8).
        commands::entity::link_sets,
        commands::entity::link_set,
        commands::entity::save_link_set,
        commands::entity::delete_link_set,
        commands::entity::preview_link_set_rule,
        commands::entity::preview_link_set_pattern,
        commands::entity::hide_link_set_member,
        // #857's build chain read, appended at the foot: the list is
        // append-only (§10.8).
        commands::entity::run_chain,
        // #854 to #856's run page reads and its download, appended at
        // the foot: the list is append-only (§10.8).
        commands::entity::run_log,
        commands::entity::run_tests,
        commands::entity::test_history,
        commands::entity::run_artifacts,
        commands::entity::artifact_preview,
        commands::entity::download_run_file,
        // #867's job link sets read, appended at the foot: the list is
        // append-only (§10.8).
        commands::entity::job_link_sets,
        // #966's facts Code draws beside a row, appended at the foot: the
        // list is append-only (§10.8).
        commands::entity::code_facts,
        // #996's removal of a Run… preset, appended at the foot: the list
        // is append-only (§10.8).
        commands::entity::delete_run_preset,
        // #941's *Move to Confluence…*, appended at the foot: the list
        // is append-only (§10.8).
        commands::entity::move_notes_to_confluence,
        // #870's link-set hint card, appended at the foot: the list is
        // append-only (§10.8).
        commands::entity::link_set_hints,
        // #1202's install of an external adapter from a local manifest,
        // appended at the foot: the list is append-only (§10.8).
        commands::sources::install_adapter,
        // #1209's update check and update and #1210's uninstall, appended
        // at the foot: the list is append-only (§10.8).
        commands::sources::list_installed_adapters,
        commands::sources::check_adapter_updates,
        commands::sources::update_adapter,
        commands::sources::switch_adapter_permission,
        commands::sources::uninstall_adapter,
        // #1384's join of the run in flight for a source's settings page,
        // appended at the foot: the list is append-only (§10.8).
        commands::sources::watch_sync,
        // #1953's read of the tickets filed from an entity that it does
        // not link yet, appended at the foot: the list is append-only
        // (§10.8).
        commands::entity::owed_tickets,
        // #2031's previews an install and an update show before the
        // reader confirms, appended at the foot: the list is append-only
        // (§10.8).
        commands::sources::preview_install_adapter,
        commands::sources::preview_update_adapter,
        // #2040's read of the writes a source's credential cannot make,
        // appended at the foot: the list is append-only (§10.8).
        commands::entity::refused_writes,
        commands::entity::ticket_fields,
        commands::entity::field_options,
        // #2106's *Sync now* for a role view, appended at the foot: the
        // list is append-only (§10.8).
        commands::sources::sync_role,
        // #2107's *Refresh* on an item's detail, appended at the foot.
        commands::sources::refresh_entity,
        // #2262's command renderers, appended at the foot: the list is
        // append-only (§10.8).
        commands::app::user_renderers,
        commands::app::set_user_renderers,
        commands::app::run_renderer,
        commands::app::folder_renderers,
        commands::app::set_folder_renderers,
        commands::app::folder_render_picks,
        commands::app::set_folder_render_pick,
        commands::app::folder_render_compare,
        commands::app::folder_render,
        commands::app::folder_render_stop,
        commands::app::folder_render_leave,
        commands::app::folder_render_output,
        commands::app::folder_render_frame,
        commands::app::folder_render_marks,
        commands::app::folder_render_tree,
        commands::app::folder_render_file,
        commands::app::folder_render_file_bytes,
        commands::app::folder_render_archive_open,
        commands::app::folder_render_open,
        commands::app::folder_render_store,
        commands::app::set_folder_render_store,
        commands::app::clear_folder_render_store,
        // #2263's default renderer per file pattern, appended at the foot.
        commands::app::renderer_defaults,
        commands::app::set_renderer_defaults,
        // #2256's byte read, appended at the foot (§10.8).
        commands::entity::entity_file_bytes,
        // #2264's pipeline over a file's bytes, appended at the foot (§10.8).
        commands::entity::entity_file_piped,
        commands::entity::entity_file_piped_save,
        // #2265's command steps and named pipelines, appended at the foot
        // (§10.8).
        commands::app::command_steps,
        commands::app::set_command_steps,
        commands::app::named_pipelines,
        commands::app::set_named_pipelines,
        commands::app::try_bytes,
        commands::app::try_piped,
        commands::app::try_folder_render,
        // *Run pipelines on diffs* as a setting row (review of spec
        // #2234), appended at the foot (§10.8).
        commands::app::diff_pipelines,
        commands::app::set_diff_pipelines,
        // #2319's commit diff, local-first, appended at the foot (§10.8).
        commands::entity::entity_commit_diff,
        // #2405's attachment bytes and download, appended at the foot (§10.8).
        commands::entity::attachment_bytes,
        commands::entity::download_attachment,
        // #2428's favourites, appended at the foot (§10.8).
        commands::search::favourites,
        commands::search::add_favourite,
        commands::search::remove_favourite,
        // #2429's keys, appended at the foot (§10.8).
        commands::search::keys,
        commands::search::bind_list_key,
        commands::search::bind_action_key,
        // #2417's artifact bytes, appended at the foot (§10.8).
        commands::entity::artifact_bytes,
        // F-327's *Publish again*, appended at the foot: the list is
        // append-only (§10.8).
        commands::entity::publish_standup_protocol_again,
        // The smoothness pass's local reads (PR #2479, ADR-0041),
        // appended at the foot: the list is append-only (§10.8).
        commands::entity::entity_local_tree,
        commands::entity::entity_local_dir,
        commands::entity::entity_local_paths,
        commands::entity::entity_local_file,
        commands::entity::entity_source_range_diff,
        // The compare pass (PR #2479, 2026-11-13): a range's files first, each file's lines as it is reached,
        // and a read the page no longer wants called off.
        commands::entity::entity_range_files,
        commands::entity::entity_range_names,
        commands::entity::entity_range_file,
        commands::entity::entity_range_file_pages,
        commands::entity::entity_source_range_files,
        commands::entity::cancel_read,
        commands::entity::clone_all_plan,
        commands::entity::clone_all,
        commands::entity::clone_all_state,
        // The scale pass's checkouts in one call (PR #2479), appended at
        // the foot: the list is append-only (§10.8).
        commands::entity::entity_checkouts,
        // Smooth scrolling on 120 Hz displays (PR #2479), appended at the
        // foot for the same reason.
        commands::app::smooth_scrolling,
        commands::app::set_smooth_scrolling,
        // The nav's Monitors badge as a count (PR #2479, the monitors-builds
        // pass), appended at the foot for the same reason.
        commands::assets::monitors_down,
        // The instant-open pass (2026-11-12): Docs reads what it draws.
        commands::entity::docs_outline,
        commands::entity::docs_nodes,
        // The query audit (PR #2479, 2026-11-12): what many ids are, in one read.
        commands::entity::entity_briefs,
        commands::entity::card_reads,
        // The query audit: the inbox's two shelves and its count from one run.
        commands::entity::inbox_shelves,
        // The extremes pass (PR #2479, 2026-11-13): an entity's row without its text.
        commands::entity::entity_head,
        // A repository's Builds tab (the repo-builds pass, 2026-11-13): the
        // pipelines that built its commits, appended at the foot (§10.8).
        commands::entity::repo_pipelines,
        commands::entity::repo_branch_pulls,
        // *By repository* on the Builds list: the repositories of the commits
        // its runs built, appended at the foot (§10.8).
        commands::entity::commit_repositories,
        // Settings › Appearance › *Code font* (PR #2479, 2026-11-16): the
        // installed font families, appended at the foot (§10.8).
        commands::app::installed_fonts,
        // Where Docs opens and the spaces it hides (PR #2479, 2026-11-17),
        // appended at the foot (§10.8).
        commands::entity::docs_choices,
        commands::entity::set_docs_home,
        commands::entity::set_docs_space_hidden,
        // Mark builds as read (PR #2479, ux18, `0098`), appended at the foot
        // (§10.8).
        commands::entity::read_runs,
        commands::entity::mark_runs_read,
        commands::entity::mark_runs_unread,
        // The JAR view (PR #2479, ux19), appended at the foot (§10.8).
        commands::entity::archive_open,
        commands::entity::archive_nested,
        commands::entity::archive_entry,
        commands::entity::archive_class,
        commands::entity::archive_decompile,
        commands::entity::archive_download,
        commands::app::java_runtime,
        commands::app::set_java_path,
        // The page filters' ranking (the fuzzy-search pass, 2026-11-19),
        // appended at the foot: the list is append-only (§10.8).
        commands::search::fuzzy_rank,
        commands::search::fuzzy_hold,
        commands::search::fuzzy_rank_held,
        commands::search::fuzzy_drop,
        commands::api::api_send,
        commands::api::api_cancel,
        commands::api::api_answer_body,
        commands::api::api_sent,
        commands::api::api_hold_secret,
        commands::api::api_held,
        commands::api::api_forget_held,
        commands::api::api_servers,
        commands::api::api_set_servers,
        commands::api::api_save_answer,
        commands::api::image_fetch,
        commands::api::image_hosts,
        commands::api::set_image_hosts,
        commands::api::xsd_locations,
        commands::api::xsd_set_locations,
        commands::api::files_declaring,
        commands::api::xsd_fetch,
        commands::api::xsd_downloaded,
        commands::api::xsd_forget,
        commands::api::xsd_save_example,
        commands::api::text_piped,
        commands::api::text_piped_save,
        commands::api::json_query_open,
        commands::api::json_query,
        commands::api::json_query_close,
        commands::api::xml_check,
        commands::api::set_xml_check,
        commands::api::api_open_in,
        commands::api::api_clients_found,
        commands::api::api_scratch_size,
        commands::api::api_scratch_clear,
        // A source's own website inside knobas (ADR-0050), appended at the
        // foot (§10.8).
        commands::site::site_settings,
        commands::site::set_site_open_inside,
        commands::site::site_allow,
        commands::site::site_disallow,
        commands::site::site_suggest,
        commands::site::site_forget,
        commands::site::site_open,
        commands::site::site_show,
        commands::site::site_hide,
        commands::site::site_do,
        commands::site::site_answer,
        commands::site::site_close,
        commands::site::sites,
        commands::site::sites_unsaved,
        commands::site::site_quit,
        commands::site::site_zoom,
        commands::window::window_look_set,
        commands::window::themes_kept,
        commands::window::set_themes_kept,
        commands::site::site_reveal_download,
        commands::site::sites_kept,
        commands::site::set_sites_kept,
        // knobas updates itself (ADR-0052).
        commands::update::update_state,
        commands::update::update_check,
        commands::update::update_set,
        commands::update::update_download,
        commands::update::update_cancel,
        commands::update::update_install,
        commands::update::update_later,
        commands::update::update_notes,
        // A site's saved web sign-in (ADR-0050, ux29), appended at the foot
        // (§10.8).
        commands::site::site_sign_in_save,
        commands::site::site_sign_in_remove,
        commands::site::site_fill,
        // A password source's web interface (ux30), appended at the foot
        // (§10.8).
        commands::site::site_sign_in_own,
        commands::passwords::password_web_link,
        // Commands, run on a press and read in a dialog (ADR-0060), appended
        // at the foot (§10.8).
        commands::oneoff::oneoff_commands,
        commands::oneoff::set_oneoff_commands,
        commands::oneoff::oneoff_run,
        commands::oneoff::oneoff_try,
        commands::oneoff::oneoff_stop,
        commands::oneoff::oneoff_runs,
        commands::oneoff::oneoff_lines,
        commands::oneoff::oneoff_watch,
        commands::oneoff::oneoff_forget,
        commands::oneoff::oneoff_shell_path,
        commands::oneoff::oneoff_save,
        commands::oneoff::oneoff_result,
        commands::oneoff::oneoff_repo_commands,
        commands::oneoff::oneoff_copy_repo_commands,
        // Builds' *Recent* (2026-11-25), appended at the foot: the list is
        // append-only (§10.8).
        commands::entity::recent_runs,
        // External URL handoff, Firefox Native Messaging host, and one-shot
        // *Open in browser* bypass (ADR-0061, #2530), appended at the foot (§10.8).
        commands::app::source_link_handoff,
        commands::app::set_source_link_handoff,
        commands::app::firefox_host_status,
        commands::app::install_firefox_host,
        commands::app::uninstall_firefox_host,
        commands::app::record_browser_bypass,
        // Spec #2514's text search (#2522, ADR-0062) and an API answer through
        // the file pipeline (#2533, ADR-0057), appended at the foot (§10.8).
        commands::entity::entity_text_search,
        commands::api::api_answer_piped,
        commands::api::api_answer_piped_save,
        // What knobas looks at again after a branch moved (ADR-0064 rule 2,
        // #2585), appended at the foot (§10.8).
        commands::sources::looking_again,
        // Opening a run reads it (spec #2566, ADR-0063, `0105`), appended at
        // the foot (§10.8).
        commands::entity::mark_run_opened,
        // The counts by bubble and the instants green counts from (spec
        // #2566, #2568, ADR-0063, `0106`), appended at the foot (§10.8); they
        // replace `unread_failing_builds`.
        commands::entity::run_counts,
        commands::entity::move_seen,
        commands::entity::put_back_seen,
        commands::entity::builds_in_front,
        // The Builds rail without its strips (spec #2566, #2571), appended
        // at the foot (§10.8).
        commands::entity::rail_pipelines,
        // Accept a run the tombstone hold held back (#2702), appended at the
        // foot (§10.8).
        commands::sources::accept_tombstones,
        // The installed adapter pages (spec #2719, #2725), appended at the
        // foot (§10.8).
        commands::sources::installed_pages,
        commands::sources::page_view,
        commands::sources::page_held,
        // The rail of a source's page (spec #2719, #2735), appended at the
        // foot (§10.8).
        commands::sources::page_rail,
        // The reader's pace for a source's page (spec #2719, #2743),
        // appended at the foot (§10.8).
        commands::sources::page_pace,
        commands::sources::set_page_pace,
        // A source's keep times (spec #2719, #2752), appended at the foot
        // (§10.8).
        commands::sources::source_keeps,
        commands::sources::set_source_keep,
        // A parent's and a group's keep times, set on the adapter page (spec
        // #2719, #2753), appended at the foot (§10.8).
        commands::sources::parent_keeps,
        commands::sources::set_parent_keep,
        // The rail of a source's page drawn from the mirror (spec #2719,
        // #2739), appended at the foot (§10.8).
        commands::sources::page_rail_drawn,
        // The rows of a page's table past the mirror (spec #2719, #2747),
        // appended at the foot (§10.8).
        commands::sources::page_older,
        // *Ask before every write*, per source (spec #2719, #2750),
        // appended at the foot (§10.8).
        commands::sources::page_asks_first,
        commands::sources::set_page_asks_first,
        // A page's nav entry hidden or shown (spec #2719, #2727), appended at
        // the foot (§10.8).
        commands::sources::set_page_hidden,
        // A page's nav counts and the switch per source (spec #2719, #2741),
        // appended at the foot (§10.8).
        commands::sources::page_counts,
        commands::sources::counted_on_nav,
        commands::sources::set_counted_on_nav,
        // A watch brings the mirror up to date (spec #2719, #2746), appended
        // at the foot (§10.8).
        commands::sources::page_catch_up,
        // The rows a watch's read left out, read by their keys (spec #2719,
        // #2766), appended at the foot (§10.8).
        commands::sources::page_rows,
    ]
}

/// Stop everything bring-up started, in the one order that does not stall:
/// the running clones, the sync scheduler, the backup task, then the
/// database.
///
/// **The clones first**, and with their folders (#1633): a runner the
/// runtime drops kills git and leaves the half-made folder behind. They need
/// no database, so where they go is only a matter of not being last.
///
/// **The scheduler before the database**: its runs hold connections inside
/// transactions, and closing the pool under them is the stall the M0
/// carry-over describes. The backup task before the pool closes under it, for
/// the same reason: its tick reads `knobas.setting`. Every step is idempotent,
/// so a second call -- whichever of the two exit events arrives second -- is a
/// no-op.
///
/// Blocks: it runs from the event loop's exit handler, which is not async.
/// `tests/it/bring_up.rs` drives it through `shutdown`, its `test-util` door.
fn shutdown_app<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    // Stop the local Firefox Native Messaging bridge and remove its endpoint (ADR-0061).
    link_handoff::shutdown(app);
    // Every site's view first, on the main thread the exit handler runs on
    // (ADR-0050).
    site::shutdown(app);
    // A folder renderer still running dies with everything it started
    // (ADR-0044).
    folder_render::runs::kill_all();
    // A command still running dies with everything it started (ADR-0060).
    oneoff::runs::Runs::global().kill_all();
    // What tries left behind goes with the session (#2562).
    try_on::sweep();
    if let Some(clones) = app.try_state::<std::sync::Arc<checkout::clone::Clones>>() {
        tauri::async_runtime::block_on(checkout::clone::stop_all(&clones));
    }
    // A shown secret is forgotten and a copied one taken back, if the
    // clipboard still holds it (ADR-0056).
    if let Some(passwords) = app.try_state::<passwords::PasswordsState>() {
        passwords.quit();
    }
    // The quit while Builds is in front leaves it (ADR-0063), while the
    // database still answers. Spelled from `crate::`: a line starting
    // `commands::entity::` reads as a command to the handler list's mirror
    // test (`commands::mirror::registered`).
    crate::commands::entity::leave_builds_at_quit(app);
    sources::shutdown(app);
    backup::shutdown(app);
    shutdown_database(app);
}

/// [`shutdown_app`], for a test on a `tauri::test` mock app. **Tests only**:
/// the exit handler is its one production caller, and a second would stop
/// the database while the app still runs on it.
///
/// It blocks on Tauri's runtime, so a `#[tokio::test]` calls it inside
/// `tokio::task::block_in_place`.
#[cfg(feature = "test-util")]
pub fn shutdown<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    shutdown_app(app);
}

/// Bring the database up on its own task, narrating it on `db:state`.
///
/// Every transition is written into the managed [`Lifecycle`] *and* emitted.
/// Both, deliberately: the event is what makes the boot screen move the
/// instant something happens, and the stored state is what `app_status` and
/// `frontend_ready` answer with for a webview that was not listening yet, or
/// that reloaded. A frontend polling `app_status` therefore converges on the
/// truth even if every single event is lost.
///
/// Called once from `setup`, and again by `commands::app::retry_database`
/// after a failure -- which is why it takes a handle rather than closing over
/// `setup`'s.
pub(crate) fn spawn_bring_up<R: tauri::Runtime>(handle: tauri::AppHandle<R>) {
    tauri::async_runtime::spawn(async move {
        let profile = handle.state::<Profile>().inner().clone();
        // The API explorer's scratch folders a person has not opened for 30 days go, off the bring-up (ux31).
        let scratch = api::scratch::root(&profile.dir);
        tauri::async_runtime::spawn_blocking(move || {
            let gone = api::scratch::sweep(&scratch, api::scratch::keep());
            if gone > 0 {
                tracing::info!(gone, "API client scratch folders swept");
            }
        });
        bring_up_app(
            &handle,
            &profile,
            std::env::var(DB_URL_ENV).ok(),
            // The process's registry, which a retry finds already holding
            // every adapter the first attempt loaded (LIFE-1, spec #1619).
            sources::Registry::for_process(),
        )
        .await;
    });
}

/// [`spawn_bring_up`]'s body, for a test on a `tauri::test` mock app.
/// **Tests only**, for the reason [`AppState::over_pool`] is: a production
/// caller would skip `Lifecycle::begin_retry`'s claim and could start two
/// bring-ups at once.
///
/// `db_url` is what `KNOBAS_DB_URL` would say, so a test points bring-up at
/// its scratch database without setting a process-wide variable under every
/// other test in the binary; `registry` is the list the installed adapters
/// load into, the process's in the app, and the one the declarations are
/// written from. The handle must manage the [`Lifecycle`] (whose registry
/// the commands read, so the same one) and `capture::CaptureState`, as
/// `setup` does; the state `sources::start` and `backup::start` manage on
/// success is managed on it here too.
///
/// Answers once the state is `Ready` or `Failed`, which is what
/// [`Lifecycle::get`] then reads.
#[cfg(feature = "test-util")]
pub async fn bring_up<R: tauri::Runtime>(
    handle: &tauri::AppHandle<R>,
    profile: &Profile,
    db_url: Option<String>,
    registry: sources::Registry,
) {
    bring_up_app(handle, profile, db_url, registry).await;
}

/// Open `<dir>/files-1` and compare it with the database (D7); the index
/// stays [`knobas_files::FileIndex::none`] where it cannot be opened.
pub(crate) async fn open_files(lifecycle: &Lifecycle, pool: &sqlx::PgPool, dir: &std::path::Path) {
    let folder = dir.join("files-1");
    let opened = tokio::task::spawn_blocking(move || knobas_files::FileIndex::open(&folder)).await;
    let index = match opened {
        Ok(Ok(index)) => index,
        Ok(Err(error)) => {
            tracing::error!(%error, "the files index could not be opened");
            return;
        }
        Err(error) => {
            tracing::error!(%error, "opening the files index panicked");
            return;
        }
    };
    if let Err(error) = knobas_sync::code_files::reconcile(pool, &index).await {
        tracing::warn!(%error, "the files index could not be compared with the database");
    }
    lifecycle.set_files(index);
}

/// The bring-up itself: start the server, migrate, sweep, start the engines,
/// install the shared state, announce `Ready` -- or `Failed`.
async fn bring_up_app<R: tauri::Runtime>(
    handle: &tauri::AppHandle<R>,
    profile: &Profile,
    db_url: Option<String>,
    registry: sources::Registry,
) {
    let config = profile.db_config(db_url);

    // A true sentence about what is about to take time, and `None` when
    // nothing unusual is: the boot screen shows this verbatim, so a
    // reassuring guess would be a lie in the one place the app is asking
    // for patience.
    // `None` for `KNOBAS_DB_URL`'s server, which needs no PostgreSQL of ours.
    let mut provision = None;
    let detail = if config.existing_url.is_some() {
        tracing::info!("{DB_URL_ENV} is set: using an externally managed postgres");
        Some(format!("connecting to the server {DB_URL_ENV} points at"))
    } else {
        // `Path::exists` off the worker (`tokio::fs` runs under
        // `spawn_blocking`); a dropped bring-up does not cut the stat off.
        let first_run = tokio::fs::metadata(&config.root_dir).await.is_err();
        // Installed, carried by this build, or still to download
        // (`postgres::Provision`): which of them the line below says.
        let needs = postgres::Provision::of(handle).await;
        if first_run {
            tracing::info!(root_dir = %config.root_dir.display(), postgres = ?needs, "first run: provisioning postgres");
        } else {
            tracing::info!(root_dir = %config.root_dir.display(), postgres = ?needs, "starting the embedded postgres");
        }
        let detail = needs.detail(first_run);
        provision = Some(needs);
        detail
    };
    set_db_state(handle, DbState::Starting { detail });

    let lifecycle = handle.state::<Lifecycle>();
    // How far the start got and every connection it tried, for a failure's
    // *Copy details* (ux28).
    let mut report = knobas_db::report::StartReport::default();
    let outcome = async {
        // The PostgreSQL this build carries, unpacked on a machine that has
        // none, so the start below downloads nothing. A failed unpack is not
        // the start's failure: the start then downloads, as a build without
        // the archive does.
        let unpack_failure = match &provision {
            Some(needs) => needs.install().await,
            None => None,
        };
        let db = knobas_db::EmbeddedDb::start_reporting(config, &mut report)
            .await
            .map_err(|error| match &provision {
                Some(needs) if matches!(error, knobas_db::DbError::NotInstalled { .. }) => {
                    postgres::explain(error, needs, unpack_failure.as_deref())
                }
                _ => naming_the_profile(error, profile),
            })?;
        let pool = db.pool().clone();
        let connector = db.connector();
        // Taken now, while the server is the one this bring-up started, and
        // armed at `ready` (#1779). `None` for `KNOBAS_DB_URL`'s server.
        let watch = db.watch();
        // **Held the moment it is up** (#1634): the exit handler stops what the
        // lifecycle holds, so a quit during the migration, the sweeps or the
        // engines' start stops this server too. Bring-up goes on over the pool
        // and the connector, which the handle hands out but does not need.
        lifecycle.hold_server(db);
        let generation = lifecycle.generation();
        set_db_state(handle, DbState::Migrating);
        knobas_db::migrate::run(&pool).await?;
        // The launcher's reads made ready before the first key (the ux30 end
        // gate, `docs/decisions/2026-11-23-the-launcher-is-ready-before-the-first-key.md`):
        // the analyze autovacuum is owed, which would otherwise drop the
        // launcher's kept plans a minute in, then the search copies read
        // into the buffers. Behind the app, on a connection of its own, so
        // it holds none of the pool's five; nothing waits on it.
        let warm_connector = connector.clone();
        tokio::spawn(async move {
            let started = std::time::Instant::now();
            let warmed = match warm_connector.connect().await {
                Ok(mut conn) => {
                    let warmed = knobas_search::warm::warm(&mut conn).await;
                    if let Err(error) = sqlx::Connection::close(conn).await {
                        tracing::debug!(%error, "closing the warm's connection failed");
                    }
                    warmed
                }
                Err(error) => Err(error),
            };
            match warmed {
                Ok(warmed) => tracing::info!(
                    analyzed = ?warmed.analyzed,
                    read = ?warmed.read,
                    left = ?warmed.left,
                    unread = ?warmed.unread,
                    ms = started.elapsed().as_millis(),
                    "the launcher's reads are warm"
                ),
                Err(error) => tracing::warn!(%error, "the launcher's reads could not be warmed"),
            }
        });
        // `migrating` is the schema and nothing else (#1703, ruling D8):
        // every step from here on is `starting`, naming itself, so a slow
        // disk's boot screen says what it is waiting on.
        let step = |detail: &str| {
            set_db_state(
                handle,
                DbState::Starting {
                    detail: Some(detail.to_owned()),
                },
            );
        };
        step("closing any timer left running");
        // **Before anything can read the timer row** (#278): a timer that
        // outlived the last process is closed at the last moment knobas
        // was alive, flagged, and gone before the shell's first
        // `current_timer`. Placed here rather than beside `backup::start`
        // because the order matters and the other two do not: a shell that
        // read a stranded timer would draw a clock that has been running
        // all night, and correcting it a moment later is worse than never
        // showing it.
        //
        // A sweep that fails is logged and bring-up goes on. The database
        // is up, which is the thing the window is waiting for; the row
        // stays and the next launch tries again. Refusing to start over a
        // failed sweep would make a forgotten timer a reason knobas cannot
        // open at all.
        if let Err(error) = time::close_stranded(&pool).await {
            tracing::error!(%error, "the stranded-timer sweep failed");
        }
        step("interrupting start-work steps a quit left running");
        // A start-work step a quit left `running` becomes interrupted
        // (#790), so its ticket's flow can be retried or skipped. Logged,
        // not fatal, like the sweep above.
        match start_work::interrupt_stranded(&pool).await {
            Ok(0) => {}
            Ok(count) => tracing::info!(count, "start-work steps interrupted by a quit"),
            Err(error) => tracing::error!(%error, "the interrupted-step sweep failed"),
        }
        step("storing the adapters' declarations");
        // The adapters' declarations, into the database before the first
        // sync writes an item (#627): the item trigger resolves each row's
        // parents from them, so a sync that ran first would resolve against
        // nothing and be recomputed a moment later. Failure is logged, not
        // fatal -- every search command writes them again on its way in.
        if let Err(error) = commands::search::searcher(&pool, &registry).await {
            tracing::error!(?error, "the adapters' declarations could not be stored");
        }
        // Every name of the mirror into the launcher's picker (the
        // fuzzy-search decisions, 2026-11-19, D3), as a task of its own: it
        // needs none of the fills below, and a search before it lands is
        // answered as before.
        sources::pick_on_sync::reload(lifecycle.picker().clone(), pool.clone());
        // The state words each source's items were seen holding (migration
        // `0096`), counted in the background for a source never counted or
        // counted under other declarations: once after `0096`, and after an
        // adapter changed what it declares. *State colours* waits for this
        // count rather than walking the mirror itself; with nothing stale it
        // is one read of a few rows.
        lifecycle
            .seen_words()
            .request(&pool, sources::state_colours::Owed::Stale);
        // Each ticket's card, stored for the board and the search's words
        // (migration `0075`), filled in the background for the tickets that
        // have none: after `0075` itself, and after the declarations above
        // changed. Until a ticket is filled its reads walk its payload, the
        // same answer; a sync's own writes keep their tickets' cards.
        // After the declarations, which the cards are read under.
        let fill_pool = pool.clone();
        let words_picker = lifecycle.picker().clone();
        tokio::spawn(async move {
            let started = std::time::Instant::now();
            match knobas_core::item_card::fill(&fill_pool).await {
                Ok(batches) => tracing::info!(
                    batches,
                    ms = started.elapsed().as_millis(),
                    "the tickets' cards are filled"
                ),
                Err(error) => tracing::warn!(%error, "the tickets' cards could not all be filled"),
            }
            // Then what a list draws of every item (migration `0081`), the
            // same way and for the same two reasons: after the cards, so the
            // two fills never run at once.
            let started = std::time::Instant::now();
            match knobas_core::item_row::fill(&fill_pool).await {
                Ok(batches) => tracing::info!(
                    batches,
                    ms = started.elapsed().as_millis(),
                    "the lists' rows are filled"
                ),
                Err(error) => tracing::warn!(%error, "the lists' rows could not all be filled"),
            }
            // Then what Builds reads of a run and a commit's sha (migration
            // `0088`), the same way: Builds walks a run's payload until its
            // batch has run.
            let started = std::time::Instant::now();
            match knobas_core::item_run::fill(&fill_pool).await {
                Ok(batches) => tracing::info!(
                    batches,
                    ms = started.elapsed().as_millis(),
                    "the runs' rows are filled"
                ),
                Err(error) => tracing::warn!(%error, "the runs' rows could not all be filled"),
            }
            // Then what the launcher reads of a match beside its vector
            // (migration `0084`), for the rows written before it: last, the
            // longest of the three and the one no page waits on, since the
            // launcher reads the mirror's own rows until every copy is
            // filled, as it always did.
            let started = std::time::Instant::now();
            match knobas_core::item_search::fill(&fill_pool).await {
                Ok(batches) => tracing::info!(
                    batches,
                    ms = started.elapsed().as_millis(),
                    "the search copies are filled"
                ),
                Err(error) => {
                    tracing::warn!(%error, "the search copies could not all be filled");
                }
            }
            // Then the first characters each item is named by and its row
            // under none (migrations `0093` to `0095`), for the items
            // mirrored before them: after the search copies, whose
            // weight-A vectors it reads. The launcher ranks every match as
            // it did before `0093` until the table is marked whole.
            let started = std::time::Instant::now();
            match knobas_core::item_initial::fill(&fill_pool).await {
                Ok(batches) => tracing::info!(
                    batches,
                    ms = started.elapsed().as_millis(),
                    "the names' first characters are filled"
                ),
                Err(error) => {
                    tracing::warn!(%error, "the names' first characters could not all be filled");
                }
            }
            // Then the words the mirror holds (migration `0100`, the
            // fuzzy-search pass), for the items mirrored before it: last,
            // since the launcher corrects no word until the list is whole
            // and nothing else waits on it. Then the picker reads them.
            let started = std::time::Instant::now();
            match knobas_core::word_list::fill(&fill_pool).await {
                Ok(batches) => {
                    tracing::info!(
                        batches,
                        ms = started.elapsed().as_millis(),
                        "the mirror's words are filled"
                    );
                    if batches > 0 {
                        sources::pick_on_sync::reload(words_picker, fill_pool.clone());
                    }
                }
                Err(error) => tracing::warn!(%error, "the mirror's words could not all be filled"),
            }
        });
        // Before `Ready`, and before `AppState` is installed: the sync
        // engine is part of "the database is up" as far as the frontend is
        // concerned, and a window that reacted to `ready` by calling
        // `sync_status` must not race the scheduler into existence.
        //
        // The suggestion pass is built here, once, and goes to the
        // scheduler, which requests a pass after an OK run that wrote to
        // the mirror: two would mean two passes at once (#745, #1485).
        // Nothing else asks for one since `detect_suggestions` retired
        // (#1611).
        let suggestions = suggestion_pass::SuggestionPass::new(
            std::sync::Arc::new(sources::DbConnections(connector.clone())),
            suggestion_pass::PASS_STATEMENT_TIMEOUT,
        );
        step("opening the files index");
        // The files Everything finds a repository by (the everything-search
        // decisions, D6 and D7): opened off the runtime, compared with what
        // the database says it holds, and handed to the launcher and the
        // sync's files pass. A folder that cannot be opened is no reason not
        // to start: the launcher then answers as before.
        open_files(&lifecycle, &pool, &profile.dir).await;
        step("starting the sync engine");
        sources::start(handle, &pool, &connector, profile, registry, suggestions).await?;
        // Beside the sync scheduler, not inside it: a backup is not a
        // source (see `backup`'s module docs).
        step("starting the nightly backup");
        backup::start(handle, &pool, connector, profile);
        step("registering the capture shortcut");
        // The capture shortcut (#503), from the setting. **Here and not in
        // `setup`**: the plugin hands its registration to the main thread
        // and blocks until it answers, so a call from the event loop would
        // be the event loop waiting on itself. This task is not the main
        // thread, and it is the first moment there is a pool to read the
        // setting from. A refusal is recorded rather than fatal -- the
        // settings pane is where it is read, and no shortcut is a reason
        // to run without one, never a reason not to start.
        if let Err(error) = capture::register_stored(
            &pool,
            &handle.state::<capture::CaptureState>(),
            std::sync::Arc::new(capture::Plugin::new(handle.clone())),
        )
        .await
        {
            tracing::error!(%error, "the capture shortcut could not be read");
        }
        // Where generated folders are kept (ADR-0046): the setting, the
        // clones root or the profile, read once there is a pool.
        if let Some(profile) = handle.try_state::<Profile>() {
            folder_render::made::place_store(&pool, &profile.dir).await;
        }
        // Smooth scrolling on 120 Hz displays (macOS): the window is built
        // before there is a pool to read the setting from, so it is set here.
        // A failed read keeps WebKit's 60, which is no reason not to start.
        if frame_rate::offered() {
            match frame_rate::stored(&pool).await {
                Ok(on) => frame_rate::apply(handle, on),
                Err(error) => tracing::debug!(%error, "smooth scrolling could not be read"),
            }
        }
        Ok::<_, Box<dyn std::error::Error + Send + Sync>>((pool, watch, generation))
    }
    .await;

    let message = match outcome {
        Ok((pool, watch, generation)) => {
            lifecycle.install(AppState::over(pool));
            // Installed *before* the state moves to `ready`: a frontend
            // that reacted to `ready` by fetching would otherwise race the
            // pool it was told about.
            set_db_state(handle, DbState::Ready);
            // Local bridge for the Firefox Native Messaging host and any
            // cold-start `knobas://open?url=...` deep links (ADR-0061).
            link_handoff::start_bridge(handle, profile);
            link_handoff::drain_pending(handle);
            if let Some(watch) = watch {
                spawn_watch(handle.clone(), watch, generation);
            }
            spawn_docs_tree(handle.clone());
            return;
        }
        Err(error) => {
            tracing::error!(%error, "the database did not start");
            error.to_string()
        }
    };
    // The screen says so at once, with what this process knows; the facts
    // Windows has about the machine (its build, security products and
    // firewall: one `powershell` child, up to seconds) are added when they
    // arrive, below.
    let version = handle.package_info().version.to_string();
    let profile_name = if profile.demo { "demo" } else { "default" };
    let local = boot_report::MachineFacts::local();
    let details = boot_report::details(&version, profile_name, &message, &report, &local);
    let blocked = boot_report::blocked(&report, &local);
    // **Stopped, never dropped** (#1634, LIFE-6), and before `Failed`, so a
    // Retry starts from a stopped server. Dropping a server this process
    // started runs `pg_ctl stop` synchronously in `PostgreSQL`'s `Drop`,
    // holding a runtime thread for the shutdown checkpoint while the window
    // polls `app_status`. `None` when a quit took it first.
    if let Some(db) = lifecycle.take_server()
        && let Err(error) = db.stop().await
    {
        tracing::error!(%error, "stopping the server of a failed bring-up failed");
    }
    set_db_state(
        handle,
        DbState::Failed {
            message: message.clone(),
            details: Some(details),
            blocked,
            said: (!report.server_said.is_empty()).then(|| report.server_said.clone()),
        },
    );
    let handle = handle.clone();
    tauri::async_runtime::spawn(async move {
        let machine = boot_report::MachineFacts::read().await;
        let details = boot_report::details(&version, profile_name, &message, &report, &machine);
        // The whole text in the log too, for a machine whose log can be read.
        tracing::error!(details = %details, "what the failed start did");
        let lifecycle = handle.state::<Lifecycle>();
        if lifecycle.refine_failure(&message, details) {
            events::emit(&handle, None, events::DB_STATE, lifecycle.get());
        }
    });
}

/// The Docs tree read once in the background after `ready` (the
/// instant-open pass, 2026-11-12, `docs::TreeCache`): at Björn's size it is
/// 600 ms of walking page payloads, which the first open of Docs would
/// otherwise wait for. A moment after `ready`, so the window's own first
/// reads go first; a failure is the next read's to meet.
fn spawn_docs_tree<R: tauri::Runtime>(handle: tauri::AppHandle<R>) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        let lifecycle = handle.state::<Lifecycle>();
        let Ok(pool) = lifecycle.pool() else { return };
        let cache = handle.state::<docs::TreeCache>();
        // By its whole path: a line that starts `commands::entity::` is read as a registered command
        // (`commands::tests::registered`).
        let read =
            crate::commands::entity::docs_outline_inner(&pool, lifecycle.registry(), Some(&cache));
        if let Err(error) = read.await {
            tracing::debug!(%error, "the Docs tree was not read ahead");
        }
    });
}

/// How often a `ready` window looks at its own server (#1779). A read of
/// `postmaster.pid` and one `ps -p`, on a blocking thread, off every
/// command's path.
const WATCH_INTERVAL: std::time::Duration = std::time::Duration::from_secs(5);

/// What the boot screen says when the window's server died after `ready`.
const SERVER_DIED: &str =
    "the database server stopped while knobas was running; Retry starts it again";

/// Watch the server of `generation` until it dies or stops being the one
/// held (#1779).
///
/// Nothing else notices a postmaster that dies after `ready`: the window
/// stayed `ready`, every command failed against a port that no longer
/// answered, and *Retry* is only offered from `failed`. On a death the
/// window moves to `failed`, the server and its ownership lock stay held,
/// and *Retry* restarts it in place ([`spawn_restart`]).
///
/// The watch ends when a quit or a restart replaced the server it was
/// armed for; a restart arms a watch of its own.
fn spawn_watch<R: tauri::Runtime>(
    handle: tauri::AppHandle<R>,
    watch: knobas_db::embedded::ServerWatch,
    generation: u64,
) {
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(WATCH_INTERVAL).await;
            let lifecycle = handle.state::<Lifecycle>();
            if lifecycle.generation() != generation || !lifecycle.holds_server() {
                return;
            }
            let probe = watch.clone();
            let gone = tauri::async_runtime::spawn_blocking(move || probe.is_gone())
                .await
                .unwrap_or(false);
            if !gone {
                continue;
            }
            if lifecycle.server_died(generation, SERVER_DIED.to_owned()) {
                tracing::error!("the embedded postgres stopped under a ready window");
                events::emit(&handle, None, events::DB_STATE, lifecycle.get());
            }
            return;
        }
    });
}

/// Start the window's server again after it died under it (#1779), on its
/// own task: *Retry* from the `failed` that [`spawn_watch`] set.
///
/// The server is started in place, on its port, under the ownership lock the
/// window never let go of, so the pools, the sync engine and the backup task
/// reach it again as they are, and the shared state set aside at the death
/// is put back. Nothing is migrated or started anew: none of it stopped.
pub(crate) fn spawn_restart<R: tauri::Runtime>(handle: tauri::AppHandle<R>) {
    tauri::async_runtime::spawn(async move {
        restart_server(&handle).await;
    });
}

async fn restart_server<R: tauri::Runtime>(handle: &tauri::AppHandle<R>) {
    let lifecycle = handle.state::<Lifecycle>();
    // Held to the end, so a quit meanwhile waits and then stops what this
    // started; see `shutdown_database`.
    let _gate = lifecycle.restart_gate().lock().await;
    let Some(mut db) = lifecycle.take_server() else {
        // A quit took it first.
        return;
    };
    set_db_state(
        handle,
        DbState::Starting {
            detail: Some("restarting the database server".to_owned()),
        },
    );
    let restarted = db.restart().await;
    let watch = db.watch();
    lifecycle.hold_server(db);
    match restarted {
        Ok(()) => {
            lifecycle.resume();
            set_db_state(handle, DbState::Ready);
            link_handoff::drain_pending(handle);
            if let Some(watch) = watch {
                spawn_watch(handle.clone(), watch, lifecycle.generation());
            }
        }
        Err(error) => {
            tracing::error!(%error, "the embedded postgres did not start again");
            set_db_state(
                handle,
                DbState::failed(format!(
                    "the database server stopped while knobas was running and did not start \
                     again: {error}"
                )),
            );
        }
    }
}

/// A start refused because the data directory is in use, prefixed with the
/// profile it was refused on; any other error as it is.
///
/// Ruling B2 (spec #1619): a second window on a live owner is refused with a
/// message naming the owner and the profile. `knobas-db` names the owner's
/// pid and the data directory; only the app knows which profile that is, and
/// a second `--demo` launch, which the single-instance guard lets through
/// (ruling B6), says *demo* here.
fn naming_the_profile(
    error: knobas_db::DbError,
    profile: &Profile,
) -> Box<dyn std::error::Error + Send + Sync> {
    if matches!(error, knobas_db::DbError::AlreadyRunning { .. }) {
        let name = if profile.demo { "demo" } else { "default" };
        format!("{name} profile: {error}").into()
    } else {
        error.into()
    }
}

/// Record a transition and tell the frontend about it.
///
/// An emit that nobody is listening to is not a failure -- during `setup`
/// there is no webview at all, and gotcha 9 is exactly that. It is logged and
/// dropped; the stored state is the durable half.
fn set_db_state<R: tauri::Runtime>(handle: &tauri::AppHandle<R>, state: DbState) {
    tracing::info!(?state, "database lifecycle");
    handle.state::<Lifecycle>().set(state.clone());
    events::emit(handle, None, events::DB_STATE, state);
}

/// Stop the embedded server, once.
///
/// Best-effort by design: the process is on its way out, and failing loudly
/// here would only replace a clean exit with a panic in an exit handler.
///
/// This runs only on an exit knobas is told about. A `SIGTERM`, `SIGINT` or
/// `SIGHUP` is told about since the ux30 end gate: `stop_signals` turns it
/// into the event loop's exit. The display's end on Linux (a logout), a
/// `SIGKILL`, a crash or a second signal during the quit still delivers no
/// `RunEvent`, or ends the process in the middle of this; the server's
/// supervisor (`knobas_db::supervisor`, 2026-11-24) stops it then. Only a
/// server whose supervisor died too outlives the process, and the next start
/// finds it alive and adopts it (see `knobas_db::EmbeddedDb::start`), reusing
/// it as a warm start.
///
/// **Adoption is no longer a one-way door.** M0's adopted handle owned nothing,
/// so no clean quit ever stopped that server and every later run adopted it in
/// turn. An adopter now takes the ownership lock, so the next clean quit stops
/// the server for good. A server a *live* sibling owns is never adopted: that
/// start is refused (ruling B2), so the only handle that stops nothing is one
/// over `KNOBAS_DB_URL`.
///
/// `db.stop()` closes the pool first, and that close is **bounded**: a quit
/// during a long query no longer waits it out. The sync runs are stopped before
/// this is reached at all -- `sources::shutdown` cancels them, which is what
/// keeps Cmd-Q during a thirty-second remote call from being a thirty-second
/// hang.
fn shutdown_database<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    let Some(lifecycle) = app.try_state::<Lifecycle>() else {
        // `setup` never ran; nothing was started.
        return;
    };
    // Whatever stage bring-up reached (#1634): the lifecycle holds the
    // server from the moment it is up, so a quit during the migration stops
    // it too, and the bring-up that was using it fails on the closed pool.
    // `None` before the server is up -- a quit during a first run's unpack
    // or download leaves no PostgreSQL installed, and the next start installs
    // it again, the same as any other interrupted first run -- and after a
    // failed bring-up,
    // which stopped its own.
    // After a restart in flight (#1779), which holds this gate to its end.
    let server = tauri::async_runtime::block_on(async {
        let _gate = lifecycle.restart_gate().lock().await;
        lifecycle.take_server()
    });
    if let Some(db) = server {
        tracing::info!("stopping the embedded postgres");
        if let Err(error) = tauri::async_runtime::block_on(db.stop()) {
            tracing::error!(%error, "stopping the embedded postgres failed");
        }
    }
}

/// Start everything that does not need the window: the log file, the
/// profile, the state commands ask before the database is up, and the
/// database's bring-up on its own task.
fn start_app(app: &tauri::App, demo: bool, log_sink: &logging::Sink) -> tauri::Result<()> {
    // Both managed synchronously, before anything can call in, and
    // both for the same reason: they are what a command asks when the
    // database is *not* up yet. `Lifecycle` is the shared state's
    // only door (see `commands::app::Lifecycle`), so managing it here
    // rather than after bring-up is what makes `not_ready` reachable
    // instead of Tauri's bare "state not managed".
    let handle = app.handle().clone();
    start_file_log(&handle, log_sink);
    // A `SIGTERM`, `SIGINT` or `SIGHUP` is a quit (`stop_signals`): the
    // event loop's exit, so the exit handler stops the database.
    let quitting = handle.clone();
    if let Err(error) = stop_signals::listen(move |_| quitting.exit(0)) {
        tracing::warn!(%error, "no stop-signal handler: a signal leaves the database running");
    }
    let app_data_dir = handle.path().app_data_dir()?;
    let profile = Profile::new(demo, &app_data_dir);
    tracing::info!(demo = profile.demo, dir = %profile.dir.display(), "profile");
    // The desktop notification sender (#339) over the real backend, sending
    // Windows toasts under the bundle identifier, registered with knobas's
    // name and icon first (#2529). A failed registration costs the toasts of
    // a run without a Start menu shortcut, not the start.
    let identifier = handle.config().identifier.clone();
    #[cfg(windows)]
    {
        let name = handle.config().product_name.as_deref().unwrap_or("knobas");
        if let Err(error) = notify::platform::register_aumid(&identifier, name, &app_data_dir) {
            tracing::warn!(%error, "the notification identity is not registered");
        }
    }
    let backend: std::sync::Arc<dyn notify::Backend> =
        std::sync::Arc::new(notify::platform::Desktop::new(&identifier));
    manage_app_state(&handle, profile, backend);
    // The updater needs no database: its settings are a file, so the start
    // screen can offer an update when PostgreSQL will not start (ADR-0052).
    update::start(&handle, demo);

    // And the database comes up on its own task. M0 blocked here,
    // which froze the event loop for the length of a first run -- then
    // a PostgreSQL download plus an `initdb`, tens of seconds -- so the
    // window had to be created hidden to avoid showing a white frame
    // that never repaints. It now appears immediately and renders the
    // boot screen, which is the M0 carry-over this discharges: the app
    // says what it is doing instead of not existing yet.
    //
    // Nothing is emitted from here (gotcha 9): the webview is not
    // listening yet. `spawn_bring_up` emits as it goes and
    // `frontend_ready` replays the current state to whoever missed it.
    spawn_bring_up(handle);
    Ok(())
}

/// Run `start`, then `open` (the main window): the database's bring-up goes
/// first so it runs beside the window's making, not after it (the ux12
/// Windows pass, 2026-11-15). Nothing bring-up does needs the window: it
/// emits as it goes and `frontend_ready` replays the state to a page that
/// missed it (gotcha 9).
fn start_before_the_window<E>(
    start: impl FnOnce() -> Result<(), E>,
    open: impl FnOnce() -> Result<(), E>,
) -> Result<(), E> {
    start()?;
    open()
}

/// Start writing the log file (#747) and say what is running.
///
/// A directory that cannot be opened leaves stderr logging as it was.
fn start_file_log(handle: &tauri::AppHandle, sink: &logging::Sink) {
    match handle.path().app_log_dir() {
        Ok(dir) => match sink.attach(&dir, logging::MAX_BYTES, logging::KEEP_FILES) {
            Ok(()) => tracing::info!(
                version = env!("CARGO_PKG_VERSION"),
                build = if cfg!(debug_assertions) { "debug" } else { "release" },
                os = std::env::consts::OS,
                log_dir = %dir.display(),
                data_dir = ?handle.path().app_data_dir().ok(),
                "knobas starting"
            ),
            Err(error) => {
                tracing::error!(%error, dir = %dir.display(), "the log file could not be opened")
            }
        },
        Err(error) => tracing::error!(%error, "no log directory on this platform"),
    }
}

/// Route panics through `tracing` as well as the default handler.
///
/// The whole of startup happens before there is a window, so a failure there --
/// a database that will not start, a corrupt data directory -- can only be
/// reported by the process dying. The default hook writes to stderr, which is
/// exactly nothing in a release build launched from Finder or, on Windows,
/// launched at all. Sending it through the subscriber too means it lands
/// wherever the logs land, and keeps the default hook's backtrace.
fn install_panic_hook() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        tracing::error!("{info}");
        default(info);
    }));
}

#[cfg(test)]
mod tests {
    /// The database's bring-up is started before the main window is made,
    /// and a start that fails makes no window (the ux12 Windows pass: the
    /// window took 0.3 to 0.75 s on Windows, and bring-up waited for it).
    #[test]
    fn the_database_starts_before_the_window_is_made() {
        let order = std::cell::RefCell::new(Vec::new());
        super::start_before_the_window::<()>(
            || {
                order.borrow_mut().push("bring-up");
                Ok(())
            },
            || {
                order.borrow_mut().push("window");
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(*order.borrow(), ["bring-up", "window"]);

        let made = std::cell::Cell::new(false);
        let failed = super::start_before_the_window(
            || Err("no profile"),
            || {
                made.set(true);
                Ok(())
            },
        );
        assert_eq!(failed, Err("no profile"));
        assert!(!made.get());
    }

    /// The policy every module worker would need if Tauri sent it the CSP
    /// (#2312). `highlight.worker.ts` imports the chosen highlighter (ADR-0051):
    /// Pierre Highlights compiles WASM (`'wasm-unsafe-eval'`), while TanStack
    /// Highlight and Shiki, on its JavaScript regex engine, need neither eval.
    /// Graphviz (`diagram.worker.ts`) needs `'unsafe-eval'`; pdf.js's worker
    /// compiles WASM and fetches its decoders, fonts, CMaps and ICC profile
    /// from `/pdfjs/` (#2313). D2 left the workers for a frame of its own,
    /// under a policy the backend sends itself (#2381, `renderers::ENGINE_CSP`).
    const WORKER_POLICY: &str =
        "script-src 'self' 'wasm-unsafe-eval' 'unsafe-eval' blob:; connect-src 'self'";

    /// Tauri sends `app.security.csp` with `.html` assets only, so every
    /// module worker runs under no CSP at all, and Pierre Highlights,
    /// Graphviz and pdf.js depend on that (#2312). Pinned through Tauri's own asset
    /// resolver, the `get_asset` the `tauri://` protocol answers with, so a
    /// `tauri` upgrade that starts sending the policy with scripts fails here
    /// rather than as a broken diagram in a release build.
    #[test]
    fn tauri_sends_the_csp_with_html_assets_only() {
        use std::borrow::Cow;
        use tauri::utils::assets::{AssetKey, AssetsIter, CspHash};

        const WORKERS: [&str; 3] = [
            "assets/highlight.worker-Bq3x9.js",
            "assets/diagram.worker-Cr4y0.js",
            "assets/pdf.worker.min-Ds5z1.mjs",
        ];

        struct Dist;
        impl<R: tauri::Runtime> tauri::Assets<R> for Dist {
            fn get(&self, key: &AssetKey) -> Option<Cow<'_, [u8]>> {
                // Tauri roots every key: `/index.html`.
                let path = key.as_ref().trim_start_matches('/');
                let body: &[u8] = match path {
                    "index.html" => b"<!doctype html><html><head></head><body></body></html>",
                    _ if WORKERS.contains(&path) => b"self.onmessage = () => {};",
                    _ => return None,
                };
                Some(Cow::Borrowed(body))
            }
            fn iter(&self) -> Box<AssetsIter<'_>> {
                Box::new(std::iter::empty())
            }
            fn csp_hashes(&self, _: &AssetKey) -> Box<dyn Iterator<Item = CspHash<'_>> + '_> {
                Box::new(std::iter::empty())
            }
        }

        let config: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).expect("tauri.conf.json");
        let csp = serde_json::from_value(config["app"]["security"]["csp"].clone())
            .expect("app.security.csp is a CSP");
        let mut context = tauri::test::mock_context(Dist);
        context.config_mut().app.security.csp = Some(csp);
        let app = tauri::test::mock_builder()
            .build(context)
            .expect("mock app");
        let resolver = app.asset_resolver();

        // Not vacuous: the document does get the policy.
        let document = resolver.get("index.html".into()).expect("index.html");
        assert!(
            document
                .csp_header()
                .is_some_and(|csp| csp.contains("default-src 'self'")),
            "the document lost its CSP: {:?}",
            document.csp_header()
        );
        // A header, not a `<meta>`, so `frame-ancestors` holds: no frame loads
        // the app's own document, not even a URL embed that navigates itself to
        // the app's origin (#2461).
        assert!(
            document
                .csp_header()
                .is_some_and(|csp| csp.contains("frame-ancestors 'none'")),
            "the document's policy lets a frame load it: {:?}",
            document.csp_header()
        );

        for worker in WORKERS {
            let asset = resolver.get(worker.into()).expect(worker);
            assert_eq!(
                asset.bytes(),
                b"self.onmessage = () => {};",
                "{worker} fell back to another asset"
            );
            assert_eq!(
                asset.csp_header(),
                None,
                "Tauri now sends the CSP with {worker}, so every module worker runs \
                 under the document's policy and Pierre Highlights, Graphviz and \
                 pdf.js's decoders break in a release build (#2312). The workers need \
                 `{WORKER_POLICY}`: widen `app.security.csp` in tauri.conf.json, or \
                 give the workers a policy of their own through \
                 `web_resource_request_handler`."
            );
        }
    }

    /// The window `tauri.conf.json` declares is visible from the start, and
    /// `run` no longer shows it by hand.
    ///
    /// M0 asserted the opposite, and was right to: bring-up blocked the event
    /// loop, so a visible window meant an empty white frame that did not
    /// repaint for the length of a first run. Bring-up is asynchronous now and
    /// the frontend renders a boot screen, so hiding the window would hide the
    /// very thing that says what is taking so long. A test still asserting the
    /// old behaviour would be worse than none.
    ///
    /// The two halves live in different files and neither compiles against the
    /// other, which is why the config is read back here.
    #[test]
    fn the_main_window_is_declared_visible_and_run_does_not_show_it() {
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).expect("tauri.conf.json");
        let windows = config["app"]["windows"]
            .as_array()
            .expect("app.windows is an array");

        assert_eq!(windows.len(), 1, "knobas has exactly one window");
        assert_eq!(windows[0]["label"], "main");
        assert_eq!(
            windows[0]["visible"], true,
            "the window must appear before the database does -- that is what \
             the boot screen is for"
        );

        // The other half: a `show()` left behind would be harmless today and
        // wrong the moment the window is ever deliberately hidden. Spelled in
        // pieces so this assertion does not match itself.
        let source = include_str!("lib.rs");
        let getter = concat!("get_webview", "_window");
        assert!(
            !source.contains(getter),
            "run() still reaches for the window; showing it is the config's job now"
        );
    }

    /// The event names are one list in two languages. A rename on one side is
    /// a listener that silently never fires -- the failure mode this test
    /// exists to make loud. Read off the code lines of `EVENTS` alone, so a
    /// doc comment quoting a name is no entry (#1984), and compared whole, so
    /// an entry on one side only fails too.
    #[test]
    fn the_event_names_match_their_typescript_mirror() {
        let mirror = include_str!("../../../app/src/lib/ipc/index.ts");
        let at = mirror
            .find("export const EVENTS = {")
            .expect("index.ts declares EVENTS");
        let block = &mirror[at..at + mirror[at..].find("} as const;").expect("EVENTS closes")];
        let mut declared: Vec<&str> = block
            .lines()
            .map(str::trim)
            .filter(|line| !line.starts_with('/') && !line.starts_with('*'))
            .filter_map(|line| line.split_once(": \"")?.1.split_once('"'))
            .map(|(name, _)| name)
            .collect();
        let mut names = [
            super::events::DB_STATE,
            super::events::SYNC_STATE,
            super::events::SOURCE_HEALTH,
            super::events::ACTIVITY_NEW,
            super::events::CONTEXTS_CHANGED,
            super::events::NOTIFICATION_CLICKED,
            super::events::CAPTURE_OPEN_NOTE,
            super::events::CLONE_PROGRESS,
            super::events::ITEM_REFRESHED,
            super::events::VIEW_FRESH,
            super::events::CHECKOUT_FETCHED,
            super::events::CLONE_ALL,
            super::events::FOLDER_RENDER,
            super::events::ONEOFF_MOVED,
            super::events::CODE_FILES,
            super::events::SITE_STATUS,
            super::events::SITE_KEY,
            super::events::SITE_ROUTED,
            super::events::SITE_DOWNLOAD,
            super::events::SITE_CLOSED,
            super::events::SITE_QUIT,
            super::events::UPDATE_STATE,
            super::events::CLIPBOARD_STATE,
            super::events::LINK_HANDOFF_OPEN,
            super::events::LOOKING_AGAIN,
            super::events::WRITE_UNREAD,
        ];
        names.sort_unstable();
        declared.sort_unstable();
        assert_eq!(declared, names, "app/src/lib/ipc/index.ts's EVENTS");
    }

    /// Every emit hops to the main thread through `events::emit`, because one
    /// that does not can freeze the window for good (see that function). Tauri
    /// cannot emit without its emitter trait in scope, so naming the trait is
    /// the necessary condition: exactly one file may, exactly once.
    ///
    /// The count of one is also the scan's own witness -- a walk that read
    /// nothing would find zero, and fail.
    #[test]
    fn only_events_emit_names_the_emitter() {
        // Spelled in two halves so this test is not itself a hit.
        let needle = concat!("Emit", "ter");
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut stack = vec![src.clone()];
        let mut hits = Vec::new();
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(&dir).expect("src is readable") {
                let path = entry.expect("a directory entry").path();
                if path.is_dir() {
                    stack.push(path);
                } else if path.extension().is_some_and(|ext| ext == "rs") {
                    let text = std::fs::read_to_string(&path).expect("a source file");
                    for (n, line) in text.lines().enumerate() {
                        if line.contains(needle) {
                            let file = path.strip_prefix(&src).expect("under src");
                            hits.push(format!("{}:{}", file.display(), n + 1));
                        }
                    }
                }
            }
        }
        assert_eq!(
            hits.len(),
            1,
            "emit through crate::events::emit only: {hits:?}"
        );
        assert!(hits[0].starts_with("lib.rs:"), "{hits:?}");
    }

    /// A channel's send is the same synchronous script as an emit (#747), so
    /// it too goes from the main thread: `sources::progress::ChannelSink`
    /// hands it there. The one channel type is the progress one, made in
    /// `commands/sources.rs` and wrapped in `sources/progress.rs`, and a
    /// command's run's (ADR-0060), wrapped in `commands/oneoff.rs` the same
    /// way; a channel anywhere else would send from whatever thread holds it
    /// (the final suite's quit that never ended, 2026-11-22).
    #[test]
    fn only_the_progress_sink_holds_a_channel() {
        // Spelled in two halves so this test is not itself a hit.
        let needle = concat!("Chan", "nel<");
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut stack = vec![src.clone()];
        let mut files = std::collections::BTreeSet::new();
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(&dir).expect("src is readable") {
                let path = entry.expect("a directory entry").path();
                if path.is_dir() {
                    stack.push(path);
                } else if path.extension().is_some_and(|ext| ext == "rs") {
                    let text = std::fs::read_to_string(&path).expect("a source file");
                    if text.contains(needle) {
                        let file = path.strip_prefix(&src).expect("under src");
                        files.insert(file.to_string_lossy().replace('\\', "/"));
                    }
                }
            }
        }
        assert_eq!(
            files.into_iter().collect::<Vec<_>>(),
            vec![
                "commands/oneoff.rs".to_owned(),
                "commands/sources.rs".to_owned(),
                "sources/progress.rs".to_owned()
            ],
            "a channel sends from the main thread only: through sources::progress::ChannelSink"
        );
    }
}
