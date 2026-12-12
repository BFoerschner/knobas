//! `knobas-app live-sources apply|remove --demo` (#2371): one source per live
//! product on the demo profile, without the Settings form.
//!
//! **The app's own path, not a side door.** Each source goes through
//! `sources::crud` -- `add` or `update`, then `set_secret`, which stores the
//! credential in the profile's secret store and tests it -- so the row
//! and the credential land exactly where the app reads them. `testenv/
//! live-sources.sh` builds the list from `testenv/seed --env` and pipes it in.
//!
//! **Debug builds and the demo profile only.** A release binary refuses, so an
//! installed knobas carries no way to write credentials from a pipe, and the
//! real profile is never touched (P13). In a debug build the demo profile's
//! secret store is its `dev-secrets.json`, not the keychain (#2384), so any
//! debug binary or bundle reads what this wrote without a prompt.
//!
//! **An external adapter first** (#2728). `--install <manifest>` installs a
//! local manifest's adapter through `sources::install` before the sources are
//! applied, once ([`install_local`]): `testenv/fixture-sources.sh` installs
//! the fixture this way for `just fixture-demo`.
//!
//! **A mirror sample last** (#2930). `--mirror-sample <id> <dir>` writes the
//! JSONL items in `<dir>` into the mirror of the source `<id>` as one run of
//! it ([`load_mirror_sample`]), after the sources are applied. A sample keeps no
//! server, so its source's credential test failing does not fail the run:
//! `testenv/orchestra-sample.sh` fills the Orchestra source of
//! `just orchestra-demo` this way.

use std::io::Read as _;
use std::sync::Arc;

use knobas_secrets::SecretStore;
use knobas_sync::config::{self, AuthState, CredentialHealth};
use knobas_sync::scheduler::AdapterRegistry;
use sqlx::PgPool;

use crate::sources::install::{self, InstallError};
use crate::sources::installed;
use crate::sources::live::LiveSources;
use crate::sources::remote::{Endpoints, Origin};
use crate::sources::{NewSource, SecretInput, SourcePatch, SourcesError, crud};

mod sample;
pub use sample::load_mirror_sample;

/// The first argument that selects this subcommand.
pub const ARG: &str = "live-sources";

/// Whether [`apply`] created the source or updated it in place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Applied {
    Added,
    Updated,
}

/// What [`apply`] did to one source, and what its credential test said.
#[derive(Debug)]
pub struct Outcome {
    pub applied: Applied,
    pub health: CredentialHealth,
}

/// Add `source`, or bring the one under its id up to it: address,
/// configuration, name, interval, and the credential. Either way the
/// credential is stored and tested by `crud::set_secret`, so a second run
/// with the same input changes nothing, and one with a rotated token stores
/// the new token.
///
/// # Errors
/// [`SourcesError::Invalid`] for a source of another adapter kind under the
/// id (a kind never changes, P10), and whatever `crud` refuses.
pub async fn apply(
    pool: &PgPool,
    secrets: &Arc<dyn SecretStore>,
    registry: &Arc<dyn AdapterRegistry>,
    live: &LiveSources,
    source: NewSource,
) -> Result<Outcome, SourcesError> {
    let id = source.id.clone();
    let secret = SecretInput {
        value: source.secret.value.clone(),
        account: source.secret.account.clone(),
    };
    let applied = match config::get(pool, &id).await? {
        Some(row) if row.adapter_kind != source.adapter_kind => {
            return Err(SourcesError::Invalid(format!(
                "source {id:?} is a {} source, not {}; remove it first",
                row.adapter_kind, source.adapter_kind
            )));
        }
        Some(_) => {
            let patch = SourcePatch {
                display_name: Some(source.display_name),
                base_url: Some(source.base_url),
                config: Some(source.config),
                sync_interval_secs: Some(source.sync_interval_secs),
                sync_by_hand: source.sync_by_hand,
                enabled: Some(source.enabled),
            };
            crud::update(pool, secrets, registry.as_ref(), &id, patch).await?;
            Applied::Updated
        }
        None => {
            crud::add(pool, secrets, registry.as_ref(), source).await?;
            Applied::Added
        }
    };
    let health = crud::set_secret(pool, secrets, registry, live, &id, secret).await?;
    Ok(Outcome { applied, health })
}

