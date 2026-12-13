//! Structured error types for `vnkey-config`.

use std::path::PathBuf;

use thiserror::Error;

/// Distinct configuration error categories.
#[derive(Debug, Error)]
pub enum ConfigError {
    /// Failed to parse TOML syntax or deserialize fields.
    #[error("TOML parse error: {0}")]
    ParseError(#[from] toml::de::Error),

    /// Configuration parsed cleanly but failed semantic validation.
    #[error("configuration validation failed: {}", .0.join("; "))]
    ValidationError(Vec<String>),

    /// Configuration file uses a newer `schema_version` than this VNKey build supports.
    #[error("unsupported schema_version {found} (max supported: {max_supported})")]
    UnsupportedSchemaVersion {
        /// Schema version found in the file.
        found: u32,
        /// Maximum schema version supported by this build.
        max_supported: u32,
    },

    /// Failed to migrate an older configuration schema to the current version.
    #[error("failed to migrate config from v{from} to v{to}: {reason}")]
    MigrationError {
        /// Source schema version.
        from: u32,
        /// Target schema version.
        to: u32,
        /// Detailed failure reason.
        reason: String,
    },

    /// Filesystem read, write, permission, or lock error.
    #[error("I/O error at '{}': {source}", path.display())]
    IoError {
        /// Path involved in the failed operation.
        path: PathBuf,
        /// Underlying OS I/O error.
        #[source]
        source: std::io::Error,
    },

    /// Another VNKey writer holds the config lock file.
    #[error("configuration file '{}' is locked by another writer", path.display())]
    ConcurrentWriteLock {
        /// Lock file path.
        path: PathBuf,
    },

    /// Failed to serialize configuration to TOML.
    #[error("TOML serialization error: {0}")]
    SerializeError(#[from] toml::ser::Error),
}
