//! `vnkey-core`: Framework-independent input processing and composition engine for VNKey.

#![warn(missing_docs)]

pub mod action;
pub mod composition;
pub mod engine;
pub mod engines;
pub mod key_event;
pub mod unicode;

pub use action::EngineAction;
pub use composition::CompositionState;
pub use engine::{EngineError, InputEngine, InputLanguage, VietnameseMethod, VnkeyEngine};
pub use engines::CustomRuleSet;
pub use key_event::{KeyCode, KeyEvent, Modifiers};
pub use unicode::{NormalizationForm, ToneStyle};
