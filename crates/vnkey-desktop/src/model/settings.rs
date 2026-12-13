//! Draft and saved configuration model backed by [`vnkey_config::VnkeyConfig`].

use vnkey_config::{
    AppProfileConfig, AppearanceConfig, BackspaceMode, ColorScheme, ConfigLanguage, ConfigMethod,
    ConfigNormalization, ConfigToneStyle, CustomTypingRulesConfig, GeneralConfig, LanguagesConfig,
    ShortcutsConfig, TypingConfig, VnkeyConfig,
};

/// Holds the authoritative saved config alongside the user's editable draft.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsModel {
    saved: VnkeyConfig,
    draft: VnkeyConfig,
}

impl Default for SettingsModel {
    fn default() -> Self {
        let cfg = VnkeyConfig::default();
        Self {
            saved: cfg.clone(),
            draft: cfg,
        }
    }
}

impl SettingsModel {
    /// Creates a new [`SettingsModel`] initialized from a daemon-retrieved config.
    #[must_use]
    pub fn from_saved(config: VnkeyConfig) -> Self {
        Self {
            saved: config.clone(),
            draft: config,
        }
    }

    /// Returns the last saved (daemon-authoritative) configuration.
    #[must_use]
    pub const fn saved(&self) -> &VnkeyConfig {
        &self.saved
    }

    /// Returns the current editable draft configuration.
    #[must_use]
    pub const fn draft(&self) -> &VnkeyConfig {
        &self.draft
    }

    /// Returns `true` when `draft` differs from `saved`.
    #[must_use]
    pub fn is_dirty(&self) -> bool {
        self.draft != self.saved
    }

    /// Replaces both `saved` and `draft` when reloading cleanly from daemon.
    pub fn replace_from_daemon(&mut self, config: VnkeyConfig) {
        self.saved = config.clone();
        self.draft = config;
    }

    /// Updates `saved` from an external daemon change without overwriting `draft` if dirty.
    pub fn apply_external_saved(&mut self, config: VnkeyConfig) {
        let was_dirty = self.is_dirty();
        self.saved = config.clone();
        if !was_dirty {
            self.draft = config;
        }
    }

    /// Discards unsaved draft edits and restores `saved`.
    pub fn discard_draft(&mut self) {
        self.draft = self.saved.clone();
    }

    /// Marks the current `draft` as saved after daemon confirmation.
    pub fn commit_saved(&mut self) {
        self.saved = self.draft.clone();
    }

    /// Mutates the draft configuration via closure.
    pub fn update_draft<F>(&mut self, f: F)
    where
        F: FnOnce(&mut VnkeyConfig),
    {
        f(&mut self.draft);
    }

