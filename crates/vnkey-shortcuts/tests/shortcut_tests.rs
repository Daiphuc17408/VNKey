//! Comprehensive unit and integration tests for `vnkey-shortcuts`.

use vnkey_core::{KeyCode, KeyEvent, Modifiers};
use vnkey_shortcuts::{
    ConflictSeverity, ShortcutAction, ShortcutBinding, ShortcutKey, ShortcutModifiers,
    ShortcutParseError, ShortcutScope, ShortcutValidationError, detect_conflicts, matches_combo,
    matches_key_event, parse_shortcut, validate_binding,
};

#[test]
fn parses_and_canonicalizes_valid_shortcuts() {
    let a = parse_shortcut("CTRL + SPACE").unwrap();
    let b = parse_shortcut("Ctrl+Space").unwrap();
    let c = parse_shortcut("ctrl+space").unwrap();
    assert_eq!(a, b);
    assert_eq!(b, c);
    assert_eq!(a.to_canonical(), "Ctrl+Space");

    let reordered = parse_shortcut("shift + super + v").unwrap();
    assert_eq!(reordered.to_canonical(), "Shift+Super+V");

    let mod_only = parse_shortcut("alt+shift").unwrap();
    assert_eq!(mod_only.to_canonical(), "Alt+Shift");
    assert_eq!(mod_only.key, None);

    let fkey = parse_shortcut("Ctrl+F12").unwrap();
    assert_eq!(fkey.key, Some(ShortcutKey::Function(12)));
}

#[test]
fn rejects_invalid_shortcuts() {
    assert_eq!(parse_shortcut(""), Err(ShortcutParseError::Empty));
    assert_eq!(
        parse_shortcut("Ctrl++Space"),
        Err(ShortcutParseError::EmptyToken("Ctrl++Space".to_string()))
    );
    assert_eq!(
        parse_shortcut("Ctrl+Ctrl+Space"),
        Err(ShortcutParseError::DuplicateModifier("Ctrl".to_string()))
    );
    assert_eq!(
        parse_shortcut("Ctrl"),
        Err(ShortcutParseError::MissingKey("Ctrl".to_string()))
    );
    assert_eq!(
        parse_shortcut("Ctrl+A+B"),
        Err(ShortcutParseError::MultipleKeys("Ctrl+A+B".to_string()))
    );
    assert_eq!(
        parse_shortcut("Ctrl+HyperKey"),
        Err(ShortcutParseError::UnsupportedKey("HyperKey".to_string()))
    );
}

#[test]
fn matcher_is_strict_and_order_independent() {
    let combo_a = parse_shortcut("Shift+Ctrl+V").unwrap();
    let combo_b = parse_shortcut("Ctrl+Shift+V").unwrap();
    assert_eq!(combo_a, combo_b);

    let ev_match = KeyEvent::char_press('v').with_modifiers(Modifiers {
        ctrl: true,
        shift: true,
        ..Modifiers::default()
    });
    assert!(matches_key_event(&combo_a, &ev_match));

    // Must not confuse Ctrl with Super.
    let ev_super = KeyEvent::char_press('v').with_modifiers(Modifiers {
        super_key: true,
        shift: true,
        ..Modifiers::default()
    });
    assert!(!matches_key_event(&combo_a, &ev_super));

    // Missing Shift must not match.
    let ev_missing_shift = KeyEvent::char_press('v').with_modifiers(Modifiers {
        ctrl: true,
        ..Modifiers::default()
    });
    assert!(!matches_key_event(&combo_a, &ev_missing_shift));

    // Extra Alt must not match.
    assert!(!matches_combo(
        &combo_a,
        ShortcutModifiers {
            ctrl: true,
            shift: true,
            alt: true,
            super_key: false,
        },
        Some(ShortcutKey::Char('V'))
    ));

    // Release events must not match.
    let ev_release = KeyEvent::release(KeyCode::Char('v')).with_modifiers(Modifiers {
        ctrl: true,
        shift: true,
        ..Modifiers::default()
    });
    assert!(!matches_key_event(&combo_a, &ev_release));
}

#[test]
fn detects_same_scope_conflicts_cross_scope_warnings_and_unknown_global() {
    let bindings = vec![
        ShortcutBinding {
            action: ShortcutAction::ToggleVietnameseEnglish,
            combination: parse_shortcut("Super+Shift+V").unwrap(),
            scope: ShortcutScope::Global,
            enabled: true,
        },
        ShortcutBinding {
            action: ShortcutAction::SwitchTypingMethod,
            combination: parse_shortcut("Super+Shift+V").unwrap(),
            scope: ShortcutScope::Global,
            enabled: true,
        },
        ShortcutBinding {
            action: ShortcutAction::UndoComposition,
            combination: parse_shortcut("Super+Shift+V").unwrap(),
            scope: ShortcutScope::InputContext,
            enabled: true,
        },
        ShortcutBinding {
            action: ShortcutAction::NextLanguage,
            combination: parse_shortcut("Super+Shift+N").unwrap(),
            scope: ShortcutScope::Global,
            enabled: true,
        },
        // Disabled duplicate should be ignored.
        ShortcutBinding {
            action: ShortcutAction::SwitchToEnglish,
            combination: parse_shortcut("Super+Shift+N").unwrap(),
            scope: ShortcutScope::Global,
            enabled: false,
        },
    ];

    let reports = detect_conflicts(&bindings);
    assert!(
        reports
            .iter()
            .any(|r| r.severity == ConflictSeverity::Conflict)
    );
    assert!(
        reports
            .iter()
            .any(|r| r.severity == ConflictSeverity::Warning)
    );
    assert!(
        reports
            .iter()
            .any(|r| r.severity == ConflictSeverity::Unknown)
    );

    // Internal action in Global scope must fail validation.
    let invalid_scope = ShortcutBinding {
        action: ShortcutAction::UndoComposition,
        combination: parse_shortcut("Ctrl+Shift+Z").unwrap(),
        scope: ShortcutScope::Global,
        enabled: true,
    };
    assert!(matches!(
        validate_binding(&invalid_scope),
        Err(ShortcutValidationError::InvalidScopeForAction(_))
    ));
}

