//! Conflict detection between VNKey bindings and known Linux desktop / Fcitx5 shortcuts.

use crate::model::{KeyCombination, ShortcutAction, ShortcutBinding, ShortcutScope};
use crate::parser::parse_shortcut;

/// Severity of a detected shortcut collision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ConflictSeverity {
    /// Definite conflict (e.g., two enabled VNKey actions share the same combo in the same scope).
    Conflict,
    /// Potential conflict with common Fcitx5, XKB, GNOME, or KDE desktop defaults.
    Warning,
    /// Cross-scope or global availability cannot be verified without a live desktop backend.
    Unknown,
}

/// Detailed report for a shortcut conflict, warning, or unknown global availability.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConflictReport {
    /// Severity level.
    pub severity: ConflictSeverity,
    /// Primary action involved.
    pub action_a: ShortcutAction,
    /// Conflicting secondary action (if intra-VNKey).
    pub action_b: Option<ShortcutAction>,
    /// Key combination involved.
    pub combination: KeyCombination,
    /// Human-readable explanation.
    pub reason: String,
}

/// Analyzes a slice of [`ShortcutBinding`]s for intra-VNKey conflicts, cross-scope overlaps,
/// and known Fcitx5 / desktop environment collisions.
#[must_use]
pub fn detect_conflicts(bindings: &[ShortcutBinding]) -> Vec<ConflictReport> {
    let mut reports = Vec::new();

    for (i, a) in bindings.iter().enumerate() {
        if !a.enabled {
            continue;
        }

        // 1. Check pairwise intra-VNKey collisions.
        for b in bindings.iter().skip(i + 1) {
            if !b.enabled {
                continue;
            }
            if a.combination == b.combination {
                if a.scope == b.scope {
                    reports.push(ConflictReport {
                        severity: ConflictSeverity::Conflict,
                        action_a: a.action.clone(),
                        action_b: Some(b.action.clone()),
                        combination: a.combination,
                        reason: format!(
                            "duplicate shortcut '{}' in {:?} scope",
                            a.combination, a.scope
                        ),
                    });
                } else {
                    reports.push(ConflictReport {
                        severity: ConflictSeverity::Warning,
                        action_a: a.action.clone(),
                        action_b: Some(b.action.clone()),
                        combination: a.combination,
                        reason: format!(
                            "shortcut '{}' is bound across both {:?} and {:?} scopes",
                            a.combination, a.scope, b.scope
                        ),
                    });
                }
            }
        }

        // 2. Check known Fcitx5 / XKB / DE defaults (never assume global availability).
        let canonical = a.combination.to_canonical();
        if let Ok(ctrl_space) = parse_shortcut("Ctrl+Space")
            && a.combination == ctrl_space
        {
            reports.push(ConflictReport {
                severity: ConflictSeverity::Warning,
                action_a: a.action.clone(),
                action_b: None,
                combination: a.combination,
                reason: "Ctrl+Space may conflict with Fcitx5 default input-method trigger"
                    .to_string(),
            });
        } else if let Ok(alt_shift) = parse_shortcut("Alt+Shift")
            && a.combination == alt_shift
        {
            reports.push(ConflictReport {
                severity: ConflictSeverity::Warning,
                action_a: a.action.clone(),
                action_b: None,
                combination: a.combination,
                reason: "Alt+Shift may conflict with XKB/desktop keyboard layout switching"
                    .to_string(),
            });
        } else if let Ok(super_space) = parse_shortcut("Super+Space")
            && a.combination == super_space
        {
            reports.push(ConflictReport {
                severity: ConflictSeverity::Warning,
                action_a: a.action.clone(),
                action_b: None,
                combination: a.combination,
                reason: "Super+Space is commonly reserved by GNOME/KDE for input source switching"
                    .to_string(),
            });
        } else if a.scope == ShortcutScope::Global {
            reports.push(ConflictReport {
                severity: ConflictSeverity::Unknown,
                action_a: a.action.clone(),
                action_b: None,
                combination: a.combination,
                reason: format!(
                    "global availability of '{canonical}' depends on active desktop portal/WM backend"
                ),
            });
        }
    }

    reports
}