    /// Convenience mutators for structured settings pages.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.draft.general.enabled = enabled;
    }

    /// Sets the default language in the draft.
    pub fn set_default_language(&mut self, lang: ConfigLanguage) {
        self.draft.general.default_language = lang;
    }

    /// Sets the default Vietnamese typing method in the draft.
    pub fn set_default_method(&mut self, method: ConfigMethod) {
        self.draft.general.default_method = method;
    }

    /// Sets `start_with_session` in the draft.
    pub fn set_start_with_session(&mut self, start: bool) {
        self.draft.general.start_with_session = start;
    }

    /// Sets `restore_previous_state` in the draft.
    pub fn set_restore_previous_state(&mut self, restore: bool) {
        self.draft.general.restore_previous_state = restore;
    }

    /// Sets a language enable flag in the draft.
    pub fn set_language_enabled(&mut self, lang: ConfigLanguage, enabled: bool) {
        match lang {
            ConfigLanguage::Vi => self.draft.languages.vi = enabled,
            ConfigLanguage::En => self.draft.languages.en = enabled,
            ConfigLanguage::Ja => self.draft.languages.ja = enabled,
            ConfigLanguage::Ko => self.draft.languages.ko = enabled,
            ConfigLanguage::Zh => self.draft.languages.zh = enabled,
        }
    }

    /// Sets typing normalization and backspace options in the draft.
    pub fn set_typing_options(
        &mut self,
        normalization: ConfigNormalization,
        backspace_mode: BackspaceMode,
        auto_restore_method: bool,
    ) {
        self.draft.typing = TypingConfig {
            normalization,
            backspace_mode,
            auto_restore_method,
            tone_style: self.draft.typing.tone_style,
            english_auto_restore: self.draft.typing.english_auto_restore,
        };
    }

    /// Replaces shortcuts in the draft.
    pub fn set_shortcuts(&mut self, shortcuts: ShortcutsConfig) {
        self.draft.shortcuts = shortcuts;
    }

    /// Replaces custom typing rules in the draft.
    pub fn set_custom_rules(&mut self, rules: CustomTypingRulesConfig) {
        self.draft.custom_rules = rules;
    }

    /// Upserts an application profile in the draft.
    pub fn upsert_profile(&mut self, app_id: String, profile: AppProfileConfig) {
        self.draft.profiles.insert(app_id, profile);
    }

    /// Removes an application profile from the draft.
    pub fn remove_profile(&mut self, app_id: &str) {
        self.draft.profiles.remove(app_id);
    }

    /// Upserts a text expansion macro in the draft.
    pub fn upsert_macro(&mut self, trigger: String, expansion: String) {
        self.draft.macros.insert(trigger, expansion);
    }

    /// Removes a text expansion macro from the draft.
    pub fn remove_macro(&mut self, trigger: &str) {
        self.draft.macros.remove(trigger);
    }

    /// Sets the Vietnamese tone placement style in the draft.
    pub fn set_tone_style(&mut self, style: ConfigToneStyle) {
        self.draft.typing.tone_style = style;
    }

    /// Sets smart English auto-restore in the draft.
    pub fn set_english_auto_restore(&mut self, enabled: bool) {
        self.draft.typing.english_auto_restore = enabled;
    }

    /// Updates a named shortcut string in the draft.
    pub fn set_shortcut_by_key(&mut self, key: &str, value: Option<String>) {
        let normalized = value.and_then(|v| {
            let t = v.trim().to_string();
            if t.is_empty() { None } else { Some(t) }
        });
        match key {
            "switch_language" => self.draft.shortcuts.switch_language = normalized,
            "next_language" => self.draft.shortcuts.next_language = normalized,
            "switch_method" => self.draft.shortcuts.switch_method = normalized,
            "undo_composition" => self.draft.shortcuts.undo_composition = normalized,
            _ => {}
        }
    }

    /// Updates appearance settings in the draft.
    pub fn set_appearance(&mut self, appearance: AppearanceConfig) {
        self.draft.appearance = appearance;
    }

    /// Updates only the color scheme in the draft.
    pub fn set_color_scheme(&mut self, scheme: ColorScheme) {
        self.draft.appearance.color_scheme = scheme;
    }

    /// Returns a reference to general config in draft.
    #[must_use]
    pub const fn general(&self) -> &GeneralConfig {
        &self.draft.general
    }

    /// Returns a reference to languages config in draft.
    #[must_use]
    pub const fn languages(&self) -> &LanguagesConfig {
        &self.draft.languages
    }

    /// Serializes the current draft configuration as pretty TOML.
    ///
    /// # Errors
    /// Returns an error string if serialization fails.
    pub fn export_toml(&self) -> Result<String, String> {
        toml::to_string_pretty(&self.draft).map_err(|e| format!("Lỗi xuất TOML: {e}"))
    }

    /// Parses, validates, and loads a TOML configuration string into the draft.
    ///
    /// # Errors
    /// Returns an error string if parsing or validation fails.
    pub fn import_toml(&mut self, toml_str: &str) -> Result<(), String> {
        let (cfg, _) = vnkey_config::parse_and_migrate(toml_str)
            .map_err(|e| format!("TOML không hợp lệ: {e}"))?;
        vnkey_config::validate_config(&cfg).map_err(|e| format!("Cấu hình không hợp lệ: {e}"))?;
        self.draft = cfg;
        Ok(())
    }
}
