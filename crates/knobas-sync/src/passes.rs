//! Background passes over the mirror, one of a sort at a time: the analyze
//! pass ([`crate::analyze`]) and the one that deletes expired items and marks
//! the mirror's pages ([`crate::expired_rows`]). A request that arrives while a pass runs is owed
//! one more pass after it, and any number of such requests are that one pass.
//!
//! **A pass that panics is over like any other** (#3245): the next request starts one,
//! and one that was owed runs. Counted as running, it would keep every later one away
//! until a restart.

use std::future::Future;
use std::sync::{Arc, Mutex, PoisonError};

use tokio::sync::watch;

/// One sort of pass, shared by every caller in the process.
pub(crate) struct Passes {
    queue: Mutex<Queue>,
    /// How many passes have finished, and whether one is running or owed.
    progress: watch::Sender<Progress>,
}

#[derive(Default)]
struct Queue {
    running: bool,
    owed: bool,
}

#[derive(Clone, Copy, Default)]
struct Progress {
    passes: u64,
    busy: bool,
}

impl Passes {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self {
            queue: Mutex::new(Queue::default()),
            progress: watch::Sender::new(Progress::default()),
        })
    }

    /// Ask for a pass, and do not wait for it: `pass` is started if none is
    /// running, and otherwise the running one owes one more after it, which
    /// every request until then shares.
    pub(crate) fn request<F, Fut>(self: &Arc<Self>, pass: F)
    where
        F: Fn() -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send,
    {
        let mut queue = self.lock();
        if queue.running {
            queue.owed = true;
            return;
        }
        queue.running = true;
        self.progress.send_modify(|p| p.busy = true);
        let this = Arc::clone(self);
        let pass = Arc::new(pass);
        tokio::spawn(async move {
            loop {
                let pass = Arc::clone(&pass);
                // A task of its own, whose panic ends here and not with the queue's.
                if let Err(error) = tokio::spawn(async move { pass().await }).await {
                    tracing::error!(%error, "a background pass over the mirror broke down");
                }
                // Under the queue's lock, so a request cannot slip in between
                // deciding to stop and saying so.
                let mut queue = this.lock();
                let again = std::mem::take(&mut queue.owed);
                queue.running = again;
                this.progress.send_modify(|p| {
                    p.passes += 1;
                    p.busy = again;
                });
                if !again {
                    return;
                }
            }
        });
    }

    /// How many passes have finished, one that panicked included.
    pub(crate) fn finished(&self) -> u64 {
        self.progress.borrow().passes
    }

    /// Wait until no pass is running and none is owed.
    pub(crate) async fn idle(&self) {
        let mut progress = self.progress.subscribe();
        // The sender lives in `self`, which the caller holds: it cannot close.
        let _ = progress.wait_for(|p| !p.busy).await;
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use tokio::sync::{Notify, mpsc};

    use super::*;

    /// A hang guard, generous.
    const PATIENCE: Duration = Duration::from_secs(20);

    async fn idle(passes: &Arc<Passes>) {
        tokio::time::timeout(PATIENCE, passes.idle())
            .await
            .expect("the queue still counts a pass as running");
    }

    #[tokio::test]
    async fn a_request_after_a_pass_that_panicked_starts_one() {
        let passes = Passes::new();
        passes.request(|| async { panic!("this pass panics, as the test wants") });
        idle(&passes).await;
        let ran = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&ran);
        passes.request(move || {
            let count = Arc::clone(&count);
            async move {
                count.fetch_add(1, Ordering::SeqCst);
            }
        });
        idle(&passes).await;
        assert_eq!(ran.load(Ordering::SeqCst), 1);
        assert_eq!(passes.finished(), 2);
    }

    /// And only after it, and only one for both requests.
    #[tokio::test]
    async fn a_pass_owed_behind_one_that_panics_runs() {
        let passes = Passes::new();
        let (begins, mut begun) = mpsc::unbounded_channel();
        let go = Arc::new(Notify::new());
        let ran = Arc::new(AtomicUsize::new(0));
        let ask = || {
            let (begins, go, ran) = (begins.clone(), Arc::clone(&go), Arc::clone(&ran));
            passes.request(move || {
                let (begins, go) = (begins.clone(), Arc::clone(&go));
                let nth = ran.fetch_add(1, Ordering::SeqCst) + 1;
                async move {
                    begins.send(nth).unwrap();
                    go.notified().await;
                    assert!(nth > 1, "the first pass panics, as the test wants");
                }
            });
        };
        ask();
        assert_eq!(begun.recv().await, Some(1));
        ask();
        ask();
        assert!(begun.try_recv().is_err(), "one at a time");
        go.notify_one();
        let second = tokio::time::timeout(PATIENCE, begun.recv()).await;
        assert_eq!(second.expect("the pass that was owed never began"), Some(2));
        go.notify_one();
        idle(&passes).await;
        assert_eq!((ran.load(Ordering::SeqCst), passes.finished()), (2, 2));
    }
}
