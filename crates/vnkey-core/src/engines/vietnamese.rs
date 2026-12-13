//! Shared Vietnamese syllable composition engine parameterized by typing method rules.

use crate::action::EngineAction;
use crate::composition::CompositionState;
use crate::engine::{EngineError, InputEngine, InputLanguage};
use crate::key_event::{KeyCode, KeyEvent};
use crate::unicode::{
    NormalizationForm, ToneMark, ToneStyle, VowelMod, compose_vowel, decompose_vowel,
    grapheme_count,
};

/// Mapping from key character to Vietnamese transformation for a typing method.
#[derive(Debug, Clone)]
pub struct VietnameseRuleSet {
    /// Keys that apply `ToneMark::Acute` (sắc).
    pub acute_keys: Vec<char>,
    /// Keys that apply `ToneMark::Grave` (huyền).
    pub grave_keys: Vec<char>,
    /// Keys that apply `ToneMark::Hook` (hỏi).
    pub hook_keys: Vec<char>,
    /// Keys that apply `ToneMark::Tilde` (ngã).
    pub tilde_keys: Vec<char>,
    /// Keys that apply `ToneMark::DotBelow` (nặng).
    pub dot_keys: Vec<char>,
    /// Keys that apply `ToneMark::None` (explicit tone removal), if any.
    pub remove_tone_keys: Vec<char>,
    /// Keys that apply circumflex (`â`, `ê`, `ô`) to an existing vowel (VNI `'6'`, VIQR `'^'`),
    /// or `None` if circumflex is triggered by doubling the vowel (Telex `aa`, `ee`, `oo`).
    pub circumflex_keys: Vec<char>,
    /// Whether doubling `a`/`e`/`o` produces `â`/`ê`/`ô` (Telex).
    pub double_vowel_circumflex: bool,
    /// Keys that apply breve (`ă`) to `a` (Telex `'w'`, VNI `'8'`, VIQR `'('`).
    pub breve_keys: Vec<char>,
    /// Keys that apply horn (`ơ`, `ư`) to `o`/`u` (Telex `'w'`, VNI `'7'`, VIQR `'+'`).
    pub horn_keys: Vec<char>,
    /// Keys that convert onset `d` to `đ` (VNI `'9'`), or `None` if `dd` is used.
    pub stroke_d_keys: Vec<char>,
    /// Whether doubling onset `d` produces `đ` (Telex & VIQR `dd`).
    pub double_d_stroke: bool,
    /// Whether `\` acts as an escape prefix for the next symbol (VIQR).
    pub allow_backslash_escape: bool,
    /// Whether non-letter modifier/tone punctuation (like `.`, `?`, `'`, `1-9`) is forwarded
    /// immediately when the composition buffer is empty.
    pub forward_symbol_when_empty: bool,
}

impl VietnameseRuleSet {
    fn tone_for_key(&self, ch: char) -> Option<ToneMark> {
        let lower = ch.to_ascii_lowercase();
        if self.acute_keys.contains(&lower) {
            Some(ToneMark::Acute)
        } else if self.grave_keys.contains(&lower) {
            Some(ToneMark::Grave)
        } else if self.hook_keys.contains(&lower) {
            Some(ToneMark::Hook)
        } else if self.tilde_keys.contains(&lower) {
            Some(ToneMark::Tilde)
        } else if self.dot_keys.contains(&lower) {
            Some(ToneMark::DotBelow)
        } else {
            None
        }
    }
}

/// Reusable Vietnamese composition engine driven by a [`VietnameseRuleSet`].
#[derive(Debug, Clone)]
pub struct VietnameseEngine {
    rules: VietnameseRuleSet,
    state: CompositionState,
    tone_style: ToneStyle,
    escape_next: bool,
    last_escaped_toggle: Option<char>,
}

