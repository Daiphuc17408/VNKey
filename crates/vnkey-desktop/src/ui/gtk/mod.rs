//! GTK4 + Libadwaita frontend (`org.vnkey.Desktop`), compiled only when `--features gtk4-ui` is enabled.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::mpsc;

use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use vnkey_config::{
    AppProfileConfig, BackspaceMode, ColorScheme, ConfigLanguage, ConfigMethod,
    ConfigNormalization, ConfigToneStyle,
};

use crate::application::SettingsController;
use crate::model::{ConnectionState, SaveState, UiState};
use crate::ui::APP_ID;

const CUSTOM_CSS: &str = r#"
.vnkey-hero-card {
    background: linear-gradient(135deg, rgba(220, 38, 38, 0.16), rgba(245, 158, 11, 0.12), rgba(37, 99, 235, 0.14));
    border: 1px solid rgba(220, 38, 38, 0.28);
    border-radius: 16px;
    padding: 18px 20px;
    transition: all 220ms ease;
}
.vnkey-hero-card:hover {
    border-color: rgba(220, 38, 38, 0.50);
    background: linear-gradient(135deg, rgba(220, 38, 38, 0.22), rgba(245, 158, 11, 0.16), rgba(37, 99, 235, 0.18));
}
.vnkey-badge {
    border-radius: 999px;
    padding: 4px 12px;
    font-weight: 700;
    font-size: 0.85em;
    transition: all 180ms ease;
}
.vnkey-badge-ok {
    background-color: rgba(22, 163, 74, 0.18);
    color: #22c55e;
    border: 1px solid rgba(34, 197, 94, 0.35);
}
.vnkey-badge-warn {
    background-color: rgba(245, 158, 11, 0.18);
    color: #f59e0b;
    border: 1px solid rgba(245, 158, 11, 0.35);
}
.vnkey-badge-err {
    background-color: rgba(239, 68, 68, 0.18);
    color: #ef4444;
    border: 1px solid rgba(239, 68, 68, 0.35);
}
.vnkey-kbd {
    background-color: alpha(currentColor, 0.08);
    border: 1px solid alpha(currentColor, 0.18);
    border-radius: 6px;
    padding: 3px 9px;
    font-family: monospace;
    font-weight: 600;
    font-size: 0.88em;
}
.vnkey-conflict-bar {
    background-color: rgba(239, 68, 68, 0.14);
    border-bottom: 1px solid rgba(239, 68, 68, 0.35);
    padding: 10px 16px;
}
"#;

fn parse_custom_rule_chars(input: &str) -> Vec<char> {
    input
        .chars()
        .filter(|c| !c.is_whitespace() && *c != ',')
        .collect()
}

fn format_custom_rule_chars(chars: &[char]) -> String {
    chars
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

fn apply_custom_rule_field(
    rules: &mut vnkey_config::CustomTypingRulesConfig,
    key: &str,
    val: &str,
) {
    let chars = parse_custom_rule_chars(val);
    match key {
        "acute" => rules.acute_keys = chars,
        "grave" => rules.grave_keys = chars,
        "hook" => rules.hook_keys = chars,
        "tilde" => rules.tilde_keys = chars,
        "dot" => rules.dot_keys = chars,
        _ => {}
    }
}

fn discover_installed_apps() -> Vec<String> {
    let mut apps = std::collections::BTreeSet::new();
    for base in [
        "code",
        "firefox",
        "google-chrome",
        "gnome-terminal",
        "kitty",
        "alacritty",
        "obsidian",
        "discord",
        "telegram",
    ] {
        apps.insert(base.to_string());
    }
    let mut dirs = vec![std::path::PathBuf::from("/usr/share/applications")];
    if let Ok(home) = std::env::var("HOME") {
        dirs.push(std::path::PathBuf::from(home).join(".local/share/applications"));
    }
    for dir in dirs {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) == Some("desktop")
                    && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
                {
                    let clean = stem.rsplit('.').next().unwrap_or(stem).to_ascii_lowercase();
                    if !clean.is_empty() && clean.len() <= 32 {
                        apps.insert(clean);
                    }
                }
            }
        }
    }
    apps.into_iter().collect()
}

