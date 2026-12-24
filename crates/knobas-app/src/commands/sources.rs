//! Sources, secrets, sync and diagnostics -- stream F (interfaces §2.2, §2.3).
//! Mirrored in `app/src/lib/ipc/sources.ts`.
//!
//! Every body is three lines because every decision lives in `crate::sources`,
//! which has its own tests -- a `#[tauri::command]` cannot be called from one.
//!
//! # Two states, both fetched rather than declared
//!
//! Carry-over §10.6(a): a `#[tauri::command]` resolves *every* argument before
//! its body runs, and neither `AppState` nor `SourcesState` exists until
//! PostgreSQL is up. A command declaring either is rejected by Tauri itself
//! during bring-up with the bare string `"state not managed"` -- no code, and
//! `IpcErrorCode::NotReady` unreachable despite existing for exactly this. So:
//! `State<'_, Lifecycle>` (managed at build time) for the pool, and
//! `crate::sources::state(&app)` for the scheduler and the registry. Both
//! rules are pinned by tests at the bottom of this file and in `commands/mod.rs`.
//!
//! **No command reads a secret back.** There is no function here that could,
//! and `sources_crud::nothing_in_the_ipc_surface_reads_a_secret_back` scans
//! this file to keep it that way.

use knobas_sync::scheduler::Purge;
use tauri::State;

use crate::sources::{
    ConnectionReport, NewSource, SecretInput, SourceDraft, SourcePatch, SourceSummary, crud, to_ipc,
};
use crate::{IpcError, Lifecycle};

/// Register the demo source if absent, then sync it in full.
///
/// Safe to call repeatedly: see [`crate::sources::demo::demo_load_inner`],
/// which owns the behaviour and the test for it.
///
/// Refused outside the demo profile (ruling P13): the Tidewater fixture is
/// invented work, and a corpus that mixes it with real work is one nobody can
/// search again. The refusal comes before the first query, so
/// the wrong profile writes nothing at all.
///
/// Ends with a `sync:state` for the mock source (#240), the way every other
/// run's ending does: the app handle is what the emit needs, Tauri injects it,
/// and the wire call is unchanged.
#[tauri::command]
pub async fn demo_load<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    lifecycle: State<'_, Lifecycle>,
    profile: State<'_, crate::Profile>,
) -> Result<knobas_sync::SyncReport, IpcError> {
    // Before the pool is even asked for: the wrong profile must write nothing
    // at all, and "refused" must not be confusable with "the database was
    // busy". `tests/it/ipc.rs` pins that ordering against an unreachable pool.
    if !profile.allows_demo_data() {
        return Err(IpcError::invalid(format!(
            "demo data belongs to the demo profile -- start knobas with {} (or `just demo`)",
            crate::DEMO_FLAG
        )));
    }
    let pool = lifecycle.pool()?;
    let events = crate::sources::events::TauriEvents::new(app.clone());
    let report = crate::sources::demo::demo_load_announced(&pool, &events).await?;
    // The load syncs through the bare `run_once`, outside the scheduler, so
    // the analyze pass a scheduled run asks for is asked for here (#778).
    if let Ok(state) = crate::sources::state(&app) {
        state.scheduler.analyzer().request();
    }
    Ok(report)
}

// -- §2.2: sources, secrets, credential health --------------------------------

/// One descriptor template per adapter kind the lifecycle's registry holds
/// (`id == adapter_kind`): the compiled-in table and the installed external
/// adapters.
///
/// Touches neither the database nor the keychain: the Add-source form is
/// generated from `config_schema` + `auth_methods`, and the launcher reads kind
/// metadata, without instantiating anything. It therefore answers before
/// bring-up, which is the point -- the form must be drawable on a cold start.
/// The registry comes from [`Lifecycle`](crate::Lifecycle), managed at the
/// start of `setup` before anything can call in, so taking it as state
/// widens nothing.
#[tauri::command]
pub fn list_adapters(lifecycle: State<'_, Lifecycle>) -> Vec<knobas_source::SourceDescriptor> {
    lifecycle.registry().descriptors()
}

// -- State colours (spec #2463) ------------------------------------------------

/// *State colours*: per kind a configured source declares a state for, each
/// offered word with its declared tone, the reader's override and the tone it
/// draws (`crate::sources::state_colours::read`). The editor and the legend
/// read this.
///
/// # Errors
///
/// [`IpcErrorCode::NotReady`](crate::IpcErrorCode::NotReady) before bring-up,
/// `internal` if a read fails.
#[tauri::command]
pub async fn state_colours(
    lifecycle: State<'_, Lifecycle>,
) -> Result<Vec<crate::sources::state_colours::KindStateColours>, IpcError> {
    let pool = lifecycle.pool()?;
    crate::sources::state_colours::read(&pool, lifecycle.registry(), lifecycle.seen_words()).await
}

/// Set one word's tone override: `kind`'s `word` draws `tone`, or no colour
/// for `"none"`. Every surface that draws the state reads it on its next
/// read; the command announces the change on `activity:new`, which the open
/// surfaces re-read on, and answers what [`state_colours`] now reads.
///
/// # Errors
///
/// `invalid` for a blank kind or word,
/// [`IpcErrorCode::NotReady`](crate::IpcErrorCode::NotReady) before bring-up,
/// `internal` if a write fails.
#[tauri::command]
pub async fn set_tone_override<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    lifecycle: State<'_, Lifecycle>,
    kind: String,
    word: String,
    tone: knobas_core::state_colours::ToneChoice,
) -> Result<Vec<crate::sources::state_colours::KindStateColours>, IpcError> {
    let pool = lifecycle.pool()?;
    let line = crate::sources::state_colours::set(&pool, &kind, &word, tone).await?;
    crate::events::emit(&app, None, crate::events::ACTIVITY_NEW, &line);
    crate::sources::state_colours::read(&pool, lifecycle.registry(), lifecycle.seen_words()).await
}

/// Clear tone overrides: `kind`'s override for `word`, or every override of
/// `kind` when `word` is null (*Reset all*). Announced on `activity:new` as
/// [`set_tone_override`] is; a clear that forgot nothing announces nothing.
/// Answers what [`state_colours`] now reads.
///
/// # Errors
///
/// As [`set_tone_override`].
#[tauri::command]
pub async fn clear_tone_overrides<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    lifecycle: State<'_, Lifecycle>,
    kind: String,
    word: Option<String>,
) -> Result<Vec<crate::sources::state_colours::KindStateColours>, IpcError> {
    let pool = lifecycle.pool()?;
    if let Some(line) = crate::sources::state_colours::clear(&pool, &kind, word.as_deref()).await? {
        crate::events::emit(&app, None, crate::events::ACTIVITY_NEW, &line);
    }
    crate::sources::state_colours::read(&pool, lifecycle.registry(), lifecycle.seen_words()).await
}

/// The install flow's paths over the sources state's registry (#1323).
fn installs(
    state: &crate::sources::SourcesState,
    profile_dir: &std::path::Path,
) -> Result<crate::sources::installed::Installs, IpcError> {
    let registry = state.installable().ok_or_else(not_installable)?;
    Ok(crate::sources::installed::Installs::for_profile(
        registry,
        profile_dir,
    ))
}

fn not_installable() -> IpcError {
    IpcError::internal("the registry in use does not take installed adapters")
}

/// Install an external adapter from a local `knobas-adapter.json` (#1202,
/// ADR-0028): every static check, then the artifact stored under its hash,
/// the install recorded, and the adapter in `list_adapters` from then on.
/// A refusal is `invalid` with the check's reason; a kind already taken is
/// `conflict`. `sha256` is the `confirm_sha256` `preview_install_adapter`
/// answered (#2031): over the artifact, the hosts, the limits and the
/// permissions the reader was shown. A release it does not match is
/// `invalid` and installs nothing. `declined` are the ids of the optional
/// permissions the reader switched off (#2660), none when absent (an older
/// caller); naming a required one is `invalid`.
#[tauri::command]
pub async fn install_adapter<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    profile: State<'_, crate::Profile>,
    manifest: String,
    sha256: String,
    declined: Option<Vec<String>>,
) -> Result<crate::sources::install::InstalledAdapter, IpcError> {
    let state = crate::sources::state(&app)?;
    let registry = state.installable().ok_or_else(not_installable)?;
    let installed = crate::sources::install::install_for_profile(
        &state.pool,
        &registry,
        &profile.dir,
        &manifest,
        &sha256,
        &declined.unwrap_or_default(),
    )
    .await
    .map_err(|error| error.to_ipc())?;
    crate::sources::spawn_adapters_changed(&state.pool, &registry);
    Ok(installed)
}

/// What `install_adapter` would install from `manifest` (#2031): every check
/// it runs, and nothing written. Refuses as `install_adapter` refuses.
#[tauri::command]
pub async fn preview_install_adapter<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    manifest: String,
) -> Result<crate::sources::install::AdapterPreview, IpcError> {
    let state = crate::sources::state(&app)?;
    let registry = state.installable().ok_or_else(not_installable)?;
    crate::sources::install::preview_install(
        &registry,
        &crate::sources::remote::Endpoints::default(),
        &manifest,
    )
    .await
    .map_err(|error| error.to_ipc())
}

/// Every installed external adapter (#1209, #1210): its pin, its sources,
/// why it was refused at load or restore, and the last update check.
#[tauri::command]
pub async fn list_installed_adapters<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    profile: State<'_, crate::Profile>,
) -> Result<Vec<crate::sources::installed::AdapterStatus>, IpcError> {
    let state = crate::sources::state(&app)?;
    let installs = installs(&state, &profile.dir)?;
    crate::sources::installed::list(&state.pool, &installs.registry)
        .await
        .map_err(IpcError::internal)
}

/// Every installed adapter page (spec #2719, #2725), each with the enabled
/// sources that fill its custom role ([`crud::installed_pages`]): what the
/// nav draws an entry for, and Settings lists. A read; changes nothing.
#[tauri::command]
pub async fn installed_pages<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
) -> Result<Vec<crate::sources::InstalledPage>, IpcError> {
    let state = crate::sources::state(&app)?;
    crud::installed_pages(&state.pool, state.registry.as_ref())
        .await
        .map_err(IpcError::internal)
}

/// The view of `address` on source `source_id`'s adapter page (spec #2719,
/// #2726, [`crud::page_view`]): one source's answer, read live. `None` is no
/// page.
///
/// # Errors
///
/// `not_found` for a source id no source is configured under;
/// `unauthorized` / `unreachable` / `internal` as the adapter's own failure
/// maps, which the page draws under its crumbs;
/// [`IpcErrorCode::NotReady`](crate::IpcErrorCode::NotReady) before bring-up.
///
/// `behind` (optional, additive; #2744, ADR-0067): the watch's tick, which
/// nobody waits on. Its requests go in the background lane
/// (`knobas_http::behind`), standing aside for a person's reads of the same
/// server; the first read of an address and a pressed read are a person's.
/// The cap of four in flight per source is kept by the page that issues the
/// reads, so the HTTP crate is unchanged.
///
/// `read` (optional, additive; #3057): the name the page sent the read
/// under, which [`cancel_read`](super::entity::cancel_read) calls it off by
/// when the reader leaves the address or `J`/`K` moves past it
/// ([`crate::reads`]). Called off, its future is dropped where it stands:
/// the guest call ends and sends no further request, and the read answers
/// [`Conflict`](crate::IpcErrorCode::Conflict). Without a name it runs in
/// place, as before.
///
/// `unread` (optional, additive; #3020): the list narrowed to its unread
/// items, the *New* pill ([`crud::page_view_unread`]).
#[tauri::command]
pub async fn page_view<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    source_id: String,
    address: knobas_source::page::PageAddress,
    behind: Option<bool>,
    read: Option<String>,
    unread: Option<crate::sources::item_read::UnreadList>,
) -> Result<Option<knobas_source::view::SourceView>, IpcError> {
    page_read(&app, source_id, behind, read, |on, source_id| async move {
        let (pool, secrets, registry, live) = on;
        match unread {
            Some(list) => {
                crud::page_view_unread(
                    &pool, &secrets, &registry, &live, &source_id, &address, &list,
                )
                .await
            }
            None => crud::page_view(&pool, &secrets, &registry, &live, &source_id, &address).await,
        }
    })
    .await
}

