//! C ABI-compatible `#[repr(i32)]` enums and `#[repr(C)]` structs for `vnkey-ffi`.

use vnkey_core::{
    InputLanguage, KeyCode, KeyEvent, Modifiers, NormalizationForm, VietnameseMethod,
};

/// Opaque engine handle ID (`0` is invalid).
pub type VnkeyEngineHandle = u64;

/// Opaque input context handle ID (`0` is invalid).
pub type VnkeyInputContextHandle = u64;

/// Stable integer error codes returned across the C ABI boundary.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VnkeyError {
    /// Operation succeeded.
    Ok = 0,
    /// Invalid pointer, length, enum value, or argument.
    InvalidArgument = 1,
    /// Handle is `0`, unknown, or already destroyed.
    InvalidHandle = 2,
    /// Caller-supplied output buffer is smaller than required UTF-8 byte length.
    BufferTooSmall = 3,
    /// Input bytes were not valid UTF-8.
    InvalidUtf8 = 4,
    /// Core engine returned an error.
    EngineError = 5,
    /// Internal synchronization/lock error.
    InternalError = 6,
    /// A Rust panic was caught at the FFI boundary (context is poisoned until reset/destroyed).
    Panic = 7,
    /// Requested language is not implemented in this version.
    UnsupportedLanguage = 8,
}

/// C-compatible input language identifier.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VnkeyLanguage {
    /// Vietnamese.
    Vn = 0,
    /// English.
    En = 1,
    /// Japanese (future).
    Jp = 2,
    /// Korean (future).
    Kr = 3,
    /// Chinese (future).
    Cn = 4,
}

impl TryFrom<i32> for VnkeyLanguage {
    type Error = VnkeyError;

    fn try_from(v: i32) -> Result<Self, Self::Error> {
        match v {
            0 => Ok(Self::Vn),
            1 => Ok(Self::En),
            2 => Ok(Self::Jp),
            3 => Ok(Self::Kr),
            4 => Ok(Self::Cn),
            _ => Err(VnkeyError::InvalidArgument),
        }
    }
}

impl From<VnkeyLanguage> for InputLanguage {
    fn from(l: VnkeyLanguage) -> Self {
        match l {
            VnkeyLanguage::Vn => Self::Vn,
            VnkeyLanguage::En => Self::En,
            VnkeyLanguage::Jp => Self::Jp,
            VnkeyLanguage::Kr => Self::Kr,
            VnkeyLanguage::Cn => Self::Cn,
        }
    }
}

impl From<InputLanguage> for VnkeyLanguage {
    fn from(l: InputLanguage) -> Self {
        match l {
            InputLanguage::Vn => Self::Vn,
            InputLanguage::En => Self::En,
            InputLanguage::Jp => Self::Jp,
            InputLanguage::Kr => Self::Kr,
            InputLanguage::Cn => Self::Cn,
        }
    }
}

/// C-compatible Vietnamese typing method identifier.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VnkeyMethod {
    /// Telex.
    Telex = 0,
    /// VNI.
    Vni = 1,
    /// VIQR.
    Viqr = 2,
    /// Custom rules.
    Custom = 3,
}

impl TryFrom<i32> for VnkeyMethod {
    type Error = VnkeyError;

    fn try_from(v: i32) -> Result<Self, Self::Error> {
        match v {
            0 => Ok(Self::Telex),
            1 => Ok(Self::Vni),
            2 => Ok(Self::Viqr),
            3 => Ok(Self::Custom),
            _ => Err(VnkeyError::InvalidArgument),
        }
    }
}

impl From<VnkeyMethod> for VietnameseMethod {
    fn from(m: VnkeyMethod) -> Self {
        match m {
            VnkeyMethod::Telex => Self::Telex,
            VnkeyMethod::Vni => Self::Vni,
            VnkeyMethod::Viqr => Self::Viqr,
            VnkeyMethod::Custom => Self::Custom,
        }
    }
}

impl From<VietnameseMethod> for VnkeyMethod {
    fn from(m: VietnameseMethod) -> Self {
        match m {
            VietnameseMethod::Telex => Self::Telex,
            VietnameseMethod::Vni => Self::Vni,
            VietnameseMethod::Viqr => Self::Viqr,
            VietnameseMethod::Custom => Self::Custom,
        }
    }
}

