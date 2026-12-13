//! Authoritative runtime state, `StateVersion`, and validated mutations for `vnkey-daemon`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use vnkey_config::{ConfigMethod, VnkeyConfig, save_config_atomic};
use vnkey_core::{InputLanguage, VietnameseMethod};
use vnkey_language_manager::{GlobalState, LanguageManager, StateError};

use crate::config::global_state_from_config;

use crate::dbus::errors::DaemonDbusError;

static GENERATION_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Monotonic version identity for daemon state synchronization.
///
/// `generation_id` changes on every daemon process startup; `revision` increments
/// monotonically within a single generation and must never be compared across generations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateVersion {
    /// Unique identifier for the current daemon process lifetime.
    pub generation_id: String,
    /// Monotonically increasing revision within this generation.
    pub revision: u64,
}

/// Strongly typed global state revision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct GlobalRevision(pub u64);

/// Strongly typed per-context state revision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct InputContextRevision(pub u64);

/// Authoritative state snapshot returned by `GetState` and reconciled with `StateChanged`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DaemonStateSnapshot {
    /// Daemon process generation ID.
    pub generation_id: String,
    /// Global state revision.
    pub global_revision: u64,
    /// Context state revision (0 when querying global view with empty `context_id`).
    pub context_revision: u64,
    /// Daemon-wide monotonic revision within this generation.
    pub daemon_revision: u64,
    /// Global enabled flag.
    pub global_enabled: bool,
    /// Active language for the queried context (or global default).
    pub active_language: InputLanguage,
    /// Preserved Vietnamese typing method.
    pub vietnamese_method: VietnameseMethod,
    /// Context enabled flag.
    pub context_enabled: bool,
    /// Manual override flag for the queried context.
    pub manual_override: bool,
    /// Currently enabled languages.
    pub enabled_languages: Vec<InputLanguage>,
    /// Global default language.
    pub default_language: InputLanguage,
    /// Global default Vietnamese typing method.
    pub default_typing_method: VietnameseMethod,
}

/// Metadata for a `StateChanged` D-Bus signal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmittedChange {
    /// Daemon generation ID.
    pub generation_id: String,
    /// New daemon revision.
    pub daemon_revision: u64,
    /// Scope (`"global"` or `"context"`).
    pub scope: String,
    /// Context ID (empty string for global changes).
    pub context_id: String,
    /// Change classification (`"language_changed"`, `"method_changed"`, etc.).
    pub change_kind: String,
    /// Resulting active language.
    pub active_language: InputLanguage,
    /// Resulting Vietnamese typing method.
    pub vietnamese_method: VietnameseMethod,
    /// Resulting enabled state.
    pub enabled: bool,
}

/// Optional test/injection hook overriding atomic disk persistence.
pub type PersistHook =
    Arc<dyn Fn(&Path, &VnkeyConfig) -> Result<(), DaemonDbusError> + Send + Sync>;

/// Authoritative runtime state container owned by `vnkey-daemon`.
pub struct DaemonRuntime {
    generation_id: String,
    daemon_revision: u64,
    manager: LanguageManager,
    config: VnkeyConfig,
    config_path: Option<PathBuf>,
    persist_hook: Option<PersistHook>,
}

impl DaemonRuntime {
    /// Creates a new [`DaemonRuntime`] with a fresh `generation_id`.
    #[must_use]
    pub fn new(
        config: VnkeyConfig,
        global_state: vnkey_language_manager::GlobalState,
        config_path: Option<PathBuf>,
    ) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let seq = GENERATION_COUNTER.fetch_add(1, Ordering::Relaxed);
        let generation_id = format!("gen-{}-{nanos}-{seq}", std::process::id());

