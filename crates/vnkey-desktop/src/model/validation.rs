//! Validation issue and report models for the desktop settings UI.

/// Severity of a configuration validation finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IssueSeverity {
    /// Blocks saving.
    Error,
    /// Non-blocking warning (e.g. cross-scope shortcut overlap or unverified global backend).
    Warning,
}

/// A single validation issue attached to a logical settings field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationIssue {
    /// Logical field path (e.g. `"general.default_language"` or `"shortcuts.switch_language"`).
    pub field: String,
    /// Severity level.
    pub severity: IssueSeverity,
    /// Human-readable explanation.
    pub message: String,
}

/// Aggregated validation report for a draft configuration.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ValidationReport {
    /// All errors and warnings detected.
    pub issues: Vec<ValidationIssue>,
}

impl ValidationReport {
    /// Returns `true` if there are any blocking [`IssueSeverity::Error`] findings.
    #[must_use]
    pub fn has_errors(&self) -> bool {
        self.issues
            .iter()
            .any(|i| i.severity == IssueSeverity::Error)
    }

    /// Returns all error messages joined for summary display.
    #[must_use]
    pub fn error_summary(&self) -> String {
        self.issues
            .iter()
            .filter(|i| i.severity == IssueSeverity::Error)
            .map(|i| format!("{}: {}", i.field, i.message))
            .collect::<Vec<_>>()
            .join("; ")
    }
}
