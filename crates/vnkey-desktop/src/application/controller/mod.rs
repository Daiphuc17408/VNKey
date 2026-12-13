//! Application-layer `SettingsController` coordinating D-Bus sync, edits, and saves.

use tokio::sync::broadcast;
use vnkey_config::VnkeyConfig;
use vnkey_dbus::DbusMessage;

use crate::application::state_sync::{StateSyncTracker, SyncDecision};
use crate::application::validation::validate_draft_config;
use crate::model::{
    ConflictInfo, ConnectionState, DaemonRuntimeSummary, IssueSeverity, SaveState, SettingsModel,
    UiState, ValidationIssue, ValidationReport, VersionStamp,
};
use crate::service::{BusNotification, ConnectionManager, InitialSyncData, ServiceError};

/// Stateful controller driving the desktop settings workflow.
///
/// Frontends (GTK4 or tests) interact strictly through [`SettingsController`].
pub struct SettingsController {
    bus_address: Option<String>,
    conn_mgr: Option<ConnectionManager>,
    sync: StateSyncTracker,
    ui: UiState,
}

impl SettingsController {
    /// Creates a new disconnected [`SettingsController`].
    #[must_use]
    pub fn new(bus_address: Option<String>) -> Self {
        Self {
            bus_address,
            conn_mgr: None,
            sync: StateSyncTracker::default(),
            ui: UiState::default(),
        }
    }

    /// Returns an immutable snapshot of the current [`UiState`].
    #[must_use]
    pub const fn ui_state(&self) -> &UiState {
        &self.ui
    }

    /// Connects to `vnkey-daemon` and performs anti-race initial state & config sync.
    ///
    /// # Errors
    /// Returns [`ServiceError`] if the daemon is unavailable; `UiState` transitions cleanly
    /// to [`ConnectionState::Disconnected`] without panicking.
    pub async fn connect_and_sync(
        &mut self,
    ) -> Result<broadcast::Receiver<DbusMessage>, ServiceError> {
        self.ui.connection = ConnectionState::Connecting;
        self.ui.last_error = None;

        let mgr = match ConnectionManager::connect(self.bus_address.as_deref()).await {
            Ok(m) => m,
            Err(e) => {
                self.mark_disconnected(Some(e.to_string()));
                return Err(e);
            }
        };

        let (initial, rx) = match mgr.sync_initial().await {
            Ok(res) => res,
            Err(e) => {
                self.mark_disconnected(Some(e.to_string()));
                return Err(e);
            }
        };

        self.conn_mgr = Some(mgr);
        self.apply_initial_sync(initial);
        Ok(rx)
    }

    /// Reconnects to `vnkey-daemon` after disconnection or daemon restart.
    ///
    /// Preserves unsaved local edits if the user's draft is currently `Dirty`.
    ///
    /// # Errors
    /// Returns [`ServiceError`] if daemon is still unavailable.
    pub async fn reconnect(&mut self) -> Result<broadcast::Receiver<DbusMessage>, ServiceError> {
        self.ui.connection = ConnectionState::Reconnecting;
        self.sync.reset();
        self.connect_and_sync().await
    }

    /// Applies an initial sync snapshot while preserving unsaved dirty edits.
    fn apply_initial_sync(&mut self, data: InitialSyncData) {
        let was_dirty = self.ui.settings.is_dirty();
        let accepted = self.sync.accept_snapshot(data.config_version.clone());
        if !accepted {
            return;
        }

        self.ui.connection = ConnectionState::Connected(data.config_version);
        self.ui.runtime = Some(data.runtime);
        self.ui.last_error = None;

        if was_dirty {
            self.ui.settings.apply_external_saved(data.config);
            if self.ui.settings.is_dirty() {
                self.ui.remote_changed_while_dirty = true;
                self.ui.save_state = SaveState::Dirty;
            } else {
                self.ui.remote_changed_while_dirty = false;
                self.ui.save_state = SaveState::Clean;
            }
        } else {
            self.ui.settings.replace_from_daemon(data.config);
            self.ui.remote_changed_while_dirty = false;
            self.ui.save_state = SaveState::Clean;
        }
    }

    /// Applies a draft edit via closure and updates `SaveState` (`Clean` <-> `Dirty`).
    pub fn edit_draft<F>(&mut self, f: F)
    where
        F: FnOnce(&mut SettingsModel),
    {
        f(&mut self.ui.settings);
        self.refresh_dirty_save_state();
    }

    /// Discards unsaved local edits and restores the daemon's saved configuration.
    pub fn discard_draft(&mut self) {
        self.ui.settings.discard_draft();
        self.ui.remote_changed_while_dirty = false;
        self.ui.last_error = None;
        self.ui.save_state = match self.ui.connection {
            ConnectionState::Connected(_) => SaveState::Clean,
            _ => SaveState::Disconnected,
        };
    }

