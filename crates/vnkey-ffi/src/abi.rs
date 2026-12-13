//! Exported `extern "C"` functions with panic containment and strict buffer contracts.

#![allow(unsafe_code)]

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex};

use vnkey_core::{EngineAction, EngineError, KeyCode, KeyEvent};

use crate::registry::{
    ContextState, EngineShared, EngineSnapshot, get_context, get_engine, insert_context,
    insert_engine, remove_context, remove_engine,
};
use crate::sync::start_background_sync;
use crate::types::{
    VnkeyEngineHandle, VnkeyError, VnkeyInputContextHandle, VnkeyKeyEvent, VnkeyLanguage,
    VnkeyMethod, VnkeyNormalization,
};

fn guard_ffi<F>(f: F) -> i32
where
    F: FnOnce() -> Result<(), VnkeyError>,
{
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(Ok(())) => VnkeyError::Ok as i32,
        Ok(Err(e)) => e as i32,
        Err(_) => VnkeyError::Panic as i32,
    }
}

fn guard_context<F>(ctx_id: VnkeyInputContextHandle, f: F) -> i32
where
    F: FnOnce(&mut ContextState) -> Result<(), VnkeyError>,
{
    let Ok(arc) = get_context(ctx_id) else {
        return VnkeyError::InvalidHandle as i32;
    };

    let res = catch_unwind(AssertUnwindSafe(|| {
        let mut guard = match arc.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        if guard.poisoned {
            return Err(VnkeyError::Panic);
        }
        f(&mut guard)
    }));

    match res {
        Ok(Ok(())) => VnkeyError::Ok as i32,
        Ok(Err(e)) => e as i32,
        Err(_) => {
            let mut guard = match arc.lock() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard.poisoned = true;
            guard.last_error = "Rust panic inside input context".to_string();
            VnkeyError::Panic as i32
        }
    }
}

fn is_valid_ptr<T>(ptr: *const T) -> bool {
    !ptr.is_null() && ptr.is_aligned()
}

fn is_valid_mut_ptr<T>(ptr: *mut T) -> bool {
    !ptr.is_null() && ptr.is_aligned()
}

unsafe fn read_utf8_slice<'a>(ptr: *const u8, len: usize) -> Result<&'a str, VnkeyError> {
    if len == 0 {
        return Ok("");
    }
    if ptr.is_null() {
        return Err(VnkeyError::InvalidArgument);
    }
    // SAFETY: Caller guarantees `ptr` is valid for `len` bytes for the duration of this call.
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
    std::str::from_utf8(bytes).map_err(|_| VnkeyError::InvalidUtf8)
}

unsafe fn write_utf8_buffer(
    text: &str,
    out_buf: *mut u8,
    out_cap: usize,
    out_len: *mut usize,
) -> Result<(), VnkeyError> {
    if !is_valid_mut_ptr(out_len) {
        return Err(VnkeyError::InvalidArgument);
    }
    if out_buf.is_null() && out_cap > 0 {
        return Err(VnkeyError::InvalidArgument);
    }
    let bytes = text.as_bytes();
    // SAFETY: Checked `out_len` is non-null above.
    unsafe {
        *out_len = bytes.len();
    }
    if out_cap < bytes.len() {
        return Err(VnkeyError::BufferTooSmall);
    }
    if !bytes.is_empty() {
        // SAFETY: `out_buf` is non-null (since `out_cap >= bytes.len() > 0`) and has capacity >= `bytes.len()`.
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, bytes.len());
        }
    }
    Ok(())
}

/// Creates a new VNKey engine handle.
///
/// # Safety
/// `out_engine` must be a valid, non-null pointer to `VnkeyEngineHandle`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vnkey_engine_create(out_engine: *mut VnkeyEngineHandle) -> i32 {
    guard_ffi(|| {
        if !is_valid_mut_ptr(out_engine) {
            return Err(VnkeyError::InvalidArgument);
        }
        let shared = Arc::new(EngineShared::default());
        let handle = insert_engine(shared)?;
        // SAFETY: Checked `out_engine` is non-null.
        unsafe {
            *out_engine = handle;
        }
        Ok(())
    })
}

