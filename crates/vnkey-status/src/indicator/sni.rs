//! `org.kde.StatusNotifierItem` server and watcher registration for `vnkey-status`.

use vnkey_dbus::{DbusConnection, DbusError, DbusMessage, DbusValue};

use crate::client::DaemonClient;
use crate::indicator::menu::{build_dbusmenu_layout, handle_menu_click};
use crate::state::StatusViewState;

/// D-Bus object path for the VNKey `StatusNotifierItem`.
pub const SNI_OBJECT_PATH: &str = "/StatusNotifierItem";
/// D-Bus object path for the VNKey `DBusMenu`.
pub const MENU_OBJECT_PATH: &str = "/MenuBar";
/// `org.kde.StatusNotifierItem` interface.
pub const SNI_INTERFACE: &str = "org.kde.StatusNotifierItem";
/// `com.canonical.dbusmenu` interface.
pub const DBUSMENU_INTERFACE: &str = "com.canonical.dbusmenu";

/// Attempts to register this SNI service with `org.kde.StatusNotifierWatcher`.
///
/// Returns `Ok(true)` if registered with a live watcher, or `Ok(false)` if no
/// compatible tray host/watcher exists (non-fatal; VNKey continues operating).
///
/// # Errors
/// Returns [`DbusError`] only on unexpected D-Bus transport failures.
pub async fn register_with_watcher(conn: &DbusConnection) -> Result<bool, DbusError> {
    let watcher_bus = "org.kde.StatusNotifierWatcher";
    match conn.get_name_owner(watcher_bus).await? {
        None => {
            tracing::warn!("No StatusNotifierWatcher on session bus; running without visible tray");
            Ok(false)
        }
        Some(_) => {
            match conn
                .call_method(
                    watcher_bus,
                    "/StatusNotifierWatcher",
                    watcher_bus,
                    "RegisterStatusNotifierItem",
                    vec![DbusValue::String(conn.unique_name().to_string())],
                )
                .await
            {
                Ok(_) => Ok(true),
                Err(DbusError::RemoteError { name, .. })
                    if name == "org.freedesktop.DBus.Error.ServiceUnknown"
                        || name == "org.freedesktop.DBus.Error.NameHasNoOwner" =>
                {
                    tracing::warn!("StatusNotifierWatcher unavailable; continuing headless");
                    Ok(false)
                }
                Err(err) => Err(err),
            }
        }
    }
}

/// Computes the icon name reflecting language and enabled state.
#[must_use]
pub fn icon_name_for_state(view: &StatusViewState) -> &'static str {
    if !view.daemon_available || !view.enabled {
        return "vnkey-disabled";
    }
    if !view.show_language_indicator {
        return "vnkey-symbolic";
    }
    if view.fcitx5_vnkey_active == Some(false) {
        return "vnkey-en";
    }
    match view.active_language.as_str() {
        "VN" => "vnkey-vn",
        "EN" => "vnkey-en",
        "JP" => "vnkey-jp",
        "KR" => "vnkey-kr",
        "CN" => "vnkey-cn",
        _ => "vnkey-symbolic",
    }
}

/// Computes the SNI `Status` property (`"Active"` or `"Passive"`).
#[must_use]
pub const fn sni_status_for_state(view: &StatusViewState) -> &'static str {
    if view.show_status_icon {
        "Active"
    } else {
        "Passive"
    }
}

