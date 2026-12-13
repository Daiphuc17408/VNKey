//! Shortcut binding validation rules.

use thiserror::Error;

use crate::model::{ShortcutAction, ShortcutBinding, ShortcutScope};

/// Errors produced when validating shortcut bindings.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ShortcutValidationError {
    /// Internal-only action was configured with `Global` scope.
    #[error("internal action {0:?} cannot use Global scope")]
    InvalidScopeForAction(ShortcutAction),
    /// A modifier-only binding was assigned to a non-supported scope.
    #[error("modifier-only shortcut '{0}' must specify at least 2 modifiers")]
    InvalidModifierOnlyBinding(String),
}

/// Validates a single [`ShortcutBinding`].
///
/// # Errors
/// Returns [`ShortcutValidationError`] if the binding violates scope or structure invariants.
pub fn validate_binding(binding: &ShortcutBinding) -> Result<(), ShortcutValidationError> {
    if binding.combination.key.is_none() && binding.combination.modifiers.count() < 2 {
        return Err(ShortcutValidationError::InvalidModifierOnlyBinding(
            binding.combination.to_canonical(),
        ));
    }

    if matches!(binding.action, ShortcutAction::UndoComposition)
        && binding.scope == ShortcutScope::Global
    {
        return Err(ShortcutValidationError::InvalidScopeForAction(
            binding.action.clone(),
        ));
    }

    Ok(())
}