/// Destroys a VNKey engine handle. Existing contexts keep working safely via `Arc` snapshots.
#[unsafe(no_mangle)]
pub extern "C" fn vnkey_engine_destroy(engine: VnkeyEngineHandle) -> i32 {
    guard_ffi(|| {
        let shared = remove_engine(engine)?;
        shared.set_sync_handle(None);
        Ok(())
    })
}

/// Atomically replaces the engine's immutable configuration snapshot.
///
/// # Safety
/// `generation_id` must be valid for `generation_len` bytes (or `NULL` when `generation_len == 0`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vnkey_engine_apply_snapshot(
    engine: VnkeyEngineHandle,
    generation_id: *const u8,
    generation_len: usize,
    revision: u64,
    enabled: bool,
    default_language: i32,
    default_method: i32,
    normalization: i32,
) -> i32 {
    guard_ffi(|| {
        let shared = get_engine(engine)?;
        // SAFETY: Caller contract documented on function.
        let gen_str = unsafe { read_utf8_slice(generation_id, generation_len)? };
        let lang = VnkeyLanguage::try_from(default_language)?.into();
        let method = VnkeyMethod::try_from(default_method)?.into();
        let norm = VnkeyNormalization::try_from(normalization)?.into();

        shared.replace_snapshot(EngineSnapshot {
            generation_id: if gen_str.is_empty() {
                "local".to_string()
            } else {
                gen_str.to_string()
            },
            revision,
            enabled,
            default_language: lang,
            default_method: method,
            normalization: norm,
            tone_style: shared.current_snapshot().tone_style,
            english_auto_restore: shared.current_snapshot().english_auto_restore,
            custom_rules: vnkey_core::CustomRuleSet::default(),
            macros: shared.current_snapshot().macros.clone(),
            ..EngineSnapshot::default()
        });
        Ok(())
    })
}

/// Reads the engine's current immutable snapshot version and settings atomically.
///
/// # Safety
/// Non-null pointers passed must be valid for writes. Null pointers are ignored.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vnkey_engine_get_snapshot_version(
    engine: VnkeyEngineHandle,
    out_revision: *mut u64,
    out_enabled: *mut bool,
    out_language: *mut i32,
    out_method: *mut i32,
) -> i32 {
    guard_ffi(|| {
        if (!out_revision.is_null() && !out_revision.is_aligned())
            || (!out_enabled.is_null() && !out_enabled.is_aligned())
            || (!out_language.is_null() && !out_language.is_aligned())
            || (!out_method.is_null() && !out_method.is_aligned())
        {
            return Err(VnkeyError::InvalidArgument);
        }
        let shared = get_engine(engine)?;
        let snap = shared.current_snapshot();
        // SAFETY: Each pointer is checked for non-null before write.
        unsafe {
            if !out_revision.is_null() {
                *out_revision = snap.revision;
            }
            if !out_enabled.is_null() {
                *out_enabled = snap.enabled;
            }
            if !out_language.is_null() {
                *out_language = VnkeyLanguage::from(snap.default_language) as i32;
            }
            if !out_method.is_null() {
                *out_method = VnkeyMethod::from(snap.default_method) as i32;
            }
        }
        Ok(())
    })
}

/// Starts background D-Bus synchronization on a dedicated worker thread.
///
/// # Safety
/// `bus_address` must be valid for `bus_address_len` bytes (or `NULL` with `len == 0` for session bus).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vnkey_engine_start_dbus_sync(
    engine: VnkeyEngineHandle,
    bus_address: *const u8,
    bus_address_len: usize,
) -> i32 {
    guard_ffi(|| {
        let shared = get_engine(engine)?;
        // SAFETY: Caller contract documented on function.
        let addr_str = unsafe { read_utf8_slice(bus_address, bus_address_len)? };
        let addr_opt = if addr_str.is_empty() {
            None
        } else {
            Some(addr_str.to_string())
        };
        let handle = start_background_sync(Arc::clone(&shared), addr_opt);
        shared.set_sync_handle(Some(handle));
        Ok(())
    })
}

/// Stops background D-Bus synchronization cleanly.
#[unsafe(no_mangle)]
pub extern "C" fn vnkey_engine_stop_dbus_sync(engine: VnkeyEngineHandle) -> i32 {
    guard_ffi(|| {
        let shared = get_engine(engine)?;
        shared.set_sync_handle(None);
        Ok(())
    })
}

