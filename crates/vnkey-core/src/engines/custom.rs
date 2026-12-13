//! Custom user-defined Vietnamese typing rules engine.

use crate::action::EngineAction;
use crate::engine::{EngineError, InputEngine, InputLanguage};
use crate::engines::vietnamese::{VietnameseEngine, VietnameseRuleSet};
use crate::key_event::KeyEvent;
use crate::unicode::NormalizationForm;

/// Configurable custom Vietnamese rule set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomRuleSet {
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
    /// Keys for circumflex (`â/ê/ô`).
    pub circumflex_keys: Vec<char>,
    /// Keys for breve (`ă`).
    pub breve_keys: Vec<char>,
    /// Keys for horn (`ơ/ư`).
    pub horn_keys: Vec<char>,
    /// Keys for `đ`.
    pub stroke_d_keys: Vec<char>,
    /// Enable Telex-style double-vowel circumflex (`aa`, `ee`, `oo`).
    pub double_vowel_circumflex: bool,
    /// Enable `dd -> đ`.
    pub double_d_stroke: bool,
}

impl Default for CustomRuleSet {
    fn default() -> Self {
        Self {
            acute_keys: vec!['s'],
            grave_keys: vec!['f'],
            hook_keys: vec!['r'],
            tilde_keys: vec!['x'],
            dot_keys: vec!['j'],
            circumflex_keys: Vec::new(),
            breve_keys: vec!['w'],
            horn_keys: vec!['w'],
            stroke_d_keys: Vec::new(),
            double_vowel_circumflex: true,
            double_d_stroke: true,
        }
    }
}

impl CustomRuleSet {
    /// Builds a [`CustomEngine`] from this rule set.
    #[must_use]
    pub fn into_engine(self, normalization: NormalizationForm) -> CustomEngine {
        let rules = VietnameseRuleSet {
            acute_keys: self.acute_keys,
            grave_keys: self.grave_keys,
            hook_keys: self.hook_keys,
            tilde_keys: self.tilde_keys,
            dot_keys: self.dot_keys,
            remove_tone_keys: vec!['z'],
            circumflex_keys: self.circumflex_keys,
            double_vowel_circumflex: self.double_vowel_circumflex,
            breve_keys: self.breve_keys,
            horn_keys: self.horn_keys,
            stroke_d_keys: self.stroke_d_keys,
            double_d_stroke: self.double_d_stroke,
            allow_backslash_escape: false,
            forward_symbol_when_empty: true,
        };
        CustomEngine {
            inner: VietnameseEngine::new(rules, normalization),
        }
    }
}

/// Custom-rule Vietnamese typing engine.
#[derive(Debug, Clone)]
pub struct CustomEngine {
    inner: VietnameseEngine,
}

impl InputEngine for CustomEngine {
    fn language(&self) -> InputLanguage {
        self.inner.language()
    }

    fn process_key(&mut self, event: &KeyEvent) -> Result<EngineAction, EngineError> {
        self.inner.process_key(event)
    }

    fn undo(&mut self) -> Result<EngineAction, EngineError> {
        self.inner.undo()
    }

    fn reset(&mut self) -> Result<EngineAction, EngineError> {
        self.inner.reset()
    }

    fn commit_pending(&mut self) -> Result<Option<String>, EngineError> {
        self.inner.commit_pending()
    }

    fn preedit(&self) -> &str {
        self.inner.preedit()
    }

    fn raw_ascii(&self) -> &str {
        self.inner.raw_ascii()
    }

    fn cursor_grapheme(&self) -> usize {
        self.inner.cursor_grapheme()
    }

    fn is_composing(&self) -> bool {
        self.inner.is_composing()
    }

    fn set_normalization(&mut self, form: NormalizationForm) {
        self.inner.set_normalization(form);
    }

    fn set_tone_style(&mut self, style: crate::unicode::ToneStyle) {
        self.inner.set_tone_style(style);
    }
}
