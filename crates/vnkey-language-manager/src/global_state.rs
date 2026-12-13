//! Global VNKey defaults, enabled languages, application profiles, and global revision.

use std::collections::{BTreeSet, HashMap};

use vnkey_core::{InputLanguage, VietnameseMethod};

/// Authoritative global defaults and policy for VNKey.
///
/// `revision` increments monotonically only on validated global state mutations
/// and never per keystroke.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlobalState {
    /// Default active language for new contexts without an application profile.
    pub default_language: InputLanguage,
    /// Default Vietnamese typing method.
    pub default_typing_method: VietnameseMethod,
    /// Set of currently enabled languages. Disabled languages cannot be selected.
    pub enabled_languages: BTreeSet<InputLanguage>,
    /// Global enabled/disabled toggle.
    pub global_enabled: bool,
    /// Optional per-application language preferences (`app_id -> InputLanguage`).
    pub app_profiles: HashMap<String, InputLanguage>,
    /// Monotonically increasing revision for global configuration/state changes.
    pub revision: u64,
}

impl Default for GlobalState {
    fn default() -> Self {
        let mut enabled_languages = BTreeSet::new();
        enabled_languages.insert(InputLanguage::Vn);
        enabled_languages.insert(InputLanguage::En);

        Self {
            default_language: InputLanguage::Vn,
            default_typing_method: VietnameseMethod::Telex,
            enabled_languages,
            global_enabled: true,
            app_profiles: HashMap::new(),
            revision: 1,
        }
    }
}

impl GlobalState {
    /// Returns `true` if `lang` is currently enabled.
    #[must_use]
    pub fn is_language_enabled(&self, lang: InputLanguage) -> bool {
        self.enabled_languages.contains(&lang)
    }

    /// Normalizes an application identifier for profile lookup.
    #[must_use]
    pub fn normalize_app_id(app_id: &str) -> Option<String> {
        let trimmed = app_id.trim().to_ascii_lowercase();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        }
    }

    /// Resolves the preferred language for an `application_id` if a profile exists
    /// and that language is currently enabled.
    #[must_use]
    pub fn resolve_profile_language(&self, application_id: Option<&str>) -> Option<InputLanguage> {
        let app_id = application_id.and_then(Self::normalize_app_id)?;
        let lang = self.app_profiles.get(&app_id).copied()?;
        if self.is_language_enabled(lang) {
            Some(lang)
        } else {
            None
        }
    }

    /// Increments `revision` monotonically.
    pub(crate) fn bump_revision(&mut self) -> u64 {
        self.revision = self.revision.saturating_add(1);
        self.revision
    }
}