/// What a page's read takes of the sources' state, owned, for a read that
/// may run on a task of its own.
type PageReadOn = (
    sqlx::PgPool,
    std::sync::Arc<dyn knobas_secrets::SecretStore>,
    std::sync::Arc<dyn knobas_sync::scheduler::AdapterRegistry>,
    crate::sources::live::LiveSources,
);

/// A page's read of source `source_id`, [`page_view`]'s and [`page_rail`]'s:
/// `ask` over the sources' state, under the name `read` where the page sent
/// one ([`crate::reads::run`]), so [`cancel_read`](super::entity::cancel_read)
/// can call it off, in the background lane for a tick (`behind`), its
/// failure mapped as the source's.
async fn page_read<R, T, Ask, Asked>(
    app: &tauri::AppHandle<R>,
    source_id: String,
    behind: Option<bool>,
    read: Option<String>,
    ask: Ask,
) -> Result<T, IpcError>
where
    R: tauri::Runtime,
    T: Send + 'static,
    Ask: FnOnce(PageReadOn, String) -> Asked + Send + 'static,
    Asked: std::future::Future<Output = Result<T, crate::sources::SourcesError>> + Send,
{
    let state = crate::sources::state(app)?;
    let on = (
        state.pool.clone(),
        state.secrets.clone(),
        state.registry.clone(),
        state.live.clone(),
    );
    crate::reads::run(read, async move {
        let asked = ask(on, source_id.clone());
        let answer = if behind == Some(true) {
            knobas_http::behind(asked).await
        } else {
            asked.await
        };
        answer.map_err(|error| crate::sources::to_ipc(&error, Some(&source_id)))
    })
    .await
}

/// The children of row `key` of `address`'s call tree on source
/// `source_id` (#2982, [`crud::page_branch`]): read when the reader opens a
/// row whose children were not sent. In the interactive lane, as a person's;
/// the page counts it toward the source's four in flight. `None` is no
/// branch read, which the row says.
///
/// # Errors
///
/// `not_found` for a source id no source is configured under;
/// `unauthorized` / `unreachable` / `internal` as the adapter's own failure
/// maps, which the row says in place of its children;
/// [`IpcErrorCode::NotReady`](crate::IpcErrorCode::NotReady) before bring-up.
#[tauri::command]
pub async fn page_branch<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    source_id: String,
    address: knobas_source::page::PageAddress,
    key: String,
) -> Result<Option<Vec<knobas_source::call_tree::CallRow>>, IpcError> {
    let state = crate::sources::state(&app)?;
    crud::page_branch(
        &state.pool,
        &state.secrets,
        &state.registry,
        &state.live,
        &source_id,
        &address,
        &key,
    )
    .await
    .map_err(|error| crate::sources::to_ipc(&error, Some(&source_id)))
}

/// Send a source action **directly** (spec #2870, #2874,
/// [`crud::direct_action`]): a form's *Test*, or its *Save* where a secret
/// changed (#2875, its target read back before the answer), at once, never queued, to the
/// source its target names, which must declare it direct. Its answer is
/// *done* with an optional line, *refused* with the source's reason, or
/// *unanswered* when it went out and none came. In the interactive lane, as
/// a person's; the page counts it toward the source's four in flight.
///
/// # Errors
///
/// `invalid` for a target that is no entity id, `not_found` for a source no
/// longer configured, `internal` for an action the source does not declare
/// direct (refused by name, nothing sent), and the source's failure as any
/// write's maps.
#[tauri::command]
pub async fn direct_action<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    action: knobas_source::direct::DirectAction,
) -> Result<crud::DirectReply, IpcError> {
    let state = crate::sources::state(&app)?;
    let source_id = action
        .entity
        .split_once(':')
        .map(|(source, _)| source.to_owned());
    crud::direct_action(
        &state.pool,
        &state.secrets,
        &state.registry,
        &state.live,
        &state.scheduler,
        action,
    )
    .await
    .map_err(|error| crate::sources::to_ipc(&error, source_id.as_deref()))
}

/// What the byte read of a loose file came to (spec #2838, #2843): the
/// first line of [`loose_bytes`]' raw answer, its JSON, before the bytes.
/// Every outcome but [`Read`](Self::Read) and [`Kept`](Self::Kept) comes
/// with no bytes.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case", tag = "outcome")]
#[ts(export_to = "sources.ts")]
pub enum LooseRead {
    /// Read from the source's server now.
    Read,
    /// Answered from what the source kept of it, once its server no longer
    /// has it: `at` is when it was kept, RFC 3339.
    Kept { at: String },
    /// Not read: `size` in bytes where known. `cap` is the most knobas
    /// reads of a loose file where knobas refused it (`size` past it); `null`
    /// where the source did, over its own limit or its server's.
    TooLarge { size: Option<u64>, cap: Option<u64> },
    /// The source's server no longer has it, and nothing kept it.
    Gone,
}

/// The bytes of loose file `file` that source `source_id`'s view of `at`
/// named (spec #2838, #2842, #2843, [`crud::loose_bytes`]), raw: a line of
/// [`LooseRead`]'s JSON, then the bytes, none for an outcome that has none.
/// Read on the press that opens it, in the interactive lane.
///
/// # Errors
///
/// See [`loose_bytes_inner`].
#[tauri::command]
pub async fn loose_bytes<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    source_id: String,
    at: knobas_source::view::LooseAt,
    file: knobas_source::view::LooseFile,
) -> Result<tauri::ipc::Response, IpcError> {
    let state = crate::sources::state(&app)?;
    let (read, bytes) = loose_bytes_inner(
        &state.pool,
        &state.secrets,
        &state.registry,
        &state.live,
        crud::LooseRef {
            source_id: &source_id,
            at: &at,
            file: &file,
        },
    )
    .await?;
    Ok(tauri::ipc::Response::new(framed(&read, &bytes)?))
}

/// [`loose_bytes`]' raw answer (#2843): `read`'s JSON on one line, then
/// `bytes`. JSON never holds a raw line break, so the first one ends it;
/// the shell's `unframeLoose` reads it back.
///
/// # Errors
///
/// `internal` where the outcome does not serialize.
fn framed(read: &LooseRead, bytes: &[u8]) -> Result<Vec<u8>, IpcError> {
    let mut answer = serde_json::to_vec(read).map_err(IpcError::internal)?;
    answer.push(b'\n');
    answer.extend_from_slice(bytes);
    Ok(answer)
}

/// [`loose_bytes`]' body, reachable from a test: the outcome and the bytes
/// as read.
///
/// # Errors
///
/// `not_found` for a source id no source is configured under;
/// `unauthorized` / `unreachable` / `internal` as the adapter's own failure
/// maps; `invalid` for a source whose adapter reads no loose files.
pub async fn loose_bytes_inner(
    pool: &sqlx::PgPool,
    secrets: &std::sync::Arc<dyn knobas_secrets::SecretStore>,
    registry: &std::sync::Arc<dyn knobas_sync::scheduler::AdapterRegistry>,
    live: &crate::sources::live::LiveSources,
    loose: crud::LooseRef<'_>,
) -> Result<(LooseRead, Vec<u8>), IpcError> {
    use knobas_source::view::{BYTES_CAP, LooseBytes};
    let source_id = loose.source_id;
    let read = crud::loose_bytes(pool, secrets, registry, live, loose)
        .await
        .map_err(|error| crate::sources::to_ipc(&error, Some(source_id)))?;
    Ok(match read {
        Some(LooseBytes::Read(bytes)) => (LooseRead::Read, bytes),
        Some(LooseBytes::Kept { bytes, at }) => (LooseRead::Kept { at }, bytes),
        Some(LooseBytes::TooLarge { size }) => (
            LooseRead::TooLarge {
                size,
                cap: size
                    .is_some_and(|size| size > BYTES_CAP)
                    .then_some(BYTES_CAP),
            },
            Vec::new(),
        ),
        Some(LooseBytes::Gone) => (LooseRead::Gone, Vec::new()),
        None => {
            return Err(IpcError::invalid(format!(
                "{source_id}'s adapter reads no loose files"
            )));
        }
    })
}

/// A file pipeline over loose file `file` that source `source_id`'s view
/// of `at` named (spec #2838, #2842): `steps` in order over its bytes, read
/// as [`loose_bytes`] reads them, each on the last one's output, as
/// `entity_file_piped` runs them over a repository's file. The loose file's
/// path names its output. Every step is capped as there. Over a file its
/// view marks as never changing, the run is kept for the session (#2844,
/// `file_pipeline::run_on_loose`).
///
/// # Errors
///
/// As [`loose_bytes_inner`]; `invalid` for a loose file with no bytes to
/// run over (too large, or no longer there); the saved command steps cannot
/// be read. A step that fails is an answer.
#[tauri::command]
pub async fn loose_piped<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    source_id: String,
    at: knobas_source::view::LooseAt,
    file: knobas_source::view::LooseFile,
    steps: Vec<crate::file_pipeline::PipeStep>,
) -> Result<crate::file_pipeline::PipeRun, IpcError> {
    let state = crate::sources::state(&app)?;
    let commands = crate::commands::api::commands_for(&app, &steps).await?;
    loose_piped_inner(
        &state.pool,
        &state.secrets,
        &state.registry,
        &state.live,
        crud::LooseRef {
            source_id: &source_id,
            at: &at,
            file: &file,
        },
        &steps,
        &commands,
    )
    .await
}

/// [`loose_piped`]'s body, reachable from a test: `commands` are the saved
/// command steps a command step names.
///
/// # Errors
///
/// As [`loose_piped`].
pub async fn loose_piped_inner(
    pool: &sqlx::PgPool,
    secrets: &std::sync::Arc<dyn knobas_secrets::SecretStore>,
    registry: &std::sync::Arc<dyn knobas_sync::scheduler::AdapterRegistry>,
    live: &crate::sources::live::LiveSources,
    loose: crud::LooseRef<'_>,
    steps: &[crate::file_pipeline::PipeStep],
    commands: &[crate::file_pipeline::saved::CommandStep],
) -> Result<crate::file_pipeline::PipeRun, IpcError> {
    use crate::file_pipeline::LoosePiped;
    let crud::LooseRef {
        source_id, file, ..
    } = loose;
    let piped = crate::file_pipeline::run_on_loose(
        pool,
        secrets,
        registry,
        live,
        loose,
        steps,
        commands,
        crate::file_pipeline::Limits::default(),
    )
    .await
    .map_err(|error| crate::sources::to_ipc(&error, Some(source_id)))?;
    let none = |why: &str| {
        IpcError::invalid(format!(
            "{} has no bytes to run a pipeline over: {why}",
            file.path
        ))
    };
    match piped {
        LoosePiped::Ran(run) => Ok(run.as_ref().clone()),
        LoosePiped::TooLarge => Err(none("it is too large to read")),
        LoosePiped::Gone => Err(none("it is no longer there")),
        LoosePiped::NoBytes => Err(IpcError::invalid(format!(
            "{source_id}'s adapter reads no loose files"
        ))),
    }
}

