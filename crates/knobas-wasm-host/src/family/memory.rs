//! Memory, a family of `knobas:adapter@1.8.0` (spec #2638): the store of named values kept per built source between calls.
//!
//! The host's half of `wit/memory.wit` (ADR-0065 *The kept memory*, #2665).
//! A [`Kept`] is one source's store. The adapter holds them in its
//! [`Slots`], one per source id, so every source built for the same id, with
//! the same config, credential and permissions, gets the same store: a sync,
//! a write and a refresh each build their own [`crate::WasmSource`], and
//! still see what the others kept. A build with any of those changed
//! [`Kept::retire`]s the old store and starts an empty one. The slots go with
//! the last copy of the adapter (an update or uninstall loads another), and
//! with the process: nothing here is written anywhere.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use knobas_source::SourceDescriptor;
use knobas_source::instance::SourceInstance;
use sha2::Digest;
use wasmtime::component::Component;

use crate::bindings::knobas::adapter::memory;
use crate::{HostState, LoadError, Version};

/// The family's optional exports, as the component exports them: none, the
/// family is imports alone.
#[derive(Debug, Default)]
pub(crate) struct Exports {}

impl Exports {
    /// Find the family's exports in `component` (`crate::optional_export`).
    pub(crate) fn lookup(component: &Component) -> Result<Self, LoadError> {
        let _ = component;
        Ok(Self {})
    }
}

/// Drop from `descriptor` what a component built against `version` could
/// not have declared, as `source::descriptor` drops `web_sign_in`.
pub(crate) fn trim(version: Version, descriptor: &mut SourceDescriptor) {
    let _ = (version, descriptor);
}

/// Binary header magic and format version for persisted kept-memory files.
const FILE_MAGIC: &[u8; 4] = b"KMEM";
const FILE_VERSION: u8 = 1;
/// Debounce window for coalescing bursts of `memory.set` writes to disk.
const FLUSH_DEBOUNCE: std::time::Duration = std::time::Duration::from_millis(250);

/// Disk persistence state attached to a [`Kept`] store when its [`Slots`] has a
/// directory.
#[derive(Debug)]
struct DiskBacking {
    path: PathBuf,
    fingerprint: [u8; 32],
    dirty: AtomicBool,
    flushing: AtomicBool,
}

/// One built source's kept memory: named values, bounded by the bytes of
/// every name and value together.
#[derive(Debug)]
pub(crate) struct Kept {
    values: Arc<Mutex<Values>>,
    /// The most `Values::used` may come to, in bytes.
    bound: u64,
    /// Set once the source was built again with something changed: the
    /// store then holds nothing and keeps nothing, so a call still running
    /// for the old source neither reads nor writes what the new one sees.
    retired: Arc<AtomicBool>,
    /// Optional disk backing so kept memory survives process restarts.
    disk: Option<Arc<DiskBacking>>,
    /// Its follow-ups not yet finished (#2666), aborted with it.
    pub(crate) behind: Arc<crate::family::follow_up::Behind>,
}

#[derive(Debug, Default)]
struct Values {
    map: HashMap<String, Vec<u8>>,
    /// The bytes of every name and value in `map`.
    used: u64,
}

fn size(name: &str, value: &[u8]) -> u64 {
    (name.len() + value.len()) as u64
}

fn slot_path(dir: &Path, id: &str) -> PathBuf {
    let digest = sha2::Sha256::digest(id.as_bytes());
    let mut hex = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    dir.join(format!("{hex}.kmem"))
}

