//! Regression tests A–J for A1 Backspace pending-commit preservation and C ABI contracts.

use vnkey_ffi::{
    VnkeyActionKind, VnkeyEngineHandle, VnkeyError, VnkeyInputContextHandle, VnkeyKeyEvent,
    VnkeyLanguage, VnkeyMethod, VnkeyNormalization, vnkey_backspace, vnkey_context_create,
    vnkey_context_destroy, vnkey_context_last_action, vnkey_context_last_commit,
    vnkey_context_last_cursor, vnkey_context_last_preedit, vnkey_context_reset,
    vnkey_engine_apply_snapshot, vnkey_engine_create, vnkey_engine_destroy, vnkey_process_key,
};

fn char_event(ch: char) -> VnkeyKeyEvent {
    VnkeyKeyEvent {
        key_code: 0,
        unicode_scalar: ch as u32,
        raw_code: 0,
        modifiers: 0,
        is_release: false,
    }
}

fn send_chars(ctx: VnkeyInputContextHandle, s: &str) {
    for ch in s.chars() {
        let ev = char_event(ch);
        assert_eq!(
            unsafe { vnkey_process_key(ctx, &raw const ev) },
            VnkeyError::Ok as i32
        );
    }
}

fn last_action(ctx: VnkeyInputContextHandle) -> i32 {
    let mut act = -1;
    assert_eq!(
        unsafe { vnkey_context_last_action(ctx, &raw mut act) },
        VnkeyError::Ok as i32
    );
    act
}

fn read_preedit(ctx: VnkeyInputContextHandle) -> String {
    let mut len = 0usize;
    let rc = unsafe { vnkey_context_last_preedit(ctx, std::ptr::null_mut(), 0, &raw mut len) };
    if rc == VnkeyError::Ok as i32 {
        assert_eq!(len, 0);
        return String::new();
    }
    assert_eq!(rc, VnkeyError::BufferTooSmall as i32);
    let mut buf = vec![0u8; len];
    let rc2 = unsafe { vnkey_context_last_preedit(ctx, buf.as_mut_ptr(), len, &raw mut len) };
    assert_eq!(rc2, VnkeyError::Ok as i32);
    String::from_utf8(buf).unwrap()
}

fn read_commit(ctx: VnkeyInputContextHandle) -> String {
    let mut len = 0usize;
    let rc = unsafe { vnkey_context_last_commit(ctx, std::ptr::null_mut(), 0, &raw mut len) };
    if rc == VnkeyError::Ok as i32 {
        assert_eq!(len, 0);
        return String::new();
    }
    assert_eq!(rc, VnkeyError::BufferTooSmall as i32);
    let mut buf = vec![0u8; len];
    let rc2 = unsafe { vnkey_context_last_commit(ctx, buf.as_mut_ptr(), len, &raw mut len) };
    assert_eq!(rc2, VnkeyError::Ok as i32);
    String::from_utf8(buf).unwrap()
}

fn apply_snapshot(
    eng: VnkeyEngineHandle,
    gen_id: &str,
    rev: u64,
    enabled: bool,
    lang: VnkeyLanguage,
    method: VnkeyMethod,
    norm: VnkeyNormalization,
) {
    assert_eq!(
        unsafe {
            vnkey_engine_apply_snapshot(
                eng,
                gen_id.as_ptr().cast(),
                gen_id.len(),
                rev,
                enabled,
                lang as i32,
                method as i32,
                norm as i32,
            )
        },
        VnkeyError::Ok as i32
    );
}

#[test]
fn test_a_normal_backspace_removes_grapheme_without_commit() {
    let mut eng = 0;
    let mut ctx = 0;
    assert_eq!(unsafe { vnkey_engine_create(&raw mut eng) }, 0);
    assert_eq!(unsafe { vnkey_context_create(eng, &raw mut ctx) }, 0);

    send_chars(ctx, "viee");
    assert_eq!(read_preedit(ctx), "viê");

    assert_eq!(vnkey_backspace(ctx), VnkeyError::Ok as i32);
    assert_eq!(last_action(ctx), VnkeyActionKind::UpdatePreedit as i32);
    assert_eq!(read_preedit(ctx), "vi");
    assert_eq!(read_commit(ctx), "");

    let _ = vnkey_context_destroy(ctx);
    let _ = vnkey_engine_destroy(eng);
}