/// What [`install_local`] did with a manifest (#2728).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Installed {
    /// Its adapter was not installed, and now is.
    Added,
    /// The installed one is this artifact already: nothing written.
    Unchanged,
    /// Another artifact of the kind was installed; this one replaced it,
    /// and the kind's sources stay.
    Updated,
}

/// Install the adapter of the local manifest at `manifest_path` into the
/// profile whose artifact store is `store`, through `sources::install`, and
/// only once: an install of the same artifact is left as it is. A rebuilt
/// artifact (another hash) goes through `installed::update`, so the kind's
/// sources and what they synced stay. A manifest under another path than the
/// install's (another checkout's build) becomes the install's origin first,
/// so the update reads this one. `just fixture-demo`'s install.
///
/// # Errors
/// [`InstallError`] naming the check that refused the manifest or artifact,
/// or what failed.
pub async fn install_local(
    pool: &PgPool,
    registry: &crate::sources::Registry,
    live: &LiveSources,
    store: &std::path::Path,
    manifest_path: &std::path::Path,
) -> Result<Installed, InstallError> {
    let path =
        std::path::absolute(manifest_path).map_err(|error| InstallError::ManifestUnreadable {
            path: manifest_path.display().to_string(),
            error,
        })?;
    let text =
        std::fs::read_to_string(&path).map_err(|error| InstallError::ManifestUnreadable {
            path: path.display().to_string(),
            error,
        })?;
    let manifest = knobas_wasm_host::manifest::Manifest::parse(&text)?;
    let kind = manifest.adapter_kind.as_str();
    let row: Option<(String, String, Option<String>)> = sqlx::query_as(
        "select artifact_sha256, source_url, tag from knobas.external_adapter
          where adapter_kind = $1",
    )
    .bind(kind)
    .fetch_optional(pool)
    .await?;
    let Some((sha256, source_url, tag)) = row else {
        install::install(pool, registry, store, &path).await?;
        return Ok(Installed::Added);
    };
    if sha256 == manifest.artifact.sha256 {
        return Ok(Installed::Unchanged);
    }
    // The origin as the install records a local one, so the update reads
    // this manifest. No app path moves an origin: the one write here that
    // is not the install's or the update's, and a refused update takes it
    // back, so a refusal changes nothing installed, as `installed::update`
    // promises.
    let origin = Origin::Local(path).record(&Endpoints::default());
    let moved = source_url != origin;
    if moved {
        set_origin(pool, kind, &origin, None).await?;
    }
    let updated = installed::update(
        pool,
        registry,
        live,
        store,
        &Endpoints::default(),
        kind,
        None,
        &[],
    )
    .await;
    if let Err(error) = updated {
        if moved {
            set_origin(pool, kind, &source_url, tag.as_deref()).await?;
        }
        return Err(error);
    }
    Ok(Installed::Updated)
}

/// Record `source_url` and `tag` as where the install of `kind` came from.
async fn set_origin(
    pool: &PgPool,
    kind: &str,
    source_url: &str,
    tag: Option<&str>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "update knobas.external_adapter set source_url = $2, tag = $3 where adapter_kind = $1",
    )
    .bind(kind)
    .bind(source_url)
    .bind(tag)
    .execute(pool)
    .await
    .map(drop)
}

/// Remove the source `id` with what it synced, and its credential. `false`
/// when there was none.
///
/// # Errors
/// Whatever `crud::delete` refuses but absence.
pub async fn remove(
    pool: &PgPool,
    secrets: &Arc<dyn SecretStore>,
    live: &LiveSources,
    id: &str,
) -> Result<bool, SourcesError> {
    match crud::delete(pool, secrets, live, id, true).await {
        Ok(()) => Ok(true),
        Err(SourcesError::NotFound(_)) => Ok(false),
        Err(error) => Err(error),
    }
}

