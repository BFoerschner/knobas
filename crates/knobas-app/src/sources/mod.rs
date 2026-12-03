//! Everything the app knows about sources: which adapters exist, how a stored
//! configuration becomes a live one, and the scheduler's lifetime.
//!
//! `commands/sources.rs` is a set of shims over this module; every decision
//! lives here, with tests, because a `#[tauri::command]` cannot be called from
//! one.

pub mod asks;
pub mod catch_up;
pub mod crud;
pub mod demo;
pub mod effects;
pub mod files_on_sync;
pub mod follow_run;
pub mod held;
pub mod install;
pub mod installed;
pub mod keeps;
pub mod live;
pub mod look_again;
pub mod nav;
pub mod pace;
pub(crate) mod page_draw;
pub mod paths;
pub mod pick_on_sync;
pub mod progress;
pub mod refresh;
pub mod registry;
pub mod remote;
pub mod state_colours;
pub(crate) mod stored_tree;
pub mod write_queue;

// `pub(crate)`: the demo load command builds a `TauriEvents` of its own to
// announce its run's ending (#240); everything else reaches the adapter
// through the scheduler.
pub(crate) mod events;

pub use registry::Registry;

use std::sync::Arc;

use knobas_secrets::SecretStore;
use knobas_sync::scheduler::{Scheduler, SchedulerDeps, SchedulerTiming};
use sqlx::PgPool;
use tauri::Manager;

use events::TauriEvents;

/// Which secret store this process uses.
///
/// `KNOBAS_SECRET_STORE=memory` is the escape hatch for headless frontend QA
/// (roadmap §3) and for a `just dev` on a machine whose keychain prompts are in
/// the way: credentials then live for the length of the process and nothing is
/// written to the OS store. It is deliberately **not** the default anywhere.
pub const SECRET_STORE_ENV: &str = "KNOBAS_SECRET_STORE";

/// Where this process keeps credentials, read once from [`SECRET_STORE_ENV`]
/// at start and managed, so the store bring-up builds and what `app_status`
/// reports to the frontend are one decision (#1585).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretStoreKind {
    /// The OS keychain, under the profile's service name. The default.
    Keychain,
    /// [`knobas_secrets::MemoryStore`]: gone when the process exits.
    Memory,
}

impl SecretStoreKind {
    /// The store [`SECRET_STORE_ENV`] asks for.
    #[must_use]
    pub fn from_env() -> Self {
        Self::from_value(std::env::var(SECRET_STORE_ENV).ok().as_deref())
    }

    fn from_value(value: Option<&str>) -> Self {
        if value.is_some_and(|v| v.eq_ignore_ascii_case("memory")) {
            Self::Memory
        } else {
            Self::Keychain
        }
    }
}

pub(crate) fn secret_store(
    profile: &crate::Profile,
    kind: SecretStoreKind,
) -> Arc<dyn SecretStore> {
    if kind == SecretStoreKind::Memory {
        tracing::warn!("{SECRET_STORE_ENV}=memory: credentials will not survive this process");
        return Arc::new(knobas_secrets::MemoryStore::new());
    }
    #[cfg(any(debug_assertions, feature = "test-util"))]
    if uses_dev_secret_file(
        kind,
        profile.demo,
        cfg!(any(debug_assertions, feature = "test-util")),
    ) {
        let store = knobas_secrets::FileStore::new(dev_secret_file(profile));
        tracing::info!(
            path = %store.path().display(),
            "debug build, demo profile: credentials in a file, not the keychain (#2384)"
        );
        return Arc::new(store);
    }
    // **`Profile::keychain_service()`, never a rebuilt string** (interfaces §3).
    // A second copy of that rule is a copy that can lose the `.demo` suffix
    // while still looking right, and a demo run reading the real credentials is
    // exactly what P13 exists to prevent.
    let store = knobas_secrets::KeyringStore::new(profile.keychain_service());
    tracing::info!(service = store.service(), "using the OS keychain");
    Arc::new(store)
}

/// Whether this process keeps credentials in the demo profile's file rather
/// than the keychain (#2384): a **debug build** on the **demo profile** that
/// asked for the keychain. A release build and the user's own profile always
/// get the keychain; the file store is not even compiled into a release build.
/// A `test-util` build counts as a debug build here (#2612): the windowless
/// backend the probes build in release, whose live sources sync with the
/// demo profile's file; no shipped build has the feature.
///
/// Why: a dev build's keychain items are partitioned by the writer's cdhash
/// (the knobas-dev certificate has no team ID), so every rebuild prompted for
/// the login password once per item. The demo profile holds testenv
/// credentials only.
#[cfg_attr(not(any(debug_assertions, feature = "test-util")), allow(dead_code))]
fn uses_dev_secret_file(kind: SecretStoreKind, demo: bool, debug_build: bool) -> bool {
    debug_build && demo && kind == SecretStoreKind::Keychain
}

/// The demo profile's credential file, inside the profile so `--data-dir`
/// moves it with the database.
#[cfg(any(debug_assertions, feature = "test-util"))]
fn dev_secret_file(profile: &crate::Profile) -> std::path::PathBuf {
    profile.dir.join("dev-secrets.json")
}

/// The connections a sync run holds -- one each, outside every pool.
///
/// A newtype because the orphan rule forbids implementing `knobas-sync`'s trait
/// for `knobas-db`'s type from anywhere but one of those two crates, and
/// neither may depend on the other. See `RunConnections` for why a run must not
/// take a pooled connection (interfaces §10.6(c)).
pub(crate) struct DbConnections(pub(crate) knobas_db::embedded::Connector);

#[async_trait::async_trait]
impl knobas_sync::scheduler::RunConnections for DbConnections {
    async fn open(&self) -> Result<sqlx::PgConnection, sqlx::Error> {
        self.0.connect().await
    }
}