#[test]
fn test_b_language_switch_before_backspace_commits_preedit_and_forwards() {
    let mut eng = 0;
    let mut ctx = 0;
    assert_eq!(unsafe { vnkey_engine_create(&raw mut eng) }, 0);
    assert_eq!(unsafe { vnkey_context_create(eng, &raw mut ctx) }, 0);

    send_chars(ctx, "vi");
    assert_eq!(read_preedit(ctx), "vi");

    apply_snapshot(
        eng,
        "gen-b",
        1,
        true,
        VnkeyLanguage::En,
        VnkeyMethod::Telex,
        VnkeyNormalization::Nfc,
    );

    assert_eq!(vnkey_backspace(ctx), VnkeyError::Ok as i32);
    assert_eq!(last_action(ctx), VnkeyActionKind::CommitAndForward as i32);
    assert_eq!(read_commit(ctx), "vi");
    assert_eq!(read_preedit(ctx), "");

    // Subsequent key runs in EN mode.
    send_chars(ctx, "a");
    assert_eq!(last_action(ctx), VnkeyActionKind::Forward as i32);

    let _ = vnkey_context_destroy(ctx);
    let _ = vnkey_engine_destroy(eng);
}

#[test]
fn test_c_global_disable_before_backspace_commits_preedit_and_forwards() {
    let mut eng = 0;
    let mut ctx = 0;
    assert_eq!(unsafe { vnkey_engine_create(&raw mut eng) }, 0);
    assert_eq!(unsafe { vnkey_context_create(eng, &raw mut ctx) }, 0);

    send_chars(ctx, "vi");
    apply_snapshot(
        eng,
        "gen-c",
        1,
        false,
        VnkeyLanguage::Vn,
        VnkeyMethod::Telex,
        VnkeyNormalization::Nfc,
    );

    assert_eq!(vnkey_backspace(ctx), VnkeyError::Ok as i32);
    assert_eq!(last_action(ctx), VnkeyActionKind::CommitAndForward as i32);
    assert_eq!(read_commit(ctx), "vi");
    assert_eq!(read_preedit(ctx), "");

    send_chars(ctx, "a");
    assert_eq!(last_action(ctx), VnkeyActionKind::Forward as i32);

    let _ = vnkey_context_destroy(ctx);
    let _ = vnkey_engine_destroy(eng);
}

#[test]
fn test_d_typing_method_update_before_backspace_pins_active_composition() {
    let mut eng = 0;
    let mut ctx = 0;
    assert_eq!(unsafe { vnkey_engine_create(&raw mut eng) }, 0);
    assert_eq!(unsafe { vnkey_context_create(eng, &raw mut ctx) }, 0);

    // Compose "viê" under Telex.
    send_chars(ctx, "viee");
    assert_eq!(read_preedit(ctx), "viê");

    // Global snapshot switches to VNI while composing.
    apply_snapshot(
        eng,
        "gen-d",
        1,
        true,
        VnkeyLanguage::Vn,
        VnkeyMethod::Vni,
        VnkeyNormalization::Nfc,
    );

    // Backspace deletes 'ê' under pinned Telex; 's' still applies Telex tone to "vi" -> "ví".
    assert_eq!(vnkey_backspace(ctx), VnkeyError::Ok as i32);
    assert_eq!(last_action(ctx), VnkeyActionKind::UpdatePreedit as i32);
    assert_eq!(read_preedit(ctx), "vi");

    send_chars(ctx, "s");
    assert_eq!(read_preedit(ctx), "ví");

    // Space commits "ví" and applies pending VNI snapshot.
    send_chars(ctx, " ");
    assert_eq!(last_action(ctx), VnkeyActionKind::CommitAndForward as i32);
    assert_eq!(read_commit(ctx), "ví");

    send_chars(ctx, "a1");
    assert_eq!(read_preedit(ctx), "á");

    let _ = vnkey_context_destroy(ctx);
    let _ = vnkey_engine_destroy(eng);
}