#[test]
fn normalizes_all_modifiers_aliases_digits_and_case() {
    let combo = parse_shortcut("super + shift + meta + control + k").unwrap();
    assert_eq!(combo.to_canonical(), "Ctrl+Alt+Shift+Super+K");

    let mod_aliases = parse_shortcut("Mod4+Mod1+Win+a");
    assert_eq!(
        mod_aliases,
        Err(ShortcutParseError::DuplicateModifier("Super".to_string()))
    );

    let digit = parse_shortcut("ctrl + 9").unwrap();
    assert_eq!(digit.key, Some(ShortcutKey::Digit(9)));
    assert_eq!(digit.to_canonical(), "Ctrl+9");

    let pgup = parse_shortcut("alt+pgup").unwrap();
    assert_eq!(pgup.key, Some(ShortcutKey::PageUp));
    assert_eq!(pgup.to_canonical(), "Alt+PageUp");

    let esc = parse_shortcut("shift+esc").unwrap();
    assert_eq!(esc.key, Some(ShortcutKey::Escape));
    assert_eq!(esc.to_canonical(), "Shift+Escape");
}

#[test]
fn rejects_whitespace_edge_tokens_single_modifiers_and_bad_fkeys() {
    assert_eq!(parse_shortcut("   \t  "), Err(ShortcutParseError::Empty));
    assert_eq!(
        parse_shortcut("+Space"),
        Err(ShortcutParseError::EmptyToken("+Space".to_string()))
    );
    assert_eq!(
        parse_shortcut("Ctrl+"),
        Err(ShortcutParseError::EmptyToken("Ctrl+".to_string()))
    );

    for single_mod in ["Ctrl", "Alt", "Shift", "Super", "Meta", "Win"] {
        assert_eq!(
            parse_shortcut(single_mod),
            Err(ShortcutParseError::MissingKey(single_mod.to_string()))
        );
    }

    assert_eq!(
        parse_shortcut("Ctrl+F0"),
        Err(ShortcutParseError::UnsupportedKey("F0".to_string()))
    );
    assert_eq!(
        parse_shortcut("Ctrl+F25"),
        Err(ShortcutParseError::UnsupportedKey("F25".to_string()))
    );

    // validate_binding also rejects invalid modifier-only combinations constructed directly.
    let bad_binding = ShortcutBinding {
        action: ShortcutAction::ToggleEnabled,
        combination: vnkey_shortcuts::KeyCombination {
            modifiers: ShortcutModifiers {
                ctrl: true,
                alt: false,
                shift: false,
                super_key: false,
            },
            key: None,
        },
        scope: ShortcutScope::InputContext,
        enabled: true,
    };
    assert!(matches!(
        validate_binding(&bad_binding),
        Err(ShortcutValidationError::InvalidModifierOnlyBinding(_))
    ));
}

#[test]
fn default_shortcuts_validate_without_intra_vnkey_conflicts() {
    let defaults = [
        (ShortcutAction::ToggleVietnameseEnglish, "Ctrl+Space"),
        (ShortcutAction::NextLanguage, "Super+Shift+N"),
        (ShortcutAction::SwitchTypingMethod, "Ctrl+Shift+M"),
        (ShortcutAction::UndoComposition, "Ctrl+Shift+Z"),
    ];

    let bindings: Vec<ShortcutBinding> = defaults
        .iter()
        .map(|(action, raw)| {
            let binding = ShortcutBinding {
                action: action.clone(),
                combination: parse_shortcut(raw).expect("default shortcut must parse"),
                scope: ShortcutScope::InputContext,
                enabled: true,
            };
            validate_binding(&binding).expect("default shortcut must validate");
            binding
        })
        .collect();

    let reports = detect_conflicts(&bindings);
    assert!(
        reports
            .iter()
            .all(|r| r.severity != ConflictSeverity::Conflict),
        "default shortcuts must not have intra-VNKey conflicts: {reports:?}"
    );
    // Ctrl+Space still surfaces a non-blocking Fcitx5 default warning.
    assert!(
        reports
            .iter()
            .any(|r| r.severity == ConflictSeverity::Warning && r.action_b.is_none())
    );
}
