//! Explicit engine output actions for key processing.

/// Deterministic result produced by processing a single [`KeyEvent`](crate::KeyEvent).
///
/// Each key event is processed once and maps to exactly one `EngineAction`:
/// - `Forward`: Key was not consumed; forward it unmodified to the client application.
/// - `Consumed`: Key was absorbed internally without changing visible preedit or committing.
/// - `UpdatePreedit`: Replace the client's inline preedit text and grapheme cursor position.
/// - `Commit`: Commit finalized text to the client and clear the active composition buffer.
/// - `CommitAndPreedit`: Commit finalized text first, then immediately display a new preedit.
/// - `CommitAndForward`: Commit pending text first, then forward the triggering key unmodified.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineAction {
    /// Pass the key event unmodified to the client application.
    Forward,
    /// Key was consumed internally without visible preedit or commit output.
    Consumed,
    /// Update the active preedit string and grapheme-cluster cursor position.
    UpdatePreedit {
        /// Preedit text normalized according to the engine's normalization form.
        text: String,
        /// Cursor position in extended grapheme clusters within `text`.
        cursor_grapheme: usize,
    },
    /// Commit finalized text and clear the composition buffer.
    Commit {
        /// Text to commit to the client application.
        text: String,
    },
    /// Commit finalized text first, then update preedit with a new composition segment.
    CommitAndPreedit {
        /// Text to commit first.
        commit: String,
        /// New preedit text to display after committing.
        preedit: String,
        /// Cursor position in extended grapheme clusters within `preedit`.
        cursor_grapheme: usize,
    },
    /// Commit finalized text first, then forward the triggering key event.
    CommitAndForward {
        /// Pending text to commit before forwarding the triggering key.
        commit: String,
    },
}

impl EngineAction {
    /// Returns `true` if the triggering key should be forwarded to the client application.
    #[must_use]
    pub const fn should_forward(&self) -> bool {
        matches!(self, Self::Forward | Self::CommitAndForward { .. })
    }

    /// Returns committed text if this action commits any text.
    #[must_use]
    pub fn committed_text(&self) -> Option<&str> {
        match self {
            Self::Commit { text } => Some(text.as_str()),
            Self::CommitAndPreedit { commit, .. } | Self::CommitAndForward { commit } => {
                Some(commit.as_str())
            }
            Self::Forward | Self::Consumed | Self::UpdatePreedit { .. } => None,
        }
    }

    /// Returns preedit text if this action updates preedit.
    #[must_use]
    pub fn preedit_text(&self) -> Option<&str> {
        match self {
            Self::UpdatePreedit { text, .. } => Some(text.as_str()),
            Self::CommitAndPreedit { preedit, .. } => Some(preedit.as_str()),
            Self::Forward
            | Self::Consumed
            | Self::Commit { .. }
            | Self::CommitAndForward { .. } => None,
        }
    }
}
