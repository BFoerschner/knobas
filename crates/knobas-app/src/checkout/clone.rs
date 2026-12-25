//! *Clone*: the one writing git command knobas runs (#823, ADR-0023).
//!
//! `git clone` into a new folder, `<clones root>/<repository name>`, in the
//! background, with progress on [`crate::events::CLONE_PROGRESS`] and a way to
//! stop it that removes the half-made folder. The checks, the URL, the argument
//! list and the reading of git's output are
//! [`knobas_core::checkout::clone`]'s; this is the database, the folder and the
//! process.
//!
//! # ADR-0023, rule by rule
//!
//! - **No shell.** git runs as an argument list built by
//!   [`clone::clone_args`], with `--` before the URL and the folder.
//! - **The URL is built, never taken from the mirror**: an address a person
//!   typed into the repository's source -- its `base_url`, or a config value,
//!   whichever its adapter answers the code-host read `clone_urls` with
//!   ([`SourceDescriptor::clone_from`](knobas_source::SourceDescriptor::clone_from),
//!   #1197) -- plus the repository's full name, checked by
//!   [`clone::FullName::parse`]. Any code-host source clones; Gitea answers
//!   its `base_url`. The repository's mirrored `web_url` never reaches git.
//! - **Only https and ssh**: the address's scheme, and git's `protocol.*`
//!   flags. Inherited `GIT_ALLOW_PROTOCOL` and `GIT_CONFIG_*` would override
//!   those flags, so they are removed from git's environment.
//! - **Always a new folder.** knobas makes `<clones root>/<name>` itself with
//!   `create_dir`, which fails if anything is there, and git clones into it.
//!   So the folder a failure or a stop removes is always one this run made. A
//!   folder already there is adopted if it is a clone of this repository and
//!   refused otherwise.
//! - **No credentials from knobas.** git uses the person's ssh agent or
//!   credential helper. `GIT_TERMINAL_PROMPT=0` makes a missing credential a
//!   failure git reports instead of a prompt nobody can answer.
//! - **Cancellable**, by [`stop`], and by the quit ([`stop_all`], #1633), which
//!   removes the half-made folder the same way.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde::Serialize;
use sqlx::PgPool;
use tokio::io::AsyncReadExt;
use tokio::sync::oneshot;

use knobas_core::checkout::{self as core_checkout, clone};
use knobas_core::entity::EntityRef;
use knobas_sync::scheduler::AdapterRegistry;

use crate::IpcError;

use super::working_tree::{self, PROTOCOL_VARIABLES, REPOSITORY_VARIABLES};

/// At most one progress event per this long, per clone, besides one on each
/// change of step. `activity:new`'s rate, and for its reason: events carry
/// coarse state, never a stream.
pub const PROGRESS_EVERY: Duration = Duration::from_secs(1);

/// What one clone reports while it runs and when it ends.
///
/// The `clone:progress` payload (#823): the repo entity being cloned, the
/// folder, and its state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct CloneEvent {
    /// The repo entity being cloned (a branch's repository when a branch was
    /// asked about).
    pub entity_id: String,
    /// The folder it is cloning into.
    pub path: String,
    #[serde(flatten)]
    pub state: CloneState,
}

/// Where a clone is.
///
/// - `progress`: Running: git's step, and the whole clone from 0 to 100.
/// - `done`: Finished; the scan now finds the folder.
/// - `failed`: git failed. `reason` is git's own line
///   (`clone::failure_reason`); `removed` says whether the half-made folder is
///   gone.
/// - `stopped`: Stopped by [`stop`]. `removed` says whether the folder is gone.
///
/// Issue #823.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(tag = "state", rename_all = "snake_case")]
#[ts(export_to = "entity.ts")]
pub enum CloneState {
    Progress {
        phase: String,
        percent: u8,
    },
    Done,
    Failed {
        reason: String,
        cause: FailureCause,
        removed: bool,
    },
    Stopped {
        removed: bool,
    },
}

/// [`clone::FailureCause`], on the wire.
///
/// - `auth`: git could not sign in with the person's own credentials.
/// - `disk_full`: The disk is full.
/// - `other`: The network, the server, or anything else; the reason says which.
///
/// Why a clone failed (#823).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "entity.ts", rename = "CloneFailureCause")]
pub enum FailureCause {
    Auth,
    DiskFull,
    Other,
}

impl From<clone::FailureCause> for FailureCause {
    fn from(cause: clone::FailureCause) -> Self {
        match cause {
            clone::FailureCause::Auth => Self::Auth,
            clone::FailureCause::DiskFull => Self::DiskFull,
            clone::FailureCause::Other => Self::Other,
        }
    }
}

/// What `clone_repo` answers.
///
/// - `cloning`: The clone started, or was already running; events follow.
/// - `adopted`: The folder was already a clone of this repository; nothing ran.
/// - `stopped`: A running clone was stopped. `removed` says whether the
///   half-made folder is gone.
/// - `not_cloning`: A stop was asked for and no clone of this repository was
///   running.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(tag = "status", rename_all = "snake_case")]
#[ts(export_to = "entity.ts")]
pub enum CloneAnswer {
    Cloning { path: String },
    Adopted { path: String },
    Stopped { path: String, removed: bool },
    NotCloning,
}

