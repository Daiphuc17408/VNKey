//! Comprehensive unit & integration tests for `vnkey-core`.

use vnkey_core::unicode::{NormalizationForm, grapheme_count, to_nfc, to_nfd};
use vnkey_core::{
    CompositionState, CustomRuleSet, EngineAction, EngineError, InputLanguage, KeyCode, KeyEvent,
    Modifiers, VietnameseMethod, VnkeyEngine,
};

fn type_sequence(engine: &mut VnkeyEngine, keys: &str) -> (String, String) {
    let mut committed = String::new();
    for ch in keys.chars() {
        let ev = match ch {
            ' ' => KeyEvent::press(KeyCode::Space),
            '\n' => KeyEvent::press(KeyCode::Enter),
            _ => KeyEvent::char_press(ch),
        };
        let action = engine.process_key(&ev).expect("process_key should succeed");
        match action {
            EngineAction::Commit { text } => committed.push_str(&text),
            EngineAction::CommitAndForward { commit } => {
                committed.push_str(&commit);
                if ch == ' ' {
                    committed.push(' ');
                }
            }
            EngineAction::CommitAndPreedit { commit, .. } => committed.push_str(&commit),
            EngineAction::Forward => {
                if ch == ' ' {
                    committed.push(' ');
                } else {
                    committed.push(ch);
                }
            }
            EngineAction::Consumed | EngineAction::UpdatePreedit { .. } => {}
        }
    }
    (committed, engine.preedit().to_string())
}

#[test]
fn telex_core_rules_and_tone_placement() {
    let cases = [
        ("aa", "â"),
        ("aw", "ă"),
        ("ee", "ê"),
        ("oo", "ô"),
        ("ow", "ơ"),
        ("uw", "ư"),
        ("dd", "đ"),
        ("as", "á"),
        ("af", "à"),
        ("ar", "ả"),
        ("ax", "ã"),
        ("aj", "ạ"),
        ("vieetj", "việt"),
        ("toans", "toán"),
        ("hoaf", "hoà"),
        ("dduowngf", "đường"),
        ("tuowi", "tươi"),
        ("quocss", "quocs"), // repeat s escapes tone
        ("quoocs", "quốc"),
        ("gias", "giá"),
        ("gif", "gì"),
    ];

    for (input, expected) in cases {
        let mut engine = VnkeyEngine::new(InputLanguage::Vn, VietnameseMethod::Telex).unwrap();
        let (committed, preedit) = type_sequence(&mut engine, input);
        assert!(committed.is_empty(), "unexpected commit for {input}");
        assert_eq!(preedit, expected, "failed telex case '{input}'");
    }
}

#[test]
fn telex_repeat_escape_and_non_telex_keys() {
    let mut engine = VnkeyEngine::new(InputLanguage::Vn, VietnameseMethod::Telex).unwrap();
    let (_, preedit) = type_sequence(&mut engine, "aaa");
    assert_eq!(preedit, "aa");

    engine.reset().unwrap();
    let (_, preedit) = type_sequence(&mut engine, "ddd");
    assert_eq!(preedit, "dd");

    engine.reset().unwrap();
    let (_, preedit) = type_sequence(&mut engine, "ass");
    assert_eq!(preedit, "as");

    // Wrong position / no vowel: "bc" + 's' stays literal "bcs"
    engine.reset().unwrap();
    let (_, preedit) = type_sequence(&mut engine, "bcs");
    assert_eq!(preedit, "bcs");

    // Switching tone mid-word: "as" -> "á", then 'f' -> "à"
    engine.reset().unwrap();
    let (_, preedit) = type_sequence(&mut engine, "asf");
    assert_eq!(preedit, "à");
}

#[test]
fn telex_commit_on_space_and_navigation() {
    let mut engine = VnkeyEngine::new(InputLanguage::Vn, VietnameseMethod::Telex).unwrap();
    type_sequence(&mut engine, "vieetj");
    let action = engine
        .process_key(&KeyEvent::press(KeyCode::Space))
        .unwrap();
    assert_eq!(
        action,
        EngineAction::CommitAndForward {
            commit: "việt".to_string()
        }
    );
    assert_eq!(engine.preedit(), "");

    type_sequence(&mut engine, "nam");
    let nav = engine.process_key(&KeyEvent::press(KeyCode::Left)).unwrap();
    assert_eq!(
        nav,
        EngineAction::CommitAndForward {
            commit: "nam".to_string()
        }
    );
}