/// Resolves an application profile from the current [`EngineSnapshot`] in memory.
///
/// # Safety
/// `out_found` must be non-null; `app_id` must be valid for `app_id_len` bytes (or `NULL` if `app_id_len == 0`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vnkey_engine_resolve_profile(
    engine: VnkeyEngineHandle,
    app_id: *const u8,
    app_id_len: usize,
    out_found: *mut bool,
    out_language: *mut i32,
    out_has_method: *mut bool,
    out_method: *mut i32,
) -> i32 {
    guard_ffi(|| {
        if out_found.is_null() {
            return Err(VnkeyError::InvalidArgument);
        }
        let shared = get_engine(engine)?;
        let app = unsafe { read_utf8_slice(app_id, app_id_len)? };
        let snap = shared.current_snapshot();
        if let Some((lang, method_opt)) = snap.resolve_profile(app) {
            unsafe {
                *out_found = true;
                if !out_language.is_null() {
                    *out_language = VnkeyLanguage::from(lang) as i32;
                }
                if !out_has_method.is_null() {
                    *out_has_method = method_opt.is_some();
                }
                if !out_method.is_null()
                    && let Some(m) = method_opt
                {
                    *out_method = VnkeyMethod::from(m) as i32;
                }
            }
        } else {
            unsafe {
                *out_found = false;
                if !out_has_method.is_null() {
                    *out_has_method = false;
                }
            }
        }
        Ok(())
    })
}

/// Matches a key event against the current [`EngineSnapshot`] shortcuts in memory.
///
/// # Safety
/// `event` and `out_action` must be valid, non-null pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vnkey_engine_match_shortcut(
    engine: VnkeyEngineHandle,
    event: *const VnkeyKeyEvent,
    out_action: *mut i32,
) -> i32 {
    guard_ffi(|| {
        if event.is_null() || out_action.is_null() {
            return Err(VnkeyError::InvalidArgument);
        }
        let shared = get_engine(engine)?;
        let core_ev = KeyEvent::try_from(unsafe { &*event })?;
        let snap = shared.current_snapshot();
        let act = snap.match_shortcut(&core_ev);
        unsafe {
            *out_action = act as i32;
        }
        Ok(())
    })
}

/// Creates a new isolated input context associated with `engine`.
///
/// # Safety
/// `out_ctx` must be a valid, non-null pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vnkey_context_create(
    engine: VnkeyEngineHandle,
    out_ctx: *mut VnkeyInputContextHandle,
) -> i32 {
    guard_ffi(|| {
        if !is_valid_mut_ptr(out_ctx) {
            return Err(VnkeyError::InvalidArgument);
        }
        let shared = get_engine(engine)?;
        let ctx_state = ContextState::new(shared)?;
        let handle = insert_context(ctx_state)?;
        // SAFETY: Checked `out_ctx` is non-null.
        unsafe {
            *out_ctx = handle;
        }
        Ok(())
    })
}

/// Destroys an input context handle. Double destruction safely returns `VNKEY_INVALID_HANDLE`.
#[unsafe(no_mangle)]
pub extern "C" fn vnkey_context_destroy(ctx: VnkeyInputContextHandle) -> i32 {
    guard_ffi(|| {
        let _ = remove_context(ctx)?;
        Ok(())
    })
}

/// Resets an input context (and clears any poisoned panic state).
#[unsafe(no_mangle)]
pub extern "C" fn vnkey_context_reset(ctx: VnkeyInputContextHandle) -> i32 {
    let Ok(arc) = get_context(ctx) else {
        return VnkeyError::InvalidHandle as i32;
    };
    let res = catch_unwind(AssertUnwindSafe(|| {
        let mut guard = match arc.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.poisoned = false;
        guard.last_error.clear();
        let action = guard.core.reset().map_err(|_| VnkeyError::EngineError)?;
        guard.record_action(action);
        guard.apply_pending_snapshot_if_ready()?;
        Ok::<(), VnkeyError>(())
    }));
    match res {
        Ok(Ok(())) => VnkeyError::Ok as i32,
        Ok(Err(e)) => e as i32,
        Err(_) => VnkeyError::Panic as i32,
    }
}

