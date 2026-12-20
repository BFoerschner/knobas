//! Background passes over the mirror, one of a sort at a time: the analyze
//! pass ([`crate::analyze`]) and the one that deletes expired items and marks
//! the mirror's pages ([`crate::expired_rows`]). A request that arrives while a pass runs is owed
//! one more pass after it, and any number of such requests are that one pass.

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
        tokio::spawn(async move {
            loop {
                pass().await;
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

    /// How many passes have finished.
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