/// *Download* on a loose file (spec #2838, #2849, ADR-0059): what `steps`
/// gave over it, written to the Downloads folder under `name`, or where that
/// is `None` the last part of the name the run gives its output
/// (`statusIn.json.gz` through gunzip is `statusIn.json`), ended by its
/// content type where it has no ending (#2891), a free name beside
/// a file there; answers the path. The value viewer gives its own name
/// (#2845), as it does to [`entity_file_piped_save`](crate::commands::entity::entity_file_piped_save).
/// `version` (#2869) is the loose file's place among the files of its view
/// at its path (#2891): a second one's own name takes `-2` before its ending.
/// The run is read again where [`loose_piped`] reads it, so what it decoded
/// never crosses to the web view and back. A run that failed writes nothing.
/// The one press that writes a loose file's content to disk (ADR-0069).
///
/// # Errors
///
/// As [`loose_piped`]; a failed run, naming its step and what it said; no
/// Downloads folder; the write.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn loose_piped_save<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    source_id: String,
    at: knobas_source::view::LooseAt,
    file: knobas_source::view::LooseFile,
    steps: Vec<crate::file_pipeline::PipeStep>,
    name: Option<String>,
    version: Option<u32>,
) -> Result<String, IpcError> {
    let state = crate::sources::state(&app)?;
    let commands = crate::commands::api::commands_for(&app, &steps).await?;
    let dir = crate::commands::downloads_dir()?;
    let saved = loose_piped_save_inner(
        &state.pool,
        &state.secrets,
        &state.registry,
        &state.live,
        crud::LooseRef {
            source_id: &source_id,
            at: &at,
            file: &file,
        },
        &steps,
        &commands,
        name.as_deref(),
        version,
        &dir,
    )
    .await?;
    Ok(saved.display().to_string())
}

/// [`loose_piped_save`]'s body, reachable from a test: `dir` is the folder
/// it saves into, `name` the name it saves under where one is given.
/// Where none is, the run's name, with the ending its content type names
/// where it has none of its own and `steps` change no more than the encoding
/// ([`named_by_type`], #2891), and `version`, the loose file's place from 1
/// among the files of its view at its path (spec #2838, its comment of
/// 2026-12-10 10:56Z, #2891), counts a later one: the second saves as
/// `<stem>-2<ending>`. Files that share a path share a name, so the name
/// alone could not tell them apart.
///
/// # Errors
///
/// As [`loose_piped_save`].
#[allow(clippy::too_many_arguments)]
pub async fn loose_piped_save_inner(
    pool: &sqlx::PgPool,
    secrets: &std::sync::Arc<dyn knobas_secrets::SecretStore>,
    registry: &std::sync::Arc<dyn knobas_sync::scheduler::AdapterRegistry>,
    live: &crate::sources::live::LiveSources,
    loose: crud::LooseRef<'_>,
    steps: &[crate::file_pipeline::PipeStep],
    commands: &[crate::file_pipeline::saved::CommandStep],
    name: Option<&str>,
    version: Option<u32>,
    dir: &std::path::Path,
) -> Result<std::path::PathBuf, IpcError> {
    let content_type = loose.file.content_type.as_deref();
    let run = loose_piped_inner(pool, secrets, registry, live, loose, steps, commands).await?;
    let own = match &run {
        crate::file_pipeline::PipeRun::Done { name, output } => counted(
            &named_by_type(name, steps, content_type, &head_of(output)),
            version,
        ),
        // A failed run names nothing: `save_run_in` refuses it with its step.
        crate::file_pipeline::PipeRun::Failed { .. } => String::new(),
    };
    crate::commands::entity::save_run_in(run, dir, name.unwrap_or(&own)).await
}

/// `name`, what `steps` gave a loose file of `content_type`, with the ending
/// that type names where it has none (spec #2838, its comment of 2026-12-10
/// 11:26Z, #2891): `orderXml` of `application/xml` is `orderXml.xml`. A step
/// that gives an ending has named it already, and one that changes more than
/// the encoding leaves a type nobody knows: there the ending `head`, the
/// output's first bytes, shows is taken, as the viewer's `pipedFile` names it
/// (#2901: an attachment an XPath step took out is `invoiceOut.pdf`).
fn named_by_type(
    name: &str,
    steps: &[crate::file_pipeline::PipeStep],
    content_type: Option<&str>,
    head: &[u8],
) -> String {
    use crate::file_pipeline::PipeStep;
    let last = name.rfind('/').map_or(0, |slash| slash + 1);
    let ended = name[last..].rfind('.').is_some_and(|dot| dot > 0);
    let typed = steps
        .iter()
        .all(|step| matches!(step, PipeStep::Charset { .. }));
    let ending = content_type
        .filter(|_| !ended && typed)
        .and_then(content_ending)
        .or_else(|| {
            (!ended && !typed)
                .then(|| head_ending(head))
                .flatten()
                .map(str::to_owned)
        })
        .unwrap_or_default();
    format!("{name}{ending}")
}

/// The first bytes of what a run gave.
fn head_of(output: &crate::file_pipeline::PipeOutput) -> Vec<u8> {
    use base64::Engine as _;
    match output {
        crate::file_pipeline::PipeOutput::Text { text } => {
            text.as_bytes()[..text.len().min(16)].to_vec()
        }
        crate::file_pipeline::PipeOutput::Bytes { base64, .. } => {
            base64::engine::general_purpose::STANDARD
                .decode(&base64[..base64.len().min(24)])
                .unwrap_or_default()
        }
    }
}

/// The ending bytes that start so are known by, for what a renderer reads by
/// its bytes: the viewer's `sniffBytes` for a PDF, an image, a zip, gzip and
/// zstd (`app/src/lib/render/value-guess.ts`).
fn head_ending(head: &[u8]) -> Option<&'static str> {
    if head.starts_with(b"RIFF") && head.get(8..).is_some_and(|h| h.starts_with(b"WEBP")) {
        return Some(".webp");
    }
    let known: [(&[u8], &str); 8] = [
        (b"%PDF-", ".pdf"),
        (b"\x89PNG", ".png"),
        (b"\xff\xd8\xff", ".jpg"),
        (b"GIF87a", ".gif"),
        (b"GIF89a", ".gif"),
        (b"PK\x03\x04", ".zip"),
        (b"\x1f\x8b", ".gz"),
        (b"\x28\xb5\x2f\xfd", ".zst"),
    ];
    known
        .into_iter()
        .find(|(magic, _)| head.starts_with(magic))
        .map(|(_, ending)| ending)
}

/// The ending a content type names, `None` for one that names none: the
/// viewer's `contentEnding` (`app/src/lib/render/defaults.ts`), which reads
/// the same table.
fn content_ending(content_type: &str) -> Option<String> {
    static ENDINGS: std::sync::LazyLock<std::collections::HashMap<String, String>> =
        std::sync::LazyLock::new(|| {
            serde_json::from_str(include_str!(
                "../../../../app/src/lib/render/content-endings.json"
            ))
            .expect("content-endings.json is a map of strings")
        });
    let of = content_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    ENDINGS.get(&of).cloned().or_else(|| {
        if of.ends_with("+xml") {
            Some(".xml".to_owned())
        } else if of.ends_with("+json") {
            Some(".json".to_owned())
        } else {
            of.strip_prefix("image/").map(|kind| format!(".{kind}"))
        }
    })
}

/// `name` with `version`'s count before its ending (#2869): `statusIn.json`
/// at 2 is `statusIn-2.json`, `statusIn.json.gz` `statusIn-2.json.gz`, and a
/// name with no ending takes the count at its end. The first version, and
/// one with no place, keeps the plain name.
fn counted(name: &str, version: Option<u32>) -> String {
    let Some(version) = version.filter(|version| *version > 1) else {
        return name.to_owned();
    };
    let last = name.rfind('/').map_or(0, |slash| slash + 1);
    // The ending starts at the last part's first dot, past a leading one.
    let ending = name[last..]
        .char_indices()
        .skip(1)
        .find(|(_, c)| *c == '.')
        .map_or(name.len(), |(at, _)| last + at);
    format!("{}-{version}{}", &name[..ending], &name[ending..])
}

/// The rail of source `source_id`'s adapter page `page`, the custom role
/// (spec #2719, #2735, [`crud::page_rail`]): one source's rows, read live.
/// `None` is no rail. The page stacks every source's answer into one tree.
///
/// # Errors
///
/// `not_found` for a source id no source is configured under;
/// `unauthorized` / `unreachable` / `internal` as the adapter's own failure
/// maps, which the rail says on the source's own row;
/// [`IpcErrorCode::NotReady`](crate::IpcErrorCode::NotReady) before bring-up.
///
/// `behind` (optional, additive; #2742, #2744, ADR-0067): the watch's tick,
/// which reads the rail's open sources with the page, in the background lane
/// (`knobas_http::behind`), as [`page_view`]'s. The rail's own reads and a
/// press are a person's.
///
/// `read` (optional, additive; #3066 bundle, the Fable ruling for Björn on
/// #3057): the name the page sent the read under, which
/// [`cancel_read`](super::entity::cancel_read) calls it off by, as
/// [`page_view`]'s: a person's read that finds the source's four slots
/// taken calls off the tick among them. Called off, it answers
/// [`Conflict`](crate::IpcErrorCode::Conflict). Without a name it runs in
/// place, as before.
#[tauri::command]
pub async fn page_rail<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    source_id: String,
    page: String,
    behind: Option<bool>,
    read: Option<String>,
) -> Result<Option<knobas_source::page::PageRail>, IpcError> {
    page_read(&app, source_id, behind, read, |on, source_id| async move {
        let (pool, secrets, registry, live) = on;
        crud::page_rail(&pool, &secrets, &registry, &live, &source_id, &page).await
    })
    .await
}

/// The rows of `address`'s table `table` (its `id`, empty for the table that
/// names none, #2773) on source `source_id` before the row keyed
/// `before`, read from the source (spec #2719, #2747,
/// [`crud::page_older`]): the items past what the mirror keeps, drawn as
/// the table's rows and stored nowhere; `end` once the source has no older
/// one. `None` is no older rows.
///
/// # Errors
///
/// `not_found` for a source id no source is configured under;
/// `unauthorized` / `unreachable` / `internal` as the adapter's own failure
/// maps, which the table says under its rows;
/// [`IpcErrorCode::NotReady`](crate::IpcErrorCode::NotReady) before bring-up.
#[tauri::command]
pub async fn page_older<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    source_id: String,
    address: knobas_source::page::PageAddress,
    table: String,
    before: String,
    count: u32,
) -> Result<Option<crate::sources::PageOlder>, IpcError> {
    let state = crate::sources::state(&app)?;
    crud::page_older(
        &state.pool,
        &state.secrets,
        &state.registry,
        &state.live,
        &source_id,
        &address,
        &table,
        &before,
        count,
    )
    .await
    .map_err(|error| crate::sources::to_ipc(&error, Some(&source_id)))
}

/// The rows of `address`'s table `table` (its `id`, empty for the table
/// that names none, #2773) on source `source_id` keyed `keys` (spec
/// #2719, #2766, ADR-0067, [`crud::page_rows`]): the rows a watch's read of
/// the address left out, because they stopped matching the reader's
/// filter, read from the source by key so the page draws each in its new
/// state where it stood. A key the source no longer knows is left out.
/// Always in the background lane (`knobas_http::behind`), whoever's read it
/// follows, as a catch-up is: nobody waits on it. `None` is no rows by key.
///
/// # Errors
///
/// `not_found` for a source id no source is configured under;
/// `unauthorized` / `unreachable` / `internal` as the adapter's own failure
/// maps, which the page says nowhere;
/// [`IpcErrorCode::NotReady`](crate::IpcErrorCode::NotReady) before bring-up.
#[tauri::command]
pub async fn page_rows<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    source_id: String,
    address: knobas_source::page::PageAddress,
    table: String,
    keys: Vec<String>,
) -> Result<Option<Vec<knobas_source::table::TableRow>>, IpcError> {
    let state = crate::sources::state(&app)?;
    knobas_http::behind(crud::page_rows(
        &state.pool,
        &state.secrets,
        &state.registry,
        &state.live,
        &source_id,
        &address,
        &table,
        &keys,
    ))
    .await
    .map_err(|error| crate::sources::to_ipc(&error, Some(&source_id)))
}

