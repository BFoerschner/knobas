//! Installing PostgreSQL from the archive a release build carries.
//!
//! A release installer holds the upstream archive of the pinned version as
//! one file in its resources (`docs/decisions/2026-11-14-knobas-ships-its-postgresql.md`).
//! [`install_from`] unpacks it into the shared installation directory, where
//! [`EmbeddedDb::start`](crate::EmbeddedDb::start) then finds PostgreSQL
//! installed and downloads nothing. A build without the file (`just dev`, a
//! test run) calls nothing here and downloads on a machine's first start, as
//! every build did before.
//!
//! The archive is unpacked rather than run where the installer put it: a
//! server that outlives the app (an orphan the next start adopts) keeps its
//! binaries through an upgrade or a removal of the app, an AppImage's mount is
//! gone the moment the app exits, and files a program writes carry no macOS
//! quarantine flag, where the files inside a downloaded `.app` do.

use std::path::{Path, PathBuf};

use crate::embedded::{DbError, PG_VERSION_REQ, installation_dir};

/// The pinned PostgreSQL version alone, `18.6.1`: [`PG_VERSION_REQ`] is a
/// semver requirement (`=18.6.1`), and a directory or a file is named after
/// the version.
#[must_use]
pub fn pinned_version() -> &'static str {
    PG_VERSION_REQ.trim_start_matches(['=', '^', '~', ' '])
}

/// File name of the archive a release build carries, `postgresql-18.6.1.tar.gz`.
///
/// The version is in the name, so a build whose pin moved never unpacks an
/// archive staged for the version before: it does not find one.
#[must_use]
pub fn archive_name() -> String {
    format!("postgresql-{}.tar.gz", pinned_version())
}

/// Where the pinned version is installed: `~/.theseus/postgresql/18.6.1`.
fn version_dir() -> PathBuf {
    installation_dir().join(pinned_version())
}

/// Whether the pinned PostgreSQL is installed on this machine, by the test
/// `postgresql_embedded` and its extractor both use: the version's directory
/// is there. It is renamed into place whole, so it is never half an install.
pub async fn installed() -> bool {
    tokio::task::spawn_blocking(|| version_dir().exists())
        .await
        .unwrap_or(false)
}

/// Install the pinned PostgreSQL from `archive`, unless it is installed.
/// Answers whether this call unpacked it.
///
/// `archive` is the upstream `.tar.gz` of the pinned version for this
/// platform. It is unpacked by the extractor a download goes through, into a
/// scratch directory beside the target and renamed into place, so an unpack
/// cut short leaves no version directory and the next start unpacks again.
///
/// # Errors
///
/// [`DbError::Io`] when the archive cannot be read, and
/// [`DbError::BundledArchive`] when it cannot be unpacked. Neither is final
/// for a caller that goes on to [`EmbeddedDb::start`](crate::EmbeddedDb::start):
/// that start downloads what is still missing.
pub async fn install_from(archive: &Path) -> Result<bool, DbError> {
    unpack(archive, &version_dir()).await
}

/// Make every unpack of a theseus archive go through [`extract`], whether it
/// is [`install_from`]'s or the download `EmbeddedDb::start` falls back to.
/// Called before either can run; registering twice is harmless, and this
/// registers once.
///
/// `postgresql_archive` 0.21's own extractor writes files, directories and
/// symlinks, and skips hard links. theseus's 18.6.1 builds for Linux and macOS
/// (`PG_VERSION_REQ`) each store 257 of their time zones as hard links,
/// `UTC` among them, so with it the server refuses knobas's `TimeZone=UTC`
/// ("invalid value for parameter"). 0.22 keeps them, and also rewrites the
/// command builders knobas's start depends on (the `-F` before
/// `-c fsync=on`, see `Cargo.toml`), so it waits for its own change. Nor can
/// it leave anything out, and knobas leaves out [`LEFT_OUT`].
pub(crate) fn register_extractor() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        // Newer registrations are tried first, so this one wins for theseus's
        // URL. The registry's lock is only poisoned by a panic inside it.
        let registered = postgresql_archive::extractor::registry::register(
            |url| Ok(url.starts_with(postgresql_archive::configuration::theseus::URL)),
            extract,
        );
        if let Err(error) = registered {
            tracing::warn!(%error, "could not register knobas's extractor");
        }
    });
}