/// Handles incoming D-Bus calls on `/StatusNotifierItem` and `/MenuBar`.
pub async fn handle_sni_call(
    conn: &DbusConnection,
    client: &DaemonClient,
    view: &mut StatusViewState,
    call: &DbusMessage,
) {
    let serial = conn.next_serial();
    let iface = call.interface.as_deref().unwrap_or("");
    let member = call.member.as_deref().unwrap_or("");
    let path = call.path.as_deref().unwrap_or("");

    if iface == "org.freedesktop.DBus.Properties" && path == SNI_OBJECT_PATH {
        match member {
            "Get" => {
                let prop = call.body.get(1).and_then(DbusValue::as_str).unwrap_or("");
                if let Some(val) = get_sni_property(view, prop) {
                    let _ = conn
                        .send_message(DbusMessage::method_return(
                            serial,
                            call,
                            vec![DbusValue::Variant(Box::new(val))],
                        ))
                        .await;
                } else {
                    let _ = conn
                        .send_message(DbusMessage::error_reply(
                            serial,
                            call,
                            "org.freedesktop.DBus.Error.InvalidArgs",
                            "unknown property",
                        ))
                        .await;
                }
                return;
            }
            "GetAll" => {
                let props = all_sni_properties(view);
                let _ = conn
                    .send_message(DbusMessage::method_return(serial, call, vec![props]))
                    .await;
                return;
            }
            _ => {}
        }
    }

    if path == MENU_OBJECT_PATH && (iface == DBUSMENU_INTERFACE || iface.is_empty()) {
        match member {
            "GetLayout" => {
                let layout = build_dbusmenu_layout(view);
                let _ = conn
                    .send_message(DbusMessage::method_return(
                        serial,
                        call,
                        vec![DbusValue::Uint32(view.daemon_revision as u32), layout],
                    ))
                    .await;
                return;
            }
            "AboutToShow" => {
                let _ = conn
                    .send_message(DbusMessage::method_return(
                        serial,
                        call,
                        vec![DbusValue::Bool(false)],
                    ))
                    .await;
                return;
            }
            "Event" => {
                let id = match call.body.first() {
                    Some(DbusValue::Int32(v)) => *v,
                    _ => 0,
                };
                let event_id = call.body.get(1).and_then(DbusValue::as_str).unwrap_or("");
                if event_id == "clicked"
                    && matches!(
                        handle_menu_click(client, view, id).await,
                        crate::indicator::menu::MenuActionOutcome::Succeeded
                    )
                {
                    emit_sni_refresh(conn).await;
                }
                let _ = conn
                    .send_message(DbusMessage::method_return(serial, call, Vec::new()))
                    .await;
                return;
            }
            _ => {}
        }
    }

    if path == SNI_OBJECT_PATH
        && (iface == SNI_INTERFACE || iface.is_empty())
        && member == "Activate"
    {
        if matches!(
            handle_menu_click(
                client,
                view,
                crate::indicator::menu::item_id::TOGGLE_ENABLED,
            )
            .await,
            crate::indicator::menu::MenuActionOutcome::Succeeded
        ) {
            emit_sni_refresh(conn).await;
        }
        let _ = conn
            .send_message(DbusMessage::method_return(serial, call, Vec::new()))
            .await;
        return;
    }

    let _ = conn
        .send_message(DbusMessage::error_reply(
            serial,
            call,
            "org.freedesktop.DBus.Error.UnknownMethod",
            "unknown SNI/DBusMenu method",
        ))
        .await;
}

fn get_sni_property(view: &StatusViewState, prop: &str) -> Option<DbusValue> {
    match prop {
        "Category" => Some(DbusValue::String("SystemServices".to_string())),
        "Id" => Some(DbusValue::String("vnkey".to_string())),
        "Title" => Some(DbusValue::String(format!(
            "VNKey ({})",
            view.active_language
        ))),
        "Status" => Some(DbusValue::String(sni_status_for_state(view).to_string())),
        "IconName" => Some(DbusValue::String(icon_name_for_state(view).to_string())),
        "IconThemePath" => Some(DbusValue::String(
            if std::path::Path::new("/usr/share/icons/hicolor/scalable/apps").is_dir() {
                "/usr/share/icons/hicolor/scalable/apps".to_string()
            } else {
                String::new()
            },
        )),
        "Menu" => Some(DbusValue::ObjectPath(MENU_OBJECT_PATH.to_string())),
        "ItemIsMenu" => Some(DbusValue::Bool(false)),
        "ToolTip" => Some(DbusValue::Struct(vec![
            DbusValue::String(icon_name_for_state(view).to_string()),
            DbusValue::Array {
                elem_sig: "(iiay)".to_string(),
                items: Vec::new(),
            },
            DbusValue::String("VNKey".to_string()),
            DbusValue::String(view.tooltip_text()),
        ])),
        _ => None,
    }
}

fn all_sni_properties(view: &StatusViewState) -> DbusValue {
    let keys = [
        "Category",
        "Id",
        "Title",
        "Status",
        "IconName",
        "IconThemePath",
        "Menu",
        "ItemIsMenu",
        "ToolTip",
    ];
    let items = keys
        .into_iter()
        .filter_map(|k| {
            get_sni_property(view, k).map(|v| {
                DbusValue::DictEntry(
                    Box::new(DbusValue::String(k.to_string())),
                    Box::new(DbusValue::Variant(Box::new(v))),
                )
            })
        })
        .collect();
    DbusValue::Array {
        elem_sig: "{sv}".to_string(),
        items,
    }
}

/// Broadcasts `NewIcon` and `NewToolTip` SNI signals so tray hosts refresh immediately.
pub async fn emit_sni_refresh(conn: &DbusConnection) {
    let icon_sig = DbusMessage::signal(
        conn.next_serial(),
        SNI_OBJECT_PATH,
        SNI_INTERFACE,
        "NewIcon",
        Vec::new(),
    );
    let _ = conn.send_message(icon_sig).await;

    let tooltip_sig = DbusMessage::signal(
        conn.next_serial(),
        SNI_OBJECT_PATH,
        SNI_INTERFACE,
        "NewToolTip",
        Vec::new(),
    );
    let _ = conn.send_message(tooltip_sig).await;
}

/// Broadcasts `NewStatus` (`"Active"` or `"Passive"`) so tray hosts show or hide the icon.
pub async fn emit_sni_status(conn: &DbusConnection, status: &str) {
    let status_sig = DbusMessage::signal(
        conn.next_serial(),
        SNI_OBJECT_PATH,
        SNI_INTERFACE,
        "NewStatus",
        vec![DbusValue::String(status.to_string())],
    );
    let _ = conn.send_message(status_sig).await;
}