/// After a watch's read of source `source_id`'s page `page` (spec #2719,
/// #2746, ADR-0067, [`catch_up`](crate::sources::catch_up::catch_up)): the
/// rows on screen that name an item, top first, compared with the mirror,
/// and the items it lacks or holds in another state refreshed, a few a read,
/// in the background lane, and none while a run of the source holds its
/// lock.
///
/// # Errors
///
/// `not_found` for a source id no source is configured under; the build's
/// failures; [`IpcErrorCode::NotReady`](crate::IpcErrorCode::NotReady)
/// before bring-up. A refresh that fails is no error: it is tried again at
/// the next read.
#[tauri::command]
pub async fn page_catch_up<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    source_id: String,
    page: String,
    rows: Vec<crate::sources::catch_up::SeenRow>,
) -> Result<crate::sources::catch_up::CaughtUp, IpcError> {
    let state = crate::sources::state(&app)?;
    crate::sources::catch_up::catch_up(&state, &source_id, &page, rows).await
}

/// The rail of source `source_id`'s adapter page `page` drawn from the
/// mirror (spec #2719, #2739, [`crud::page_rail_drawn`]): its rows and the
/// counts of its last sync, asking the source nothing. `None` where nothing
/// is drawn, and the source's row stands alone.
///
/// # Errors
///
/// `not_found` for a source id no source is configured under; the build's
/// failures; [`IpcErrorCode::NotReady`](crate::IpcErrorCode::NotReady)
/// before bring-up.
#[tauri::command]
pub async fn page_rail_drawn<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    source_id: String,
    page: String,
) -> Result<Option<knobas_source::page::PageRail>, IpcError> {
    let state = crate::sources::state(&app)?;
    crud::page_rail_drawn(
        &state.pool,
        &state.secrets,
        &state.registry,
        &state.live,
        &source_id,
        &page,
    )
    .await
    .map_err(|error| crate::sources::to_ipc(&error, Some(&source_id)))
}

/// The last answer read for `address` on source `source_id`'s adapter page
/// (#2730, [`crud::page_held`]): held between sessions, with when it was
/// read; `None` where none is held. Asks the source nothing: the page draws
/// it at once and reads [`page_view`] behind it.
///
/// `unread` (optional, additive; #3020): the list narrowed to its unread
/// items, the *New* pill, which is drawn from the mirror and never from a held
/// answer ([`crud::page_held_unread`]).
///
/// # Errors
///
/// `not_found` for a source id no source is configured under; the build's
/// failures; [`IpcErrorCode::NotReady`](crate::IpcErrorCode::NotReady)
/// before bring-up.
#[tauri::command]
pub async fn page_held<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    source_id: String,
    address: knobas_source::page::PageAddress,
    unread: Option<crate::sources::item_read::UnreadList>,
) -> Result<Option<crate::sources::live::ShownView>, IpcError> {
    let state = crate::sources::state(&app)?;
    let (pool, secrets) = (&state.pool, &state.secrets);
    let (registry, live) = (&state.registry, &state.live);
    match &unread {
        Some(list) => {
            crud::page_held_unread(pool, secrets, registry, live, &source_id, &address, list).await
        }
        None => crud::page_held(pool, secrets, registry, live, &source_id, &address).await,
    }
    .map_err(|error| crate::sources::to_ipc(&error, Some(&source_id)))
}

/// The pace the reader chose for source `id`'s adapter page (spec #2719,
/// #2743, ADR-0067), or `None` for the source's default
/// ([`crate::sources::pace::page_pace`]).
///
/// # Errors
///
/// [`IpcErrorCode::NotReady`](crate::IpcErrorCode::NotReady) before bring-up,
/// [`IpcErrorCode::Internal`](crate::IpcErrorCode::Internal) if the read fails.
#[tauri::command]
pub async fn page_pace(
    lifecycle: State<'_, Lifecycle>,
    id: String,
) -> Result<Option<knobas_source::page::Pace>, IpcError> {
    let pool = lifecycle.pool()?;
    crate::sources::pace::page_pace(&pool, &id).await
}

/// Store the reader's pace for source `id`'s adapter page, `None` for the
/// source's default, and answer what is now stored, so the *Live* menu and
/// Settings draw what the database holds.
///
/// # Errors
///
/// [`IpcErrorCode::NotReady`](crate::IpcErrorCode::NotReady) before bring-up,
/// [`IpcErrorCode::Internal`](crate::IpcErrorCode::Internal) if the write fails.
#[tauri::command]
pub async fn set_page_pace(
    lifecycle: State<'_, Lifecycle>,
    id: String,
    pace: Option<knobas_source::page::Pace>,
) -> Result<Option<knobas_source::page::Pace>, IpcError> {
    let pool = lifecycle.pool()?;
    crate::sources::pace::set_page_pace(&pool, &id, pace).await
}

/// Whether every write from an adapter page to source `id` asks first (spec
/// #2719, #2750), the reader's *Ask before every write*; off by default
/// ([`crate::sources::asks::asks_first`]).
///
/// # Errors
///
/// [`IpcErrorCode::NotReady`](crate::IpcErrorCode::NotReady) before bring-up,
/// [`IpcErrorCode::Internal`](crate::IpcErrorCode::Internal) if the read fails.
#[tauri::command]
pub async fn page_asks_first(
    lifecycle: State<'_, Lifecycle>,
    id: String,
) -> Result<bool, IpcError> {
    let pool = lifecycle.pool()?;
    crate::sources::asks::asks_first(&pool, &id).await
}

/// Turn source `id`'s *Ask before every write* on or off, and answer what is
/// now stored, so Settings and the page draw what the database holds.
///
/// # Errors
///
/// [`IpcErrorCode::NotReady`](crate::IpcErrorCode::NotReady) before bring-up,
/// [`IpcErrorCode::Internal`](crate::IpcErrorCode::Internal) if the write fails.
#[tauri::command]
pub async fn set_page_asks_first(
    lifecycle: State<'_, Lifecycle>,
    id: String,
    on: bool,
) -> Result<bool, IpcError> {
    let pool = lifecycle.pool()?;
    crate::sources::asks::set_asks_first(&pool, &id, on).await
}

/// Hide the nav entry of the page of custom role `role`, or show it again
/// (spec #2719, #2727, [`crate::sources::nav::set_page_hidden`]), and answer
/// whether it is now hidden. The page's addresses open either way.
///
/// # Errors
///
/// [`IpcErrorCode::NotReady`](crate::IpcErrorCode::NotReady) before bring-up,
/// [`IpcErrorCode::NotFound`](crate::IpcErrorCode::NotFound) for a role no
/// installed adapter brings a page for,
/// [`IpcErrorCode::Internal`](crate::IpcErrorCode::Internal) if the write fails.
#[tauri::command]
pub async fn set_page_hidden<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    role: String,
    hidden: bool,
) -> Result<bool, IpcError> {
    let state = crate::sources::state(&app)?;
    crate::sources::nav::set_page_hidden(&state.pool, state.registry.as_ref(), &role, hidden).await
}

/// The view of a *values by step* block the reader picked on the page of
/// custom role `page` (spec #2857, #2863), or `None` for none
/// ([`crate::sources::values_view::picked`]).
///
/// # Errors
///
/// [`IpcErrorCode::NotReady`](crate::IpcErrorCode::NotReady) before bring-up,
/// [`IpcErrorCode::Internal`](crate::IpcErrorCode::Internal) if the read fails.
#[tauri::command]
pub async fn page_values_view(
    lifecycle: State<'_, Lifecycle>,
    page: String,
) -> Result<Option<crate::sources::values_view::ValuesView>, IpcError> {
    let pool = lifecycle.pool()?;
    crate::sources::values_view::picked(&pool, &page).await
}

/// Keep the view picked on the page of custom role `page`, and answer what is
/// now stored ([`crate::sources::values_view::pick`]).
///
/// # Errors
///
/// [`IpcErrorCode::NotReady`](crate::IpcErrorCode::NotReady) before bring-up,
/// [`IpcErrorCode::NotFound`](crate::IpcErrorCode::NotFound) for a role no
/// installed adapter brings a page for,
/// [`IpcErrorCode::Internal`](crate::IpcErrorCode::Internal) if the write fails.
#[tauri::command]
pub async fn set_page_values_view<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    page: String,
    view: crate::sources::values_view::ValuesView,
) -> Result<Option<crate::sources::values_view::ValuesView>, IpcError> {
    let state = crate::sources::state(&app)?;
    crate::sources::values_view::pick(&state.pool, state.registry.as_ref(), &page, view).await
}

/// Every installed page's counts for its nav entry (spec #2719, #2741,
/// [`crate::sources::nav::page_counts`]): the mirror's live items in each
/// tone a kind counts on the nav, over the sources switched on. A read of
/// the mirror; no source is asked.
///
/// # Errors
///
/// [`IpcErrorCode::NotReady`](crate::IpcErrorCode::NotReady) before bring-up,
/// [`IpcErrorCode::Internal`](crate::IpcErrorCode::Internal) if the read fails.
#[tauri::command]
pub async fn page_counts<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
) -> Result<Vec<crate::sources::nav::PageCounts>, IpcError> {
    let state = crate::sources::state(&app)?;
    crate::sources::nav::page_counts(&state.pool, state.registry.as_ref())
        .await
        .map_err(IpcError::internal)
}

/// Whether source `id`'s items count on its page's nav entry (spec #2719,
/// #2741): *Count on the navigation*, on by default.
///
/// # Errors
///
/// [`IpcErrorCode::NotReady`](crate::IpcErrorCode::NotReady) before bring-up,
/// [`IpcErrorCode::Internal`](crate::IpcErrorCode::Internal) if the read fails.
#[tauri::command]
pub async fn counted_on_nav(lifecycle: State<'_, Lifecycle>, id: String) -> Result<bool, IpcError> {
    let pool = lifecycle.pool()?;
    crate::sources::nav::counted_on_nav(&pool, &id).await
}

/// Switch whether source `id`'s items count on its page's nav entry, and
/// answer whether they now do.
///
/// # Errors
///
/// [`IpcErrorCode::NotReady`](crate::IpcErrorCode::NotReady) before bring-up,
/// [`IpcErrorCode::NotFound`](crate::IpcErrorCode::NotFound) for an unknown
/// source, [`IpcErrorCode::Internal`](crate::IpcErrorCode::Internal) if the
/// write fails.
#[tauri::command]
pub async fn set_counted_on_nav(
    lifecycle: State<'_, Lifecycle>,
    id: String,
    on: bool,
) -> Result<bool, IpcError> {
    let pool = lifecycle.pool()?;
    crate::sources::nav::set_counted_on_nav(&pool, &id, on).await
}

/// Check every installed adapter for a newer release (#1209), on demand.
/// Changes no install; answers the list with each check.
#[tauri::command]
pub async fn check_adapter_updates<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    profile: State<'_, crate::Profile>,
) -> Result<Vec<crate::sources::installed::AdapterStatus>, IpcError> {
    let state = crate::sources::state(&app)?;
    let installs = installs(&state, &profile.dir)?;
    crate::sources::installed::check_updates(&state.pool, &installs.registry, &installs.endpoints)
        .await
        .map_err(IpcError::internal)
}

/// Update an installed adapter to its latest release (#1209), after every
/// static check; a refusal is `invalid` and leaves the old version running.
/// `sha256` is the release's `confirm_sha256` `preview_update_adapter`
/// answered (#2031); a release it does not match is `invalid`. `declined`
/// are the ids of the optional permissions the release newly asks for that
/// the reader switched off (#2660), none when absent; an earlier choice
/// stays.
#[tauri::command]
pub async fn update_adapter<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    profile: State<'_, crate::Profile>,
    kind: String,
    sha256: String,
    declined: Option<Vec<String>>,
) -> Result<crate::sources::installed::AdapterStatus, IpcError> {
    let state = crate::sources::state(&app)?;
    let installs = installs(&state, &profile.dir)?;
    let declined = knobas_wasm_host::permission::parse_ids(&declined.unwrap_or_default())
        .map_err(|error| crate::sources::install::InstallError::from(error).to_ipc())?;
    let updated = crate::sources::installed::update(
        &state.pool,
        &installs.registry,
        &state.live,
        &installs.store,
        &installs.endpoints,
        &kind,
        Some(&sha256),
        &declined,
    )
    .await
    .map_err(|error| error.to_ipc())?;
    crate::sources::spawn_adapters_changed(&state.pool, &installs.registry);
    Ok(updated)
}