/// What an unpack leaves out, one install-relative path prefix per line of
/// `left-out.txt`, which `scripts/repack-postgres.py` reads too: an
/// installer carries an archive already without them, and a download of
/// upstream's archive is unpacked without them here.
///
/// - The LLVM that PostgreSQL's JIT loads, which of theseus's 18.6.1 builds
///   only the Mac's carries (`lib/libLLVM.dylib`, 118 MB, its provider
///   `lib/llvmjit.dylib`, and the `lib/bitcode/` it inlines from). Without
///   the provider PostgreSQL plans and runs every query without JIT and says
///   nothing, as the Linux and Windows builds and the Mac's 18.6.0 always
///   have; knobas also starts it with `jit=off` (#2640). The Mac's unpack is
///   115 MB rather than 260, and 1.2 s rather than 2.0
///   (`docs/decisions/2026-11-23-linux-postgresql-carries-its-libraries.md`).
/// - Every GPL and GNU file (#2642): `psql` and GNU readline, and on Linux
///   GCC's runtime, libkeyutils, libxcrypt and libnsl, which the host
///   provides or nothing knobas runs loads
///   (`docs/decisions/2026-11-14-knobas-ships-its-postgresql.md`).
///
/// [`remove_left_out`] takes them out of an install unpacked before.
const LEFT_OUT: &str = include_str!("../left-out.txt");

/// The prefixes in [`LEFT_OUT`]: its lines less blanks and `#` comments.
fn left_out_prefixes() -> impl Iterator<Item = &'static str> {
    LEFT_OUT
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
}

/// Whether the install-relative `path` is left out: its names joined with
/// `/` start with one of [`LEFT_OUT`]'s prefixes, so a prefix naming a
/// directory covers everything under it.
fn left_out(path: &Path) -> bool {
    let Some(names) = path
        .iter()
        .map(std::ffi::OsStr::to_str)
        .collect::<Option<Vec<_>>>()
    else {
        return false;
    };
    let joined = names.join("/");
    left_out_prefixes().any(|prefix| joined.starts_with(prefix))
}

