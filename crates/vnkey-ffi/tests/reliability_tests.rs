use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use vnkey_daemon::start_daemon;
use vnkey_ffi::{
    VnkeyActionKind, VnkeyEngineHandle, VnkeyError, VnkeyInputContextHandle, VnkeyKeyEvent,
    vnkey_context_create, vnkey_context_destroy, vnkey_context_focus_in, vnkey_context_focus_out,
    vnkey_context_last_action, vnkey_context_last_commit, vnkey_context_last_preedit,
    vnkey_engine_create, vnkey_engine_destroy, vnkey_engine_get_snapshot_version,
    vnkey_engine_start_dbus_sync, vnkey_engine_stop_dbus_sync, vnkey_process_key,
    vnkey_set_language, vnkey_set_typing_method,
};

const KEY_CHAR: i32 = 0;
const KEY_SPACE: i32 = 4;

struct DbusDaemonGuard {
    child: Child,
    address: String,
}

impl DbusDaemonGuard {
    fn start() -> Self {
        let mut child = Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn dbus-daemon");
        let stdout = child.stdout.take().expect("dbus-daemon stdout");
        let mut reader = std::io::BufReader::new(stdout);
        let mut address = String::new();
        std::io::BufRead::read_line(&mut reader, &mut address).expect("read dbus address");
        let address = address.trim().to_string();
        assert!(!address.is_empty(), "empty dbus-daemon address");
        Self { child, address }
    }
}

