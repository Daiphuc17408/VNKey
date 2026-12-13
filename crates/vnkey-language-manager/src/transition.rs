//! Validated state transitions, event emission, and language switching engine.

use std::collections::HashMap;

use thiserror::Error;
use vnkey_core::{InputLanguage, VietnameseMethod};

use crate::context_state::InputContextState;
use crate::global_state::GlobalState;

/// Errors produced by invalid state transitions in [`LanguageManager`].
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum StateError {
    /// Attempted to select a language that is currently disabled.
    #[error("language {0:?} is disabled")]
    DisabledLanguage(InputLanguage),
    /// Attempted to disable the only remaining enabled language.
    #[error("cannot disable the last enabled language ({0:?})")]
    CannotDisableLastLanguage(InputLanguage),
    /// Attempted to disable the active global default language without changing default first.
    #[error("cannot disable the global default language ({0:?})")]
    CannotDisableDefaultLanguage(InputLanguage),
    /// Referenced an unknown `InputContext`.
    #[error("input context '{0}' not found")]
    ContextNotFound(String),
    /// Attempted to create a context with an ID that already exists.
    #[error("input context '{0}' already exists")]
    ContextAlreadyExists(String),
    /// Context ID was empty or invalid.
    #[error("context_id cannot be empty")]
    EmptyContextId,
}

/// Event emitted on every validated state mutation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StateChangedEvent {
    /// `GlobalState` was updated.
    GlobalUpdated {
        /// New global revision.
        revision: u64,
    },
    /// A new `InputContextState` was created.
    ContextCreated {
        /// Context identifier.
        context_id: String,
        /// Initial context revision.
        revision: u64,
    },
    /// An existing `InputContextState` was mutated.
    ContextUpdated {
        /// Context identifier.
        context_id: String,
        /// Active language after transition.
        active_language: InputLanguage,
        /// Preserved Vietnamese typing method.
        vietnamese_method: VietnameseMethod,
        /// Enabled state.
        enabled: bool,
        /// Manual override flag.
        manual_override: bool,
        /// New context revision.
        revision: u64,
    },
    /// An `InputContextState` was destroyed.
    ContextDestroyed {
        /// Destroyed context identifier.
        context_id: String,
    },
}

/// Central pure-Rust language state machine managing `GlobalState` and per-context states.
#[derive(Debug, Default)]
pub struct LanguageManager {
    global: GlobalState,
    contexts: HashMap<String, InputContextState>,
    language_history: Vec<InputLanguage>,
    events: Vec<StateChangedEvent>,
}

impl LanguageManager {
    /// Creates a new [`LanguageManager`] with default [`GlobalState`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a [`LanguageManager`] seeded with an explicit [`GlobalState`].
    #[must_use]
    pub fn with_global_state(global: GlobalState) -> Self {
        Self {
            global,
            contexts: HashMap::new(),
            language_history: Vec::new(),
            events: Vec::new(),
        }
    }

    /// Returns a read-only reference to [`GlobalState`].
    #[must_use]
    pub const fn global_state(&self) -> &GlobalState {
        &self.global
    }

    /// Returns a read-only reference to an [`InputContextState`] by ID.
    #[must_use]
    pub fn context_state(&self, context_id: &str) -> Option<&InputContextState> {
        self.contexts.get(context_id)
    }

    /// Returns the language switch history (most recent last).
    #[must_use]
    pub fn language_history(&self) -> &[InputLanguage] {
        &self.language_history
    }

    /// Drains all pending [`StateChangedEvent`]s emitted since the last drain.
    pub fn drain_events(&mut self) -> Vec<StateChangedEvent> {
        std::mem::take(&mut self.events)
    }

    /// Enables a language in [`GlobalState`].
    pub fn enable_language(&mut self, lang: InputLanguage) -> u64 {
        self.global.enabled_languages.insert(lang);
        let rev = self.global.bump_revision();
        self.events
            .push(StateChangedEvent::GlobalUpdated { revision: rev });
        rev
    }