impl VietnameseEngine {
    /// Creates a new [`VietnameseEngine`] with the given rules and normalization form.
    #[must_use]
    pub const fn new(rules: VietnameseRuleSet, normalization: NormalizationForm) -> Self {
        Self {
            rules,
            state: CompositionState::new(normalization),
            tone_style: ToneStyle::New,
            escape_next: false,
            last_escaped_toggle: None,
        }
    }

    fn clear_internal(&mut self) {
        self.state.reset();
        self.escape_next = false;
        self.last_escaped_toggle = None;
    }

    fn process_char(&mut self, ch: char) -> EngineAction {
        // Handle VIQR backslash escape prefix.
        if self.escape_next {
            self.escape_next = false;
            return self.append_literal_char(ch);
        }

        if self.rules.allow_backslash_escape && ch == '\\' && !self.state.is_empty() {
            self.escape_next = true;
            self.state.push_raw_ascii(ch);
            return EngineAction::Consumed;
        }

        // Word-boundary punctuation when not a rule key.
        let is_rule_key = self.is_any_rule_key(ch);
        if self.state.is_empty()
            && !ch.is_ascii_alphabetic()
            && (self.rules.forward_symbol_when_empty || !is_rule_key)
        {
            return EngineAction::Forward;
        }

        // Non-ASCII or whitespace/boundary punctuation that isn't a rule key commits & forwards.
        if !ch.is_ascii_alphanumeric() && !is_rule_key {
            if let Some(committed) = self.state.take_commit() {
                self.escape_next = false;
                self.last_escaped_toggle = None;
                return EngineAction::CommitAndForward { commit: committed };
            }
            return EngineAction::Forward;
        }

        let lower = ch.to_ascii_lowercase();

        // Check if repeating a recently toggled escape key should just append literally.
        if self.last_escaped_toggle == Some(lower) {
            self.last_escaped_toggle = None;
            return self.append_literal_char(ch);
        }

        // Work in NFC internally for syllable analysis.
        let nfc_preedit = crate::unicode::to_nfc(self.state.preedit_text());
        let mut chars: Vec<char> = nfc_preedit.chars().collect();

        // 1. Check onset d -> đ
        if self.rules.double_d_stroke
            && lower == 'd'
            && !chars.is_empty()
            && let Some(action) = self.try_toggle_onset_d(&mut chars, ch)
        {
            return action;
        }
        if self.rules.stroke_d_keys.contains(&lower)
            && !chars.is_empty()
            && let Some(action) = self.try_toggle_onset_d(&mut chars, ch)
        {
            return action;
        }

        // 2. Check double-vowel circumflex (Telex aa/ee/oo)
        if self.rules.double_vowel_circumflex
            && matches!(lower, 'a' | 'e' | 'o')
            && let Some(action) = self.try_double_vowel_circumflex(&mut chars, ch, lower)
        {
            return action;
        }

        // 3. Check explicit circumflex key (VNI 6, VIQR ^)
        if self.rules.circumflex_keys.contains(&lower)
            && let Some(action) = self.try_apply_circumflex(&mut chars, ch)
        {
            return action;
        }

        // 4. Check horn / breve keys (Telex w, VNI 7/8, VIQR +/()
        let is_horn = self.rules.horn_keys.contains(&lower);
        let is_breve = self.rules.breve_keys.contains(&lower);
        if (is_horn || is_breve)
            && let Some(action) = self.try_apply_horn_or_breve(&mut chars, ch, is_horn, is_breve)
        {
            return action;
        }

        // 5. Check tone removal key
        if self.rules.remove_tone_keys.contains(&lower)
            && let Some(action) = self.try_remove_tone(&mut chars, ch)
        {
            return action;
        }

        // 6. Check tone mark key
        if let Some(tone) = self.rules.tone_for_key(ch)
            && let Some(action) = self.try_apply_tone(&mut chars, ch, tone)
        {
            return action;
        }

        // 7. Default: append ASCII character and re-evaluate tone placement if needed.
        if ch.is_ascii_alphabetic() {
            self.append_letter_and_reposition(chars, ch)
        } else if !self.state.is_empty() {
            // Non-letter that didn't match any rule in current word -> commit & forward.
            if let Some(committed) = self.state.take_commit() {
                self.escape_next = false;
                self.last_escaped_toggle = None;
                EngineAction::CommitAndForward { commit: committed }
            } else {
                EngineAction::Forward
            }
        } else {
            EngineAction::Forward
        }
    }

