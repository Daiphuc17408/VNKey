//! `vnkey-shortcuts`: Structured shortcut model, parser, matcher, validator, and conflict detector.

#![warn(missing_docs)]

pub mod conflict;
pub mod matcher;
pub mod model;
pub mod parser;
pub mod validator;

pub use conflict::{ConflictReport, ConflictSeverity, detect_conflicts};
pub use matcher::{matches_combo, matches_key_event};
pub use model::{
    KeyCombination, ShortcutAction, ShortcutBackend, ShortcutBinding, ShortcutKey,
    ShortcutModifiers, ShortcutScope,
};
pub use parser::{ShortcutParseError, parse_shortcut};
pub use validator::{ShortcutValidationError, validate_binding};