/// Everything the sources and sync commands share.
///
/// Managed by Tauri, and reached through [`state`] rather than declared as a
/// command argument -- see there.
///
/// `Clone` is cheap -- a pool and three handles -- and exists for one caller:
/// the background send of a queued write (issue #752) takes a copy into its
/// task, because the command that queued it has already answered.
#[derive(Clone)]
pub struct SourcesState {
    /// The application pool -- for reads a command makes on the caller's thread.
    pub pool: PgPool,
    pub scheduler: Scheduler,
    pub secrets: Arc<dyn SecretStore>,
    /// **The trait, not the concrete `Registry`.**
    ///
    /// `Registry` is a `const` table plus the installed adapters, which load
    /// only from a real component, so a `crud` written
    /// against it can only ever build adapters that work -- which left the
    /// *failed*-credential path in `set_secret` untestable, and a mutation
    /// that cleared the backoff after a rejected password survived the whole
    /// suite. That is P7's exact prohibition sitting on the path a user
    /// reaches by retyping a password that is still wrong. The trait already
    /// existed and `Registry` already implemented it; taking it here is what
    /// lets a test inject an adapter that refuses.
    pub registry: Arc<dyn knobas_sync::scheduler::AdapterRegistry>,
    /// The built sources the live reads are asked of, and the read cache in
    /// front of the source view (#2239, #2240, ADR-0032).
    pub live: live::LiveSources,
}

impl SourcesState {
    /// The registry as the concrete list the install flow writes to, sharing
    /// the list the scheduler reads. `None` when the state was built over a
    /// registry that is not [`Registry`] (a test's), which cannot be
    /// installed into.
    #[must_use]
    pub fn installable(&self) -> Option<Registry> {
        self.registry.as_any()?.downcast_ref::<Registry>().cloned()
    }
}

/// The sources state, or the one honest refusal for a call that beat bring-up.
///
/// **Never `State<'_, SourcesState>` as a command argument.** Carry-over
/// §10.6(a): a `#[tauri::command]` resolves every argument *before* its body
/// runs, and this state is managed only once the database is up -- so a command
/// declaring it is rejected by Tauri itself during bring-up with the bare
/// string `"state not managed"`, with no code for the frontend to branch on.
/// An `AppHandle` is always resolvable, so asking it for the state is what
/// keeps `NotReady` reachable. `commands::sources`'s
/// `no_command_takes_the_sources_state_directly` is the pin.
///
/// # Errors
/// [`IpcErrorCode::NotReady`](crate::IpcErrorCode::NotReady) while the sync
/// engine has not started.
pub fn state<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
) -> Result<tauri::State<'_, SourcesState>, crate::IpcError> {
    app.try_state::<SourcesState>()
        .ok_or_else(|| crate::IpcError::not_ready("the sync engine is still starting".to_owned()))
}

/// What the Add-source form submits. Carries the typed secret, which goes to
/// the keychain and never to Postgres (§14).
#[derive(Debug, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "sources.ts")]
pub struct NewSource {
    pub id: String,
    pub adapter_kind: String,
    pub display_name: String,
    pub base_url: String,
    pub auth_kind: knobas_source::AuthMethod,
    #[ts(type = "unknown")]
    pub config: serde_json::Value,
    pub secret: SecretInput,
    pub sync_interval_secs: u32,
    /// Sync only when a person presses *Sync now* (ADR-0056). The form sends
    /// the adapter's `by_hand_by_default`; absent means a schedule.
    #[serde(default)]
    #[ts(optional)]
    pub sync_by_hand: Option<bool>,
    pub enabled: bool,
}

/// What *Edit source* may change.
///
/// `id` and `adapter_kind` are absent **on purpose**: the instance id is the
/// entity namespace, baked into every entity id, link and activity row, and is
/// therefore immutable (P10). `display_name` is the renameable one.
#[derive(Debug, Default, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "sources.ts")]
pub struct SourcePatch {
    #[ts(optional = nullable)]
    pub display_name: Option<String>,
    #[ts(optional = nullable)]
    pub base_url: Option<String>,
    #[ts(type = "unknown", optional)]
    pub config: Option<serde_json::Value>,
    #[ts(optional = nullable)]
    pub sync_interval_secs: Option<u32>,
    /// `true` takes the source out of the schedule; `false` puts it back on
    /// its interval (ADR-0056).
    #[ts(optional = nullable)]
    pub sync_by_hand: Option<bool>,
    #[ts(optional = nullable)]
    pub enabled: Option<bool>,
}

/// A typed credential on its way in. Never logged, never returned.
///
/// Both fields are optional and **absent means "keep what is stored"**
/// (issue #452). That is one rule, and it is read in both directions: a reader
/// adding an account to an Uptime Kuma cannot retype an API key Kuma showed
/// them once, and a reader replacing an expired key must not silently lose the
/// account beside it. `add_source` is the one caller for which "keep" has no
/// meaning -- nothing is stored yet -- and it refuses a `value` of `None` by
/// name.
#[derive(Clone, Default, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "sources.ts")]
pub struct SecretInput {
    #[serde(default)]
    #[ts(optional = nullable)]
    pub value: Option<String>,
    /// The optional second credential of the version-2 keychain envelope: a
    /// username and password stored *beside* [`value`](Self::value), not
    /// instead of it. Only Uptime Kuma reads one today (spec #427, story 69),
    /// and only for its write half: the API key opens `/metrics`, the account
    /// opens socket.io, and a source with only the key reads every monitor
    /// and pauses none of them.
    #[serde(default)]
    #[ts(optional = nullable)]
    pub account: Option<AccountInput>,
}