    /// Disables a language in [`GlobalState`].
    ///
    /// # Errors
    /// Returns [`StateError::CannotDisableDefaultLanguage`] if `lang` is the global default,
    /// or [`StateError::CannotDisableLastLanguage`] if it is the last enabled language.
    pub fn disable_language(&mut self, lang: InputLanguage) -> Result<u64, StateError> {
        if self.global.default_language == lang {
            return Err(StateError::CannotDisableDefaultLanguage(lang));
        }
        if self.global.enabled_languages.len() <= 1 && self.global.enabled_languages.contains(&lang)
        {
            return Err(StateError::CannotDisableLastLanguage(lang));
        }
        self.global.enabled_languages.remove(&lang);
        let rev = self.global.bump_revision();
        self.events
            .push(StateChangedEvent::GlobalUpdated { revision: rev });
        Ok(rev)
    }

    /// Sets the global default language (must be enabled).
    ///
    /// # Errors
    /// Returns [`StateError::DisabledLanguage`] if `lang` is disabled.
    pub fn set_default_language(&mut self, lang: InputLanguage) -> Result<u64, StateError> {
        if !self.global.is_language_enabled(lang) {
            return Err(StateError::DisabledLanguage(lang));
        }
        self.global.default_language = lang;
        let rev = self.global.bump_revision();
        self.events
            .push(StateChangedEvent::GlobalUpdated { revision: rev });
        Ok(rev)
    }

    /// Enables or disables VNKey globally and increments global revision.
    pub fn set_global_enabled(&mut self, enabled: bool) -> u64 {
        self.global.global_enabled = enabled;
        let rev = self.global.bump_revision();
        self.events
            .push(StateChangedEvent::GlobalUpdated { revision: rev });
        rev
    }

    /// Returns a list of all active context IDs.
    #[must_use]
    pub fn context_ids(&self) -> Vec<String> {
        self.contexts.keys().cloned().collect()
    }

    /// Sets the global default Vietnamese typing method.
    pub fn set_default_typing_method(&mut self, method: VietnameseMethod) -> u64 {
        self.global.default_typing_method = method;
        let rev = self.global.bump_revision();
        self.events
            .push(StateChangedEvent::GlobalUpdated { revision: rev });
        rev
    }

    /// Registers or updates an application language profile.
    ///
    /// # Errors
    /// Returns [`StateError::DisabledLanguage`] if `lang` is disabled.
    pub fn set_app_profile(
        &mut self,
        app_id: &str,
        lang: InputLanguage,
    ) -> Result<u64, StateError> {
        if !self.global.is_language_enabled(lang) {
            return Err(StateError::DisabledLanguage(lang));
        }
        if let Some(normalized) = GlobalState::normalize_app_id(app_id) {
            self.global.app_profiles.insert(normalized, lang);
            let rev = self.global.bump_revision();
            self.events
                .push(StateChangedEvent::GlobalUpdated { revision: rev });
            Ok(rev)
        } else {
            Ok(self.global.revision)
        }
    }

    /// Creates a new [`InputContextState`], inheriting application profile or global default.
    ///
    /// # Errors
    /// Returns [`StateError::EmptyContextId`] or [`StateError::ContextAlreadyExists`].
    pub fn create_context(
        &mut self,
        context_id: &str,
        application_id: Option<&str>,
    ) -> Result<&InputContextState, StateError> {
        if context_id.trim().is_empty() {
            return Err(StateError::EmptyContextId);
        }
        if self.contexts.contains_key(context_id) {
            return Err(StateError::ContextAlreadyExists(context_id.to_string()));
        }

        let normalized_app = application_id.and_then(GlobalState::normalize_app_id);
        let initial_lang = self
            .global
            .resolve_profile_language(normalized_app.as_deref())
            .unwrap_or(self.global.default_language);

        let ctx = InputContextState::new(
            context_id,
            normalized_app,
            initial_lang,
            self.global.default_typing_method,
            self.global.global_enabled,
        );
        let rev = ctx.revision;
        self.contexts.insert(context_id.to_string(), ctx);
        self.events.push(StateChangedEvent::ContextCreated {
            context_id: context_id.to_string(),
            revision: rev,
        });

        self.contexts
            .get(context_id)
            .ok_or_else(|| StateError::ContextNotFound(context_id.to_string()))
    }