        Self {
            generation_id,
            daemon_revision: 1,
            manager: LanguageManager::with_global_state(global_state),
            config,
            config_path,
            persist_hook: None,
        }
    }

    /// Returns the current daemon `generation_id`.
    #[must_use]
    pub fn generation_id(&self) -> &str {
        &self.generation_id
    }

    /// Returns the current [`StateVersion`].
    #[must_use]
    pub fn version(&self) -> StateVersion {
        StateVersion {
            generation_id: self.generation_id.clone(),
            revision: self.daemon_revision,
        }
    }

    /// Sets an optional persistence hook (for deterministic concurrency/failure tests).
    pub fn set_persist_hook(&mut self, hook: Option<PersistHook>) {
        self.persist_hook = hook;
    }

    /// Returns a cloned persistence hook if configured.
    #[must_use]
    pub fn persist_hook(&self) -> Option<PersistHook> {
        self.persist_hook.clone()
    }

    /// Serializes the authoritative runtime configuration as TOML alongside its [`StateVersion`].
    ///
    /// # Errors
    /// Returns [`DaemonDbusError::ConfigError`] if TOML serialization fails.
    pub fn get_config_toml(&self) -> Result<(StateVersion, String), DaemonDbusError> {
        let toml_str = toml::to_string_pretty(&self.config)
            .map_err(|e| DaemonDbusError::ConfigError(e.to_string()))?;
        Ok((self.version(), toml_str))
    }

    /// Phase A of `UpdateConfig`: verifies optimistic concurrency (`generation_id`, `revision`)
    /// and prepares derived [`GlobalState`] before disk persistence.
    ///
    /// # Errors
    /// Returns [`DaemonDbusError::StaleRevision`] if `expected_generation_id` or `expected_revision`
    /// does not match the current authoritative state.
    pub fn prepare_config_update(
        &self,
        expected_generation_id: &str,
        expected_revision: u64,
        new_cfg: &VnkeyConfig,
    ) -> Result<(Option<PathBuf>, GlobalState), DaemonDbusError> {
        if expected_generation_id != self.generation_id || expected_revision != self.daemon_revision
        {
            return Err(DaemonDbusError::StaleRevision(format!(
                "expected ({expected_generation_id}, {expected_revision}), current ({}, {})",
                self.generation_id, self.daemon_revision
            )));
        }
        let prepared_global = global_state_from_config(new_cfg);
        Ok((self.config_path.clone(), prepared_global))
    }

    /// Phase C of `UpdateConfig`: infallibly commits a validated & persisted configuration.
    pub fn commit_prepared_config(
        &mut self,
        new_cfg: VnkeyConfig,
        prepared_global: GlobalState,
    ) -> (StateVersion, EmittedChange) {
        self.config = new_cfg;
        self.manager.apply_global_state(prepared_global);
        self.daemon_revision = self.daemon_revision.saturating_add(1);
        let global = self.manager.global_state();
        let change = EmittedChange {
            generation_id: self.generation_id.clone(),
            daemon_revision: self.daemon_revision,
            scope: "global".to_string(),
            context_id: String::new(),
            change_kind: "config_updated".to_string(),
            active_language: global.default_language,
            vietnamese_method: global.default_typing_method,
            enabled: global.global_enabled,
        };
        (self.version(), change)
    }

    /// Prepares a global `SetLanguage` persistence snapshot without mutating runtime state.
    ///
    /// # Errors
    /// Returns [`DaemonDbusError`] if disabled, unsupported, or globally turned off.
    pub fn prepare_global_language_update(
        &self,
        lang_str: &str,
    ) -> Result<(InputLanguage, Option<(PathBuf, VnkeyConfig)>), DaemonDbusError> {
        let lang = parse_language(lang_str)?;
        let global = self.manager.global_state();
        if !global.global_enabled {
            return Err(DaemonDbusError::DaemonDisabled);
        }
        if !global.is_language_enabled(lang) {
            return Err(DaemonDbusError::LanguageDisabled(lang.code().to_string()));
        }
        let persist = self.config_path.as_ref().map(|p| {
            let mut next = self.config.clone();
            next.general.default_language = lang.into();
            (p.clone(), next)
        });
        Ok((lang, persist))
    }

    /// Prepares a global `SetTypingMethod` persistence snapshot without mutating runtime state.
    ///
    /// # Errors
    /// Returns [`DaemonDbusError::InvalidTypingMethod`] if `method_str` is unrecognized.
    pub fn prepare_global_method_update(
        &self,
        method_str: &str,
    ) -> Result<(VietnameseMethod, Option<(PathBuf, VnkeyConfig)>), DaemonDbusError> {
        let method = parse_method(method_str)?;
        let persist = self.config_path.as_ref().map(|p| {
            let mut next = self.config.clone();
            next.general.default_method = ConfigMethod::from(method);
            (p.clone(), next)
        });
        Ok((method, persist))
    }

    /// Prepares a global `SetEnabled` persistence snapshot without mutating runtime state.
    #[must_use]
    pub fn prepare_global_enabled_update(&self, enabled: bool) -> Option<(PathBuf, VnkeyConfig)> {
        self.config_path.as_ref().map(|p| {
            let mut next = self.config.clone();
            next.general.enabled = enabled;
            (p.clone(), next)
        })
    }

    /// Persists a config snapshot using the configured hook (if any) or atomic disk write.
    ///
    /// # Errors
    /// Returns [`DaemonDbusError::ConfigError`] if persistence fails.
    pub fn persist_with_hook(
        hook: Option<&PersistHook>,
        path: &Path,
        config: &VnkeyConfig,
    ) -> Result<(), DaemonDbusError> {
        match hook {
            Some(h) => h(path, config),
            None => Self::persist_config(path, config),
        }
    }

    /// Produces a validated [`DaemonStateSnapshot`] for `context_id` (or global view if `""`).
    ///
    /// # Errors
    /// Returns [`DaemonDbusError::InvalidContext`] if `context_id` is non-empty and unknown.
    pub fn get_state(&self, context_id: &str) -> Result<DaemonStateSnapshot, DaemonDbusError> {
        validate_context_id_allow_empty(context_id)?;
        let global = self.manager.global_state();
        let enabled_languages: Vec<InputLanguage> =
            global.enabled_languages.iter().copied().collect();

        if context_id.is_empty() {
            return Ok(DaemonStateSnapshot {
                generation_id: self.generation_id.clone(),
                global_revision: global.revision,
                context_revision: 0,
                daemon_revision: self.daemon_revision,
                global_enabled: global.global_enabled,
                active_language: global.default_language,
                vietnamese_method: global.default_typing_method,
                context_enabled: global.global_enabled,
                manual_override: false,
                enabled_languages,
                default_language: global.default_language,
                default_typing_method: global.default_typing_method,
            });
        }

        let ctx = self
            .manager
            .context_state(context_id)
            .ok_or_else(|| DaemonDbusError::InvalidContext(context_id.to_string()))?;

        Ok(DaemonStateSnapshot {
            generation_id: self.generation_id.clone(),
            global_revision: global.revision,
            context_revision: ctx.revision,
            daemon_revision: self.daemon_revision,
            global_enabled: global.global_enabled,
            active_language: ctx.active_language,
            vietnamese_method: ctx.vietnamese_method,
            context_enabled: ctx.enabled,
            manual_override: ctx.manual_override,
            enabled_languages,
            default_language: global.default_language,
            default_typing_method: global.default_typing_method,
        })
    }

    /// Switches active language for `context_id` (or global default if `context_id == ""`).
    ///
    /// # Errors
    /// Returns structured [`DaemonDbusError`] on disabled/unsupported language or unknown context.
    pub fn set_language(
        &mut self,
        context_id: &str,
        lang_str: &str,
        manual: bool,
    ) -> Result<(StateVersion, EmittedChange), DaemonDbusError> {
        validate_context_id_allow_empty(context_id)?;
        let lang = parse_language(lang_str)?;

        if !self.manager.global_state().global_enabled {
            return Err(DaemonDbusError::DaemonDisabled);
        }

        if context_id.is_empty() {
            self.manager
                .set_default_language(lang)
                .map_err(map_state_error)?;
            self.config.general.default_language = lang.into();
            self.daemon_revision = self.daemon_revision.saturating_add(1);
            let global = self.manager.global_state();
            let change = EmittedChange {
                generation_id: self.generation_id.clone(),
                daemon_revision: self.daemon_revision,
                scope: "global".to_string(),
                context_id: String::new(),
                change_kind: "language_changed".to_string(),
                active_language: global.default_language,
                vietnamese_method: global.default_typing_method,
                enabled: global.global_enabled,
            };
            return Ok((self.version(), change));
        }

        self.manager
            .switch_language(context_id, lang, manual)
            .map_err(map_state_error)?;
        self.daemon_revision = self.daemon_revision.saturating_add(1);
        let ctx = self
            .manager
            .context_state(context_id)
            .ok_or_else(|| DaemonDbusError::InvalidContext(context_id.to_string()))?;

        let change = EmittedChange {
            generation_id: self.generation_id.clone(),
            daemon_revision: self.daemon_revision,
            scope: "context".to_string(),
            context_id: context_id.to_string(),
            change_kind: "language_changed".to_string(),
            active_language: ctx.active_language,
            vietnamese_method: ctx.vietnamese_method,
            enabled: ctx.enabled,
        };
        Ok((self.version(), change))
    }

    /// Sets the Vietnamese typing method independently of `active_language`.
    ///
    /// # Errors
    /// Returns [`DaemonDbusError`] if `method_str` or `context_id` is invalid.
    pub fn set_typing_method(
        &mut self,
        context_id: &str,
        method_str: &str,
    ) -> Result<(StateVersion, EmittedChange), DaemonDbusError> {
        validate_context_id_allow_empty(context_id)?;
        let method = parse_method(method_str)?;

        if context_id.is_empty() {
            self.manager.set_default_typing_method(method);
            self.config.general.default_method = ConfigMethod::from(method);
            self.daemon_revision = self.daemon_revision.saturating_add(1);
            let global = self.manager.global_state();
            let change = EmittedChange {
                generation_id: self.generation_id.clone(),
                daemon_revision: self.daemon_revision,
                scope: "global".to_string(),
                context_id: String::new(),
                change_kind: "method_changed".to_string(),
                active_language: global.default_language,
                vietnamese_method: global.default_typing_method,
                enabled: global.global_enabled,
            };
            return Ok((self.version(), change));
        }

        self.manager
            .switch_typing_method(context_id, method)
            .map_err(map_state_error)?;
        self.daemon_revision = self.daemon_revision.saturating_add(1);
        let ctx = self
            .manager
            .context_state(context_id)
            .ok_or_else(|| DaemonDbusError::InvalidContext(context_id.to_string()))?;

        let change = EmittedChange {
            generation_id: self.generation_id.clone(),
            daemon_revision: self.daemon_revision,
            scope: "context".to_string(),
            context_id: context_id.to_string(),
            change_kind: "method_changed".to_string(),
            active_language: ctx.active_language,
            vietnamese_method: ctx.vietnamese_method,
            enabled: ctx.enabled,
        };
        Ok((self.version(), change))
    }

    /// Enables or disables VNKey globally (`context_id == ""`) or for a specific context.
    ///
    /// Never deletes persistent configuration when disabling.
    ///
    /// # Errors
    /// Returns [`DaemonDbusError::InvalidContext`] if `context_id` is non-empty and unknown.
    pub fn set_enabled(
        &mut self,
        context_id: &str,
        enabled: bool,
    ) -> Result<(StateVersion, EmittedChange), DaemonDbusError> {
        validate_context_id_allow_empty(context_id)?;

        if context_id.is_empty() {
            self.manager.set_global_enabled(enabled);
            self.config.general.enabled = enabled;
            // Propagate global toggle to active contexts without dropping their language/method.
            for id in self.manager.context_ids() {
                let _ = self.manager.set_context_enabled(&id, enabled);
            }
            self.daemon_revision = self.daemon_revision.saturating_add(1);
            let global = self.manager.global_state();
            let change = EmittedChange {
                generation_id: self.generation_id.clone(),
                daemon_revision: self.daemon_revision,
                scope: "global".to_string(),
                context_id: String::new(),
                change_kind: "enabled_changed".to_string(),
                active_language: global.default_language,
                vietnamese_method: global.default_typing_method,
                enabled: global.global_enabled,
            };
            return Ok((self.version(), change));
        }

        self.manager
            .set_context_enabled(context_id, enabled)
            .map_err(map_state_error)?;
        self.daemon_revision = self.daemon_revision.saturating_add(1);
        let ctx = self
            .manager
            .context_state(context_id)
            .ok_or_else(|| DaemonDbusError::InvalidContext(context_id.to_string()))?;

        let change = EmittedChange {
            generation_id: self.generation_id.clone(),
            daemon_revision: self.daemon_revision,
            scope: "context".to_string(),
            context_id: context_id.to_string(),
            change_kind: "enabled_changed".to_string(),
            active_language: ctx.active_language,
            vietnamese_method: ctx.vietnamese_method,
            enabled: ctx.enabled,
        };
        Ok((self.version(), change))
    }

    /// Registers or focuses an `InputContext` with an optional `application_id`.
    ///
    /// Never treats `context_id` as `application_id`.
    ///
    /// # Errors
    /// Returns [`DaemonDbusError::InvalidArgument`] if `context_id` or `application_id` is invalid.
    pub fn notify_focus(
        &mut self,
        context_id: &str,
        application_id: &str,
    ) -> Result<(DaemonStateSnapshot, Option<EmittedChange>), DaemonDbusError> {
        validate_context_id_nonempty(context_id)?;
        validate_app_id(application_id)?;

        let app_opt = if application_id.trim().is_empty() {
            None
        } else {
            Some(application_id.trim())
        };

        let is_new = self.manager.context_state(context_id).is_none();
        let prev_rev = self
            .manager
            .context_state(context_id)
            .map_or(0, |c| c.revision);

        if is_new {
            self.manager
                .create_context(context_id, app_opt)
                .map_err(map_state_error)?;
        } else {
            self.manager
                .focus_context(context_id, app_opt)
                .map_err(map_state_error)?;
        }

        let ctx = self
            .manager
            .context_state(context_id)
            .ok_or_else(|| DaemonDbusError::InvalidContext(context_id.to_string()))?;

        let change = if is_new || ctx.revision != prev_rev {
            self.daemon_revision = self.daemon_revision.saturating_add(1);
            Some(EmittedChange {
                generation_id: self.generation_id.clone(),
                daemon_revision: self.daemon_revision,
                scope: "context".to_string(),
                context_id: context_id.to_string(),
                change_kind: if is_new {
                    "context_created".to_string()
                } else {
                    "focus_changed".to_string()
                },
                active_language: ctx.active_language,
                vietnamese_method: ctx.vietnamese_method,
                enabled: ctx.enabled,
            })
        } else {
            None
        };

        let snapshot = self.get_state(context_id)?;
        Ok((snapshot, change))
    }

    /// Destroys a stale `InputContext`.
    ///
    /// # Errors
    /// Returns [`DaemonDbusError::InvalidContext`] if unknown.
    pub fn destroy_context(
        &mut self,
        context_id: &str,
    ) -> Result<(StateVersion, EmittedChange), DaemonDbusError> {
        validate_context_id_nonempty(context_id)?;
        self.manager
            .destroy_context(context_id)
            .map_err(map_state_error)?;
        self.daemon_revision = self.daemon_revision.saturating_add(1);
        let global = self.manager.global_state();
        let change = EmittedChange {
            generation_id: self.generation_id.clone(),
            daemon_revision: self.daemon_revision,
            scope: "context".to_string(),
            context_id: context_id.to_string(),
            change_kind: "context_destroyed".to_string(),
            active_language: global.default_language,
            vietnamese_method: global.default_typing_method,
            enabled: global.global_enabled,
        };
        Ok((self.version(), change))
    }

    /// Clones the current config and target path so disk persistence runs outside any mutex lock.
    #[must_use]
    pub fn pending_config_save(&self) -> Option<(PathBuf, VnkeyConfig)> {
        self.config_path
            .as_ref()
            .map(|p| (p.clone(), self.config.clone()))
    }

    /// Persists a config snapshot to disk atomically (call outside locks).
    ///
    /// # Errors
    /// Returns [`DaemonDbusError::ConfigError`] if saving fails (runtime state stays intact).
    pub fn persist_config(path: &Path, config: &VnkeyConfig) -> Result<(), DaemonDbusError> {
        save_config_atomic(path, config).map_err(|e| DaemonDbusError::ConfigError(e.to_string()))
    }
}