/// A typed account on its way in -- the wire twin of
/// [`knobas_source::instance::Account`].
///
/// Its own type rather than that one re-used, because this is an IPC argument
/// and the SPI's struct is a frozen surface: the day a stored account grows a
/// field, the form and the keychain should be able to move one at a time.
#[derive(Clone, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "sources.ts", rename = "SecretAccount")]
pub struct AccountInput {
    pub username: String,
    pub password: String,
}

impl SecretInput {
    /// A credential typed with no account beside it -- what every form but
    /// Uptime Kuma's submits, and what every caller wrote before issue #452.
    #[must_use]
    pub fn of(value: impl Into<String>) -> Self {
        Self {
            value: Some(value.into()),
            account: None,
        }
    }
}

impl From<AccountInput> for knobas_source::instance::Account {
    fn from(input: AccountInput) -> Self {
        Self {
            username: input.username,
            password: input.password,
        }
    }
}

/// Hand-written for the reason `knobas_secrets::Secret`'s is: a derived
/// `Debug` puts the credential into every `tracing` line and every panic
/// message that ever formats a struct containing one.
impl std::fmt::Debug for SecretInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SecretInput")
            .field("value", &"<redacted>")
            .field("account", &self.account)
            .finish()
    }
}

/// The username survives and the password does not, for
/// [`knobas_source::instance::Account`]'s reason: a refused login has to be
/// able to say *as whom*.
impl std::fmt::Debug for AccountInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AccountInput")
            .field("username", &self.username)
            .field("password", &"<redacted>")
            .finish()
    }
}

/// An unsaved (or saved) source to test a connection for.
///
/// `secret: None` **with** `source_id` set re-tests the stored credential,
/// which is what *Test connection* on an existing source does.
#[derive(Debug, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "sources.ts")]
pub struct SourceDraft {
    /// Set, with `secret: None`, to re-test the stored credential.
    pub source_id: Option<String>,
    pub adapter_kind: String,
    pub base_url: String,
    /// The frozen shape's `AuthMethod`, not an `Option`.
    ///
    /// An earlier draft widened it so a no-credential source could be tested.
    /// That was a mistake with teeth: for a **saved** source the draft's fields
    /// then described a configuration the scheduled run would not use, so *Test
    /// connection* could pass against auth the run never attempts. The fix is
    /// the other way round -- a saved source is tested against its **stored**
    /// configuration (see [`crud::test`]), and this field applies only to a
    /// draft that has not been saved yet. Every source the Add-source form can
    /// create has an auth method by construction ([`NewSource::auth_kind`]).
    pub auth_kind: knobas_source::AuthMethod,
    #[ts(type = "unknown")]
    pub config: serde_json::Value,
    pub secret: Option<SecretInput>,
}

/// One run a role view's *Sync now* started or joined (#2106): the source it
/// runs, and the run's id, which its `sync:state` events name.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[ts(export_to = "sources.ts")]
pub struct RoleRun {
    pub source_id: String,
    pub run_id: i64,
}

/// One installed adapter page (spec #2719, #2725, ADR-0066): a custom
/// role's page as its adapter declares it, and the enabled sources that fill
/// the role, which the page is drawn for. What the nav and Settings list the
/// pages from ([`crud::installed_pages`]).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[ts(export_to = "sources.ts")]
pub struct InstalledPage {
    /// The custom role the page belongs to (`wasm-fixture:survey-desk`).
    pub role: String,
    /// The name its nav entry carries.
    pub name: String,
    /// The adapter that declares it.
    pub adapter_kind: String,
    /// How often its sources are read again while the page is shown, unless
    /// the reader chose otherwise (#2742, ADR-0067): the descriptor's
    /// default, else [`Pace::FALLBACK`](knobas_source::page::Pace::FALLBACK).
    /// The *Live* control marks it as the source's default.
    pub pace: knobas_source::page::Pace,
    /// The enabled sources that fill the role, in id order; empty when none
    /// does, and the nav then draws no entry for it.
    pub sources: Vec<PageSource>,
    /// The reader hid its nav entry in Settings (#2727, [`nav`]): the page
    /// keeps its addresses, which the launcher and a link still open.
    pub hidden: bool,
    /// The kinds whose items open on this page (#2740), each with the path
    /// its items open at, holding `{key}` once: what the adapter declares
    /// as each kind's [`opens_at`](knobas_source::KindPaths::opens_at). An
    /// item of one of these kinds, of one of [`Self::sources`], opens there
    /// rather than on its detail; the shell puts the item's key in `{key}`'s
    /// place.
    pub item_paths: std::collections::BTreeMap<String, String>,
}

/// A source an adapter page is drawn for: an enabled filler of its role.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[ts(export_to = "sources.ts")]
pub struct PageSource {
    pub id: String,
    pub display_name: String,
}

/// The rows of an adapter page's table past what the mirror keeps (spec
/// #2719, #2747): the source's items before the table's last row, drawn as
/// the table draws its own, and whether the source has no older one.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[cfg_attr(feature = "test-util", derive(serde::Deserialize))]
#[ts(export_to = "sources.ts")]
pub struct PageOlder {
    /// Newest first, to join under the table's rows.
    pub rows: Vec<knobas_source::view::TableRow>,
    /// The source answered fewer than were asked: the start of the history.
    pub end: bool,
}

/// One row of the sources view.
#[derive(Debug, serde::Serialize, ts_rs::TS)]
#[ts(export_to = "sources.ts")]
pub struct SourceSummary {
    pub id: String,
    pub adapter_kind: String,
    pub display_name: String,
    pub base_url: String,
    pub enabled: bool,
    pub sync_interval_secs: u32,
    /// The source syncs only when a person presses *Sync now* (ADR-0056); its
    /// `next_run_at` is then `None`.
    pub sync_by_hand: bool,
    #[ts(type = "unknown")]
    pub config: serde_json::Value,
    pub health: knobas_sync::config::CredentialHealth,