/// Where [`CloneEvent`]s go: the Tauri bridge in the app, a list in a test.
pub trait CloneEvents: Send + Sync {
    /// One clone's progress, or how it ended.
    fn clone_progress(&self, event: CloneEvent);
}

/// The clones running in this process, by repo entity id.
#[derive(Default)]
pub struct Clones {
    running: Mutex<HashMap<String, Running>>,
    /// Set by [`stop_all`]: no clone starts after the quit has stopped the
    /// running ones. Written and read under `running`'s lock, so a start
    /// either has its entry in the map the quit empties or is refused.
    closed: AtomicBool,
    /// The git a test runs in place of the one on `PATH`, and its [`HELPERS_PATIENCE`].
    stand_in: Option<(PathBuf, Duration)>,
}

struct Running {
    /// Which start this entry belongs to, so a start that gives up removes its
    /// own entry and never a later one's.
    run: u64,
    path: PathBuf,
    /// Sent a reply channel to stop the clone. The runner answers whether the
    /// folder is gone, or `None` when git had already finished. Taken by the
    /// first [`stop`]; the entry itself stays until the folder is removed, so
    /// no start can make the folder again while a removal is still running.
    stop: Option<oneshot::Sender<Reply>>,
}

/// The runner's answer to a stop: whether the folder is gone, or `None` when
/// the clone had already finished and was kept.
type Reply = oneshot::Sender<Option<bool>>;

impl Clones {
    /// The one registry the app manages, which its command and the quit use.
    #[must_use]
    pub fn global() -> Arc<Clones> {
        static GLOBAL: LazyLock<Arc<Clones>> = LazyLock::new(Arc::default);
        Arc::clone(&GLOBAL)
    }

