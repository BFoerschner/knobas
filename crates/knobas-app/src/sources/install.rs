//! Installing an external adapter from a local manifest, and loading the
//! installed ones at app start (ADR-0028, issue #1202).
//!
//! **Install** reads a `knobas-adapter.json` and the artifact beside it, runs
//! every static check ([`knobas_wasm_host::manifest::check`]), refuses a kind
//! a built-in or an installed adapter already has, stores the artifact in
//! the profile's [`STORE_DIR`] under its hash, records the install in
//! `knobas.external_adapter` (migration `0051`) and adds the adapter to the
//! registry. Each refusal names its reason, which the reader is shown.
//!
//! **Load** reads every row at bring-up, hashes its stored artifact again and
//! refuses one whose hash is no longer the row's: the code that holds a
//! credential is the code the reader installed, or none. A refused adapter is
//! recorded on the registry, so its sources fail to build with the reason.
//! Load runs none of install's static checks: a check a knobas release adds
//! must not strand an adapter the reader already has (#2658), so one that
//! breaks a static rule loads, and Settings names the rule
//! ([`super::installed::AdapterStatus::fails`]).
//! The row's `hosts` become the adapter's allowlist (#1203), and its
//! `limits` the deadline and memory cap of every call into it (#1204), as
//! install's manifest made them.
//!
//! **Shown, then confirmed** (#2031). [`preview_install`] runs every check
//! install runs and writes nothing: it answers what the reader decides on,
//! the adapter's name, version, roles, hosts, limits and permissions, and the
//! hash the confirm sends back ([`confirm_sha256`]). The install that follows
//! is held to that hash, which covers the artifact and the manifest's hosts,
//! limits and permissions, so a release that moved in between is refused
//! rather than installed unseen.
//!
//! **Permissions** (#2659, ADR-0065): the install stores what the manifest
//! asks for and which of it the adapter holds (migration `0107`), and the
//! adapter loads holding that ([`WasmAdapter::with_permissions`]). An
//! install no reader confirmed takes no permission ([`held_to`]). The
//! reader may go without an optional one: the confirm names what the
//! dialog's switches declined (#2660), and Settings switches it later
//! ([`super::installed::switch_permission`], #2661).
//!
//! **From a release** (#1209): what the reader pastes may be a GitHub
//! repository URL or a manifest URL as well as a local path
//! ([`super::remote`]); the install records it in `source_url` with the
//! release's tag. Listing, the update check, update, uninstall and the
//! reinstall a restore makes are [`super::installed`].

use std::path::{Path, PathBuf};

use knobas_wasm_host::manifest::{self, Checked, Manifest, Refusal};
use knobas_wasm_host::permission::{self, Ask, Permission};
use knobas_wasm_host::{KeptForms, WasmAdapter};
use sqlx::PgPool;

use super::Registry;
use super::registry::{KindTaken, TakenBy};
use super::remote::{self, Endpoints, Origin, Pin};

/// The directory under the profile's that holds installed artifacts, each
/// named `<sha256>.wasm`, and the compiled form of each,
/// `<sha256>.cwasm` ([`knobas_wasm_host::KeptForms`], #3059).
pub const STORE_DIR: &str = "adapters";

/// The store directory of a profile.
#[must_use]
pub fn store_dir(profile_dir: &Path) -> PathBuf {
    profile_dir.join(STORE_DIR)
}

/// What an install recorded (#1202, ADR-0028), and the adapter's descriptor
/// template: what the Add-source dialog chooses once the install answers, and
/// what `list_adapters` answers from then on.
#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
#[ts(export_to = "sources.ts")]
pub struct InstalledAdapter {
    pub adapter_kind: String,
    pub adapter_version: String,
    pub interface_version: String,
    pub source_url: String,
    /// The release's tag; `None` for a local manifest, which is no release.
    pub tag: Option<String>,
    pub artifact_sha256: String,
    pub hosts: Vec<String>,
    pub template: knobas_source::SourceDescriptor,
}

