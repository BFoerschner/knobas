//! Entity and room reads, and the two link writes -- stream D
//! (interfaces §2.5).
//!
//! Its `State<'_, Lifecycle>` is not an accident and is not stream D being
//! tidy: carry-over §10.6(a). `AppState` exists only once PostgreSQL is up,
//! and a `#[tauri::command]` resolves every argument *before* its body runs,
//! so a command declaring `State<'_, AppState>` is rejected by Tauri itself
//! during bring-up with the bare string `"state not managed"` -- no code for
//! the frontend to branch on. `Lifecycle` is managed at build time and is
//! always there; `lifecycle.pool()?` is the single place `not_ready` comes
//! from.
//!
//! ## Where the reads live
//!
//! The entity list read and the Builds frame's mirror reads are in the core
//! crate (`knobas_core::entity_list`, `knobas_core::builds`, #1317 and
//! #1318), beside the mini board read, with their statements and types; the
//! commands here are their shims.
//!
//! ## Layout
//!
//! One submodule per section of what was one file (#1316, contract §10.8),
//! each named for what it holds. This root re-exports every command and type
//! at `commands::entity::*`, the path each had before the split, so the
//! handler list, the mirror and every test address them unchanged. The
//! types the two core modules hold are addressed there, not here. A helper
//! one section shares with another is `pub(super)`, and each submodule takes
//! its siblings and this root's imports through `use super::*`.

use chrono::{DateTime, Utc};
use knobas_core::activity::ActivityRow;
use knobas_core::entity::EntityRef;
use knobas_core::link::{LinkEntry, LinkRow};
use knobas_core::suggest::{self, SuggestionEntry};
use knobas_sync::scheduler::AdapterRegistry;
use sqlx::PgPool;
use tauri::State;
use uuid::Uuid;

use crate::{IpcError, Lifecycle};

mod archive;
mod board;
mod builds;
mod capture;
mod checkouts;
mod contexts;
mod detail;
mod docs;
mod fields;
mod inbox;
mod link_sets;
mod links;
mod list;
mod lookups;
mod projects;
mod run_read;
mod standup;
mod start_work;
mod suggestions;
mod viewed;

pub use archive::*;
pub use board::*;
pub use builds::*;
pub use capture::*;
pub use checkouts::*;
pub use contexts::*;
pub use detail::*;
pub use docs::*;
pub use fields::*;
pub use inbox::*;
pub use link_sets::*;
pub use links::*;
pub use list::*;
pub use lookups::*;
pub use projects::*;
pub use run_read::*;
pub use standup::*;
pub use start_work::*;
pub use suggestions::*;
pub use viewed::*;
