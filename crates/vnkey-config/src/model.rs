//! Official VNKey TOML configuration schema (v1) with strict field checking.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use vnkey_core::{InputLanguage, NormalizationForm, ToneStyle, VietnameseMethod};

/// Current configuration schema version.
pub const CURRENT_SCHEMA_VERSION: u32 = 1;

/// Supported language codes in TOML configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ConfigLanguage {
    /// Vietnamese (`vi` / `vn`).
    #[serde(alias = "vn")]
    Vi,
    /// English (`en`).
    En,
    /// Japanese (`ja` / `jp`).
    #[serde(alias = "jp")]
    Ja,
    /// Korean (`ko` / `kr`).
    #[serde(alias = "kr")]
    Ko,
    /// Chinese (`zh` / `cn`).
    #[serde(alias = "cn")]
    Zh,
}

impl From<ConfigLanguage> for InputLanguage {
    fn from(lang: ConfigLanguage) -> Self {
        match lang {
            ConfigLanguage::Vi => Self::Vn,
            ConfigLanguage::En => Self::En,
            ConfigLanguage::Ja => Self::Jp,
            ConfigLanguage::Ko => Self::Kr,
            ConfigLanguage::Zh => Self::Cn,
        }
    }
}

impl From<InputLanguage> for ConfigLanguage {
    fn from(lang: InputLanguage) -> Self {
        match lang {
            InputLanguage::Vn => Self::Vi,
            InputLanguage::En => Self::En,
            InputLanguage::Jp => Self::Ja,
            InputLanguage::Kr => Self::Ko,
            InputLanguage::Cn => Self::Zh,
        }
    }
}

/// Supported Vietnamese typing methods in TOML configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ConfigMethod {
    /// Telex.
    Telex,
    /// VNI.
    Vni,
    /// VIQR.
    Viqr,
    /// User-defined custom rules.
    Custom,
}

impl From<ConfigMethod> for VietnameseMethod {
    fn from(method: ConfigMethod) -> Self {
        match method {
            ConfigMethod::Telex => Self::Telex,
            ConfigMethod::Vni => Self::Vni,
            ConfigMethod::Viqr => Self::Viqr,
            ConfigMethod::Custom => Self::Custom,
        }
    }
}

impl From<VietnameseMethod> for ConfigMethod {
    fn from(method: VietnameseMethod) -> Self {
        match method {
            VietnameseMethod::Telex => Self::Telex,
            VietnameseMethod::Vni => Self::Vni,
            VietnameseMethod::Viqr => Self::Viqr,
            VietnameseMethod::Custom => Self::Custom,
        }
    }
}

/// Unicode normalization mode in TOML.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ConfigNormalization {
    /// NFC (precomposed, default on Linux).
    Nfc,
    /// NFD (decomposed).
    Nfd,
}

impl From<ConfigNormalization> for NormalizationForm {
    fn from(n: ConfigNormalization) -> Self {
        match n {
            ConfigNormalization::Nfc => Self::Nfc,
            ConfigNormalization::Nfd => Self::Nfd,
        }
    }
}

/// Vietnamese tone placement style in TOML.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ConfigToneStyle {
    /// Modern placement (`hoà`, `khoẻ`, `thuỷ`).
    #[default]
    New,
    /// Traditional placement (`hòa`, `khỏe`, `thủy`).
    Old,
}

impl From<ConfigToneStyle> for ToneStyle {
    fn from(style: ConfigToneStyle) -> Self {
        match style {
            ConfigToneStyle::New => Self::New,
            ConfigToneStyle::Old => Self::Old,
        }
    }
}

const fn default_true() -> bool {
    true
}

/// Backspace deletion mode in composition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BackspaceMode {
    /// Delete one extended grapheme cluster at a time.
    Grapheme,
    /// Delete one Unicode scalar value at a time.
    Scalar,
}

/// Color scheme preference for status icon / UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ColorScheme {
    /// Follow desktop theme.
    #[default]
    Auto,
    /// Force light appearance.
    Light,
    /// Force dark appearance.
    Dark,
}

/// General VNKey behavior settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GeneralConfig {
    /// Whether VNKey is enabled on startup.
    pub enabled: bool,
    /// Default active language.
    pub default_language: ConfigLanguage,
    /// Default Vietnamese typing method.
    pub default_method: ConfigMethod,
    /// Whether to start VNKey with desktop session.
    pub start_with_session: bool,
    /// Restore last active input state across restarts.
    pub restore_previous_state: bool,
}

