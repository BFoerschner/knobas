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

/// One built source's kept memory: named values, bounded by the bytes of
/// every name and value together.
#[derive(Debug)]
pub(crate) struct Kept {
    values: Mutex<Values>,
    /// The most `Values::used` may come to, in bytes.
    bound: u64,
    /// Set once the source was built again with something changed: the
    /// store then holds nothing and keeps nothing, so a call still running
    /// for the old source neither reads nor writes what the new one sees.
    retired: AtomicBool,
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

impl Kept {
    /// An empty store of `bound` bytes.
    pub(crate) fn new(bound: u64) -> Self {
        Self {
            values: Mutex::new(Values::default()),
            bound,
            retired: AtomicBool::new(false),
            behind: Arc::default(),
        }
    }

    fn values(&self) -> std::sync::MutexGuard<'_, Values> {
        self.values
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// What is kept under `name`.
    pub(crate) fn get(&self, name: &str) -> Option<Vec<u8>> {
        self.values().map.get(name).cloned()
    }

    /// Keep `value` under `name`, unless the store would pass its bound.
    pub(crate) fn set(&self, name: String, value: Vec<u8>) -> Result<(), String> {
        // Asked under the lock `retire` clears the values under, so a value
        // set while the store is retired is never kept past the clearing.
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
        Ok(())
    }

    /// Forget what is kept under `name`.
    pub(crate) fn remove(&self, name: &str) {
        let mut values = self.values();
        if let Some(old) = values.map.remove(name) {
            values.used -= size(name, &old);
        }
    }

    /// Whether the store was dropped for a rebuilt source.
    pub(crate) fn retired(&self) -> bool {
        self.retired.load(Ordering::Acquire)
    }

    /// Drop everything kept and keep nothing more, and abort the source's
    /// follow-ups.
    pub(crate) fn retire(&self) {
        self.retired.store(true, Ordering::Release);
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

/// An adapter's stores, one per source id.
#[derive(Debug, Default)]
pub(crate) struct Slots {
    slots: Mutex<HashMap<String, Slot>>,
}

impl Slots {
    /// The store of the source `id` built with `fingerprint`: the one its
    /// earlier builds used when they had the same fingerprint, else a new
    /// one of `bound` bytes, and the old one retired.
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
        let kept = Arc::new(Kept::new(bound));
        if let Some((_, old)) = slots.insert(id.to_owned(), (fingerprint, Arc::clone(&kept))) {
            old.retire();
        }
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
}
