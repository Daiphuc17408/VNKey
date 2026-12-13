//! Application layer: controller, state synchronization, and validation.

pub mod controller;
pub mod state_sync;
pub mod validation;

pub use controller::SettingsController;
pub use state_sync::{StateSyncTracker, SyncDecision};
pub use validation::validate_draft_config;
