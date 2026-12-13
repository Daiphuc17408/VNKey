//! `vnkey-daemon`: Authoritative runtime state owner and D-Bus service (`org.vnkey.Daemon1`).

#![warn(missing_docs)]

pub mod config;
pub mod daemon;
pub mod dbus;
pub mod lifecycle;
pub mod state;

pub use config::{StartupConfig, load_startup_config};
pub use daemon::run_forever;
pub use dbus::errors::DaemonDbusError;
pub use dbus::interface::{DBUS_BUS_NAME, DBUS_INTERFACE, DBUS_OBJECT_PATH, PROTOCOL_VERSION};
pub use lifecycle::{DaemonError, DaemonHandle, start_daemon, start_daemon_with_persist_hook};
pub use state::{
    DaemonRuntime, DaemonStateSnapshot, EmittedChange, GlobalRevision, InputContextRevision,
    PersistHook, StateVersion,
};