/// C-compatible Unicode normalization form.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VnkeyNormalization {
    /// NFC (precomposed).
    Nfc = 0,
    /// NFD (decomposed).
    Nfd = 1,
}

impl TryFrom<i32> for VnkeyNormalization {
    type Error = VnkeyError;

    fn try_from(v: i32) -> Result<Self, Self::Error> {
        match v {
            0 => Ok(Self::Nfc),
            1 => Ok(Self::Nfd),
            _ => Err(VnkeyError::InvalidArgument),
        }
    }
}

impl From<VnkeyNormalization> for NormalizationForm {
    fn from(n: VnkeyNormalization) -> Self {
        match n {
            VnkeyNormalization::Nfc => Self::Nfc,
            VnkeyNormalization::Nfd => Self::Nfd,
        }
    }
}

/// C-compatible [`vnkey_core::EngineAction`] discriminant.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VnkeyActionKind {
    /// Forward key unmodified.
    Forward = 0,
    /// Consume key silently.
    Consumed = 1,
    /// Update preedit text and cursor.
    UpdatePreedit = 2,
    /// Commit finalized text and clear preedit.
    Commit = 3,
    /// Commit finalized text and display new preedit.
    CommitAndPreedit = 4,
    /// Commit pending text and forward triggering key.
    CommitAndForward = 5,
}

/// C-compatible key event passed into `vnkey_process_key`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VnkeyKeyEvent {
    /// [`VnkeyKeyCode`] integer discriminant.
    pub key_code: i32,
    /// Unicode scalar value when `key_code == 0` (`CHAR`).
    pub unicode_scalar: u32,
    /// Platform-specific raw keycode when `key_code == 15` (`OTHER`).
    pub raw_code: u32,
    /// Modifier bitmask (`CTRL=1, ALT=2, SUPER=4, SHIFT=8, CAPS_LOCK=16`).
    pub modifiers: u32,
    /// `true` on key release, `false` on key press.
    pub is_release: bool,
}

impl TryFrom<&VnkeyKeyEvent> for KeyEvent {
    type Error = VnkeyError;

    fn try_from(ev: &VnkeyKeyEvent) -> Result<Self, Self::Error> {
        let code = match ev.key_code {
            0 => {
                let ch = char::from_u32(ev.unicode_scalar).ok_or(VnkeyError::InvalidArgument)?;
                KeyCode::Char(ch)
            }
            1 => KeyCode::Backspace,
            2 => KeyCode::Enter,
            3 => KeyCode::Tab,
            4 => KeyCode::Space,
            5 => KeyCode::Escape,
            6 => KeyCode::Left,
            7 => KeyCode::Right,
            8 => KeyCode::Up,
            9 => KeyCode::Down,
            10 => KeyCode::Home,
            11 => KeyCode::End,
            12 => KeyCode::PageUp,
            13 => KeyCode::PageDown,
            14 => KeyCode::Delete,
            15 => KeyCode::Other(ev.raw_code),
            _ => return Err(VnkeyError::InvalidArgument),
        };

        let modifiers = Modifiers {
            ctrl: (ev.modifiers & (1 << 0)) != 0,
            alt: (ev.modifiers & (1 << 1)) != 0,
            super_key: (ev.modifiers & (1 << 2)) != 0,
            shift: (ev.modifiers & (1 << 3)) != 0,
            caps_lock: (ev.modifiers & (1 << 4)) != 0,
        };

        Ok(Self {
            code,
            modifiers,
            is_release: ev.is_release,
        })
    }
}

/// C-compatible shortcut action identifier matched by `vnkey_engine_match_shortcut`.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VnkeyShortcutAction {
    /// Key event did not match any configured shortcut.
    None = 0,
    /// Toggle primary language (`VN` <-> `EN`).
    SwitchLanguage = 1,
    /// Cycle through enabled languages.
    NextLanguage = 2,
    /// Cycle Vietnamese typing method (`Telex` -> `VNI` -> `VIQR`).
    SwitchMethod = 3,
    /// Undo active composition.
    UndoComposition = 4,
}
