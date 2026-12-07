//! The PostgreSQL a release build carries, and what a start still has to do
//! to have one (`docs/decisions/2026-11-14-knobas-ships-its-postgresql.md`).
//!
//! Each installer holds the upstream archive of the pinned version as one
//! file in its resources, `postgresql/postgresql-<version>.tar.gz`
//! (`tauri.conf.json`'s `bundle.resources`; `scripts/fetch-postgres.sh`
//! stages it and `release.yml` fails a build without it). Bring-up unpacks it
//! on a machine that has no PostgreSQL, so a first start needs no network. A
//! build without the file downloads, as every build did before.

use std::path::{Path, PathBuf};

use tauri::Manager;

/// The folder of the bundle's resources that holds the archive, and of this
/// crate that `bundle.resources` maps into it.
pub(crate) const RESOURCE_FOLDER: &str = "postgresql";

/// What a start has to do before PostgreSQL can run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Provision {
    /// It is installed on this machine.
    Installed,
    /// It is not, and this build carries its archive, here.
    Unpack(PathBuf),
    /// It is not, and this build carries none: the start downloads it.
    Download,
}

impl Provision {
    /// What this start has to do, on this machine and from this build.
    pub(crate) async fn of<R: tauri::Runtime>(handle: &tauri::AppHandle<R>) -> Self {
        if knobas_db::install::installed().await {
            return Self::Installed;
        }
        let Ok(resources) = handle.path().resource_dir() else {
            return Self::Download;
        };
        // A stat, so off the worker like the profile's.
        tokio::task::spawn_blocking(move || carried_archive(&resources))
            .await
            .ok()
            .flatten()
            .map_or(Self::Download, Self::Unpack)
    }

    /// The boot screen's line for what is about to take time, `None` when
    /// nothing unusual is. Shown verbatim, so each is what happens next.
    pub(crate) fn detail(&self, first_run: bool) -> Option<String> {
        let sentence = match (self, first_run) {
            (Self::Installed, false) => return None,
            (Self::Installed, true) => "first run: initialising PostgreSQL",
            (Self::Unpack(_), true) => "first run: unpacking and initialising PostgreSQL",
            (Self::Unpack(_), false) => "unpacking PostgreSQL",
            (Self::Download, true) => "first run: downloading and initialising PostgreSQL",
            (Self::Download, false) => "downloading PostgreSQL",
        };
        Some(sentence.to_owned())
    }

    /// Unpack the archive this build carries, if that is what the start has
    /// to do. A failure is returned as text for [`explain`] and is not the
    /// start's: [`knobas_db::EmbeddedDb::start`] downloads what is missing.
    pub(crate) async fn install(&self) -> Option<String> {
        let Self::Unpack(archive) = self else {
            return None;
        };
        match knobas_db::install::install_from(archive).await {
            Ok(_) => None,
            Err(error) => {
                tracing::error!(%error, "the PostgreSQL this build carries did not unpack: downloading it instead");
                Some(error.to_string())
            }
        }
    }
}

/// The archive under `resources`, if this build carries the pinned version's.
fn carried_archive(resources: &Path) -> Option<PathBuf> {
    let archive = resources
        .join(RESOURCE_FOLDER)
        .join(knobas_db::install::archive_name());
    archive.is_file().then_some(archive)
}

/// A start that failed for want of PostgreSQL, said as what a person can act
/// on; any other error as it is.
///
/// `knobas-db` names the version, the place and the failed request. Only the
/// app knows whether this build carried a copy, and that a release installer
/// does: `unpack_failure` is [`Provision::install`]'s answer.
pub(crate) fn explain(
    error: knobas_db::DbError,
    provision: &Provision,
    unpack_failure: Option<&str>,
) -> Box<dyn std::error::Error + Send + Sync> {
    if !matches!(error, knobas_db::DbError::NotInstalled { .. }) {
        return error.into();
    }
    match (provision, unpack_failure) {
        (Provision::Unpack(_), Some(unpack)) => format!(
            "The PostgreSQL this copy of knobas carries could not be unpacked, and downloading \
             it failed too. Reinstall knobas or connect to the internet, then retry. {unpack}. {error}"
        ),
        _ => format!(
            "knobas needs PostgreSQL, and this copy carries none. It tried to download it and \
             could not. Connect to the internet or set a proxy and retry, or install knobas from \
             a release installer, which carries PostgreSQL. {error}"
        ),
    }
    .into()
}
