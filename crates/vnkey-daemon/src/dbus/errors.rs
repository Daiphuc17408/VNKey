//! Structured D-Bus error definitions for `org.vnkey.Daemon1`.

use thiserror::Error;

/// Structured error mapped to explicit `org.vnkey.Daemon1.Error.*` D-Bus error names.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum DaemonDbusError {
    /// Invalid method argument.
    #[error("invalid argument: {0}")]
    InvalidArgument(String),
    /// Requested language is not recognized or unsupported.
    #[error("unsupported language: {0}")]
    UnsupportedLanguage(String),
    /// Requested language is currently disabled.
    #[error("language disabled: {0}")]
    LanguageDisabled(String),
    /// Referenced input context does not exist or is invalid.
    #[error("invalid input context: {0}")]
    InvalidContext(String),
    /// Requested Vietnamese typing method is invalid.
    #[error("invalid typing method: {0}")]
    InvalidTypingMethod(String),
    /// Operation rejected because VNKey is globally disabled.
    #[error("VNKey daemon is currently disabled")]
    DaemonDisabled,
    /// Persistent configuration save or load failed (runtime state preserved).
    #[error("configuration error: {0}")]
    ConfigError(String),
    /// Optimistic concurrency check failed (`generation_id` or `daemon_revision` is stale).
    #[error("stale revision: {0}")]
    StaleRevision(String),
    /// Internal daemon error (never exposes sensitive internal paths or stack traces).
    #[error("internal daemon error")]
    InternalError,
}

impl DaemonDbusError {
    /// Returns the canonical D-Bus error name for this error variant.
    #[must_use]
    pub const fn dbus_error_name(&self) -> &'static str {
        match self {
            Self::InvalidArgument(_) => "org.vnkey.Daemon1.Error.InvalidArgument",
            Self::UnsupportedLanguage(_) => "org.vnkey.Daemon1.Error.UnsupportedLanguage",
            Self::LanguageDisabled(_) => "org.vnkey.Daemon1.Error.LanguageDisabled",
            Self::InvalidContext(_) => "org.vnkey.Daemon1.Error.InvalidContext",
            Self::InvalidTypingMethod(_) => "org.vnkey.Daemon1.Error.InvalidTypingMethod",
            Self::DaemonDisabled => "org.vnkey.Daemon1.Error.DaemonDisabled",
            Self::ConfigError(_) => "org.vnkey.Daemon1.Error.ConfigError",
            Self::StaleRevision(_) => "org.vnkey.Daemon1.Error.StaleRevision",
            Self::InternalError => "org.vnkey.Daemon1.Error.InternalError",
        }
    }
}
