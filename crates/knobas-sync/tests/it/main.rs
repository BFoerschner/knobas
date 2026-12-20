//! `knobas-sync`'s integration tests, one binary (ADR-0017).
//!
//! Each module was a test binary of its own until #576 and keeps its file's
//! name, so a test's full name still says where it lives. Each module still
//! gets a database of its own: `knobas_db::test_util` keys the shared database
//! by the calling source file, not by the process (#572).
//!
//! `scheduler_loop.rs` stays a binary of its own, because its 5 s timeout
//! could not absorb a merged binary's extra load (`test-layout-exceptions.txt`).

mod alerts;
mod analyze;
mod attach;
mod backfill;
mod brought_in;
mod code_files;
mod config;
mod cursor;
mod dedicated;
mod delete_during_run;
mod discovered_config;
mod expired_rows;
mod expiry;
mod hold_floor;
mod item_read;
mod jira_views;
mod job_contexts;
mod marked_pages;
mod passwords_run;
mod progress;
mod refresh_payload;
mod role_check;
mod run;
mod run_log;
mod run_log_recovery;
mod samples;
mod scheduler_run;
mod stats;
mod sweep;
mod tombstone_hold;
mod write_queue;
mod write_queue_flush_all;