enum ControllerCommand {
    Connect,
    Reload,
    Save,
    OverwriteConflict,
    Discard,
    SetEnabled(bool),
    SetLanguage(ConfigLanguage),
    SetMethod(ConfigMethod),
    SetRestorePrevious(bool),
    SetNormalization(ConfigNormalization),
    SetBackspaceMode(BackspaceMode),
    SetAutoRestoreMethod(bool),
    SetColorScheme(ColorScheme),
    SetShowStatusIcon(bool),
    SetShowLangIndicator(bool),
    SetToneStyle(ConfigToneStyle),
    SetEnglishAutoRestore(bool),
    SetShortcut(&'static str, String),
    SetCustomRule(&'static str, String),
    ImportToml(String),
    UpsertProfile(String, ConfigLanguage),
    RemoveProfile(String),
    UpsertMacro(String, String),
    RemoveMacro(String),
}

fn language_to_index(lang: ConfigLanguage) -> u32 {
    match lang {
        ConfigLanguage::Vi => 0,
        ConfigLanguage::En => 1,
        ConfigLanguage::Ja => 2,
        ConfigLanguage::Ko => 3,
        ConfigLanguage::Zh => 4,
    }
}

fn index_to_language(idx: u32) -> ConfigLanguage {
    match idx {
        0 => ConfigLanguage::Vi,
        1 => ConfigLanguage::En,
        2 => ConfigLanguage::Ja,
        3 => ConfigLanguage::Ko,
        _ => ConfigLanguage::Zh,
    }
}

fn method_to_index(method: ConfigMethod) -> u32 {
    match method {
        ConfigMethod::Telex => 0,
        ConfigMethod::Vni => 1,
        ConfigMethod::Viqr => 2,
        ConfigMethod::Custom => 3,
    }
}

fn index_to_method(idx: u32) -> ConfigMethod {
    match idx {
        0 => ConfigMethod::Telex,
        1 => ConfigMethod::Vni,
        2 => ConfigMethod::Viqr,
        _ => ConfigMethod::Custom,
    }
}

fn scheme_to_index(scheme: ColorScheme) -> u32 {
    match scheme {
        ColorScheme::Auto => 0,
        ColorScheme::Light => 1,
        ColorScheme::Dark => 2,
    }
}

fn index_to_scheme(idx: u32) -> ColorScheme {
    match idx {
        0 => ColorScheme::Auto,
        1 => ColorScheme::Light,
        _ => ColorScheme::Dark,
    }
}

fn apply_adw_color_scheme(scheme: ColorScheme) {
    let adw_scheme = match scheme {
        ColorScheme::Auto => adw::ColorScheme::Default,
        ColorScheme::Light => adw::ColorScheme::ForceLight,
        ColorScheme::Dark => adw::ColorScheme::ForceDark,
    };
    adw::StyleManager::default().set_color_scheme(adw_scheme);
}

fn set_badge_style(label: &gtk4::Label, text: &str, style_class: &str) {
    label.set_text(text);
    label.remove_css_class("vnkey-badge-ok");
    label.remove_css_class("vnkey-badge-warn");
    label.remove_css_class("vnkey-badge-err");
    label.add_css_class(style_class);
}

fn make_diag_row(
    title: &str,
    subtitle: &str,
    badge_text: &str,
    style_class: &str,
) -> (adw::ActionRow, gtk4::Label) {
    let row = adw::ActionRow::builder()
        .title(title)
        .subtitle(subtitle)
        .build();
    let badge = gtk4::Label::new(Some(badge_text));
    badge.add_css_class("vnkey-badge");
    badge.add_css_class(style_class);
    badge.set_valign(gtk4::Align::Center);
    row.add_suffix(&badge);
    (row, badge)
}

struct HostDiagnostics {
    addon_path: Option<&'static str>,
    has_im_conf: bool,
    fcitx5_running: bool,
    session_type: String,
    desktop: String,
    gtk_im: String,
    qt_im: String,
    xmodifiers: String,
}

impl HostDiagnostics {
    fn collect() -> Self {
        const ADDON_CANDIDATES: &[&str] = &[
            "/usr/lib/x86_64-linux-gnu/fcitx5/fcitx5-vnkey.so",
            "/usr/lib/aarch64-linux-gnu/fcitx5/fcitx5-vnkey.so",
            "/usr/lib/fcitx5/fcitx5-vnkey.so",
            "/usr/local/lib/fcitx5/fcitx5-vnkey.so",
        ];
        let addon_path = ADDON_CANDIDATES
            .iter()
            .copied()
            .find(|p| std::path::Path::new(p).exists());
        let has_im_conf = std::path::Path::new("/usr/share/fcitx5/inputmethod/vnkey.conf").exists()
            || std::path::Path::new("/usr/local/share/fcitx5/inputmethod/vnkey.conf").exists();
        let fcitx5_running = std::process::Command::new("pgrep")
            .args(["-x", "fcitx5"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        let env_or = |k: &str| std::env::var(k).unwrap_or_else(|_| "chưa đặt".to_string());
        Self {
            addon_path,
            has_im_conf,
            fcitx5_running,
            session_type: env_or("XDG_SESSION_TYPE"),
            desktop: env_or("XDG_CURRENT_DESKTOP"),
            gtk_im: env_or("GTK_IM_MODULE"),
            qt_im: env_or("QT_IM_MODULE"),
            xmodifiers: env_or("XMODIFIERS"),
        }
    }

    fn format_report(&self, conn_summary: &str) -> String {
        format!(
            "VNKey Diagnostics\n- Daemon: {conn_summary}\n- Addon .so: {}\n- vnkey.conf: {}\n- fcitx5 running: {}\n- Session: {} ({})\n- GTK_IM_MODULE={}\n- QT_IM_MODULE={}\n- XMODIFIERS={}",
            self.addon_path.unwrap_or("missing"),
            if self.has_im_conf {
                "present"
            } else {
                "missing"
            },
            self.fcitx5_running,
            self.session_type,
            self.desktop,
            self.gtk_im,
            self.qt_im,
            self.xmodifiers,
        )
    }
}

fn make_shortcut_row(title: &str, subtitle: &str, kbd: &str) -> (adw::ActionRow, gtk4::Entry) {
    let row = adw::ActionRow::builder()
        .title(title)
        .subtitle(subtitle)
        .build();
    let entry = gtk4::Entry::builder()
        .text(kbd)
        .width_chars(18)
        .valign(gtk4::Align::Center)
        .build();
    entry.add_css_class("vnkey-kbd");
    row.add_suffix(&entry);
    (row, entry)
}

/// Runs the GTK4 + Libadwaita desktop settings application on the GTK main thread.
#[must_use]
pub fn run() -> i32 {
    let app = adw::Application::builder().application_id(APP_ID).build();

    app.connect_activate(|app| {
        if let Some(display) = gtk4::gdk::Display::default() {
            let provider = gtk4::CssProvider::new();
            provider.load_from_data(CUSTOM_CSS);
            gtk4::style_context_add_provider_for_display(
                &display,
                &provider,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }

        let (cmd_tx, mut cmd_rx) = tokio::sync::mpsc::unbounded_channel::<ControllerCommand>();
        let (ui_tx, ui_rx) = mpsc::channel::<UiState>();

        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .expect("tokio runtime");
            rt.block_on(async move {
                let mut controller = SettingsController::new(None);
                let mut dbus_rx = controller.connect_and_sync().await.ok();
                let _ = ui_tx.send(controller.ui_state().clone());

                loop {
                    let mut had_activity = false;

                    while let Ok(cmd) = cmd_rx.try_recv() {
                        had_activity = true;
                        match cmd {
                            ControllerCommand::Connect => {
                                dbus_rx = controller.reconnect().await.ok();
                            }
                            ControllerCommand::Reload => {
                                let _ = controller.reload_from_daemon().await;
                            }
                            ControllerCommand::Save => {
                                let _ = controller.save().await;
                            }
                            ControllerCommand::OverwriteConflict => {
                                let _ = controller.resolve_conflict_overwrite().await;
                            }
                            ControllerCommand::Discard => {
                                controller.discard_draft();
                            }
                            ControllerCommand::SetEnabled(v) => {
                                controller.edit_draft(|m| m.set_enabled(v));
                            }
                            ControllerCommand::SetLanguage(lang) => {
                                controller.edit_draft(|m| m.set_default_language(lang));
                            }
                            ControllerCommand::SetMethod(method) => {
                                controller.edit_draft(|m| m.set_default_method(method));
                            }
                            ControllerCommand::SetRestorePrevious(v) => {
                                controller.edit_draft(|m| m.set_restore_previous_state(v));
                            }
                            ControllerCommand::SetNormalization(norm) => {
                                controller.edit_draft(|m| {
                                    m.update_draft(|c| c.typing.normalization = norm)
                                });
                            }
                            ControllerCommand::SetBackspaceMode(mode) => {
                                controller.edit_draft(|m| {
                                    m.update_draft(|c| c.typing.backspace_mode = mode)
                                });
                            }
                            ControllerCommand::SetAutoRestoreMethod(v) => {
                                controller.edit_draft(|m| {
                                    m.update_draft(|c| c.typing.auto_restore_method = v)
                                });
                            }
                            ControllerCommand::SetColorScheme(scheme) => {
                                controller.edit_draft(|m| {
                                    m.update_draft(|c| c.appearance.color_scheme = scheme)
                                });
                            }
                            ControllerCommand::SetShowStatusIcon(v) => {
                                controller.edit_draft(|m| {
                                    m.update_draft(|c| c.appearance.show_status_icon = v)
                                });
                            }
                            ControllerCommand::SetShowLangIndicator(v) => {
                                controller.edit_draft(|m| {
                                    m.update_draft(|c| c.appearance.show_language_indicator = v)
                                });
                            }
                            ControllerCommand::UpsertMacro(trigger, expansion) => {
                                controller.edit_draft(|m| m.upsert_macro(trigger, expansion));
                            }
                            ControllerCommand::SetToneStyle(style) => {
                                controller.edit_draft(|m| m.set_tone_style(style));
                            }
                            ControllerCommand::SetEnglishAutoRestore(v) => {
                                controller.edit_draft(|m| m.set_english_auto_restore(v));
                            }
                            ControllerCommand::SetShortcut(key, val) => {
                                controller.edit_draft(|m| m.set_shortcut_by_key(key, Some(val)));
                            }
                            ControllerCommand::SetCustomRule(key, val) => {
                                controller.edit_draft(|m| {
                                    let mut rules = m.draft().custom_rules.clone();
                                    apply_custom_rule_field(&mut rules, key, &val);
                                    m.set_custom_rules(rules);
                                });
                            }
                            ControllerCommand::UpsertProfile(app_id, lang) => {
                                controller.edit_draft(|m| {
                                    m.upsert_profile(
                                        app_id,
                                        AppProfileConfig {
                                            language: lang,
                                            method: None,
                                        },
                                    );
                                });
                            }
                            ControllerCommand::RemoveProfile(app_id) => {
                                controller.edit_draft(|m| m.remove_profile(&app_id));
                            }
                            ControllerCommand::RemoveMacro(trigger) => {
                                controller.edit_draft(|m| m.remove_macro(&trigger));
                            }
                            ControllerCommand::ImportToml(toml_str) => {
                                controller.edit_draft(|m| {
                                    let _ = m.import_toml(&toml_str);
                                });
                            }
                        }
                    }

                    if had_activity {
                        let _ = ui_tx.send(controller.ui_state().clone());
                    }

                    if let Some(rx) = dbus_rx.as_mut() {
                        match tokio::time::timeout(std::time::Duration::from_millis(15), rx.recv())
                            .await
                        {
                            Ok(Ok(msg)) => {
                                if let Some(new_rx) =
                                    controller.handle_dbus_message_with_rx(&msg).await
                                {
                                    dbus_rx = Some(new_rx);
                                }
                                let _ = ui_tx.send(controller.ui_state().clone());
                            }
                            Ok(Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => {
                                let _ = controller.reload_from_daemon().await;
                                let _ = ui_tx.send(controller.ui_state().clone());
                            }
                            Ok(Err(tokio::sync::broadcast::error::RecvError::Closed)) => {
                                dbus_rx = controller.reconnect().await.ok();
                                let _ = ui_tx.send(controller.ui_state().clone());
                            }
                            Err(_) => {}
                        }
                    } else {
                        match tokio::time::timeout(
                            std::time::Duration::from_millis(15),
                            cmd_rx.recv(),
                        )
                        .await
                        {
                            Ok(Some(cmd)) => {
                                match cmd {
                                    ControllerCommand::Connect => {
                                        dbus_rx = controller.reconnect().await.ok();
                                    }
                                    ControllerCommand::Reload => {
                                        let _ = controller.reload_from_daemon().await;
                                    }
                                    ControllerCommand::Save => {
                                        let _ = controller.save().await;
                                    }
                                    ControllerCommand::OverwriteConflict => {
                                        let _ = controller.resolve_conflict_overwrite().await;
                                    }
                                    ControllerCommand::Discard => {
                                        controller.discard_draft();
                                    }
                                    ControllerCommand::SetEnabled(v) => {
                                        controller.edit_draft(|m| m.set_enabled(v));
                                    }
                                    ControllerCommand::SetLanguage(lang) => {
                                        controller.edit_draft(|m| m.set_default_language(lang));
                                    }
                                    ControllerCommand::SetMethod(method) => {
                                        controller.edit_draft(|m| m.set_default_method(method));
                                    }
                                    ControllerCommand::SetRestorePrevious(v) => {
                                        controller
                                            .edit_draft(|m| m.set_restore_previous_state(v));
                                    }
                                    ControllerCommand::SetNormalization(norm) => {
                                        controller.edit_draft(|m| {
                                            m.update_draft(|c| c.typing.normalization = norm)
                                        });
                                    }
                                    ControllerCommand::SetBackspaceMode(mode) => {
                                        controller.edit_draft(|m| {
                                            m.update_draft(|c| c.typing.backspace_mode = mode)
                                        });
                                    }
                                    ControllerCommand::SetAutoRestoreMethod(v) => {
                                        controller.edit_draft(|m| {
                                            m.update_draft(|c| c.typing.auto_restore_method = v)
                                        });
                                    }
                                    ControllerCommand::SetColorScheme(scheme) => {
                                        controller.edit_draft(|m| {
                                            m.update_draft(|c| c.appearance.color_scheme = scheme)
                                        });
                                    }
                                    ControllerCommand::SetShowStatusIcon(v) => {
                                        controller.edit_draft(|m| {
                                            m.update_draft(|c| c.appearance.show_status_icon = v)
                                        });
                                    }
                                    ControllerCommand::SetShowLangIndicator(v) => {
                                        controller.edit_draft(|m| {
                                            m.update_draft(|c| {
                                                c.appearance.show_language_indicator = v
                                            })
                                        });
                                    }
                                    ControllerCommand::UpsertMacro(trigger, expansion) => {
                                        controller
                                            .edit_draft(|m| m.upsert_macro(trigger, expansion));
                                    }
                                    ControllerCommand::SetToneStyle(style) => {
                                        controller.edit_draft(|m| m.set_tone_style(style));
                                    }
                                    ControllerCommand::SetEnglishAutoRestore(v) => {
                                        controller.edit_draft(|m| m.set_english_auto_restore(v));
                                    }
                                    ControllerCommand::SetShortcut(key, val) => {
                                        controller
                                            .edit_draft(|m| m.set_shortcut_by_key(key, Some(val)));
                                    }
                                    ControllerCommand::SetCustomRule(key, val) => {
                                        controller.edit_draft(|m| {
                                            let mut rules = m.draft().custom_rules.clone();
                                            apply_custom_rule_field(&mut rules, key, &val);
                                            m.set_custom_rules(rules);
                                        });
                                    }
                                    ControllerCommand::UpsertProfile(app_id, lang) => {
                                        controller.edit_draft(|m| {
                                            m.upsert_profile(
                                                app_id,
                                                AppProfileConfig {
                                                    language: lang,
                                                    method: None,
                                                },
                                            );
                                        });
                                    }
                                    ControllerCommand::RemoveProfile(app_id) => {
                                        controller.edit_draft(|m| m.remove_profile(&app_id));
                                    }
                                    ControllerCommand::RemoveMacro(trigger) => {
                                        controller.edit_draft(|m| m.remove_macro(&trigger));
                                    }
                                    ControllerCommand::ImportToml(toml_str) => {
                                        controller.edit_draft(|m| {
                                            let _ = m.import_toml(&toml_str);
                                        });
                                    }
                                }
                                let _ = ui_tx.send(controller.ui_state().clone());
                            }
                            Ok(None) => break,
                            Err(_) => {}
                        }
                    }

                    if cmd_rx.is_closed() {
                        break;
                    }
                }
            });
        });

        // ===== TAB 1: TỔNG QUAN & CHUNG =====
        let general_page = adw::PreferencesPage::new();

        // Hero Banner
        let hero_group = adw::PreferencesGroup::new();
        let hero_box = gtk4::Box::new(gtk4::Orientation::Horizontal, 16);
        hero_box.add_css_class("vnkey-hero-card");

        let hero_icon = gtk4::Image::from_icon_name("vnkey");
        hero_icon.set_pixel_size(52);
        hero_box.append(&hero_icon);

        let hero_text_box = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
        hero_text_box.set_valign(gtk4::Align::Center);
        let hero_title = gtk4::Label::new(Some("VNKey — Bộ gõ Tiếng Việt & Đa ngôn ngữ"));
        hero_title.set_halign(gtk4::Align::Start);
        hero_title.add_css_class("title-2");
        let hero_sub = gtk4::Label::new(Some(
            "Chạy trên nền tảng Rust + Fcitx5 (hỗ trợ Wayland & X11)",
        ));
        hero_sub.set_halign(gtk4::Align::Start);
        hero_sub.add_css_class("dim-label");
        hero_text_box.append(&hero_title);
        hero_text_box.append(&hero_sub);
        hero_box.append(&hero_text_box);
        hero_group.add(&hero_box);
        general_page.add(&hero_group);

        // Daemon status
        let status_group = adw::PreferencesGroup::builder()
            .title("Trạng thái hệ thống")
            .build();

        let connection_row = adw::ActionRow::builder()
            .title("Kết nối Daemon (org.vnkey.Daemon1)")
            .subtitle("Đang kiểm tra kết nối D-Bus...")
            .build();
        let conn_badge = gtk4::Label::new(Some("Đang kết nối"));
        conn_badge.add_css_class("vnkey-badge");
        conn_badge.add_css_class("vnkey-badge-warn");
        conn_badge.set_valign(gtk4::Align::Center);
        connection_row.add_suffix(&conn_badge);

        let save_row = adw::ActionRow::builder()
            .title("Trạng thái cấu hình")
            .subtitle("Đồng bộ với ~/.config/vnkey/config.toml")
            .build();
        let save_badge = gtk4::Label::new(Some("Sạch"));
        save_badge.add_css_class("vnkey-badge");
        save_badge.add_css_class("vnkey-badge-ok");
        save_badge.set_valign(gtk4::Align::Center);
        save_row.add_suffix(&save_badge);

        status_group.add(&connection_row);
        status_group.add(&save_row);
        general_page.add(&status_group);

        // General settings
        let general_group = adw::PreferencesGroup::builder()
            .title("Cài đặt chung")
            .description("Thiết lập bộ gõ mặc định khi khởi động")
            .build();

        let enabled_row = adw::SwitchRow::builder()
            .title("Bật bộ gõ VNKey")
            .subtitle("Kích hoạt xử lý dấu Tiếng Việt và đa ngôn ngữ")
            .build();

        let lang_model = gtk4::StringList::new(&[
            "Tiếng Việt (vi)",
            "Tiếng Anh (en)",
            "Tiếng Nhật (ja)",
            "Tiếng Hàn (ko)",
            "Tiếng Trung (zh)",
        ]);
        let language_row = adw::ComboRow::builder()
            .title("Ngôn ngữ mặc định")
            .model(&lang_model)
            .build();

        let method_model = gtk4::StringList::new(&["Telex", "VNI", "VIQR", "Tùy chỉnh (Custom)"]);
        let method_row = adw::ComboRow::builder()
            .title("Kiểu gõ Tiếng Việt")
            .subtitle("Chọn Telex, VNI hoặc VIQR")
            .model(&method_model)
            .build();

        let restore_row = adw::SwitchRow::builder()
            .title("Khôi phục trạng thái trước đó")
            .subtitle("Ghi nhớ ngôn ngữ đang dùng sau khi khởi động lại")
            .build();

        general_group.add(&enabled_row);
        general_group.add(&language_row);
        general_group.add(&method_row);
        general_group.add(&restore_row);
        general_page.add(&general_group);

        let backup_group = adw::PreferencesGroup::builder()
            .title("Sao lưu &amp; Khôi phục cấu hình")
            .description("Sao chép hoặc dán trực tiếp nội dung config.toml qua Clipboard")
            .build();
        let backup_row = adw::ActionRow::builder()
            .title("Nhập / Xuất cấu hình (TOML)")
            .subtitle("Xuất bản nháp hiện tại hoặc nhập cấu hình từ Clipboard")
            .build();
        let backup_btn_box = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
        backup_btn_box.set_valign(gtk4::Align::Center);
        let export_toml_btn = gtk4::Button::with_label("Sao chép TOML");
        let import_toml_btn = gtk4::Button::with_label("Dán nhập TOML");
        backup_btn_box.append(&export_toml_btn);
        backup_btn_box.append(&import_toml_btn);
        backup_row.add_suffix(&backup_btn_box);
        backup_group.add(&backup_row);
        general_page.add(&backup_group);

        // ===== TAB 2: KIỂU GÕ & GIAO DIỆN =====
        let typing_page = adw::PreferencesPage::new();

        let typing_group = adw::PreferencesGroup::builder()
            .title("Xử lý chữ &amp; Unicode")
            .description("Tinh chỉnh chuẩn mã hóa và phím xóa")
            .build();

        let norm_model = gtk4::StringList::new(&["NFC — Dựng sẵn (Khuyên dùng)", "NFD — Tổ hợp"]);
        let norm_row = adw::ComboRow::builder()
            .title("Chuẩn Unicode")
            .model(&norm_model)
            .build();

        let bs_model =
            gtk4::StringList::new(&["Theo cụm chữ (Grapheme)", "Theo ký tự đơn (Scalar)"]);
        let backspace_row = adw::ComboRow::builder()
            .title("Chế độ phím Backspace")
            .model(&bs_model)
            .build();

        let auto_restore_method_row = adw::SwitchRow::builder()
            .title("Tự động giữ kiểu gõ")
            .subtitle("Giữ nguyên Telex/VNI/VIQR khi chuyển qua lại giữa các ngôn ngữ")
            .build();

        let tone_style_model = gtk4::StringList::new(&[
            "Kiểu mới (hoà, khoẻ, thuỷ)",
            "Kiểu cũ (hòa, khỏe, thủy)",
        ]);
        let tone_style_row = adw::ComboRow::builder()
            .title("Kiểu đặt dấu thanh")
            .subtitle("Quy tắc đặt dấu cho vần oa, oe, uy")
            .model(&tone_style_model)
            .build();

        let english_restore_row = adw::SwitchRow::builder()
            .title("Tự khôi phục từ tiếng Anh")
            .subtitle("Giữ nguyên từ tiếng Anh (software, word, fix...) khi đang gõ tiếng Việt")
            .build();

        typing_group.add(&norm_row);
        typing_group.add(&tone_style_row);
        typing_group.add(&backspace_row);
        typing_group.add(&auto_restore_method_row);
        typing_group.add(&english_restore_row);
        typing_page.add(&typing_group);

        let syncing = Rc::new(Cell::new(false));
        let custom_rules_group = adw::PreferencesGroup::builder()
            .title("Quy tắc gõ tùy chỉnh (Custom)")
            .description("Phím bỏ dấu khi chọn kiểu gõ Custom (cách nhau bởi dấu phẩy)")
            .build();
        let make_rule_entry = |title: &str, key: &'static str| -> (adw::ActionRow, gtk4::Entry) {
            let row = adw::ActionRow::builder().title(title).build();
            let entry = gtk4::Entry::builder()
                .width_chars(10)
                .valign(gtk4::Align::Center)
                .placeholder_text("VD: s, 1")
                .build();
            let tx = cmd_tx.clone();
            let sync_flag = syncing.clone();
            entry.connect_changed(move |e| {
                if !sync_flag.get() {
                    let _ = tx.send(ControllerCommand::SetCustomRule(key, e.text().to_string()));
                }
            });
            row.add_suffix(&entry);
            custom_rules_group.add(&row);
            (row, entry)
        };
        let (_cr_acute_row, cr_acute_entry) = make_rule_entry("Phím dấu Sắc", "acute");
        let (_cr_grave_row, cr_grave_entry) = make_rule_entry("Phím dấu Huyền", "grave");
        let (_cr_hook_row, cr_hook_entry) = make_rule_entry("Phím dấu Hỏi", "hook");
        let (_cr_tilde_row, cr_tilde_entry) = make_rule_entry("Phím dấu Ngã", "tilde");
        let (_cr_dot_row, cr_dot_entry) = make_rule_entry("Phím dấu Nặng", "dot");
        typing_page.add(&custom_rules_group);

        let appearance_group = adw::PreferencesGroup::builder()
            .title("Giao diện &amp; Thanh trạng thái")
            .description("Tùy biến chủ đề màu sắc và biểu tượng khay hệ thống")
            .build();

        let scheme_model = gtk4::StringList::new(&["Theo hệ thống", "Sáng (Light)", "Tối (Dark)"]);
        let scheme_row = adw::ComboRow::builder()
            .title("Chủ đề màu sắc")
            .subtitle("Đổi giao diện Sáng / Tối trực tiếp")
            .model(&scheme_model)
            .build();

        let tray_icon_row = adw::SwitchRow::builder()
            .title("Hiện biểu tượng khay hệ thống")
            .subtitle("Bật hoặc ẩn biểu tượng VNKey trên thanh top bar (nhấn Lưu để áp dụng)")
            .build();

        let lang_badge_row = adw::SwitchRow::builder()
            .title("Hiện nhãn ngôn ngữ (VN / EN)")
            .subtitle("Hiển thị mã ngôn ngữ đang gõ trên biểu tượng khay")
            .build();

        appearance_group.add(&scheme_row);
        appearance_group.add(&tray_icon_row);
        appearance_group.add(&lang_badge_row);
        typing_page.add(&appearance_group);

        let clipboard_group = adw::PreferencesGroup::builder()
            .title("Tiện ích Clipboard (Unicode)")
            .description("Chuyển đổi nhanh văn bản đang sao chép giữa chuẩn NFC và NFD")
            .build();
        let clipboard_row = adw::ActionRow::builder()
            .title("Chuyển mã văn bản trong Clipboard")
            .subtitle("Dùng khi văn bản bị lỗi dấu tổ hợp từ macOS hoặc PDF")
            .build();
        let clip_btn_box = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
        clip_btn_box.set_valign(gtk4::Align::Center);
        let clip_nfc_btn = gtk4::Button::with_label("Chuyển → NFC");
        clip_nfc_btn.add_css_class("suggested-action");
        let clip_nfd_btn = gtk4::Button::with_label("Chuyển → NFD");
        clip_btn_box.append(&clip_nfc_btn);
        clip_btn_box.append(&clip_nfd_btn);
        clipboard_row.add_suffix(&clip_btn_box);
        clipboard_group.add(&clipboard_row);
        typing_page.add(&clipboard_group);

        let macro_group = adw::PreferencesGroup::builder()
            .title("Gõ tắt (Macro)")
            .description("Tự động bung từ viết tắt khi nhấn Space, Enter hoặc Tab")
            .build();
        let macro_input_box = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        macro_input_box.set_margin_bottom(8);
        let macro_trigger_entry = gtk4::Entry::builder()
            .placeholder_text("Từ viết tắt (vd: k)")
            .hexpand(false)
            .width_chars(14)
            .build();
        let macro_expansion_entry = gtk4::Entry::builder()
            .placeholder_text("Nội dung thay thế (vd: không)")
            .hexpand(true)
            .build();
        let macro_add_btn = gtk4::Button::with_label("Thêm");
        macro_add_btn.add_css_class("suggested-action");
        macro_input_box.append(&macro_trigger_entry);
        macro_input_box.append(&macro_expansion_entry);
        macro_input_box.append(&macro_add_btn);
        macro_group.add(&macro_input_box);

        let macro_list_box = gtk4::ListBox::new();
        macro_list_box.add_css_class("boxed-list");
        macro_list_box.set_selection_mode(gtk4::SelectionMode::None);
        macro_group.add(&macro_list_box);
        typing_page.add(&macro_group);

        // ===== TAB 3: PHÍM TẮT =====
        let shortcuts_page = adw::PreferencesPage::new();
        let shortcuts_group = adw::PreferencesGroup::builder()
            .title("Phím tắt điều khiển nhanh")
            .description("Các tổ hợp phím hiện đang cấu hình trong config.toml")
            .build();

        let (row_sw_lang, lbl_sw_lang) = make_shortcut_row(
            "Chuyển nhanh Việt / Anh",
            "Bật tắt chế độ gõ Tiếng Việt",
            "Ctrl+Space",
        );
        let (row_next_lang, lbl_next_lang) = make_shortcut_row(
            "Chuyển ngôn ngữ kế tiếp",
            "Xoay vòng qua các ngôn ngữ đã bật",
            "Alt+Shift",
        );
        let (row_sw_method, lbl_sw_method) = make_shortcut_row(
            "Đổi kiểu gõ Tiếng Việt",
            "Chuyển nhanh Telex / VNI / VIQR",
            "Super+Shift+V",
        );
        let (row_undo, lbl_undo) = make_shortcut_row(
            "Hoàn tác bỏ dấu",
            "Khôi phục lại phím gốc vừa gõ",
            "Ctrl+Shift+Z",
        );

        shortcuts_group.set_description(Some(
            "Chỉnh sửa tổ hợp phím trực tiếp (vd: Ctrl+Space, Super+Shift+V) rồi nhấn Lưu",
        ));
        shortcuts_group.add(&row_sw_lang);
        shortcuts_group.add(&row_next_lang);
        shortcuts_group.add(&row_sw_method);
        shortcuts_group.add(&row_undo);
        shortcuts_page.add(&shortcuts_group);

        let profiles_group = adw::PreferencesGroup::builder()
            .title("Hồ sơ theo ứng dụng (App Profiles)")
            .description("Tự động chọn Tiếng Anh hoặc Tiếng Việt theo từng ứng dụng")
            .build();
        let installed_apps = discover_installed_apps();
        let mut quick_labels = vec!["Chọn nhanh ứng dụng đã cài...".to_string()];
        quick_labels.extend(installed_apps.iter().cloned());
        let quick_refs: Vec<&str> = quick_labels.iter().map(String::as_str).collect();
        let prof_quick_model = gtk4::StringList::new(&quick_refs);
        let prof_quick_drop = gtk4::DropDown::builder()
            .model(&prof_quick_model)
            .selected(0)
            .margin_bottom(8)
            .build();
        profiles_group.add(&prof_quick_drop);

        let prof_input_box = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        prof_input_box.set_margin_bottom(8);
        let prof_app_entry = gtk4::Entry::builder()
            .placeholder_text("Tên ứng dụng (vd: code, kitty, firefox)")
            .hexpand(true)
            .build();
        let prof_lang_model = gtk4::StringList::new(&["Tiếng Anh (EN)", "Tiếng Việt (VN)"]);
        let prof_lang_drop = gtk4::DropDown::builder()
            .model(&prof_lang_model)
            .selected(0)
            .build();
        let prof_add_btn = gtk4::Button::with_label("Thêm");
        prof_add_btn.add_css_class("suggested-action");
        prof_input_box.append(&prof_app_entry);
        prof_input_box.append(&prof_lang_drop);
        prof_input_box.append(&prof_add_btn);
        profiles_group.add(&prof_input_box);

        let prof_list_box = gtk4::ListBox::new();
        prof_list_box.add_css_class("boxed-list");
        prof_list_box.set_selection_mode(gtk4::SelectionMode::None);
        profiles_group.add(&prof_list_box);
        shortcuts_page.add(&profiles_group);

        // ===== TAB 4: CHẨN ĐOÁN HỆ THỐNG =====
        let diag_page = adw::PreferencesPage::new();
        let diag_group = adw::PreferencesGroup::builder()
            .title("Chẩn đoán hệ thống")
            .description("Kiểm tra nhanh trạng thái daemon, Fcitx5 và biến môi trường desktop")
            .build();

        let (diag_daemon_row, diag_daemon_badge) = make_diag_row(
            "VNKey Daemon (org.vnkey.Daemon1)",
            "Đang kiểm tra kết nối D-Bus...",
            "Đang kiểm tra",
            "vnkey-badge-warn",
        );
        let (diag_addon_row, diag_addon_badge) = make_diag_row(
            "Plugin Fcitx5 (fcitx5-vnkey.so)",
            "Đang quét thư mục hệ thống...",
            "Đang kiểm tra",
            "vnkey-badge-warn",
        );
        let (diag_fcitx_row, diag_fcitx_badge) = make_diag_row(
            "Tiến trình Fcitx5",
            "Đang kiểm tra tiến trình bộ gõ...",
            "Đang kiểm tra",
            "vnkey-badge-warn",
        );
        let (diag_session_row, diag_session_badge) = make_diag_row(
            "Phiên đồ họa (Wayland / X11)",
            "Đang đọc XDG_SESSION_TYPE...",
            "...",
            "vnkey-badge-warn",
        );
        let (diag_env_row, diag_env_badge) = make_diag_row(
            "Biến môi trường bộ gõ (IM_MODULE)",
            "Đang đọc GTK_IM_MODULE / QT_IM_MODULE / XMODIFIERS...",
            "...",
            "vnkey-badge-warn",
        );

        diag_group.add(&diag_daemon_row);
        diag_group.add(&diag_addon_row);
        diag_group.add(&diag_fcitx_row);
        diag_group.add(&diag_session_row);
        diag_group.add(&diag_env_row);

        let diag_actions_box = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
        diag_actions_box.set_margin_top(8);
        let diag_refresh_btn = gtk4::Button::with_label("Kiểm tra lại");
        diag_refresh_btn.set_icon_name("view-refresh-symbolic");
        let diag_copy_btn = gtk4::Button::with_label("Sao chép báo cáo");
        diag_copy_btn.add_css_class("suggested-action");
        diag_actions_box.append(&diag_refresh_btn);
        diag_actions_box.append(&diag_copy_btn);

        let diag_actions_group = adw::PreferencesGroup::new();
        diag_actions_group.add(&diag_actions_box);

        diag_page.add(&diag_group);
        diag_page.add(&diag_actions_group);

        let last_conn_summary = Rc::new(std::cell::RefCell::new(String::from("Đang kiểm tra")));
        let apply_host_diag: Rc<dyn Fn()> = {
            let diag_addon_row = diag_addon_row.clone();
            let diag_addon_badge = diag_addon_badge.clone();
            let diag_fcitx_row = diag_fcitx_row.clone();
            let diag_fcitx_badge = diag_fcitx_badge.clone();
            let diag_session_row = diag_session_row.clone();
            let diag_session_badge = diag_session_badge.clone();
            let diag_env_row = diag_env_row.clone();
            let diag_env_badge = diag_env_badge.clone();
            Rc::new(move || {
                let d = HostDiagnostics::collect();
                match (d.addon_path, d.has_im_conf) {
                    (Some(p), true) => {
                        diag_addon_row.set_subtitle(p);
                        set_badge_style(&diag_addon_badge, "Sẵn sàng", "vnkey-badge-ok");
                    }
                    (Some(p), false) => {
                        diag_addon_row.set_subtitle(&format!("{p} (thiếu vnkey.conf)"));
                        set_badge_style(&diag_addon_badge, "Thiếu conf", "vnkey-badge-warn");
                    }
                    (None, _) => {
                        diag_addon_row.set_subtitle("Chưa tìm thấy fcitx5-vnkey.so trong /usr/lib*");
                        set_badge_style(&diag_addon_badge, "Chưa cài", "vnkey-badge-err");
                    }
                }
                if d.fcitx5_running {
                    diag_fcitx_row.set_subtitle("fcitx5 đang chạy trên phiên người dùng");
                    set_badge_style(&diag_fcitx_badge, "Đang chạy", "vnkey-badge-ok");
                } else {
                    diag_fcitx_row.set_subtitle("Hãy chạy `fcitx5 -r -d` hoặc đặt im-config -n fcitx5");
                    set_badge_style(&diag_fcitx_badge, "Chưa chạy", "vnkey-badge-err");
                }
                diag_session_row.set_subtitle(&format!("Desktop: {}", d.desktop));
                set_badge_style(&diag_session_badge, &d.session_type, "vnkey-badge-ok");

                diag_env_row.set_subtitle(&format!(
                    "GTK={} | QT={} | XMODIFIERS={}",
                    d.gtk_im, d.qt_im, d.xmodifiers
                ));
                let im_ok = d.gtk_im == "fcitx"
                    || d.qt_im == "fcitx"
                    || d.xmodifiers.contains("fcitx");
                if im_ok {
                    set_badge_style(&diag_env_badge, "Đã cấu hình", "vnkey-badge-ok");
                } else {
                    set_badge_style(&diag_env_badge, "Cần kiểm tra", "vnkey-badge-warn");
                }
            })
        };
        apply_host_diag();
        {
            let refresh_fn = apply_host_diag.clone();
            diag_refresh_btn.connect_clicked(move |_| refresh_fn());
        }

        // ===== VIEW STACK & SWITCHER =====
        let stack = adw::ViewStack::new();
        stack.add_titled_with_icon(
            &general_page,
            Some("general"),
            "Tổng quan",
            "preferences-system-symbolic",
        );
        stack.add_titled_with_icon(
            &typing_page,
            Some("typing"),
            "Kiểu gõ & Giao diện",
            "input-keyboard-symbolic",
        );
        stack.add_titled_with_icon(
            &shortcuts_page,
            Some("shortcuts"),
            "Phím tắt",
            "preferences-desktop-keyboard-shortcuts-symbolic",
        );
        stack.add_titled_with_icon(
            &diag_page,
            Some("diagnostics"),
            "Chẩn đoán",
            "utilities-system-monitor-symbolic",
        );

        let switcher = adw::ViewSwitcher::builder()
            .stack(&stack)
            .policy(adw::ViewSwitcherPolicy::Wide)
            .build();

        // Signal bindings
        {
            let tx = cmd_tx.clone();
            let s = syncing.clone();
            enabled_row.connect_active_notify(move |row| {
                if !s.get() {
                    let _ = tx.send(ControllerCommand::SetEnabled(row.is_active()));
                }
            });
        }
        {
            let tx = cmd_tx.clone();
            let s = syncing.clone();
            language_row.connect_selected_notify(move |row| {
                if !s.get() {
                    let _ = tx.send(ControllerCommand::SetLanguage(index_to_language(
                        row.selected(),
                    )));
                }
            });
        }
        {
            let tx = cmd_tx.clone();
            let s = syncing.clone();
            method_row.connect_selected_notify(move |row| {
                if !s.get() {
                    let _ = tx.send(ControllerCommand::SetMethod(index_to_method(
                        row.selected(),
                    )));
                }
            });
        }
        {
            let tx = cmd_tx.clone();
            let s = syncing.clone();
            restore_row.connect_active_notify(move |row| {
                if !s.get() {
                    let _ = tx.send(ControllerCommand::SetRestorePrevious(row.is_active()));
                }
            });
        }
        {
            let tx = cmd_tx.clone();
            let s = syncing.clone();
            norm_row.connect_selected_notify(move |row| {
                if !s.get() {
                    let norm = if row.selected() == 0 {
                        ConfigNormalization::Nfc
                    } else {
                        ConfigNormalization::Nfd
                    };
                    let _ = tx.send(ControllerCommand::SetNormalization(norm));
                }
            });
        }
        {
            let tx = cmd_tx.clone();
            let s = syncing.clone();
            backspace_row.connect_selected_notify(move |row| {
                if !s.get() {
                    let mode = if row.selected() == 0 {
                        BackspaceMode::Grapheme
                    } else {
                        BackspaceMode::Scalar
                    };
                    let _ = tx.send(ControllerCommand::SetBackspaceMode(mode));
                }
            });
        }
        {
            let tx = cmd_tx.clone();
            let s = syncing.clone();
            auto_restore_method_row.connect_active_notify(move |row| {
                if !s.get() {
                    let _ = tx.send(ControllerCommand::SetAutoRestoreMethod(row.is_active()));
                }
            });
        }
        {
            let tx = cmd_tx.clone();
            let s = syncing.clone();
            scheme_row.connect_selected_notify(move |row| {
                if !s.get() {
                    let scheme = index_to_scheme(row.selected());
                    apply_adw_color_scheme(scheme);
                    let _ = tx.send(ControllerCommand::SetColorScheme(scheme));
                }
            });
        }
        {
            let tx = cmd_tx.clone();
            let s = syncing.clone();
            tray_icon_row.connect_active_notify(move |row| {
                if !s.get() {
                    let _ = tx.send(ControllerCommand::SetShowStatusIcon(row.is_active()));
                }
            });
        }
        {
            let tx = cmd_tx.clone();
            let s = syncing.clone();
            lang_badge_row.connect_active_notify(move |row| {
                if !s.get() {
                    let _ = tx.send(ControllerCommand::SetShowLangIndicator(row.is_active()));
                }
            });
        }

        {
            let tx = cmd_tx.clone();
            let s = syncing.clone();
            tone_style_row.connect_selected_notify(move |row| {
                if !s.get() {
                    let style = if row.selected() == 0 {
                        ConfigToneStyle::New
                    } else {
                        ConfigToneStyle::Old
                    };
                    let _ = tx.send(ControllerCommand::SetToneStyle(style));
                }
            });
        }
        {
            let tx = cmd_tx.clone();
            let s = syncing.clone();
            english_restore_row.connect_active_notify(move |row| {
                if !s.get() {
                    let _ = tx.send(ControllerCommand::SetEnglishAutoRestore(row.is_active()));
                }
            });
        }
        for (entry, key) in [
            (&lbl_sw_lang, "switch_language"),
            (&lbl_next_lang, "next_language"),
            (&lbl_sw_method, "switch_method"),
            (&lbl_undo, "undo_composition"),
        ] {
            let tx = cmd_tx.clone();
            let s = syncing.clone();
            entry.connect_changed(move |e| {
                if !s.get() {
                    let _ = tx.send(ControllerCommand::SetShortcut(key, e.text().to_string()));
                }
            });
        }

        let toast_overlay = adw::ToastOverlay::new();
        {
            let app_entry_q = prof_app_entry.clone();
            let apps_q = installed_apps.clone();
            prof_quick_drop.connect_selected_notify(move |drop| {
                let idx = drop.selected() as usize;
                if idx > 0
                    && let Some(app_name) = apps_q.get(idx - 1)
                {
                    app_entry_q.set_text(app_name);
                }
            });
        }
        {
            let tx_prof = cmd_tx.clone();
            let toast_prof = toast_overlay.clone();
            let app_entry = prof_app_entry.clone();
            let lang_drop = prof_lang_drop.clone();
            prof_add_btn.connect_clicked(move |_| {
                let app_id = app_entry.text().trim().to_ascii_lowercase();
                if app_id.is_empty() {
                    toast_prof.add_toast(adw::Toast::new("Tên ứng dụng không được để trống"));
                    return;
                }
                let lang = if lang_drop.selected() == 0 {
                    ConfigLanguage::En
                } else {
                    ConfigLanguage::Vi
                };
                let _ = tx_prof.send(ControllerCommand::UpsertProfile(app_id, lang));
                app_entry.set_text("");
                toast_prof.add_toast(adw::Toast::new(
                    "Đã thêm hồ sơ ứng dụng (nhấn Lưu để áp dụng)",
                ));
            });
        }
        {
            let toast_copy = toast_overlay.clone();
            let conn_ref = last_conn_summary.clone();
            diag_copy_btn.connect_clicked(move |_| {
                let report = HostDiagnostics::collect().format_report(&conn_ref.borrow());
                if let Some(display) = gtk4::gdk::Display::default() {
                    display.clipboard().set_text(&report);
                    toast_copy.add_toast(adw::Toast::new("Đã sao chép báo cáo chẩn đoán"));
                }
            });
        }
        {
            let toast_nfc = toast_overlay.clone();
            clip_nfc_btn.connect_clicked(move |_| {
                let Some(display) = gtk4::gdk::Display::default() else {
                    return;
                };
                let clipboard = display.clipboard();
                let cb_write = clipboard.clone();
                let toast = toast_nfc.clone();
                clipboard.read_text_async(None::<&gtk4::gio::Cancellable>, move |res| {
                    if let Ok(Some(text)) = res {
                        let converted = vnkey_core::unicode::to_nfc(text.as_str());
                        cb_write.set_text(&converted);
                        toast.add_toast(adw::Toast::new("Đã chuyển Clipboard sang chuẩn NFC"));
                    } else {
                        toast.add_toast(adw::Toast::new("Clipboard trống hoặc không phải văn bản"));
                    }
                });
            });
        }
        {
            let toast_nfd = toast_overlay.clone();
            clip_nfd_btn.connect_clicked(move |_| {
                let Some(display) = gtk4::gdk::Display::default() else {
                    return;
                };
                let clipboard = display.clipboard();
                let cb_write = clipboard.clone();
                let toast = toast_nfd.clone();
                clipboard.read_text_async(None::<&gtk4::gio::Cancellable>, move |res| {
                    if let Ok(Some(text)) = res {
                        let converted = vnkey_core::unicode::to_nfd(text.as_str());
                        cb_write.set_text(&converted);
                        toast.add_toast(adw::Toast::new("Đã chuyển Clipboard sang chuẩn NFD"));
                    } else {
                        toast.add_toast(adw::Toast::new("Clipboard trống hoặc không phải văn bản"));
                    }
                });
            });
        }
        {
            let tx_macro = cmd_tx.clone();
            let toast_macro = toast_overlay.clone();
            let trig_entry = macro_trigger_entry.clone();
            let exp_entry = macro_expansion_entry.clone();
            macro_add_btn.connect_clicked(move |_| {
                let trigger = trig_entry.text().trim().to_string();
                let expansion = exp_entry.text().to_string();
                if trigger.is_empty() || trigger.chars().any(char::is_whitespace) {
                    toast_macro.add_toast(adw::Toast::new(
                        "Từ viết tắt không được rỗng hoặc chứa khoảng trắng",
                    ));
                    return;
                }
                if trigger.chars().count() > 64 {
                    toast_macro.add_toast(adw::Toast::new("Từ viết tắt tối đa 64 ký tự"));
                    return;
                }
                if expansion.is_empty() {
                    toast_macro.add_toast(adw::Toast::new("Nội dung thay thế không được rỗng"));
                    return;
                }
                let _ = tx_macro.send(ControllerCommand::UpsertMacro(trigger, expansion));
                trig_entry.set_text("");
                exp_entry.set_text("");
                toast_macro.add_toast(adw::Toast::new(
                    "Đã thêm từ gõ tắt (nhấn Lưu để áp dụng)",
                ));
            });
        }

        let header = adw::HeaderBar::new();
        header.set_title_widget(Some(&switcher));

        let save_btn = gtk4::Button::with_label("Lưu");
        save_btn.add_css_class("suggested-action");
        save_btn.set_tooltip_text(Some("Lưu cấu hình xuống vnkey-daemon"));
        let tx_save = cmd_tx.clone();
        let toast_save = toast_overlay.clone();
        save_btn.connect_clicked(move |_| {
            let _ = tx_save.send(ControllerCommand::Save);
            toast_save.add_toast(adw::Toast::new("Đang lưu cấu hình VNKey..."));
        });
        header.pack_end(&save_btn);

        let discard_btn = gtk4::Button::with_label("Hoàn tác");
        discard_btn.set_tooltip_text(Some("Hủy các thay đổi chưa lưu"));
        let tx_discard = cmd_tx.clone();
        discard_btn.connect_clicked(move |_| {
            let _ = tx_discard.send(ControllerCommand::Discard);
        });
        header.pack_end(&discard_btn);

        let reload_btn = gtk4::Button::from_icon_name("view-refresh-symbolic");
        reload_btn.set_tooltip_text(Some("Tải lại cấu hình từ daemon"));
        let tx_reload = cmd_tx.clone();
        let toast_reload = toast_overlay.clone();
        reload_btn.connect_clicked(move |_| {
            let _ = tx_reload.send(ControllerCommand::Reload);
            toast_reload.add_toast(adw::Toast::new("Đã tải lại cấu hình từ daemon"));
        });
        header.pack_start(&reload_btn);

        let conflict_revealer = gtk4::Revealer::new();
        conflict_revealer.set_reveal_child(false);
        let conflict_box = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
        conflict_box.add_css_class("vnkey-conflict-bar");
        let conflict_icon = gtk4::Image::from_icon_name("dialog-warning-symbolic");
        let conflict_label = gtk4::Label::new(Some(
            "Cấu hình trên daemon đã thay đổi từ nơi khác. Bản nháp của bạn vẫn được giữ nguyên.",
        ));
        conflict_label.set_hexpand(true);
        conflict_label.set_xalign(0.0);
        conflict_label.set_wrap(true);

        let conflict_reload_btn = gtk4::Button::with_label("Tải lại bản mới");
        let tx_c_reload = cmd_tx.clone();
        let toast_c_reload = toast_overlay.clone();
        conflict_reload_btn.connect_clicked(move |_| {
            let _ = tx_c_reload.send(ControllerCommand::Reload);
            toast_c_reload.add_toast(adw::Toast::new("Đã tải lại cấu hình mới nhất từ daemon"));
        });

        let conflict_overwrite_btn = gtk4::Button::with_label("Ghi đè bằng bản nháp");
        conflict_overwrite_btn.add_css_class("destructive-action");
        let tx_c_overwrite = cmd_tx.clone();
        let toast_c_overwrite = toast_overlay.clone();
        conflict_overwrite_btn.connect_clicked(move |_| {
            let _ = tx_c_overwrite.send(ControllerCommand::OverwriteConflict);
            toast_c_overwrite.add_toast(adw::Toast::new("Đang ghi đè cấu hình bằng bản nháp..."));
        });

        conflict_box.append(&conflict_icon);
        conflict_box.append(&conflict_label);
        conflict_box.append(&conflict_reload_btn);
        conflict_box.append(&conflict_overwrite_btn);
        conflict_revealer.set_child(Some(&conflict_box));

        let main_vbox = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        main_vbox.append(&conflict_revealer);
        stack.set_vexpand(true);
        main_vbox.append(&stack);

        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&header);
        toolbar.set_content(Some(&main_vbox));
        toast_overlay.set_child(Some(&toolbar));

        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title("Cài đặt VNKey")
            .default_width(840)
            .default_height(660)
            .content(&toast_overlay)
            .build();

        let last_macros: Rc<RefCell<Option<BTreeMap<String, String>>>> =
            Rc::new(RefCell::new(None));
        let latest_toml: Rc<RefCell<String>> = Rc::new(RefCell::new(String::new()));
        {
            let toast_exp = toast_overlay.clone();
            let toml_ref = latest_toml.clone();
            export_toml_btn.connect_clicked(move |_| {
                let text = toml_ref.borrow().clone();
                if text.is_empty() {
                    toast_exp.add_toast(adw::Toast::new("Chưa có cấu hình để sao chép"));
                    return;
                }
                if let Some(display) = gtk4::gdk::Display::default() {
                    display.clipboard().set_text(&text);
                    toast_exp.add_toast(adw::Toast::new("Đã sao chép config.toml vào Clipboard"));
                }
            });
        }
        {
            let tx_imp = cmd_tx.clone();
            let toast_imp = toast_overlay.clone();
            import_toml_btn.connect_clicked(move |_| {
                if let Some(display) = gtk4::gdk::Display::default() {
                    let clipboard = display.clipboard();
                    let tx_c = tx_imp.clone();
                    let toast_c = toast_imp.clone();
                    clipboard.read_text_async(None::<&gtk4::gio::Cancellable>, move |res| {
                        if let Ok(Some(text)) = res {
                            match vnkey_config::parse_and_migrate(text.as_str()) {
                                Ok((cfg, _)) if vnkey_config::validate_config(&cfg).is_ok() => {
                                    let _ = tx_c.send(ControllerCommand::ImportToml(text.to_string()));
                                    toast_c.add_toast(adw::Toast::new("Đã nhập config.toml (nhấn Lưu để áp dụng)"));
                                }
                                _ => {
                                    toast_c.add_toast(adw::Toast::new("Clipboard không chứa config.toml hợp lệ"));
                                }
                            }
                        } else {
                            toast_c.add_toast(adw::Toast::new("Clipboard trống hoặc không đọc được văn bản"));
                        }
                    });
                }
            });
        }
        let last_profiles: Rc<RefCell<Option<BTreeMap<String, AppProfileConfig>>>> =
            Rc::new(RefCell::new(None));
        let tx_timeout = cmd_tx.clone();
        gtk4::glib::timeout_add_local(std::time::Duration::from_millis(50), move || {
            while let Ok(state) = ui_rx.try_recv() {
                match &state.connection {
                    ConnectionState::Disconnected => {
                        set_badge_style(&conn_badge, "Mất kết nối", "vnkey-badge-err");
                        connection_row.set_subtitle("Hãy kiểm tra vnkey-daemon.service");
                        set_badge_style(&diag_daemon_badge, "Mất kết nối", "vnkey-badge-err");
                        diag_daemon_row.set_subtitle("Không tìm thấy org.vnkey.Daemon1 trên D-Bus");
                        *last_conn_summary.borrow_mut() = String::from("disconnected");
                    }
                    ConnectionState::Connecting => {
                        set_badge_style(&conn_badge, "Đang kết nối", "vnkey-badge-warn");
                        connection_row.set_subtitle("Đang kết nối tới D-Bus...");
                        set_badge_style(&diag_daemon_badge, "Đang kết nối", "vnkey-badge-warn");
                        *last_conn_summary.borrow_mut() = String::from("connecting");
                    }
                    ConnectionState::Connected(_) => {
                        set_badge_style(&conn_badge, "Đã kết nối", "vnkey-badge-ok");
                        connection_row.set_subtitle("Hoạt động bình thường qua D-Bus");
                        set_badge_style(&diag_daemon_badge, "Đã kết nối", "vnkey-badge-ok");
                        diag_daemon_row.set_subtitle("org.vnkey.Daemon1 đang phản hồi bình thường");
                        *last_conn_summary.borrow_mut() = String::from("connected");
                    }
                    ConnectionState::Reconnecting => {
                        set_badge_style(&conn_badge, "Đang nối lại", "vnkey-badge-warn");
                        connection_row.set_subtitle("Đang thử kết nối lại...");
                        set_badge_style(&diag_daemon_badge, "Đang nối lại", "vnkey-badge-warn");
                        *last_conn_summary.borrow_mut() = String::from("reconnecting");
                    }
                }

                match &state.save_state {
                    SaveState::Clean => {
                        set_badge_style(&save_badge, "Đã đồng bộ", "vnkey-badge-ok");
                        conflict_revealer.set_reveal_child(false);
                    }
                    SaveState::Dirty => {
                        if state.remote_changed_while_dirty {
                            set_badge_style(
                                &save_badge,
                                "Chưa lưu (daemon có bản mới)",
                                "vnkey-badge-warn",
                            );
                        } else {
                            set_badge_style(&save_badge, "Chưa lưu", "vnkey-badge-warn");
                        }
                        conflict_revealer.set_reveal_child(false);
                    }
                    SaveState::Saving => {
                        set_badge_style(&save_badge, "Đang lưu...", "vnkey-badge-warn");
                    }
                    SaveState::Saved(_) => {
                        set_badge_style(&save_badge, "Đã lưu", "vnkey-badge-ok");
                        conflict_revealer.set_reveal_child(false);
                    }
                    SaveState::ValidationError(_) => {
                        set_badge_style(&save_badge, "Lỗi hợp lệ", "vnkey-badge-err");
                    }
                    SaveState::StaleRevision(conflict) => {
                        set_badge_style(&save_badge, "Xung đột phiên bản", "vnkey-badge-err");
                        conflict_label.set_text(&format!(
                            "Xung đột phiên bản (rev {} → rev {}): cấu hình trên daemon đã thay đổi. Bản nháp của bạn vẫn được giữ nguyên.",
                            conflict.base_version.revision,
                            conflict.remote_version.revision,
                        ));
                        conflict_revealer.set_reveal_child(true);
                    }
                    SaveState::PersistenceError(_) => {
                        set_badge_style(&save_badge, "Lỗi ghi file", "vnkey-badge-err");
                    }
                    SaveState::Disconnected => {
                        set_badge_style(&save_badge, "Mất kết nối", "vnkey-badge-err");
                    }
                }

                let cfg = state.settings.draft();
                if let Ok(serialized) = toml::to_string_pretty(cfg) {
                    *latest_toml.borrow_mut() = serialized;
                }
                syncing.set(true);
                enabled_row.set_active(cfg.general.enabled);
                language_row.set_selected(language_to_index(cfg.general.default_language));
                method_row.set_selected(method_to_index(cfg.general.default_method));
                restore_row.set_active(cfg.general.restore_previous_state);
                norm_row.set_selected(match cfg.typing.normalization {
                    ConfigNormalization::Nfc => 0,
                    ConfigNormalization::Nfd => 1,
                });
                backspace_row.set_selected(match cfg.typing.backspace_mode {
                    BackspaceMode::Grapheme => 0,
                    BackspaceMode::Scalar => 1,
                });
                tone_style_row.set_selected(match cfg.typing.tone_style {
                    ConfigToneStyle::New => 0,
                    ConfigToneStyle::Old => 1,
                });
                auto_restore_method_row.set_active(cfg.typing.auto_restore_method);
                english_restore_row.set_active(cfg.typing.english_auto_restore);

                for (entry, chars) in [
                    (&cr_acute_entry, &cfg.custom_rules.acute_keys),
                    (&cr_grave_entry, &cfg.custom_rules.grave_keys),
                    (&cr_hook_entry, &cfg.custom_rules.hook_keys),
                    (&cr_tilde_entry, &cfg.custom_rules.tilde_keys),
                    (&cr_dot_entry, &cfg.custom_rules.dot_keys),
                ] {
                    let formatted = format_custom_rule_chars(chars);
                    if entry.text() != formatted {
                        entry.set_text(&formatted);
                    }
                }

                scheme_row.set_selected(scheme_to_index(cfg.appearance.color_scheme));
                apply_adw_color_scheme(cfg.appearance.color_scheme);
                tray_icon_row.set_active(cfg.appearance.show_status_icon);
                lang_badge_row.set_active(cfg.appearance.show_language_indicator);

                for (entry, val) in [
                    (&lbl_sw_lang, cfg.shortcuts.switch_language.as_deref().unwrap_or("")),
                    (&lbl_next_lang, cfg.shortcuts.next_language.as_deref().unwrap_or("")),
                    (&lbl_sw_method, cfg.shortcuts.switch_method.as_deref().unwrap_or("")),
                    (&lbl_undo, cfg.shortcuts.undo_composition.as_deref().unwrap_or("")),
                ] {
                    if entry.text().as_str() != val {
                        entry.set_text(val);
                    }
                }
                syncing.set(false);

                let macros_changed = last_macros.borrow().as_ref() != Some(&cfg.macros);
                if macros_changed {
                    *last_macros.borrow_mut() = Some(cfg.macros.clone());
                    while let Some(child) = macro_list_box.first_child() {
                        macro_list_box.remove(&child);
                    }
                    if cfg.macros.is_empty() {
                        let empty_row = adw::ActionRow::builder()
                            .title("Chưa có từ gõ tắt nào")
                            .subtitle("Nhập từ viết tắt và nội dung thay thế ở trên để thêm")
                            .build();
                        macro_list_box.append(&empty_row);
                    } else {
                        for (trigger, expansion) in &cfg.macros {
                            let row = adw::ActionRow::builder()
                                .title(trigger)
                                .subtitle(&format!("→ {expansion}"))
                                .build();
                            let del_btn = gtk4::Button::from_icon_name("user-trash-symbolic");
                            del_btn.add_css_class("flat");
                            del_btn.set_valign(gtk4::Align::Center);
                            del_btn.set_tooltip_text(Some("Xóa từ gõ tắt này"));
                            let tx_del = tx_timeout.clone();
                            let key = trigger.clone();
                            del_btn.connect_clicked(move |_| {
                                let _ = tx_del.send(ControllerCommand::RemoveMacro(key.clone()));
                            });
                            row.add_suffix(&del_btn);
                            macro_list_box.append(&row);
                        }
                    }
                }

                let profiles_changed = last_profiles.borrow().as_ref() != Some(&cfg.profiles);
                if profiles_changed {
                    *last_profiles.borrow_mut() = Some(cfg.profiles.clone());
                    while let Some(child) = prof_list_box.first_child() {
                        prof_list_box.remove(&child);
                    }
                    if cfg.profiles.is_empty() {
                        let empty_row = adw::ActionRow::builder()
                            .title("Chưa có hồ sơ ứng dụng nào")
                            .subtitle("Thêm tên ứng dụng ở trên để tự động đổi ngôn ngữ")
                            .build();
                        prof_list_box.append(&empty_row);
                    } else {
                        for (app_id, profile) in &cfg.profiles {
                            let lang_str = match profile.language {
                                ConfigLanguage::En => "Tiếng Anh (EN)",
                                ConfigLanguage::Vi => "Tiếng Việt (VN)",
                                ConfigLanguage::Ja => "Tiếng Nhật (JP)",
                                ConfigLanguage::Ko => "Tiếng Hàn (KR)",
                                ConfigLanguage::Zh => "Tiếng Trung (ZH)",
                            };
                            let row = adw::ActionRow::builder()
                                .title(app_id)
                                .subtitle(lang_str)
                                .build();
                            let del_btn = gtk4::Button::from_icon_name("user-trash-symbolic");
                            del_btn.add_css_class("flat");
                            del_btn.set_valign(gtk4::Align::Center);
                            del_btn.set_tooltip_text(Some("Xóa hồ sơ ứng dụng này"));
                            let tx_del = tx_timeout.clone();
                            let key = app_id.clone();
                            del_btn.connect_clicked(move |_| {
                                let _ = tx_del.send(ControllerCommand::RemoveProfile(key.clone()));
                            });
                            row.add_suffix(&del_btn);
                            prof_list_box.append(&row);
                        }
                    }
                }
            }
            gtk4::glib::ControlFlow::Continue
        });

        let _ = cmd_tx.send(ControllerCommand::Connect);
        window.present();
    });

    app.run().value()
}
