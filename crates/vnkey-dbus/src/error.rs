//! Error types for `vnkey-dbus`.

use thiserror::Error;

/// Errors returned by D-Bus transport and protocol operations.
#[derive(Debug, Error)]
pub enum DbusError {
    /// `DBUS_SESSION_BUS_ADDRESS` was missing or malformed.
    #[error("invalid or missing D-Bus session address: {0}")]
    InvalidAddress(String),

    /// SASL authentication with `dbus-daemon` failed.
    #[error("D-Bus SASL authentication failed: {0}")]
    AuthFailed(String),

    /// Underlying socket I/O error or unexpected EOF.
    #[error("D-Bus I/O error: {0}")]
    Io(#[from] std::io::Error),

    /// D-Bus wire encoding or decoding error.
    #[error("D-Bus wire protocol error: {0}")]
    Protocol(String),

    /// Remote D-Bus method returned an error message.
    #[error("D-Bus remote error {name}: {message}")]
    RemoteError {
        /// D-Bus error name (e.g. `org.vnkey.Daemon1.Error.LanguageDisabled`).
        name: String,
        /// Human-readable error message.
        message: String,
    },

    /// D-Bus call timed out or connection closed before reply arrived.
    #[error("D-Bus connection closed or timed out")]
    Disconnected,
}
