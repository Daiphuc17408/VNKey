//! Unicode NFC/NFD normalization and grapheme-cluster utilities for Vietnamese text.

use unicode_segmentation::UnicodeSegmentation;

/// Unicode normalization form for composition output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum NormalizationForm {
    /// Canonical Decomposition, followed by Canonical Composition (default on Linux).
    #[default]
    Nfc,
    /// Canonical Decomposition (base character + combining marks).
    Nfd,
}

/// Vietnamese tone placement style for `oa`, `oe`, `uy` syllables.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum ToneStyle {
    /// Modern placement on the second vowel (`hoà`, `khoẻ`, `thuỷ`).
    #[default]
    New,
    /// Traditional placement on the first vowel (`hòa`, `khỏe`, `thủy`).
    Old,
}

/// Vietnamese vowel quality modifier (diacritic attached to the base vowel).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VowelMod {
    /// Plain vowel (`a`, `e`, `i`, `o`, `u`, `y`).
    None,
    /// Circumflex (`â`, `ê`, `ô`).
    Circumflex,
    /// Breve (`ă`).
    Breve,
    /// Horn (`ơ`, `ư`).
    Horn,
}

/// Vietnamese tone mark.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum ToneMark {
    /// No tone (ngang).
    #[default]
    None,
    /// Acute accent (`´`, sắc).
    Acute,
    /// Grave accent (`` ` ``, huyền).
    Grave,
    /// Hook above (`̉`, hỏi).
    Hook,
    /// Tilde (`˜`, ngã).
    Tilde,
    /// Dot below (`̣`, nặng).
    DotBelow,
}

impl ToneMark {
    /// Returns the Unicode combining mark for NFD representation.
    #[must_use]
    pub const fn combining_char(self) -> Option<char> {
        match self {
            Self::None => None,
            Self::Acute => Some('\u{0301}'),
            Self::Grave => Some('\u{0300}'),
            Self::Hook => Some('\u{0309}'),
            Self::Tilde => Some('\u{0303}'),
            Self::DotBelow => Some('\u{0323}'),
        }
    }

    /// Parses a Unicode combining tone mark.
    #[must_use]
    pub const fn from_combining_char(ch: char) -> Option<Self> {
        match ch {
            '\u{0301}' => Some(Self::Acute),
            '\u{0300}' => Some(Self::Grave),
            '\u{0309}' => Some(Self::Hook),
            '\u{0303}' => Some(Self::Tilde),
            '\u{0323}' => Some(Self::DotBelow),
            _ => None,
        }
    }
}

/// Decomposed representation of a Vietnamese vowel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecomposedVowel {
    /// ASCII base letter (`'a'`, `'e'`, `'i'`, `'o'`, `'u'`, `'y'` in original case).
    pub base: char,
    /// Vowel modifier (circumflex, breve, or horn).
    pub modifier: VowelMod,
    /// Tone mark.
    pub tone: ToneMark,
}

/// Returns the precomposed (NFC) Vietnamese vowel for `(base, modifier, tone)` if valid.
#[must_use]
pub fn compose_vowel(base: char, modifier: VowelMod, tone: ToneMark) -> Option<char> {
    let is_upper = base.is_ascii_uppercase();
    let lower = base.to_ascii_lowercase();

    let table: Option<[char; 6]> = match (lower, modifier) {
        ('a', VowelMod::None) => Some(['a', 'á', 'à', 'ả', 'ã', 'ạ']),
        ('a', VowelMod::Circumflex) => Some(['â', 'ấ', 'ầ', 'ẩ', 'ẫ', 'ậ']),
        ('a', VowelMod::Breve) => Some(['ă', 'ắ', 'ằ', 'ẳ', 'ẵ', 'ặ']),
        ('e', VowelMod::None) => Some(['e', 'é', 'è', 'ẻ', 'ẽ', 'ẹ']),
        ('e', VowelMod::Circumflex) => Some(['ê', 'ế', 'ề', 'ể', 'ễ', 'ệ']),
        ('i', VowelMod::None) => Some(['i', 'í', 'ì', 'ỉ', 'ĩ', 'ị']),
        ('o', VowelMod::None) => Some(['o', 'ó', 'ò', 'ỏ', 'õ', 'ọ']),
        ('o', VowelMod::Circumflex) => Some(['ô', 'ố', 'ồ', 'ổ', 'ỗ', 'ộ']),
        ('o', VowelMod::Horn) => Some(['ơ', 'ớ', 'ờ', 'ở', 'ỡ', 'ợ']),
        ('u', VowelMod::None) => Some(['u', 'ú', 'ù', 'ủ', 'ũ', 'ụ']),
        ('u', VowelMod::Horn) => Some(['ư', 'ứ', 'ừ', 'ử', 'ữ', 'ự']),
        ('y', VowelMod::None) => Some(['y', 'ý', 'ỳ', 'ỷ', 'ỹ', 'ỵ']),
        _ => None,
    };

    let idx = match tone {
        ToneMark::None => 0,
        ToneMark::Acute => 1,
        ToneMark::Grave => 2,
        ToneMark::Hook => 3,
        ToneMark::Tilde => 4,
        ToneMark::DotBelow => 5,
    };

    table.map(|row| {
        let ch = row[idx];
        if is_upper {
            ch.to_uppercase().next().unwrap_or(ch)
        } else {
            ch
        }
    })
}