/// Switch an installed adapter's optional permission `permission` on or off
/// (#2661, ADR-0065): the choice stored and the adapter's sources built again,
/// so its component sees the choice on its next call. A required permission,
/// one the adapter does not ask for or an unknown id is `invalid`; an adapter
/// not installed is `not_found`. Answers the adapter's row as the list has it.
#[tauri::command]
pub async fn switch_adapter_permission<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    profile: State<'_, crate::Profile>,
    kind: String,
    permission: String,
    held: bool,
) -> Result<crate::sources::installed::AdapterStatus, IpcError> {
    let state = crate::sources::state(&app)?;
    let installs = installs(&state, &profile.dir)?;
    crate::sources::installed::switch_permission(
        &state.pool,
        &installs.registry,
        &state.live,
        &kind,
        &permission,
        held,
    )
    .await
    .map_err(|error| error.to_ipc())
}

/// What `update_adapter` would switch to, beside what is installed (#2031):
/// every check it runs, and nothing switched. Refuses as `update_adapter`
/// refuses, and records the refusal beside the update check as it does.
#[tauri::command]
pub async fn preview_update_adapter<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    profile: State<'_, crate::Profile>,
    kind: String,
) -> Result<crate::sources::installed::UpdatePreview, IpcError> {
    let state = crate::sources::state(&app)?;
    let installs = installs(&state, &profile.dir)?;
    crate::sources::installed::preview_update(
        &state.pool,
        &installs.registry,
        &installs.endpoints,
        &kind,
    )
    .await
    .map_err(|error| error.to_ipc())
}

/// Uninstall an external adapter (#1210): each of its sources removed as
/// its answer says, purge or keep, through the source-removal path, the
/// scheduler told as `delete_source` tells it; then the install.
#[tauri::command]
pub async fn uninstall_adapter<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    profile: State<'_, crate::Profile>,
    kind: String,
    removals: Vec<crate::sources::installed::Removal>,
) -> Result<(), IpcError> {
    let state = crate::sources::state(&app)?;
    let installs = installs(&state, &profile.dir)?;
    let outcome = crate::sources::installed::uninstall(
        &state.pool,
        &state.secrets,
        &state.live,
        &installs.registry,
        &installs.store,
        &kind,
        &removals,
    )
    .await;
    // Every source removed is forgotten, the ones before a failure too (#127).
    let removed = match &outcome {
        Ok(removed) => removed.as_slice(),
        Err(crate::sources::install::InstallError::Remove { removed, .. }) => removed.as_slice(),
        Err(_) => &[],
    };
    for removal in removed {
        state
            .scheduler
            .forget_source(&removal.source_id, Purge::from(removal.purge_items))
            .await;
    }
    if outcome.is_ok() {
        crate::sources::spawn_adapters_changed(&state.pool, &installs.registry);
    }
    outcome.map(drop).map_err(|error| error.to_ipc())
}

#[tauri::command]
pub async fn list_sources<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
) -> Result<Vec<SourceSummary>, IpcError> {
    let state = crate::sources::state(&app)?;
    crud::list(&state.pool, &state.secrets, state.registry.as_ref())
        .await
        .map_err(|error| to_ipc(&error, None))
}

#[tauri::command]
pub async fn add_source<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    input: NewSource,
) -> Result<SourceSummary, IpcError> {
    let state = crate::sources::state(&app)?;
    let id = input.id.clone();
    let summary = crud::add(&state.pool, &state.secrets, state.registry.as_ref(), input)
        .await
        .map_err(|error| to_ipc(&error, Some(&id)))?;
    // Something exists under this id again, so a purge the scheduler still owes
    // the *previous* holder of it must not fire over this source's first sync
    // (#127). Told after the insert committed, for the same reason
    // `delete_source` tells it after the delete did.
    state.scheduler.source_added(&id).await;
    // A brand-new source is due now; do not make the user wait out a tick.
    state.scheduler.wake();
    Ok(summary)
}

#[tauri::command]
pub async fn update_source<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    id: String,
    patch: SourcePatch,
) -> Result<SourceSummary, IpcError> {
    let state = crate::sources::state(&app)?;
    let summary = crud::update(
        &state.pool,
        &state.secrets,
        state.registry.as_ref(),
        &id,
        patch,
    )
    .await
    .map_err(|error| to_ipc(&error, Some(&id)))?;
    // Re-enabling a source, or shortening its interval, may have made it due.
    state.scheduler.wake();
    Ok(summary)
}

/// *Run embedded HTML* for one source (#2440): whether the Docs reader runs
/// its pages' embeds. On until set (`crate::docs::run_embedded_html`).
///
/// # Errors
///
/// [`IpcErrorCode::NotReady`](crate::IpcErrorCode::NotReady) before bring-up,
/// [`IpcErrorCode::Internal`](crate::IpcErrorCode::Internal) if the read fails.
#[tauri::command]
pub async fn run_embedded_html(
    lifecycle: State<'_, Lifecycle>,
    id: String,
) -> Result<bool, IpcError> {
    let pool = lifecycle.pool()?;
    crate::docs::run_embedded_html(&pool, &id).await
}

/// Store *Run embedded HTML* for one source and answer what is now stored,
/// so its switch draws what the database holds.
///
/// # Errors
///
/// [`IpcErrorCode::NotReady`](crate::IpcErrorCode::NotReady) before bring-up,
/// [`IpcErrorCode::Internal`](crate::IpcErrorCode::Internal) if the write fails.
#[tauri::command]
pub async fn set_run_embedded_html(
    lifecycle: State<'_, Lifecycle>,
    id: String,
    on: bool,
) -> Result<bool, IpcError> {
    let pool = lifecycle.pool()?;
    crate::docs::set_run_embedded_html(&pool, &id, on).await
}

/// Delete a source: its configuration row, its keychain item, and -- because
/// this is the one place a source stops existing -- the scheduler's memory of
/// it.
///
/// The scheduler keeps a run entry per source id that deliberately outlives the
/// *run* (ADR-0005: it is what serves a late caller that run's ending). It must
/// not outlive the *source*: `knobas.sync_run` has no foreign key to
/// `source_config`, so a source added again under a deleted one's id inherits a
/// readable run history that is not its own, and a page watching the new
/// source (`watch_sync`) could be handed the deleted source's run. Told after the
/// delete has committed, so a delete that failed leaves the scheduler's claim
/// exactly as it was.
///
/// **`purge_items` is told to the scheduler too, and that is the ordering
/// guarantee (#127).** The purge is not the last word: a run of this source can
/// still be in flight, it checked that its source existed only at the very top
/// of the run, and its commit lands however many minutes later the remote
/// system takes -- writing the mirror back *and* clearing the tombstones the
/// purge set, so items the user deleted return **live** to `sync.live_item` for
/// a source that no longer exists. This command does not cancel that run and
/// does not wait for it (either would change what it promises over IPC, which
/// contract §10.8 freezes). It hands the purge intent to
/// [`Scheduler::forget_source`], which applies the purge again once that run
/// settles. The guarantee is therefore **eventual**, and it covers the runs
/// the scheduler started and the run of *Load demo data*, which purges behind
/// itself (#636): once the last such run of a source deleted with
/// `purge_items` is over, it has no `sync.item` rows and nothing of it is
/// searchable. What it is not is synchronous -- the mirror can be non-empty
/// for the length of one already-running sync after this returns. That covers the rows the run has already *rewritten*, too: the
/// purge here skips rows a run holds rather than waiting for its commit (#632),
/// and those are purged with the rest when the run settles.
///
/// **Five residuals, written down rather than papered over**, and they are
/// what a reader chasing "I deleted it and it is still in search" should look
/// for first: the re-applied purge is one statement whose failure is warned about
/// and never retried, because by then there is nobody left to raise it to;
/// a run whose task `shutdown` aborts *after* it committed never reaches
/// the claim, so its write-back outlives the process; and -- the third, from
/// the guard #154 added -- this command's own three steps are not atomic
/// together, so an `add_source` for the same id committing between them makes
/// the scheduler skip the purge it was handed. That skip is the point: the
/// source under the id is the one the user just created, and purging its
/// mirror would be worse than leaving the old one's. It reverses only when
/// the existence check *itself* fails, which purges as asked -- so a wrong
/// purge now needs the re-add race **and** a database blip at that instant,
/// rather than either alone. Those three are recorded where they happen --
/// `Claims::pending_purges`, [`Scheduler::forget_source`], and the scheduler's
/// own log.
///
/// The fourth is *Load demo data*'s. That run is `run_once` called directly,
/// so the scheduler holds no claim on it, and the load purges behind its own
/// run instead once the run settles, if no source holds the id by then
/// (`knobas_sync::config::purge_if_gone`, #636). The read and the purge are
/// two statements: an `add_source` under the id committing between them is
/// purged behind anyway. Unless the new source's first sync also commits
/// inside that window, what goes is only the old load's rows, and the new
/// row's cursor is a fresh row's -- not the cursor advanced past a purged
/// corpus that made #154 a guard rather than a residual.
/// A demo purge that fails is warned about and not retried, as the scheduler's
/// is. The fifth: a purge that runs while `sync.parent_declaration`'s trigger
/// is recomputing items skips the items the recompute has reached, because
/// the recompute's `sync.item_parent` inserts hold `KEY SHARE` on them, and
/// with no run of the source in flight nothing purges them again (a
/// re-applied purge, or the demo load's, overlapping the recompute skips them
/// the same way).
/// Bring-up's upgrade recompute cannot meet it: bring-up writes the
/// declarations before `SourcesState` exists, so this command answers
/// `not_ready` until that recompute has committed. What remains is a later
/// command's `searcher()` recomputing because bring-up's write failed, or a
/// second binary with different declarations on the same database
/// (ADR-0019's residual). Both are recorded on `PURGE_ITEMS`.
///
/// [`Scheduler::forget_source`]: knobas_sync::scheduler::Scheduler::forget_source
#[tauri::command]
pub async fn delete_source<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    id: String,
    purge_items: bool,
) -> Result<(), IpcError> {
    let state = crate::sources::state(&app)?;
    let purge = Purge::from(purge_items);
    crud::delete(&state.pool, &state.secrets, &state.live, &id, purge_items)
        .await
        .map_err(|error| to_ipc(&error, Some(&id)))?;
    state.scheduler.forget_source(&id, purge).await;
    // Its site's session goes with it, as a credential does (ADR-0050).
    if let Ok(sites) = crate::site::state(&app)
        && let Err(error) = sites.forget(&id, true).await
    {
        tracing::warn!(%error, "a deleted source's site session was not removed");
    }
    Ok(())
}

/// Store a credential for a saved source and test it (interfaces §3,
/// "Re-enter").
///
/// Write-only: there is no command that reads one back.
#[tauri::command]
pub async fn set_source_secret<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    id: String,
    secret: SecretInput,
) -> Result<knobas_sync::config::CredentialHealth, IpcError> {
    let state = crate::sources::state(&app)?;
    let health = crud::set_secret(
        &state.pool,
        &state.secrets,
        &state.registry,
        &state.live,
        &id,
        secret,
    )
    .await
    .map_err(|error| to_ipc(&error, Some(&id)))?;
    emit(&app, crate::events::SOURCE_HEALTH, &health);
    // A credential that now works releases the backoff, so the source may be
    // due this instant rather than at the next tick.
    state.scheduler.wake();
    Ok(health)
}

/// *Test connection*, for a draft or for a saved source. **Writes nothing.**
#[tauri::command]
pub async fn test_source<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    draft: SourceDraft,
) -> Result<ConnectionReport, IpcError> {
    let state = crate::sources::state(&app)?;
    let id = draft.source_id.clone();
    crud::test(&state.pool, &state.secrets, &state.registry, draft)
        .await
        .map_err(|error| to_ipc(&error, id.as_deref()))
}

#[tauri::command]
pub async fn credential_health<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
) -> Result<Vec<knobas_sync::config::CredentialHealth>, IpcError> {
    let state = crate::sources::state(&app)?;
    crud::health(&state.pool)
        .await
        .map_err(|error| to_ipc(&error, None))
}