    /// A registry of its own whose clones run `git`, for a test that stands in for it. A
    /// stop waits for `helpers` in place of [`HELPERS_PATIENCE`].
    #[cfg(feature = "test-util")]
    #[must_use]
    pub fn with_git(git: PathBuf, helpers: Duration) -> Arc<Clones> {
        Arc::new(Clones {
            stand_in: Some((git, helpers)),
            ..Clones::default()
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Running>> {
        self.running.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Remove `repo_id`'s entry if it is still run `run`'s.
    fn release(&self, repo_id: &str, run: u64) {
        let mut running = self.lock();
        if running.get(repo_id).is_some_and(|entry| entry.run == run) {
            running.remove(repo_id);
        }
    }
}

/// Start cloning `entity_id`'s repository, or answer why not.
///
/// A repo or a branch (its repository is cloned). A second start while one is
/// running answers [`CloneAnswer::Cloning`] again and starts nothing.
///
/// # Errors
///
/// [`Invalid`](crate::IpcErrorCode::Invalid) for an address that is not a
/// repo or branch, a repository whose source's adapter is not installed or
/// answers no address to clone from, a name or address ADR-0023 refuses, no
/// clones root (or a relative one), or no git;
/// [`NotFound`](crate::IpcErrorCode::NotFound) if the mirror does not hold it
/// or its source is gone;
/// [`Conflict`](crate::IpcErrorCode::Conflict) if the folder exists and is not
/// a clone of this repository, or another repository of the same name is
/// cloning into it;
/// [`NotReady`](crate::IpcErrorCode::NotReady) once the quit has stopped the
/// running clones ([`stop_all`]);
/// [`Internal`](crate::IpcErrorCode::Internal) for a query or filesystem
/// failure, or a blocking task that did not finish.
pub async fn start(
    pool: &PgPool,
    registry: &dyn AdapterRegistry,
    clones: &Arc<Clones>,
    events: Arc<dyn CloneEvents>,
    entity_id: &str,
) -> Result<CloneAnswer, IpcError> {
    start_with(pool, registry, clones, events, entity_id, &clone::PROTOCOLS).await
}

/// [`start`], admitting `protocols` instead of https and ssh.
///
/// **Tests only**, behind `test-util` for `AppState::over_pool`'s reason: the
/// testenv Gitea speaks plain http, and a test that clones a local folder
/// needs `file`. The production list is pinned by `knobas_core`'s
/// `the_argument_list_is_the_adrs`, and `tests/it/clone_ipc.rs` shows git
/// itself refusing what [`start`] passes it.
#[cfg(feature = "test-util")]
pub async fn start_admitting(
    pool: &PgPool,
    registry: &dyn AdapterRegistry,
    clones: &Arc<Clones>,
    events: Arc<dyn CloneEvents>,
    entity_id: &str,
    protocols: &[&str],
) -> Result<CloneAnswer, IpcError> {
    start_with(pool, registry, clones, events, entity_id, protocols).await
}

/// Stop the running clone of `entity_id`'s repository and remove its folder.
///
/// Answers once the folder is gone (or could not be removed, which `removed`
/// says), and [`CloneAnswer::NotCloning`] when nothing was running or git
/// finished before the stop reached it.
///
/// # Errors
///
/// [`Invalid`](crate::IpcErrorCode::Invalid) for an address that is not a
/// repo or branch; [`NotFound`](crate::IpcErrorCode::NotFound) if the mirror
/// holds neither it nor its repository.
pub async fn stop(
    pool: &PgPool,
    clones: &Arc<Clones>,
    entity_id: &str,
) -> Result<CloneAnswer, IpcError> {
    let repo_id = repo_id(pool, entity_id).await?;
    let (path, sender) = {
        let mut running = clones.lock();
        // No entry, or one a stop already took: nothing more to stop.
        let Some(entry) = running.get_mut(&repo_id) else {
            return Ok(CloneAnswer::NotCloning);
        };
        let Some(sender) = entry.stop.take() else {
            return Ok(CloneAnswer::NotCloning);
        };
        (entry.path.clone(), sender)
    };
    let (reply, removed) = oneshot::channel();
    if sender.send(reply).is_err() {
        // The runner ended between the lookup and the send: the clone is
        // finished or failed, and its own event says which.
        return Ok(CloneAnswer::NotCloning);
    }
    let removed = match removed.await {
        Ok(Some(removed)) => removed,
        Ok(None) => return Ok(CloneAnswer::NotCloning),
        // The start gave up before its runner existed. A folder that cannot
        // be looked at reads as gone.
        Err(_) => !tokio::fs::try_exists(&path).await.unwrap_or(false),
    };
    Ok(CloneAnswer::Stopped {
        path: path.to_string_lossy().into_owned(),
        removed,
    })
}

/// How long the quit waits for the running clones to be stopped and their
/// folders removed, all at once: [`HELPERS_PATIENCE`], and as long again for
/// [`remove`], which tries for up to five seconds where nobody waits for it.
const STOP_ALL_PATIENCE: Duration = Duration::from_secs(6);

/// Stop every running clone and remove its half-made folder, as [`stop`]
/// does, and start none after: the quit's (#1633, IPC-10). Without it the
/// runtime's end dropped the runners, git died with them (`kill_on_drop`),
/// and the folder stayed for the next *Clone* to refuse as a clone that did
/// not finish.
///
/// It waits until no clone is left in the registry, which holds each until its folder is
/// dealt with: also one that a [`stop`] before the quit is still waiting for, and one
/// that failed and is being removed (#3216).
///
/// Bounded by [`STOP_ALL_PATIENCE`]: a folder a helper keeps writing into is
/// left after that, as [`stop`] reports `removed: false` for it.
pub async fn stop_all(clones: &Clones) {
    let senders: Vec<oneshot::Sender<Reply>> = {
        let mut running = clones.lock();
        clones.closed.store(true, Ordering::Relaxed);
        running
            .values_mut()
            .filter_map(|entry| entry.stop.take())
            .collect()
    };
    for sender in senders {
        // Its answer is the entry's end, below.
        let _ = sender.send(oneshot::channel().0);
    }
    let ended = async {
        while !clones.lock().is_empty() {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    };
    if tokio::time::timeout(STOP_ALL_PATIENCE, ended)
        .await
        .is_err()
    {
        tracing::warn!("a clone's folder was not removed before the quit gave up on it");
        // So a second call finds nobody to wait for. No clone starts any more, and a
        // runner whose entry is gone has none to release.
        clones.lock().clear();
    }
}

async fn repo_id(pool: &PgPool, entity_id: &str) -> Result<String, IpcError> {
    super::repo_of(pool, entity_id)
        .await?
        .entity_id
        .ok_or_else(|| {
            IpcError::not_found(format!(
                "{entity_id} is a branch whose repository is not in the mirror, so there is \
             nothing to clone"
            ))
        })
}

pub(super) async fn start_with(
    pool: &PgPool,
    registry: &dyn AdapterRegistry,
    clones: &Arc<Clones>,
    events: Arc<dyn CloneEvents>,
    entity_id: &str,
    protocols: &[&str],
) -> Result<CloneAnswer, IpcError> {
    let repo_id = repo_id(pool, entity_id).await?;
    let (url, name) = url_of(pool, registry, &repo_id, protocols).await?;

    let root = super::clones_root(pool).await?.ok_or_else(|| {
        IpcError::invalid("no clones root is set: choose where clones go in Settings › Checkouts")
    })?;
    let root = PathBuf::from(root);
    if !root.is_absolute() {
        return Err(IpcError::invalid(format!(
            "the clones root '{}' is not an absolute path",
            root.display()
        )));
    }
    let target = root.join(name.repo());
    let shown = target.to_string_lossy().into_owned();

    // Reserved before anything is looked at on disk, under one lock, so two
    // starts at once cannot both reach the folder. The entry is held until the
    // folder is removed, and a folder another repository's run holds (`a/x`
    // and `b/x` share `<root>/x`) is refused, so a removal still retrying
    // never removes a folder a later start made.
    static RUNS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let run_id = RUNS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let (stop_tx, stop_rx) = oneshot::channel();
    {
        let mut running = clones.lock();
        if clones.closed.load(Ordering::Relaxed) {
            return Err(IpcError::not_ready(
                "knobas is quitting, so no clone starts",
            ));
        }
        if running.contains_key(&repo_id) {
            return Ok(CloneAnswer::Cloning { path: shown });
        }
        if running.values().any(|other| other.path == target) {
            return Err(IpcError::conflict(format!(
                "{shown} is being cloned from another repository of the same name"
            )));
        }
        running.insert(
            repo_id.clone(),
            Running {
                run: run_id,
                path: target.clone(),
                stop: Some(stop_tx),
            },
        );
    }

    let git = clones.stand_in.as_ref().map(|(git, _)| git.as_path());
    match spawn_into(git, &root, &target, &url, protocols, &shown).await {
        Ok(Ok(child)) => {
            tokio::spawn(run(
                Arc::clone(clones),
                events,
                repo_id,
                run_id,
                target,
                child,
                stop_rx,
            ));
            Ok(CloneAnswer::Cloning { path: shown })
        }
        Ok(Err(answer)) => {
            clones.release(&repo_id, run_id);
            Ok(answer)
        }
        Err(error) => {
            clones.release(&repo_id, run_id);
            Err(error)
        }
    }
}

/// The URL git reaches repository `repo_id` at, and its checked name: the
/// source's typed address and the full name, as ADR-0023 builds it. What a
/// clone clones from, and what a pull request's worktree fetches from
/// (ADR-0035).
pub(super) async fn url_of(
    pool: &PgPool,
    registry: &dyn AdapterRegistry,
    repo_id: &str,
    protocols: &[&str],
) -> Result<(String, clone::FullName), IpcError> {
    let source: Option<(String, String, serde_json::Value)> = sqlx::query_as(
        "select s.kind, s.base_url, s.config
           from sync.item i join knobas.source_config s on s.id = i.source_id
          where i.entity_id = $1",
    )
    .bind(repo_id)
    .fetch_optional(pool)
    .await
    .map_err(IpcError::internal)?;
    let (kind, base_url, config) = source.ok_or_else(|| {
        IpcError::not_found(format!(
            "{repo_id}'s source is no longer configured, so there is no address to reach it at"
        ))
    })?;

    let key = EntityRef::parse(repo_id).map_err(IpcError::invalid)?.key;
    let name = clone::FullName::parse(&key).map_err(IpcError::invalid)?;
    let url = resolve_clone_url(
        registry, repo_id, &kind, &base_url, &config, &name, protocols,
    )?;
    Ok((url, name))
}

/// The first of `addresses` [`clone::clone_url`] admits, an https or ssh one
/// before any plain http one; else the first refusal, or none when there is
/// no address.
fn pick_clone_url(
    addresses: &[String],
    name: &clone::FullName,
    protocols: &[&str],
) -> Result<String, Option<clone::CloneRefusal>> {
    let mut refusal = None;
    let mut plain = None;
    for address in addresses {
        match clone::clone_url(address, name, protocols) {
            Ok(url) if url.starts_with("http://") => {
                plain.get_or_insert(url);
            }
            Ok(url) => return Ok(url),
            Err(error) => {
                refusal.get_or_insert(error);
            }
        }
    }
    plain.ok_or(refusal)
}

/// The URL git clones `name` from: the code-host read `clone_urls` (#1197).
///
/// The adapter's template descriptor names which of the instance's typed
/// addresses a repository is cloned from, so this builds no adapter and asks
/// the keychain nothing: a clone needs no credential from knobas (ADR-0023).
/// The first address [`clone::clone_url`] admits wins, an https or ssh one
/// before any plain http one whatever their order, so a source that names
/// both never moves a clone over ssh to http (Fable's ruling, the ux19 overs
/// pass); when none admits, the first address's refusal is the answer.
fn resolve_clone_url(
    registry: &dyn AdapterRegistry,
    repo_id: &str,
    kind: &str,
    base_url: &str,
    config: &serde_json::Value,
    name: &clone::FullName,
    protocols: &[&str],
) -> Result<String, IpcError> {
    let template = registry
        .descriptors()
        .into_iter()
        .find(|d| d.adapter_kind == kind)
        .ok_or_else(|| {
            IpcError::invalid(format!(
                "{repo_id} comes from a {kind} source, and no {kind} adapter is installed to say \
                 where it is cloned from"
            ))
        })?;
    let addresses = knobas_source::clone_urls::addresses(&template.clone_from, base_url, config);
    let refusal = match pick_clone_url(&addresses, name, protocols) {
        Ok(url) => return Ok(url),
        Err(refusal) => refusal,
    };
    if let Some(error) = refusal {
        return Err(IpcError::invalid(error));
    }
    // The adapter names config keys the instance leaves empty: say which, so
    // the person knows what to fill in. The base URL is no fallback (#1197).
    let unset: Vec<&str> = template
        .clone_from
        .iter()
        .filter_map(|from| match from {
            knobas_source::clone_urls::CloneFrom::Config(key) => Some(key.as_str()),
            knobas_source::clone_urls::CloneFrom::BaseUrl => None,
        })
        .collect();
    Err(IpcError::invalid(if unset.is_empty() {
        format!("{repo_id} comes from a {kind} source, which names no address to clone from")
    } else {
        format!(
            "{repo_id} comes from a {kind} source with no {} set, so there is no address to \
             clone from: fill it in with Edit source",
            unset.join(" or ")
        )
    }))
}

/// Adopt the folder at `target`, or make it and start git cloning into it: `git`, or
/// the one on `PATH`.
async fn spawn_into(
    git: Option<&Path>,
    root: &Path,
    target: &Path,
    url: &str,
    protocols: &[&str],
    shown: &str,
) -> Result<Result<tokio::process::Child, CloneAnswer>, IpcError> {
    if tokio::fs::symlink_metadata(target).await.is_ok() {
        return adopt_off_runtime(target, url, shown).await.map(Err);
    }

    let git = match git {
        Some(git) => git.to_path_buf(),
        None => working_tree::git_on_path()
            .await
            .map_err(|read| match read {
                working_tree::TreeRead::Failed { reason } => {
                    IpcError::invalid(format!("git could not be checked: {reason}"))
                }
                _ => IpcError::invalid("git is not installed, so knobas cannot clone"),
            })?,
    };

    tokio::fs::create_dir_all(root).await.map_err(|error| {
        IpcError::internal(format!(
            "could not make the clones root {}: {error}",
            root.display()
        ))
    })?;
    if let Err(error) = tokio::fs::create_dir(target).await {
        if error.kind() == std::io::ErrorKind::AlreadyExists {
            return adopt_off_runtime(target, url, shown).await.map(Err);
        }
        return Err(IpcError::internal(format!(
            "could not make {shown}: {error}"
        )));
    }

    let mut command = tokio::process::Command::from(knobas_db::console::command(git));
    command
        .args(clone::clone_args(url, target, protocols))
        .env("GIT_TERMINAL_PROMPT", "0")
        // git's own words, untranslated: `failure_cause` matches English.
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    // Each of these would override the `-c protocol.*` flags or point git at
    // a repository other than the new folder.
    for name in PROTOCOL_VARIABLES.into_iter().chain(REPOSITORY_VARIABLES) {
        command.env_remove(name);
    }
    // The folder made above goes whenever git did not start, also when the
    // spawn's task did not finish.
    let spawned = spawn_off_runtime(command).await;
    if !matches!(spawned, Ok(Ok(_))) {
        let _ = tokio::fs::remove_dir_all(target).await;
    }
    match spawned? {
        Ok(child) => Ok(Ok(child)),
        Err(error) => Err(IpcError::invalid(format!("git could not be run: {error}"))),
    }
}

/// `command.spawn()` off the async runtime: the fork and exec are synchronous
/// syscalls. The blocking thread still carries the runtime's context, which
/// the child's pipes and its reaping need. The outer error is a task that
/// panicked or was cancelled, [`Internal`](crate::IpcErrorCode::Internal); the
/// inner one is the spawn's own.
async fn spawn_off_runtime(
    command: tokio::process::Command,
) -> Result<std::io::Result<tokio::process::Child>, IpcError> {
    working_tree::spawn_off_runtime(command)
        .await
        .map_err(IpcError::internal)
}

/// [`adopt_or_refuse`] off the async runtime: it reads the folder's git
/// config and asks whether the clone finished, so a slow or network-mounted
/// folder never holds a runtime worker. A task that panicked or was cancelled
/// is [`Internal`](crate::IpcErrorCode::Internal).
async fn adopt_off_runtime(target: &Path, url: &str, shown: &str) -> Result<CloneAnswer, IpcError> {
    let (target, url, shown) = (target.to_path_buf(), url.to_owned(), shown.to_owned());
    tokio::task::spawn_blocking(move || adopt_or_refuse(&target, &url, &shown))
        .await
        .map_err(IpcError::internal)?
}

/// A folder is already at the target: adopted if it is a clone of the
/// repository at `url`, refused otherwise.
fn adopt_or_refuse(target: &Path, url: &str, shown: &str) -> Result<CloneAnswer, IpcError> {
    let wanted = core_checkout::remote_key(url);
    let found = core_checkout::clone_at(target).map(|clone| clone.key);
    if wanted.is_some() && found == wanted {
        if clone::is_finished(target) {
            return Ok(CloneAnswer::Adopted {
                path: shown.to_owned(),
            });
        }
        return Err(IpcError::conflict(format!(
            "{shown} is a clone of this repository that did not finish. Remove it and clone again"
        )));
    }
    Err(IpcError::conflict(format!(
        "{shown} exists and is not a clone of this repository. Rename it, or set a path by hand"
    )))
}

/// How much of git's stderr is kept for the failure's cause.
const KEPT: usize = 8 * 1024;

/// How long a finished clone drains buffered bytes from git's `stderr` after
/// git exits, so final progress lines are not lost without hanging on a
/// background program that inherited the pipe (#3271).
const POST_EXIT_DRAIN: Duration = Duration::from_millis(150);

/// Read git's progress until it ends or is stopped, then say how it ended.
async fn run(
    clones: Arc<Clones>,
    events: Arc<dyn CloneEvents>,
    repo_id: String,
    run_id: u64,
    target: PathBuf,
    mut child: tokio::process::Child,
    mut stop: oneshot::Receiver<Reply>,
) {
    let path = target.to_string_lossy().into_owned();
    let send = |state: CloneState| {
        events.clone_progress(CloneEvent {
            entity_id: repo_id.clone(),
            path: path.clone(),
            state,
        });
    };
    // A stop's sender dropped without a send (the entry was replaced) never
    // stops anything.
    let asked = async {
        match (&mut stop).await {
            Ok(reply) => reply,
            Err(_) => std::future::pending().await,
        }
    };
    let patience = clones
        .stand_in
        .as_ref()
        .map_or(HELPERS_PATIENCE, |(_, it)| *it);

    // Not `transfer`'s own, which a stop drops: what git started is read on.
    let mut stderr = child.stderr.take();
    let mut reader = StderrState::default();
    let (success, eof) = tokio::select! {
        reply = asked => {
            // If git already exited cleanly just as Stop arrived, keep the
            // finished clone and answer `not_cloning` (#3271).
            if child
                .try_wait()
                .ok()
                .flatten()
                .is_some_and(|status| status.success())
            {
                drop(stderr);
                clones.release(&repo_id, run_id);
                send(CloneState::Done);
                let _ = reply.send(None);
                return;
            }
            let _ = child.kill().await;
            helpers_end(stderr.take(), patience).await;
            let removed = remove(&target).await;
            clones.release(&repo_id, run_id);
            send(CloneState::Stopped { removed });
            let _ = reply.send(Some(removed));
            return;
        }
        exited = transfer(&mut child, stderr.as_mut(), &mut reader, &send) => exited,
    };

    // Once git has exited, drain any buffered stderr lines that arrived just
    // before exit: briefly on success so a background program holding stderr
    // does not leave the clone stuck at Cloning… (#3271), and up to `patience`
    // on failure so still-running git helpers finish before the partial folder
    // is removed (#3216, #3271).
    if !eof {
        if success {
            drain_stderr(stderr.take(), POST_EXIT_DRAIN, &mut reader, &send).await;
        } else {
            drain_stderr(stderr.take(), patience, &mut reader, &|_| {}).await;
        }
    }
    drop(stderr);

    // A stop that took the stop sender as git exited is answered here: a
    // finished clone is kept and the stop told so, a failed one is removed
    // either way.
    stop.close();
    let late = stop.try_recv().ok();
    if success {
        clones.release(&repo_id, run_id);
        send(CloneState::Done);
        if let Some(reply) = late {
            let _ = reply.send(None);
        }
        return;
    }
    let kept = reader.finish();
    let removed = remove(&target).await;
    clones.release(&repo_id, run_id);
    let reason = clone::failure_reason(&kept)
        .unwrap_or("git stopped without saying why")
        .to_owned();
    send(CloneState::Failed {
        reason,
        cause: clone::failure_cause(&kept).into(),
        removed,
    });
    if let Some(reply) = late {
        let _ = reply.send(Some(removed));
    }
}

/// Progress and non-progress lines accumulated from git's stderr.
#[derive(Default)]
struct StderrState {
    kept: String,
    line: Vec<u8>,
    last_phase: String,
    last_sent: Option<Instant>,
}

impl StderrState {
    fn keep(&mut self, text: &str) {
        self.kept.push_str(text);
        self.kept.push('\n');
        if self.kept.len() > KEPT {
            let cut = self.kept.len() - KEPT;
            let cut = (cut..self.kept.len())
                .find(|&i| self.kept.is_char_boundary(i))
                .unwrap_or(0);
            self.kept.drain(..cut);
        }
    }

    fn feed(&mut self, bytes: &[u8], send: &impl Fn(CloneState)) {
        for &byte in bytes {
            if byte != b'\r' && byte != b'\n' {
                self.line.push(byte);
                continue;
            }
            let text = String::from_utf8_lossy(&self.line).trim().to_owned();
            self.line.clear();
            if text.is_empty() {
                continue;
            }
            let Some(progress) = clone::parse_progress(&text) else {
                self.keep(&text);
                continue;
            };
            let due = self
                .last_sent
                .is_none_or(|at| at.elapsed() >= PROGRESS_EVERY);
            if progress.phase != self.last_phase || due {
                self.last_phase.clone_from(&progress.phase);
                self.last_sent = Some(Instant::now());
                send(CloneState::Progress {
                    phase: progress.phase,
                    percent: progress.percent,
                });
            }
        }
    }

    fn finish(mut self) -> String {
        if !self.line.is_empty() {
            let trailing = String::from_utf8_lossy(&self.line).trim().to_owned();
            if !trailing.is_empty() {
                self.keep(&trailing);
            }
        }
        self.kept
    }
}

/// Read git's stderr while waiting for git to exit: whether git succeeded, and
/// whether stderr already reached EOF before git exited (#3271).
async fn transfer(
    child: &mut tokio::process::Child,
    stderr: Option<&mut tokio::process::ChildStderr>,
    reader: &mut StderrState,
    send: &impl Fn(CloneState),
) -> (bool, bool) {
    let Some(pipe) = stderr else {
        let status = child.wait().await;
        return (status.is_ok_and(|s| s.success()), true);
    };
    let wait = child.wait();
    tokio::pin!(wait);
    let mut buf = [0_u8; 4096];
    let (status, eof) = loop {
        tokio::select! {
            status = &mut wait => break (status, false),
            read = pipe.read(&mut buf) => match read {
                Ok(0) | Err(_) => break (wait.await, true),
                Ok(n) => reader.feed(&buf[..n], send),
            },
        }
    };
    (status.is_ok_and(|s| s.success()), eof)
}

/// Read whatever remains on git's `stderr` up to `patience`, feeding lines into
/// `reader`, then close the pipe (#3216, #3271).
async fn drain_stderr(
    stderr: Option<tokio::process::ChildStderr>,
    patience: Duration,
    reader: &mut StderrState,
    send: &impl Fn(CloneState),
) {
    let Some(mut stderr) = stderr else { return };
    let mut buf = [0_u8; 4096];
    let drained = async {
        while let Ok(n) = stderr.read(&mut buf).await {
            if n == 0 {
                break;
            }
            reader.feed(&buf[..n], send);
        }
    };
    let _ = tokio::time::timeout(patience, drained).await;
}

/// How long a stop waits for what git started to end. git's progress is silent for two
/// seconds and then writes about a line a second, so a helper still at work after this
/// meets the closed pipe at its next line.
const HELPERS_PATIENCE: Duration = Duration::from_secs(3);

/// Wait until nobody holds git's `stderr` any more, at most for `patience`, and close it
/// (#3216). The caller has killed git.
///
/// Killing git does not kill the helpers it started (`git-remote-https`,
/// `index-pack`), and one that writes after the folder was removed makes it again.
/// They have git's stderr, so its end says that they are gone, as the bounded drain
/// after a failed clone does ([`drain_stderr`]).
///
/// **None of them is sent a signal**, nor is git's process group (nor a Windows job
/// object or `taskkill /T`, #3216, #3261): a credential helper that signs in on a web
/// page may have started the reader's browser. Such a helper holds the pipe as well and
/// writes nothing into the folder, so the stop goes on without its end. The closed pipe
/// can still end whoever writes to it, as a stop did before.
///
/// A helper at work when the time is out can make the folder again: until its next line,
/// about a second later, or for as long as it is silent.
async fn helpers_end(stderr: Option<tokio::process::ChildStderr>, patience: Duration) {
    let Some(mut stderr) = stderr else { return };
    let mut buf = [0_u8; 4096];
    let ended = async { while stderr.read(&mut buf).await.is_ok_and(|n| n > 0) {} };
    let _ = tokio::time::timeout(patience, ended).await;
}

/// How many times [`remove`] tries before giving up, 100 ms apart (up to five
/// seconds total).
const REMOVE_ATTEMPTS: usize = 50;
/// Pause between removal attempts, also confirming the folder stays gone.
const REMOVE_RETRY_DELAY: Duration = Duration::from_millis(100);

/// Remove the folder this run made; whether it is gone.
///
/// Tried until the folder stays gone for a moment, up to five seconds: a file
/// from outside, such as Finder's `.DS_Store`, can make a try fail, a helper
/// that outlived [`helpers_end`]'s wait can put one back after the first
/// removal, and on Windows exiting git helpers can hold file handles briefly
/// (`PermissionDenied` / sharing violation) and `.git/objects` files carry the
/// read-only attribute (#3261).
async fn remove(target: &Path) -> bool {
    for _ in 0..REMOVE_ATTEMPTS {
        let cleared = try_remove_dir(target).await;
        tokio::time::sleep(REMOVE_RETRY_DELAY).await;
        if cleared && is_gone(target).await {
            return true;
        }
    }
    false
}

/// Whether `target` is absent on disk (`ErrorKind::NotFound`).
///
/// Checks `NotFound` specifically rather than any `Err`: on Windows, a
/// directory or child still in delete-pending state while a helper closes its
/// handle can answer `PermissionDenied`, which is not gone (#3261).
async fn is_gone(target: &Path) -> bool {
    matches!(
        tokio::fs::symlink_metadata(target).await,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound
    )
}

/// Whether a `remove_dir_all` error may be transient while git or a helper
/// finishes closing file handles, or caused by Windows read-only attributes on
/// `.git/objects` (#3261).
fn is_retryable_remove_error(error: &std::io::Error) -> bool {
    // Windows system error codes for access denied, sharing/lock violations,
    // and a directory whose unlinked entry is still pending handle close.
    const ERROR_ACCESS_DENIED: i32 = 5;
    const ERROR_SHARING_VIOLATION: i32 = 32;
    const ERROR_LOCK_VIOLATION: i32 = 33;
    const ERROR_DIR_NOT_EMPTY: i32 = 145;

    matches!(
        error.kind(),
        std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::DirectoryNotEmpty
    ) || (cfg!(windows)
        && matches!(
            error.raw_os_error(),
            Some(
                ERROR_ACCESS_DENIED
                    | ERROR_SHARING_VIOLATION
                    | ERROR_LOCK_VIOLATION
                    | ERROR_DIR_NOT_EMPTY
            )
        ))
}

/// One attempt to remove `target`, returning `true` when `remove_dir_all`
/// succeeded or found `target` already gone.
///
/// On Windows, a `PermissionDenied` error clears any read-only attributes git
/// set on `.git/objects` files and retries once immediately before the
/// caller's retry delay lets exiting helpers finish closing file handles
/// (#3261).
async fn try_remove_dir(target: &Path) -> bool {
    match tokio::fs::remove_dir_all(target).await {
        Ok(()) => true,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => true,
        Err(error) => {
            if is_retryable_remove_error(&error) {
                tracing::debug!(
                    path = %target.display(),
                    %error,
                    "clone folder removal hit a retryable error; will retry"
                );
                #[cfg(windows)]
                if error.kind() == std::io::ErrorKind::PermissionDenied {
                    clear_windows_readonly(target).await;
                    return match tokio::fs::remove_dir_all(target).await {
                        Ok(()) => true,
                        Err(retry_err) => retry_err.kind() == std::io::ErrorKind::NotFound,
                    };
                }
            }
            false
        }
    }
}

/// Clear Windows's read-only attribute across `target` without following
/// symlinks or reparse points, so `remove_dir_all` can delete `.git/objects`
/// files that git marks read-only (#3261). Errors on individual entries are
/// ignored because a helper may still hold a handle or have deleted an entry
/// concurrently; the caller retries.
#[cfg(windows)]
async fn clear_windows_readonly(target: &Path) {
    let target = target.to_path_buf();
    let _ = tokio::task::spawn_blocking(move || clear_readonly_tree(&target)).await;
}

#[cfg(windows)]
fn clear_readonly_tree(root: &Path) {
    use std::os::windows::fs::MetadataExt as _;

    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

    let mut stack = vec![root.to_path_buf()];
    while let Some(path) = stack.pop() {
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        let file_type = meta.file_type();
        // Never follow symlinks, junctions, or other reparse points outside
        // the clone folder.
        if file_type.is_symlink() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            continue;
        }
        let mut perms = meta.permissions();
        if perms.readonly() {
            #[allow(
                clippy::permissions_set_readonly_false,
                reason = "Windows: clears the read-only attribute so git objects can be removed"
            )]
            perms.set_readonly(false);
            let _ = std::fs::set_permissions(&path, perms);
        }
        if file_type.is_dir()
            && let Ok(entries) = std::fs::read_dir(&path)
        {
            for entry in entries.flatten() {
                stack.push(entry.path());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fable's ruling (the ux19 overs pass): a source that names an http address and an ssh or https one clones over
    /// the latter whatever their order, and one with only http clones over it.
    #[test]
    fn an_https_or_ssh_address_is_taken_before_a_plain_http_one() {
        let name = clone::FullName::parse("tidewater/payout-service").unwrap();
        let pick = |addresses: &[&str]| {
            let addresses: Vec<String> = addresses.iter().map(|a| (*a).to_owned()).collect();
            pick_clone_url(&addresses, &name, &clone::PROTOCOLS)
        };
        assert_eq!(
            pick(&["http://gitea.lan:3000", "ssh://git@gitea.lan:2222"]).unwrap(),
            "ssh://git@gitea.lan:2222/tidewater/payout-service.git"
        );
        assert_eq!(
            pick(&["http://gitea.lan:3000", "https://gitea.lan"]).unwrap(),
            "https://gitea.lan/tidewater/payout-service.git"
        );
        assert_eq!(
            pick(&["git://gitea.lan", "http://127.0.0.1:3000"]).unwrap(),
            "http://127.0.0.1:3000/tidewater/payout-service.git"
        );
        assert!(matches!(
            pick(&["git://gitea.lan"]),
            Err(Some(clone::CloneRefusal::BadAddress(_)))
        ));
        assert!(matches!(pick(&[]), Err(None)));
    }

    #[test]
    fn retryable_remove_errors_cover_locks_and_permissions() {
        assert!(is_retryable_remove_error(&std::io::Error::from(
            std::io::ErrorKind::PermissionDenied
        )));
        assert!(is_retryable_remove_error(&std::io::Error::from(
            std::io::ErrorKind::DirectoryNotEmpty
        )));
        assert!(!is_retryable_remove_error(&std::io::Error::from(
            std::io::ErrorKind::NotFound
        )));
        #[cfg(windows)]
        for code in [5, 32, 33, 145] {
            assert!(
                is_retryable_remove_error(&std::io::Error::from_raw_os_error(code)),
                "Windows error {code} should be retryable"
            );
        }
    }

    #[tokio::test]
    async fn remove_deletes_a_folder_with_read_only_git_objects() {
        let root = tempfile::tempdir().unwrap();
        let target = root.path().join("repo");
        let pack = target.join(".git").join("objects").join("pack");
        std::fs::create_dir_all(&pack).unwrap();
        let idx = pack.join("pack-test.idx");
        std::fs::write(&idx, b"idx").unwrap();
        let mut perms = std::fs::metadata(&idx).unwrap().permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(&idx, perms).unwrap();

        assert!(remove(&target).await);
        assert!(!target.exists());
    }

    #[test]
    fn stderr_state_keeps_non_progress_lines_and_emits_progress() {
        let mut state = StderrState::default();
        let seen = std::cell::RefCell::new(Vec::new());
        let send = |event: CloneState| seen.borrow_mut().push(event);
        state.feed(
            b"Cloning into 'repo'...\nReceiving objects:  50% (1/2)\rfatal: bad\npartial",
            &send,
        );
        assert_eq!(
            seen.into_inner(),
            vec![CloneState::Progress {
                phase: "Receiving objects".to_owned(),
                percent: 40,
            }]
        );
        let kept = state.finish();
        assert!(kept.contains("Cloning into 'repo'..."), "{kept}");
        assert!(kept.contains("fatal: bad"), "{kept}");
        assert!(kept.contains("partial"), "{kept}");
    }
}