/// What the reader is shown before an install or an update (#2031): every
/// check has passed and nothing is written. `confirm_sha256` is what the
/// confirm sends back, so what installs is what was shown.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[ts(export_to = "sources.ts")]
pub struct AdapterPreview {
    pub adapter_kind: String,
    /// The descriptor's name, or the kind for an installed adapter refused at load.
    pub name: String,
    pub adapter_version: String,
    pub interface_version: String,
    pub source_url: String,
    /// The release's tag; `None` for a local manifest, which is no release.
    pub tag: Option<String>,
    pub artifact_sha256: String,
    /// What the confirm sends back: [`confirm_sha256`] of this release.
    pub confirm_sha256: String,
    /// The hosts it may reach, as the manifest writes them (`{base_url}`).
    pub hosts: Vec<String>,
    /// The roles its descriptor claims; empty for an installed adapter
    /// refused at load, whose descriptor was never read.
    pub roles: Vec<knobas_source::role::RoleClaim>,
    pub limits: AdapterLimits,
    /// The permissions its manifest asks for (#2659, ADR-0065), in its
    /// order. The confirm hash covers them.
    pub permissions: Vec<AdapterPermission>,
}

/// One permission a manifest asks for (#2659, ADR-0065), as written: the
/// dialog draws knobas' own words for the id beside the author's sentence.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[ts(export_to = "sources.ts")]
pub struct AdapterPermission {
    /// `credential` or `passwords` (`knobas_wasm_host::permission::Permission`).
    pub id: String,
    /// Declining it means not installing; an optional one the adapter works
    /// without and offers less.
    pub required: bool,
    /// The author's one sentence on what stops working without it. knobas
    /// does not judge it; it enforces only the denial.
    pub without: String,
}

impl AdapterPermission {
    /// The preview's lines of `asks`.
    #[must_use]
    pub fn of(asks: &[Ask]) -> Vec<Self> {
        asks.iter()
            .map(|ask| Self {
                id: ask.id.id().to_owned(),
                required: ask.required,
                without: ask.without.clone(),
            })
            .collect()
    }
}

/// The limits every call into the adapter is held to (#1204): what the
/// manifest asks for, each absent one at the host's default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[ts(export_to = "sources.ts")]
pub struct AdapterLimits {
    /// The deadline of one call, in seconds.
    pub deadline_secs: u32,
    /// Whether the manifest asks for the deadline; `false` is the default.
    pub deadline_asked: bool,
    /// The memory cap of one call, in MiB.
    pub memory_mib: u32,
    /// Whether the manifest asks for the memory cap; `false` is the default.
    pub memory_asked: bool,
    /// The bound of each source's kept memory, in KiB (#2665): what the
    /// adapter may keep in the reader's memory between calls.
    pub kept_kib: u32,
    /// Whether the manifest asks for the bound; `false` is the default.
    pub kept_asked: bool,
}

impl AdapterLimits {
    /// What `asked` comes to, each absent limit at the host's default.
    #[must_use]
    pub fn of(asked: &manifest::Limits) -> Self {
        let default_deadline =
            u32::try_from(knobas_wasm_host::limits::DEFAULT_DEADLINE.as_secs()).unwrap_or(u32::MAX);
        Self {
            deadline_secs: asked.deadline_secs.unwrap_or(default_deadline),
            deadline_asked: asked.deadline_secs.is_some(),
            memory_mib: asked
                .memory_mib
                .unwrap_or(knobas_wasm_host::limits::DEFAULT_MEMORY_MIB),
            memory_asked: asked.memory_mib.is_some(),
            kept_kib: asked
                .kept_kib
                .unwrap_or(knobas_wasm_host::limits::DEFAULT_KEPT_KIB),
            kept_asked: asked.kept_kib.is_some(),
        }
    }
}

impl AdapterPreview {
    /// The preview of a release fetched from `source_url` and checked.
    pub(crate) fn of(source_url: String, fetched: &Fetched) -> Self {
        let m = &fetched.checked.manifest;
        let template = fetched.checked.adapter.template();
        Self {
            adapter_kind: m.adapter_kind.clone(),
            name: template.name,
            adapter_version: m.adapter_version.clone(),
            interface_version: m.interface_version.clone(),
            source_url,
            tag: fetched.tag.clone(),
            artifact_sha256: m.artifact.sha256.clone(),
            confirm_sha256: confirm_sha256(&m.artifact.sha256, &m.hosts, &m.limits, &m.permissions),
            hosts: m.hosts.clone(),
            roles: template.roles,
            limits: AdapterLimits::of(&m.limits),
            permissions: AdapterPermission::of(&m.permissions),
        }
    }
}