#[test]
fn vni_core_rules_and_repeat_escape() {
    let cases = [
        ("a1", "á"),
        ("a2", "à"),
        ("a3", "ả"),
        ("a4", "ã"),
        ("a5", "ạ"),
        ("a6", "â"),
        ("e6", "ê"),
        ("o6", "ô"),
        ("o7", "ơ"),
        ("u7", "ư"),
        ("a8", "ă"),
        ("d9", "đ"),
        ("vie6t5", "việt"),
        ("d9u7o7ng2", "đường"),
        ("a11", "a1"),
        ("a66", "a6"),
        ("d99", "d9"),
    ];

    for (input, expected) in cases {
        let mut engine = VnkeyEngine::new(InputLanguage::Vn, VietnameseMethod::Vni).unwrap();
        let (_, preedit) = type_sequence(&mut engine, input);
        assert_eq!(preedit, expected, "failed vni case '{input}'");
    }
}

#[test]
fn viqr_rules_backslash_escape_and_english_punctuation() {
    let cases = [
        ("a^", "â"),
        ("e^", "ê"),
        ("o^", "ô"),
        ("a(", "ă"),
        ("o+", "ơ"),
        ("u+", "ư"),
        ("dd", "đ"),
        ("a'", "á"),
        ("a`", "à"),
        ("a?", "ả"),
        ("a~", "ã"),
        ("a.", "ạ"),
        ("Vie^t.", "Việt"),
        ("ddu+o+ng`", "đường"),
        ("a\\?", "a?"),
        ("a\\.", "a."),
        ("a''", "a'"),
    ];

    for (input, expected) in cases {
        let mut engine = VnkeyEngine::new(InputLanguage::Vn, VietnameseMethod::Viqr).unwrap();
        let (_, preedit) = type_sequence(&mut engine, input);
        assert_eq!(preedit, expected, "failed viqr case '{input}'");
    }

    // English punctuation when buffer is empty forwards cleanly.
    let mut engine = VnkeyEngine::new(InputLanguage::Vn, VietnameseMethod::Viqr).unwrap();
    assert_eq!(
        engine.process_key(&KeyEvent::char_press('?')).unwrap(),
        EngineAction::Forward
    );
    assert_eq!(
        engine.process_key(&KeyEvent::char_press('.')).unwrap(),
        EngineAction::Forward
    );
}

#[test]
fn custom_rules_engine_works() {
    let rules = CustomRuleSet {
        acute_keys: vec!['q'],
        ..CustomRuleSet::default()
    };
    let mut engine =
        VnkeyEngine::with_custom_rules(InputLanguage::Vn, VietnameseMethod::Custom, rules).unwrap();
    let (_, preedit) = type_sequence(&mut engine, "aq");
    assert_eq!(preedit, "á");
}

#[test]
fn english_passthrough_always_forwards() {
    let mut engine = VnkeyEngine::new(InputLanguage::En, VietnameseMethod::Telex).unwrap();
    for ch in "hello world! 123".chars() {
        let ev = if ch == ' ' {
            KeyEvent::press(KeyCode::Space)
        } else {
            KeyEvent::char_press(ch)
        };
        assert_eq!(engine.process_key(&ev).unwrap(), EngineAction::Forward);
    }
    assert_eq!(engine.preedit(), "");
}

#[test]
fn future_languages_return_unsupported_error() {
    assert_eq!(
        VnkeyEngine::new(InputLanguage::Jp, VietnameseMethod::Telex)
            .err()
            .unwrap(),
        EngineError::UnsupportedLanguage(InputLanguage::Jp)
    );
    assert_eq!(
        VnkeyEngine::new(InputLanguage::Kr, VietnameseMethod::Telex)
            .err()
            .unwrap(),
        EngineError::UnsupportedLanguage(InputLanguage::Kr)
    );
    assert_eq!(
        VnkeyEngine::new(InputLanguage::Cn, VietnameseMethod::Telex)
            .err()
            .unwrap(),
        EngineError::UnsupportedLanguage(InputLanguage::Cn)
    );
}

