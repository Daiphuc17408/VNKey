//! Comprehensive C ABI, safety, buffer contract, panic, and concurrency tests for `vnkey-ffi`.

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use vnkey_daemon::start_daemon;
use vnkey_dbus::{DbusConnection, DbusValue};
use vnkey_ffi::{
    VnkeyActionKind, VnkeyEngineHandle, VnkeyError, VnkeyInputContextHandle, VnkeyKeyEvent,
    VnkeyLanguage, VnkeyMethod, VnkeyNormalization, is_context_poisoned, vnkey_backspace,
    vnkey_context_create, vnkey_context_destroy, vnkey_context_focus_in, vnkey_context_focus_out,
    vnkey_context_last_action, vnkey_context_last_commit, vnkey_context_last_cursor,
    vnkey_context_last_error, vnkey_context_last_preedit, vnkey_context_reset,
    vnkey_engine_apply_snapshot, vnkey_engine_create, vnkey_engine_destroy,
    vnkey_engine_get_snapshot_version, vnkey_engine_start_dbus_sync, vnkey_engine_stop_dbus_sync,
    vnkey_internal_test_trigger_panic, vnkey_process_key, vnkey_set_language, vnkey_undo,
};

struct TestBus {
    child: Child,
    address: String,
}

impl TestBus {
    fn start() -> Self {
        let mut child = Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--nopidfile", "--print-address"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("dbus-daemon must be installed");

        let stdout = child.stdout.take().unwrap();
        let mut reader = BufReader::new(stdout);
        let mut addr = String::new();
        reader.read_line(&mut addr).unwrap();
        Self {
            child,
            address: addr.trim().to_string(),
        }
    }
}