/// Take [`LEFT_OUT`] out of an install already in `version_dir`, which an
/// unpack from before knobas left it out still holds: the unpack is a no-op
/// once the version's directory exists, so nothing else ever would. That is
/// the JIT (#2640: every server knobas starts runs with `jit=off` anyway;
/// this gives the 143 MB back, and a server an older build left running,
/// adopted as it is, finds no provider to load either) and the GPL and GNU
/// files (#2642: `psql` and its readline, wherever in the install they sit).
///
/// Inside the install only: a `version_dir`, or a directory on the way to a
/// left-out name, that is a symlink is not entered, and a left-out name that
/// is a symlink loses the link, never what it points at. Best-effort: a
/// failure is logged, and the start goes on.
pub(crate) fn remove_left_out(version_dir: &Path) {
    let real_dir = |path: &Path| path.symlink_metadata().is_ok_and(|meta| meta.is_dir());
    if !real_dir(version_dir) {
        return;
    }
    for prefix in left_out_prefixes() {
        let (parent, _) = prefix.rsplit_once('/').unwrap_or(("", prefix));
        let mut dir = version_dir.to_path_buf();
        let mut inside_only = true;
        for name in parent.split('/').filter(|name| !name.is_empty()) {
            dir.push(name);
            inside_only &= real_dir(&dir);
        }
        if !inside_only {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if !left_out(&Path::new(parent).join(entry.file_name())) {
                continue;
            }
            let path = entry.path();
            // `file_type` does not follow a symlink, and `remove_dir_all`
            // removes the links it meets rather than what they point at.
            let removed = match entry.file_type() {
                Ok(kind) if kind.is_dir() => std::fs::remove_dir_all(&path),
                Ok(_) => std::fs::remove_file(&path),
                Err(error) => Err(error),
            };
            match removed {
                Ok(()) => {
                    tracing::info!(path = %path.display(), "removed what knobas leaves out of an older unpack")
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => {
                    tracing::warn!(%error, path = %path.display(), "could not remove what knobas leaves out of an older unpack");
                }
            }
        }
    }
}

/// `top/a/b` as `a/b`, or `None` for anything that is not plain names: the
/// archive's own top-level directory is not part of the install, and a name
/// that would leave it is not unpacked.
fn inside(path: &Path) -> Option<PathBuf> {
    let mut parts = path.components();
    parts.next()?;
    let rest: PathBuf = parts
        .map(|part| match part {
            std::path::Component::Normal(name) => Some(name),
            _ => None,
        })
        .collect::<Option<_>>()?;
    (!rest.as_os_str().is_empty()).then_some(rest)
}

/// The theseus `.tar.gz` `bytes` unpacked into the directory `directories`
/// names for `.`, less [`LEFT_OUT`], with the registry's `ExtractFn` shape,
/// `&Vec<u8>` and all. It is unpacked into a scratch directory beside that
/// one and renamed into place, so an unpack cut short leaves no version
/// directory. An install already there, or one another process renames into
/// place first, is left as it is and nothing is answered.
// The registry's `ExtractFn` takes `&Vec<u8>`; a slice would not register.
#[allow(clippy::ptr_arg)]
fn extract(
    bytes: &Vec<u8>,
    directories: &postgresql_archive::extractor::ExtractDirectories,
) -> postgresql_archive::Result<Vec<PathBuf>> {
    let into = directories.get_path(".")?;
    let parent = into.parent().ok_or_else(|| {
        postgresql_archive::Error::Unexpected(format!("{} has no parent", into.display()))
    })?;
    std::fs::create_dir_all(parent)?;
    if into.exists() {
        return Ok(Vec::new());
    }
    let scratch = tempfile::tempdir_in(parent)?;
    let written = unpack_entries(bytes, scratch.path())?;
    match std::fs::rename(scratch.path(), &into) {
        Ok(()) => {
            // Renamed away: nothing is left for its drop to remove.
            let _ = scratch.keep();
            Ok(written.into_iter().map(|path| into.join(path)).collect())
        }
        Err(_) if into.exists() => Ok(Vec::new()),
        Err(error) => Err(error.into()),
    }
}

/// Each entry of the `.tar.gz` `bytes` that is plain names under its
/// top-level directory and not [`LEFT_OUT`], written into `into` with that
/// directory stripped: directories; files with their permissions; symlinks
/// whose target is plain names, so it stays inside (on Unix, as upstream's
/// extractor; theseus's Windows archive has none); and hard links to a file
/// already written, or a copy where the filesystem has no hard links. Answers
/// the paths written, relative to `into`.
fn unpack_entries(bytes: &[u8], into: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut written = Vec::new();
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(bytes));
    for entry in archive.entries()? {
        let mut entry = entry?;
        let Some(path) = inside(&entry.path()?) else {
            continue;
        };
        if left_out(&path) {
            continue;
        }
        let to = into.join(&path);
        let kind = entry.header().entry_type();
        if kind.is_dir() {
            std::fs::create_dir_all(&to)?;
            continue;
        }
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent)?;
        }
        if kind.is_file() {
            #[cfg(unix)]
            let mode = entry.header().mode()? & 0o777;
            let mut file = std::fs::File::create(&to)?;
            std::io::copy(&mut entry, &mut file)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                file.set_permissions(std::fs::Permissions::from_mode(mode))?;
            }
        } else if kind.is_symlink() {
            let Some(target) = entry.link_name()? else {
                continue;
            };
            let plain = target
                .components()
                .all(|part| matches!(part, std::path::Component::Normal(_)));
            if !plain {
                continue;
            }
            #[cfg(unix)]
            std::os::unix::fs::symlink(&target, &to)?;
            #[cfg(not(unix))]
            continue;
        } else if kind.is_hard_link() {
            let Some(original) = entry.link_name()?.and_then(|name| inside(&name)) else {
                continue;
            };
            let original = into.join(original);
            if !original.is_file() {
                continue;
            }
            if std::fs::hard_link(&original, &to).is_err() {
                std::fs::copy(&original, &to)?;
            }
        } else {
            continue;
        }
        written.push(path);
    }
    Ok(written)
}