#[test]
fn test_e_normalization_update_before_backspace_preserves_pinned_normalization() {
    let mut eng = 0;
    let mut ctx = 0;
    assert_eq!(unsafe { vnkey_engine_create(&raw mut eng) }, 0);
    assert_eq!(unsafe { vnkey_context_create(eng, &raw mut ctx) }, 0);

    // Compose "viế" in NFC.
    send_chars(ctx, "viees");
    assert_eq!(read_preedit(ctx), "viế");

    // Global snapshot switches to NFD while composing.
    apply_snapshot(
        eng,
        "gen-e",
        1,
        true,
        VnkeyLanguage::Vn,
        VnkeyMethod::Telex,
        VnkeyNormalization::Nfd,
    );

    // Backspace removes 'ế' -> "vi" without corrupting composition.
    assert_eq!(vnkey_backspace(ctx), VnkeyError::Ok as i32);
    assert_eq!(last_action(ctx), VnkeyActionKind::UpdatePreedit as i32);
    assert_eq!(read_preedit(ctx), "vi");

    // Commit word in NFC, then next word uses NFD.
    send_chars(ctx, " ");
    assert_eq!(read_commit(ctx), "vi");

    send_chars(ctx, "as");
    assert_eq!(read_preedit(ctx), "a\u{0301}");

    let _ = vnkey_context_destroy(ctx);
    let _ = vnkey_engine_destroy(eng);
}

#[test]
fn test_f_pending_commit_consumed_exactly_once() {
    let mut eng = 0;
    let mut ctx = 0;
    assert_eq!(unsafe { vnkey_engine_create(&raw mut eng) }, 0);
    assert_eq!(unsafe { vnkey_context_create(eng, &raw mut ctx) }, 0);

    send_chars(ctx, "vi");
    apply_snapshot(
        eng,
        "gen-f",
        1,
        true,
        VnkeyLanguage::En,
        VnkeyMethod::Telex,
        VnkeyNormalization::Nfc,
    );

    // First Backspace consumes pending commit "vi".
    assert_eq!(vnkey_backspace(ctx), VnkeyError::Ok as i32);
    assert_eq!(last_action(ctx), VnkeyActionKind::CommitAndForward as i32);
    assert_eq!(read_commit(ctx), "vi");

    // Second Backspace must NOT re-emit "vi".
    assert_eq!(vnkey_backspace(ctx), VnkeyError::Ok as i32);
    assert_eq!(last_action(ctx), VnkeyActionKind::Forward as i32);
    assert_eq!(read_commit(ctx), "");

    let _ = vnkey_context_destroy(ctx);
    let _ = vnkey_engine_destroy(eng);
}

#[test]
fn test_g_multiple_contexts_remain_isolated_on_snapshot_and_backspace() {
    let mut eng = 0;
    let mut ctx1 = 0;
    let mut ctx2 = 0;
    assert_eq!(unsafe { vnkey_engine_create(&raw mut eng) }, 0);
    assert_eq!(unsafe { vnkey_context_create(eng, &raw mut ctx1) }, 0);
    assert_eq!(unsafe { vnkey_context_create(eng, &raw mut ctx2) }, 0);

    send_chars(ctx1, "vi");
    send_chars(ctx2, "ha");

    apply_snapshot(
        eng,
        "gen-g",
        1,
        true,
        VnkeyLanguage::En,
        VnkeyMethod::Telex,
        VnkeyNormalization::Nfc,
    );

    // Trigger Backspace only on ctx1 -> commits "vi".
    assert_eq!(vnkey_backspace(ctx1), VnkeyError::Ok as i32);
    assert_eq!(last_action(ctx1), VnkeyActionKind::CommitAndForward as i32);
    assert_eq!(read_commit(ctx1), "vi");

    // ctx2 still holds its isolated preedit "ha" until ctx2 itself processes an event.
    assert_eq!(read_preedit(ctx2), "ha");
    assert_eq!(vnkey_backspace(ctx2), VnkeyError::Ok as i32);
    assert_eq!(last_action(ctx2), VnkeyActionKind::CommitAndForward as i32);
    assert_eq!(read_commit(ctx2), "ha");

    let _ = vnkey_context_destroy(ctx1);
    let _ = vnkey_context_destroy(ctx2);
    let _ = vnkey_engine_destroy(eng);
}

