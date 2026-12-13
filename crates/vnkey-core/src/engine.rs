//! Core input language definitions, errors, and extensible `InputEngine` trait.

use thiserror::Error;

use crate::action::EngineAction;
use crate::engines::custom::CustomRuleSet;
use crate::engines::{EnglishEngine, TelexEngine, ViqrEngine, VniEngine};
use std::collections::BTreeMap;

use crate::key_event::{KeyCode, KeyEvent};
use crate::unicode::{NormalizationForm, ToneStyle, decompose_vowel, normalize, to_nfc};

/// Supported input languages in VNKey.
///
/// MVP actively implements `Vn` and `En`; `Jp`, `Kr`, and `Cn` are defined for
/// future engine integration without modifying core abstractions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum InputLanguage {
    /// Vietnamese (`VN`).
    Vn,
    /// English (`EN`).
    En,
    /// Japanese (`JP`, future expansion).
    Jp,
    /// Korean (`KR`, future expansion).
    Kr,
    /// Chinese (`CN`, future expansion).
    Cn,
}

impl InputLanguage {
    /// Short display code used by the status indicator (`VN`, `EN`, `JP`, `KR`, `CN`).
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Vn => "VN",
            Self::En => "EN",
            Self::Jp => "JP",
            Self::Kr => "KR",
            Self::Cn => "CN",
        }
    }

    /// Full human-readable language name.
    #[must_use]
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Vn => "Vietnamese",
            Self::En => "English",
            Self::Jp => "Japanese",
            Self::Kr => "Korean",
            Self::Cn => "Chinese",
        }
    }
}

/// Vietnamese typing method.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum VietnameseMethod {
    /// Telex input method (`aa`, `aw`, `ee`, `oo`, `ow`, `uw`, `dd`, `s/f/r/x/j`).
    #[default]
    Telex,
    /// VNI input method (`1-5` tones, `6` circumflex, `7` horn, `8` breve, `9` đ).
    Vni,
    /// VIQR input method (`^`, `(`, `+`, `dd`, `'`, `` ` ``, `?`, `~`, `.`).
    Viqr,
    /// User-defined custom typing rules.
    Custom,
}

impl VietnameseMethod {
    /// Human-readable typing method name.
    #[must_use]
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Telex => "Telex",
            Self::Vni => "VNI",
            Self::Viqr => "VIQR",
            Self::Custom => "Custom",
        }
    }
}

/// Errors returned by [`InputEngine`] operations.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum EngineError {
    /// The requested language does not yet have an active engine implementation.
    #[error("input engine for language {0:?} is not implemented in this version")]
    UnsupportedLanguage(InputLanguage),
    /// The engine encountered an invalid internal state transition.
    #[error("invalid engine state: {0}")]
    InvalidState(String),
}

/// Extensible input-processing abstraction for all VNKey language engines.
///
/// Implementations are accessed sequentially from a single thread per `InputContext`
/// and must never share mutable composition state across contexts.
pub trait InputEngine: Send {
    /// Returns the language handled by this engine.
    fn language(&self) -> InputLanguage;

    /// Processes a single key event and returns an explicit [`EngineAction`].
    ///
    /// # Errors
    /// Returns [`EngineError`] if the engine cannot process the event cleanly.
    fn process_key(&mut self, event: &KeyEvent) -> Result<EngineAction, EngineError>;

    /// Undoes the last composition transformation, restoring raw ASCII input if active.
    ///
    /// # Errors
    /// Returns [`EngineError`] if undo fails.
    fn undo(&mut self) -> Result<EngineAction, EngineError>;

    /// Resets any active composition buffer without modifying already-committed text.
    ///
    /// # Errors
    /// Returns [`EngineError`] if reset fails.
    fn reset(&mut self) -> Result<EngineAction, EngineError>;

    /// Commits any pending preedit text (e.g. on focus loss) and clears the buffer.
    ///
    /// Returns `Ok(None)` when no composition is active, ensuring no double-commit occurs.
    ///
    /// # Errors
    /// Returns [`EngineError`] if committing fails.
    fn commit_pending(&mut self) -> Result<Option<String>, EngineError>;

    /// Returns the current preedit string.
    fn preedit(&self) -> &str;

    /// Returns the raw ASCII keystrokes for the active composition.
    fn raw_ascii(&self) -> &str;

    /// Returns the current cursor position in grapheme clusters.
    fn cursor_grapheme(&self) -> usize;

    /// Returns `true` if a composition is currently in progress.
    fn is_composing(&self) -> bool;

    /// Sets the Unicode normalization form (`Nfc` or `Nfd`) for preedit and commit output.
    fn set_normalization(&mut self, form: NormalizationForm);

    /// Sets the Vietnamese tone placement style (`New` vs `Old`).
    fn set_tone_style(&mut self, _style: ToneStyle) {}
}