/// Why an install did not happen.
#[derive(Debug, thiserror::Error)]
pub enum InstallError {
    #[error("cannot read the manifest {path}: {error}")]
    ManifestUnreadable { path: String, error: std::io::Error },
    #[error("install refused: {0}")]
    Refused(#[from] Refusal),
    #[error("install refused: {0}")]
    KindTaken(#[from] KindTaken),
    #[error("cannot store the artifact: {0}")]
    Store(std::io::Error),
    #[error("database: {0}")]
    Db(#[from] sqlx::Error),
    #[error("{0}")]
    Fetch(#[from] remote::FetchError),
    #[error("no external adapter of kind {0:?} is installed")]
    NotInstalled(String),
    #[error(
        "update refused: the latest release is adapter kind {release:?}, and the installed \
         adapter is {installed:?}"
    )]
    KindChanged { installed: String, release: String },
    #[error(
        "the release changed after it was checked: its artifact, hosts, limits or permissions are \
         not the ones shown"
    )]
    ReleaseChanged,
    /// An install or update with no confirm (no reader saw a preview) of a
    /// release that asks for a permission the adapter does not hold.
    #[error("the release asks for the permission {0:?}, which no reader confirmed")]
    Unconfirmed(String),
    /// A choice of permissions the adapter cannot hold: an unknown id, one
    /// it does not ask for, or a required one declined (#2660, #2661).
    #[error("{0}")]
    Permission(#[from] permission::Refused),
    #[error("uninstall asks about every source of {kind:?}; no answer for {missing}")]
    Unanswered { kind: String, missing: String },
    #[error("cannot remove the source {id}: {error}")]
    Remove {
        id: String,
        /// Boxed: a `SourcesError` is large on Windows (128 bytes and more),
        /// and would make every install's `Result` as large
        /// (`clippy::result_large_err`, found by `cargo xwin clippy`).
        error: Box<super::SourcesError>,
        /// The sources removed before this one, which the scheduler must
        /// still be told about.
        removed: Vec<super::installed::Removal>,
    },
}

impl InstallError {
    /// The frontend's shape: a refusal is the reader's to fix, a failing
    /// disk or database is not.
    #[must_use]
    pub fn to_ipc(&self) -> crate::IpcError {
        match self {
            Self::ManifestUnreadable { .. }
            | Self::Refused(_)
            | Self::KindChanged { .. }
            | Self::ReleaseChanged
            | Self::Unconfirmed(_)
            | Self::Permission(_)
            | Self::Unanswered { .. } => crate::IpcError::invalid(self),
            Self::Fetch(remote::FetchError::Unreachable { .. }) => {
                crate::IpcError::new(crate::IpcErrorCode::Unreachable, self)
            }
            Self::Fetch(_) => crate::IpcError::invalid(self),
            Self::KindTaken(_) => crate::IpcError::conflict(self),
            Self::NotInstalled(_) => crate::IpcError::not_found(self),
            Self::Remove { id, error, .. } => {
                let mut ipc = super::to_ipc(error, Some(id));
                ipc.message = self.to_string();
                ipc
            }
            Self::Store(_) | Self::Db(_) => crate::IpcError::internal(self),
        }
    }
}

/// Install the adapter `manifest_path` names (see the module docs).
///
/// # Errors
///
/// [`InstallError`], naming the check that refused it or what failed.
pub async fn install(
    pool: &PgPool,
    registry: &Registry,
    store: &Path,
    manifest_path: &Path,
) -> Result<InstalledAdapter, InstallError> {
    let manifest_path =
        std::path::absolute(manifest_path).map_err(|error| InstallError::ManifestUnreadable {
            path: manifest_path.display().to_string(),
            error,
        })?;
    install_origin(
        pool,
        registry,
        store,
        &Endpoints::default(),
        &Origin::Local(manifest_path),
        None,
        &[],
    )
    .await
}

/// Install from what the reader pasted (#1209): a GitHub repository URL
/// (its latest release), a manifest URL, or a local manifest's path.
///
/// `confirmed` is the [`AdapterPreview::confirm_sha256`] the reader was
/// shown ([`preview_install`]); a release it does not match is refused.
/// `declined` are the optional permissions the reader switched off in that
/// dialog (#2660): the adapter holds every other one it asks for.
///
/// # Errors
///
/// As [`install`], [`InstallError::Fetch`] when the release cannot be
/// found or read, [`InstallError::ReleaseChanged`] when it is not the
/// confirmed one, and [`InstallError::Permission`] when `declined` names a
/// required permission.
pub async fn install_from(
    pool: &PgPool,
    registry: &Registry,
    store: &Path,
    endpoints: &Endpoints,
    input: &str,
    confirmed: Option<&str>,
    declined: &[Permission],
) -> Result<InstalledAdapter, InstallError> {
    let origin = Origin::parse(input, endpoints)?;
    install_origin(
        pool, registry, store, endpoints, &origin, confirmed, declined,
    )
    .await
}

/// What installing from `input` would record, with every check install
/// runs, the kind's too, and nothing written (#2031).
///
/// # Errors
///
/// As [`install_from`], but never one that writes.
pub async fn preview_install(
    registry: &Registry,
    endpoints: &Endpoints,
    input: &str,
) -> Result<AdapterPreview, InstallError> {
    let origin = Origin::parse(input, endpoints)?;
    let fetched = fetch_checked(&origin, Pin::Latest, endpoints).await?;
    registry.check_free(&fetched.checked.manifest.adapter_kind)?;
    Ok(AdapterPreview::of(origin.record(endpoints), &fetched))
}

/// The hash a confirm is held to (#2031): over the artifact's hash and the
/// hosts, limits and permissions (#2659) the manifest asks for, which the
/// artifact's hash does not cover. The kind, the versions and the roles (a
/// custom role's page with them, #2725) are the artifact's own: the static
/// checks hold the manifest's to its descriptor.
#[must_use]
pub fn confirm_sha256(
    artifact_sha256: &str,
    hosts: &[String],
    limits: &manifest::Limits,
    permissions: &[Ask],
) -> String {
    let shown = serde_json::to_vec(&(artifact_sha256, hosts, limits, permissions))
        .expect("a hash, strings, numbers and booleans serialize");
    manifest::sha256(&shown)
}

/// Whether the fetched release may switch in: with a confirm, when it is the
/// `confirmed` one ([`InstallError::ReleaseChanged`] otherwise); without one,
/// when it asks for no permission beyond what the adapter already `held`
/// ([`InstallError::Unconfirmed`] otherwise), since nobody saw it asked for.
pub(crate) fn held_to(
    fetched: &Fetched,
    confirmed: Option<&str>,
    held: &[Permission],
) -> Result<(), InstallError> {
    let m = &fetched.checked.manifest;
    match confirmed {
        Some(confirmed)
            if confirmed
                != confirm_sha256(&m.artifact.sha256, &m.hosts, &m.limits, &m.permissions) =>
        {
            Err(InstallError::ReleaseChanged)
        }
        Some(_) => Ok(()),
        None => match m.permissions.iter().find(|ask| !held.contains(&ask.id)) {
            Some(ask) => Err(InstallError::Unconfirmed(ask.id.id().to_owned())),
            None => Ok(()),
        },
    }
}

/// A release's manifest and artifact, fetched and held to every static
/// check: what install and update both switch to.
pub(crate) struct Fetched {
    pub tag: Option<String>,
    pub checked: Checked,
}

/// Fetch the release `pin` names at `origin` and run the static checks.
pub(crate) async fn fetch_checked(
    origin: &Origin,
    pin: Pin<'_>,
    endpoints: &Endpoints,
) -> Result<Fetched, InstallError> {
    let located = remote::locate(origin, pin, endpoints)
        .await
        .map_err(|error| match (origin, error) {
            (Origin::Local(_), remote::FetchError::Unreadable { path, error }) => {
                InstallError::ManifestUnreadable { path, error }
            }
            (_, error) => error.into(),
        })?;
    let manifest = Manifest::parse(&located.manifest)?;
    let artifact = remote::artifact(&located, &manifest.artifact.file)
        .await
        .map_err(|error| match error {
            remote::FetchError::Unreadable { error, .. } => {
                InstallError::Refused(Refusal::ArtifactUnreadable {
                    file: manifest.artifact.file.clone(),
                    error,
                })
            }
            other => other.into(),
        })?;
    // Compiling a component takes a while; not on a runtime worker.
    let checked = tokio::task::spawn_blocking(move || manifest::check(manifest, artifact))
        .await
        .unwrap_or_else(|e| std::panic::resume_unwind(e.into_panic()))?;
    Ok(Fetched {
        tag: located.tag,
        checked,
    })
}

async fn install_origin(
    pool: &PgPool,
    registry: &Registry,
    store: &Path,
    endpoints: &Endpoints,
    origin: &Origin,
    confirmed: Option<&str>,
    declined: &[Permission],
) -> Result<InstalledAdapter, InstallError> {
    let fetched = fetch_checked(origin, Pin::Latest, endpoints).await?;
    held_to(&fetched, confirmed, &[])?;
    let held = permission::held_at_install(&fetched.checked.manifest.permissions, declined)?;
    let Fetched { tag, checked } = fetched;
    registry.check_free(&checked.manifest.adapter_kind)?;

    store_artifact(store, &checked.manifest.artifact.sha256, &checked.artifact)
        .await
        .map_err(InstallError::Store)?;
    keep_compiled(store, &checked.adapter).await;
    let m = &checked.manifest;
    let source_url = origin.record(endpoints);
    let inserted = sqlx::query(
        "insert into knobas.external_adapter
           (adapter_kind, adapter_version, interface_version, source_url, tag,
            artifact_sha256, hosts, limits, permissions, permissions_held)
         values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
    )
    .bind(&m.adapter_kind)
    .bind(&m.adapter_version)
    .bind(&m.interface_version)
    .bind(&source_url)
    .bind(&tag)
    .bind(&m.artifact.sha256)
    .bind(&m.hosts)
    .bind(sqlx::types::Json(&m.limits))
    .bind(sqlx::types::Json(&m.permissions))
    .bind(ids(&held))
    .execute(pool)
    .await;
    if let Err(error) = inserted {
        let unique = error
            .as_database_error()
            .and_then(sqlx::error::DatabaseError::code)
            .is_some_and(|code| code == "23505");
        return Err(if unique {
            KindTaken::new(&m.adapter_kind, TakenBy::Installed).into()
        } else {
            error.into()
        });
    }
    let template = checked.adapter.template();
    registry.add(
        checked
            .adapter
            .with_permissions(held)
            .with_kept_dir(kept_memory_dir(store, &m.adapter_kind)),
    )?;
    tracing::info!(kind = %m.adapter_kind, sha256 = %m.artifact.sha256, ?tag, "external adapter installed");
    Ok(InstalledAdapter {
        adapter_kind: m.adapter_kind.clone(),
        adapter_version: m.adapter_version.clone(),
        interface_version: m.interface_version.clone(),
        source_url,
        tag,
        artifact_sha256: m.artifact.sha256.clone(),
        hosts: m.hosts.clone(),
        template,
    })
}

/// The `install_adapter` command's body: install into `registry` (the sources
/// state's, which the scheduler shares), storing under `profile_dir`, going
/// without the optional permissions `declined` names by id.
///
/// # Errors
///
/// As [`install_from`], and [`InstallError::Permission`] for an id the host
/// does not know.
pub async fn install_for_profile(
    pool: &PgPool,
    registry: &Registry,
    profile_dir: &Path,
    input: &str,
    confirmed: &str,
    declined: &[String],
) -> Result<InstalledAdapter, InstallError> {
    install_from(
        pool,
        registry,
        &store_dir(profile_dir),
        &Endpoints::default(),
        input,
        Some(confirmed),
        &permission::parse_ids(declined)?,
    )
    .await
}

/// Where the artifact of hash `sha256` is stored.
#[must_use]
pub fn artifact_path(store: &Path, sha256: &str) -> PathBuf {
    store.join(format!("{sha256}.wasm"))
}

/// Write the artifact under its hash, through a temporary file renamed into
/// place, so a crash never leaves a half-written file under a hash.
pub(crate) async fn store_artifact(
    store: &Path,
    sha256: &str,
    bytes: &[u8],
) -> std::io::Result<()> {
    tokio::fs::create_dir_all(store).await?;
    let target = artifact_path(store, sha256);
    let partial = store.join(format!("{sha256}.wasm.partial"));
    tokio::fs::write(&partial, bytes).await?;
    tokio::fs::rename(&partial, &target).await
}

/// Keep the component the static check compiled beside its artifact, so
/// the next start reads it back rather than compiling it again (#3059).
/// Best-effort, as [`KeptForms`] is.
pub(crate) async fn keep_compiled(store: &Path, adapter: &WasmAdapter) {
    let (kept, adapter) = (KeptForms::new(store), adapter.clone());
    // Serializing and writing a few megabytes: not on a runtime worker.
    if let Err(error) = tokio::task::spawn_blocking(move || adapter.keep(&kept)).await {
        tracing::warn!(%error, "a compiled adapter component was not kept");
    }
}

/// How one installed adapter fared at load: `Ok` when it is in the
/// registry, else the reason it was refused.
pub type Loaded = (String, Result<(), String>);

/// Load every installed adapter into `registry`, refusing a stored artifact
/// that is missing, whose hash is no longer its row's, or that no longer
/// loads. Each refusal is logged and recorded on the registry.
///
/// Each adapter **replaces** the loaded one of its kind, as a restore's
/// reinstall does (LIFE-1, spec #1619): the app's registry is the process's, so a
/// bring-up retried after a failure finds every adapter the first attempt
/// loaded, and `add` refused each one as a kind already installed.
///
/// # Errors
///
/// [`sqlx::Error`] when the rows cannot be read.
pub async fn load_installed(
    pool: &PgPool,
    registry: &Registry,
    store: &Path,
) -> Result<Vec<Loaded>, sqlx::Error> {
    type Row = (
        String,
        String,
        Vec<String>,
        sqlx::types::Json<manifest::Limits>,
        Vec<String>,
    );
    let rows: Vec<Row> = sqlx::query_as(
        "select adapter_kind, artifact_sha256, hosts, limits, permissions_held
           from knobas.external_adapter
         order by adapter_kind",
    )
    .fetch_all(pool)
    .await?;
    let loaded = futures_util::future::join_all(rows.into_iter().map(
        |(kind, sha256, hosts, sqlx::types::Json(limits), held)| async move {
            let held = from_ids(&held);
            let path = artifact_path(store, &sha256);
            let adapter = match tokio::fs::read(&path).await {
                Err(error) => Err(format!("cannot read {}: {error}", path.display())),
                Ok(bytes) => {
                    let kind_owned = kind.clone();
                    let kept = KeptForms::new(store);
                    let kept_dir = kept_memory_dir(store, &kind);
                    tokio::task::spawn_blocking(move || {
                        load_one(&kind_owned, &sha256, &bytes, &hosts, &limits, held, &kept)
                            .map(|adapter| adapter.with_kept_dir(kept_dir))
                    })
                    .await
                    .unwrap_or_else(|e| Err(e.to_string()))
                }
            };
            (kind, adapter)
        },
    ))
    .await;
    let mut out = Vec::with_capacity(loaded.len());
    for (kind, adapter) in loaded {
        let outcome = adapter.and_then(|adapter| {
            // A rule a release added after this install refuses nothing
            // here (#2658): the adapter loads, and Settings names the rule.
            for broken in manifest::broken_rules(&adapter.template()) {
                tracing::warn!(%kind, %broken, "an installed external adapter breaks a static rule");
            }
            registry.replace(adapter).map_err(|e| e.to_string())
        });
        match &outcome {
            Ok(()) => tracing::info!(%kind, "external adapter loaded"),
            Err(reason) => {
                tracing::error!(%kind, %reason, "an installed external adapter is refused");
                registry.refuse(&kind, reason.clone());
            }
        }
        out.push((kind, outcome));
    }
    Ok(out)
}

/// Directory under `store` where `kind`'s per-source kept memory is persisted
/// across restarts.
pub(crate) fn kept_memory_dir(store: &Path, kind: &str) -> PathBuf {
    store.join("kept-memory").join(kind)
}

pub(crate) fn load_one(
    kind: &str,
    sha256: &str,
    bytes: &[u8],
    hosts: &[String],
    limits: &manifest::Limits,
    held: Vec<Permission>,
    kept: &KeptForms,
) -> Result<WasmAdapter, String> {
    let limits = knobas_wasm_host::limits::Limits::from_manifest(limits)?;
    let hosts = hosts
        .iter()
        .map(|entry| knobas_wasm_host::allow::HostPattern::parse(entry))
        .collect::<Result<Vec<_>, _>>()?;
    let found = manifest::sha256(bytes);
    if found != sha256 {
        return Err(format!(
            "the stored artifact's SHA-256 is {found}, and the install pinned {sha256}"
        ));
    }
    // Read back from the form an earlier start kept, so a start does not
    // compile every installed component again (#3059).
    let adapter = WasmAdapter::from_bytes_kept(bytes, kept).map_err(|e| e.to_string())?;
    tracing::debug!(%kind, compiled = ?adapter.compiled(), "external adapter component");
    if adapter.kind() != kind {
        return Err(format!(
            "the stored artifact is adapter kind {:?}, and the install recorded {kind:?}",
            adapter.kind()
        ));
    }
    Ok(adapter
        .with_hosts(hosts)
        .with_limits(limits)
        .with_permissions(held))
}

/// The ids of `held`, as `permissions_held` stores them.
pub(crate) fn ids(held: &[Permission]) -> Vec<String> {
    held.iter().map(|p| p.id().to_owned()).collect()
}

/// What `permissions_held` stores, read: an id this knobas does not know (a
/// row a later knobas wrote) is held by nothing.
pub(crate) fn from_ids(ids: &[String]) -> Vec<Permission> {
    ids.iter()
        .filter_map(|id| Permission::from_id(id))
        .collect()
}
