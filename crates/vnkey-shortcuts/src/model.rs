//! Structured shortcut types, scopes, actions, and future backend trait.

use std::fmt;

use serde::{Deserialize, Serialize};
use vnkey_core::{KeyCode, Modifiers};

/// Modifier keys supported in shortcut combinations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash, Serialize, Deserialize)]
pub struct ShortcutModifiers {
    /// Control key.
    pub ctrl: bool,
    /// Alt / Meta key.
    pub alt: bool,
    /// Shift key.
    pub shift: bool,
    /// Super / Logo key.
    pub super_key: bool,
}

impl ShortcutModifiers {
    /// Returns the number of active modifiers.
    #[must_use]
    pub const fn count(self) -> u8 {
        (self.ctrl as u8) + (self.alt as u8) + (self.shift as u8) + (self.super_key as u8)
    }

    /// Returns `true` if no modifier is active.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.count() == 0
    }

    /// Converts from [`vnkey_core::Modifiers`] (ignoring CapsLock).
    #[must_use]
    pub const fn from_core(m: Modifiers) -> Self {
        Self {
            ctrl: m.ctrl,
            alt: m.alt,
            shift: m.shift,
            super_key: m.super_key,
        }
    }
}

/// Primary non-modifier key in a shortcut combination.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ShortcutKey {
    /// Uppercase ASCII letter (`A`–`Z`).
    Char(char),
    /// ASCII digit (`0`–`9`).
    Digit(u8),
    /// Function key (`F1`–`F24`).
    Function(u8),
    /// Space bar.
    Space,
    /// Tab key.
    Tab,
    /// Enter / Return key.
    Enter,
    /// Escape key.
    Escape,
    /// Backspace key.
    Backspace,
    /// Delete key.
    Delete,
    /// Left arrow.
    Left,
    /// Right arrow.
    Right,
    /// Up arrow.
    Up,
    /// Down arrow.
    Down,
    /// Home key.
    Home,
    /// End key.
    End,
    /// Page Up key.
    PageUp,
    /// Page Down key.
    PageDown,
}

impl ShortcutKey {
    /// Converts from [`vnkey_core::KeyCode`] if representable as a shortcut key.
    #[must_use]
    pub const fn from_core(code: KeyCode) -> Option<Self> {
        match code {
            KeyCode::Char(c) if c.is_ascii_alphabetic() => Some(Self::Char(c.to_ascii_uppercase())),
            KeyCode::Char(c) if c.is_ascii_digit() => Some(Self::Digit((c as u8) - b'0')),
            KeyCode::Space => Some(Self::Space),
            KeyCode::Tab => Some(Self::Tab),
            KeyCode::Enter => Some(Self::Enter),
            KeyCode::Escape => Some(Self::Escape),
            KeyCode::Backspace => Some(Self::Backspace),
            KeyCode::Delete => Some(Self::Delete),
            KeyCode::Left => Some(Self::Left),
            KeyCode::Right => Some(Self::Right),
            KeyCode::Up => Some(Self::Up),
            KeyCode::Down => Some(Self::Down),
            KeyCode::Home => Some(Self::Home),
            KeyCode::End => Some(Self::End),
            KeyCode::PageUp => Some(Self::PageUp),
            KeyCode::PageDown => Some(Self::PageDown),
            _ => None,
        }
    }
}

impl fmt::Display for ShortcutKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Char(c) => write!(f, "{}", c.to_ascii_uppercase()),
            Self::Digit(d) => write!(f, "{d}"),
            Self::Function(n) => write!(f, "F{n}"),
            Self::Space => f.write_str("Space"),
            Self::Tab => f.write_str("Tab"),
            Self::Enter => f.write_str("Enter"),
            Self::Escape => f.write_str("Escape"),
            Self::Backspace => f.write_str("Backspace"),
            Self::Delete => f.write_str("Delete"),
            Self::Left => f.write_str("Left"),
            Self::Right => f.write_str("Right"),
            Self::Up => f.write_str("Up"),
            Self::Down => f.write_str("Down"),
            Self::Home => f.write_str("Home"),
            Self::End => f.write_str("End"),
            Self::PageUp => f.write_str("PageUp"),
            Self::PageDown => f.write_str("PageDown"),
        }
    }
}

/// Canonical representation of a keyboard shortcut.
///
/// Supports both standard `modifiers + key` shortcuts (e.g. `Ctrl+Space`) and
/// modifier-only combos of 2+ modifiers (e.g. `Alt+Shift`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct KeyCombination {
    /// Active modifier keys.
    pub modifiers: ShortcutModifiers,
    /// Optional non-modifier trigger key (`None` for modifier-only combos like `Alt+Shift`).
    pub key: Option<ShortcutKey>,
}

impl KeyCombination {
    /// Serializes this combination into canonical string form (e.g. `"Ctrl+Shift+V"`).
    #[must_use]
    pub fn to_canonical(&self) -> String {
        let mut parts: Vec<String> = Vec::with_capacity(5);
        if self.modifiers.ctrl {
            parts.push("Ctrl".to_string());
        }
        if self.modifiers.alt {
            parts.push("Alt".to_string());
        }
        if self.modifiers.shift {
            parts.push("Shift".to_string());
        }
        if self.modifiers.super_key {
            parts.push("Super".to_string());
        }
        if let Some(key) = self.key {
            parts.push(key.to_string());
        }
        parts.join("+")
    }
}

impl fmt::Display for KeyCombination {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_canonical())
    }
}

/// Logical VNKey action triggered by a shortcut.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ShortcutAction {
    /// Toggle between Vietnamese and English.
    ToggleVietnameseEnglish,
    /// Cycle to the next enabled input language.
    NextLanguage,
    /// Cycle Vietnamese typing method (Telex / VNI / VIQR).
    SwitchTypingMethod,
    /// Switch directly to English.
    SwitchToEnglish,
    /// Switch directly to Japanese (when enabled).
    SwitchToJapanese,
    /// Undo active Vietnamese composition to raw ASCII.
    UndoComposition,
    /// Enable or disable VNKey.
    ToggleEnabled,
    /// Named custom action.
    Custom(String),
}

/// Scope in which a shortcut is registered and active.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ShortcutScope {
    /// System-wide shortcut (requires a global backend such as XDG Portal).
    Global,
    /// Active only when an input context has focus (e.g. Fcitx5 key filter).
    InputContext,
    /// Internal to VNKey composition/UI handling.
    Internal,
}

/// A configured shortcut binding linking an action, combination, scope, and enabled flag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShortcutBinding {
    /// Action to trigger.
    pub action: ShortcutAction,
    /// Parsed canonical key combination.
    pub combination: KeyCombination,
    /// Intended execution scope.
    pub scope: ShortcutScope,
    /// Whether this binding is currently active.
    pub enabled: bool,
}

/// Future backend abstraction for registering shortcuts on X11/Wayland/Fcitx5.
///
/// Implemented in later milestones (M3/M5); defined here to keep M2 backend-ready.
pub trait ShortcutBackend {
    /// Human-readable backend name (e.g., `"xdg-portal"`, `"fcitx5-context"`).
    fn name(&self) -> &'static str;

    /// Whether this backend can handle [`ShortcutScope::Global`] shortcuts.
    fn supports_global_scope(&self) -> bool;
}