#[test]
fn unicode_nfc_nfd_and_grapheme_backspace() {
    let nfc = "việt";
    let nfd = to_nfd(nfc);
    assert_ne!(nfc, nfd);
    assert_eq!(to_nfc(&nfd), nfc);
    assert_eq!(grapheme_count(nfc), 4);
    assert_eq!(grapheme_count(&nfd), 4);

    // Engine in NFD mode outputs valid NFD and Backspace deletes 1 grapheme cluster (not 1 byte).
    let mut engine = VnkeyEngine::new(InputLanguage::Vn, VietnameseMethod::Telex).unwrap();
    engine.set_normalization(NormalizationForm::Nfd);
    type_sequence(&mut engine, "vieetj");
    assert_eq!(engine.preedit(), nfd);
    assert_eq!(engine.raw_ascii(), "vieetj");
    assert_eq!(engine.cursor_grapheme(), 4);

    // Backspace deletes 't' -> "việ" in NFD
    engine
        .process_key(&KeyEvent::press(KeyCode::Backspace))
        .unwrap();
    assert_eq!(engine.preedit(), to_nfd("việ"));
    assert_eq!(engine.cursor_grapheme(), 3);

    // Backspace deletes whole 'ệ' grapheme cluster (base + circumflex + dot) -> "vi"
    engine
        .process_key(&KeyEvent::press(KeyCode::Backspace))
        .unwrap();
    assert_eq!(engine.preedit(), "vi");
    assert_eq!(engine.cursor_grapheme(), 2);

    // Undo after reset/empty vs active composition
    let mut undo_engine = VnkeyEngine::new(InputLanguage::Vn, VietnameseMethod::Telex).unwrap();
    type_sequence(&mut undo_engine, "vieetj");
    assert_eq!(undo_engine.preedit(), "việt");
    assert_ne!(
        grapheme_count(undo_engine.raw_ascii()),
        grapheme_count(undo_engine.preedit())
    );
    let undo_act = undo_engine.undo().unwrap();
    assert_eq!(
        undo_act,
        EngineAction::UpdatePreedit {
            text: "vieetj".to_string(),
            cursor_grapheme: 6,
        }
    );
}

#[test]
fn composition_cursor_movement_and_reset_semantics() {
    let mut comp = CompositionState::new(NormalizationForm::Nfc);
    comp.set_both("vieetj", "việt");
    assert_eq!(comp.cursor_grapheme(), 4);
    assert!(comp.move_cursor_left());
    assert_eq!(comp.cursor_grapheme(), 3);
    assert!(comp.backspace()); // removes 'ệ' before 't'
    assert_eq!(comp.preedit_text(), "vit");
    assert_eq!(comp.cursor_grapheme(), 2);

    // Reset clears active composition without affecting externally committed text.
    let mut engine = VnkeyEngine::new(InputLanguage::Vn, VietnameseMethod::Telex).unwrap();
    let (mut committed, _) = type_sequence(&mut engine, "chao ");
    assert_eq!(committed, "chao ");
    type_sequence(&mut engine, "banj");
    assert_eq!(engine.preedit(), "bạn");
    engine.reset().unwrap();
    assert_eq!(engine.preedit(), "");
    assert_eq!(committed, "chao ");
    committed.push_str(engine.preedit());
    assert_eq!(committed, "chao ");
}

#[test]
fn two_engines_do_not_share_composition_and_stress_fuzz() {
    let mut ctx_a = VnkeyEngine::new(InputLanguage::Vn, VietnameseMethod::Telex).unwrap();
    let mut ctx_b = VnkeyEngine::new(InputLanguage::Vn, VietnameseMethod::Vni).unwrap();

    type_sequence(&mut ctx_a, "vieetj");
    type_sequence(&mut ctx_b, "nam1");

    assert_eq!(ctx_a.preedit(), "việt");
    assert_eq!(ctx_b.preedit(), "nám");

    // Switching language mid-composition commits pending preedit once and clears buffer.
    let pending = ctx_a
        .set_mode(InputLanguage::En, VietnameseMethod::Telex)
        .unwrap();
    assert_eq!(pending.as_deref(), Some("việt"));
    assert_eq!(ctx_a.preedit(), "");
    assert_eq!(ctx_a.commit_pending().unwrap(), None);

    // Stress / fuzz-like long input, repeated backspace, invalid key codes, and command modifiers.
    let mut stress = VnkeyEngine::new(InputLanguage::Vn, VietnameseMethod::Telex).unwrap();
    for i in 0..500 {
        let ch = (b'a' + (i % 26) as u8) as char;
        let _ = stress.process_key(&KeyEvent::char_press(ch)).unwrap();
    }
    for _ in 0..600 {
        let _ = stress
            .process_key(&KeyEvent::press(KeyCode::Backspace))
            .unwrap();
    }
    assert_eq!(stress.preedit(), "");
    assert_eq!(
        stress
            .process_key(&KeyEvent::press(KeyCode::Other(0xDEAD)))
            .unwrap(),
        EngineAction::Forward
    );
    assert_eq!(
        stress
            .process_key(&KeyEvent::release(KeyCode::Char('a')))
            .unwrap(),
        EngineAction::Forward
    );
    let ctrl_c = KeyEvent::char_press('c').with_modifiers(Modifiers {
        ctrl: true,
        ..Modifiers::default()
    });
    assert_eq!(stress.process_key(&ctrl_c).unwrap(), EngineAction::Forward);
}