/// Synchronizes global snapshot updates at the `FocusIn` boundary.
#[unsafe(no_mangle)]
pub extern "C" fn vnkey_context_focus_in(ctx: VnkeyInputContextHandle) -> i32 {
    guard_context(ctx, |state| {
        if let Some(commit) = state.sync_snapshot_if_needed()? {
            state.record_action(EngineAction::Commit { text: commit });
        } else {
            state.record_action(EngineAction::Consumed);
        }
        Ok(())
    })
}

/// Handles `FocusOut` by either committing pending preedit or resetting composition.
#[unsafe(no_mangle)]
pub extern "C" fn vnkey_context_focus_out(
    ctx: VnkeyInputContextHandle,
    commit_pending: bool,
) -> i32 {
    guard_context(ctx, |state| {
        if commit_pending {
            match state
                .core
                .commit_pending()
                .map_err(|_| VnkeyError::EngineError)?
            {
                Some(text) => state.record_action(EngineAction::Commit { text }),
                None => state.record_action(EngineAction::Consumed),
            }
        } else {
            let action = state.core.reset().map_err(|_| VnkeyError::EngineError)?;
            state.record_action(action);
        }
        state.apply_pending_snapshot_if_ready()?;
        Ok(())
    })
}

fn record_action_with_pending(
    state: &mut ContextState,
    pending_before: Option<String>,
    action: EngineAction,
) {
    match (pending_before, action) {
        (Some(c), EngineAction::Forward) => {
            state.record_action(EngineAction::CommitAndForward { commit: c });
        }
        (
            Some(c),
            EngineAction::UpdatePreedit {
                text,
                cursor_grapheme,
            },
        ) => {
            state.record_action(EngineAction::CommitAndPreedit {
                commit: c,
                preedit: text,
                cursor_grapheme,
            });
        }
        (Some(c), EngineAction::Commit { text }) => {
            state.record_action(EngineAction::Commit {
                text: format!("{c}{text}"),
            });
        }
        (Some(c), EngineAction::Consumed) => {
            state.record_action(EngineAction::Commit { text: c });
        }
        (
            Some(c),
            EngineAction::CommitAndPreedit {
                commit,
                preedit,
                cursor_grapheme,
            },
        ) => {
            state.record_action(EngineAction::CommitAndPreedit {
                commit: format!("{c}{commit}"),
                preedit,
                cursor_grapheme,
            });
        }
        (Some(c), EngineAction::CommitAndForward { commit }) => {
            state.record_action(EngineAction::CommitAndForward {
                commit: format!("{c}{commit}"),
            });
        }
        (None, other) => state.record_action(other),
    }
}

/// Processes a single key event strictly in memory (zero D-Bus/disk I/O).
///
/// # Safety
/// `event` must be a valid, non-null pointer to [`VnkeyKeyEvent`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vnkey_process_key(
    ctx: VnkeyInputContextHandle,
    event: *const VnkeyKeyEvent,
) -> i32 {
    if !is_valid_ptr(event) {
        return VnkeyError::InvalidArgument as i32;
    }
    // SAFETY: Checked `event` is non-null.
    let ev = unsafe { *event };
    guard_context(ctx, |state| {
        let key_ev = KeyEvent::try_from(&ev)?;
        let pending_before = state.sync_snapshot_if_needed()?;
        let action = state
            .core
            .process_key(&key_ev)
            .map_err(|e| map_core_err(state, e))?;

        record_action_with_pending(state, pending_before, action);
        state.apply_pending_snapshot_if_ready()?;
        Ok(())
    })
}

/// Processes a grapheme-aware Backspace operation.
#[unsafe(no_mangle)]
pub extern "C" fn vnkey_backspace(ctx: VnkeyInputContextHandle) -> i32 {
    guard_context(ctx, |state| {
        let pending_before = state.sync_snapshot_if_needed()?;
        let ev = KeyEvent::press(KeyCode::Backspace);
        let action = state
            .core
            .process_key(&ev)
            .map_err(|e| map_core_err(state, e))?;
        record_action_with_pending(state, pending_before, action);
        state.apply_pending_snapshot_if_ready()?;
        Ok(())
    })
}

/// Undoes the active composition transformation, restoring raw ASCII.
#[unsafe(no_mangle)]
pub extern "C" fn vnkey_undo(ctx: VnkeyInputContextHandle) -> i32 {
    guard_context(ctx, |state| {
        let action = state.core.undo().map_err(|e| map_core_err(state, e))?;
        state.record_action(action);
        state.apply_pending_snapshot_if_ready()?;
        Ok(())
    })
}

