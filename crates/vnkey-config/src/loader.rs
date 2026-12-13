//! TOML configuration loader with strict error reporting (no silent fallback on errors).

use std::io::ErrorKind;
use std::path::Path;

use crate::error::ConfigError;
use crate::migration::parse_and_migrate;
use crate::model::VnkeyConfig;
use crate::validator::validate_config;

/// Result of loading a configuration file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadResult {
    /// Loaded (or default if missing) configuration.
    pub config: VnkeyConfig,
    /// `true` if no file existed at `path` and defaults were returned.
    pub used_default_for_missing: bool,
    /// Original schema version if an in-memory migration occurred.
    pub migrated_from: Option<u32>,
}

/// Loads and validates a VNKey configuration file from `path`.
///
/// - If `path` does not exist (`ErrorKind::NotFound`), returns [`VnkeyConfig::default()`]
///   with `used_default_for_missing = true`.
/// - If `path` exists but has parse, validation, schema-version, or permission errors,
///   returns `Err(ConfigError)` without silently replacing it with defaults.
/// - Never silently overwrites older config files on disk during read.
///
/// # Errors
/// Returns [`ConfigError`] on I/O, parse, migration, version, or validation failures.
pub fn load_config(path: &Path) -> Result<LoadResult, ConfigError> {
    let raw = match std::fs::read_to_string(path) {
        Ok(content) => content,
        Err(err) if err.kind() == ErrorKind::NotFound => {
            let defaults = VnkeyConfig::default();
            validate_config(&defaults)?;
            return Ok(LoadResult {
                config: defaults,
                used_default_for_missing: true,
                migrated_from: None,
            });
        }
        Err(err) => {
            return Err(ConfigError::IoError {
                path: path.to_path_buf(),
                source: err,
            });
        }
    };

    let (config, migrated_from) = parse_and_migrate(&raw)?;
    validate_config(&config)?;

    Ok(LoadResult {
        config,
        used_default_for_missing: false,
        migrated_from,
    })
}