/// High-level engine controller for a single `InputContext`.
///
/// Owns the active [`InputEngine`] implementation and handles mode switching
/// cleanly while keeping composition state isolated per context.
pub struct VnkeyEngine {
    inner: Box<dyn InputEngine>,
    vietnamese_method: VietnameseMethod,
    custom_rules: CustomRuleSet,
    normalization: NormalizationForm,
    tone_style: ToneStyle,
    english_auto_restore: bool,
    macros: BTreeMap<String, String>,
    enabled: bool,
}

impl VnkeyEngine {
    /// Creates a new per-context engine with the given language and Vietnamese typing method.
    ///
    /// # Errors
    /// Returns [`EngineError::UnsupportedLanguage`] if `language` is not supported in MVP.
    pub fn new(
        language: InputLanguage,
        vietnamese_method: VietnameseMethod,
    ) -> Result<Self, EngineError> {
        let custom_rules = CustomRuleSet::default();
        let normalization = NormalizationForm::Nfc;
        let inner = build_engine(language, vietnamese_method, &custom_rules, normalization)?;
        Ok(Self {
            inner,
            vietnamese_method,
            custom_rules,
            normalization,
            tone_style: ToneStyle::New,
            english_auto_restore: true,
            macros: BTreeMap::new(),
            enabled: true,
        })
    }

    /// Creates a new engine with custom Vietnamese typing rules.
    ///
    /// # Errors
    /// Returns [`EngineError::UnsupportedLanguage`] if `language` is not supported in MVP.
    pub fn with_custom_rules(
        language: InputLanguage,
        vietnamese_method: VietnameseMethod,
        custom_rules: CustomRuleSet,
    ) -> Result<Self, EngineError> {
        let normalization = NormalizationForm::Nfc;
        let inner = build_engine(language, vietnamese_method, &custom_rules, normalization)?;
        Ok(Self {
            inner,
            vietnamese_method,
            custom_rules,
            normalization,
            tone_style: ToneStyle::New,
            english_auto_restore: true,
            macros: BTreeMap::new(),
            enabled: true,
        })
    }

    /// Returns the active input language.
    #[must_use]
    pub fn language(&self) -> InputLanguage {
        self.inner.language()
    }

    /// Returns the preserved Vietnamese typing method.
    #[must_use]
    pub const fn vietnamese_method(&self) -> VietnameseMethod {
        self.vietnamese_method
    }

    /// Returns whether input processing is enabled.
    #[must_use]
    pub const fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Enables or disables input processing. When disabled, pending composition is reset.
    pub fn set_enabled(&mut self, enabled: bool) -> Result<Option<String>, EngineError> {
        self.enabled = enabled;
        if !enabled {
            self.inner.commit_pending()
        } else {
            Ok(None)
        }
    }

    /// Switches active language and/or Vietnamese typing method, committing any pending preedit first.
    ///
    /// # Errors
    /// Returns [`EngineError::UnsupportedLanguage`] if `language` has no engine implementation.
    pub fn set_mode(
        &mut self,
        language: InputLanguage,
        vietnamese_method: VietnameseMethod,
    ) -> Result<Option<String>, EngineError> {
        let pending = self.inner.commit_pending()?;
        let mut new_engine = build_engine(
            language,
            vietnamese_method,
            &self.custom_rules,
            self.normalization,
        )?;
        new_engine.set_tone_style(self.tone_style);
        self.inner = new_engine;
        self.vietnamese_method = vietnamese_method;
        Ok(pending)
    }

    /// Sets Unicode normalization form (`Nfc` or `Nfd`).
    pub fn set_normalization(&mut self, form: NormalizationForm) {
        self.normalization = form;
        self.inner.set_normalization(form);
    }

    /// Sets the Vietnamese tone placement style (`New` for `hoà`, `Old` for `hòa`).
    pub fn set_tone_style(&mut self, style: ToneStyle) {
        self.tone_style = style;
        self.inner.set_tone_style(style);
    }

    /// Enables or disables automatic raw-ASCII restore for non-Vietnamese English words.
    pub const fn set_english_auto_restore(&mut self, enabled: bool) {
        self.english_auto_restore = enabled;
    }

    /// Updates text expansion macros (`trigger -> expansion`) in memory.
    pub fn set_macros(&mut self, macros: BTreeMap<String, String>) {
        self.macros = macros;
    }

    /// Returns the currently configured text expansion macros.
    #[must_use]
    pub const fn macros(&self) -> &BTreeMap<String, String> {
        &self.macros
    }