// -- §2.3: sync, status, the run log, diagnostics -----------------------------

/// Start a sync of one source and return its `sync_run.id` **immediately**
/// (P3).
///
/// It does not wait for the run: a network-bound sync behind a command is
/// exactly the UI blocking on a source that §14 forbids. The coarse
/// `sync:state` event fires when the run starts and again when it ends; what
/// the run *did* is read from `list_sync_runs`.
///
/// A source that is already syncing is not started twice -- the id of the run
/// in flight comes back, so a double-clicked *Sync now* is harmless.
///
/// # Why it takes no channel
///
/// P3 asked for one command with an omittable `Option<Channel<SyncProgress>>`.
/// Tauri 2 cannot express that: `Channel` implements `Serialize` and its own
/// `CommandArg` but no `Deserialize`, and the only route from
/// `Option<Channel<_>>` to `CommandArg` is the blanket impl over `Deserialize`,
/// so the wrapped form does not compile. P3's documented fallback is therefore
/// in force, and the evidence is pinned in `crates/knobas-app/tests/it/ipc.rs`:
/// a caller that wants per-item progress attaches a channel with
/// [`watch_sync`] (its twin with a required channel, `sync_now_with_progress`,
/// went with the first-run wizard in ux31).
///
/// # Errors
/// [`IpcErrorCode::NotFound`](crate::IpcErrorCode::NotFound) for a source that
/// does not exist, [`NotReady`](crate::IpcErrorCode::NotReady) while the engine
/// is starting or stopping. A failure of the run *itself* arrives on
/// `sync:state` and in the run log -- by then this command has returned.
#[tauri::command]
pub async fn sync_now<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    source_id: String,
) -> Result<i64, IpcError> {
    let state = crate::sources::state(&app)?;
    state
        .scheduler
        .trigger(&source_id, knobas_sync::SyncTrigger::Manual, None)
        .await
        .map_err(|error| to_ipc(&error.into(), Some(&source_id)))
}

/// Watch the source's run in flight on `progress`, whoever started it (#1384).
///
/// Per-item progress goes on a channel and nowhere else, and only a caller
/// that started or joined a run has one: the source's settings page, opened
/// on a scheduled run, had nothing but `sync:state`. This attaches the channel
/// to the run in flight (the scheduler's join, which the first-run wizard's
/// `sync_now_with_progress` used until ux31 removed both), and answers its run id; the channel then hears the run's remaining
/// progress and its ending. On an idle source it answers `null`, starts
/// nothing and sends nothing.
///
/// There is no detach: the channel is enrolled until the run ends, and a page
/// that leaves stops listening to it. A closed channel never fails the run.
///
/// # Errors
/// [`NotReady`](crate::IpcErrorCode::NotReady) while the engine is starting or
/// stopping.
#[tauri::command]
pub async fn watch_sync<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    source_id: String,
    progress: tauri::ipc::Channel<knobas_sync::SyncProgress>,
) -> Result<Option<i64>, IpcError> {
    let state = crate::sources::state(&app)?;
    let sink = std::sync::Arc::new(crate::sources::progress::ChannelSink::new(&app, progress))
        as std::sync::Arc<dyn knobas_sync::ProgressSink>;
    Ok(state.scheduler.watch(&source_id, sink).await)
}

/// **Backfill** one source: re-read it from the top and rewrite every mirrored
/// item, ignoring the position it has stored.
///
/// Same shape as [`sync_now`] -- the run id comes back immediately (P3) and the
/// run itself is watched on `sync:state` -- and pressing it twice does not
/// start two full re-reads: the second press gets the first one's id.
///
/// This is what makes a *payload widening* reach items nobody has touched. A
/// scheduled run re-fetches what changed upstream, and widening an adapter's
/// field list changes nothing upstream, so without this an issue last edited
/// last year keeps whatever the narrower query stored -- for ever
/// (`knobas_sync::run_backfill`, and issue #32, where Jira's `fields=` gained
/// `parent` and epic membership had to reach every already-mirrored issue).
///
/// It is the longest run a source ever does, and it deliberately does **not**
/// tombstone anything: the reasoning is on `knobas_sync::run_backfill`. It is
/// logged under the `backfill` trigger for that reason, not `manual` -- see
/// [`Scheduler::backfill`](knobas_sync::scheduler::Scheduler::backfill).
///
/// # Errors
/// As [`sync_now`], and [`Conflict`](crate::IpcErrorCode::Conflict) while an
/// ordinary sync of the source is reading (#3135): nothing is started, and the
/// id answered is always a backfill's. [`Unauthorized`](crate::IpcErrorCode::Unauthorized)
/// while a held removal waits for the reader's answer (#3137), also with
/// nothing started.
#[tauri::command]
pub async fn backfill_source<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    source_id: String,
) -> Result<i64, IpcError> {
    let state = crate::sources::state(&app)?;
    state
        .scheduler
        .backfill(&source_id)
        .await
        .map_err(|error| to_ipc(&error.into(), Some(&source_id)))
}

/// Accept the removal a run was held back for (#2702), and start the one run
/// that may carry it out, up to what the reader was shown; the run after that
/// is guarded again. Answers that run's id at once (P3), as [`sync_now`] does,
/// and a second press while it reads is answered with it.
///
/// A held run is logged `unauthorized`, so the scheduler starts no run of
/// the source on its own: the accept starts one, or the reader would press
/// *Sync now* as well. The source's health, with the hold now accepted, goes
/// out on `source:health` before that run starts, and what the run makes of
/// the hold after it ([`Scheduler::accept_tombstones`], #3137).
///
/// `shown` is the hold the page showed, every kind of it: another one may stand
/// by the time of the press, and is not accepted unseen.
///
/// # Errors
/// [`IpcErrorCode::NotFound`](crate::IpcErrorCode::NotFound) for a source
/// with no held run, and for one whose held removal is of other kinds or of
/// more than the page showed, which then goes out on `source:health`;
/// [`Conflict`](crate::IpcErrorCode::Conflict) while another
/// run of it is reading, and then nothing is accepted;
/// [`NotReady`](crate::IpcErrorCode::NotReady) while the engine is starting or
/// stopping.
///
/// [`Scheduler::accept_tombstones`]: knobas_sync::scheduler::Scheduler::accept_tombstones
#[tauri::command]
pub async fn accept_tombstones<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    source_id: String,
    shown: knobas_sync::TombstoneHold,
) -> Result<i64, IpcError> {
    use knobas_sync::scheduler::{Accepted, TriggerError};
    let state = crate::sources::state(&app)?;
    match state.scheduler.accept_tombstones(&source_id, &shown).await {
        Ok(Accepted::Run(run_id)) => Ok(run_id),
        Ok(Accepted::NothingHeld) => Err(IpcError::new(
            crate::IpcErrorCode::NotFound,
            format!("source {source_id:?} has no held run to accept"),
        )),
        Ok(Accepted::Another) => Err(IpcError::new(
            crate::IpcErrorCode::NotFound,
            "what would be removed has changed since this page showed it. Look at the new \
             numbers and press Accept removal again.",
        )
        .with_source(source_id)),
        Err(TriggerError::RunInFlight) => Err(IpcError::new(
            crate::IpcErrorCode::Conflict,
            "a sync is running. Press Accept removal again when it has ended.",
        )
        .with_source(source_id)),
        Err(error) => Err(to_ipc(&error.into(), Some(&source_id))),
    }
}

/// Start a sync for every enabled source that does not need a human. Returns
/// one run id per source it started, in id order.
#[tauri::command]
pub async fn sync_all<R: tauri::Runtime>(app: tauri::AppHandle<R>) -> Result<Vec<i64>, IpcError> {
    let state = crate::sources::state(&app)?;
    state
        .scheduler
        .trigger_all()
        .await
        .map_err(|error| to_ipc(&error.into(), None))
}

/// A role view's *Sync now* (#2106): start or join one incremental run of
/// each enabled source that fills `role`, and answer them, one per source in
/// id order. Who fills the role is the mirror's answer
/// ([`crud::sync_role`]), never the surface's. Like [`sync_now`] it returns
/// as soon as the runs are recorded; each ends on `sync:state`. A role nobody
/// fills, or whose fillers are all turned off, answers no runs.
///
/// # Errors
/// [`NotReady`](crate::IpcErrorCode::NotReady) while the engine is starting
/// or stopping, and when the scheduler is shutting down mid-ask;
/// [`NotFound`](crate::IpcErrorCode::NotFound) when a filler is removed
/// between the read of the role's fillers and its run; `internal` when the
/// database fails, reading the fillers or recording a run.
#[tauri::command]
pub async fn sync_role<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    role: String,
) -> Result<Vec<crate::sources::RoleRun>, IpcError> {
    let state = crate::sources::state(&app)?;
    crud::sync_role(
        &state.pool,
        state.registry.as_ref(),
        &state.scheduler,
        &role,
    )
    .await
    .map_err(|error| to_ipc(&error, None))
}

/// An item's detail's *Refresh* (#2107): read `entity_id` from its source
/// and answer once the refresh has ended, with how it ended
/// ([`crate::sources::refresh::EntityRefresh`]). The refresh tells
/// `item:refreshed` as every refresh does, with no write behind it, unless
/// it found nothing new (a walk that emitted nothing tells nothing).
///
/// `behind` (optional, additive; the pr-state fix, 2026-11-24): a page asks
/// it by itself, not the reader: the repository page walks its repository
/// when it is shown, so a pull request merged at the forge shows there. Its
/// requests go in the background lane (`knobas_http::behind`, ADR-0042),
/// standing aside for a person's reads of the same server.
///
/// # Errors
/// [`NotReady`](crate::IpcErrorCode::NotReady) while the engine is starting
/// or stopping; [`Invalid`](crate::IpcErrorCode::Invalid) for an id that is
/// not an entity's; [`NotFound`](crate::IpcErrorCode::NotFound) for a
/// namespace no source is configured for.
#[tauri::command]
pub async fn refresh_entity<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    entity_id: String,
    behind: Option<bool>,
) -> Result<crate::sources::refresh::EntityRefresh, IpcError> {
    let state = crate::sources::state(&app)?;
    let read = crate::sources::refresh::of_reader(&state.scheduler, &entity_id);
    if behind == Some(true) {
        knobas_http::behind(read).await
    } else {
        let answer = read.await?;
        if matches!(
            answer,
            crate::sources::refresh::EntityRefresh::Refreshed
                | crate::sources::refresh::EntityRefresh::Gone
        ) {
            state.live.forget_entity(&entity_id).await;
        }
        Ok(answer)
    }
}

/// The scopes knobas looks at again now, after a branch moved (ADR-0064
/// rule 2, #2585): each repository's bounded schedule and the sides it still
/// looks for, oldest first. `looking:again` tells each change; this is what
/// a page opened during a schedule reads first, so it says *Looking for new
/// builds…* too. Empty while nothing is looked at.
///
/// # Errors
/// [`NotReady`](crate::IpcErrorCode::NotReady) while the engine is starting
/// or stopping.
#[tauri::command]
pub async fn looking_again<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
) -> Result<Vec<knobas_sync::scheduler::LookingAgain>, IpcError> {
    let state = crate::sources::state(&app)?;
    Ok(crate::sources::look_again::looking(&state.scheduler))
}

/// What every source is doing, and when it goes next.
///
/// The authoritative read: `sync:state` events are a hint that something moved
/// (and may be missed while the webview is still mounting -- roadmap §4 gotcha
/// 9), this is the truth. Call it on mount.
#[tauri::command]
pub async fn sync_status<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
) -> Result<Vec<knobas_sync::SourceSyncStatus>, IpcError> {
    let state = crate::sources::state(&app)?;
    knobas_sync::scheduler::status_all(&state.pool)
        .await
        .map_err(|error| to_ipc(&crate::sources::SourcesError::Db(error), None))
}

