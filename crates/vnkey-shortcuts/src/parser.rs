//! Shortcut string parser and canonicalizer.

use thiserror::Error;

use crate::model::{KeyCombination, ShortcutKey, ShortcutModifiers};

/// Errors produced when parsing a shortcut string.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ShortcutParseError {
    /// Shortcut string was empty or whitespace-only.
    #[error("shortcut string cannot be empty")]
    Empty,
    /// Trailing, leading, or consecutive `+` produced an empty token.
    #[error("empty key token in shortcut '{0}'")]
    EmptyToken(String),
    /// A modifier was specified more than once (e.g. `Ctrl+Ctrl+Space`).
    #[error("duplicate modifier '{0}'")]
    DuplicateModifier(String),
    /// A modifier-only shortcut had fewer than 2 modifiers or no trigger key.
    #[error("shortcut '{0}' is missing a trigger key")]
    MissingKey(String),
    /// More than one non-modifier trigger key was specified.
    #[error("multiple trigger keys in shortcut '{0}'")]
    MultipleKeys(String),
    /// Unrecognized or unsupported key token.
    #[error("unsupported key '{0}'")]
    UnsupportedKey(String),
}

/// Parses a shortcut string (e.g. `"Ctrl+Space"`, `"CTRL + shift + v"`, `"Alt+Shift"`)
/// into a normalized [`KeyCombination`].
///
/// # Errors
/// Returns [`ShortcutParseError`] if the string is empty, malformed, contains duplicate
/// modifiers, has multiple keys, or lacks a valid trigger.
pub fn parse_shortcut(input: &str) -> Result<KeyCombination, ShortcutParseError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(ShortcutParseError::Empty);
    }

    let mut modifiers = ShortcutModifiers::default();
    let mut key: Option<ShortcutKey> = None;

    for raw_part in trimmed.split('+') {
        let part = raw_part.trim();
        if part.is_empty() {
            return Err(ShortcutParseError::EmptyToken(input.to_string()));
        }

        let lower = part.to_ascii_lowercase();
        match lower.as_str() {
            "ctrl" | "control" => {
                if modifiers.ctrl {
                    return Err(ShortcutParseError::DuplicateModifier("Ctrl".to_string()));
                }
                modifiers.ctrl = true;
            }
            "alt" | "meta" | "mod1" => {
                if modifiers.alt {
                    return Err(ShortcutParseError::DuplicateModifier("Alt".to_string()));
                }
                modifiers.alt = true;
            }
            "shift" => {
                if modifiers.shift {
                    return Err(ShortcutParseError::DuplicateModifier("Shift".to_string()));
                }
                modifiers.shift = true;
            }
            "super" | "win" | "logo" | "mod4" => {
                if modifiers.super_key {
                    return Err(ShortcutParseError::DuplicateModifier("Super".to_string()));
                }
                modifiers.super_key = true;
            }
            _ => {
                let parsed_key = parse_key_token(part)?;
                if key.is_some() {
                    return Err(ShortcutParseError::MultipleKeys(input.to_string()));
                }
                key = Some(parsed_key);
            }
        }
    }

    if key.is_none() && modifiers.count() < 2 {
        return Err(ShortcutParseError::MissingKey(input.to_string()));
    }

    Ok(KeyCombination { modifiers, key })
}

fn parse_key_token(token: &str) -> Result<ShortcutKey, ShortcutParseError> {
    let lower = token.to_ascii_lowercase();
    match lower.as_str() {
        "space" | "spc" => return Ok(ShortcutKey::Space),
        "tab" => return Ok(ShortcutKey::Tab),
        "enter" | "return" => return Ok(ShortcutKey::Enter),
        "esc" | "escape" => return Ok(ShortcutKey::Escape),
        "backspace" | "bksp" => return Ok(ShortcutKey::Backspace),
        "delete" | "del" => return Ok(ShortcutKey::Delete),
        "left" => return Ok(ShortcutKey::Left),
        "right" => return Ok(ShortcutKey::Right),
        "up" => return Ok(ShortcutKey::Up),
        "down" => return Ok(ShortcutKey::Down),
        "home" => return Ok(ShortcutKey::Home),
        "end" => return Ok(ShortcutKey::End),
        "pageup" | "pgup" => return Ok(ShortcutKey::PageUp),
        "pagedown" | "pgdn" => return Ok(ShortcutKey::PageDown),
        _ => {}
    }

    if let Some(rest) = lower.strip_prefix('f')
        && !rest.is_empty()
        && rest.chars().all(|c| c.is_ascii_digit())
        && let Ok(num) = rest.parse::<u8>()
        && (1..=24).contains(&num)
    {
        return Ok(ShortcutKey::Function(num));
    }

    let mut chars = token.chars();
    if let (Some(ch), None) = (chars.next(), chars.next()) {
        if ch.is_ascii_alphabetic() {
            return Ok(ShortcutKey::Char(ch.to_ascii_uppercase()));
        }
        if ch.is_ascii_digit() {
            return Ok(ShortcutKey::Digit((ch as u8) - b'0'));
        }
    }

    Err(ShortcutParseError::UnsupportedKey(token.to_string()))
}
