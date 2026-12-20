//! What the app crate's live suites share: a scheduler wired the way the app
//! wires it, and the day the digest is read for.
//!
//! # Why this is one module and not four copies
//!
//! `tests/atlassian_live.rs` wrote the argument, about `day_window`, before
//! there were three of it:
//!
//! > Free rather than a closure re-declared inside each digest test: two of
//! > them carried the same ten lines and this branch's own would have been a
//! > third, and two digest tests that disagreed about where a day begins would
//! > both stay green while measuring different things.
//!
//! The hazard does not stop at the file boundary. By #397 `day_window` stood in
//! `atlassian_live.rs`, `start_work_live.rs` and `teamcity_seeded_live.rs`, and
//! the `Connections`/`Quiet`/`Ending`/`sync` scaffolding in all four live suites
//! including `confluence_live.rs` -- so four suites could disagree about where a
//! day begins, or about what "the run ended" means, and all four would stay
//! green while measuring different things. Issue #398 is that sentence applied
//! to itself.
//!
//! `crates/knobas-source-gitea/tests/live_env/mod.rs` is the precedent for the
//! shape: a directory under `tests/`, which cargo does **not** pick up as a test
//! target of its own, declared `mod live_digest;` by each suite that wants it.
//!
//! # What is *not* here
//!
//! **Failure messages that name a source stay in the suite that knows the
//! source.** `teamcity_seeded_live.rs` explains an unattributed build by naming
//! `triggered.user.username`, the field its adapter maps; `start_work_live.rs`
//! has no such field to name. One flattened message would cost the reader the
//! reason, so the mirror-attribution assertion stays inline in both. Only
//! [`on_digest`] is shared, and it carries the subject noun through so its own
//! message stays each suite's own.
//!
//! **`atlassian_live.rs`'s own two digest assertions stay inline**, and they
//! are the one place the shape [`on_digest`] carries is left standing twice.
//! They match on three fields where it matches on four: neither of them
//! constrains `kind` at all, so routing them through [`on_digest`] would newly
//! assert what their `kind` *is*. That is a change to what a test claims, which
//! is the one thing a move may not do -- so the duplication is the cheaper of
//! the two. If either ever grows a `kind`, it belongs here.
//!
//! **The `app` constructor is not here yet, and it is the next candidate**
//! (noted #450). Four suites now open a scratch database, put a credential in a
//! `MemoryStore`, write one `source_config` row, start a `Scheduler` and hand
//! back a `SourcesState` -- `atlassian_live.rs`, `start_work_live.rs`,
//! `teamcity_seeded_live.rs` and `alert_chain_live.rs` -- differing only in the
//! source's id, auth method and `config`. That is this module's own hazard
//! ("four suites could disagree ... and all four would stay green while
//! measuring different things") pointed at a fifth thing. It stayed out of
//! #450 because hoisting it edits four live suites at once and each of them is
//! certified by a recipe of its own -- the Atlassian pair behind a three-hour
//! timebomb licence -- so the move costs four live runs and belongs in a change
//! that is about the move.
//!
//! Nor is anything here that only one suite has: `atlassian_live.rs` keeps its
//! `Events` sink (it collects health events, which is a claim, not scaffolding)
//! and its `backfill`, which triggers a backfill rather than a manual run and
//! takes its sink from [`Ending::for_run`] like everything else.

// Compiled separately into each live test binary, and each uses a different
// part of it -- so without this, `clippy --all-targets -- -D warnings` fails on
// whatever one of them happens not to call.
#![allow(dead_code)]

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use knobas_app::sources::SourcesState;
use knobas_app::standup::DigestLine;
use knobas_sync::SyncTrigger;
use knobas_sync::scheduler::{RunConnections, SyncEvents};

/// Connections a run gets: the scratch database's own, not the shared one's.
pub struct Connections(pub knobas_db::embedded::Connector);

#[async_trait]
impl RunConnections for Connections {
    async fn open(&self) -> Result<sqlx::PgConnection, sqlx::Error> {
        self.0.connect().await
    }
}

/// Events nobody is listening for. The scheduler reports; there is no window.
pub struct Quiet;

impl SyncEvents for Quiet {
    fn sync_state(&self, _status: knobas_sync::SourceSyncStatus) {}
    fn source_health(&self, _health: knobas_sync::CredentialHealth) {}
    fn activity_new(&self, _row: knobas_core::activity::ActivityRow) {}
}

/// A progress sink that reports one thing: the run reached an end, either one.
pub struct Ending {
    done: Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
}

impl Ending {
    /// A sink for one run, and the receiver that fires when that run ends.
    ///
    /// The two are handed out together, and the field between them is private,
    /// because they are one thing: a sink holding another run's sender reports
    /// the wrong run's ending, and a caller assembling the pair by hand is a
    /// fifth copy of the wiring this module exists to have one of.
    pub fn for_run() -> (Arc<Self>, tokio::sync::oneshot::Receiver<()>) {
        let (done, wait) = tokio::sync::oneshot::channel();
        (
            Arc::new(Self {
                done: Mutex::new(Some(done)),
            }),
            wait,
        )
    }
}