    fn is_any_rule_key(&self, ch: char) -> bool {
        let lower = ch.to_ascii_lowercase();
        self.rules.tone_for_key(ch).is_some()
            || self.rules.remove_tone_keys.contains(&lower)
            || self.rules.circumflex_keys.contains(&lower)
            || self.rules.breve_keys.contains(&lower)
            || self.rules.horn_keys.contains(&lower)
            || self.rules.stroke_d_keys.contains(&lower)
            || (self.rules.allow_backslash_escape && ch == '\\')
    }

    fn append_literal_char(&mut self, ch: char) -> EngineAction {
        if self.state.is_empty() && !ch.is_ascii_alphabetic() {
            return EngineAction::Forward;
        }
        self.state.push_raw_ascii(ch);
        let mut updated = crate::unicode::to_nfc(self.state.preedit_text());
        updated.push(ch);
        self.state.set_composed_end(&updated);
        EngineAction::UpdatePreedit {
            text: self.state.preedit_text().to_string(),
            cursor_grapheme: self.state.cursor_grapheme(),
        }
    }

    fn append_letter_and_reposition(&mut self, mut chars: Vec<char>, ch: char) -> EngineAction {
        self.last_escaped_toggle = None;
        self.state.push_raw_ascii(ch);
        chars.push(ch);
        reposition_existing_tone(&mut chars, self.tone_style);
        let updated: String = chars.into_iter().collect();
        self.state.set_composed_end(&updated);
        EngineAction::UpdatePreedit {
            text: self.state.preedit_text().to_string(),
            cursor_grapheme: self.state.cursor_grapheme(),
        }
    }

    fn try_toggle_onset_d(&mut self, chars: &mut [char], ch: char) -> Option<EngineAction> {
        let first = chars[0];
        if first == 'd' || first == 'D' {
            chars[0] = if first == 'D' { 'Đ' } else { 'đ' };
            self.state.push_raw_ascii(ch);
            let updated: String = chars.iter().collect();
            self.state.set_composed_end(&updated);
            return Some(EngineAction::UpdatePreedit {
                text: self.state.preedit_text().to_string(),
                cursor_grapheme: self.state.cursor_grapheme(),
            });
        }
        if first == 'đ' || first == 'Đ' {
            chars[0] = if first == 'Đ' { 'D' } else { 'd' };
            self.state.push_raw_ascii(ch);
            let mut updated: String = chars.iter().collect();
            updated.push(ch);
            self.last_escaped_toggle = Some(ch.to_ascii_lowercase());
            self.state.set_composed_end(&updated);
            return Some(EngineAction::UpdatePreedit {
                text: self.state.preedit_text().to_string(),
                cursor_grapheme: self.state.cursor_grapheme(),
            });
        }
        None
    }

    fn try_double_vowel_circumflex(
        &mut self,
        chars: &mut Vec<char>,
        ch: char,
        target_base: char,
    ) -> Option<EngineAction> {
        // Find rightmost vowel matching target_base.
        let idx = chars.iter().rposition(|&c| {
            decompose_vowel(c).is_some_and(|v| v.base.to_ascii_lowercase() == target_base)
        })?;

        let mut v = decompose_vowel(chars[idx])?;
        if v.modifier == VowelMod::None {
            v.modifier = VowelMod::Circumflex;
            chars[idx] = compose_vowel(v.base, v.modifier, v.tone)?;
            reposition_existing_tone(chars, self.tone_style);
            self.state.push_raw_ascii(ch);
            let updated: String = chars.iter().collect();
            self.state.set_composed_end(&updated);
            return Some(EngineAction::UpdatePreedit {
                text: self.state.preedit_text().to_string(),
                cursor_grapheme: self.state.cursor_grapheme(),
            });
        }

        if v.modifier == VowelMod::Circumflex {
            // Repeat-key escape: revert circumflex and append literal char.
            v.modifier = VowelMod::None;
            chars[idx] = compose_vowel(v.base, v.modifier, v.tone)?;
            chars.push(ch);
            self.last_escaped_toggle = Some(target_base);
            self.state.push_raw_ascii(ch);
            let updated: String = chars.iter().collect();
            self.state.set_composed_end(&updated);
            return Some(EngineAction::UpdatePreedit {
                text: self.state.preedit_text().to_string(),
                cursor_grapheme: self.state.cursor_grapheme(),
            });
        }

        None
    }