#[test]
fn test_h_reset_before_backspace_clears_stale_pending_state() {
    let mut eng = 0;
    let mut ctx = 0;
    assert_eq!(unsafe { vnkey_engine_create(&raw mut eng) }, 0);
    assert_eq!(unsafe { vnkey_context_create(eng, &raw mut ctx) }, 0);

    send_chars(ctx, "vi");
    apply_snapshot(
        eng,
        "gen-h",
        1,
        true,
        VnkeyLanguage::En,
        VnkeyMethod::Telex,
        VnkeyNormalization::Nfc,
    );

    // Reset discards active composition and applies pending snapshot.
    assert_eq!(vnkey_context_reset(ctx), VnkeyError::Ok as i32);
    assert_eq!(read_preedit(ctx), "");
    assert_eq!(read_commit(ctx), "");

    // Subsequent Backspace must not emit any stale commit.
    assert_eq!(vnkey_backspace(ctx), VnkeyError::Ok as i32);
    assert_eq!(last_action(ctx), VnkeyActionKind::Forward as i32);
    assert_eq!(read_commit(ctx), "");

    let _ = vnkey_context_destroy(ctx);
    let _ = vnkey_engine_destroy(eng);
}

#[test]
fn test_i_context_destruction_before_backspace_returns_invalid_handle() {
    let mut eng = 0;
    let mut ctx = 0;
    assert_eq!(unsafe { vnkey_engine_create(&raw mut eng) }, 0);
    assert_eq!(unsafe { vnkey_context_create(eng, &raw mut ctx) }, 0);

    send_chars(ctx, "vi");
    apply_snapshot(
        eng,
        "gen-i",
        1,
        true,
        VnkeyLanguage::En,
        VnkeyMethod::Telex,
        VnkeyNormalization::Nfc,
    );

    assert_eq!(vnkey_context_destroy(ctx), VnkeyError::Ok as i32);
    assert_eq!(vnkey_backspace(ctx), VnkeyError::InvalidHandle as i32);
    assert_eq!(vnkey_context_destroy(ctx), VnkeyError::InvalidHandle as i32);

    let _ = vnkey_engine_destroy(eng);
}

#[test]
fn test_j_c_abi_result_mapping_and_buffer_contracts() {
    let mut eng = 0;
    let mut ctx = 0;
    assert_eq!(unsafe { vnkey_engine_create(&raw mut eng) }, 0);
    assert_eq!(unsafe { vnkey_context_create(eng, &raw mut ctx) }, 0);

    send_chars(ctx, "viees");
    apply_snapshot(
        eng,
        "gen-j",
        1,
        true,
        VnkeyLanguage::En,
        VnkeyMethod::Telex,
        VnkeyNormalization::Nfc,
    );

    assert_eq!(vnkey_backspace(ctx), VnkeyError::Ok as i32);
    assert_eq!(last_action(ctx), VnkeyActionKind::CommitAndForward as i32);

    // Buffer contract: query required UTF-8 byte length (no NUL terminator).
    let mut out_len = 0usize;
    assert_eq!(
        unsafe { vnkey_context_last_commit(ctx, std::ptr::null_mut(), 0, &raw mut out_len) },
        VnkeyError::BufferTooSmall as i32
    );
    assert_eq!(out_len, "viế".len());

    let mut small = [0u8; 2];
    assert_eq!(
        unsafe {
            vnkey_context_last_commit(ctx, small.as_mut_ptr(), small.len(), &raw mut out_len)
        },
        VnkeyError::BufferTooSmall as i32
    );
    assert_eq!(out_len, "viế".len());

    let mut exact = vec![0u8; out_len];
    assert_eq!(
        unsafe {
            vnkey_context_last_commit(ctx, exact.as_mut_ptr(), exact.len(), &raw mut out_len)
        },
        VnkeyError::Ok as i32
    );
    assert_eq!(std::str::from_utf8(&exact).unwrap(), "viế");

    // Cursor is reset to (0, 0) on CommitAndForward.
    let (mut g, mut b) = (99usize, 99usize);
    assert_eq!(
        unsafe { vnkey_context_last_cursor(ctx, &raw mut g, &raw mut b) },
        VnkeyError::Ok as i32
    );
    assert_eq!((g, b), (0, 0));

    // Null output pointer checks remain stable.
    assert_eq!(
        unsafe { vnkey_context_last_action(ctx, std::ptr::null_mut()) },
        VnkeyError::InvalidArgument as i32
    );

    let _ = vnkey_context_destroy(ctx);
    let _ = vnkey_engine_destroy(eng);
}
