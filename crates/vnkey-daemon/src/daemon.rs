//! High-level daemon runner for production CLI entry point.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::lifecycle::{DaemonError, start_daemon};

static SHUTDOWN_REQUESTED: AtomicBool = AtomicBool::new(false);

/// Runs `vnkey-daemon` until `SIGINT` or `SIGTERM` is received.
///
/// # Errors
/// Returns [`DaemonError`] if startup fails.
pub async fn run_forever(config_path: Option<PathBuf>) -> Result<(), DaemonError> {
    SHUTDOWN_REQUESTED.store(false, Ordering::SeqCst);
    install_signal_handlers();

    let handle = start_daemon(None, config_path).await?;
    tracing::info!(generation_id = %handle.generation_id, "vnkey-daemon started");

    while !SHUTDOWN_REQUESTED.load(Ordering::Relaxed) {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    tracing::info!("vnkey-daemon shutting down");
    handle.shutdown().await;
    Ok(())
}

#[cfg(unix)]
extern "C" fn handle_shutdown_signal(_sig: libc::c_int) {
    SHUTDOWN_REQUESTED.store(true, Ordering::SeqCst);
}

#[cfg(unix)]
#[allow(unsafe_code)]
fn install_signal_handlers() {
    // SAFETY: `handle_shutdown_signal` only performs an async-signal-safe atomic store.
    unsafe {
        let mut sa: libc::sigaction = std::mem::zeroed();
        sa.sa_sigaction = handle_shutdown_signal as *const () as usize;
        libc::sigemptyset(&raw mut sa.sa_mask);
        sa.sa_flags = libc::SA_RESTART;
        libc::sigaction(libc::SIGINT, &raw const sa, std::ptr::null_mut());
        libc::sigaction(libc::SIGTERM, &raw const sa, std::ptr::null_mut());
    }
}

#[cfg(not(unix))]
fn install_signal_handlers() {}