    pub last_run: Option<knobas_sync::run_log::SyncRunRow>,
    /// When the scheduler runs this source next; `None` when the source is
    /// disabled, running, or needs a human.
    pub next_run_at: Option<chrono::DateTime<chrono::Utc>>,
    pub item_count: i64,
    /// Which kind of credential this source authenticates with, or `None`
    /// when it needs none.
    ///
    /// The **same union** as [`NewSource::auth_kind`] and
    /// [`SourceDraft::auth_kind`], widened by `None` rather than spelled a
    /// second way: every source the Add-source form can create has an
    /// `AuthMethod` by construction, but a *stored* row need not -- the
    /// compiled-in mock reaches nothing and stores `auth_kind = 'none'`. That
    /// is what `None` is here, and it is also what an `auth_kind` column
    /// written by a newer knobas reads as, because
    /// [`AuthKind::from_db`](knobas_sync::config::AuthKind::from_db) refuses to
    /// guess. Both say the same thing to the sources view: there is no
    /// credential kind to name.
    ///
    /// Carries no secret and cannot: it is the *kind*, and the value itself
    /// lives in the OS keychain with no command that reads it back (§14).
    pub auth_kind: Option<knobas_source::AuthMethod>,
    /// From the adapter's descriptor template, so the sources view labels a
    /// source's kinds without a hardcoded table (§3a).
    pub kinds: Vec<knobas_source::KindInfo>,
    /// The roles the adapter claims, from its descriptor template like
    /// `kinds` (#1196, ADR-0029): what the shell draws each surface for.
    /// Empty for an adapter that claims none, and for a row whose adapter is
    /// no longer compiled in.
    ///
    /// The mirror narrows a role's reads by these claims itself; the shell
    /// reads them only for which optional reads a source answers
    /// (`tf/roles.svelte.ts`, #1300).
    pub roles: Vec<knobas_source::role::RoleClaim>,
    /// The claimed roles whose declared paths missed on the records this
    /// source's syncs emitted (#1199, ADR-0028 *The checks*): the mirror
    /// leaves the source out of those roles' reads, the shell draws none of
    /// these roles for the source and offers none of their optional reads
    /// (`tf/roles.svelte.ts`), and its health line names each path. Only
    /// roles still in [`roles`](Self::roles); empty when every claimed role
    /// is filled or not judged yet. After them, a kind whose items expire
    /// and whose finished instant or group missed (#2751), under the role
    /// word `expiry` (`knobas_sync::expiry::MISS_ROLE`, which no role is
    /// called): its expiry is off, and the health line names the path.
    pub role_misses: Vec<knobas_source::role::data::RoleMiss>,
    /// The writes the adapter declares, from its descriptor template like
    /// `kinds` (ADR-0054): the board asks a ticket where it can go, and
    /// offers a move, only where its source declares `transition`. Empty for
    /// a row whose adapter is no longer compiled in. Which of them this
    /// instance's credential may make is `refused_writes`' answer. Off the
    /// wire when empty, which the shell reads as none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<String>>", optional)]
    pub write_ops: Vec<String>,
}

/// What *Test connection* found.
#[derive(Debug, serde::Serialize, ts_rs::TS)]
#[ts(export_to = "sources.ts")]
pub struct ConnectionReport {
    pub ok: bool,
    pub account: Option<String>,
    pub server_version: Option<String>,
    pub secret_expires_at: Option<chrono::DateTime<chrono::Utc>>,
    /// One line for the form, or `None` when it connected.
    ///
    /// Interfaces §2.2 spells this `Option<SourceError>`. A `String` plus
    /// [`code`](Self::code) instead, and it is the **one** declared deviation
    /// in this shape: serializing `SourceError` puts an untagged Rust enum on
    /// the bridge for the frontend to pattern-match, and P1 says branch on a
    /// code.
    pub error: Option<String>,
    /// The adapter's **connection note** (`CONTEXT.md`): the one line it says
    /// about the far end that nothing else on this report already says --
    /// Jira's Epic Link clause is the first. Copied through from
    /// [`knobas_source::ConnectionInfo::detail`] on a successful test and
    /// `None` on a failed one, where [`error`](Self::error) is the line.
    ///
    /// It belongs to the moment of *Test connection*: the Add-source dialog
    /// and a saved source's row show it beside the test result, and nothing
    /// stores it. It is not credential health, which a good sync may rewrite
    /// -- a note is true of the far end as just found, not of the credential
    /// (#326, §10.8).
    pub detail: Option<String>,
    /// The class the UI branches on -- `unauthorized` is what turns *Test*
    /// into *Re-enter*, and a message is not something to branch on.
    pub code: Option<crate::IpcErrorCode>,
    pub elapsed_ms: u32,
    /// Config values the adapter learned from the far end
    /// ([`knobas_source::ConnectionInfo::discovered`]), keyed by the
    /// `config_schema` property each belongs in: Jira's Epic Link custom
    /// field id, whose value is different on every instance (#297).
    ///
    /// Carried through verbatim, and **acted on by the dialog, not here**:
    /// `AddSource.svelte` puts a value into the matching form field when the
    /// reader left it empty, the same way it fills `username` from
    /// [`Self::account`] (#82). Nothing on this side writes a config -- *Test
    /// connection* writes nothing at all, which is the property this whole
    /// command is built around.
    ///
    /// Empty on a failed test: an adapter that could not connect learned
    /// nothing, and a stale map would fill the form with another server's ids.
    /// Empty too for an adapter that discovers nothing.
    pub discovered: std::collections::BTreeMap<String, String>,
}