fn snapshot_values(values: &Mutex<Values>) -> Vec<(String, Vec<u8>)> {
    values
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .map
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

fn write_file(path: &Path, fingerprint: [u8; 32], entries: &[(String, Vec<u8>)]) {
    let Some(parent) = path.parent() else {
        return;
    };
    if let Err(error) = std::fs::create_dir_all(parent) {
        tracing::warn!(%error, path = %parent.display(), "could not create kept-memory directory");
        return;
    }
    let Ok(count) = u32::try_from(entries.len()) else {
        return;
    };
    let mut buf = Vec::new();
    buf.extend_from_slice(FILE_MAGIC);
    buf.push(FILE_VERSION);
    buf.extend_from_slice(&fingerprint);
    buf.extend_from_slice(&count.to_le_bytes());
    for (name, val) in entries {
        let (Ok(nlen), Ok(vlen)) = (u32::try_from(name.len()), u32::try_from(val.len())) else {
            return;
        };
        buf.extend_from_slice(&nlen.to_le_bytes());
        buf.extend_from_slice(name.as_bytes());
        buf.extend_from_slice(&vlen.to_le_bytes());
        buf.extend_from_slice(val);
    }
    let tmp = path.with_extension("kmem.tmp");
    if let Err(error) = std::fs::write(&tmp, &buf) {
        tracing::warn!(%error, path = %tmp.display(), "could not write kept-memory file");
        return;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    if let Err(error) = std::fs::rename(&tmp, path) {
        tracing::warn!(%error, path = %path.display(), "could not commit kept-memory file");
        let _ = std::fs::remove_file(&tmp);
    }
}

fn load_file(path: &Path, fingerprint: [u8; 32], bound: u64) -> Option<Values> {
    let bytes = std::fs::read(path).ok()?;
    let header_len = 4 + 1 + 32 + 4;
    if bytes.len() < header_len || &bytes[0..4] != FILE_MAGIC || bytes[4] != FILE_VERSION {
        let _ = std::fs::remove_file(path);
        return None;
    }
    if bytes[5..37] != fingerprint {
        let _ = std::fs::remove_file(path);
        return None;
    }
    let count = u32::from_le_bytes(bytes[37..41].try_into().ok()?) as usize;
    let mut cursor = header_len;
    let mut map = HashMap::with_capacity(count.min(4096));
    let mut used: u64 = 0;
    for _ in 0..count {
        if cursor + 4 > bytes.len() {
            let _ = std::fs::remove_file(path);
            return None;
        }
        let nlen = u32::from_le_bytes(bytes[cursor..cursor + 4].try_into().ok()?) as usize;
        cursor += 4;
        if cursor + nlen + 4 > bytes.len() {
            let _ = std::fs::remove_file(path);
            return None;
        }
        let name = String::from_utf8(bytes[cursor..cursor + nlen].to_vec()).ok()?;
        cursor += nlen;
        let vlen = u32::from_le_bytes(bytes[cursor..cursor + 4].try_into().ok()?) as usize;
        cursor += 4;
        if cursor + vlen > bytes.len() {
            let _ = std::fs::remove_file(path);
            return None;
        }
        let val = bytes[cursor..cursor + vlen].to_vec();
        cursor += vlen;
        let freed = map.get(&name).map_or(0, |old: &Vec<u8>| size(&name, old));
        used = used.saturating_sub(freed).saturating_add(size(&name, &val));
        if used > bound {
            let _ = std::fs::remove_file(path);
            return None;
        }
        map.insert(name, val);
    }
    Some(Values { map, used })
}

impl Kept {
    /// An empty store of `bound` bytes.
    pub(crate) fn new(bound: u64) -> Self {
        Self {
            values: Arc::new(Mutex::new(Values::default())),
            bound,
            retired: Arc::new(AtomicBool::new(false)),
            disk: None,
            behind: Arc::default(),
        }
    }

    /// A store of `bound` bytes backed by `path` for `fingerprint`, preloaded
    /// if a matching file exists on disk.
    fn with_disk(bound: u64, path: PathBuf, fingerprint: [u8; 32]) -> Self {
        let initial = load_file(&path, fingerprint, bound).unwrap_or_default();
        Self {
            values: Arc::new(Mutex::new(initial)),
            bound,
            retired: Arc::new(AtomicBool::new(false)),
            disk: Some(Arc::new(DiskBacking {
                path,
                fingerprint,
                dirty: AtomicBool::new(false),
                flushing: AtomicBool::new(false),
            })),
            behind: Arc::default(),
        }
    }

    fn values(&self) -> std::sync::MutexGuard<'_, Values> {
        self.values
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn schedule_flush(&self) {
        let Some(disk) = &self.disk else {
            return;
        };
        disk.dirty.store(true, Ordering::Release);
        if disk.flushing.swap(true, Ordering::AcqRel) {
            return;
        }
        let values = Arc::clone(&self.values);
        let retired = Arc::clone(&self.retired);
        let disk = Arc::clone(disk);
        match tokio::runtime::Handle::try_current() {
            Ok(handle) => {
                handle.spawn_blocking(move || {
                    loop {
                        std::thread::sleep(FLUSH_DEBOUNCE);
                        disk.dirty.store(false, Ordering::Release);
                        if !retired.load(Ordering::Acquire) {
                            let snapshot = snapshot_values(&values);
                            write_file(&disk.path, disk.fingerprint, &snapshot);
                        }
                        if !disk.dirty.load(Ordering::Acquire) || retired.load(Ordering::Acquire) {
                            disk.flushing.store(false, Ordering::Release);
                            if disk.dirty.load(Ordering::Acquire)
                                && !retired.load(Ordering::Acquire)
                                && !disk.flushing.swap(true, Ordering::AcqRel)
                            {
                                continue;
                            }
                            break;
                        }
                    }
                });
            }
            Err(_) => {
                disk.dirty.store(false, Ordering::Release);
                if !retired.load(Ordering::Acquire) {
                    let snapshot = snapshot_values(&values);
                    write_file(&disk.path, disk.fingerprint, &snapshot);
                }
                disk.flushing.store(false, Ordering::Release);
            }
        }
    }

    /// Synchronously flush any pending writes to disk (used on clean shutdown).
    fn flush_sync(&self) {
        let Some(disk) = &self.disk else {
            return;
        };
        if self.retired() || !disk.dirty.swap(false, Ordering::AcqRel) {
            return;
        }
        let snapshot = snapshot_values(&self.values);
        write_file(&disk.path, disk.fingerprint, &snapshot);
    }

    /// What is kept under `name`.
    pub(crate) fn get(&self, name: &str) -> Option<Vec<u8>> {
        self.values().map.get(name).cloned()
    }

    /// Keep `value` under `name`, unless the store would pass its bound.
    pub(crate) fn set(&self, name: String, value: Vec<u8>) -> Result<(), String> {
        // Asked under the lock `retire` clears the values under, so a value
        // set while the store is retired is never kept past the clearing.
        {
            let mut values = self.values();
            if self.retired() {
                return Err(
                    "the source was built again since this call began, and its kept \
                        memory with it"
                        .to_owned(),
                );
            }
            let freed = values.map.get(&name).map_or(0, |old| size(&name, old));
            let used = values.used - freed + size(&name, &value);
            if used > self.bound {
                return Err(format!(
                    "keeping {} bytes under {name:?} would bring the kept memory to {used} bytes, \
                     past its bound of {} bytes (the manifest's limits.kept_kib)",
                    value.len(),
                    self.bound
                ));
            }
            values.used = used;
            values.map.insert(name, value);
        }
        self.schedule_flush();
        Ok(())
    }

    /// Forget what is kept under `name`.
    pub(crate) fn remove(&self, name: &str) {
        let removed = {
            let mut values = self.values();
            if let Some(old) = values.map.remove(name) {
                values.used -= size(name, &old);
                true
            } else {
                false
            }
        };
        if removed {
            self.schedule_flush();
        }
    }

    /// Whether the store was dropped for a rebuilt source.
    pub(crate) fn retired(&self) -> bool {
        self.retired.load(Ordering::Acquire)
    }

    /// Drop everything kept in RAM and keep nothing more, and abort the
    /// source's follow-ups. Preserves any already-flushed file on disk.
    pub(crate) fn retire(&self) {
        self.retired.store(true, Ordering::Release);
        if let Some(disk) = &self.disk {
            disk.dirty.store(false, Ordering::Release);
        }
        *self.values() = Values::default();
        self.behind.abort_all();
    }
}

/// What a source's store is keyed on besides its id: a digest of its base
/// URL, config, credential and the permissions its adapter holds. Any of
/// them changed is a source built anew, and its store starts empty.
pub(crate) fn fingerprint(instance: &SourceInstance, permissions: &[&str]) -> [u8; 32] {
    // Cleared once digested: it holds the secret and the account's password
    // in the clear, as the passwords family clears what it touches.
    let shown = zeroize::Zeroizing::new(
        serde_json::to_vec(&(
            &instance.base_url,
            &instance.config,
            &instance.auth,
            &instance.secret,
            &instance.account,
            permissions,
        ))
        .expect("a source instance serializes"),
    );
    sha2::Sha256::digest(&*shown).into()
}

/// One source id's store, and the fingerprint it was built with.
type Slot = ([u8; 32], Arc<Kept>);

/// An adapter's stores, one per source id, optionally persisted under `dir`.
#[derive(Debug, Default)]
pub(crate) struct Slots {
    slots: Mutex<HashMap<String, Slot>>,
    dir: Option<PathBuf>,
}

impl Slots {
    /// Stores persisted under `dir` so kept memory survives process restarts.
    pub(crate) fn in_dir(dir: PathBuf) -> Self {
        Self {
            slots: Mutex::new(HashMap::new()),
            dir: Some(dir),
        }
    }

    /// The store of the source `id` built with `fingerprint`: the one its
    /// earlier builds used when they had the same fingerprint, else a new
    /// one of `bound` bytes (preloaded from disk when `dir` is set and the
    /// fingerprint matches), and the old one retired.
    pub(crate) fn kept(&self, id: &str, fingerprint: [u8; 32], bound: u64) -> Arc<Kept> {
        let mut slots = self
            .slots
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((held, kept)) = slots.get(id)
            && *held == fingerprint
        {
            return Arc::clone(kept);
        }
        if let Some((_, old)) = slots.remove(id) {
            old.retire();
        }
        let kept = match &self.dir {
            Some(dir) => Arc::new(Kept::with_disk(bound, slot_path(dir, id), fingerprint)),
            None => Arc::new(Kept::new(bound)),
        };
        slots.insert(id.to_owned(), (fingerprint, Arc::clone(&kept)));
        kept
    }

    /// The store of the source `id`, if one was built.
    #[cfg(feature = "test-util")]
    pub(crate) fn get(&self, id: &str) -> Option<Arc<Kept>> {
        self.slots
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(id)
            .map(|(_, kept)| Arc::clone(kept))
    }
}

impl Drop for Slots {
    fn drop(&mut self) {
        let slots = self
            .slots
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for (_, kept) in slots.values() {
            kept.flush_sync();
            kept.retire();
        }
    }
}

/// Refused to a call that runs for no source: the docs projection and the
/// checks at load.
const NO_SOURCE: &str = "this call runs for no source, so it has no kept memory";

impl memory::Host for HostState {
    async fn get(&mut self, name: String) -> Option<Vec<u8>> {
        self.kept.as_ref()?.get(&name)
    }

    async fn set(&mut self, name: String, value: Vec<u8>) -> Result<(), String> {
        match &self.kept {
            Some(kept) => kept.set(name, value),
            None => Err(NO_SOURCE.to_owned()),
        }
    }

    async fn remove(&mut self, name: String) {
        if let Some(kept) = &self.kept {
            kept.remove(&name);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_past_the_bound_is_refused_and_the_store_is_as_it_was() {
        let kept = Kept::new(10);
        kept.set("who".into(), b"ada".to_vec()).unwrap();
        let refused = kept.set("big".into(), vec![0; 5]).unwrap_err();
        assert!(refused.contains("past its bound of 10 bytes"), "{refused}");
        assert_eq!(kept.get("big"), None);
        // Replacing a value frees what it held first.
        kept.set("who".into(), b"grace".to_vec()).unwrap();
        kept.remove("who");
        kept.set("big".into(), vec![0; 7]).unwrap();
    }

    #[test]
    fn a_retired_store_holds_nothing_and_keeps_nothing() {
        let kept = Kept::new(100);
        kept.set("who".into(), b"ada".to_vec()).unwrap();
        kept.retire();
        assert_eq!(kept.get("who"), None);
        assert!(kept.set("who".into(), b"ada".to_vec()).is_err());
    }

    #[test]
    fn kept_memory_persists_across_restarts_for_the_same_fingerprint() {
        let dir = std::env::temp_dir().join(format!("knobas-kmem-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let fp = [7u8; 32];
        {
            let slots = Slots::in_dir(dir.clone());
            let kept = slots.kept("orc", fp, 100);
            kept.set("a".into(), b"hello".to_vec()).unwrap();
            kept.set("b".into(), b"world".to_vec()).unwrap();
            kept.remove("b");
        }
        {
            let slots = Slots::in_dir(dir.clone());
            let kept = slots.kept("orc", fp, 100);
            assert_eq!(kept.get("a"), Some(b"hello".to_vec()));
            assert_eq!(kept.get("b"), None);
        }
        {
            // Different fingerprint discards the persisted file and starts empty.
            let slots = Slots::in_dir(dir.clone());
            let kept = slots.kept("orc", [9u8; 32], 100);
            assert_eq!(kept.get("a"), None);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
