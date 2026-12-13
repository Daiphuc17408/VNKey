//! Unit and integration tests for `vnkey-language-manager`.

use vnkey_core::{InputLanguage, VietnameseMethod};
use vnkey_language_manager::{LanguageManager, StateChangedEvent, StateError};

#[test]
fn preserves_vietnamese_method_across_language_switches() {
    let mut mgr = LanguageManager::new();
    mgr.create_context("ctx-1", Some("firefox")).unwrap();

    // VN + Telex -> VN + VNI -> EN -> VN + VNI
    mgr.switch_typing_method("ctx-1", VietnameseMethod::Vni)
        .unwrap();
    assert_eq!(
        mgr.context_state("ctx-1").unwrap().vietnamese_method,
        VietnameseMethod::Vni
    );

    mgr.switch_language("ctx-1", InputLanguage::En, true)
        .unwrap();
    let ctx = mgr.context_state("ctx-1").unwrap();
    assert_eq!(ctx.active_language, InputLanguage::En);
    assert_eq!(ctx.vietnamese_method, VietnameseMethod::Vni);

    mgr.switch_language("ctx-1", InputLanguage::Vn, true)
        .unwrap();
    let ctx = mgr.context_state("ctx-1").unwrap();
    assert_eq!(ctx.active_language, InputLanguage::Vn);
    assert_eq!(ctx.vietnamese_method, VietnameseMethod::Vni);
}

#[test]
fn blocks_selecting_disabled_languages() {
    let mut mgr = LanguageManager::new();
    mgr.create_context("ctx-1", None).unwrap();

    assert_eq!(
        mgr.switch_language("ctx-1", InputLanguage::Jp, true),
        Err(StateError::DisabledLanguage(InputLanguage::Jp))
    );
    assert_eq!(
        mgr.set_default_language(InputLanguage::Kr),
        Err(StateError::DisabledLanguage(InputLanguage::Kr))
    );
    assert_eq!(
        mgr.set_app_profile("terminal", InputLanguage::Cn),
        Err(StateError::DisabledLanguage(InputLanguage::Cn))
    );
}

#[test]
fn manual_override_takes_precedence_over_app_profile_and_global_default() {
    let mut mgr = LanguageManager::new();
    mgr.set_app_profile("code", InputLanguage::En).unwrap();
    mgr.set_app_profile("firefox", InputLanguage::Vn).unwrap();

    // New context for VS Code inherits EN profile.
    let ctx = mgr.create_context("ctx-code", Some("Code")).unwrap();
    assert_eq!(ctx.active_language, InputLanguage::En);
    assert!(!ctx.manual_override);

    // User manually switches VS Code to VN -> sets manual_override = true.
    mgr.switch_language("ctx-code", InputLanguage::Vn, true)
        .unwrap();
    assert!(mgr.context_state("ctx-code").unwrap().manual_override);

    // Re-focusing VS Code must NOT clobber the user's manual override.
    mgr.focus_context("ctx-code", Some("code")).unwrap();
    assert_eq!(
        mgr.context_state("ctx-code").unwrap().active_language,
        InputLanguage::Vn
    );

    // Clearing manual override restores the app profile (EN).
    mgr.clear_manual_override("ctx-code").unwrap();
    let ctx = mgr.context_state("ctx-code").unwrap();
    assert!(!ctx.manual_override);
    assert_eq!(ctx.active_language, InputLanguage::En);
}

#[test]
fn context_isolation_revisions_and_history_restore() {
    let mut mgr = LanguageManager::new();
    let g_rev_0 = mgr.global_state().revision;
    mgr.set_default_typing_method(VietnameseMethod::Vni);
    assert_eq!(mgr.global_state().revision, g_rev_0 + 1);

    mgr.create_context("c1", None).unwrap();
    mgr.create_context("c2", None).unwrap();

    let c1_rev_0 = mgr.context_state("c1").unwrap().revision;
    mgr.switch_language("c1", InputLanguage::En, true).unwrap();
    assert_eq!(mgr.context_state("c1").unwrap().revision, c1_rev_0 + 1);
    // c2 remains untouched
    assert_eq!(
        mgr.context_state("c2").unwrap().active_language,
        InputLanguage::Vn
    );
    assert_eq!(mgr.context_state("c2").unwrap().revision, 1);

    // Restore last language on c1 -> VN
    let restored = mgr.restore_last_language("c1").unwrap();
    assert_eq!(restored, Some(InputLanguage::Vn));
    assert_eq!(
        mgr.context_state("c1").unwrap().active_language,
        InputLanguage::Vn
    );

    // Verify events were emitted and context destruction works.
    let events = mgr.drain_events();
    assert!(events.iter().any(
        |e| matches!(e, StateChangedEvent::ContextCreated { context_id, .. } if context_id == "c1")
    ));
    mgr.destroy_context("c1").unwrap();
    assert!(mgr.context_state("c1").is_none());
}
