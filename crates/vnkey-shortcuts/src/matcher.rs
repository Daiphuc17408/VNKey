//! Order-independent shortcut matching against key events and combinations.

use vnkey_core::KeyEvent;

use crate::model::{KeyCombination, ShortcutKey, ShortcutModifiers};

/// Matches a [`KeyCombination`] against an input `(modifiers, key)`.
///
/// Modifier order in the original string does not affect matching. Missing or extra
/// modifiers are rejected strictly (e.g., `Ctrl+V` never matches `Super+V` or `Ctrl+Shift+V`).
#[must_use]
pub fn matches_combo(
    binding: &KeyCombination,
    modifiers: ShortcutModifiers,
    key: Option<ShortcutKey>,
) -> bool {
    binding.modifiers == modifiers && binding.key == key
}

/// Matches a [`KeyCombination`] against a [`vnkey_core::KeyEvent`] (press events only).
#[must_use]
pub fn matches_key_event(binding: &KeyCombination, event: &KeyEvent) -> bool {
    if event.is_release {
        return false;
    }
    let mods = ShortcutModifiers::from_core(event.modifiers);
    let key = ShortcutKey::from_core(event.code);
    matches_combo(binding, mods, key)
}
