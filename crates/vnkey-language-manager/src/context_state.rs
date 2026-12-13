//! Per-`InputContext` runtime state with independent Vietnamese typing-method preservation.

use vnkey_core::{InputLanguage, VietnameseMethod};

/// Per-input-context language and typing-method state.
///
/// `vietnamese_method` is preserved independently when switching away from Vietnamese
/// (e.g., `VN + VNI -> EN -> VN + VNI`). `revision` increments only on state transitions,
/// never per keystroke.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputContextState {
    /// Ephemeral context identifier (never used as application identity).
    pub context_id: String,
    /// Normalized application identifier if known (e.g. `"code"`, `"firefox"`).
    pub application_id: Option<String>,
    /// Currently active input language for this context.
    pub active_language: InputLanguage,
    /// Preserved Vietnamese typing method for this context.
    pub vietnamese_method: VietnameseMethod,
    /// Whether VNKey input processing is enabled in this context.
    pub enabled: bool,
    /// `true` if the user explicitly switched language in the current focus session.
    pub manual_override: bool,
    /// Monotonically increasing context state revision.
    pub revision: u64,
}

impl InputContextState {
    /// Creates a new `InputContextState` with initial values and revision `1`.
    #[must_use]
    pub fn new(
        context_id: impl Into<String>,
        application_id: Option<String>,
        active_language: InputLanguage,
        vietnamese_method: VietnameseMethod,
        enabled: bool,
    ) -> Self {
        Self {
            context_id: context_id.into(),
            application_id,
            active_language,
            vietnamese_method,
            enabled,
            manual_override: false,
            revision: 1,
        }
    }

    pub(crate) fn bump_revision(&mut self) -> u64 {
        self.revision = self.revision.saturating_add(1);
        self.revision
    }
}
