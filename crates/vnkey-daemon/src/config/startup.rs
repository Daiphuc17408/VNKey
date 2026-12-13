//! Startup configuration loading and `GlobalState` restoration for `vnkey-daemon`.

use std::collections::{BTreeSet, HashMap};
use std::path::Path;

use vnkey_config::{ConfigError, VnkeyConfig, VnkeyPaths, load_config};
use vnkey_core::{InputLanguage, VietnameseMethod};
use vnkey_language_manager::GlobalState;

/// Loaded startup configuration and constructed initial [`GlobalState`].
#[derive(Debug, Clone)]
pub struct StartupConfig {
    /// Validated TOML configuration.
    pub config: VnkeyConfig,
    /// Initial `GlobalState` derived from `config`.
    pub global_state: GlobalState,
    /// `true` if no config file existed and defaults were used.
    pub used_defaults: bool,
}

/// Loads `config.toml` from `path` (or XDG default path) and builds [`GlobalState`].
///
/// # Errors
/// Returns [`ConfigError`] if an existing config file is corrupt, invalid, or newer than supported.
pub fn load_startup_config(path: Option<&Path>) -> Result<StartupConfig, ConfigError> {
    let loaded = match path {
        Some(p) => load_config(p)?,
        None => {
            if let Some(paths) = VnkeyPaths::resolve_xdg() {
                load_config(&paths.config_file)?
            } else {
                vnkey_config::LoadResult {
                    config: VnkeyConfig::default(),
                    used_default_for_missing: true,
                    migrated_from: None,
                }
            }
        }
    };

    let global_state = global_state_from_config(&loaded.config);
    Ok(StartupConfig {
        config: loaded.config,
        global_state,
        used_defaults: loaded.used_default_for_missing,
    })
}

/// Converts a validated [`VnkeyConfig`] into [`GlobalState`].
///
/// Note: `InputContextState` and `manual_override` are runtime-only and are never
/// restored across daemon restarts.
#[must_use]
pub fn global_state_from_config(cfg: &VnkeyConfig) -> GlobalState {
    let mut enabled_languages = BTreeSet::new();
    if cfg.languages.vi {
        enabled_languages.insert(InputLanguage::Vn);
    }
    if cfg.languages.en {
        enabled_languages.insert(InputLanguage::En);
    }
    if cfg.languages.ja {
        enabled_languages.insert(InputLanguage::Jp);
    }
    if cfg.languages.ko {
        enabled_languages.insert(InputLanguage::Kr);
    }
    if cfg.languages.zh {
        enabled_languages.insert(InputLanguage::Cn);
    }

    let mut app_profiles = HashMap::new();
    for (app_id, prof) in &cfg.profiles {
        if let Some(norm) = GlobalState::normalize_app_id(app_id) {
            app_profiles.insert(norm, InputLanguage::from(prof.language));
        }
    }

    let default_language = InputLanguage::from(cfg.general.default_language);
    let default_typing_method = VietnameseMethod::from(cfg.general.default_method);

    GlobalState {
        default_language,
        default_typing_method,
        enabled_languages,
        global_enabled: cfg.general.enabled,
        app_profiles,
        revision: 1,
    }
}