fn validate_context_id_allow_empty(id: &str) -> Result<(), DaemonDbusError> {
    if id.is_empty() {
        return Ok(());
    }
    validate_context_id_nonempty(id)
}

fn validate_context_id_nonempty(id: &str) -> Result<(), DaemonDbusError> {
    if id.is_empty() || id.len() > 128 {
        return Err(DaemonDbusError::InvalidArgument(
            "context_id must be 1..=128 bytes".into(),
        ));
    }
    if !id
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
    {
        return Err(DaemonDbusError::InvalidArgument(
            "context_id contains disallowed characters".into(),
        ));
    }
    Ok(())
}

fn validate_app_id(id: &str) -> Result<(), DaemonDbusError> {
    if id.len() > 256 || id.chars().any(char::is_control) {
        return Err(DaemonDbusError::InvalidArgument(
            "application_id exceeds 256 bytes or contains control characters".into(),
        ));
    }
    Ok(())
}

fn parse_language(raw: &str) -> Result<InputLanguage, DaemonDbusError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "vn" | "vi" | "vietnamese" => Ok(InputLanguage::Vn),
        "en" | "english" => Ok(InputLanguage::En),
        "jp" | "ja" | "japanese" => Ok(InputLanguage::Jp),
        "kr" | "ko" | "korean" => Ok(InputLanguage::Kr),
        "cn" | "zh" | "chinese" => Ok(InputLanguage::Cn),
        _ => Err(DaemonDbusError::UnsupportedLanguage(raw.to_string())),
    }
}

fn parse_method(raw: &str) -> Result<VietnameseMethod, DaemonDbusError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "telex" => Ok(VietnameseMethod::Telex),
        "vni" => Ok(VietnameseMethod::Vni),
        "viqr" => Ok(VietnameseMethod::Viqr),
        "custom" => Ok(VietnameseMethod::Custom),
        _ => Err(DaemonDbusError::InvalidTypingMethod(raw.to_string())),
    }
}

fn map_state_error(err: StateError) -> DaemonDbusError {
    match err {
        StateError::DisabledLanguage(l) => DaemonDbusError::LanguageDisabled(l.code().to_string()),
        StateError::ContextNotFound(id) => DaemonDbusError::InvalidContext(id),
        other => DaemonDbusError::InvalidArgument(other.to_string()),
    }
}