    /// Destroys an existing [`InputContextState`] and emits [`StateChangedEvent::ContextDestroyed`].
    ///
    /// # Errors
    /// Returns [`StateError::ContextNotFound`] if `context_id` does not exist.
    pub fn destroy_context(&mut self, context_id: &str) -> Result<(), StateError> {
        if self.contexts.remove(context_id).is_none() {
            return Err(StateError::ContextNotFound(context_id.to_string()));
        }
        self.events.push(StateChangedEvent::ContextDestroyed {
            context_id: context_id.to_string(),
        });
        Ok(())
    }

    /// Switches active language for `context_id`, preserving `vietnamese_method`.
    ///
    /// # Errors
    /// Returns [`StateError::DisabledLanguage`] if `lang` is disabled, or
    /// [`StateError::ContextNotFound`] if `context_id` is unknown.
    pub fn switch_language(
        &mut self,
        context_id: &str,
        lang: InputLanguage,
        manual: bool,
    ) -> Result<u64, StateError> {
        if !self.global.is_language_enabled(lang) {
            return Err(StateError::DisabledLanguage(lang));
        }

        let ctx = self
            .contexts
            .get_mut(context_id)
            .ok_or_else(|| StateError::ContextNotFound(context_id.to_string()))?;

        let prev = ctx.active_language;
        ctx.active_language = lang;
        if manual {
            ctx.manual_override = true;
        }
        let rev = ctx.bump_revision();

        if prev != lang {
            self.language_history.push(prev);
        }

        self.events.push(StateChangedEvent::ContextUpdated {
            context_id: context_id.to_string(),
            active_language: ctx.active_language,
            vietnamese_method: ctx.vietnamese_method,
            enabled: ctx.enabled,
            manual_override: ctx.manual_override,
            revision: rev,
        });

        Ok(rev)
    }

    /// Cycles to the next enabled language in deterministic enum order.
    ///
    /// # Errors
    /// Returns [`StateError::ContextNotFound`] if `context_id` is unknown.
    pub fn cycle_language(&mut self, context_id: &str) -> Result<InputLanguage, StateError> {
        let current = self
            .contexts
            .get(context_id)
            .ok_or_else(|| StateError::ContextNotFound(context_id.to_string()))?
            .active_language;

        let enabled: Vec<InputLanguage> = self.global.enabled_languages.iter().copied().collect();
        let next = if let Some(pos) = enabled.iter().position(|&l| l == current) {
            enabled[(pos + 1) % enabled.len()]
        } else {
            self.global.default_language
        };

        self.switch_language(context_id, next, true)?;
        Ok(next)
    }

    /// Switches Vietnamese typing method independently of `active_language`.
    ///
    /// # Errors
    /// Returns [`StateError::ContextNotFound`] if `context_id` is unknown.
    pub fn switch_typing_method(
        &mut self,
        context_id: &str,
        method: VietnameseMethod,
    ) -> Result<u64, StateError> {
        let ctx = self
            .contexts
            .get_mut(context_id)
            .ok_or_else(|| StateError::ContextNotFound(context_id.to_string()))?;

        ctx.vietnamese_method = method;
        let rev = ctx.bump_revision();

        self.events.push(StateChangedEvent::ContextUpdated {
            context_id: context_id.to_string(),
            active_language: ctx.active_language,
            vietnamese_method: ctx.vietnamese_method,
            enabled: ctx.enabled,
            manual_override: ctx.manual_override,
            revision: rev,
        });

        Ok(rev)
    }

    /// Enables or disables VNKey processing for `context_id`.
    ///
    /// # Errors
    /// Returns [`StateError::ContextNotFound`] if `context_id` is unknown.
    pub fn set_context_enabled(
        &mut self,
        context_id: &str,
        enabled: bool,
    ) -> Result<u64, StateError> {
        let ctx = self
            .contexts
            .get_mut(context_id)
            .ok_or_else(|| StateError::ContextNotFound(context_id.to_string()))?;

        ctx.enabled = enabled;
        let rev = ctx.bump_revision();

        self.events.push(StateChangedEvent::ContextUpdated {
            context_id: context_id.to_string(),
            active_language: ctx.active_language,
            vietnamese_method: ctx.vietnamese_method,
            enabled: ctx.enabled,
            manual_override: ctx.manual_override,
            revision: rev,
        });

        Ok(rev)
    }

