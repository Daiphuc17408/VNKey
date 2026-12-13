//! English passthrough input engine.

use crate::action::EngineAction;
use crate::engine::{EngineError, InputEngine, InputLanguage};
use crate::key_event::KeyEvent;
use crate::unicode::NormalizationForm;

/// Stateless passthrough engine for English (`EN`).
#[derive(Debug, Clone, Default)]
pub struct EnglishEngine;

impl EnglishEngine {
    /// Creates a new [`EnglishEngine`].
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl InputEngine for EnglishEngine {
    fn language(&self) -> InputLanguage {
        InputLanguage::En
    }

    fn process_key(&mut self, _event: &KeyEvent) -> Result<EngineAction, EngineError> {
        Ok(EngineAction::Forward)
    }

    fn undo(&mut self) -> Result<EngineAction, EngineError> {
        Ok(EngineAction::Forward)
    }

    fn reset(&mut self) -> Result<EngineAction, EngineError> {
        Ok(EngineAction::Consumed)
    }

    fn commit_pending(&mut self) -> Result<Option<String>, EngineError> {
        Ok(None)
    }

    fn preedit(&self) -> &str {
        ""
    }

    fn raw_ascii(&self) -> &str {
        ""
    }

    fn cursor_grapheme(&self) -> usize {
        0
    }

    fn is_composing(&self) -> bool {
        false
    }

    fn set_normalization(&mut self, _form: NormalizationForm) {}
}