impl knobas_sync::progress::ProgressSink for Ending {
    fn report(&self, progress: knobas_sync::progress::SyncProgress) {
        use knobas_sync::progress::SyncPhase;
        if !matches!(progress.phase, SyncPhase::Finished | SyncPhase::Failed) {
            return;
        }
        if let Some(sender) = self
            .done
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
        {
            let _ = sender.send(());
        }
    }
}

/// Sync one source and wait for a run that **began after this call** to end,
/// whichever way it ends.
///
/// A trigger joins the run in flight (`Scheduler::sync_after_write` says why),
/// and that run may have begun before what the caller just wrote at the
/// source. The scheduler's first run starts two seconds after it does, which
/// is about when a suite has opened its fixtures: `start_work_live` read a
/// pull request that run had not listed, one run in two on a side gate
/// (#2765). So a joined run is waited out and a second one asked for. A
/// source holds one run at a time, so that one began after the first ended.
///
/// A joined run is told by its id: `trigger` inserts the run's row before it
/// spawns the run, under the same lock as the join, so a run whose id is above
/// the newest one read before the trigger began its walk after that read.
/// Not `sync_after_write` itself: its run stands aside for a landing write's
/// read-back, and a suite that syncs with writes in flight would read a run
/// cut short.
pub async fn sync(state: &SourcesState, source: &str) {
    sync_as(state, source, SyncTrigger::Manual).await;
}

/// [`sync`] under another trigger: a suite's backfill.
///
/// The run waited for began after this call, but it keeps its own trigger: a
/// run already in flight that began after the read, or one the ticker or a
/// landed write starts between the two triggers, is joined as it is. Not by
/// `SyncTrigger::Backfill`, which is joined only to a backfill (#3135) and
/// here waits an ordinary run out.
pub async fn sync_as(state: &SourcesState, source: &str, trigger: SyncTrigger) {
    let newest: Option<i64> =
        sqlx::query_scalar("select max(id) from knobas.sync_run where source_id = $1")
            .bind(source)
            .fetch_one(&state.pool)
            .await
            .expect("the run log reads");
    let run = run_once(state, source, trigger).await;
    if newest.is_some_and(|newest| run <= newest) {
        run_once(state, source, trigger).await;
    }
}

/// One trigger and the wait for its run's ending. Answers the run's id.
async fn run_once(state: &SourcesState, source: &str, trigger: SyncTrigger) -> i64 {
    loop {
        let (sink, wait) = Ending::for_run();
        match state.scheduler.trigger(source, trigger, Some(sink)).await {
            Ok(run) => {
                wait.await.expect("the run reports its ending");
                return run;
            }
            Err(knobas_sync::scheduler::TriggerError::RunInFlight) => {
                let (sink, wait) = Ending::for_run();
                if state.scheduler.watch(source, sink).await.is_some() {
                    wait.await.expect("the run reports its ending");
                }
            }
            Err(error) => panic!("the run starts: {error}"),
        }
    }
}

/// One whole UTC day, as the digest's readers ask for it.
///
/// Which day it is where the reader sits is a fact only the webview holds, so
/// `standup_digest_inner` is handed the windows rather than working them out
/// (`knobas_app::time::day`).
pub fn day_window(on: chrono::NaiveDate) -> knobas_app::time::week::DayWindow {
    knobas_app::time::week::DayWindow {
        day: on,
        from: on.and_hms_opt(0, 0, 0).expect("midnight").and_utc(),
        to: on
            .succ_opt()
            .expect("the next day")
            .and_hms_opt(0, 0, 0)
            .expect("midnight")
            .and_utc(),
    }
}

/// Assert that `lines` hold the item `address` names, from `source`, of `kind`,
/// under `verb` -- the four-tuple containment issue #389's two live digest
/// tests make.
///
/// Four fields rather than the entity id alone, because three of them are what
/// the view renders the line *as*: a line that reached the list under the wrong
/// source or the wrong verb is a different claim about the same item, and an
/// assertion that only found the id would pass on it.
///
/// `what` is the suite's own noun for the item ("the pull request this flow
/// opened", "fixture build ..."), so a failure still says which fixture is
/// missing and not merely which id.
pub fn on_digest(
    lines: &[DigestLine],
    what: &str,
    day: chrono::NaiveDate,
    address: &str,
    source: &str,
    kind: &str,
    verb: &str,
) {
    let listed: Vec<(Option<&str>, &str, Option<&str>, &str)> = lines
        .iter()
        .map(|line| {
            (
                line.entity_id.as_deref(),
                line.source.as_str(),
                line.kind.as_deref(),
                line.verb.as_str(),
            )
        })
        .collect();
    assert!(
        listed.contains(&(Some(address), source, Some(kind), verb)),
        "{what} is not on the digest for {day}, which is the day the mirror dates it on: \
         {listed:?}"
    );
}
