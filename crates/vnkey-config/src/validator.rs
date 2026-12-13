//! Semantic configuration validation and shortcut extraction.

use vnkey_shortcuts::{
    ConflictSeverity, ShortcutAction, ShortcutBinding, ShortcutScope, detect_conflicts,
    parse_shortcut,
};

use crate::error::ConfigError;
use crate::model::{CURRENT_SCHEMA_VERSION, ConfigMethod, VnkeyConfig};

/// Converts [`VnkeyConfig::shortcuts`] into structured [`ShortcutBinding`]s.
///
/// # Errors
/// Returns [`ConfigError::ValidationError`] if any non-empty shortcut string fails to parse.
pub fn extract_shortcut_bindings(
    config: &VnkeyConfig,
) -> Result<Vec<ShortcutBinding>, ConfigError> {
    let entries = [
        (
            ShortcutAction::ToggleVietnameseEnglish,
            &config.shortcuts.switch_language,
            ShortcutScope::Global,
        ),
        (
            ShortcutAction::NextLanguage,
            &config.shortcuts.next_language,
            ShortcutScope::Global,
        ),
        (
            ShortcutAction::SwitchTypingMethod,
            &config.shortcuts.switch_method,
            ShortcutScope::Global,
        ),
        (
            ShortcutAction::SwitchToEnglish,
            &config.shortcuts.switch_english,
            ShortcutScope::Global,
        ),
        (
            ShortcutAction::SwitchToJapanese,
            &config.shortcuts.switch_japanese,
            ShortcutScope::Global,
        ),
        (
            ShortcutAction::UndoComposition,
            &config.shortcuts.undo_composition,
            ShortcutScope::InputContext,
        ),
    ];

    let mut bindings = Vec::new();
    let mut errors = Vec::new();

    for (action, opt_str, scope) in entries {
        let Some(raw) = opt_str.as_deref() else {
            continue;
        };
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        match parse_shortcut(trimmed) {
            Ok(combination) => bindings.push(ShortcutBinding {
                action,
                combination,
                scope,
                enabled: true,
            }),
            Err(err) => errors.push(format!(
                "invalid shortcut '{trimmed}' for {action:?}: {err}"
            )),
        }
    }

    if errors.is_empty() {
        Ok(bindings)
    } else {
        Err(ConfigError::ValidationError(errors))
    }
}

/// Validates semantic consistency of a [`VnkeyConfig`].
///
/// # Errors
/// Returns [`ConfigError::UnsupportedSchemaVersion`] or [`ConfigError::ValidationError`].
pub fn validate_config(config: &VnkeyConfig) -> Result<(), ConfigError> {
    if config.schema_version > CURRENT_SCHEMA_VERSION {
        return Err(ConfigError::UnsupportedSchemaVersion {
            found: config.schema_version,
            max_supported: CURRENT_SCHEMA_VERSION,
        });
    }

    let mut errors = Vec::new();

    if config.schema_version == 0 {
        errors.push("schema_version must be >= 1 after migration".to_string());
    }

    // At least one language must be enabled.
    if !(config.languages.vi
        || config.languages.en
        || config.languages.ja
        || config.languages.ko
        || config.languages.zh)
    {
        errors.push("at least one language must be enabled".to_string());
    }

    // Default language must be enabled.
    if !config.languages.is_enabled(config.general.default_language) {
        errors.push(format!(
            "default_language '{:?}' is disabled in [languages]",
            config.general.default_language
        ));
    }

    // Custom method requires at least one defined custom rule key.
    if config.general.default_method == ConfigMethod::Custom
        && config.custom_rules.acute_keys.is_empty()
        && config.custom_rules.grave_keys.is_empty()
        && config.custom_rules.hook_keys.is_empty()
        && config.custom_rules.tilde_keys.is_empty()
        && config.custom_rules.dot_keys.is_empty()
    {
        errors
            .push("default_method is 'custom' but [custom_rules] defines no tone keys".to_string());
    }

    // Validate per-application profiles.
    for (app_id, profile) in &config.profiles {
        if app_id.trim().is_empty() {
            errors.push("profile application ID cannot be empty".to_string());
        }
        if !config.languages.is_enabled(profile.language) {
            errors.push(format!(
                "profile '{app_id}' selects disabled language '{:?}'",
                profile.language
            ));
        }
    }

    // Validate text expansion macros.
    for (trigger, expansion) in &config.macros {
        if trigger.trim().is_empty() {
            errors.push("macro trigger cannot be empty".to_string());
        } else if trigger.chars().any(char::is_whitespace) {
            errors.push(format!(
                "macro trigger '{trigger}' cannot contain whitespace"
            ));
        } else if trigger.chars().count() > 64 {
            errors.push(format!("macro trigger '{trigger}' exceeds 64 characters"));
        }
        if expansion.is_empty() {
            errors.push(format!("macro expansion for '{trigger}' cannot be empty"));
        }
    }

    // Validate shortcut syntax and definite conflicts.
    match extract_shortcut_bindings(config) {
        Ok(bindings) => {
            for report in detect_conflicts(&bindings) {
                if report.severity == ConflictSeverity::Conflict {
                    errors.push(format!("shortcut conflict: {}", report.reason));
                }
            }
        }
        Err(ConfigError::ValidationError(mut shortcut_errs)) => {
            errors.append(&mut shortcut_errs);
        }
        Err(other) => return Err(other),
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(ConfigError::ValidationError(errors))
    }
}
