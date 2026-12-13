//! Service layer: D-Bus client, configuration transport, and connection management.

pub mod config_service;
pub mod connection_manager;
pub mod daemon_client;

use thiserror::Error;
use vnkey_dbus::DbusError;

pub use config_service::ConfigService;
pub use connection_manager::{BusNotification, ConnectionManager, InitialSyncData};
pub use daemon_client::{DesktopDaemonClient, StateChangedPayload};

/// Mapped service-layer errors for `vnkey-desktop`.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ServiceError {
    /// Daemon is not running or name `org.vnkey.Daemon1` has no owner.
    #[error("VNKey daemon is unavailable")]
    DaemonUnavailable,
    /// Transport or socket connection failure.
    #[error("D-Bus connection failed: {0}")]
    ConnectionFailed(String),
    /// SASL authentication failure.
    #[error("D-Bus authentication failed: {0}")]
    AuthenticationFailed(String),
    /// Daemon D-Bus protocol version is incompatible.
    #[error("protocol mismatch: expected {expected}, got {actual}")]
    ProtocolMismatch {
        /// Expected protocol version.
        expected: u32,
        /// Actual daemon protocol version.
        actual: u32,
    },
    /// D-Bus request timed out.
    #[error("D-Bus request timed out")]
    Timeout,
    /// Optimistic concurrency check failed on daemon (`StaleRevision`).
    #[error("configuration revision is stale: {0}")]
    StaleRevision(String),
    /// Daemon rejected configuration due to invalid TOML or schema/validation error.
    #[error("invalid configuration: {0}")]
    InvalidConfiguration(String),
    /// Daemon failed to persist configuration to disk.
    #[error("failed to persist configuration: {0}")]
    PersistenceFailed(String),
    /// Malformed D-Bus reply or unexpected protocol error.
    #[error("D-Bus protocol error: {0}")]
    Protocol(String),
}

impl From<DbusError> for ServiceError {
    fn from(err: DbusError) -> Self {
        match err {
            DbusError::Disconnected => Self::DaemonUnavailable,
            DbusError::InvalidAddress(msg) => Self::ConnectionFailed(msg),
            DbusError::Io(e) => Self::ConnectionFailed(e.to_string()),
            DbusError::AuthFailed(msg) => Self::AuthenticationFailed(msg),
            DbusError::Protocol(msg) => Self::Protocol(msg),
            DbusError::RemoteError { name, message } => match name.as_str() {
                "org.freedesktop.DBus.Error.ServiceUnknown"
                | "org.freedesktop.DBus.Error.NameHasNoOwner"
                | "org.freedesktop.DBus.Error.NoReply"
                | "org.freedesktop.DBus.Error.Disconnected" => Self::DaemonUnavailable,
                "org.vnkey.Daemon1.Error.StaleRevision" => Self::StaleRevision(message),
                "org.vnkey.Daemon1.Error.ConfigError" => Self::PersistenceFailed(message),
                "org.vnkey.Daemon1.Error.InvalidArgument"
                | "org.vnkey.Daemon1.Error.UnsupportedLanguage"
                | "org.vnkey.Daemon1.Error.LanguageDisabled"
                | "org.vnkey.Daemon1.Error.InvalidTypingMethod" => {
                    Self::InvalidConfiguration(message)
                }
                _ => Self::Protocol(format!("{name}: {message}")),
            },
        }
    }
}