    fn try_apply_circumflex(&mut self, chars: &mut Vec<char>, ch: char) -> Option<EngineAction> {
        let idx = chars.iter().rposition(|&c| {
            decompose_vowel(c)
                .is_some_and(|v| matches!(v.base.to_ascii_lowercase(), 'a' | 'e' | 'o'))
        })?;

        let mut v = decompose_vowel(chars[idx])?;
        if v.modifier == VowelMod::None {
            v.modifier = VowelMod::Circumflex;
            chars[idx] = compose_vowel(v.base, v.modifier, v.tone)?;
            reposition_existing_tone(chars, self.tone_style);
            self.state.push_raw_ascii(ch);
            let updated: String = chars.iter().collect();
            self.state.set_composed_end(&updated);
            return Some(EngineAction::UpdatePreedit {
                text: self.state.preedit_text().to_string(),
                cursor_grapheme: self.state.cursor_grapheme(),
            });
        }

        if v.modifier == VowelMod::Circumflex {
            v.modifier = VowelMod::None;
            chars[idx] = compose_vowel(v.base, v.modifier, v.tone)?;
            chars.push(ch);
            self.last_escaped_toggle = Some(ch.to_ascii_lowercase());
            self.state.push_raw_ascii(ch);
            let updated: String = chars.iter().collect();
            self.state.set_composed_end(&updated);
            return Some(EngineAction::UpdatePreedit {
                text: self.state.preedit_text().to_string(),
                cursor_grapheme: self.state.cursor_grapheme(),
            });
        }

        None
    }

    fn try_apply_horn_or_breve(
        &mut self,
        chars: &mut Vec<char>,
        ch: char,
        allow_horn: bool,
        allow_breve: bool,
    ) -> Option<EngineAction> {
        // Special case: `uo` -> `ươ` when horn is applied.
        if allow_horn {
            for i in 0..chars.len().saturating_sub(1) {
                let (Some(v1), Some(v2)) =
                    (decompose_vowel(chars[i]), decompose_vowel(chars[i + 1]))
                else {
                    continue;
                };
                if v1.base.eq_ignore_ascii_case(&'u')
                    && v2.base.eq_ignore_ascii_case(&'o')
                    && v1.modifier == VowelMod::None
                    && v2.modifier == VowelMod::None
                {
                    // Skip `qu` + `o` (e.g. `quoc` -> `quô` not `qươ`).
                    let is_qu = i > 0 && chars[i - 1].eq_ignore_ascii_case(&'q');
                    if !is_qu {
                        chars[i] = compose_vowel(v1.base, VowelMod::Horn, v1.tone)?;
                        chars[i + 1] = compose_vowel(v2.base, VowelMod::Horn, v2.tone)?;
                        reposition_existing_tone(chars, self.tone_style);
                        self.state.push_raw_ascii(ch);
                        let updated: String = chars.iter().collect();
                        self.state.set_composed_end(&updated);
                        return Some(EngineAction::UpdatePreedit {
                            text: self.state.preedit_text().to_string(),
                            cursor_grapheme: self.state.cursor_grapheme(),
                        });
                    }
                }
            }
        }

        let idx = chars.iter().rposition(|&c| {
            decompose_vowel(c).is_some_and(|v| {
                let b = v.base.to_ascii_lowercase();
                (allow_breve && b == 'a') || (allow_horn && matches!(b, 'o' | 'u'))
            })
        })?;

        let mut v = decompose_vowel(chars[idx])?;
        let target_mod = if v.base.eq_ignore_ascii_case(&'a') {
            VowelMod::Breve
        } else {
            VowelMod::Horn
        };

        if v.modifier == VowelMod::None {
            v.modifier = target_mod;
            chars[idx] = compose_vowel(v.base, v.modifier, v.tone)?;
            reposition_existing_tone(chars, self.tone_style);
            self.state.push_raw_ascii(ch);
            let updated: String = chars.iter().collect();
            self.state.set_composed_end(&updated);
            return Some(EngineAction::UpdatePreedit {
                text: self.state.preedit_text().to_string(),
                cursor_grapheme: self.state.cursor_grapheme(),
            });
        }

        if v.modifier == target_mod {
            v.modifier = VowelMod::None;
            chars[idx] = compose_vowel(v.base, v.modifier, v.tone)?;
            chars.push(ch);
            self.last_escaped_toggle = Some(ch.to_ascii_lowercase());
            self.state.push_raw_ascii(ch);
            let updated: String = chars.iter().collect();
            self.state.set_composed_end(&updated);
            return Some(EngineAction::UpdatePreedit {
                text: self.state.preedit_text().to_string(),
                cursor_grapheme: self.state.cursor_grapheme(),
            });
        }

        None
    }