#[test]
fn uppercase_compound_vowels_live_norm_switch_and_idempotent_commit() {
    // Uppercase Telex syllables & compound vowels
    let upper_cases = [
        ("VIEETJ", "VIỆT"),
        ("DDUOWNGF", "ĐƯỜNG"),
        ("QUOOCS", "QUỐC"),
        ("ruouwj", "rượu"),
        ("hieeur", "hiểu"),
        ("tuaanf", "tuần"),
        ("thuyr", "thuỷ"),
    ];
    for (input, expected) in upper_cases {
        let mut engine = VnkeyEngine::new(InputLanguage::Vn, VietnameseMethod::Telex).unwrap();
        let (committed, preedit) = type_sequence(&mut engine, input);
        assert!(committed.is_empty(), "unexpected commit for {input}");
        assert_eq!(preedit, expected, "failed case '{input}'");
    }

    // Live NFC <-> NFD switching mid-composition preserves semantic text and grapheme cursor
    let mut engine = VnkeyEngine::new(InputLanguage::Vn, VietnameseMethod::Telex).unwrap();
    type_sequence(&mut engine, "vieetj");
    assert_eq!(engine.preedit(), "việt");
    assert_eq!(engine.cursor_grapheme(), 4);

    engine.set_normalization(NormalizationForm::Nfd);
    let nfd_preedit = engine.preedit().to_string();
    assert_eq!(nfd_preedit, to_nfd("việt"));
    assert_eq!(engine.cursor_grapheme(), 4);

    // Backspace under NFD deletes one extended grapheme cluster ('t'), leaving NFD "việ"
    let bs = engine
        .process_key(&KeyEvent::press(KeyCode::Backspace))
        .unwrap();
    assert_eq!(
        bs,
        EngineAction::UpdatePreedit {
            text: to_nfd("việ"),
            cursor_grapheme: 3,
        }
    );

    // Switch back to NFC mid-word
    engine.set_normalization(NormalizationForm::Nfc);
    assert_eq!(engine.preedit(), "việ");

    // set_enabled(false) mid-composition commits pending text and switches to passthrough
    let committed = engine.set_enabled(false).unwrap();
    assert_eq!(committed.as_deref(), Some("việ"));
    assert!(!engine.is_composing());
    // commit_pending() is idempotent (no double-commit)
    assert_eq!(engine.commit_pending().unwrap(), None);

    assert_eq!(
        engine.process_key(&KeyEvent::char_press('a')).unwrap(),
        EngineAction::Forward
    );
}

#[test]
fn macro_expansion_commits_normalized_text_on_word_boundary() {
    use std::collections::BTreeMap;
    use vnkey_core::{
        EngineAction, InputLanguage, KeyCode, KeyEvent, NormalizationForm, VietnameseMethod,
        VnkeyEngine,
    };

    let mut engine = VnkeyEngine::new(InputLanguage::Vn, VietnameseMethod::Telex).unwrap();
    let mut macros = BTreeMap::new();
    macros.insert("k".to_string(), "không".to_string());
    macros.insert("dc".to_string(), "được".to_string());
    engine.set_macros(macros);

    // Typing "k" + Space expands to "không"
    let _ = engine.process_key(&KeyEvent::char_press('k')).unwrap();
    let action = engine
        .process_key(&KeyEvent::press(KeyCode::Space))
        .unwrap();
    assert_eq!(
        action,
        EngineAction::CommitAndForward {
            commit: "không".to_string()
        }
    );
    assert!(!engine.is_composing());

    // NFD normalization applies to expanded macro
    engine.set_normalization(NormalizationForm::Nfd);
    let _ = engine.process_key(&KeyEvent::char_press('d')).unwrap();
    let _ = engine.process_key(&KeyEvent::char_press('c')).unwrap();
    let action_nfd = engine.process_key(&KeyEvent::press(KeyCode::Tab)).unwrap();
    assert_eq!(
        action_nfd,
        EngineAction::CommitAndForward {
            commit: vnkey_core::unicode::to_nfd("được")
        }
    );
}

