//! Reconnection and `NameOwnerChanged` handling for `vnkey-status`.

use vnkey_dbus::{DbusMessage, DbusValue};

use crate::client::{DaemonClient, decode_state_changed};
use crate::state::{SignalApplyResult, StatusViewState};

/// Event classification for D-Bus signals observed by `vnkey-status`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BusEvent {
    /// Daemon appeared or changed owner on D-Bus; client must resync full snapshot.
    DaemonAppeared,
    /// Daemon disappeared from D-Bus; client must mark state unavailable.
    DaemonDisappeared,
    /// `org.kde.StatusNotifierWatcher` appeared on session bus; tray should register.
    TrayWatcherAppeared,
    /// A `StateChanged` signal arrived.
    StateChanged,
    /// Unrelated signal.
    Ignored,
}

/// Processes a single D-Bus signal and updates `view`, returning whether a full resync is needed.
pub fn handle_bus_signal(view: &mut StatusViewState, msg: &DbusMessage) -> BusEvent {
    if msg.interface.as_deref() == Some("org.freedesktop.DBus")
        && msg.member.as_deref() == Some("NameOwnerChanged")
    {
        let bus_name = msg.body.first().and_then(DbusValue::as_str);
        let new_owner = msg.body.get(2).and_then(DbusValue::as_str).unwrap_or("");
        if bus_name == Some("org.vnkey.Daemon1") {
            if new_owner.is_empty() {
                view.mark_unavailable();
                return BusEvent::DaemonDisappeared;
            }
            view.stale = true;
            return BusEvent::DaemonAppeared;
        }
        if bus_name == Some("org.kde.StatusNotifierWatcher") && !new_owner.is_empty() {
            return BusEvent::TrayWatcherAppeared;
        }
    }

    if let Some(sig) = decode_state_changed(msg) {
        if view.apply_signal(&sig) == SignalApplyResult::NeedsResync {
            return BusEvent::DaemonAppeared;
        }
        return BusEvent::StateChanged;
    }

    BusEvent::Ignored
}

/// Re-fetches authoritative state from `client` and updates `view`.
///
/// Marks `view` unavailable cleanly if the daemon is unreachable (never hangs).
pub async fn resync_view(client: &DaemonClient, view: &mut StatusViewState) -> bool {
    match client.get_state("").await {
        Ok(snap) => {
            view.apply_snapshot(snap);
            true
        }
        Err(_) => {
            view.mark_unavailable();
            false
        }
    }
}
