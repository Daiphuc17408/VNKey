//! `com.canonical.dbusmenu` layout and action dispatch for `vnkey-status`.

use vnkey_dbus::DbusValue;

use crate::client::DaemonClient;
use crate::reconnect::resync_view;
use crate::state::StatusViewState;

/// Stable DBusMenu item IDs.
pub mod item_id {
    /// Root menu node (`0`).
    pub const ROOT: i32 = 0;
    /// Header label (`VNKey`).
    pub const HEADER: i32 = 1;
    /// Current language status label.
    pub const CURRENT_LANG: i32 = 2;
    /// Switch to Vietnamese (`VN`).
    pub const LANG_VN: i32 = 10;
    /// Switch to English (`EN`).
    pub const LANG_EN: i32 = 11;
    /// Typing Method submenu parent.
    pub const METHOD_SUBMENU: i32 = 20;
    /// Telex typing method.
    pub const METHOD_TELEX: i32 = 21;
    /// VNI typing method.
    pub const METHOD_VNI: i32 = 22;
    /// VIQR typing method.
    pub const METHOD_VIQR: i32 = 23;
    /// Toggle Enable / Disable VNKey.
    pub const TOGGLE_ENABLED: i32 = 30;
    /// Open Settings (placeholder for M4).
    pub const OPEN_SETTINGS: i32 = 40;
    /// About item.
    pub const ABOUT: i32 = 50;
}

/// Outcome of handling a DBusMenu item click.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuActionOutcome {
    /// Daemon accepted the change.
    Succeeded,
    /// Daemon rejected or failed; local state resynced from daemon.
    FailedAndResynced(String),
    /// Non-daemon UI action (e.g. Open Settings placeholder / About).
    LocalAction(&'static str),
}

/// Builds the `com.canonical.dbusmenu` `GetLayout` root node `(ia{sv}av)` from `view`.
#[must_use]
pub fn build_dbusmenu_layout(view: &StatusViewState) -> DbusValue {
    let lang_status = format!("Current Language: {}", view.active_language);
    let enable_label = if view.enabled {
        "Disable VNKey"
    } else {
        "Enable VNKey"
    };

    let method_children = vec![
        radio_item(
            item_id::METHOD_TELEX,
            "Telex",
            view.vietnamese_method == "Telex",
            view.daemon_available,
        ),
        radio_item(
            item_id::METHOD_VNI,
            "VNI",
            view.vietnamese_method == "VNI",
            view.daemon_available,
        ),
        radio_item(
            item_id::METHOD_VIQR,
            "VIQR",
            view.vietnamese_method == "VIQR",
            view.daemon_available,
        ),
    ];

    let method_submenu = DbusValue::Variant(Box::new(DbusValue::Struct(vec![
        DbusValue::Int32(item_id::METHOD_SUBMENU),
        props_dict(vec![
            ("label", DbusValue::String("Typing Method".to_string())),
            ("children-display", DbusValue::String("submenu".to_string())),
            ("enabled", DbusValue::Bool(view.daemon_available)),
        ]),
        DbusValue::Array {
            elem_sig: "v".to_string(),
            items: method_children,
        },
    ])));

    let root_children = vec![
        label_item(item_id::HEADER, "VNKey", false),
        label_item(item_id::CURRENT_LANG, &lang_status, false),
        radio_item(
            item_id::LANG_VN,
            "Vietnamese (VN)",
            view.active_language == "VN",
            view.daemon_available,
        ),
        radio_item(
            item_id::LANG_EN,
            "English (EN)",
            view.active_language == "EN",
            view.daemon_available,
        ),
        method_submenu,
        label_item(item_id::TOGGLE_ENABLED, enable_label, view.daemon_available),
        label_item(item_id::OPEN_SETTINGS, "Open Settings (M4)", true),
        label_item(item_id::ABOUT, "About VNKey", true),
    ];

    DbusValue::Struct(vec![
        DbusValue::Int32(item_id::ROOT),
        props_dict(vec![(
            "children-display",
            DbusValue::String("submenu".to_string()),
        )]),
        DbusValue::Array {
            elem_sig: "v".to_string(),
            items: root_children,
        },
    ])
}

/// Dispatches a DBusMenu click event (`id`) to `DaemonClient` without optimistic UI mutation.
///
/// If the daemon call fails, re-syncs `view` from the daemon.
pub async fn handle_menu_click(
    client: &DaemonClient,
    view: &mut StatusViewState,
    id: i32,
) -> MenuActionOutcome {
    let call_res = match id {
        item_id::LANG_VN => client.set_language("", "VN", true).await.map(|_| ()),
        item_id::LANG_EN => client.set_language("", "EN", true).await.map(|_| ()),
        item_id::METHOD_TELEX => client.set_typing_method("", "Telex").await.map(|_| ()),
        item_id::METHOD_VNI => client.set_typing_method("", "VNI").await.map(|_| ()),
        item_id::METHOD_VIQR => client.set_typing_method("", "VIQR").await.map(|_| ()),
        item_id::TOGGLE_ENABLED => client.set_enabled("", !view.enabled).await.map(|_| ()),
        item_id::OPEN_SETTINGS => {
            return MenuActionOutcome::LocalAction("open_settings_placeholder");
        }
        item_id::ABOUT => return MenuActionOutcome::LocalAction("about"),
        _ => return MenuActionOutcome::LocalAction("unknown_item"),
    };

    match call_res {
        Ok(()) => {
            // Confirm authoritative state from daemon instead of guessing.
            let _ = resync_view(client, view).await;
            MenuActionOutcome::Succeeded
        }
        Err(err) => {
            let _ = resync_view(client, view).await;
            MenuActionOutcome::FailedAndResynced(err.to_string())
        }
    }
}

fn props_dict(entries: Vec<(&str, DbusValue)>) -> DbusValue {
    DbusValue::Array {
        elem_sig: "{sv}".to_string(),
        items: entries
            .into_iter()
            .map(|(k, v)| {
                DbusValue::DictEntry(
                    Box::new(DbusValue::String(k.to_string())),
                    Box::new(DbusValue::Variant(Box::new(v))),
                )
            })
            .collect(),
    }
}

fn label_item(id: i32, label: &str, enabled: bool) -> DbusValue {
    DbusValue::Variant(Box::new(DbusValue::Struct(vec![
        DbusValue::Int32(id),
        props_dict(vec![
            ("label", DbusValue::String(label.to_string())),
            ("enabled", DbusValue::Bool(enabled)),
        ]),
        DbusValue::Array {
            elem_sig: "v".to_string(),
            items: Vec::new(),
        },
    ])))
}

fn radio_item(id: i32, label: &str, checked: bool, enabled: bool) -> DbusValue {
    DbusValue::Variant(Box::new(DbusValue::Struct(vec![
        DbusValue::Int32(id),
        props_dict(vec![
            ("label", DbusValue::String(label.to_string())),
            ("toggle-type", DbusValue::String("radio".to_string())),
            ("toggle-state", DbusValue::Int32(i32::from(checked))),
            ("enabled", DbusValue::Bool(enabled)),
        ]),
        DbusValue::Array {
            elem_sig: "v".to_string(),
            items: Vec::new(),
        },
    ])))
}
