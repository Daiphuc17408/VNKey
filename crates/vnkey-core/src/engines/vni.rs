//! Vietnamese VNI input engine (`1-5` tones, `6` circumflex, `7` horn, `8` breve, `9` đ).

use crate::action::EngineAction;
use crate::engine::{EngineError, InputEngine, InputLanguage};
use crate::engines::vietnamese::{VietnameseEngine, VietnameseRuleSet};
use crate::key_event::KeyEvent;
use crate::unicode::NormalizationForm;

/// VNI typing method engine.
#[derive(Debug, Clone)]
pub struct VniEngine {
    inner: VietnameseEngine,
}

impl VniEngine {
    /// Creates a new [`VniEngine`] with the given normalization form.
    #[must_use]
    pub fn new(normalization: NormalizationForm) -> Self {
        let rules = VietnameseRuleSet {
            acute_keys: vec!['1'],
            grave_keys: vec!['2'],
            hook_keys: vec!['3'],
            tilde_keys: vec!['4'],
            dot_keys: vec!['5'],
            remove_tone_keys: vec!['0'],
            circumflex_keys: vec!['6'],
            double_vowel_circumflex: false,
            breve_keys: vec!['8'],
            horn_keys: vec!['7'],
            stroke_d_keys: vec!['9'],
            double_d_stroke: false,
            allow_backslash_escape: false,
            forward_symbol_when_empty: true,
        };
        Self {
            inner: VietnameseEngine::new(rules, normalization),
        }
    }
}

impl InputEngine for VniEngine {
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