/// The per-source sync log the diagnostics view reads (§3): errors, durations
/// (`finished_at - started_at`), item counts. `source_id: None` spans every
/// source.
#[tauri::command]
pub async fn list_sync_runs<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    source_id: Option<String>,
    limit: u32,
) -> Result<Vec<knobas_sync::run_log::SyncRunRow>, IpcError> {
    let state = crate::sources::state(&app)?;
    knobas_sync::run_log::list(
        &state.pool,
        source_id.as_deref(),
        i64::from(limit.min(super::ROW_CEILING)),
    )
    .await
    .map_err(|error| {
        to_ipc(
            &crate::sources::SourcesError::Db(error),
            source_id.as_deref(),
        )
    })
}

#[tauri::command]
pub async fn db_stats<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
) -> Result<knobas_sync::stats::DbStats, IpcError> {
    let state = crate::sources::state(&app)?;
    knobas_sync::stats::db_stats(&state.pool)
        .await
        .map_err(|error| to_ipc(&crate::sources::SourcesError::Db(error), None))
}

/// Rebuild the FTS index (§3, the diagnostics view's *Re-index* button).
#[tauri::command]
pub async fn reindex_fts<R: tauri::Runtime>(app: tauri::AppHandle<R>) -> Result<(), IpcError> {
    let state = crate::sources::state(&app)?;
    knobas_sync::stats::reindex_fts(&state.pool)
        .await
        .map_err(|error| to_ipc(&crate::sources::SourcesError::Db(error), None))
}

// -- The write queue (issue #42) ----------------------------------------------
//
// Here rather than in a module of their own: the `commands/` + `ipc/` layout is
// frozen, and the queue exists because a *source* cannot accept a write. Its
// reads and its three user decisions belong beside the source's own commands.
//
// Every body forwards, like the rest of this file: the store is
// `knobas_core::write_queue` and the flush loop is `knobas_sync::write_queue`,
// both of which have their own batteries. The one real decision -- what an
// amendment may change -- lives in `crate::sources::write_queue`, where a test
// can reach it; the `Option -> conflict` mappings below only translate
// "nothing matched" into the caller's vocabulary.

/// Every write knobas still owes a source, newest first.
///
/// Pending, **held** and refused alike -- `CONTEXT.md` calls the whole queue
/// pending writes and a held write "a pending write whose target changed", so
/// this is the list that glossary names. Each row carries its own `state`,
/// which is what the panel tells them apart by.
///
/// The authoritative read. There is no `write:queued` event and deliberately
/// so: every queue transition already writes an activity line, so the shell
/// refreshes on `activity:new` rather than on a second channel saying the same
/// thing.
///
/// # Errors
/// [`IpcErrorCode::NotReady`](crate::IpcErrorCode::NotReady) before bring-up;
/// `internal` if the read fails.
#[tauri::command]
pub async fn pending_writes<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
) -> Result<Vec<knobas_core::write_queue::QueuedWrite>, IpcError> {
    let state = crate::sources::state(&app)?;
    Ok(knobas_core::write_queue::open(&state.pool).await?)
}

/// How many writes are waiting, how many need a decision, how many were
/// refused.
///
/// Three numbers rather than one, because the shell has to say that something
/// needs a *decision* rather than patience: a single total would let "3
/// waiting" absorb a held write, which is the one thing the badge exists to
/// prevent.
///
/// # Errors
/// As [`pending_writes`].
#[tauri::command]
pub async fn write_queue_counts<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
) -> Result<knobas_core::write_queue::QueueCounts, IpcError> {
    let state = crate::sources::state(&app)?;
    Ok(knobas_core::write_queue::counts(&state.pool).await?)
}

/// Flush the queue now: one source, or every source when `source_id` is
/// `None`.
///
/// *I know the source is back, do not make me wait out a schedule* (story 10).
/// The scheduler's own tick already does this every few seconds, so this is
/// impatience rather than necessity -- which is why it cannot fail for a
/// source that is still down: a write that cannot go simply stays queued, with
/// its reason updated. It is also the one thing besides a new credential that
/// sends a write the source refused the credential for (#1628), once per
/// press.
///
/// **It cannot release a held write.** A flush does not decide anything on the
/// user's behalf; [`apply_held_write`] is the only thing that moves one.
///
/// # Errors
/// [`IpcErrorCode::NotReady`](crate::IpcErrorCode::NotReady) before bring-up,
/// or if knobas quit while a write was at the source (#1932): it is held
/// until the source has been checked. `internal` if the queue's own reads or
/// writes fail.
#[tauri::command]
pub async fn flush_writes<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    source_id: Option<String>,
) -> Result<(), IpcError> {
    let state = crate::sources::state(&app)?;
    crate::sources::write_queue::flush_now(&state, source_id).await
}

/// *I know, and I still mean it* (story 13): release a held write and send it.
///
/// The version the user was shown becomes the version the write is measured
/// against, so the flush that follows sends it rather than holding it on the
/// same change again. A change arriving **after** they looked holds it again,
/// deliberately -- what they consented to overwrite is what they saw.
///
/// # Errors
/// `conflict` if the write is not held: it settled, or somebody else acted on
/// it, while the panel was open; `not_ready` if knobas quit while the write
/// was at the source (#1932): it is held until the source has been checked.
#[tauri::command]
pub async fn apply_held_write<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    id: i64,
) -> Result<(), IpcError> {
    let state = crate::sources::state(&app)?;
    crate::sources::write_queue::apply_anyway(&state.scheduler, id).await
}

/// *Edit and send* (story 15): replace a held or refused write's payload with
/// one the user has just written.
///
/// `payload` is the row's own `payload`, edited -- the same serialized
/// `WriteOp` that came back from [`pending_writes`]. It is **decoded before it
/// is stored**, so a payload the SPI cannot read is `invalid` here rather than
/// an undecodable row discovered at flush time.
///
/// Two things it may not change, and both refusals are the point rather than
/// paranoia: **the operation** and **the target**. Turning a queued comment
/// into a transition, or repointing it at another ticket, is a different write
/// from the one the user reviewed -- and it would inherit that write's place in
/// its entity's queue and its snapshot. Queue a new write instead.
///
/// # Errors
/// `invalid` if the payload is not a write op, or names a different op or
/// target; `not_found` if no write carries `id`; `conflict` if the write has
/// already settled; `not_ready` if knobas quit while the write was at the
/// source (#1932): it is held until the source has been checked.
#[tauri::command]
pub async fn amend_write<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    id: i64,
    payload: serde_json::Value,
) -> Result<(), IpcError> {
    let state = crate::sources::state(&app)?;
    crate::sources::write_queue::amend(&state.scheduler, id, payload).await
}

/// Withdraw a write -- cancelling a pending one (story 7) or conceding a held
/// one (story 14) are the same act on the same row.
///
/// The row is kept, tombstoned: the activity stream refers to it, and "it was
/// discarded" and "it never existed" are different answers.
///
/// Withdrawing a worklog's write also gives its afternoon back -- the local
/// copy goes and the blocks it covered are knobas' own again, so the week's
/// *unlogged* and *Log all* both offer the time once more (#328).
///
/// # Errors
/// `conflict` if there was nothing open left to withdraw.
#[tauri::command]
pub async fn discard_write<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    id: i64,
) -> Result<(), IpcError> {
    let state = crate::sources::state(&app)?;
    knobas_sync::write_queue::discard(state.scheduler.deps(), id)
        .await
        .map_err(IpcError::internal)?
        .map(|_| ())
        .ok_or_else(|| IpcError::conflict(format!("write {id} has already settled")))
}

/// Emit one event, best effort.
///
/// A webview that is not listening is not a failure of the operation that just
/// succeeded -- the credential is stored either way, and `credential_health()`
/// is the authoritative read.
fn emit<R: tauri::Runtime, T: serde::Serialize>(
    app: &tauri::AppHandle<R>,
    name: &'static str,
    payload: T,
) {
    crate::events::emit(app, None, name, payload);
}

#[cfg(test)]
mod tests {
    /// The frontend mirror of this module's commands, read at compile time.
    const MIRROR: &str = include_str!("../../../../app/src/lib/ipc/sources.ts");

    /// The mirror sends the source's `id` and `on`, the arguments' names
    /// (#2440): a mirror sending anything else arrives with a value missing.
    #[test]
    fn the_mirror_sends_which_source_runs_embedded_html() {
        let set = crate::commands::mirror::invocation(MIRROR, "set_run_embedded_html");
        let keys = crate::commands::mirror::keys(set);
        assert!(keys.contains(&"id") && keys.contains(&"on"), "{set}");
        let read = crate::commands::mirror::invocation(MIRROR, "run_embedded_html");
        assert!(
            crate::commands::mirror::keys(read).contains(&"id"),
            "{read}"
        );
    }

    /// The mirror sends a loose file's reads by their arguments' names
    /// (#2843): the whole loose file the view named, not its key and path.
    /// A save sends the version's place in its chain too (#2869).
    #[test]
    fn the_mirror_sends_a_loose_file_whole() {
        use crate::commands::mirror::{invocation, keys};
        for (command, args) in [
            ("loose_bytes", &["sourceId", "at", "file"][..]),
            ("loose_piped", &["sourceId", "at", "file", "steps"]),
            (
                "loose_piped_save",
                &["sourceId", "at", "file", "steps", "name", "version"],
            ),
        ] {
            assert_eq!(keys(invocation(MIRROR, command)), args, "{command}");
        }
    }

    /// `loose_bytes`' raw answer is one line of the outcome's JSON, then the
    /// bytes, none for an outcome that has none (#2843).
    #[test]
    fn a_loose_read_is_framed_as_its_outcome_s_line_then_its_bytes() {
        use super::{LooseRead, framed};
        for (read, bytes, wire) in [
            (
                LooseRead::Read,
                &b"<a/>"[..],
                &b"{\"outcome\":\"read\"}\n<a/>"[..],
            ),
            (
                LooseRead::Kept {
                    at: "2026-12-01T11:58:20Z".into(),
                },
                b"\n",
                b"{\"outcome\":\"kept\",\"at\":\"2026-12-01T11:58:20Z\"}\n\n",
            ),
            (
                LooseRead::TooLarge {
                    size: Some(60),
                    cap: Some(50),
                },
                b"",
                b"{\"outcome\":\"too_large\",\"size\":60,\"cap\":50}\n",
            ),
            (
                LooseRead::TooLarge {
                    size: None,
                    cap: None,
                },
                b"",
                b"{\"outcome\":\"too_large\",\"size\":null,\"cap\":null}\n",
            ),
            (LooseRead::Gone, b"", b"{\"outcome\":\"gone\"}\n"),
        ] {
            assert_eq!(
                String::from_utf8_lossy(&framed(&read, bytes).unwrap()),
                String::from_utf8_lossy(wire),
                "{read:?}"
            );
        }
    }

    /// **`delete_source` tells the scheduler the source is gone** (#119).
    ///
    /// A source scan for the same reason as the one above: a
    /// `#[tauri::command]` body cannot be called from a test, so the only place
    /// this one line can be checked is here. It is worth checking because
    /// losing it is silent -- everything still compiles, the delete still
    /// works, and the cost only shows up when somebody adds a source back under
    /// the deleted one's id and its page describes a run that belonged to
    /// the source they threw away. `Scheduler::forget_source` and
    /// its own tests live in `knobas-sync`; this pins that it is *called*.
    #[test]
    fn deleting_a_source_tells_the_scheduler_to_forget_it() {
        let body = body_of(include_str!("sources.rs"), "pub async fn delete_source")
            .expect("delete_source is not in this file any more");
        assert!(
            body.contains("scheduler.forget_source("),
            "delete_source must tell the scheduler, or a source added again \
             under this id inherits the deleted one's run entry -- and with it \
             the run a watcher of the new source is served (#119, ADR-0005)"
        );
        assert_eq!(
            forget_arguments(&body),
            Some("&id, purge".to_owned()),
            "the forget has to carry what the delete was asked to do with the \
             mirror. Without it a source deleted with `purge_items` while a \
             sync of it was in flight gets its items -- and its cleared \
             tombstones -- written back by that run, live in `sync.live_item` \
             for ever (#127)"
        );
        assert!(
            body.contains("Purge::from(purge_items)"),
            "...and the intent has to be derived from *this* command's \
             `purge_items`, not a constant that happens to type-check"
        );
    }

