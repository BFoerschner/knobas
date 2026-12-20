//! The TeamCity adapter: build configurations and builds, plus M2's two
//! ratified writes -- trigger a build, run one again (issue #43) -- and a
//! configuration's parameter set from its view (issue #668) and a custom run
//! on a branch with parameter overrides (issue #669).
//!
//! Five endpoints, all JSON, all trimmed with an explicit `fields=`:
//! `/app/rest/server` and `/app/rest/users/current` (test connection),
//! `/app/rest/buildTypes` (the scope and the `build_config` items),
//! `/app/rest/builds` with three locator shapes -- one page of any state to
//! open the run, finished-since-watermark, and an unconditional
//! `state:(queued:true,running:true)` poll, because a running build mutates in
//! place without ever getting a new id -- and `/app/rest/builds/id:{id}`.
//! The rare run whose opening pages do not reach the watermark asks that one
//! once and reads its **status**, where a 404 is the one thing that proves the
//! server is not the one this source's cursor came from. A refresh reads its
//! build there (#2099), and a walk from the top reads each build that was in
//! flight and that it did not meet (#3153).
//!
//! Every request sends `Accept: application/json`; without it real TeamCity
//! answers XML, and `knobas-mockd` answers 406 + `X-Mockd-Hint` (interfaces
//! §5, P11).
//!
//! # What this adapter does *not* claim
//!
//! [`KindInfo::full_sync_exhaustive`](knobas_source::KindInfo::full_sync_exhaustive)
//! is `false` on **both** kinds this adapter emits. A full sync fetches the
//! newest `builds_per_config` finished builds per configuration, which is a
//! window over the build history rather than the whole of it, so the engine's
//! tombstone sweep must not run after one. This adapter is the reason the flag
//! exists; ADR-0003 moved it onto the kind, for adapters that need to answer
//! both ways at once, and left TeamCity's answer where it was.

mod chain;
mod client;
mod config;
mod cursor;
mod descriptor;
mod grants;
mod http;
mod ids;
mod log;
mod map;
mod projects;
mod rest;
mod run_reads;
mod source;
mod spec;
mod sync;
mod view;
mod write;

pub use config::{TeamCityConfig, config_schema};
pub use descriptor::descriptor_template;
pub use source::{TeamCitySource, build};

/// This adapter's kind, the default instance id offered by the Add-source
/// form, and therefore the default
/// [`EntityRef`](knobas_core::entity::EntityRef) namespace of everything it
/// emits.
pub const ADAPTER_KIND: &str = "teamcity";

/// This adapter's own version, reported in the descriptor and in the
/// `User-Agent` (interfaces §4.1).
pub const ADAPTER_VERSION: &str = env!("CARGO_PKG_VERSION");

/// The write ops this adapter declares, as `knobas_source::WriteOp`'s stable
/// identifiers. Named constants because the descriptor and the dispatch in
/// `source` must agree: an op listed and not dispatched is an action that
/// 404s, and one dispatched and not listed is an action nothing offers.
pub const WRITE_OP_TRIGGER_BUILD: &str = "trigger_build";
/// See [`WRITE_OP_TRIGGER_BUILD`].
pub const WRITE_OP_RERUN_BUILD: &str = "rerun_build";
/// See [`WRITE_OP_TRIGGER_BUILD`]. A build configuration's parameter, changed
/// from its view's *Parameters* tab (issue #668).
pub const WRITE_OP_SET_PARAMETER: &str = "set_parameter";
/// See [`WRITE_OP_TRIGGER_BUILD`]. A build of a configuration on a branch,
/// with parameter overrides, from its view's *Run…* (issue #669).
pub const WRITE_OP_RUN_BUILD: &str = "run_build";

/// `SyncItem::kind` for one build.
pub(crate) const KIND_BUILD: &str = "build";
/// `SyncItem::kind` for one build configuration.
pub(crate) const KIND_BUILD_CONFIG: &str = "build_config";