    /// Updates focus / application identity for `context_id`.
    ///
    /// Priority: `Manual Override > Application Profile > Global Default`.
    /// Preserves `vietnamese_method` across any automatic profile switch.
    ///
    /// # Errors
    /// Returns [`StateError::ContextNotFound`] if `context_id` is unknown.
    pub fn focus_context(
        &mut self,
        context_id: &str,
        application_id: Option<&str>,
    ) -> Result<u64, StateError> {
        let normalized_app = application_id.and_then(GlobalState::normalize_app_id);
        let profile_lang = self
            .global
            .resolve_profile_language(normalized_app.as_deref());
        let default_lang = self.global.default_language;

        let ctx = self
            .contexts
            .get_mut(context_id)
            .ok_or_else(|| StateError::ContextNotFound(context_id.to_string()))?;

        let app_changed = ctx.application_id != normalized_app;
        ctx.application_id = normalized_app;

        if !ctx.manual_override {
            let target = profile_lang.unwrap_or(default_lang);
            if ctx.active_language != target || app_changed {
                ctx.active_language = target;
                let rev = ctx.bump_revision();
                self.events.push(StateChangedEvent::ContextUpdated {
                    context_id: context_id.to_string(),
                    active_language: ctx.active_language,
                    vietnamese_method: ctx.vietnamese_method,
                    enabled: ctx.enabled,
                    manual_override: ctx.manual_override,
                    revision: rev,
                });
                return Ok(rev);
            }
        }

        Ok(ctx.revision)
    }

    /// Clears `manual_override` on `context_id` and re-applies profile or global default.
    ///
    /// # Errors
    /// Returns [`StateError::ContextNotFound`] if `context_id` is unknown.
    pub fn clear_manual_override(&mut self, context_id: &str) -> Result<u64, StateError> {
        let ctx_app = self
            .contexts
            .get(context_id)
            .ok_or_else(|| StateError::ContextNotFound(context_id.to_string()))?
            .application_id
            .clone();

        let target = self
            .global
            .resolve_profile_language(ctx_app.as_deref())
            .unwrap_or(self.global.default_language);

        let ctx = self
            .contexts
            .get_mut(context_id)
            .ok_or_else(|| StateError::ContextNotFound(context_id.to_string()))?;

        ctx.manual_override = false;
        ctx.active_language = target;
        let rev = ctx.bump_revision();

        self.events.push(StateChangedEvent::ContextUpdated {
            context_id: context_id.to_string(),
            active_language: ctx.active_language,
            vietnamese_method: ctx.vietnamese_method,
            enabled: ctx.enabled,
            manual_override: ctx.manual_override,
            revision: rev,
        });

        Ok(rev)
    }

    /// Restores the most recent enabled language from `language_history`.
    ///
    /// # Errors
    /// Returns [`StateError::ContextNotFound`] if `context_id` is unknown.
    pub fn restore_last_language(
        &mut self,
        context_id: &str,
    ) -> Result<Option<InputLanguage>, StateError> {
        while let Some(lang) = self.language_history.pop() {
            if self.global.is_language_enabled(lang) {
                self.switch_language(context_id, lang, true)?;
                return Ok(Some(lang));
            }
        }
        if !self.contexts.contains_key(context_id) {
            return Err(StateError::ContextNotFound(context_id.to_string()));
        }
        Ok(None)
    }
    /// Replaces [`GlobalState`] infallibly after validation and reconciles active contexts.
    ///
    /// Contexts whose active language is no longer enabled fall back to the new default language.
    pub fn apply_global_state(&mut self, mut next: GlobalState) -> u64 {
        let rev = self.global.revision.saturating_add(1);
        next.revision = rev;
        self.global = next;

        for ctx in self.contexts.values_mut() {
            ctx.enabled = self.global.global_enabled;
            if !self.global.is_language_enabled(ctx.active_language) {
                ctx.active_language = self.global.default_language;
                ctx.manual_override = false;
            }
            ctx.bump_revision();
        }

        self.events
            .push(StateChangedEvent::GlobalUpdated { revision: rev });
        rev
    }
}