    /// The argument list of the `forget_source(` call in a body, or `None` if
    /// there is no such call.
    ///
    /// Text, because a `#[tauri::command]` body cannot be called from a test
    /// and the argument is the whole of what #127 added here: the call was
    /// already present and already green before the purge intent rode along
    /// with it, so "is it called?" cannot notice the intent going missing.
    fn forget_arguments(body: &str) -> Option<String> {
        let at = body.find("forget_source(")? + "forget_source(".len();
        let rest = &body[at..];
        let end = rest.find(')')?;
        Some(rest[..end].to_owned())
    }

    /// **`add_source` voids a purge the scheduler still owes that id** (#127).
    ///
    /// The other end of the same in-memory intent, and the same reason for a
    /// source scan: the body is a `#[tauri::command]`. Losing this line is
    /// silent and worse than the defect it guards -- a source deleted with
    /// `purge_items` and added straight back under the same id would have its
    /// **new** mirror purged the moment the old source's run settled, with
    /// nothing on screen to say why.
    #[test]
    fn adding_a_source_voids_a_purge_the_scheduler_still_owes_that_id() {
        assert!(
            body_of(include_str!("sources.rs"), "pub async fn add_source")
                .expect("add_source is not in this file any more")
                .contains("scheduler.source_added("),
            "add_source must tell the scheduler the id has changed hands, or a \
             purge armed for the source that used to hold it fires over this \
             one's first sync (#127)"
        );
    }

    /// From a function's declaration to the start of the next item, comments
    /// stripped. Crude on purpose: it only has to be narrower than the file.
    ///
    /// **The signature has to start a line**, and that is what keeps this
    /// honest rather than merely narrow. The same text also appears in this
    /// file quoted inside the literals the test above drives this over -- one
    /// of which makes the very call the scan looks for -- so a plain `find`
    /// would land on one of those the moment the real item was renamed away,
    /// and the guard would pass green over a command that no longer exists.
    /// `None` instead, which its caller turns into a failure.
    ///
    /// The attribute above the item is deliberately *not* part of the anchor:
    /// `#[tauri::command]` written anywhere in `src/commands/**`, string
    /// literals included, is a command declaration as far as
    /// `tests/it/wiring.rs::every_command_is_in_the_handler_list` is concerned.
    fn body_of(source: &str, signature: &str) -> Option<String> {
        let code = strip_line_comments(source);
        let at = code
            .match_indices(signature)
            .map(|(at, _)| at)
            .find(|at| *at == 0 || code[..*at].ends_with('\n'))?;
        let rest = &code[at + signature.len()..];
        let end = ["\npub ", "\n#["]
            .iter()
            .filter_map(|marker| rest.find(marker))
            .min()
            .unwrap_or(rest.len());
        Some(rest[..end].to_owned())
    }

    /// Doc comments only -- the forbidden spelling appears in prose above, and
    /// nowhere in a string literal in this file.
    fn strip_line_comments(source: &str) -> String {
        source
            .lines()
            .filter(|line| {
                let trimmed = line.trim_start();
                !trimmed.starts_with("//")
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Every command this module registers is invoked by that name from the
    /// mirror, and every command the mirror invokes is registered -- the pin
    /// its six siblings carry (#1324).
    ///
    /// A `#[tauri::command]` is addressed by a *string*, so a rename on one
    /// side is no compile error anywhere: it is a Sources pane that rejects
    /// with Tauri's own "command not found" the first time it asks. The list
    /// is read off `lib.rs`'s handler barrel, and only `invoke<..>("name"`
    /// call sites count, so a doc comment naming a command stands in for
    /// nothing (#1984).
    #[test]
    fn the_mirror_invokes_the_commands_by_their_registered_names() {
        crate::commands::mirror::assert_mirrors(
            "sources",
            MIRROR,
            "app/src/lib/ipc/sources.ts",
            36,
        );
    }

    /// A later file at one path saves under its count before its ending
    /// (#2869, #2891): the first dot of the last part, past a leading
    /// one, so a chain's endings stay whole; the first version, and one with
    /// no place, keeps the plain name.
    #[test]
    fn a_counted_name_takes_the_count_before_its_ending() {
        let cases = [
            ("statusIn.json", None, "statusIn.json"),
            ("statusIn.json", Some(1), "statusIn.json"),
            ("statusIn.json", Some(2), "statusIn-2.json"),
            ("statusIn.json.gz", Some(3), "statusIn-3.json.gz"),
            ("invoiceOut", Some(2), "invoiceOut-2"),
            (".env", Some(2), ".env-2"),
            (".env.local", Some(2), ".env-2.local"),
            (
                "Shipping/v1.2/statusIn.json",
                Some(2),
                "Shipping/v1.2/statusIn-2.json",
            ),
        ];
        for (name, version, want) in cases {
            assert_eq!(super::counted(name, version), want, "{name} at {version:?}");
        }
    }

    /// A name with no ending takes its content type's (#2891), with no steps
    /// or with ones that change the encoding alone; a name that has one keeps
    /// it, and after any other step the type is nobody's to know.
    #[test]
    fn a_name_with_no_ending_takes_its_content_type_s() {
        use crate::file_pipeline::{Charset, PipeStep};
        let charset = [PipeStep::Charset {
            charset: Charset::Windows1252,
        }];
        let cases = [
            (
                "Shipping/orderXml",
                &[][..],
                Some("application/xml"),
                "Shipping/orderXml.xml",
            ),
            (
                "Shipping/orderXml",
                &[],
                Some("Text/XML; charset=utf-8"),
                "Shipping/orderXml.xml",
            ),
            (
                "a.b/orderXml",
                &charset,
                Some("application/soap+xml"),
                "a.b/orderXml.xml",
            ),
            ("photo", &[], Some("image/png"), "photo.png"),
            ("orderXml", &[], None, "orderXml"),
            ("orderXml", &[], Some("application/x-own"), "orderXml"),
            ("order.txt", &[], Some("application/xml"), "order.txt"),
            (
                "statusIn",
                &[PipeStep::Gunzip],
                Some("application/gzip"),
                "statusIn",
            ),
        ];
        for (name, steps, content_type, want) in cases {
            assert_eq!(
                super::named_by_type(name, steps, content_type, b""),
                want,
                "{name} of {content_type:?}"
            );
        }
    }

    /// #2901: what a chain took out of a message, with no ending and no type
    /// known, takes the ending its first bytes show, as the viewer names it.
    #[test]
    fn a_chain_s_output_with_no_ending_is_named_by_its_first_bytes() {
        use crate::file_pipeline::PipeStep;
        let chain = [
            PipeStep::Xpath {
                expression: "//attachment/text()".to_owned(),
            },
            PipeStep::Base64Decode,
        ];
        let named =
            |name, head: &[u8]| super::named_by_type(name, &chain, Some("application/xml"), head);
        assert_eq!(
            named("Shipping/invoiceOut", b"%PDF-1.4\n"),
            "Shipping/invoiceOut.pdf"
        );
        assert_eq!(named("scan", b"\x89PNG\r\n\x1a\n"), "scan.png");
        assert_eq!(
            named("Shipping/invoiceOut", b"SGVsbG8="),
            "Shipping/invoiceOut"
        );
        assert_eq!(named("invoice.bin", b"%PDF-1.4"), "invoice.bin");
        // The viewer's `sniffBytes` words: a WebP is a RIFF file, a GIF says its version.
        assert_eq!(named("still", b"RIFF\0\0\0\0WEBPVP8 "), "still.webp");
        assert_eq!(named("note", b"xxxxxxxxWEBP"), "note");
        assert_eq!(named("anim", b"GIF89a\x01\0"), "anim.gif");
        assert_eq!(named("gift", b"GIF8 card"), "gift");
        // The bytes as read, or read as another character set, keep the
        // name #2891 gives them: only a chain's output is named by its bytes.
        let as_read = |steps: &[PipeStep]| {
            super::named_by_type("Shipping/orderXml", steps, None, b"\x1f\x8b\x08")
        };
        assert_eq!(as_read(&[]), "Shipping/orderXml");
        assert_eq!(
            as_read(&[PipeStep::Charset {
                charset: crate::file_pipeline::Charset::Windows1252
            }]),
            "Shipping/orderXml"
        );
    }
}

/// Each expiring kind of source `source_id` with each resting state's keep
/// time (#2752, ADR-0068): what its page in Settings lists. Empty for a
/// source of an adapter with no expiring kind.
///
/// # Errors
///
/// `not_found` for a source id no source is configured under;
/// [`IpcErrorCode::NotReady`](crate::IpcErrorCode::NotReady) before bring-up.
#[tauri::command]
pub async fn source_keeps<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    source_id: String,
) -> Result<Vec<crate::sources::keeps::KindKeeps>, IpcError> {
    let state = crate::sources::state(&app)?;
    crate::sources::keeps::source_keeps(&state.pool, state.registry.as_ref(), &source_id)
        .await
        .map_err(|error| crate::sources::to_ipc(&error, Some(&source_id)))
}

/// Set how long source `source_id` keeps `state` of `kind`, or put it back
/// to the adapter's suggestion with `null` (#2752), and answer its keep
/// times after it. The next run applies it.
///
/// # Errors
///
/// `not_found` for an unknown source; `invalid` for a state that does not
/// rest; [`IpcErrorCode::NotReady`](crate::IpcErrorCode::NotReady) before
/// bring-up.
#[tauri::command]
pub async fn set_source_keep<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    source_id: String,
    kind: String,
    state: String,
    keep: Option<knobas_source::expiry::Keep>,
) -> Result<Vec<crate::sources::keeps::KindKeeps>, IpcError> {
    let sources = crate::sources::state(&app)?;
    crate::sources::keeps::set_source_keep(
        &sources.pool,
        sources.registry.as_ref(),
        &source_id,
        &kind,
        &state,
        keep,
    )
    .await
    .map_err(|error| crate::sources::to_ipc(&error, Some(&source_id)))
}

/// The keep times for parent `parent` (an entity id) of source `source_id`,
/// and for each group seen under it, per expiring kind under it (#2753):
/// what the adapter page's *Keep finished…* dialog lists.
///
/// # Errors
///
/// `not_found` for an unknown source or a parent it does not hold;
/// [`IpcErrorCode::NotReady`](crate::IpcErrorCode::NotReady) before bring-up.
#[tauri::command]
pub async fn parent_keeps<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    source_id: String,
    parent: String,
) -> Result<Vec<crate::sources::keeps::ParentKindKeeps>, IpcError> {
    let state = crate::sources::state(&app)?;
    crate::sources::keeps::parent_keeps(&state.pool, state.registry.as_ref(), &source_id, &parent)
        .await
        .map_err(|error| crate::sources::to_ipc(&error, Some(&source_id)))
}

/// Set how long parent `parent`, or the group `group` inside it, keeps
/// `state` of `kind`, or put it back to inherit with `null` (#2753), and
/// answer the parent's keep times after it. The next run applies it.
///
/// # Errors
///
/// `not_found` for an unknown source or parent; `invalid` for a kind not
/// under the parent, a state that does not rest or a blank group;
/// [`IpcErrorCode::NotReady`](crate::IpcErrorCode::NotReady) before bring-up.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn set_parent_keep<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    source_id: String,
    parent: String,
    group: Option<String>,
    kind: String,
    state: String,
    keep: Option<knobas_source::expiry::Keep>,
) -> Result<Vec<crate::sources::keeps::ParentKindKeeps>, IpcError> {
    let sources = crate::sources::state(&app)?;
    crate::sources::keeps::set_parent_keep(
        &sources.pool,
        sources.registry.as_ref(),
        &source_id,
        &parent,
        group.as_deref(),
        &kind,
        &state,
        keep,
    )
    .await
    .map_err(|error| crate::sources::to_ipc(&error, Some(&source_id)))
}
