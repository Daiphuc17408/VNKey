//! Key event types and modifier representations for `vnkey-core`.

/// Keyboard modifier flags associated with a key event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct Modifiers {
    /// Control key is held.
    pub ctrl: bool,
    /// Alt / Meta key is held.
    pub alt: bool,
    /// Super / Logo key is held.
    pub super_key: bool,
    /// Shift key is held.
    pub shift: bool,
    /// Caps Lock is active.
    pub caps_lock: bool,
}

impl Modifiers {
    /// Returns `true` if any command modifier (`Ctrl`, `Alt`, or `Super`) is active.
    #[must_use]
    pub const fn has_command_modifier(self) -> bool {
        self.ctrl || self.alt || self.super_key
    }
}

/// Logical key code independent of X11, Wayland, or Fcitx5 keyval constants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyCode {
    /// Printable Unicode character.
    Char(char),
    /// Backspace key.
    Backspace,
    /// Enter / Return key.
    Enter,
    /// Tab key.
    Tab,
    /// Space bar.
    Space,
    /// Escape key.
    Escape,
    /// Left arrow key.
    Left,
    /// Right arrow key.
    Right,
    /// Up arrow key.
    Up,
    /// Down arrow key.
    Down,
    /// Home key.
    Home,
    /// End key.
    End,
    /// Page Up key.
    PageUp,
    /// Page Down key.
    PageDown,
    /// Forward Delete key.
    Delete,
    /// Any other platform-specific key code.
    Other(u32),
}

impl KeyCode {
    /// Returns `true` if the key is a cursor navigation key.
    #[must_use]
    pub const fn is_navigation(self) -> bool {
        matches!(
            self,
            Self::Left
                | Self::Right
                | Self::Up
                | Self::Down
                | Self::Home
                | Self::End
                | Self::PageUp
                | Self::PageDown
        )
    }
}

/// A single key press or release event routed into an [`InputEngine`](crate::InputEngine).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct KeyEvent {
    /// Logical key code.
    pub code: KeyCode,
    /// Active keyboard modifiers.
    pub modifiers: Modifiers,
    /// `true` for key release events, `false` for key press events.
    pub is_release: bool,
}

impl KeyEvent {
    /// Creates a key press event with no modifiers.
    #[must_use]
    pub const fn press(code: KeyCode) -> Self {
        Self {
            code,
            modifiers: Modifiers {
                ctrl: false,
                alt: false,
                super_key: false,
                shift: false,
                caps_lock: false,
            },
            is_release: false,
        }
    }

    /// Creates a key press event for a character with no command modifiers.
    #[must_use]
    pub const fn char_press(ch: char) -> Self {
        Self::press(KeyCode::Char(ch))
    }

    /// Creates a key release event with no modifiers.
    #[must_use]
    pub const fn release(code: KeyCode) -> Self {
        Self {
            code,
            modifiers: Modifiers {
                ctrl: false,
                alt: false,
                super_key: false,
                shift: false,
                caps_lock: false,
            },
            is_release: true,
        }
    }

    /// Returns a copy of this event with the given modifiers.
    #[must_use]
    pub const fn with_modifiers(mut self, modifiers: Modifiers) -> Self {
        self.modifiers = modifiers;
        self
    }
}
