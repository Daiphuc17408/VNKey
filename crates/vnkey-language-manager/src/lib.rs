//! `vnkey-language-manager`: Event-driven language switching and state machine for VNKey.

#![warn(missing_docs)]

pub mod context_state;
pub mod global_state;
pub mod transition;

pub use context_state::InputContextState;
pub use global_state::GlobalState;
pub use transition::{LanguageManager, StateChangedEvent, StateError};