/// Sets the active language on a specific context (marking a manual override).
#[unsafe(no_mangle)]
pub extern "C" fn vnkey_set_language(ctx: VnkeyInputContextHandle, language: i32) -> i32 {
    guard_context(ctx, |state| {
        let lang = VnkeyLanguage::try_from(language)?.into();
        let method = state.core.vietnamese_method();
        let pending = state
            .core
            .set_mode(lang, method)
            .map_err(|e| map_core_err(state, e))?;
        state.manual_language_override = true;
        state.engine_shared.notify_language_changed(lang);
        match pending {
            Some(text) => state.record_action(EngineAction::Commit { text }),
            None => state.record_action(EngineAction::Consumed),
        }
        Ok(())
    })
}

/// Sets the Vietnamese typing method on a specific context.
#[unsafe(no_mangle)]
pub extern "C" fn vnkey_set_typing_method(ctx: VnkeyInputContextHandle, method: i32) -> i32 {
    guard_context(ctx, |state| {
        let m = VnkeyMethod::try_from(method)?.into();
        let lang = state.core.language();
        let pending = state
            .core
            .set_mode(lang, m)
            .map_err(|e| map_core_err(state, e))?;
        state.engine_shared.notify_method_changed(m);
        match pending {
            Some(text) => state.record_action(EngineAction::Commit { text }),
            None => state.record_action(EngineAction::Consumed),
        }
        Ok(())
    })
}

/// Returns the active language for a context after syncing any pending global snapshot.
///
/// # Safety
/// `out_language` must be a valid aligned pointer to `i32`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vnkey_context_get_language(
    ctx: VnkeyInputContextHandle,
    out_language: *mut i32,
) -> i32 {
    if out_language.is_null() {
        return VnkeyError::InvalidArgument as i32;
    }
    guard_context(ctx, |state| {
        let _ = state.sync_snapshot_if_needed()?;
        let lang = VnkeyLanguage::from(state.core.language()) as i32;
        unsafe {
            *out_language = lang;
        }
        Ok(())
    })
}

/// Returns the active Vietnamese typing method for a context after syncing any pending global snapshot.
///
/// # Safety
/// `out_method` must be a valid aligned pointer to `i32`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vnkey_context_get_typing_method(
    ctx: VnkeyInputContextHandle,
    out_method: *mut i32,
) -> i32 {
    if out_method.is_null() {
        return VnkeyError::InvalidArgument as i32;
    }
    guard_context(ctx, |state| {
        let _ = state.sync_snapshot_if_needed()?;
        let method = VnkeyMethod::from(state.core.vietnamese_method()) as i32;
        unsafe {
            *out_method = method;
        }
        Ok(())
    })
}

/// Enables or disables input processing on a specific context.
#[unsafe(no_mangle)]
pub extern "C" fn vnkey_set_enabled(ctx: VnkeyInputContextHandle, enabled: bool) -> i32 {
    guard_context(ctx, |state| {
        let pending = state
            .core
            .set_enabled(enabled)
            .map_err(|e| map_core_err(state, e))?;
        match pending {
            Some(text) => state.record_action(EngineAction::Commit { text }),
            None => state.record_action(EngineAction::Consumed),
        }
        Ok(())
    })
}

/// Sets Unicode normalization (`NFC` or `NFD`) on a specific context.
#[unsafe(no_mangle)]
pub extern "C" fn vnkey_set_normalization(ctx: VnkeyInputContextHandle, normalization: i32) -> i32 {
    guard_context(ctx, |state| {
        let norm = VnkeyNormalization::try_from(normalization)?.into();
        state.core.set_normalization(norm);
        Ok(())
    })
}

/// Retrieves the [`VnkeyActionKind`] of the last context operation.
///
/// # Safety
/// `out_action_kind` must be a valid, non-null pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vnkey_context_last_action(
    ctx: VnkeyInputContextHandle,
    out_action_kind: *mut i32,
) -> i32 {
    if !is_valid_mut_ptr(out_action_kind) {
        return VnkeyError::InvalidArgument as i32;
    }
    guard_context(ctx, |state| {
        // SAFETY: Checked `out_action_kind` is non-null.
        unsafe {
            *out_action_kind = state.last_action as i32;
        }
        Ok(())
    })
}