/// The subcommand, when the process was started as one: its exit code.
/// `None` for every other start, which goes on to be the app.
#[must_use]
pub fn main_if_asked() -> Option<i32> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) != Some(ARG) {
        return None;
    }
    Some(match run(&args[1..]) {
        Ok(()) => 0,
        Err(message) => {
            eprintln!("live-sources: {message}");
            1
        }
    })
}

const USAGE: &str = "usage: knobas-app live-sources apply|remove --demo [--data-dir <dir>] \
                     [--install <manifest>] [--mirror-sample <id> <dir>] [<id>...]  (apply reads a \
                     JSON array of sources on stdin; --install installs that adapter first, \
                     once; --mirror-sample writes the JSONL items in <dir> into <id>'s mirror last)";

fn run(args: &[String]) -> Result<(), String> {
    if !cfg!(debug_assertions) {
        return Err("only a debug build adds live sources".to_owned());
    }
    let (action, rest) = args.split_first().ok_or(USAGE)?;
    let mut demo = false;
    let mut data_dir = None;
    let mut ids = Vec::new();
    let mut manifest = None;
    let mut sample = None;
    let mut rest = rest.iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            crate::DEMO_FLAG => demo = true,
            // A scratch profile, for the recipe's own tests: the app data
            // directory the profile goes under, in place of the platform's.
            "--data-dir" => data_dir = Some(rest.next().ok_or(USAGE)?.into()),
            // An external adapter's local manifest, installed before the
            // sources are applied (`testenv/fixture-sources.sh`, #2728).
            "--install" => manifest = Some(std::path::PathBuf::from(rest.next().ok_or(USAGE)?)),
            // A mirror sample, written into a source's mirror last (#2930).
            "--mirror-sample" => {
                let id = rest.next().ok_or(USAGE)?.to_owned();
                sample = Some((id, std::path::PathBuf::from(rest.next().ok_or(USAGE)?)));
            }
            id => ids.push(id.to_owned()),
        }
    }
    if !demo {
        return Err(format!("only the demo profile: pass {}", crate::DEMO_FLAG));
    }
    if crate::sources::SecretStoreKind::from_env() == crate::sources::SecretStoreKind::Memory {
        return Err(format!(
            "{}=memory keeps credentials in this process only; unset it",
            crate::sources::SECRET_STORE_ENV
        ));
    }
    let app_data_dir = match data_dir {
        Some(dir) => dir,
        None => dirs::data_dir()
            .ok_or("no platform data directory")?
            .join(crate::APP_IDENTIFIER),
    };
    let profile = crate::Profile::new(true, &app_data_dir);
    let sources: Vec<NewSource> = match action.as_str() {
        "apply" => {
            let mut input = String::new();
            std::io::stdin()
                .read_to_string(&mut input)
                .map_err(|e| format!("stdin: {e}"))?;
            serde_json::from_str(&input).map_err(|e| format!("the sources on stdin: {e}"))?
        }
        "remove" => Vec::new(),
        _ => return Err(USAGE.to_owned()),
    };
    tauri::async_runtime::block_on(over_profile(&profile, manifest, sources, ids, sample))
}

