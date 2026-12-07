//! The scheduler's events, on the Tauri bridge.
//!
//! `knobas-sync` knows nothing about Tauri; this is the whole adapter between
//! the two. Emission is best-effort: a failed `emit` means no window is
//! listening, which is not a reason to fail a sync that already landed.
//!
//! The notifier's click (#339) goes through the same adapter under its own
//! trait, `notify::NotificationEvents`, rather than through `SyncEvents`: the
//! scheduler's trait is `knobas-sync`'s and a desktop notification is not a
//! sync fact. What is shared is the bridge, and the reason for a trait at all
//! -- a test observes the emit without Tauri.

use knobas_core::activity::ActivityRow;
use knobas_sync::config::CredentialHealth;
use knobas_sync::scheduler::{SourceSyncStatus, SyncEvents};

pub struct TauriEvents<R: tauri::Runtime> {
    app: tauri::AppHandle<R>,
}

impl<R: tauri::Runtime> TauriEvents<R> {
    pub fn new(app: tauri::AppHandle<R>) -> TauriEvents<R> {
        TauriEvents { app }
    }

    fn emit<T: serde::Serialize>(&self, name: &'static str, payload: T) {
        crate::events::emit(&self.app, None, name, payload);
    }
}

impl<R: tauri::Runtime> SyncEvents for TauriEvents<R> {
    fn sync_state(&self, status: SourceSyncStatus) {
        self.emit(crate::events::SYNC_STATE, status);
    }
    fn source_health(&self, health: CredentialHealth) {
        self.emit(crate::events::SOURCE_HEALTH, health);
    }
    fn activity_new(&self, row: ActivityRow) {
        self.emit(crate::events::ACTIVITY_NEW, row);
    }
    fn refresh_ended(&self, ended: &knobas_sync::scheduler::RefreshEnded) {
        self.emit(crate::events::ITEM_REFRESHED, ended);
    }
    fn looking_again(&self, looking: &knobas_sync::scheduler::LookingAgain) {
        self.emit(crate::events::LOOKING_AGAIN, looking);
    }
    fn write_unread(&self, unread: &knobas_sync::scheduler::WriteUnread) {
        self.emit(crate::events::WRITE_UNREAD, unread);
    }
}

impl<R: tauri::Runtime> crate::notify::NotificationEvents for TauriEvents<R> {
    /// The window path a second launch and a `knobas://` link take (#748,
    /// #2530), so a click from a toast comes up the same way.
    fn bring_forward(&self) {
        crate::capture::focus_main_window(&self.app);
    }

    fn notification_clicked(&self, address: String) {
        self.emit(
            crate::events::NOTIFICATION_CLICKED,
            crate::notify::NotificationClicked { address },
        );
    }
}

impl<R: tauri::Runtime> crate::checkout::clone::CloneEvents for TauriEvents<R> {
    fn clone_progress(&self, event: crate::checkout::clone::CloneEvent) {
        self.emit(crate::events::CLONE_PROGRESS, event);
    }
}