    fn try_remove_tone(&mut self, chars: &mut [char], ch: char) -> Option<EngineAction> {
        let mut removed = false;
        for c in chars.iter_mut() {
            if let Some(mut v) = decompose_vowel(*c)
                && v.tone != ToneMark::None
            {
                v.tone = ToneMark::None;
                *c = compose_vowel(v.base, v.modifier, v.tone)?;
                removed = true;
            }
        }
        if removed {
            self.state.push_raw_ascii(ch);
            let updated: String = chars.iter().collect();
            self.state.set_composed_end(&updated);
            Some(EngineAction::UpdatePreedit {
                text: self.state.preedit_text().to_string(),
                cursor_grapheme: self.state.cursor_grapheme(),
            })
        } else {
            None
        }
    }

    fn try_apply_tone(
        &mut self,
        chars: &mut Vec<char>,
        ch: char,
        new_tone: ToneMark,
    ) -> Option<EngineAction> {
        let target_idx = find_tone_target_index(chars, self.tone_style)?;
        let current_tone = extract_syllable_tone(chars);

        if current_tone == new_tone {
            // Repeat-key escape: remove tone and append literal key.
            clear_syllable_tone(chars);
            chars.push(ch);
            self.last_escaped_toggle = Some(ch.to_ascii_lowercase());
            self.state.push_raw_ascii(ch);
            let updated: String = chars.iter().collect();
            self.state.set_composed_end(&updated);
            return Some(EngineAction::UpdatePreedit {
                text: self.state.preedit_text().to_string(),
                cursor_grapheme: self.state.cursor_grapheme(),
            });
        }

        clear_syllable_tone(chars);
        let mut v = decompose_vowel(chars[target_idx])?;
        v.tone = new_tone;
        chars[target_idx] = compose_vowel(v.base, v.modifier, v.tone)?;
        self.state.push_raw_ascii(ch);
        let updated: String = chars.iter().collect();
        self.state.set_composed_end(&updated);
        Some(EngineAction::UpdatePreedit {
            text: self.state.preedit_text().to_string(),
            cursor_grapheme: self.state.cursor_grapheme(),
        })
    }
}

impl InputEngine for VietnameseEngine {
    fn language(&self) -> InputLanguage {
        InputLanguage::Vn
    }

