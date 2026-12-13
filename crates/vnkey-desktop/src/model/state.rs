//! UI, connection, save, and conflict state models.

use vnkey_config::VnkeyConfig;

use crate::model::settings::SettingsModel;
use crate::model::validation::ValidationReport;

/// Monotonic version stamp owned by `vnkey-daemon`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionStamp {
    /// Daemon process lifetime ID.
    pub generation_id: String,
    /// Monotonic revision within `generation_id`.
    pub revision: u64,
}

/// Runtime state summary fetched from `GetState("")` and `GetVersion()`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DaemonRuntimeSummary {
    /// Daemon version stamp.
    pub version: VersionStamp,
    /// Daemon crate version string.
    pub daemon_version: String,
    /// D-Bus protocol version.
    pub protocol_version: u32,
    /// Whether VNKey is globally enabled.
    pub enabled: bool,
    /// Active global language code (e.g. `"VN"`, `"EN"`).
    pub active_language: String,
    /// Active Vietnamese typing method (e.g. `"Telex"`).
    pub vietnamese_method: String,
    /// Enabled language codes.
    pub enabled_languages: Vec<String>,
}

/// D-Bus connection status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionState {
    /// Not connected to daemon.
    Disconnected,
    /// Initial connection / sync in progress.
    Connecting,
    /// Connected and synchronized with daemon.
    Connected(VersionStamp),
    /// Reconnecting after daemon disconnect or restart.
    Reconnecting,
}

/// Details of an optimistic concurrency conflict (`StaleRevision`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConflictInfo {
    /// Version the user's draft was based on.
    pub base_version: VersionStamp,
    /// Latest authoritative version on the daemon.
    pub remote_version: VersionStamp,
    /// Latest authoritative configuration fetched from the daemon.
    pub remote_config: VnkeyConfig,
}

/// Lifecycle state of user configuration edits and saving.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveState {
    /// Draft matches saved daemon configuration.
    Clean,
    /// Draft has unsaved local edits.
    Dirty,
    /// `UpdateConfig` transaction is currently in flight.
    Saving,
    /// Save succeeded and daemon confirmed the new version.
    Saved(VersionStamp),
    /// Local validation failed before contacting daemon.
    ValidationError(ValidationReport),
    /// Daemon rejected save due to stale `generation_id` or `revision`.
    StaleRevision(Box<ConflictInfo>),
    /// Daemon failed to persist configuration to disk.
    PersistenceError(String),
    /// Cannot save because daemon is disconnected.
    Disconnected,
}

/// Complete immutable snapshot of desktop UI state exposed to frontends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiState {
    /// Connection status.
    pub connection: ConnectionState,
    /// Save workflow status.
    pub save_state: SaveState,
    /// Settings model (saved vs draft).
    pub settings: SettingsModel,
    /// Latest runtime summary from daemon, if connected.
    pub runtime: Option<DaemonRuntimeSummary>,
    /// True if daemon changed remotely while user had unsaved edits.
    pub remote_changed_while_dirty: bool,
    /// Human-readable last error message, if any.
    pub last_error: Option<String>,
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            connection: ConnectionState::Disconnected,
            save_state: SaveState::Disconnected,
            settings: SettingsModel::default(),
            runtime: None,
            remote_changed_while_dirty: false,
            last_error: None,
        }
    }
}