impl Drop for DbusDaemonGuard {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn char_ev(ch: char) -> VnkeyKeyEvent {
    VnkeyKeyEvent {
        key_code: if ch == ' ' { KEY_SPACE } else { KEY_CHAR },
        unicode_scalar: ch as u32,
        raw_code: ch as u32,
        modifiers: 0,
        is_release: false,
    }
}

fn send_char(ctx: VnkeyInputContextHandle, ch: char) {
    let ev = char_ev(ch);
    assert_eq!(
        unsafe { vnkey_process_key(ctx, &raw const ev) },
        VnkeyError::Ok as i32
    );
}

fn read_commit(ctx: VnkeyInputContextHandle) -> String {
    let mut buf = [0u8; 256];
    let mut len = 0usize;
    let rc = unsafe { vnkey_context_last_commit(ctx, buf.as_mut_ptr(), buf.len(), &raw mut len) };
    assert_eq!(rc, VnkeyError::Ok as i32);
    String::from_utf8(buf[..len].to_vec()).expect("utf8 commit")
}

fn read_preedit(ctx: VnkeyInputContextHandle) -> String {
    let mut buf = [0u8; 256];
    let mut len = 0usize;
    let rc = unsafe { vnkey_context_last_preedit(ctx, buf.as_mut_ptr(), buf.len(), &raw mut len) };
    assert_eq!(rc, VnkeyError::Ok as i32);
    String::from_utf8(buf[..len].to_vec()).expect("utf8 preedit")
}

fn last_action(ctx: VnkeyInputContextHandle) -> i32 {
    let mut kind = -1i32;
    assert_eq!(
        unsafe { vnkey_context_last_action(ctx, &raw mut kind) },
        VnkeyError::Ok as i32
    );
    kind
}

#[test]
fn daemon_unavailable_at_startup_and_recovery_after_restart() {
    let bus = DbusDaemonGuard::start();

    // 1. Start engine & D-Bus sync BEFORE daemon exists: must not fail or block.
    let mut eng: VnkeyEngineHandle = 0;
    assert_eq!(
        unsafe { vnkey_engine_create(&raw mut eng) },
        VnkeyError::Ok as i32
    );
    let addr_bytes = bus.address.as_bytes();
    assert_eq!(
        unsafe { vnkey_engine_start_dbus_sync(eng, addr_bytes.as_ptr().cast(), addr_bytes.len()) },
        VnkeyError::Ok as i32
    );

    // Key processing works immediately offline with defaults (VN + Telex).
    let mut ctx: VnkeyInputContextHandle = 0;
    assert_eq!(
        unsafe { vnkey_context_create(eng, &raw mut ctx) },
        VnkeyError::Ok as i32
    );
    for ch in "vieetj ".chars() {
        send_char(ctx, ch);
    }
    assert_eq!(read_commit(ctx), "việt");

    // 2. Start daemon 1, verify engine syncs initial state when daemon appears,
    //    then shut down daemon 1 and restart daemon 2.
    let rt = tokio::runtime::Runtime::new().expect("tokio rt");
    let dir = tempfile_dir("m6_ffi_recover");
    let cfg_path = dir.join("config.toml");

    let handle1 = rt
        .block_on(start_daemon(Some(&bus.address), Some(cfg_path.clone())))
        .expect("start daemon 1");
    {
        let mut guard = handle1.runtime.lock().expect("lock runtime");
        let _ = guard.set_typing_method("", "vni");
    }

    let deadline = Instant::now() + Duration::from_secs(3);
    let mut synced = false;
    while Instant::now() < deadline {
        let mut rev = 0u64;
        let mut enabled = false;
        let mut lang = 0i32;
        let mut method = 0i32;
        assert_eq!(
            unsafe {
                vnkey_engine_get_snapshot_version(
                    eng,
                    &raw mut rev,
                    &raw mut enabled,
                    &raw mut lang,
                    &raw mut method,
                )
            },
            VnkeyError::Ok as i32
        );
        if rev >= 1 {
            synced = true;
            break;
        }
        thread::sleep(Duration::from_millis(25));
    }
    assert!(
        synced,
        "engine should sync initial state when daemon appears"
    );

    // Shut down daemon 1 (simulating crash/stop)
    rt.block_on(handle1.shutdown());

    // Key processing continues uninterrupted while daemon is down
    for ch in "nam ".chars() {
        send_char(ctx, ch);
    }
    assert_eq!(read_commit(ctx), "nam");

    // Restart daemon 2 and verify engine recovers without error
    let handle2 = rt
        .block_on(start_daemon(Some(&bus.address), Some(cfg_path)))
        .expect("start daemon 2");
    {
        let mut guard = handle2.runtime.lock().expect("lock runtime 2");
        let _ = guard.set_language("", "en", true);
    }
    let recovered = rt.block_on(async {
        let mut rev = 0u64;
        let mut enabled = false;
        let mut lang = -1i32;
        let mut method = -1i32;
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            unsafe {
                let _ = vnkey_engine_get_snapshot_version(
                    eng,
                    &raw mut rev,
                    &raw mut enabled,
                    &raw mut lang,
                    &raw mut method,
                );
            }
            if lang == 1 {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        false
    });
    assert!(recovered, "engine should resync after daemon restart");

    rt.block_on(handle2.shutdown());
    let _ = vnkey_engine_stop_dbus_sync(eng);
    let _ = vnkey_context_destroy(ctx);
    let _ = vnkey_engine_destroy(eng);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn rapid_focus_switching_and_mode_change_during_composition() {
    let mut eng: VnkeyEngineHandle = 0;
    assert_eq!(
        unsafe { vnkey_engine_create(&raw mut eng) },
        VnkeyError::Ok as i32
    );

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

    // Interleaved typing across ctx1 and ctx2
    for ch in "viee".chars() {
        send_char(ctx1, ch);
    }
    assert_eq!(read_preedit(ctx1), "viê");

    // Rapid focus switch to ctx2
    assert_eq!(vnkey_context_focus_out(ctx1, true), VnkeyError::Ok as i32);
    assert_eq!(read_commit(ctx1), "viê");
    assert_eq!(vnkey_context_focus_in(ctx2), VnkeyError::Ok as i32);

    for ch in "hanoi".chars() {
        send_char(ctx2, ch);
    }
    assert_eq!(read_preedit(ctx2), "hanoi");

    // Switch typing method while ctx2 has active preedit: pending preedit commits cleanly
    assert_eq!(vnkey_set_typing_method(ctx2, 1), VnkeyError::Ok as i32); // VNI
    assert_eq!(last_action(ctx2), VnkeyActionKind::Commit as i32);
    assert_eq!(read_commit(ctx2), "hanoi");

    // Switch language while typing in VNI
    for ch in "tie6".chars() {
        send_char(ctx2, ch);
    }
    assert_eq!(read_preedit(ctx2), "tiê");
    assert_eq!(vnkey_set_language(ctx2, 1), VnkeyError::Ok as i32); // EN
    assert_eq!(last_action(ctx2), VnkeyActionKind::Commit as i32);
    assert_eq!(read_commit(ctx2), "tiê");

    let _ = vnkey_context_destroy(ctx1);
    let _ = vnkey_context_destroy(ctx2);
    let _ = vnkey_engine_destroy(eng);
}

fn tempfile_dir(prefix: &str) -> std::path::PathBuf {
    let mut p = std::env::temp_dir();
    p.push(format!("{prefix}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).expect("create temp dir");
    p
}