    /// Updates custom Vietnamese typing rules, rebuilding the active `Custom` engine if needed.
    ///
    /// # Errors
    /// Returns [`EngineError`] if committing pending preedit or rebuilding the engine fails.
    pub fn set_custom_rules(
        &mut self,
        rules: CustomRuleSet,
    ) -> Result<Option<String>, EngineError> {
        if self.custom_rules == rules {
            return Ok(None);
        }
        self.custom_rules = rules;
        if self.inner.language() == InputLanguage::Vn
            && self.vietnamese_method == VietnameseMethod::Custom
        {
            let pending = self.inner.commit_pending()?;
            let mut next = build_engine(
                InputLanguage::Vn,
                VietnameseMethod::Custom,
                &self.custom_rules,
                self.normalization,
            )?;
            next.set_tone_style(self.tone_style);
            self.inner = next;
            Ok(pending)
        } else {
            Ok(None)
        }
    }

    /// Returns `true` if the active engine currently has an in-progress composition.
    #[must_use]
    pub fn is_composing(&self) -> bool {
        self.inner.is_composing()
    }

    /// Processes a single key event.
    ///
    /// When disabled, all events return [`EngineAction::Forward`].
    ///
    /// # Errors
    /// Propagates any [`EngineError`] from the active engine.
    pub fn process_key(&mut self, event: &KeyEvent) -> Result<EngineAction, EngineError> {
        if !self.enabled {
            return Ok(EngineAction::Forward);
        }
        if !event.is_release
            && !event.modifiers.has_command_modifier()
            && self.inner.is_composing()
            && matches!(event.code, KeyCode::Space | KeyCode::Enter | KeyCode::Tab)
        {
            if !self.macros.is_empty() {
                let matched = self
                    .macros
                    .get(self.inner.preedit())
                    .or_else(|| self.macros.get(self.inner.raw_ascii()))
                    .cloned();
                if let Some(expansion) = matched {
                    let _ = self.inner.commit_pending()?;
                    return Ok(EngineAction::CommitAndForward {
                        commit: normalize(&expansion, self.normalization),
                    });
                }
            }
            if self.english_auto_restore
                && self.inner.language() == InputLanguage::Vn
                && should_auto_restore_english(self.inner.preedit(), self.inner.raw_ascii())
            {
                let raw = self.inner.raw_ascii().to_string();
                let _ = self.inner.commit_pending()?;
                return Ok(EngineAction::CommitAndForward { commit: raw });
            }
        }
        self.inner.process_key(event)
    }

    /// Undoes the active composition transformation, restoring raw ASCII input.
    ///
    /// # Errors
    /// Propagates any [`EngineError`] from the active engine.
    pub fn undo(&mut self) -> Result<EngineAction, EngineError> {
        if !self.enabled {
            return Ok(EngineAction::Forward);
        }
        self.inner.undo()
    }

    /// Resets the active composition buffer without affecting committed text.
    ///
    /// # Errors
    /// Propagates any [`EngineError`] from the active engine.
    pub fn reset(&mut self) -> Result<EngineAction, EngineError> {
        self.inner.reset()
    }

    /// Commits any pending composition (e.g. on `FocusOut`) and clears the buffer.
    ///
    /// # Errors
    /// Propagates any [`EngineError`] from the active engine.
    pub fn commit_pending(&mut self) -> Result<Option<String>, EngineError> {
        self.inner.commit_pending()
    }

    /// Returns the current preedit string.
    #[must_use]
    pub fn preedit(&self) -> &str {
        self.inner.preedit()
    }

    /// Returns the current raw ASCII input.
    #[must_use]
    pub fn raw_ascii(&self) -> &str {
        self.inner.raw_ascii()
    }

    /// Returns the current grapheme cursor position.
    #[must_use]
    pub fn cursor_grapheme(&self) -> usize {
        self.inner.cursor_grapheme()
    }
}

fn build_engine(
    language: InputLanguage,
    method: VietnameseMethod,
    custom_rules: &CustomRuleSet,
    normalization: NormalizationForm,
) -> Result<Box<dyn InputEngine>, EngineError> {
    match language {
        InputLanguage::En => Ok(Box::new(EnglishEngine::new())),
        InputLanguage::Vn => match method {
            VietnameseMethod::Telex => Ok(Box::new(TelexEngine::new(normalization))),
            VietnameseMethod::Vni => Ok(Box::new(VniEngine::new(normalization))),
            VietnameseMethod::Viqr => Ok(Box::new(ViqrEngine::new(normalization))),
            VietnameseMethod::Custom => {
                Ok(Box::new(custom_rules.clone().into_engine(normalization)))
            }
        },
        InputLanguage::Jp | InputLanguage::Kr | InputLanguage::Cn => {
            Err(EngineError::UnsupportedLanguage(language))
        }
    }
}

