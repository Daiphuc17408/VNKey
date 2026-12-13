//! `vnkey-desktop`: Layered settings application and offline-testable controller for VNKey.

#![warn(missing_docs)]

pub mod application;
pub mod model;
pub mod service;
pub mod ui;

pub use application::{SettingsController, StateSyncTracker, SyncDecision, validate_draft_config};
pub use model::{
    ConflictInfo, ConnectionState, DaemonRuntimeSummary, IssueSeverity, SaveState, SettingsModel,
    UiState, ValidationIssue, ValidationReport, VersionStamp,
};
pub use service::{
    BusNotification, ConfigService, ConnectionManager, DesktopDaemonClient, InitialSyncData,
    ServiceError, StateChangedPayload,
};
pub use ui::APP_ID;