    fn process_key(&mut self, event: &KeyEvent) -> Result<EngineAction, EngineError> {
        if event.is_release {
            return Ok(EngineAction::Forward);
        }

        if event.modifiers.has_command_modifier() {
            if let Some(committed) = self.state.take_commit() {
                self.escape_next = false;
                self.last_escaped_toggle = None;
                return Ok(EngineAction::CommitAndForward { commit: committed });
            }
            return Ok(EngineAction::Forward);
        }

        match event.code {
            KeyCode::Char(ch) => Ok(self.process_char(ch)),
            KeyCode::Backspace => {
                self.escape_next = false;
                self.last_escaped_toggle = None;
                if self.state.backspace() {
                    Ok(EngineAction::UpdatePreedit {
                        text: self.state.preedit_text().to_string(),
                        cursor_grapheme: self.state.cursor_grapheme(),
                    })
                } else {
                    Ok(EngineAction::Forward)
                }
            }
            KeyCode::Escape => {
                if !self.state.is_empty() {
                    self.undo()
                } else {
                    Ok(EngineAction::Forward)
                }
            }
            KeyCode::Space | KeyCode::Enter | KeyCode::Tab => {
                if let Some(committed) = self.state.take_commit() {
                    self.escape_next = false;
                    self.last_escaped_toggle = None;
                    Ok(EngineAction::CommitAndForward { commit: committed })
                } else {
                    Ok(EngineAction::Forward)
                }
            }
            code if code.is_navigation() || code == KeyCode::Delete => {
                if let Some(committed) = self.state.take_commit() {
                    self.escape_next = false;
                    self.last_escaped_toggle = None;
                    Ok(EngineAction::CommitAndForward { commit: committed })
                } else {
                    Ok(EngineAction::Forward)
                }
            }
            KeyCode::Other(_) => Ok(EngineAction::Forward),
            _ => Ok(EngineAction::Forward),
        }
    }

    fn undo(&mut self) -> Result<EngineAction, EngineError> {
        self.escape_next = false;
        self.last_escaped_toggle = None;
        if let Some(restored) = self.state.undo() {
            Ok(EngineAction::UpdatePreedit {
                text: restored,
                cursor_grapheme: self.state.cursor_grapheme(),
            })
        } else {
            Ok(EngineAction::Forward)
        }
    }

    fn reset(&mut self) -> Result<EngineAction, EngineError> {
        let was_composing = !self.state.is_empty();
        self.clear_internal();
        if was_composing {
            Ok(EngineAction::UpdatePreedit {
                text: String::new(),
                cursor_grapheme: 0,
            })
        } else {
            Ok(EngineAction::Consumed)
        }
    }

    fn commit_pending(&mut self) -> Result<Option<String>, EngineError> {
        self.escape_next = false;
        self.last_escaped_toggle = None;
        Ok(self.state.take_commit())
    }

    fn preedit(&self) -> &str {
        self.state.preedit_text()
    }

    fn raw_ascii(&self) -> &str {
        self.state.raw_ascii()
    }

    fn cursor_grapheme(&self) -> usize {
        self.state.cursor_grapheme()
    }

    fn is_composing(&self) -> bool {
        !self.state.is_empty()
    }

    fn set_normalization(&mut self, form: NormalizationForm) {
        self.state.set_normalization(form);
        let _ = grapheme_count(self.state.preedit_text());
    }

    fn set_tone_style(&mut self, style: ToneStyle) {
        if self.tone_style == style {
            return;
        }
        self.tone_style = style;
        if !self.state.is_empty() {
            let nfc = crate::unicode::to_nfc(self.state.preedit_text());
            let mut chars: Vec<char> = nfc.chars().collect();
            reposition_existing_tone(&mut chars, self.tone_style);
            let updated: String = chars.into_iter().collect();
            self.state.set_composed_end(&updated);
        }
    }
}

fn extract_syllable_tone(chars: &[char]) -> ToneMark {
    for &c in chars {
        if let Some(v) = decompose_vowel(c)
            && v.tone != ToneMark::None
        {
            return v.tone;
        }
    }
    ToneMark::None
}

