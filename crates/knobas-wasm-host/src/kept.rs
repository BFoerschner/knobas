//! A component's compiled form, kept in the profile between starts (#3059).
//!
//! Compiling Orchestra's 2.7 MB component took about 200 to 300 ms of every
//! start. An install or update keeps the form its static check compiled
//! ([`crate::WasmAdapter::keep`]), and a load that finds none compiles, as
//! before; either writes the compiled form beside the artifact as
//! `<digest>.cwasm`. A later load of the same artifact on the same engine
//! reads that file back instead.
//!
//! The file opens with a header naming the artifact's digest, the engine's
//! version and the SHA-256 of the compiled bytes after it. A load uses the
//! file only when all three hold; anything else (another artifact, another
//! wasmtime or engine configuration, a file cut short or changed, one
//! wasmtime refuses) compiles again and replaces the file.
//!
//! **What the form's hash does and does not prove.** wasmtime runs a
//! compiled form as native code, and it reads back a form whose code bytes
//! changed without noticing (`tests/it/kept_forms.rs`). The hash catches
//! that: a file cut short, torn or changed by accident is compiled over. It
//! is not a seal. Anyone who can write the profile can write a form whose
//! header matches, and it runs in knobas, outside the sandbox. That is
//! accepted: the profile belongs to the user and is no security boundary
//! (`knobas-app`'s `profile.rs`), and it already holds what such a writer
//! turns into native code at the next start, the embedded PostgreSQL's
//! data directory with its `postgresql.conf` (`shared_preload_libraries`).
//! The `.wasm` pin, which refuses a changed artifact, keeps its meaning
//! for what comes from outside: a release, a backup's tag and hash. A
//! backup carries no `.cwasm`.
//!
//! Keeping is best-effort: a profile that cannot be written loses the
//! saving, never the adapter.

use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

use sha2::Digest;
use wasmtime::Engine;
use wasmtime::component::Component;

/// Where compiled forms are kept, and for which engine.
#[derive(Debug, Clone)]
pub struct KeptForms {
    dir: PathBuf,
    engine: String,
}

/// How a loaded adapter's component came to be: compiled at this load, or
/// read back from the form an earlier load kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compiled {
    Anew,
    Kept,
}

const MAGIC: &str = "knobas-kept-component 1";

impl KeptForms {
    /// The compiled forms kept in `dir` for this knobas's engine.
    #[must_use]
    pub fn new(dir: &Path) -> Self {
        Self::for_engine(dir, &engine_version(crate::limits::engine()))
    }

    /// The compiled forms kept in `dir` for the engine whose version reads
    /// `engine`: what another wasmtime, or another configuration of it,
    /// keeps there. For tests of a version change.
    #[doc(hidden)]
    #[must_use]
    pub fn for_engine(dir: &Path, engine: &str) -> Self {
        Self {
            dir: dir.to_owned(),
            engine: engine.to_owned(),
        }
    }

    /// The file the compiled form of the artifact of `digest` is kept in.
    #[must_use]
    pub fn path(dir: &Path, digest: &str) -> PathBuf {
        dir.join(format!("{digest}.cwasm"))
    }

    /// The component of `bytes`, whose SHA-256 is `digest`: read back from
    /// its kept form when one holds, else compiled and kept.
    pub(crate) fn component(
        &self,
        engine: &Engine,
        bytes: &[u8],
        digest: &str,
    ) -> wasmtime::Result<(Component, Compiled)> {
        let path = Self::path(&self.dir, digest);
        if let Some(component) = self.read(engine, &path, digest) {
            return Ok((component, Compiled::Kept));
        }
        let component = Component::from_binary(engine, bytes)?;
        self.keep(&component, digest);
        Ok((component, Compiled::Anew))
    }

    /// Keep `component`, compiled from the artifact of `digest`, for the
    /// next load. Best-effort: a failure is logged.
    pub(crate) fn keep(&self, component: &Component, digest: &str) {
        let path = Self::path(&self.dir, digest);
        if let Err(error) = self.write(component, &path, digest) {
            tracing::warn!(%error, path = %path.display(), "a compiled adapter component was not kept");
        }
    }

    fn read(&self, engine: &Engine, path: &Path, digest: &str) -> Option<Component> {
        let file = std::fs::read(path).ok()?;
        let mut lines = file.splitn(5, |&b| b == b'\n');
        let mut line = || lines.next().and_then(|l| std::str::from_utf8(l).ok());
        let (magic, kept_digest, kept_engine, hash) = (line()?, line()?, line()?, line()?);
        let header = MAGIC.len() + kept_digest.len() + kept_engine.len() + hash.len() + 4;
        let form = file.get(header..)?;
        if magic != MAGIC
            || kept_digest != digest
            || kept_engine != self.engine
            || hash != crate::manifest::sha256(form)
        {
            return None;
        }
        // SAFETY: `form` is taken to be what `write` below stored from
        // `Component::serialize` on an engine of this version. Its SHA-256
        // in the header, checked just above, rules out a file cut short or
        // changed by accident since. A form written on purpose by someone
        // who can write the profile is trusted, as the module docs say.
        match unsafe { Component::deserialize(engine, form) } {
            Ok(component) => Some(component),
            Err(error) => {
                tracing::warn!(%error, path = %path.display(), "a kept adapter component did not load; compiling it again");
                None
            }
        }
    }

    fn write(&self, component: &Component, path: &Path, digest: &str) -> wasmtime::Result<()> {
        let form = component.serialize()?;
        let mut file = format!(
            "{MAGIC}\n{digest}\n{}\n{}\n",
            self.engine,
            crate::manifest::sha256(&form)
        )
        .into_bytes();
        file.extend_from_slice(&form);
        std::fs::create_dir_all(&self.dir)?;
        // Renamed into place, so a crash leaves no half-written form under
        // the artifact's digest; a process of its own, so two loads at once
        // never write the same partial file.
        let partial = self
            .dir
            .join(format!("{digest}.cwasm.{}.partial", std::process::id()));
        std::fs::write(&partial, file)?;
        std::fs::rename(&partial, path)?;
        Ok(())
    }
}

/// The engine's version as far as a compiled form goes: wasmtime's own
/// version, the compiler's target and flags and every setting that shapes
/// the code ([`Engine::precompile_compatibility_hash`]), hashed to hex.
fn engine_version(engine: &Engine) -> String {
    let mut hasher = Sha256Hasher(sha2::Sha256::new());
    engine.precompile_compatibility_hash().hash(&mut hasher);
    format!("{:x}", hasher.0.finalize())
}

/// A [`Hasher`] over SHA-256, so the engine's version reads the same in
/// every process (std's hashers promise no such thing).
struct Sha256Hasher(sha2::Sha256);

impl Hasher for Sha256Hasher {
    fn write(&mut self, bytes: &[u8]) {
        self.0.update(bytes);
    }

    fn finish(&self) -> u64 {
        let digest = self.0.clone().finalize();
        u64::from_le_bytes(digest[..8].try_into().expect("SHA-256 is 32 bytes"))
    }
}
