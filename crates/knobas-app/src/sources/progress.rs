//! `tauri::ipc::Channel<SyncProgress>` as a `knobas_sync::progress::ProgressSink`.
//!
//! The whole reason `knobas-sync` defines a trait instead of taking a Channel:
//! the engine has no business linking Tauri, and a test needs to be able to
//! record progress without a webview.
//!
//! **Sent from the main thread**, as every event is (`crate::events::emit`).
//! With Tauri's `tracing` feature (#747) a channel's send is a script the
//! webview evaluates *synchronously*: the calling thread waits for the main
//! thread. A sync reports from its worker, so a quit, which waits on the main
//! thread for the sync, and the sync, which waited on the main thread for its
//! report, held each other for good (the final suite on Windows, 2026-11-22:
//! knobas never quit). So each send is handed to the main thread, and so is
//! the channel's last drop, which sends the page its `{ end: true }`.

use knobas_sync::progress::{ProgressSink, SyncProgress};
use tauri::ipc::Channel;

/// What runs a task on the main thread: `AppHandle::run_on_main_thread`, or a
/// test's queue.
type OnMain = Box<dyn Fn(Box<dyn FnOnce() + Send>) + Send + Sync>;

pub struct ChannelSink {
    /// `None` only once dropped.
    channel: Option<Channel<SyncProgress>>,
    on_main: OnMain,
}

impl ChannelSink {
    /// `channel`, sent on from the main thread of `app`.
    #[must_use]
    pub fn new<R: tauri::Runtime>(
        app: &tauri::AppHandle<R>,
        channel: Channel<SyncProgress>,
    ) -> ChannelSink {
        let app = app.clone();
        ChannelSink::over(
            Box::new(move |task| {
                if let Err(error) = app.run_on_main_thread(task) {
                    tracing::debug!(%error, "the main thread is gone: progress not sent");
                }
            }),
            channel,
        )
    }

    /// `channel`, with `on_main` running each send and the last drop.
    #[must_use]
    pub fn over(on_main: OnMain, channel: Channel<SyncProgress>) -> ChannelSink {
        ChannelSink {
            channel: Some(channel),
            on_main,
        }
    }
}

impl ProgressSink for ChannelSink {
    fn report(&self, progress: SyncProgress) {
        let Some(channel) = self.channel.clone() else {
            return;
        };
        (self.on_main)(Box::new(move || {
            // Best-effort: a closed channel means the window that asked for
            // progress is gone, which must never fail the sync it is watching.
            if let Err(error) = channel.send(progress) {
                tracing::debug!(%error, "the progress channel is closed");
            }
        }));
    }
}

impl Drop for ChannelSink {
    fn drop(&mut self) {
        if let Some(channel) = self.channel.take() {
            (self.on_main)(Box::new(move || drop(channel)));
        }
    }
}