    /// Validates the draft configuration without contacting the daemon.
    #[must_use]
    pub fn validate_current_draft(&self) -> ValidationReport {
        validate_draft_config(self.ui.settings.draft())
    }

    /// Saves the current draft configuration to `vnkey-daemon` using optimistic concurrency.
    pub async fn save(&mut self) -> &SaveState {
        let (Some(mgr), Some(base_version)) =
            (self.conn_mgr.as_ref(), self.sync.current().cloned())
        else {
            self.mark_disconnected(Some("VNKey daemon is disconnected".to_string()));
            return &self.ui.save_state;
        };

        let report = validate_draft_config(self.ui.settings.draft());
        if report.has_errors() {
            self.ui.last_error = Some(report.error_summary());
            self.ui.save_state = SaveState::ValidationError(report);
            return &self.ui.save_state;
        }

        self.ui.save_state = SaveState::Saving;
        self.ui.last_error = None;

        let draft_cfg = self.ui.settings.draft().clone();
        match mgr
            .config_service()
            .update_config(&base_version, &draft_cfg)
            .await
        {
            Ok(new_ver) => {
                self.sync.accept_snapshot(new_ver.clone());
                self.ui.settings.commit_saved();
                self.ui.remote_changed_while_dirty = false;
                self.ui.connection = ConnectionState::Connected(new_ver.clone());
                self.ui.save_state = SaveState::Saved(new_ver);
                if let Ok(rt) = mgr.client().get_global_state().await {
                    self.update_runtime_preserving_versions(rt);
                }
            }
            Err(ServiceError::StaleRevision(msg)) => {
                self.handle_stale_revision(base_version, msg).await;
            }
            Err(ServiceError::PersistenceFailed(msg)) => {
                self.ui.last_error = Some(msg.clone());
                self.ui.save_state = SaveState::PersistenceError(msg);
            }
            Err(ServiceError::InvalidConfiguration(msg)) => {
                self.ui.last_error = Some(msg.clone());
                self.ui.save_state = SaveState::ValidationError(ValidationReport {
                    issues: vec![ValidationIssue {
                        field: "config".to_string(),
                        severity: IssueSeverity::Error,
                        message: msg,
                    }],
                });
            }
            Err(
                e @ (ServiceError::DaemonUnavailable
                | ServiceError::Timeout
                | ServiceError::ConnectionFailed(_)),
            ) => {
                self.mark_disconnected(Some(e.to_string()));
            }
            Err(e) => {
                self.ui.last_error = Some(e.to_string());
                self.ui.save_state = SaveState::PersistenceError(e.to_string());
            }
        }

        &self.ui.save_state
    }

    /// Reloads the latest authoritative configuration from the daemon, discarding local draft edits.
    ///
    /// # Errors
    /// Returns [`ServiceError`] if the daemon cannot be reached; transport failures transition
    /// [`UiState`] cleanly to [`ConnectionState::Disconnected`] while preserving the draft.
    pub async fn reload_from_daemon(&mut self) -> Result<(), ServiceError> {
        let Some(mgr) = self.conn_mgr.as_ref() else {
            self.mark_disconnected(Some("VNKey daemon is disconnected".to_string()));
            return Err(ServiceError::DaemonUnavailable);
        };

        let (ver, cfg) = match mgr.config_service().fetch_config().await {
            Ok(res) => res,
            Err(
                e @ (ServiceError::DaemonUnavailable
                | ServiceError::Timeout
                | ServiceError::ConnectionFailed(_)),
            ) => {
                self.mark_disconnected(Some(e.to_string()));
                return Err(e);
            }
            Err(e) => {
                self.ui.last_error = Some(e.to_string());
                return Err(e);
            }
        };

        let rt = match mgr.client().get_global_state().await {
            Ok(rt) => rt,
            Err(
                e @ (ServiceError::DaemonUnavailable
                | ServiceError::Timeout
                | ServiceError::ConnectionFailed(_)),
            ) => {
                self.mark_disconnected(Some(e.to_string()));
                return Err(e);
            }
            Err(e) => {
                self.ui.last_error = Some(e.to_string());
                return Err(e);
            }
        };

        self.sync.accept_snapshot(ver.clone());
        self.ui.connection = ConnectionState::Connected(ver);
        self.update_runtime_preserving_versions(rt);
        self.ui.settings.replace_from_daemon(cfg);
        self.ui.remote_changed_while_dirty = false;
        self.ui.last_error = None;
        self.ui.save_state = SaveState::Clean;
        Ok(())
    }

    /// Explicitly resolves a [`SaveState::StaleRevision`] conflict by overwriting the daemon
    /// with the user's preserved draft using the latest `remote_version`.
    pub async fn resolve_conflict_overwrite(&mut self) -> &SaveState {
        self.save().await
    }

