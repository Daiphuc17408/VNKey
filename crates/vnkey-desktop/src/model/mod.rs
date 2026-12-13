//! Settings models, connection/save/conflict states, and validation types.

pub mod settings;
pub mod state;
pub mod validation;

pub use settings::SettingsModel;
pub use state::{
    ConflictInfo, ConnectionState, DaemonRuntimeSummary, SaveState, UiState, VersionStamp,
};
pub use validation::{IssueSeverity, ValidationIssue, ValidationReport};
