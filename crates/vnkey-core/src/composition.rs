//! Composition buffer management with grapheme-aware editing and Undo support.

use crate::unicode::{NormalizationForm, grapheme_count, normalize, remove_grapheme_before};

/// Holds the active composition state for a single input context.
///
/// `raw_ascii` and `composed_text` are tracked independently because their
/// grapheme counts and byte lengths can diverge (e.g., `"vieetj"` vs `"việt"`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CompositionState {
    /// Original ASCII input keystrokes for the active composition (used by Undo).
    raw_ascii: String,
    /// Current composed Unicode text in the configured normalization form.
    composed_text: String,
    /// Cursor position measured in Unicode extended grapheme clusters.
    cursor_grapheme: usize,
    /// Target normalization form for `composed_text` and `preedit_text`.
    normalization: NormalizationForm,
}

impl CompositionState {
    /// Creates an empty `CompositionState` with the given normalization form.
    #[must_use]
    pub const fn new(normalization: NormalizationForm) -> Self {
        Self {
            raw_ascii: String::new(),
            composed_text: String::new(),
            cursor_grapheme: 0,
            normalization,
        }
    }

    /// Returns the raw ASCII input recorded for the current composition.
    #[must_use]
    pub fn raw_ascii(&self) -> &str {
        &self.raw_ascii
    }

    /// Returns the composed preedit text.
    #[must_use]
    pub fn preedit_text(&self) -> &str {
        &self.composed_text
    }

    /// Returns the current cursor position in extended grapheme clusters.
    #[must_use]
    pub const fn cursor_grapheme(&self) -> usize {
        self.cursor_grapheme
    }

    /// Returns the active normalization form.
    #[must_use]
    pub const fn normalization(&self) -> NormalizationForm {
        self.normalization
    }

    /// Updates the normalization form and re-normalizes `composed_text` in place.
    pub fn set_normalization(&mut self, form: NormalizationForm) {
        self.normalization = form;
        if !self.composed_text.is_empty() {
            self.composed_text = normalize(&self.composed_text, form);
            self.cursor_grapheme = self
                .cursor_grapheme
                .min(grapheme_count(&self.composed_text));
        }
    }

    /// Returns `true` if there is no active composition text.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.composed_text.is_empty() && self.raw_ascii.is_empty()
    }

    /// Appends a raw ASCII character to `raw_ascii` without mutating `composed_text`.
    pub fn push_raw_ascii(&mut self, ch: char) {
        self.raw_ascii.push(ch);
    }

    /// Replaces `composed_text` (normalizing it) and places `cursor_grapheme` at the end.
    pub fn set_composed_end(&mut self, text: &str) {
        self.composed_text = normalize(text, self.normalization);
        self.cursor_grapheme = grapheme_count(&self.composed_text);
    }

    /// Replaces both `raw_ascii` and `composed_text` and places cursor at the end.
    pub fn set_both(&mut self, raw_ascii: &str, composed: &str) {
        self.raw_ascii.clear();
        self.raw_ascii.push_str(raw_ascii);
        self.set_composed_end(composed);
    }

    /// Moves `cursor_grapheme` one grapheme left if possible.
    pub fn move_cursor_left(&mut self) -> bool {
        if self.cursor_grapheme > 0 {
            self.cursor_grapheme -= 1;
            true
        } else {
            false
        }
    }

    /// Moves `cursor_grapheme` one grapheme right if possible.
    pub fn move_cursor_right(&mut self) -> bool {
        let len = grapheme_count(&self.composed_text);
        if self.cursor_grapheme < len {
            self.cursor_grapheme += 1;
            true
        } else {
            false
        }
    }

    /// Sets `cursor_grapheme`, clamped to the valid grapheme range `0..=len`.
    pub fn set_cursor_grapheme(&mut self, pos: usize) {
        let len = grapheme_count(&self.composed_text);
        self.cursor_grapheme = pos.min(len);
    }

    /// Deletes one grapheme cluster immediately before `cursor_grapheme`.
    ///
    /// Returns `true` if a grapheme was removed, or `false` if the cursor was at `0`
    /// or the composition buffer was empty. Unlike [`undo`](Self::undo), this does
    /// not restore raw ASCII keystrokes.
    pub fn backspace(&mut self) -> bool {
        let Some((updated, new_cursor)) =
            remove_grapheme_before(&self.composed_text, self.cursor_grapheme)
        else {
            return false;
        };

        self.composed_text = normalize(&updated, self.normalization);
        self.cursor_grapheme = new_cursor.min(grapheme_count(&self.composed_text));
        if self.composed_text.is_empty() {
            self.raw_ascii.clear();
        }
        true
    }

    /// Restores the composition buffer to `raw_ascii` (Undo operation).
    ///
    /// Returns `Some(raw_ascii)` if there was an active composition to undo,
    /// or `None` if the buffer was empty.
    pub fn undo(&mut self) -> Option<String> {
        if self.raw_ascii.is_empty() && self.composed_text.is_empty() {
            return None;
        }
        let restored = self.raw_ascii.clone();
        self.composed_text = normalize(&restored, self.normalization);
        self.cursor_grapheme = grapheme_count(&self.composed_text);
        Some(restored)
    }

    /// Clears the active composition buffer without affecting already-committed text.
    pub fn reset(&mut self) {
        self.raw_ascii.clear();
        self.composed_text.clear();
        self.cursor_grapheme = 0;
    }

    /// Consumes and returns the current preedit text, resetting the buffer.
    pub fn take_commit(&mut self) -> Option<String> {
        if self.composed_text.is_empty() {
            self.reset();
            return None;
        }
        let text = std::mem::take(&mut self.composed_text);
        self.raw_ascii.clear();
        self.cursor_grapheme = 0;
        Some(text)
    }
}
