//! `vnkey-status`: StatusNotifierItem and DBusMenu system tray client for VNKey.

#![warn(missing_docs)]

pub mod client;
pub mod indicator;
pub mod reconnect;
pub mod state;

pub use client::{DaemonClient, decode_state_changed};
pub use indicator::menu::{MenuActionOutcome, build_dbusmenu_layout, handle_menu_click, item_id};
pub use indicator::sni::{
    DBUSMENU_INTERFACE, MENU_OBJECT_PATH, SNI_INTERFACE, SNI_OBJECT_PATH, emit_sni_refresh,
    emit_sni_status, handle_sni_call, icon_name_for_state, register_with_watcher,
    sni_status_for_state,
};
pub use reconnect::{BusEvent, handle_bus_signal, resync_view};
pub use state::{DaemonSnapshot, SignalApplyResult, StateSignal, StatusViewState};
