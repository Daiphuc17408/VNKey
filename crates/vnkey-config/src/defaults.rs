//! Default VNKey configuration values.

use std::collections::BTreeMap;

use crate::model::{
    AppProfileConfig, AppearanceConfig, BackspaceMode, CURRENT_SCHEMA_VERSION, ColorScheme,
    ConfigLanguage, ConfigMethod, ConfigNormalization, ConfigToneStyle, CustomTypingRulesConfig,
    GeneralConfig, LanguagesConfig, ShortcutsConfig, TypingConfig, VnkeyConfig,
};

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            default_language: ConfigLanguage::Vi,
            default_method: ConfigMethod::Telex,
            start_with_session: true,
            restore_previous_state: true,
        }
    }
}

impl Default for AppearanceConfig {
    fn default() -> Self {
        Self {
            show_status_icon: true,
            show_language_indicator: true,
            icon_theme: "symbolic".to_string(),
            color_scheme: ColorScheme::Auto,
        }
    }
}

impl Default for TypingConfig {
    fn default() -> Self {
        Self {
            normalization: ConfigNormalization::Nfc,
            backspace_mode: BackspaceMode::Grapheme,
            auto_restore_method: true,
            tone_style: ConfigToneStyle::New,
            english_auto_restore: true,
        }
    }
}

impl Default for LanguagesConfig {
    fn default() -> Self {
        Self {
            vi: true,
            en: true,
            ja: false,
            ko: false,
            zh: false,
        }
    }
}

impl Default for ShortcutsConfig {
    fn default() -> Self {
        Self {
            switch_language: Some("Ctrl+Space".to_string()),
            next_language: Some("Alt+Shift".to_string()),
            switch_method: Some("Super+Shift+V".to_string()),
            switch_english: Some("Super+Shift+E".to_string()),
            switch_japanese: Some("Super+Shift+J".to_string()),
            undo_composition: Some("Ctrl+Shift+Z".to_string()),
        }
    }
}

impl Default for VnkeyConfig {
    fn default() -> Self {
        let mut profiles = BTreeMap::new();
        profiles.insert(
            "code".to_string(),
            AppProfileConfig {
                language: ConfigLanguage::En,
                method: None,
            },
        );
        profiles.insert(
            "firefox".to_string(),
            AppProfileConfig {
                language: ConfigLanguage::Vi,
                method: Some(ConfigMethod::Telex),
            },
        );

        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            general: GeneralConfig::default(),
            appearance: AppearanceConfig::default(),
            typing: TypingConfig::default(),
            languages: LanguagesConfig::default(),
            shortcuts: ShortcutsConfig::default(),
            custom_rules: CustomTypingRulesConfig::default(),
            profiles,
            macros: BTreeMap::new(),
        }
    }
}
