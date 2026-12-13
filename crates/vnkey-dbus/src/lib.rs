//! `vnkey-dbus`: Pure-Rust D-Bus Wire Protocol v1 transport for VNKey.

#![warn(missing_docs)]

pub mod connection;
pub mod error;
pub mod wire;

pub use connection::DbusConnection;
pub use error::DbusError;
pub use wire::{DbusMessage, DbusValue, MessageType};
