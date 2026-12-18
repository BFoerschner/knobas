//! Reads a page can call off (the compare pass of PR #2479, 2026-11-13).
//!
//! A command the page may no longer want the answer to -- a branch's file
//! list when the reader picks another branch, a file's lines when its card
//! scrolls away before they came -- takes a `read` name the page made up,
//! and runs as a task of its own under it. `cancel_read` with that name
//! aborts the task: its futures are dropped where they stand, so a request
//! to the source is abandoned and a `git` it started is killed
//! (`kill_on_drop`, `checkout::working_tree::git_at`). The page drops a late
//! answer on its own as well; this is the backend's half, so a pick that is
//! superseded stops costing the machine and the forge.
//!
//! A read with no name runs in place, as every command did before.
//!
//! **An adapter page's read** (`page_view`, #3057) is named too: when the
//! reader leaves its address, or `J`/`K` moves past it, the page calls it
//! off, which ends the guest call and every request it has not sent, so the
//! source's slots and its requests a second go to the page in front.
//!
//! **A read asked ahead** (`ahead:…`, the landing-rounds pass, 2026-11-16) is
//! a guess at what a person may open next that nobody reached for: the
//! landing's *New pull request* compare. It runs in the background lane
//! (`knobas_http::ahead`), so its requests reach the forge only
//! once a person's there are answered (and the lane's linger past them): it
//! went out beside the landing's README read before. A pointer resting on a
//! link is a reach for the press and is not named so.

use std::collections::HashMap;
use std::future::Future;
use std::sync::{Mutex, OnceLock};

use crate::IpcError;

/// The prefix of a read asked ahead, which runs in the background lane.
pub const AHEAD: &str = "ahead:";

fn running() -> &'static Mutex<HashMap<String, tokio::task::AbortHandle>> {
    static RUNNING: OnceLock<Mutex<HashMap<String, tokio::task::AbortHandle>>> = OnceLock::new();
    RUNNING.get_or_init(|| Mutex::new(HashMap::new()))
}

/// `work` under the name `read`, which [`cancel`] can call it off by; in
/// place where `read` is `None`.
///
/// # Errors
///
/// `work`'s own, and [`Conflict`](crate::IpcErrorCode::Conflict) for a read
/// called off before it answered.
pub async fn run<T, F>(read: Option<String>, work: F) -> Result<T, IpcError>
where
    T: Send + 'static,
    F: Future<Output = Result<T, IpcError>> + Send + 'static,
{
    let Some(name) = read else {
        return work.await;
    };
    let task = if name.starts_with(AHEAD) {
        tokio::spawn(knobas_http::ahead(work))
    } else {
        tokio::spawn(work)
    };
    running()
        .lock()
        .expect("the running reads")
        .insert(name.clone(), task.abort_handle());
    let answer = task.await;
    running().lock().expect("the running reads").remove(&name);
    match answer {
        Ok(answer) => answer,
        Err(error) if error.is_cancelled() => Err(IpcError::new(
            crate::IpcErrorCode::Conflict,
            format!("the read {name} was called off"),
        )),
        Err(error) => Err(IpcError::internal(format!(
            "the read {name} failed: {error}"
        ))),
    }
}

/// Call off the read named `read`, if it is still running: whether it was.
pub fn cancel(read: &str) -> bool {
    let handle = running().lock().expect("the running reads").remove(read);
    handle.is_some_and(|handle| {
        handle.abort();
        true
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A read asked ahead runs in the background lane, behind a person's
    /// requests to its server, marked as a page's read and not a sync's
    /// (#2926); any other read, named or not, as a person's.
    #[tokio::test]
    async fn a_read_asked_ahead_runs_in_the_background_lane() {
        let lane = || async { Ok::<_, IpcError>(knobas_http::current_lane()) };
        let mark = || async { knobas_http::LaneMark::current() };
        assert_eq!(
            run(Some("ahead:compare-early-0".to_owned()), async move {
                Ok::<_, IpcError>(mark().await)
            })
            .await
            .unwrap(),
            knobas_http::ahead(mark()).await
        );
        assert_eq!(
            run(Some("ahead:compare-early-1".to_owned()), lane())
                .await
                .unwrap(),
            knobas_http::Lane::Background
        );
        assert_eq!(
            run(Some("compare-early-2".to_owned()), lane())
                .await
                .unwrap(),
            knobas_http::Lane::Interactive
        );
        assert_eq!(
            run(None, lane()).await.unwrap(),
            knobas_http::Lane::Interactive
        );
    }
}
