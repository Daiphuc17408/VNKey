//! `StateChanged` D-Bus signal builder.

use vnkey_dbus::{DbusConnection, DbusError, DbusMessage, DbusValue};

use crate::dbus::interface::{DBUS_INTERFACE, DBUS_OBJECT_PATH};
use crate::state::EmittedChange;

/// Broadcasts a `StateChanged` signal on `org.vnkey.Daemon1`.
///
/// Signal signature: `(stsssssb)`
/// `(generation_id, daemon_revision, scope, context_id, change_kind, active_language, vietnamese_method, enabled)`
///
/// # Errors
/// Returns [`DbusError`] if sending on the D-Bus connection fails.
pub async fn emit_state_changed(
    conn: &DbusConnection,
    change: &EmittedChange,
) -> Result<(), DbusError> {
    let serial = conn.next_serial();
    let msg = DbusMessage::signal(
        serial,
        DBUS_OBJECT_PATH,
        DBUS_INTERFACE,
        "StateChanged",
        vec![
            DbusValue::String(change.generation_id.clone()),
            DbusValue::Uint64(change.daemon_revision),
            DbusValue::String(change.scope.clone()),
            DbusValue::String(change.context_id.clone()),
            DbusValue::String(change.change_kind.clone()),
            DbusValue::String(change.active_language.code().to_string()),
            DbusValue::String(change.vietnamese_method.display_name().to_string()),
            DbusValue::Bool(change.enabled),
        ],
    );
    conn.send_message(msg).await
}
