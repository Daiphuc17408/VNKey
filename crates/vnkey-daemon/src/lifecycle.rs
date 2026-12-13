//! Daemon startup, graceful shutdown, and D-Bus dispatch loop.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use thiserror::Error;
use tokio::sync::Mutex as AsyncMutex;
use vnkey_config::ConfigError;
use vnkey_dbus::{DbusConnection, DbusError};

use crate::config::load_startup_config;
use crate::dbus::interface::DBUS_BUS_NAME;
use crate::dbus::methods::handle_method_call;
use crate::state::{DaemonRuntime, PersistHook};

/// Errors that can prevent daemon startup or serving.
#[derive(Debug, Error)]
pub enum DaemonError {
    /// Failed to load or validate persistent configuration on startup.
    #[error("startup configuration error: {0}")]
    Config(#[from] ConfigError),
    /// Failed to connect or register on D-Bus.
    #[error("D-Bus error: {0}")]
    Dbus(#[from] DbusError),
    /// Another `vnkey-daemon` instance already owns the well-known D-Bus name.
    #[error("another vnkey-daemon instance already owns {DBUS_BUS_NAME} (RequestName reply={0})")]
    AlreadyRunning(u32),
}

/// Handle to a running daemon instance for tests and shutdown coordination.
pub struct DaemonHandle {
    /// Authoritative runtime state.
    pub runtime: Arc<Mutex<DaemonRuntime>>,
    /// Daemon generation ID.
    pub generation_id: String,
    conn: DbusConnection,
    join_handle: tokio::task::JoinHandle<()>,
}

impl DaemonHandle {
    /// Signals the daemon to shut down gracefully and stops its D-Bus loop.
    pub async fn shutdown(self) {
        self.join_handle.abort();
        let _ = self.join_handle.await;
        drop(self.conn);
    }
}

/// Starts `vnkey-daemon` on an explicit D-Bus address (useful for isolated test buses)
/// or on the session bus (`bus_address == None`).
///
/// # Errors
/// Returns [`DaemonError`] if startup configuration fails or D-Bus registration fails.
pub async fn start_daemon(
    bus_address: Option<&str>,
    config_path: Option<PathBuf>,
) -> Result<DaemonHandle, DaemonError> {
    start_daemon_with_persist_hook(bus_address, config_path, None).await
}

/// Starts `vnkey-daemon` with an optional persistence hook for deterministic testing.
///
/// # Errors
/// Returns [`DaemonError`] if startup configuration fails or D-Bus registration fails.
pub async fn start_daemon_with_persist_hook(
    bus_address: Option<&str>,
    config_path: Option<PathBuf>,
    persist_hook: Option<PersistHook>,
) -> Result<DaemonHandle, DaemonError> {
    let startup = load_startup_config(config_path.as_deref())?;
    let mut rt = DaemonRuntime::new(startup.config, startup.global_state, config_path);
    rt.set_persist_hook(persist_hook);
    let runtime = Arc::new(Mutex::new(rt));
    let generation_id = runtime
        .lock()
        .map(|g| g.generation_id().to_string())
        .unwrap_or_default();

    let conn = match bus_address {
        Some(addr) => DbusConnection::connect_address(addr).await?,
        None => DbusConnection::connect_session().await?,
    };
    let name_reply = conn.request_name(DBUS_BUS_NAME).await?;
    // 1 = PRIMARY_OWNER, 4 = ALREADY_OWNER
    if !matches!(name_reply, 1 | 4) {
        return Err(DaemonError::AlreadyRunning(name_reply));
    }

    let mut calls_rx = conn
        .take_incoming_calls()
        .await
        .ok_or(DbusError::Disconnected)?;

    let runtime_loop = Arc::clone(&runtime);
    let conn_loop = conn.clone();
    let mutation_lock = Arc::new(AsyncMutex::new(()));

    let join_handle = tokio::spawn(async move {
        while let Some(call) = calls_rx.recv().await {
            let c = conn_loop.clone();
            let r = Arc::clone(&runtime_loop);
            let m = Arc::clone(&mutation_lock);
            tokio::spawn(async move {
                handle_method_call(&c, &r, &m, &call).await;
            });
        }
    });

    Ok(DaemonHandle {
        runtime,
        generation_id,
        conn,
        join_handle,
    })
}