fn clear_syllable_tone(chars: &mut [char]) {
    for c in chars.iter_mut() {
        if let Some(mut v) = decompose_vowel(*c)
            && v.tone != ToneMark::None
        {
            v.tone = ToneMark::None;
            if let Some(plain) = compose_vowel(v.base, v.modifier, ToneMark::None) {
                *c = plain;
            }
        }
    }
}

fn reposition_existing_tone(chars: &mut [char], tone_style: ToneStyle) {
    let tone = extract_syllable_tone(chars);
    if tone == ToneMark::None {
        return;
    }
    if let Some(target_idx) = find_tone_target_index(chars, tone_style) {
        clear_syllable_tone(chars);
        if let Some(mut v) = decompose_vowel(chars[target_idx]) {
            v.tone = tone;
            if let Some(updated) = compose_vowel(v.base, v.modifier, v.tone) {
                chars[target_idx] = updated;
            }
        }
    }
}

/// Computes the Vietnamese orthographically correct vowel index for tone placement.
fn find_tone_target_index(chars: &[char], tone_style: ToneStyle) -> Option<usize> {
    let mut vowel_indices: Vec<usize> = chars
        .iter()
        .enumerate()
        .filter_map(|(i, &c)| decompose_vowel(c).map(|_| i))
        .collect();

    if vowel_indices.is_empty() {
        return None;
    }

    // Handle `qu` onset (u belongs to onset when followed by another vowel).
    if vowel_indices.len() >= 2 {
        let first_idx = vowel_indices[0];
        if first_idx > 0
            && chars[first_idx - 1].eq_ignore_ascii_case(&'q')
            && decompose_vowel(chars[first_idx]).is_some_and(|v| v.base.eq_ignore_ascii_case(&'u'))
        {
            vowel_indices.remove(0);
        }
    }

    // Handle `gi` onset (i belongs to onset when followed by another vowel).
    if vowel_indices.len() >= 2 {
        let first_idx = vowel_indices[0];
        if first_idx > 0
            && chars[first_idx - 1].eq_ignore_ascii_case(&'g')
            && decompose_vowel(chars[first_idx]).is_some_and(|v| v.base.eq_ignore_ascii_case(&'i'))
        {
            vowel_indices.remove(0);
        }
    }

    if vowel_indices.len() == 1 {
        return Some(vowel_indices[0]);
    }

    // 1. Prioritize vowels with circumflex, breve, or horn.
    let modified: Vec<usize> = vowel_indices
        .iter()
        .copied()
        .filter(|&idx| decompose_vowel(chars[idx]).is_some_and(|v| v.modifier != VowelMod::None))
        .collect();

    if modified.len() >= 2 {
        // e.g. `ương`, `ươu`, `ươi` -> second modified vowel (`ơ`).
        return Some(modified[1]);
    }
    if modified.len() == 1 {
        return Some(modified[0]);
    }

    // 2. Check if there is a trailing consonant after the last vowel.
    let last_vowel_idx = *vowel_indices.last()?;
    let has_coda = last_vowel_idx + 1 < chars.len();

    if vowel_indices.len() >= 3 || has_coda {
        return Some(vowel_indices[1]);
    }

    // 3. Two plain vowels with no coda:
    // `oa`, `oe`, `uy` -> second vowel (`hòa`, `khỏe`, `thủy`).
    // `ia`, `ua`, `ưa`, `ai`, `ao`, `au`, `ay`, `eo`, `iu`, `oi`, `ui` -> first vowel.
    let v0 = decompose_vowel(chars[vowel_indices[0]])?
        .base
        .to_ascii_lowercase();
    let v1 = decompose_vowel(chars[vowel_indices[1]])?
        .base
        .to_ascii_lowercase();
    if matches!((v0, v1), ('o', 'a') | ('o', 'e') | ('u', 'y')) {
        match tone_style {
            ToneStyle::New => Some(vowel_indices[1]),
            ToneStyle::Old => Some(vowel_indices[0]),
        }
    } else {
        Some(vowel_indices[0])
    }
}