/// Decomposes a precomposed Vietnamese vowel into `(base, modifier, tone)`.
#[must_use]
pub fn decompose_vowel(ch: char) -> Option<DecomposedVowel> {
    let is_upper = ch.is_uppercase();
    let lower = ch.to_lowercase().next()?;

    const ROWS: &[(char, VowelMod, [char; 6])] = &[
        ('a', VowelMod::None, ['a', 'á', 'à', 'ả', 'ã', 'ạ']),
        ('a', VowelMod::Circumflex, ['â', 'ấ', 'ầ', 'ẩ', 'ẫ', 'ậ']),
        ('a', VowelMod::Breve, ['ă', 'ắ', 'ằ', 'ẳ', 'ẵ', 'ặ']),
        ('e', VowelMod::None, ['e', 'é', 'è', 'ẻ', 'ẽ', 'ẹ']),
        ('e', VowelMod::Circumflex, ['ê', 'ế', 'ề', 'ể', 'ễ', 'ệ']),
        ('i', VowelMod::None, ['i', 'í', 'ì', 'ỉ', 'ĩ', 'ị']),
        ('o', VowelMod::None, ['o', 'ó', 'ò', 'ỏ', 'õ', 'ọ']),
        ('o', VowelMod::Circumflex, ['ô', 'ố', 'ồ', 'ổ', 'ỗ', 'ộ']),
        ('o', VowelMod::Horn, ['ơ', 'ớ', 'ờ', 'ở', 'ỡ', 'ợ']),
        ('u', VowelMod::None, ['u', 'ú', 'ù', 'ủ', 'ũ', 'ụ']),
        ('u', VowelMod::Horn, ['ư', 'ứ', 'ừ', 'ử', 'ữ', 'ự']),
        ('y', VowelMod::None, ['y', 'ý', 'ỳ', 'ỷ', 'ỹ', 'ỵ']),
    ];

    const TONES: [ToneMark; 6] = [
        ToneMark::None,
        ToneMark::Acute,
        ToneMark::Grave,
        ToneMark::Hook,
        ToneMark::Tilde,
        ToneMark::DotBelow,
    ];

    for &(base, modifier, row) in ROWS {
        for (i, &candidate) in row.iter().enumerate() {
            if candidate == lower {
                return Some(DecomposedVowel {
                    base: if is_upper {
                        base.to_ascii_uppercase()
                    } else {
                        base
                    },
                    modifier,
                    tone: TONES[i],
                });
            }
        }
    }

    None
}

/// Converts any Vietnamese text (including NFD combining sequences) to NFC.
#[must_use]
pub fn to_nfc(input: &str) -> String {
    let mut out = String::with_capacity(input.len());

    for grapheme in input.graphemes(true) {
        let mut chars = grapheme.chars();
        let Some(first) = chars.next() else {
            continue;
        };

        if let Some(mut vowel) = decompose_vowel(first) {
            let mut extra = Vec::new();
            let mut valid = true;

            for c in chars {
                match c {
                    '\u{0302}' if vowel.modifier == VowelMod::None => {
                        vowel.modifier = VowelMod::Circumflex;
                    }
                    '\u{0306}' if vowel.modifier == VowelMod::None => {
                        vowel.modifier = VowelMod::Breve;
                    }
                    '\u{031B}' if vowel.modifier == VowelMod::None => {
                        vowel.modifier = VowelMod::Horn;
                    }
                    _ => {
                        if let Some(t) = ToneMark::from_combining_char(c)
                            && vowel.tone == ToneMark::None
                        {
                            vowel.tone = t;
                        } else {
                            valid = false;
                            extra.push(c);
                        }
                    }
                }
            }

            if valid && let Some(composed) = compose_vowel(vowel.base, vowel.modifier, vowel.tone) {
                out.push(composed);
                continue;
            }

            out.push_str(grapheme);
            let _ = extra;
        } else {
            out.push_str(grapheme);
        }
    }

    out
}

/// Converts Vietnamese text to NFD (base character + combining vowel modifier + combining tone mark).
#[must_use]
pub fn to_nfd(input: &str) -> String {
    let nfc = to_nfc(input);
    let mut out = String::with_capacity(nfc.len() * 2);

    for ch in nfc.chars() {
        if let Some(v) = decompose_vowel(ch) {
            out.push(v.base);
            match v.modifier {
                VowelMod::None => {}
                VowelMod::Circumflex => out.push('\u{0302}'),
                VowelMod::Breve => out.push('\u{0306}'),
                VowelMod::Horn => out.push('\u{031B}'),
            }
            if let Some(tone_ch) = v.tone.combining_char() {
                out.push(tone_ch);
            }
        } else {
            out.push(ch);
        }
    }

    out
}

/// Normalizes text according to the selected [`NormalizationForm`].
#[must_use]
pub fn normalize(input: &str, form: NormalizationForm) -> String {
    match form {
        NormalizationForm::Nfc => to_nfc(input),
        NormalizationForm::Nfd => to_nfd(input),
    }
}

/// Returns the number of Unicode extended grapheme clusters in `text`.
#[must_use]
pub fn grapheme_count(text: &str) -> usize {
    text.graphemes(true).count()
}

/// Removes the grapheme cluster immediately before `cursor_grapheme`.
///
/// Returns `Some((updated_text, new_cursor_grapheme))` if a grapheme was removed,
/// or `None` if `cursor_grapheme == 0` or `text` is empty.
#[must_use]
pub fn remove_grapheme_before(text: &str, cursor_grapheme: usize) -> Option<(String, usize)> {
    if cursor_grapheme == 0 || text.is_empty() {
        return None;
    }

    let graphemes: Vec<&str> = text.graphemes(true).collect();
    let clamped_cursor = cursor_grapheme.min(graphemes.len());
    if clamped_cursor == 0 {
        return None;
    }

    let remove_idx = clamped_cursor - 1;
    let mut out = String::with_capacity(text.len());
    for (idx, g) in graphemes.iter().enumerate() {
        if idx != remove_idx {
            out.push_str(g);
        }
    }

    Some((out, remove_idx))
}