#[test]
fn tone_style_old_vs_new_and_live_switch() {
    use vnkey_core::{InputLanguage, ToneStyle, VietnameseMethod, VnkeyEngine};

    let mut engine = VnkeyEngine::new(InputLanguage::Vn, VietnameseMethod::Telex).unwrap();
    // Default is ToneStyle::New
    let (_, preedit_new) = type_sequence(&mut engine, "hoaf");
    assert_eq!(preedit_new, "hoà");

    // Live switch to ToneStyle::Old repositions the tone immediately
    engine.set_tone_style(ToneStyle::Old);
    assert_eq!(engine.preedit(), "hòa");

    let _ = engine.commit_pending().unwrap();
    let (_, preedit_old) = type_sequence(&mut engine, "thuyr");
    assert_eq!(preedit_old, "thủy");

    // Live switch back to ToneStyle::New
    engine.set_tone_style(ToneStyle::New);
    assert_eq!(engine.preedit(), "thuỷ");
}

#[test]
fn english_auto_restore_restores_english_and_preserves_vietnamese() {
    use vnkey_core::{
        EngineAction, InputLanguage, KeyCode, KeyEvent, VietnameseMethod, VnkeyEngine,
    };

    let mut engine = VnkeyEngine::new(InputLanguage::Vn, VietnameseMethod::Telex).unwrap();
    engine.set_english_auto_restore(true);

    // English words that get Telex-mangled ("software" -> "sotware" / "w"->"ư", "word" -> "wơd", "fix" -> "fi...", "linux")
    for (word, expected) in [
        ("software", "software"),
        ("word", "word"),
        ("fix", "fix"),
        ("linux", "linux"),
    ] {
        type_sequence(&mut engine, word);
        let action = engine
            .process_key(&KeyEvent::press(KeyCode::Space))
            .unwrap();
        assert_eq!(
            action,
            EngineAction::CommitAndForward {
                commit: expected.to_string()
            },
            "expected English auto-restore for '{word}'"
        );
    }

    // Valid Vietnamese words must NOT be restored to raw ASCII
    for (telex_input, expected_vn) in [
        ("tieengs", "tiếng"),
        ("dduowcj", "được"),
        ("nguowif", "người"),
        ("quoocs", "quốc"),
        ("giuowngf", "giường"),
    ] {
        type_sequence(&mut engine, telex_input);
        let action = engine
            .process_key(&KeyEvent::press(KeyCode::Space))
            .unwrap();
        assert_eq!(
            action,
            EngineAction::CommitAndForward {
                commit: expected_vn.to_string()
            },
            "expected valid Vietnamese '{expected_vn}' for '{telex_input}'"
        );
    }

    // When disabled, raw restoration should not trigger
    engine.set_english_auto_restore(false);
    type_sequence(&mut engine, "word");
    let action_disabled = engine
        .process_key(&KeyEvent::press(KeyCode::Space))
        .unwrap();
    assert_ne!(
        action_disabled,
        EngineAction::CommitAndForward {
            commit: "word".to_string()
        }
    );
}

#[test]
fn english_dictionary_restores_tech_words_without_breaking_vietnamese() {
    use vnkey_core::{
        EngineAction, InputLanguage, KeyCode, KeyEvent, VietnameseMethod, VnkeyEngine,
    };

    let mut engine = VnkeyEngine::new(InputLanguage::Vn, VietnameseMethod::Telex).unwrap();
    engine.set_english_auto_restore(true);

    for word in ["test", "rust", "push", "root", "ubuntu", "wayland", "loop"] {
        type_sequence(&mut engine, word);
        let action = engine
            .process_key(&KeyEvent::press(KeyCode::Space))
            .unwrap();
        assert_eq!(
            action,
            EngineAction::CommitAndForward {
                commit: word.to_string()
            },
            "expected dictionary auto-restore for '{word}'"
        );
    }
}
