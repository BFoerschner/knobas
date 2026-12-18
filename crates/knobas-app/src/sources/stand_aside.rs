//! **A landed write's item goes ahead of a run in flight** (ADR-0031 as
//! amended 2026-11-24 and 2026-12-18): what reads or writes the item asks for
//! the source's run lock first, and once it waits, a run that may stand aside
//! is stopped, so Postgres hands the lock to the write's item and a run
//! started in the gap queues behind it. The write looks for such a run for 3 s
//! from when its work began, so one that starts after that and takes the lock
//! first is stopped too (#3075). Work that never waits (nothing in flight, a
//! kind the adapter does not read) stops nothing, and neither does work that
//! holds the lock itself: the run waiting for it is not in its way.
//!
//! For a queued write's read-back ([`super::write_queue::after_landing`]) and
//! its effects ([`super::effects`]), and for the two direct writes
//! ([`super::crud::direct_action`], [`crate::passwords::mirror_written`]).

use knobas_sync::run_log::LandedWrite;
use knobas_sync::scheduler::Scheduler;

/// How long a landed write's work is watched, from when it began, for its
/// wait behind a run before nothing is stopped: building the source (its
/// keychain read) comes first.
const ASIDE_PATIENCE: std::time::Duration = std::time::Duration::from_secs(3);

/// Do `work`, which takes `source_id`'s run lock for `write`'s item, ahead of
/// a run in flight that may stand aside.
///
/// A queued write is followed by a run, which takes up the stopped one's
/// work. None follows a direct write, so **the run a direct write stopped is
/// started again** once `work` is over, in the background: its row's finish
/// would otherwise put the source's next run a whole interval off (#2908).
/// A direct write that stopped nothing starts nothing.
pub(crate) async fn ahead_of_a_run<W: Future>(
    scheduler: &Scheduler,
    source_id: &str,
    write: LandedWrite,
    work: W,
) -> W::Output {
    tokio::pin!(work);
    let stopped = tokio::select! {
        biased;
        done = &mut work => return done,
        stopped = stop_once_waiting(scheduler, source_id, write) => stopped,
    };
    let again = stopped && write == LandedWrite::Direct;
    // Counted before the stopped run's ending can reach whoever waits on it.
    let followed = again
        .then(|| super::write_queue::followed(scheduler, source_id))
        .flatten();
    let done = work.await;
    if again {
        start_again(scheduler, source_id, followed);
    }
    done
}

/// Start the run of `source_id` a direct write stopped again, which nobody
/// waits for: as the run after a queued write, so it may stand aside in turn
/// and a source synced by hand gets none. `followed` is let go once it ended.
fn start_again(
    scheduler: &Scheduler,
    source_id: &str,
    followed: Option<super::write_queue::Followed>,
) {
    let (again, source) = (scheduler.clone(), source_id.to_owned());
    scheduler.background().spawn(async move {
        if let Err(error) = again.sync_after_write(&source).await {
            tracing::warn!(
                %source,
                %error,
                "the run a direct write stopped could not be started again"
            );
        }
        drop(followed);
    });
}

/// Stop the run of `source_id` once somebody waits for the lock it holds,
/// where it may stand aside ([`Scheduler::stand_aside`]); answers whether it
/// did, once that is done or [`ASIDE_PATIENCE`] is over. Who waits is not
/// asked: but for a count ahead of a run, it is this write or another one,
/// and the run is in the way of both. It looks for all of
/// that time, since a run can take the lock at any moment before the write
/// asks for it (#3075), and asks the database only while such a run is in
/// flight.
async fn stop_once_waiting(scheduler: &Scheduler, source_id: &str, write: LandedWrite) -> bool {
    let started = std::time::Instant::now();
    while started.elapsed() < ASIDE_PATIENCE {
        // A run another write stopped first, or one that may not stand aside
        // after all, does not end the look: the next run may be in the way.
        if scheduler.may_stand_aside(source_id).await
            && scheduler.run_awaited(source_id).await
            && scheduler.stand_aside(source_id, write).await
        {
            tracing::info!(source = %source_id, %write, "a run stood aside");
            return true;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    false
}