/// System tray & UI appearance settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppearanceConfig {
    /// Show system tray status icon.
    pub show_status_icon: bool,
    /// Show active language badge (`VN`, `EN`, ...).
    pub show_language_indicator: bool,
    /// Preferred icon theme (`"symbolic"`, `"default"`, etc.).
    pub icon_theme: String,
    /// Light / dark / auto appearance.
    pub color_scheme: ColorScheme,
}

/// Typing and Unicode composition settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TypingConfig {
    /// Unicode normalization (`nfc` or `nfd`).
    pub normalization: ConfigNormalization,
    /// Backspace behavior (`grapheme` or `scalar`).
    pub backspace_mode: BackspaceMode,
    /// Preserve Vietnamese typing method when switching languages.
    pub auto_restore_method: bool,
    /// Vietnamese tone placement style (`new` or `old`).
    #[serde(default)]
    pub tone_style: ConfigToneStyle,
    /// Automatically restore raw ASCII when composed text is clearly an English word.
    #[serde(default = "default_true")]
    pub english_auto_restore: bool,
}

/// Enabled/disabled flags for supported languages.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LanguagesConfig {
    /// Vietnamese.
    pub vi: bool,
    /// English.
    pub en: bool,
    /// Japanese (future).
    pub ja: bool,
    /// Korean (future).
    pub ko: bool,
    /// Chinese (future).
    pub zh: bool,
}

impl LanguagesConfig {
    /// Returns whether `lang` is enabled in this config.
    #[must_use]
    pub const fn is_enabled(&self, lang: ConfigLanguage) -> bool {
        match lang {
            ConfigLanguage::Vi => self.vi,
            ConfigLanguage::En => self.en,
            ConfigLanguage::Ja => self.ja,
            ConfigLanguage::Ko => self.ko,
            ConfigLanguage::Zh => self.zh,
        }
    }
}

/// Configurable shortcut strings (empty string `""` or `None` disables the shortcut).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShortcutsConfig {
    /// Toggle Vietnamese / English (`Ctrl+Space` by default).
    pub switch_language: Option<String>,
    /// Cycle to next enabled language (`Alt+Shift` by default).
    pub next_language: Option<String>,
    /// Switch Vietnamese typing method (`Super+Shift+V` by default).
    pub switch_method: Option<String>,
    /// Switch directly to English (`Super+Shift+E` by default).
    pub switch_english: Option<String>,
    /// Switch directly to Japanese (`Super+Shift+J` by default, requires `ja = true`).
    pub switch_japanese: Option<String>,
    /// Undo active composition (`Ctrl+Shift+Z` by default).
    pub undo_composition: Option<String>,
}

/// Custom Vietnamese typing rule overrides.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomTypingRulesConfig {
    /// Keys for acute tone (sắc).
    pub acute_keys: Vec<char>,
    /// Keys for grave tone (huyền).
    pub grave_keys: Vec<char>,
    /// Keys for hook tone (hỏi).
    pub hook_keys: Vec<char>,
    /// Keys for tilde tone (ngã).
    pub tilde_keys: Vec<char>,
    /// Keys for dot-below tone (nặng).
    pub dot_keys: Vec<char>,
}

/// Per-application language and optional typing-method preference.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppProfileConfig {
    /// Preferred language for this application.
    pub language: ConfigLanguage,
    /// Optional Vietnamese typing method override.
    pub method: Option<ConfigMethod>,
}

/// Root VNKey TOML configuration document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VnkeyConfig {
    /// Configuration schema version (`1`).
    pub schema_version: u32,
    /// General settings.
    pub general: GeneralConfig,
    /// Appearance settings.
    pub appearance: AppearanceConfig,
    /// Typing and normalization settings.
    pub typing: TypingConfig,
    /// Language enable/disable flags.
    pub languages: LanguagesConfig,
    /// Centralized shortcut assignments.
    pub shortcuts: ShortcutsConfig,
    /// Optional custom typing rules (used when `default_method = "custom"`).
    #[serde(default)]
    pub custom_rules: CustomTypingRulesConfig,
    /// Per-application language profiles keyed by normalized application ID.
    #[serde(default)]
    pub profiles: BTreeMap<String, AppProfileConfig>,
    /// Text expansion macros mapping short trigger keys (e.g. `"k"`) to expanded text.
    #[serde(default)]
    pub macros: BTreeMap<String, String>,
}