    /// Processes a D-Bus signal message (`StateChanged` or `NameOwnerChanged`).
    pub async fn handle_dbus_message(&mut self, msg: &DbusMessage) {
        let _ = self.handle_dbus_message_with_rx(msg).await;
    }

    /// Processes a D-Bus signal message and returns a new signal receiver if reconnection occurred.
    pub async fn handle_dbus_message_with_rx(
        &mut self,
        msg: &DbusMessage,
    ) -> Option<broadcast::Receiver<DbusMessage>> {
        match ConnectionManager::classify_signal(msg) {
            BusNotification::DaemonDisconnected => {
                self.mark_disconnected(Some("VNKey daemon disconnected".to_string()));
                None
            }
            BusNotification::DaemonRestarted => self.reconnect().await.ok(),
            BusNotification::StateChanged(sig) => match self.sync.evaluate_signal(&sig) {
                SyncDecision::IgnoreStale => None,
                SyncDecision::FullResyncRequired => self.reconnect().await.ok(),
                SyncDecision::RefreshFromDaemon => {
                    self.refresh_after_signal().await;
                    None
                }
            },
            BusNotification::Ignored => None,
        }
    }

    async fn refresh_after_signal(&mut self) {
        let Some(mgr) = self.conn_mgr.as_ref() else {
            return;
        };
        let Ok((ver, cfg)) = mgr.config_service().fetch_config().await else {
            return;
        };
        if !self.sync.accept_snapshot(ver.clone()) {
            return;
        }
        if let Ok(rt) = mgr.client().get_global_state().await {
            self.update_runtime_preserving_versions(rt);
        }
        self.ui.connection = ConnectionState::Connected(ver.clone());

        if self.ui.settings.is_dirty() {
            // Preserve unsaved user edits; flag remote change.
            self.ui.settings.apply_external_saved(cfg.clone());
            if self.ui.settings.is_dirty() {
                self.ui.remote_changed_while_dirty = true;
                if let SaveState::StaleRevision(existing) = &mut self.ui.save_state {
                    existing.remote_version = ver;
                    existing.remote_config = cfg;
                } else {
                    self.ui.save_state = SaveState::Dirty;
                }
            } else {
                self.ui.remote_changed_while_dirty = false;
                self.ui.save_state = SaveState::Clean;
            }
        } else {
            self.ui.settings.replace_from_daemon(cfg);
            self.ui.remote_changed_while_dirty = false;
            self.ui.save_state = SaveState::Clean;
        }
    }

    async fn handle_stale_revision(&mut self, base_version: VersionStamp, msg: String) {
        self.ui.last_error = Some(msg);
        let Some(mgr) = self.conn_mgr.as_ref() else {
            self.mark_disconnected(Some("VNKey daemon is disconnected".to_string()));
            return;
        };

        match mgr.config_service().fetch_config().await {
            Ok((remote_version, remote_config)) => {
                self.sync.accept_snapshot(remote_version.clone());
                self.ui.connection = ConnectionState::Connected(remote_version.clone());
                // Preserve local draft while updating saved base to remote_config.
                self.ui.settings.apply_external_saved(remote_config.clone());
                self.ui.save_state = SaveState::StaleRevision(Box::new(ConflictInfo {
                    base_version,
                    remote_version,
                    remote_config,
                }));
            }
            Err(e) => {
                self.mark_disconnected(Some(e.to_string()));
            }
        }
    }

    fn update_runtime_preserving_versions(&mut self, mut rt: DaemonRuntimeSummary) {
        if let Some(prev) = &self.ui.runtime {
            rt.daemon_version.clone_from(&prev.daemon_version);
            rt.protocol_version = prev.protocol_version;
        }
        self.ui.runtime = Some(rt);
    }

    fn refresh_dirty_save_state(&mut self) {
        let connected = matches!(self.ui.connection, ConnectionState::Connected(_));
        if !connected {
            self.ui.save_state = SaveState::Disconnected;
            return;
        }
        self.ui.save_state = if self.ui.settings.is_dirty() {
            SaveState::Dirty
        } else {
            self.ui.remote_changed_while_dirty = false;
            SaveState::Clean
        };
    }

    fn mark_disconnected(&mut self, reason: Option<String>) {
        self.conn_mgr = None;
        self.sync.reset();
        self.ui.connection = ConnectionState::Disconnected;
        self.ui.save_state = SaveState::Disconnected;
        self.ui.runtime = None;
        self.ui.last_error = reason;
    }

    /// Returns a clone of the current draft [`VnkeyConfig`].
    #[must_use]
    pub fn draft_config(&self) -> VnkeyConfig {
        self.ui.settings.draft().clone()
    }
}