/// [`install_from`], into `version_dir`.
async fn unpack(archive: &Path, version_dir: &Path) -> Result<bool, DbError> {
    register_extractor();
    let started = std::time::Instant::now();
    let (from, into) = (archive.to_path_buf(), version_dir.to_path_buf());
    // The extractor is synchronous under its `async fn`: it inflates and
    // writes every file before it answers, 125 MB on Windows. So the whole of
    // it runs on a blocking thread, which drives the future itself.
    let runtime = tokio::runtime::Handle::current();
    let unpacked = tokio::task::spawn_blocking(move || {
        if into.exists() {
            return Ok(false);
        }
        let bytes = std::fs::read(&from).map_err(|source| DbError::io(&from, source))?;
        let extracted = runtime.block_on(postgresql_archive::extract(
            postgresql_archive::configuration::theseus::URL,
            &bytes,
            &into,
        ));
        match extracted {
            // Nothing extracted: another process installed it meanwhile.
            Ok(files) => Ok(!files.is_empty()),
            // Two first starts at once (the demo profile beside the default
            // one) both unpack, and the second rename finds the first's
            // directory in place. That is an install, not a failure.
            Err(_) if into.exists() => Ok(false),
            Err(source) => Err(DbError::BundledArchive {
                archive: from,
                source: Box::new(source),
            }),
        }
    })
    .await
    .map_err(|error| DbError::io(archive, std::io::Error::other(error)))??;
    if unpacked {
        tracing::info!(
            archive = %archive.display(),
            into = %version_dir.display(),
            ms = started.elapsed().as_millis(),
            "postgres unpacked from the archive this build carries"
        );
    }
    Ok(unpacked)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::embedded::{build_settings, launch};

    /// A `.tar.gz` laid out as upstream's: one top-level directory, which the
    /// extractor strips.
    fn archive_of(dir: &Path, fill: impl FnOnce(&mut tar::Builder<Vec<u8>>)) -> PathBuf {
        let mut tar = tar::Builder::new(Vec::new());
        tar.follow_symlinks(false);
        fill(&mut tar);
        let tar = tar.into_inner().unwrap();
        // Stored, not deflated: the extractor inflates either, and an
        // unoptimised test build deflates a whole install slowly.
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::none());
        std::io::Write::write_all(&mut gz, &tar).unwrap();
        let path = dir.join(archive_name());
        std::fs::write(&path, gz.finish().unwrap()).unwrap();
        path
    }

    /// An archive holding one program, `bin/postgres`, under the directory
    /// entries upstream's has: the extractor creates no parent of its own.
    fn small_archive(dir: &Path) -> PathBuf {
        archive_of(dir, |tar| {
            for directory in [
                "postgresql-18.6.0-some-target/",
                "postgresql-18.6.0-some-target/bin/",
            ] {
                let mut header = tar::Header::new_gnu();
                header.set_entry_type(tar::EntryType::Directory);
                header.set_size(0);
                header.set_mode(0o755);
                header.set_cksum();
                tar.append_data(&mut header, directory, std::io::empty())
                    .unwrap();
            }
            let body = b"#!/bin/sh\n";
            let mut header = tar::Header::new_gnu();
            header.set_size(body.len() as u64);
            header.set_mode(0o755);
            header.set_cksum();
            tar.append_data(
                &mut header,
                "postgresql-18.6.0-some-target/bin/postgres",
                &body[..],
            )
            .unwrap();
        })
    }

    #[test]
    fn the_archive_is_named_after_the_pinned_version() {
        // Every platform runs theseus's 18.6.1 (`PG_VERSION_REQ`).
        let want = "18.6.1";
        assert_eq!(pinned_version(), want);
        assert_eq!(archive_name(), format!("postgresql-{want}.tar.gz"));
        assert!(version_dir().ends_with(format!("postgresql/{want}")));
    }

    /// A hard link in the archive is in the install too. theseus's 18.6.1
    /// keeps `share/timezone/UTC` as one, and `postgresql_archive` 0.21 alone
    /// drops it: the server then refuses `TimeZone=UTC` and knobas never
    /// starts. A link whose path would leave the install is not followed.
    #[tokio::test]
    async fn a_hard_link_in_the_archive_is_unpacked_with_it() {
        let dir = tempfile::tempdir().unwrap();
        let archive = archive_of(dir.path(), |tar| {
            for directory in ["top/", "top/share/", "top/share/timezone/"] {
                let mut header = tar::Header::new_gnu();
                header.set_entry_type(tar::EntryType::Directory);
                header.set_size(0);
                header.set_mode(0o755);
                header.set_cksum();
                tar.append_data(&mut header, directory, std::io::empty())
                    .unwrap();
            }
            let body = b"TZif2 UTC";
            let mut header = tar::Header::new_gnu();
            header.set_size(body.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            tar.append_data(&mut header, "top/share/timezone/UCT", &body[..])
                .unwrap();
            for (link, to) in [
                ("top/share/timezone/UTC", "top/share/timezone/UCT"),
                ("top/share/timezone/Etc/UTC", "top/share/timezone/UCT"),
                ("top/share/timezone/away", "top/../../outside"),
            ] {
                let mut header = tar::Header::new_gnu();
                header.set_entry_type(tar::EntryType::Link);
                header.set_size(0);
                header.set_mode(0o644);
                tar.append_link(&mut header, link, to).unwrap();
            }
        });
        let into = dir.path().join("install").join(pinned_version());

        assert!(unpack(&archive, &into).await.unwrap());

        let zones = into.join("share").join("timezone");
        assert_eq!(std::fs::read(zones.join("UTC")).unwrap(), b"TZif2 UTC");
        assert_eq!(
            std::fs::read(zones.join("Etc").join("UTC")).unwrap(),
            b"TZif2 UTC"
        );
        assert!(!zones.join("away").exists());
        assert!(!dir.path().join("outside").exists());
    }

    /// The JIT's LLVM, which theseus's Mac build carries and knobas never
    /// loads, is not unpacked; what sits beside it in `lib/` is, a symlink
    /// to a name beside it included. A symlink whose target leaves the
    /// install is not made.
    #[tokio::test]
    async fn the_jit_is_left_out_of_the_unpack() {
        let dir = tempfile::tempdir().unwrap();
        let archive = archive_of(dir.path(), |tar| {
            for directory in [
                "top/",
                "top/lib/",
                "top/lib/bitcode/",
                "top/lib/bitcode/postgres/",
            ] {
                let mut header = tar::Header::new_gnu();
                header.set_entry_type(tar::EntryType::Directory);
                header.set_size(0);
                header.set_mode(0o755);
                header.set_cksum();
                tar.append_data(&mut header, directory, std::io::empty())
                    .unwrap();
            }
            for file in [
                "top/lib/libLLVM.dylib",
                "top/lib/llvmjit.dylib",
                "top/lib/llvmjit_types.bc",
                "top/lib/bitcode/postgres.index.bc",
                "top/lib/bitcode/postgres/main.bc",
                "top/lib/libpq.5.dylib",
                "top/lib/llvm-notes.txt",
                "top/share/bitcode",
            ] {
                let mut header = tar::Header::new_gnu();
                header.set_size(4);
                header.set_mode(0o644);
                header.set_cksum();
                tar.append_data(&mut header, file, &b"body"[..]).unwrap();
            }
            for (link, to) in [
                ("top/lib/libpq.dylib", "libpq.5.dylib"),
                ("top/lib/away", "../../outside"),
                ("top/lib/rooted", "/etc"),
            ] {
                let mut header = tar::Header::new_gnu();
                header.set_entry_type(tar::EntryType::Symlink);
                header.set_size(0);
                header.set_mode(0o777);
                tar.append_link(&mut header, link, to).unwrap();
            }
        });
        let into = dir.path().join("install").join(pinned_version());

        assert!(unpack(&archive, &into).await.unwrap());

        let lib = into.join("lib");
        for gone in [
            "libLLVM.dylib",
            "llvmjit.dylib",
            "llvmjit_types.bc",
            "bitcode",
        ] {
            assert!(!lib.join(gone).exists(), "lib/{gone} was unpacked");
        }
        assert_eq!(std::fs::read(lib.join("libpq.5.dylib")).unwrap(), b"body");
        assert_eq!(std::fs::read(lib.join("llvm-notes.txt")).unwrap(), b"body");
        assert_eq!(
            std::fs::read(into.join("share").join("bitcode")).unwrap(),
            b"body"
        );
        #[cfg(unix)]
        assert_eq!(std::fs::read(lib.join("libpq.dylib")).unwrap(), b"body");
        for refused in ["away", "rooted"] {
            assert!(
                lib.join(refused).symlink_metadata().is_err(),
                "lib/{refused} was made"
            );
        }
    }

    /// An install unpacked before knobas left the JIT out (#2640) loses it:
    /// the LLVM, its provider and the bitcode go, what sits beside them in
    /// `lib/` stays, and so does a `bitcode` outside `lib/`.
    #[test]
    fn an_old_install_loses_its_jit() {
        let dir = tempfile::tempdir().unwrap();
        let install = dir.path().join(pinned_version());
        let lib = install.join("lib");
        std::fs::create_dir_all(lib.join("bitcode").join("postgres")).unwrap();
        std::fs::create_dir_all(install.join("share")).unwrap();
        for file in [
            "lib/libLLVM.dylib",
            "lib/llvmjit.dylib",
            "lib/llvmjit_types.bc",
            "lib/bitcode/postgres.index.bc",
            "lib/bitcode/postgres/main.bc",
            "lib/libpq.5.dylib",
            "lib/llvm-notes.txt",
            "share/bitcode",
        ] {
            std::fs::write(install.join(file), b"body").unwrap();
        }

        remove_left_out(&install);

        for gone in [
            "libLLVM.dylib",
            "llvmjit.dylib",
            "llvmjit_types.bc",
            "bitcode",
        ] {
            assert!(
                lib.join(gone).symlink_metadata().is_err(),
                "lib/{gone} is still there"
            );
        }
        for kept in ["lib/libpq.5.dylib", "lib/llvm-notes.txt", "share/bitcode"] {
            assert_eq!(
                std::fs::read(install.join(kept)).unwrap(),
                b"body",
                "{kept}"
            );
        }
        // Nothing else to do on the next start, and no complaint.
        remove_left_out(&install);
        remove_left_out(&dir.path().join("not-installed"));
    }

    /// An install unpacked before knobas left its GPL files out (#2642) loses
    /// every one of them, wherever it sits, not only in `lib/`: a `psql`
    /// left without its readline would be a program that can't start. What
    /// only starts alike stays.
    #[test]
    fn an_old_install_loses_its_gpl_files() {
        let dir = tempfile::tempdir().unwrap();
        let install = dir.path().join(pinned_version());
        let gone = [
            "bin/psql",
            "lib/libreadline.so.8",
            "lib/libstdc++.so.6",
            "lib/python3.11/lib-dynload/readline.cpython-311-x86_64-linux-gnu.so",
            "lib/python3.11/lib-dynload/_crypt.cpython-311-x86_64-linux-gnu.so",
            "dependency-notices/readline/0-COPYING",
        ];
        let kept = [
            "bin/pg_dump",
            "lib/libcrypto.so.3",
            "lib/python3.11/lib-dynload/_ssl.cpython-311-x86_64-linux-gnu.so",
            "share/psqlrc.sample",
            "dependency-notices/libxml2/0-COPYING",
        ];
        for file in gone.iter().chain(&kept) {
            let path = install.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, b"body").unwrap();
        }

        remove_left_out(&install);

        for file in gone {
            assert!(
                install.join(file).symlink_metadata().is_err(),
                "{file} is still there"
            );
        }
        assert!(!install.join("dependency-notices/readline").exists());
        for file in kept {
            assert_eq!(
                std::fs::read(install.join(file)).unwrap(),
                b"body",
                "{file}"
            );
        }
    }

    /// The sweep stays inside the install: a left-out name that is a symlink
    /// loses the link and never what it points at, and a `lib` that is a
    /// symlink is not entered at all.
    #[cfg(unix)]
    #[test]
    fn the_jit_sweep_never_follows_a_symlink_out() {
        let dir = tempfile::tempdir().unwrap();
        let outside = dir.path().join("outside");
        std::fs::create_dir_all(outside.join("bitcode")).unwrap();
        std::fs::write(outside.join("bitcode").join("main.bc"), b"theirs").unwrap();
        std::fs::write(outside.join("libLLVM.dylib"), b"theirs").unwrap();

        let install = dir.path().join("linked").join(pinned_version());
        let lib = install.join("lib");
        std::fs::create_dir_all(&lib).unwrap();
        std::os::unix::fs::symlink(outside.join("bitcode"), lib.join("bitcode")).unwrap();
        std::os::unix::fs::symlink(outside.join("libLLVM.dylib"), lib.join("libLLVM.dylib"))
            .unwrap();

        remove_left_out(&install);

        assert!(lib.join("bitcode").symlink_metadata().is_err());
        assert!(lib.join("libLLVM.dylib").symlink_metadata().is_err());
        assert_eq!(
            std::fs::read(outside.join("bitcode").join("main.bc")).unwrap(),
            b"theirs"
        );
        assert_eq!(
            std::fs::read(outside.join("libLLVM.dylib")).unwrap(),
            b"theirs"
        );

        // `lib` itself a link out of the install: nothing in it is touched.
        let elsewhere = dir.path().join("elsewhere").join(pinned_version());
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::os::unix::fs::symlink(&outside, elsewhere.join("lib")).unwrap();

        remove_left_out(&elsewhere);

        assert_eq!(
            std::fs::read(outside.join("libLLVM.dylib")).unwrap(),
            b"theirs"
        );
        assert!(outside.join("bitcode").join("main.bc").is_file());
    }

    /// No GPL or GNU file of theseus's archives is unpacked (#2642): `psql`
    /// and GNU readline with its licence text, GCC's runtime, libkeyutils,
    /// libxcrypt and libnsl with the Python modules that load them, and
    /// Windows' unused libcharset. Names that merely start alike stay:
    /// `libcrypto` is not `libcrypt`, and `psqlrc.sample` is no program.
    #[tokio::test]
    async fn no_gpl_file_is_unpacked() {
        let gone = [
            "bin/psql",
            "bin/psql.exe",
            "bin/charset-1.dll",
            "lib/libreadline.8.dylib",
            "lib/libreadline.so.8",
            "lib/libstdc++.so.6",
            "lib/libgcc_s.so.1",
            "lib/libkeyutils.so.1",
            "lib/libcrypt.so.1",
            "lib/libnsl.so.2",
            "lib/python3.11/lib-dynload/readline.cpython-311-x86_64-linux-gnu.so",
            "lib/python3.11/lib-dynload/_crypt.cpython-311-x86_64-linux-gnu.so",
            "lib/python3.11/lib-dynload/nis.cpython-311-x86_64-linux-gnu.so",
            "dependency-notices/readline/0-COPYING",
            "dependency-notices/libreadline8_amd64/0-copyright",
            "dependency-notices/libstdc++6_amd64/0-copyright",
        ];
        let kept = [
            "bin/pg_dump",
            "lib/libcrypto.so.3",
            "lib/libpq.so.5",
            "lib/python3.13/lib-dynload/readline.cpython-313-darwin.so",
            "share/psqlrc.sample",
            "dependency-notices/libxml2/0-COPYING",
        ];
        let dir = tempfile::tempdir().unwrap();
        let archive = archive_of(dir.path(), |tar| {
            for file in gone.iter().chain(&kept) {
                let mut header = tar::Header::new_gnu();
                header.set_size(4);
                header.set_mode(0o644);
                header.set_cksum();
                tar.append_data(&mut header, format!("top/{file}"), &b"body"[..])
                    .unwrap();
            }
        });
        let into = dir.path().join("install").join(pinned_version());

        assert!(unpack(&archive, &into).await.unwrap());

        for file in gone {
            assert!(!into.join(file).exists(), "{file} was unpacked");
        }
        for file in kept {
            assert_eq!(std::fs::read(into.join(file)).unwrap(), b"body", "{file}");
        }
    }

    /// The archive's own top-level directory is not part of the install, and
    /// a program in it is still one after the unpack.
    #[tokio::test]
    async fn an_archive_unpacks_into_the_version_directory() {
        let dir = tempfile::tempdir().unwrap();
        let archive = small_archive(dir.path());
        let into = dir.path().join("install").join(pinned_version());

        assert!(unpack(&archive, &into).await.unwrap());

        let postgres = into.join("bin").join("postgres");
        assert_eq!(std::fs::read(&postgres).unwrap(), b"#!/bin/sh\n");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&postgres).unwrap().permissions().mode();
            assert_eq!(mode & 0o111, 0o111, "the program lost its execute bits");
        }
        // No scratch directory and no lock file are left beside it.
        let left: Vec<_> = std::fs::read_dir(into.parent().unwrap())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(left, [std::ffi::OsString::from(pinned_version())]);
    }

    /// An installed version is not unpacked over, and its archive is not even
    /// read: the one here does not exist.
    #[tokio::test]
    async fn an_installed_version_is_left_as_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let into = dir.path().join(pinned_version());
        std::fs::create_dir_all(&into).unwrap();
        std::fs::write(into.join("kept"), "as it was").unwrap();

        let unpacked = unpack(&dir.path().join("no-such.tar.gz"), &into).await;

        assert!(!unpacked.unwrap());
        assert_eq!(
            std::fs::read_to_string(into.join("kept")).unwrap(),
            "as it was"
        );
    }

    #[tokio::test]
    async fn a_missing_archive_is_an_error_that_names_it() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join(archive_name());
        let into = dir.path().join(pinned_version());

        match unpack(&archive, &into).await {
            Err(DbError::Io { path, .. }) => assert_eq!(path, archive),
            other => panic!("expected the archive's read error, got {other:?}"),
        }
        assert!(!into.exists());
    }

    /// A file that is not an archive installs nothing: no version directory
    /// stands in for PostgreSQL, so the start that follows still installs it.
    #[tokio::test]
    async fn a_damaged_archive_is_an_error_and_installs_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join(archive_name());
        std::fs::write(&archive, b"not a gzip stream").unwrap();
        let into = dir.path().join("install").join(pinned_version());

        match unpack(&archive, &into).await {
            Err(error @ DbError::BundledArchive { .. }) => {
                let said = error.to_string();
                assert!(said.contains(&archive.display().to_string()), "{said}");
            }
            other => panic!("expected the unpack to fail, got {other:?}"),
        }
        assert!(!into.exists());
    }

    /// Settings for a server on `root`, whose PostgreSQL is looked for under
    /// `install` and downloaded from nowhere: the address names no repository,
    /// so a start that reaches for the network fails at once, on any machine.
    fn settings_without_a_network(root: &Path, install: &Path) -> postgresql_embedded::Settings {
        let mut settings = build_settings(root).unwrap();
        settings.installation_dir = install.to_path_buf();
        settings.releases_url = "http://127.0.0.1:9/no-such-repository".to_owned();
        settings
    }

    /// The whole of a first start on a machine with no PostgreSQL and no
    /// network: unpacked from the archive, `initdb`, started, queried.
    ///
    /// The archive is this machine's own install packed again, so the test
    /// runs the real programs for this platform through the extractor
    /// (symbolic links and execute bits included) and needs no download of
    /// its own beyond the one every embedded test shares.
    #[tokio::test]
    async fn a_first_start_from_the_archive_needs_no_network() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("db");
        let install = this_machines_install_unpacked(dir.path()).await;

        let db = launch(&root, settings_without_a_network(&root, &install))
            .await
            .expect("a start on the unpacked archive downloads nothing");
        let version: (String,) = sqlx::query_as("show server_version")
            .fetch_one(db.pool())
            .await
            .unwrap();
        assert!(pinned_version().starts_with(&version.0), "{}", version.0);
        db.stop().await.unwrap();
    }

    /// A start on an install unpacked before knobas left the JIT out (#2640)
    /// takes the JIT out of it first, and its server runs with JIT off.
    #[tokio::test]
    async fn a_start_takes_the_jit_out_of_an_old_install() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("db");
        let install = this_machines_install_unpacked(dir.path()).await;
        let lib = install.join(pinned_version()).join("lib");
        std::fs::create_dir_all(lib.join("bitcode")).unwrap();
        for file in [
            "libLLVM.dylib",
            "llvmjit.dylib",
            "bitcode/postgres.index.bc",
        ] {
            std::fs::write(lib.join(file), b"left by an older unpack").unwrap();
        }

        let db = launch(&root, settings_without_a_network(&root, &install))
            .await
            .expect("the old install starts");
        let jit: (String,) = sqlx::query_as("select current_setting('jit')")
            .fetch_one(db.pool())
            .await
            .unwrap();
        db.stop().await.unwrap();

        for gone in ["libLLVM.dylib", "llvmjit.dylib", "bitcode"] {
            assert!(!lib.join(gone).exists(), "lib/{gone} outlived the start");
        }
        assert_eq!(jit.0, "off");
    }

    /// This machine's own install, packed again and unpacked through the
    /// extractor under `dir/install`, which is answered: an installation
    /// directory for [`settings_without_a_network`].
    async fn this_machines_install_unpacked(dir: &Path) -> PathBuf {
        let install = dir.join("install");
        // This machine's install, present after any embedded start.
        let warm = tempfile::tempdir().unwrap();
        crate::EmbeddedDb::start(crate::DbConfig {
            root_dir: warm.path().to_path_buf(),
            existing_url: None,
        })
        .await
        .expect("the machine's own PostgreSQL starts")
        .stop()
        .await
        .unwrap();
        let installed = version_dir();
        let archive = archive_of(dir, |tar| {
            tar.append_dir_all("postgresql-18.6.0-this-machine", &installed)
                .unwrap();
        });

        assert!(
            unpack(&archive, &install.join(pinned_version()))
                .await
                .unwrap()
        );
        install
    }

    /// Without the archive the same start has nothing to install from, and
    /// says so by the version and the place, not as a failed request alone.
    #[tokio::test]
    async fn a_first_start_with_nothing_to_install_from_says_what_is_missing() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("db");
        let install = dir.path().join("install");

        let Err(error) = launch(&root, settings_without_a_network(&root, &install)).await else {
            panic!("nothing is installed and nothing can be downloaded")
        };

        match &error {
            DbError::NotInstalled {
                version,
                installation_dir,
                ..
            } => {
                assert_eq!(version, pinned_version());
                assert!(installation_dir.starts_with(&install));
            }
            other => panic!("expected the install to be what failed, got {other:?}"),
        }
        let said = error.to_string();
        assert!(
            said.contains(&format!("PostgreSQL {} is not installed", pinned_version())),
            "{said}"
        );
        assert!(
            !root.join("data").join("PG_VERSION").exists(),
            "no data directory is made without PostgreSQL"
        );
    }
}