/// Why a sources operation did not happen.
#[derive(Debug, thiserror::Error)]
pub enum SourcesError {
    #[error("no source with id {0:?}")]
    NotFound(String),
    #[error("{0}")]
    Conflict(String),
    #[error("{0}")]
    Invalid(String),
    #[error("no adapter of kind {0:?} is compiled in")]
    UnknownAdapter(String),
    #[error("keychain: {0}")]
    Secret(#[from] knobas_secrets::SecretError),
    #[error("source: {0}")]
    Source(#[from] knobas_source::SourceError),
    #[error("sync: {0}")]
    Sync(#[from] knobas_sync::SyncError),
    #[error("scheduler: {0}")]
    Trigger(#[from] knobas_sync::scheduler::TriggerError),
    #[error("database: {0}")]
    Db(#[from] sqlx::Error),
    /// The sync engine could not get its own connections at bring-up.
    #[error("the sync engine's database: {0}")]
    Bringup(#[from] knobas_db::DbError),
}

/// Map a stream-F failure onto the frontend's branchable shape (P1).
///
/// The one branch that has to be right is `Unauthorized`: it is what makes the
/// UI offer *Re-enter password* instead of shrugging at a protocol error (§3).
#[must_use]
pub fn to_ipc(error: &SourcesError, source_id: Option<&str>) -> crate::IpcError {
    use crate::IpcErrorCode as Code;
    use knobas_source::SourceError as Se;
    use knobas_sync::scheduler::TriggerError as Te;

    let code = match error {
        SourcesError::NotFound(_) | SourcesError::Trigger(Te::UnknownSource(_)) => Code::NotFound,
        SourcesError::Conflict(_) => Code::Conflict,
        SourcesError::Invalid(_) | SourcesError::UnknownAdapter(_) => Code::Invalid,
        // A keychain item that is simply not there is the `missing_secret`
        // state the sources view offers *Re-enter* for -- the same offer a
        // rejected credential gets, and the same code.
        SourcesError::Secret(knobas_secrets::SecretError::NotFound) => Code::Unauthorized,
        SourcesError::Secret(_) => Code::Internal,
        SourcesError::Source(Se::Unauthorized { .. }) => Code::Unauthorized,
        SourcesError::Source(Se::Unreachable(_) | Se::Unconfirmed { .. }) => Code::Unreachable,
        SourcesError::Source(_) => Code::Internal,
        SourcesError::Sync(knobas_sync::SyncError::Source(Se::Unauthorized { .. })) => {
            Code::Unauthorized
        }
        SourcesError::Sync(knobas_sync::SyncError::Source(
            Se::Unreachable(_) | Se::Unconfirmed { .. },
        )) => Code::Unreachable,
        SourcesError::Sync(knobas_sync::SyncError::NotConfigured { .. }) => Code::NotFound,
        SourcesError::Sync(_) => Code::Internal,
        SourcesError::Trigger(Te::ShuttingDown) => Code::NotReady,
        SourcesError::Trigger(Te::Db(_)) | SourcesError::Db(_) | SourcesError::Bringup(_) => {
            Code::Internal
        }
    };
    let mapped = crate::IpcError::new(code, error);
    match source_id {
        Some(id) => mapped.with_source(id),
        None => mapped,
    }
}

/// Bring the sync engine up and manage its state.
///
/// Called from the bring-up task **after** the database is up and migrated. It
/// does not `emit` anything itself (roadmap §4 gotcha 9 -- the webview may not
/// be listening yet); the scheduler's own startup delay covers the first tick,
/// and `sync_status()` on mount is the authoritative read either way.
///
/// # Errors
/// [`SourcesError::Bringup`] if the scheduler cannot open its pool, and
/// [`SourcesError::Db`] if the scheduler's startup reconciliation fails.
/// Both mean the database is not usable, which the caller reports as a
/// failed bring-up.
///
/// `registry` already holds the installed adapters: the process's
/// ([`Registry::for_process`]) in the app, which the app's bring-up loaded
/// them into ([`install::load_installed`]) before it stored the
/// declarations (#2774). `suggestions` is the process's one suggestion pass
/// (#1485): the scheduler requests it after every OK run.
pub async fn start<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    pool: &PgPool,
    connector: &knobas_db::embedded::Connector,
    profile: &crate::Profile,
    registry: Registry,
    suggestions: crate::suggestion_pass::SuggestionPass,
) -> Result<(), SourcesError> {
    // Its own pool for the scheduler's bookkeeping; the runs themselves take a
    // connection each from the connector, outside every pool (§10.6(c)).
    let sync_pool = connector
        .pool(knobas_sync::scheduler::SYNC_POOL_SIZE)
        .await
        .map_err(knobas_db::DbError::from)?;
    let state = bring_up(
        app,
        BringUp {
            pool: pool.clone(),
            sync_pool,
            connections: connector.clone(),
            secrets: secret_store(profile, *app.state::<SecretStoreKind>()),
            registry: registry.clone(),
            suggestions,
        },
    )
    .await?;

    // The update check at app start (#1209): it reads each installed
    // adapter's latest release and records what it found, which Settings
    // shows. It changes no install, and it waits for nothing.
    let pool = state.pool.clone();
    tauri::async_runtime::spawn(async move {
        let endpoints = remote::Endpoints::default();
        if let Err(error) = installed::check_updates(&pool, &registry, &endpoints).await {
            tracing::warn!(%error, "the external adapters' update check did not run");
        }
    });

    // `manage` is the **last** step, and nothing between it and the scheduler's
    // creation can fail. Tauri's `manage` keeps the first value for a type, so
    // a second successful `start` in one process would silently leave a
    // scheduler on a closed pool behind; there is no such path today (a retry
    // only follows a bring-up that failed *before* this line), and this note is
    // what keeps it that way.
    if !app.manage(state) {
        tracing::error!(
            "the sync engine was started twice in one process; the second one is orphaned"
        );
    }
    Ok(())
}

/// What [`bring_up`] starts the engine over: everything [`start`] takes from
/// the database handle and the profile.
pub struct BringUp {
    /// The application pool.
    pub pool: PgPool,
    /// The scheduler's own bookkeeping pool, on the same database.
    pub sync_pool: PgPool,
    /// Where each run takes its dedicated connection, on the same database.
    pub connections: knobas_db::embedded::Connector,
    pub secrets: Arc<dyn SecretStore>,
    /// The registry, the installed adapters loaded into it: the process's
    /// ([`Registry::for_process`]) in the app.
    pub registry: Registry,
    /// The process's one suggestion pass, requested after a run that ends
    /// OK and wrote to the mirror
    /// ([`SuggestOnSync`](crate::suggestion_pass::SuggestOnSync), #1485):
    /// the one bring-up built, never one of the scheduler's own.
    pub suggestions: crate::suggestion_pass::SuggestionPass,
}

/// [`start`]'s body below the database handle: start the scheduler over
/// the registry, which holds the installed external adapters (#1202)
/// already. The app's bring-up loads them ([`install::load_installed`])
/// before it stores the declarations, so the stored copy is the registry's
/// from the start (#2774; `tests/it/bring_up.rs` is the witness).
///
/// Split from `start` so a test can drive it without an `EmbeddedDb`.
///
/// # Errors
/// [`SourcesError::Db`] if the scheduler's startup reconciliation fails.
pub async fn bring_up<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    deps: BringUp,
) -> Result<SourcesState, SourcesError> {
    archive_done_contexts(&deps.pool, &deps.registry).await;
    let registry: Arc<dyn knobas_sync::scheduler::AdapterRegistry> = Arc::new(deps.registry);
    // One set for the background sends and the owed-link resolutions, which
    // the scheduler's shutdown awaits before it closes the pool (#1633).
    let background = knobas_sync::background::Background::new();
    let scheduler = start_scheduler(
        SchedulerDeps {
            pool: deps.sync_pool,
            connections: Arc::new(DbConnections(deps.connections)),
            registry: Arc::clone(&registry),
            secrets: Arc::clone(&deps.secrets),
            // The owed links of #1050 resolved after every run (`ArrivalLinks`),
            // and a suggestion pass requested after every OK one (#1485).
            // And the state words a run's source shows counted again after
            // a run that wrote (the state-colours bug, 2026-11-17).
            // Outermost, the files pass's index and its progress (the
            // everything-search decisions, D7): no pass for a test app that
            // manages no lifecycle, or an index bring-up could not open.
            events: Arc::new(files_on_sync::FilesOnSync::new(
                pick_on_sync::PickOnSync::new(
                    state_colours::CountOnSync::new(
                        crate::suggestion_pass::SuggestOnSync::new(
                            write_queue::ArrivalLinks::new(
                                TauriEvents::new(app.clone()),
                                deps.pool.clone(),
                                Arc::clone(&registry),
                                background.clone(),
                            ),
                            deps.suggestions,
                        ),
                        // The process's counter, which the read waits on; a test app
                        // that manages no lifecycle counts on one of its own.
                        {
                            use tauri::Manager as _;
                            app.try_state::<crate::Lifecycle>().map_or_else(
                                || state_colours::SeenCounter::new(Arc::clone(&registry)),
                                |lifecycle| lifecycle.seen_words().clone(),
                            )
                        },
                        deps.pool.clone(),
                    ),
                    // And the launcher's names read again after a run that wrote, a
                    // write that landed and an item's refresh (the fuzzy-search
                    // decisions, 2026-11-19, D3); a test app with no lifecycle reads
                    // into a picker nobody asks.
                    {
                        use tauri::Manager as _;
                        app.try_state::<crate::Lifecycle>()
                            .map_or_else(knobas_search::picker::Picker::default, |lifecycle| {
                                lifecycle.picker().clone()
                            })
                    },
                    deps.pool.clone(),
                ),
                {
                    use tauri::Manager as _;
                    app.try_state::<crate::Lifecycle>()
                        .map(|lifecycle| lifecycle.files())
                        .filter(knobas_files::FileIndex::is_open)
                        .map(|index| knobas_sync::code_files::Files {
                            index,
                            // A blob from a checkout here before the forge (D3).
                            clones: Some(Arc::new(
                                crate::checkout::files_from_clones::FromClones::new(
                                    deps.pool.clone(),
                                ),
                            )),
                        })
                },
                {
                    let to = app.clone();
                    move |progress: &knobas_sync::code_files::FilesProgress| {
                        crate::events::emit(&to, None, crate::events::CODE_FILES, progress);
                    }
                },
            )),
            timing: SchedulerTiming::default(),
            quit: knobas_sync::scheduler::Quit::default(),
        },
        background,
    )
    .await?;
    let live = live::LiveSources::default();
    // Pages show what knobas last read, from the session before too (ADR-0042).
    live.hold_in(deps.pool.clone());
    let fresh_to = app.clone();
    live.on_fresh(move |fresh| {
        crate::events::emit(&fresh_to, None, crate::events::VIEW_FRESH, fresh);
    });
    Ok(SourcesState {
        pool: deps.pool,
        scheduler,
        secrets: deps.secrets,
        registry,
        live,
    })
}

/// Start the scheduler over `deps`, holding `background` as its background
/// set, with every landed write followed by
/// [`write_queue::after_landing`] (#2094): the one way the app starts one,
/// so no send path, the scheduler's own flush tick included, can land a
/// write that nothing reads back. [`bring_up`] and [`test_scheduler`] start
/// theirs here, and so may a test that hands in deps of its own.
///
/// # Errors
/// As [`Scheduler::start_with_background`].
pub async fn start_scheduler(
    mut deps: SchedulerDeps,
    background: knobas_sync::background::Background,
) -> Result<Scheduler, sqlx::Error> {
    let (events, slot) = write_queue::FollowLandings::wrap(deps.events);
    deps.events = Arc::new(events);
    let scheduler = Scheduler::start_with_background(deps, background).await?;
    // Before any flush: the tick's first comes a startup delay after this,
    // and the commands have no scheduler to send through until it returns.
    let _ = slot.set(scheduler.downgrade());
    Ok(scheduler)
}

/// The one-time pass of #1501: archive every job context whose ticket the
/// mirror already holds done-like, so the inbox stops routing alerts through
/// jobs finished before the sync run kept `archived_at`.
///
/// After the installed adapters load, so an external adapter's done-like set
/// counts, and before the scheduler starts. Every bring-up runs it, and every
/// one after the first finds nothing to do: the statement archives only a
/// live context on a done anchor, and the sync run has already archived those
/// (`knobas_core::context::archive_done`). A failure is logged and starts the
/// engine anyway: the next sync run of each source does the same work.
async fn archive_done_contexts(pool: &PgPool, registry: &Registry) {
    let declarations = match paths::declared_paths(pool, registry).await {
        Ok(declarations) => declarations,
        Err(error) => {
            tracing::warn!(?error, "the done-job pass could not read the declarations");
            return;
        }
    };
    match knobas_core::context::archive_done(pool, &declarations).await {
        Ok(0) => {}
        Ok(archived) => tracing::info!(archived, "archived the contexts of done jobs"),
        Err(error) => tracing::warn!(%error, "the done-job pass did not run"),
    }
}

/// A scheduler over an already-open pool, for the IPC tests. **Tests only.**
///
/// It exists because `start` needs an `EmbeddedDb` -- the thing that hands out
/// connections outside every pool -- and `tests/it/ipc.rs` has a `test_pool`, not
/// a database handle. Everything else is the real thing: the real registry, the
/// real `TauriEvents`, real runs on real dedicated connections. Except the
/// suggestion pass after an OK run (#1485): a pass reads the whole mirror and
/// proposes into it, and these tests share one database, so a run here
/// requests none. `bring_up` is the path that carries it. Behind
/// `test-util` for the reason `AppState::over_pool` is: a production caller
/// would get a scheduler whose pool nothing owns.
///
/// **The caller names the database twice, and must name the same one both
/// times**: `pool` is the scheduler's bookkeeping, `connections` is where each
/// run takes its own dedicated connection (§10.6(c)). This took a connector of
/// its own choosing until #300, which was fine only while every test shared one
/// database -- a test that wants a private one (`scratch_database`, so that
/// `status_for` sees its runs and nobody else's) would otherwise get a
/// scheduler whose bookkeeping and whose runs are in *different* databases.
///
/// **The caller names the registry too**, and gives the same one to the
/// `SourcesState` it builds, so the scheduler and the commands see one list.
///
/// # Errors
/// [`sqlx::Error`] if the startup reconciliation fails.
#[cfg(feature = "test-util")]
pub async fn test_scheduler<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    connections: knobas_db::embedded::Connector,
    pool: PgPool,
    registry: Arc<dyn knobas_sync::scheduler::AdapterRegistry>,
) -> Result<Scheduler, sqlx::Error> {
    let background = knobas_sync::background::Background::new();
    start_scheduler(
        SchedulerDeps {
            connections: Arc::new(DbConnections(connections)),
            pool: pool.clone(),
            registry: Arc::clone(&registry),
            secrets: Arc::new(knobas_secrets::MemoryStore::new()),
            events: Arc::new(write_queue::ArrivalLinks::new(
                TauriEvents::new(app.clone()),
                pool,
                registry,
                background.clone(),
            )),
            timing: SchedulerTiming::default(),
            quit: knobas_sync::scheduler::Quit::default(),
        },
        background,
    )
    .await
}

/// Stop the scheduler, cancelling whatever is in flight.
///
/// **Must run before the database is stopped**: the runs hold connections
/// inside transactions, and closing the database under them is the stall the
/// carry-over describes. Safe to call twice -- `RunEvent::ExitRequested` can
/// fire more than once.
pub fn shutdown<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    let Some(state) = app.try_state::<SourcesState>() else {
        return; // bring-up failed before the scheduler existed
    };
    tracing::info!("stopping the sync scheduler");
    // Spawned and waited for by the wall clock, never `block_on` here: see
    // `knobas_sync::scheduler::finish_within`.
    let scheduler = state.scheduler.clone();
    let runtime = tauri::async_runtime::handle();
    let stopped = knobas_sync::scheduler::finish_within(
        runtime.inner(),
        knobas_sync::scheduler::QUIT_BOUND,
        async move { scheduler.shutdown().await },
    );
    if stopped.is_none() {
        tracing::error!(
            bound_s = knobas_sync::scheduler::QUIT_BOUND.as_secs(),
            "the sync scheduler did not stop in time: quitting without it"
        );
    }
}

/// After an adapter was installed, updated or uninstalled while the app runs
/// (#2774): store the declarations the registry now has, and fill again the
/// stored copies the change dropped ([`fill_declared`]), as bring-up does.
///
/// A change to the declarations that reaches tickets drops every ticket's
/// card, every source's (migration `0075`), and the next command's own
/// store of them made that change. Only bring-up filled them, so the Tickets
/// board read every ticket's payload until the next start: 750 ms a read
/// where it read 33 off the cards, on Björn's scale. A command spawns this
/// rather than waiting on it: at that scale storing a changed declaration
/// recomputes what it reaches for about 25 s. Failures are logged; the next
/// command stores the declarations again and the next start fills.
pub async fn adapters_changed(pool: &PgPool, registry: &Registry) {
    if let Err(error) = crate::commands::search::declare(pool, registry).await {
        tracing::warn!(
            ?error,
            "the changed adapters' declarations could not be stored"
        );
        return;
    }
    fill_declared(pool).await;
}

/// [`adapters_changed`] in the background, for a command that answers now.
pub fn spawn_adapters_changed(pool: &PgPool, registry: &Registry) {
    let (pool, registry) = (pool.clone(), registry.clone());
    tauri::async_runtime::spawn(async move { adapters_changed(&pool, &registry).await });
}

/// Fill the stored copies the declarations are read under, for the items
/// that have none (each fill is one read when none is owed): each ticket's
/// card (migration `0075`), then what a list draws of every item (`0081`),
/// then what Builds reads of a run (`0088`), one after another so no two
/// of one call run at once. Bring-up runs it after it stores the
/// declarations, and [`adapters_changed`] after an adapter changed them, so
/// two calls can overlap (an install right after `Ready`, or two installs):
/// each batch takes the item triggers' key shared and writes only the rows
/// no one wrote, and a declaration change takes it exclusive, so they
/// interleave and both end with every row written under the stored
/// declarations (`tests/it/item_card.rs`). A failed fill is logged; until
/// an item is filled its reads walk its payload, the same answer.
pub async fn fill_declared(pool: &PgPool) {
    let started = std::time::Instant::now();
    match knobas_core::item_card::fill(pool).await {
        Ok(batches) => tracing::info!(
            batches,
            ms = started.elapsed().as_millis(),
            "the tickets' cards are filled"
        ),
        Err(error) => tracing::warn!(%error, "the tickets' cards could not all be filled"),
    }
    let started = std::time::Instant::now();
    match knobas_core::item_row::fill(pool).await {
        Ok(batches) => tracing::info!(
            batches,
            ms = started.elapsed().as_millis(),
            "the lists' rows are filled"
        ),
        Err(error) => tracing::warn!(%error, "the lists' rows could not all be filled"),
    }
    let started = std::time::Instant::now();
    match knobas_core::item_run::fill(pool).await {
        Ok(batches) => tracing::info!(
            batches,
            ms = started.elapsed().as_millis(),
            "the runs' rows are filled"
        ),
        Err(error) => tracing::warn!(%error, "the runs' rows could not all be filled"),
    }
}

#[cfg(test)]
mod tests {
    use super::SecretStoreKind;

    /// #2384: the file store is the demo profile's in a debug build and
    /// nobody else's. The release row is the pin the issue asks for.
    #[test]
    fn only_a_debug_demo_keychain_request_uses_the_dev_secret_file() {
        use super::uses_dev_secret_file as uses;
        use SecretStoreKind::{Keychain, Memory};
        assert!(uses(Keychain, true, true), "debug demo: the file");
        assert!(!uses(Keychain, true, false), "release demo: the keychain");
        assert!(
            !uses(Keychain, false, false),
            "release user profile: the keychain"
        );
        assert!(
            !uses(Keychain, false, true),
            "debug user profile: the keychain"
        );
        assert!(!uses(Memory, true, true), "memory stays memory");
    }

    #[test]
    fn memory_in_any_case_is_the_memory_store_and_anything_else_the_keychain() {
        assert_eq!(
            SecretStoreKind::from_value(Some("memory")),
            SecretStoreKind::Memory
        );
        assert_eq!(
            SecretStoreKind::from_value(Some("MEMORY")),
            SecretStoreKind::Memory
        );
        assert_eq!(SecretStoreKind::from_value(None), SecretStoreKind::Keychain);
        assert_eq!(
            SecretStoreKind::from_value(Some("keychain")),
            SecretStoreKind::Keychain
        );
        assert_eq!(
            SecretStoreKind::from_value(Some("")),
            SecretStoreKind::Keychain
        );
    }

    /// The generated `SourceSummary` types `roles` and `role_misses` as
    /// required arrays (#1664), so the shell reads them with no fallback. That
    /// is only true while serde sends them when they are empty, as they are
    /// for the mock, which claims no role, and for a source whose claimed
    /// roles are all filled.
    #[test]
    fn a_summary_that_claims_and_misses_nothing_still_sends_both_arrays() {
        let summary = serde_json::to_value(super::SourceSummary {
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
                state: knobas_sync::config::AuthState::Ok,
                checked_at: None,
                detail: None,
                secret_expires_at: None,
                hold: None,
            },
            last_run: None,
            next_run_at: None,
            item_count: 0,
            auth_kind: None,
            kinds: Vec::new(),
            roles: Vec::new(),
            role_misses: Vec::new(),
            write_ops: Vec::new(),
        })
        .unwrap();
        assert_eq!(summary["roles"], serde_json::json!([]), "{summary}");
        assert_eq!(summary["role_misses"], serde_json::json!([]), "{summary}");
    }

    /// #1946: a keychain error names the keychain once. `SecretError` prints
    /// the store's own words, and the wrapper says where they came from: a
    /// locked keychain in add, update or test used to read
    /// `keychain: keychain: User interaction is not allowed.`
    #[test]
    fn a_keychain_error_names_the_keychain_once() {
        use knobas_secrets::SecretError;
        for (error, reads) in [
            (
                SecretError::Backend("User interaction is not allowed.".to_owned()),
                "keychain: User interaction is not allowed.",
            ),
            (
                SecretError::Unavailable,
                "keychain: the credential store refused access",
            ),
            (SecretError::NotFound, "keychain: no stored credential"),
        ] {
            let wrapped = super::SourcesError::Secret(error);
            assert_eq!(wrapped.to_string(), reads);
            assert_eq!(super::to_ipc(&wrapped, None).message, reads);
        }
    }
}