impl Drop for TestBus {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn char_event(ch: char) -> VnkeyKeyEvent {
    VnkeyKeyEvent {
        key_code: 0,
        unicode_scalar: ch as u32,
        raw_code: 0,
        modifiers: 0,
        is_release: false,
    }
}

fn key_event(code: i32) -> VnkeyKeyEvent {
    VnkeyKeyEvent {
        key_code: code,
        unicode_scalar: 0,
        raw_code: 0,
        modifiers: 0,
        is_release: false,
    }
}

fn read_preedit(ctx: VnkeyInputContextHandle) -> String {
    let mut len = 0usize;
    let rc = unsafe { vnkey_context_last_preedit(ctx, std::ptr::null_mut(), 0, &raw mut len) };
    if rc == VnkeyError::Ok as i32 {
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
        return String::new();
    }
    assert_eq!(rc, VnkeyError::BufferTooSmall as i32);
    let mut buf = vec![0u8; len];
    let rc2 = unsafe { vnkey_context_last_commit(ctx, buf.as_mut_ptr(), len, &raw mut len) };
    assert_eq!(rc2, VnkeyError::Ok as i32);
    String::from_utf8(buf).unwrap()
}

#[test]
fn handle_validation_lifetime_and_double_destroy() {
    // Null pointers & invalid/arbitrary handles
    assert_eq!(
        unsafe { vnkey_engine_create(std::ptr::null_mut()) },
        VnkeyError::InvalidArgument as i32
    );
    assert_eq!(vnkey_engine_destroy(0), VnkeyError::InvalidHandle as i32);
    assert_eq!(
        vnkey_engine_destroy(0xDEAD_BEEF),
        VnkeyError::InvalidHandle as i32
    );
    assert_eq!(vnkey_context_destroy(0), VnkeyError::InvalidHandle as i32);
    assert_eq!(
        vnkey_context_destroy(0xCAFE_BABE),
        VnkeyError::InvalidHandle as i32
    );

    let mut eng: VnkeyEngineHandle = 0;
    assert_eq!(
        unsafe { vnkey_engine_create(&raw mut eng) },
        VnkeyError::Ok as i32
    );
    assert_ne!(eng, 0);

    let mut ctx1: VnkeyInputContextHandle = 0;
    let mut ctx2: VnkeyInputContextHandle = 0;
    assert_eq!(
        unsafe { vnkey_context_create(eng, &raw mut ctx1) },
        VnkeyError::Ok as i32
    );
    assert_eq!(
        unsafe { vnkey_context_create(eng, &raw mut ctx2) },
        VnkeyError::Ok as i32
    );
    assert_ne!(ctx1, ctx2);

    // Destroy engine while contexts still exist -> must NOT cause UAF
    assert_eq!(vnkey_engine_destroy(eng), VnkeyError::Ok as i32);
    // Double destroy engine -> InvalidHandle
    assert_eq!(vnkey_engine_destroy(eng), VnkeyError::InvalidHandle as i32);
    // Stale engine cannot create new contexts
    let mut ctx3: VnkeyInputContextHandle = 0;
    assert_eq!(
        unsafe { vnkey_context_create(eng, &raw mut ctx3) },
        VnkeyError::InvalidHandle as i32
    );

    // Existing contexts remain safely usable and destructible in any order
    let ev = char_event('a');
    assert_eq!(
        unsafe { vnkey_process_key(ctx1, &raw const ev) },
        VnkeyError::Ok as i32
    );
    assert_eq!(read_preedit(ctx1), "a");

    assert_eq!(vnkey_context_destroy(ctx1), VnkeyError::Ok as i32);
    assert_eq!(
        vnkey_context_destroy(ctx1),
        VnkeyError::InvalidHandle as i32
    );
    assert_eq!(
        unsafe { vnkey_process_key(ctx1, &raw const ev) },
        VnkeyError::InvalidHandle as i32
    );
    assert_eq!(vnkey_context_destroy(ctx2), VnkeyError::Ok as i32);
}

#[test]
fn buffer_contract_unicode_backspace_and_undo() {
    let mut eng: VnkeyEngineHandle = 0;
    let mut ctx: VnkeyInputContextHandle = 0;
    assert_eq!(unsafe { vnkey_engine_create(&raw mut eng) }, 0);
    assert_eq!(unsafe { vnkey_context_create(eng, &raw mut ctx) }, 0);

    // Empty output with NULL buffer & cap 0 -> OK, len == 0
    let mut len = 999usize;
    assert_eq!(
        unsafe { vnkey_context_last_preedit(ctx, std::ptr::null_mut(), 0, &raw mut len) },
        VnkeyError::Ok as i32
    );
    assert_eq!(len, 0);

    // NULL buffer with cap > 0 -> InvalidArgument
    assert_eq!(
        unsafe { vnkey_context_last_preedit(ctx, std::ptr::null_mut(), 4, &raw mut len) },
        VnkeyError::InvalidArgument as i32
    );

    // Type "vieetj" -> "việt" (6 UTF-8 bytes)
    for ch in ['v', 'i', 'e', 'e', 't', 'j'] {
        let ev = char_event(ch);
        assert_eq!(unsafe { vnkey_process_key(ctx, &raw const ev) }, 0);
    }

    let mut action = -1;
    assert_eq!(
        unsafe { vnkey_context_last_action(ctx, &raw mut action) },
        0
    );
    assert_eq!(action, VnkeyActionKind::UpdatePreedit as i32);

    // Buffer too small (3 bytes < 6 bytes) must NOT write sentinel bytes
    let mut small = [0xAAu8; 3];
    let mut req = 0usize;
    assert_eq!(
        unsafe { vnkey_context_last_preedit(ctx, small.as_mut_ptr(), small.len(), &raw mut req) },
        VnkeyError::BufferTooSmall as i32
    );
    assert_eq!(req, "việt".len());
    assert_eq!(small, [0xAA, 0xAA, 0xAA], "no partial writes allowed");
    assert_eq!(read_preedit(ctx), "việt");

    // Cursor positions: 4 graphemes, 6 UTF-8 bytes
    let (mut g, mut b) = (0usize, 0usize);
    assert_eq!(
        unsafe { vnkey_context_last_cursor(ctx, &raw mut g, &raw mut b) },
        0
    );
    assert_eq!(g, 4);
    assert_eq!(b, "việt".len());

    // Grapheme-aware Backspace removes 't', leaving "việ"
    assert_eq!(vnkey_backspace(ctx), 0);
    assert_eq!(read_preedit(ctx), "việ");

    // Reset + Undo test
    assert_eq!(vnkey_context_reset(ctx), 0);
    assert_eq!(read_preedit(ctx), "");
    for ch in ['a', 'a'] {
        let ev = char_event(ch);
        assert_eq!(unsafe { vnkey_process_key(ctx, &raw const ev) }, 0);
    }
    assert_eq!(read_preedit(ctx), "â");
    assert_eq!(vnkey_undo(ctx), 0);
    assert_eq!(read_preedit(ctx), "aa");

    // Space commits "aa" and forwards space
    let space = key_event(4);
    assert_eq!(unsafe { vnkey_process_key(ctx, &raw const space) }, 0);
    assert_eq!(
        unsafe { vnkey_context_last_action(ctx, &raw mut action) },
        0
    );
    assert_eq!(action, VnkeyActionKind::CommitAndForward as i32);
    assert_eq!(read_commit(ctx), "aa");

    assert_eq!(vnkey_context_destroy(ctx), 0);
    assert_eq!(vnkey_engine_destroy(eng), 0);
}

#[test]
fn snapshot_consistency_active_composition_and_panic_poisoning() {
    let mut eng: VnkeyEngineHandle = 0;
    let mut ctx: VnkeyInputContextHandle = 0;
    assert_eq!(unsafe { vnkey_engine_create(&raw mut eng) }, 0);
    assert_eq!(unsafe { vnkey_context_create(eng, &raw mut ctx) }, 0);

    // Start composing "vi"
    for ch in ['v', 'i'] {
        let ev = char_event(ch);
        assert_eq!(unsafe { vnkey_process_key(ctx, &raw const ev) }, 0);
    }
    assert_eq!(read_preedit(ctx), "vi");

    // Global snapshot changes language to EN at revision 2
    let gen_id = b"gen-1";
    assert_eq!(
        unsafe {
            vnkey_engine_apply_snapshot(
                eng,
                gen_id.as_ptr().cast(),
                gen_id.len(),
                2,
                true,
                VnkeyLanguage::En as i32,
                VnkeyMethod::Telex as i32,
                VnkeyNormalization::Nfc as i32,
            )
        },
        0
    );

    let (mut rev, mut en, mut lang, mut method) = (0, false, -1, -1);
    assert_eq!(
        unsafe {
            vnkey_engine_get_snapshot_version(
                eng,
                &raw mut rev,
                &raw mut en,
                &raw mut lang,
                &raw mut method,
            )
        },
        0
    );
    assert_eq!(rev, 2);
    assert!(en);
    assert_eq!(lang, VnkeyLanguage::En as i32);

    // Next key applies snapshot at safe boundary: commits "vi" and forwards 'a' in EN
    let ev_a = char_event('a');
    assert_eq!(unsafe { vnkey_process_key(ctx, &raw const ev_a) }, 0);
    let mut action = -1;
    assert_eq!(
        unsafe { vnkey_context_last_action(ctx, &raw mut action) },
        0
    );
    assert_eq!(action, VnkeyActionKind::CommitAndForward as i32);
    assert_eq!(read_commit(ctx), "vi");

    // FocusOut with commit_pending
    assert_eq!(vnkey_set_language(ctx, VnkeyLanguage::Vn as i32), 0);
    for ch in ['a', 's'] {
        let ev = char_event(ch);
        assert_eq!(unsafe { vnkey_process_key(ctx, &raw const ev) }, 0);
    }
    assert_eq!(vnkey_context_focus_out(ctx, true), 0);
    assert_eq!(read_commit(ctx), "á");
    assert_eq!(vnkey_context_focus_in(ctx), 0);

    // Panic containment & poisoned context handling
    assert_eq!(
        vnkey_internal_test_trigger_panic(ctx),
        VnkeyError::Panic as i32
    );
    assert_eq!(is_context_poisoned(ctx), Some(true));
    assert_eq!(
        unsafe { vnkey_process_key(ctx, &raw const ev_a) },
        VnkeyError::Panic as i32
    );
    // Error string still readable on poisoned context
    let mut err_len = 0usize;
    let rc_err =
        unsafe { vnkey_context_last_error(ctx, std::ptr::null_mut(), 0, &raw mut err_len) };
    assert_eq!(rc_err, VnkeyError::BufferTooSmall as i32);
    assert!(err_len > 0);

    // Reset clears poisoned state and restores normal operation
    assert_eq!(vnkey_context_reset(ctx), 0);
    assert_eq!(is_context_poisoned(ctx), Some(false));
    assert_eq!(unsafe { vnkey_process_key(ctx, &raw const ev_a) }, 0);

    assert_eq!(vnkey_context_destroy(ctx), 0);
    assert_eq!(vnkey_engine_destroy(eng), 0);
}

#[test]
fn background_dbus_sync_updates_snapshot_and_concurrent_contexts() {
    let bus = TestBus::start();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let cfg_path = std::env::temp_dir().join(format!("vnkey_ffi_sync_{nanos}.toml"));

    let daemon = rt
        .block_on(start_daemon(Some(&bus.address), Some(cfg_path.clone())))
        .unwrap();

    let mut eng: VnkeyEngineHandle = 0;
    assert_eq!(unsafe { vnkey_engine_create(&raw mut eng) }, 0);
    assert_eq!(
        unsafe { vnkey_engine_start_dbus_sync(eng, bus.address.as_ptr(), bus.address.len()) },
        0
    );

    // Change method via D-Bus on daemon -> background thread updates snapshot
    rt.block_on(async {
        let client = DbusConnection::connect_address(&bus.address).await.unwrap();
        client
            .call_method(
                "org.vnkey.Daemon1",
                "/org/vnkey/Daemon1",
                "org.vnkey.Daemon1",
                "SetTypingMethod",
                vec![
                    DbusValue::String(String::new()),
                    DbusValue::String("VNI".into()),
                ],
            )
            .await
            .unwrap();
    });

    // Poll briefly for background thread to publish VNI snapshot
    let mut method = -1;
    for _ in 0..40 {
        let mut rev = 0;
        let _ = unsafe {
            vnkey_engine_get_snapshot_version(
                eng,
                &raw mut rev,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &raw mut method,
            )
        };
        if method == VnkeyMethod::Vni as i32 {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    assert_eq!(method, VnkeyMethod::Vni as i32);

    // Spawn 4 concurrent threads each owning an isolated InputContext
    let handles: Vec<_> = (0..4)
        .map(|i| {
            std::thread::spawn(move || {
                let mut ctx: VnkeyInputContextHandle = 0;
                assert_eq!(unsafe { vnkey_context_create(eng, &raw mut ctx) }, 0);
                let seq = if i % 2 == 0 { ['a', '6'] } else { ['e', '6'] };
                for ch in seq {
                    let ev = char_event(ch);
                    assert_eq!(unsafe { vnkey_process_key(ctx, &raw const ev) }, 0);
                }
                let expected = if i % 2 == 0 { "â" } else { "ê" };
                assert_eq!(read_preedit(ctx), expected);
                assert_eq!(vnkey_context_destroy(ctx), 0);
            })
        })
        .collect();

    for h in handles {
        h.join().unwrap();
    }

    assert_eq!(vnkey_engine_stop_dbus_sync(eng), 0);
    assert_eq!(vnkey_engine_destroy(eng), 0);
    rt.block_on(daemon.shutdown());
    let _ = std::fs::remove_file(&cfg_path);
    let _ = std::fs::remove_file(format!("{}.bak", cfg_path.display()));
}

#[test]
fn ffi_rejects_unaligned_pointers_invalid_utf8_and_invalid_scalars() {
    // Unaligned output pointers must be rejected without dereferencing
    let mut raw_buf = [0u8; 32];
    let unaligned_u64 = unsafe { raw_buf.as_mut_ptr().add(1) }.cast::<u64>();
    assert_eq!(
        unsafe { vnkey_engine_create(unaligned_u64) },
        VnkeyError::InvalidArgument as i32
    );

    let mut eng: VnkeyEngineHandle = 0;
    assert_eq!(
        unsafe { vnkey_engine_create(&raw mut eng) },
        VnkeyError::Ok as i32
    );

    let unaligned_ctx = unsafe { raw_buf.as_mut_ptr().add(1) }.cast::<VnkeyInputContextHandle>();
    assert_eq!(
        unsafe { vnkey_context_create(eng, unaligned_ctx) },
        VnkeyError::InvalidArgument as i32
    );

    // Invalid UTF-8 in generation_id and bus_address must return InvalidUtf8
    let bad_utf8 = [0xFFu8, 0xFE, 0xFD];
    assert_eq!(
        unsafe {
            vnkey_engine_apply_snapshot(
                eng,
                bad_utf8.as_ptr(),
                bad_utf8.len(),
                1,
                true,
                VnkeyLanguage::Vn as i32,
                VnkeyMethod::Telex as i32,
                VnkeyNormalization::Nfc as i32,
            )
        },
        VnkeyError::InvalidUtf8 as i32
    );
    assert_eq!(
        unsafe { vnkey_engine_start_dbus_sync(eng, bad_utf8.as_ptr(), bad_utf8.len()) },
        VnkeyError::InvalidUtf8 as i32
    );

    let mut ctx: VnkeyInputContextHandle = 0;
    assert_eq!(
        unsafe { vnkey_context_create(eng, &raw mut ctx) },
        VnkeyError::Ok as i32
    );

    // Unaligned VnkeyKeyEvent*, action_kind*, out_len*, and cursor* must return InvalidArgument
    let unaligned_ev = unsafe { raw_buf.as_ptr().add(1) }.cast::<VnkeyKeyEvent>();
    assert_eq!(
        unsafe { vnkey_process_key(ctx, unaligned_ev) },
        VnkeyError::InvalidArgument as i32
    );
    let unaligned_i32 = unsafe { raw_buf.as_mut_ptr().add(1) }.cast::<i32>();
    assert_eq!(
        unsafe { vnkey_context_last_action(ctx, unaligned_i32) },
        VnkeyError::InvalidArgument as i32
    );
    let unaligned_usize = unsafe { raw_buf.as_mut_ptr().add(1) }.cast::<usize>();
    assert_eq!(
        unsafe { vnkey_context_last_preedit(ctx, std::ptr::null_mut(), 0, unaligned_usize) },
        VnkeyError::InvalidArgument as i32
    );
    assert_eq!(
        unsafe { vnkey_context_last_cursor(ctx, unaligned_usize, std::ptr::null_mut()) },
        VnkeyError::InvalidArgument as i32
    );

    // Invalid unicode scalars (UTF-16 surrogate 0xD800 and out-of-range 0x11_0000) -> InvalidArgument
    let surrogate_ev = VnkeyKeyEvent {
        key_code: 0,
        unicode_scalar: 0xD800,
        raw_code: 0,
        modifiers: 0,
        is_release: false,
    };
    assert_eq!(
        unsafe { vnkey_process_key(ctx, &raw const surrogate_ev) },
        VnkeyError::InvalidArgument as i32
    );
    let oob_ev = VnkeyKeyEvent {
        key_code: 0,
        unicode_scalar: 0x11_0000,
        raw_code: 0,
        modifiers: 0,
        is_release: false,
    };
    assert_eq!(
        unsafe { vnkey_process_key(ctx, &raw const oob_ev) },
        VnkeyError::InvalidArgument as i32
    );

    // Rapid context switching and focus_out(commit_pending = false) discards preedit cleanly
    let mut ctx2: VnkeyInputContextHandle = 0;
    assert_eq!(
        unsafe { vnkey_context_create(eng, &raw mut ctx2) },
        VnkeyError::Ok as i32
    );
    for ch in ['v', 'i', 'e', 'e', 't', 'j'] {
        let ev = char_event(ch);
        assert_eq!(unsafe { vnkey_process_key(ctx, &raw const ev) }, 0);
    }
    assert_eq!(read_preedit(ctx), "việt");
    assert_eq!(
        vnkey_set_language(ctx2, VnkeyLanguage::En as i32),
        VnkeyError::Ok as i32
    );
    let ev_a = char_event('a');
    assert_eq!(unsafe { vnkey_process_key(ctx2, &raw const ev_a) }, 0);
    assert_eq!(read_preedit(ctx2), "");
    assert_eq!(read_preedit(ctx), "việt");

    assert_eq!(vnkey_context_focus_out(ctx, false), VnkeyError::Ok as i32);
    assert_eq!(read_preedit(ctx), "");
    assert_eq!(read_commit(ctx), "");

    assert_eq!(vnkey_context_destroy(ctx2), 0);
    assert_eq!(vnkey_context_destroy(ctx), 0);
    assert_eq!(vnkey_engine_destroy(eng), 0);
}
