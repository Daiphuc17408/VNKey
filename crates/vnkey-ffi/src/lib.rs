//! `vnkey-ffi`: Stable C ABI exposing VNKey core engine, context lifecycle, and async daemon sync.
//!
//! # Panic Strategy
//! All `extern "C"` functions wrap execution in `std::panic::catch_unwind` (effective under
//! `panic = "unwind"`, the workspace default). If compiled with `panic = "abort"`, Rust will
//! abort the process instead of unwinding.

#![warn(missing_docs)]

pub mod abi;
pub mod registry;
pub mod sync;
pub mod types;

pub use abi::*;
pub use types::{
    VnkeyActionKind, VnkeyEngineHandle, VnkeyError, VnkeyInputContextHandle, VnkeyKeyEvent,
    VnkeyLanguage, VnkeyMethod, VnkeyNormalization, VnkeyShortcutAction,
};