/// Copies the last committed UTF-8 string into `out_buf` (no NUL terminator).
///
/// # Safety
/// `out_len` must be non-null; `out_buf` must be valid for `out_cap` bytes (or `NULL` if `out_cap == 0`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vnkey_context_last_commit(
    ctx: VnkeyInputContextHandle,
    out_buf: *mut u8,
    out_cap: usize,
    out_len: *mut usize,
) -> i32 {
    guard_context(ctx, |state| unsafe {
        write_utf8_buffer(&state.last_commit, out_buf, out_cap, out_len)
    })
}

/// Copies the last preedit UTF-8 string into `out_buf` (no NUL terminator).
///
/// # Safety
/// `out_len` must be non-null; `out_buf` must be valid for `out_cap` bytes (or `NULL` if `out_cap == 0`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vnkey_context_last_preedit(
    ctx: VnkeyInputContextHandle,
    out_buf: *mut u8,
    out_cap: usize,
    out_len: *mut usize,
) -> i32 {
    guard_context(ctx, |state| unsafe {
        write_utf8_buffer(&state.last_preedit, out_buf, out_cap, out_len)
    })
}

/// Retrieves the last cursor position in both grapheme clusters and UTF-8 byte offsets.
///
/// # Safety
/// Non-null pointers must be valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vnkey_context_last_cursor(
    ctx: VnkeyInputContextHandle,
    out_grapheme: *mut usize,
    out_utf8_bytes: *mut usize,
) -> i32 {
    if (!out_grapheme.is_null() && !out_grapheme.is_aligned())
        || (!out_utf8_bytes.is_null() && !out_utf8_bytes.is_aligned())
    {
        return VnkeyError::InvalidArgument as i32;
    }
    guard_context(ctx, |state| {
        unsafe {
            if !out_grapheme.is_null() {
                *out_grapheme = state.last_cursor_grapheme;
            }
            if !out_utf8_bytes.is_null() {
                *out_utf8_bytes = state.last_cursor_utf8_bytes;
            }
        }
        Ok(())
    })
}

/// Copies the last error UTF-8 string into `out_buf` (allowed even on a poisoned context).
///
/// # Safety
/// `out_len` must be non-null; `out_buf` must be valid for `out_cap` bytes (or `NULL` if `out_cap == 0`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vnkey_context_last_error(
    ctx: VnkeyInputContextHandle,
    out_buf: *mut u8,
    out_cap: usize,
    out_len: *mut usize,
) -> i32 {
    let Ok(arc) = get_context(ctx) else {
        return VnkeyError::InvalidHandle as i32;
    };
    let res = catch_unwind(AssertUnwindSafe(|| {
        let guard = match arc.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        unsafe { write_utf8_buffer(&guard.last_error, out_buf, out_cap, out_len) }
    }));
    match res {
        Ok(Ok(())) => VnkeyError::Ok as i32,
        Ok(Err(e)) => e as i32,
        Err(_) => VnkeyError::Panic as i32,
    }
}

/// Test-only helper to deterministically exercise panic containment and poisoned context handling.
#[doc(hidden)]
#[unsafe(no_mangle)]
pub extern "C" fn vnkey_internal_test_trigger_panic(ctx: VnkeyInputContextHandle) -> i32 {
    guard_context(ctx, |_state| {
        panic!("simulated FFI panic for safety testing");
    })
}

fn map_core_err(state: &mut ContextState, err: EngineError) -> VnkeyError {
    state.last_error = err.to_string();
    match err {
        EngineError::UnsupportedLanguage(_) => VnkeyError::UnsupportedLanguage,
        EngineError::InvalidState(_) => VnkeyError::EngineError,
    }
}

/// Helper for Rust callers/tests to inspect whether a context is poisoned.
#[must_use]
pub fn is_context_poisoned(ctx: VnkeyInputContextHandle) -> Option<bool> {
    let arc = get_context(ctx).ok()?;
    let guard = match arc.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    Some(guard.poisoned)
}

/// Helper to drop unused `Mutex` import warning if any.
#[allow(dead_code)]
fn _assert_sync<T: Send + Sync>(_v: &Mutex<T>) {}
