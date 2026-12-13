//! Configuration integration for `vnkey-daemon`.

pub mod startup;

pub use startup::{StartupConfig, global_state_from_config, load_startup_config};