fn should_auto_restore_english(preedit: &str, raw_ascii: &str) -> bool {
    if preedit == raw_ascii || !raw_ascii.is_ascii() || raw_ascii.len() < 2 {
        return false;
    }
    let raw_lower = raw_ascii.to_ascii_lowercase();
    const ENGLISH_DICT: &[&str] = &[
        "android",
        "api",
        "app",
        "args",
        "array",
        "async",
        "await",
        "bash",
        "bool",
        "branch",
        "browser",
        "build",
        "byte",
        "char",
        "checkout",
        "chrome",
        "class",
        "cli",
        "client",
        "clone",
        "commit",
        "config",
        "const",
        "cpu",
        "create",
        "curl",
        "debug",
        "delete",
        "discord",
        "docker",
        "dpkg",
        "enum",
        "error",
        "export",
        "fetch",
        "file",
        "filter",
        "firefox",
        "folder",
        "format",
        "function",
        "git",
        "github",
        "gnome",
        "google",
        "gpu",
        "grep",
        "gui",
        "hardware",
        "hdd",
        "host",
        "how",
        "html",
        "http",
        "https",
        "icon",
        "impl",
        "import",
        "install",
        "int",
        "java",
        "json",
        "keyboard",
        "laptop",
        "law",
        "license",
        "line",
        "link",
        "linux",
        "list",
        "logo",
        "loop",
        "low",
        "main",
        "make",
        "match",
        "merge",
        "mouse",
        "new",
        "next",
        "node",
        "now",
        "npm",
        "number",
        "object",
        "pass",
        "pdf",
        "png",
        "pnpm",
        "port",
        "private",
        "profile",
        "profiles",
        "public",
        "pull",
        "push",
        "ram",
        "raw",
        "react",
        "readme",
        "rebase",
        "release",
        "remove",
        "return",
        "root",
        "row",
        "rust",
        "saw",
        "screen",
        "script",
        "sdk",
        "search",
        "select",
        "server",
        "setting",
        "settings",
        "shortcut",
        "shortcuts",
        "software",
        "sql",
        "ssd",
        "ssh",
        "ssl",
        "static",
        "status",
        "string",
        "struct",
        "sudo",
        "svg",
        "tar",
        "telegram",
        "test",
        "text",
        "time",
        "tls",
        "toml",
        "trait",
        "true",
        "tui",
        "type",
        "ubuntu",
        "update",
        "upgrade",
        "user",
        "version",
        "view",
        "vite",
        "void",
        "vpn",
        "vue",
        "wayland",
        "wget",
        "while",
        "wifi",
        "window",
        "windows",
        "word",
        "work",
        "xml",
        "yaml",
        "yarn",
        "youtube",
        "zip",
        "zsh",
    ];
    if ENGLISH_DICT.binary_search(&raw_lower.as_str()).is_ok() {
        return true;
    }
    if matches!(
        raw_lower.as_bytes().first(),
        Some(b'f' | b'j' | b'w' | b'z')
    ) {
        return true;
    }
    const ENGLISH_ONSETS: &[&str] = &[
        "bl", "br", "cl", "cr", "dr", "fl", "fr", "gl", "gr", "pl", "pr", "sc", "sk", "sl", "sm",
        "sn", "sp", "st", "sw", "tw", "scr", "spl", "spr", "str", "shr", "thr",
    ];
    if ENGLISH_ONSETS.iter().any(|p| raw_lower.starts_with(p)) {
        return true;
    }

    let nfc = to_nfc(preedit);
    let chars: Vec<char> = nfc.chars().collect();
    let is_vowel = |c: char| decompose_vowel(c).is_some();

    let mut vowel_positions = Vec::new();
    for (i, &c) in chars.iter().enumerate() {
        if is_vowel(c) {
            vowel_positions.push(i);
        }
    }
    if vowel_positions.is_empty() {
        return false;
    }

    // Handle Vietnamese `qu` and `gi` onsets where `u`/`i` is part of the onset.
    let first_v = vowel_positions[0];
    if vowel_positions.len() >= 2 && first_v > 0 {
        let prev = chars[first_v - 1].to_ascii_lowercase();
        let v_base = decompose_vowel(chars[first_v])
            .map(|v| v.base.to_ascii_lowercase())
            .unwrap_or('\0');
        if (prev == 'q' && v_base == 'u') || (prev == 'g' && v_base == 'i') {
            vowel_positions.remove(0);
        }
    }

    // A single Vietnamese syllable cannot have consonants between vowels.
    for w in vowel_positions.windows(2) {
        if w[1] > w[0] + 1 {
            return true;
        }
    }

    // Check trailing coda after the last vowel.
    if let Some(&last_v) = vowel_positions.last()
        && last_v + 1 < chars.len()
    {
        let coda: String = chars[last_v + 1..]
            .iter()
            .map(|c| c.to_ascii_lowercase())
            .collect();
        if !matches!(
            coda.as_str(),
            "c" | "m" | "n" | "p" | "t" | "ch" | "nh" | "ng"
        ) {
            return true;
        }
    }

    false
}