async fn over_profile(
    profile: &crate::Profile,
    manifest: Option<std::path::PathBuf>,
    sources: Vec<NewSource>,
    remove_ids: Vec<String>,
    sample: Option<(String, std::path::PathBuf)>,
) -> Result<(), String> {
    // The demo profile's own server: refused while a demo window holds it,
    // which is the message to quit that window first.
    let db = knobas_db::EmbeddedDb::start(profile.db_config(None))
        .await
        .map_err(|e| format!("the demo profile's database ({e}); quit any demo knobas first"))?;
    let outcome = async {
        knobas_db::migrate::run(db.pool())
            .await
            .map_err(|e| format!("migrating: {e}"))?;
        let secrets =
            crate::sources::secret_store(profile, crate::sources::SecretStoreKind::Keychain);
        // The installed adapters as the app loads them, so a source of one
        // is added through the registry that holds it. Only when the run
        // installs one or adds a source of a kind not compiled in: loading
        // compiles each artifact (about 3 s for the fixture), which
        // `just live-demo`'s built-in sources never need.
        let installed = crate::sources::Registry::default();
        let store = install::store_dir(&profile.dir);
        let built_in: Vec<String> = installed
            .templates()
            .into_iter()
            .map(|d| d.adapter_kind)
            .collect();
        if manifest.is_some()
            || sample.is_some()
            || sources.iter().any(|s| !built_in.contains(&s.adapter_kind))
        {
            install::load_installed(db.pool(), &installed, &store)
                .await
                .map_err(|e| format!("loading the installed adapters: {e}"))?;
        }
        let live = LiveSources::default();
        if let Some(path) = manifest {
            let done = install_local(db.pool(), &installed, &live, &store, &path)
                .await
                .map_err(|e| format!("{}: {e}", path.display()))?;
            let verb = match done {
                Installed::Added => "installed",
                Installed::Unchanged => "already installed, unchanged",
                Installed::Updated => "updated to this build",
            };
            println!("{}: {verb}", path.display());
        }
        let registry: Arc<dyn AdapterRegistry> = Arc::new(installed);
        let mut failed = 0;
        // Added or updated, but the product refused the credential or did not
        // answer the test: a stale seed token, which the run must not pass
        // over as done (the app would show the source broken).
        let mut not_connected = Vec::new();
        for source in sources {
            let id = source.id.clone();
            match apply(db.pool(), &secrets, &registry, &live, source).await {
                Ok(o) => {
                    let verb = match o.applied {
                        Applied::Added => "added",
                        Applied::Updated => "updated",
                    };
                    let detail = o
                        .health
                        .detail
                        .map(|d| format!(" ({d})"))
                        .unwrap_or_default();
                    println!(
                        "{id}: {verb}, credential {}{detail}",
                        o.health.state.as_str()
                    );
                    // A sample's source has no server to answer the test.
                    let sampled = sample.as_ref().is_some_and(|(of, _)| *of == id);
                    if o.health.state != AuthState::Ok && !sampled {
                        not_connected.push(id);
                    }
                }
                Err(error) => {
                    failed += 1;
                    println!("{id}: not applied: {error}");
                }
            }
        }
        for id in remove_ids {
            match remove(db.pool(), &secrets, &live, &id).await {
                Ok(true) => println!("{id}: removed"),
                Ok(false) => println!("{id}: not there"),
                Err(error) => {
                    failed += 1;
                    println!("{id}: not removed: {error}");
                }
            }
        }
        if let Some((id, dir)) = &sample {
            match load_mirror_sample(db.pool(), registry.as_ref(), id, dir).await {
                Ok(report) => println!(
                    "{id}: {} items of the sample in {} written into its mirror",
                    report.upserted,
                    dir.display()
                ),
                Err(error) => {
                    failed += 1;
                    println!("{id}: sample not written: {error}");
                }
            }
        }
        if failed > 0 {
            Err(format!("{failed} source(s) failed"))
        } else if !not_connected.is_empty() {
            Err(format!(
                "{} saved but not connected: the credential testenv/seed recorded is stale \
                 or the product is not answering. Mint fresh ones with `just live-up \
                 <product>` in this checkout, then run this again (it updates in place)",
                not_connected.join(", ")
            ))
        } else {
            Ok(())
        }
    }
    .await;
    if let Err(error) = db.stop().await {
        eprintln!("live-sources: stopping the demo profile's database: {error}");
    }
    outcome
}
