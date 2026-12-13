//! Configuration validation using `vnkey-config` and `vnkey-shortcuts`.

use vnkey_config::{VnkeyConfig, extract_shortcut_bindings, validate_config};
use vnkey_shortcuts::{ConflictSeverity, detect_conflicts, validate_binding};

use crate::model::{IssueSeverity, ValidationIssue, ValidationReport};

/// Validates a draft [`VnkeyConfig`] and surfaces both blocking errors and non-blocking warnings.
#[must_use]
pub fn validate_draft_config(cfg: &VnkeyConfig) -> ValidationReport {
    let mut issues = Vec::new();
    let mut has_config_error = false;

    if let Err(err) = validate_config(cfg) {
        has_config_error = true;
        issues.push(ValidationIssue {
            field: "config".to_string(),
            severity: IssueSeverity::Error,
            message: err.to_string(),
        });
    }

    if let Ok(bindings) = extract_shortcut_bindings(cfg) {
        for binding in &bindings {
            if let Err(err) = validate_binding(binding) {
                issues.push(ValidationIssue {
                    field: "shortcuts".to_string(),
                    severity: IssueSeverity::Error,
                    message: err.to_string(),
                });
            }
        }

        for report in detect_conflicts(&bindings) {
            if report.severity == ConflictSeverity::Conflict && has_config_error {
                // Already reported as a blocking validation error by `validate_config`.
                continue;
            }
            let severity = match report.severity {
                ConflictSeverity::Conflict => IssueSeverity::Error,
                ConflictSeverity::Warning | ConflictSeverity::Unknown => IssueSeverity::Warning,
            };
            issues.push(ValidationIssue {
                field: "shortcuts".to_string(),
                severity,
                message: report.reason,
            });
        }
    }

    ValidationReport { issues }
}
