//! The components a test process has compiled, by the SHA-256 of their bytes
//! (#2954, `test-util` alone).
//!
//! Over a hundred of `knobas-app`'s tests install the fixture, and before this
//! each compiled it again. What an install does after the compile still runs
//! each time. [`WasmAdapter::from_bytes`](crate::WasmAdapter::from_bytes) asks
//! here, and a load that keeps its compiled form
//! ([`KeptForms`](crate::KeptForms)) doesn't.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};

use wasmtime::component::Component;

/// One artifact's component, once it compiled, and how often that was tried.
#[derive(Default)]
struct Artifact {
    component: Option<Component>,
    compiles: usize,
}

static ARTIFACTS: LazyLock<Mutex<HashMap<String, Arc<Mutex<Artifact>>>>> =
    LazyLock::new(Mutex::default);

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn artifact(digest: &str) -> Arc<Mutex<Artifact>> {
    Arc::clone(locked(&ARTIFACTS).entry(digest.to_owned()).or_default())
}

/// The component of the artifact of `digest`: the one this process compiled
/// before, else what `compile` answers, which is kept unless it failed. Two
/// that ask for one artifact at once wait for one compile, and two that ask
/// for different ones don't wait for each other.
pub(crate) fn component(
    digest: &str,
    compile: impl FnOnce() -> wasmtime::Result<Component>,
) -> wasmtime::Result<Component> {
    let artifact = artifact(digest);
    let mut artifact = locked(&artifact);
    if let Some(component) = &artifact.component {
        return Ok(component.clone());
    }
    artifact.compiles += 1;
    let component = compile()?;
    artifact.component = Some(component.clone());
    Ok(component)
}

/// Forget what came of `bytes`, so the next load compiles them again: for a run
/// that times a load.
pub fn forget_compiled(bytes: &[u8]) {
    locked(&artifact(&crate::manifest::sha256(bytes))).component = None;
}

/// How often this process has set out to compile `bytes` for
/// [`WasmAdapter::from_bytes`](crate::WasmAdapter::from_bytes), a compile that
/// failed included.
#[must_use]
pub fn times_compiled(bytes: &[u8]) -> usize {
    locked(&artifact(&crate::manifest::sha256(bytes))).compiles
}
