//! Vietnamese VIQR input engine (`^`, `(`, `+`, `dd`, `'`, `` ` ``, `?`, `~`, `.`).

use crate::action::EngineAction;
use crate::engine::{EngineError, InputEngine, InputLanguage};
use crate::engines::vietnamese::{VietnameseEngine, VietnameseRuleSet};
use crate::key_event::KeyEvent;
use crate::unicode::NormalizationForm;

/// VIQR typing method engine.
#[derive(Debug, Clone)]
pub struct ViqrEngine {
    inner: VietnameseEngine,
}

impl ViqrEngine {
    /// Creates a new [`ViqrEngine`] with the given normalization form.
    #[must_use]
    pub fn new(normalization: NormalizationForm) -> Self {
        let rules = VietnameseRuleSet {
            acute_keys: vec!['\''],
            grave_keys: vec!['`'],
            hook_keys: vec!['?'],
            tilde_keys: vec!['~'],
            dot_keys: vec!['.'],
            remove_tone_keys: Vec::new(),
            circumflex_keys: vec!['^'],
            double_vowel_circumflex: false,
            breve_keys: vec!['('],
            horn_keys: vec!['+'],
            stroke_d_keys: Vec::new(),
            double_d_stroke: true,
            allow_backslash_escape: true,
            forward_symbol_when_empty: true,
        };
        Self {
            inner: VietnameseEngine::new(rules, normalization),
        }
    }
}

impl InputEngine for ViqrEngine {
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
