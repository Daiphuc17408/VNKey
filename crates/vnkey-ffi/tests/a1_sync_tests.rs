//! Deterministic A1 tests: atomic `GetConfig`, `publish_snapshot_if_newer`,
//! manual language override separation, composition pinning, and end-to-end D-Bus sync.

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use vnkey_config::VnkeyConfig;
use vnkey_core::{InputLanguage, NormalizationForm, VietnameseMethod};
use vnkey_daemon::start_daemon;
use vnkey_dbus::{DbusConnection, DbusMessage, MessageType};
use vnkey_ffi::registry::{EngineShared, EngineSnapshot};
use vnkey_ffi::sync::fetch_snapshot;
use vnkey_ffi::{
    VnkeyActionKind, VnkeyEngineHandle, VnkeyError, VnkeyInputContextHandle, VnkeyKeyEvent,
    VnkeyLanguage, VnkeyMethod, VnkeyNormalization, vnkey_context_create, vnkey_context_destroy,
    vnkey_context_focus_in, vnkey_context_focus_out, vnkey_context_get_language,
    vnkey_context_get_typing_method, vnkey_context_last_action, vnkey_context_last_commit,
    vnkey_context_last_preedit, vnkey_context_reset, vnkey_engine_apply_snapshot,
    vnkey_engine_create, vnkey_engine_destroy, vnkey_engine_get_snapshot_version,
    vnkey_engine_start_dbus_sync, vnkey_engine_stop_dbus_sync, vnkey_process_key,
    vnkey_set_language, vnkey_set_typing_method,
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

fn temp_dir(prefix: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let p = std::env::temp_dir().join(format!("{prefix}_{}_{nanos}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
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

fn last_action(ctx: VnkeyInputContextHandle) -> i32 {
    let mut act = -1;
    assert_eq!(
        unsafe { vnkey_context_last_action(ctx, &raw mut act) },
        VnkeyError::Ok as i32
    );
    act
}

#[test]
fn publish_snapshot_if_newer_enforces_generation_revision_and_session_epoch() {
    let shared = Arc::new(EngineShared::default());
    let epoch1 = shared.advance_session_epoch();

    let snap_g1_r2 = EngineSnapshot {
        generation_id: "gen-1".to_string(),
        revision: 2,
        enabled: true,
        default_language: InputLanguage::Vn,
        default_method: VietnameseMethod::Vni,
        normalization: NormalizationForm::Nfd,
        ..EngineSnapshot::default()
    };
    assert!(shared.publish_snapshot_if_newer(epoch1, snap_g1_r2));

    // Same generation, lower or equal revision -> rejected.
    let snap_g1_r1 = EngineSnapshot {
        generation_id: "gen-1".to_string(),
        revision: 1,
        default_method: VietnameseMethod::Telex,
        ..EngineSnapshot::default()
    };
    assert!(!shared.publish_snapshot_if_newer(epoch1, snap_g1_r1));
    let snap_g1_r2_dup = EngineSnapshot {
        generation_id: "gen-1".to_string(),
        revision: 2,
        default_method: VietnameseMethod::Telex,
        ..EngineSnapshot::default()
    };
    assert!(!shared.publish_snapshot_if_newer(epoch1, snap_g1_r2_dup));
    assert_eq!(
        shared.current_snapshot().default_method,
        VietnameseMethod::Vni
    );

    // Same generation, higher revision -> accepted.
    let snap_g1_r3 = EngineSnapshot {
        generation_id: "gen-1".to_string(),
        revision: 3,
        default_method: VietnameseMethod::Viqr,
        ..EngineSnapshot::default()
    };
    assert!(shared.publish_snapshot_if_newer(epoch1, snap_g1_r3));
    assert_eq!(
        shared.current_snapshot().default_method,
        VietnameseMethod::Viqr
    );

    // New session epoch invalidates stale fetches from epoch1 (even with higher rev or new gen).
    let epoch2 = shared.advance_session_epoch();
    let stale_fetch = EngineSnapshot {
        generation_id: "gen-1".to_string(),
        revision: 99,
        default_method: VietnameseMethod::Telex,
        ..EngineSnapshot::default()
    };
    assert!(!shared.publish_snapshot_if_newer(epoch1, stale_fetch));
    assert_eq!(
        shared.current_snapshot().default_method,
        VietnameseMethod::Viqr
    );

    // New generation (daemon restart) on epoch2 accepted even with revision 0.
    let snap_g2_r0 = EngineSnapshot {
        generation_id: "gen-2".to_string(),
        revision: 0,
        default_method: VietnameseMethod::Telex,
        normalization: NormalizationForm::Nfc,
        ..EngineSnapshot::default()
    };
    assert!(shared.publish_snapshot_if_newer(epoch2, snap_g2_r0));
    assert_eq!(shared.current_snapshot().generation_id, "gen-2");
    assert_eq!(shared.current_snapshot().revision, 0);
}

#[test]
fn atomic_get_config_reads_nfd_and_preserves_last_valid_on_parse_error() {
    let bus = TestBus::start();
    let dir = temp_dir("vnkey_a1_cfg");
    let cfg_path = dir.join("config.toml");

    let mut cfg = VnkeyConfig::default();
    cfg.general.default_method = vnkey_config::ConfigMethod::Vni;
    cfg.typing.normalization = vnkey_config::ConfigNormalization::Nfd;
    cfg.custom_rules.acute_keys = vec!['z'];
    std::fs::write(&cfg_path, toml::to_string_pretty(&cfg).unwrap()).unwrap();

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();

    rt.block_on(async {
        let daemon = start_daemon(Some(&bus.address), Some(cfg_path.clone()))
            .await
            .unwrap();
        let conn = DbusConnection::connect_address(&bus.address).await.unwrap();
        let snap = fetch_snapshot(&conn).await.expect("valid GetConfig");
        assert_eq!(snap.default_method, VietnameseMethod::Vni);
        assert_eq!(snap.normalization, NormalizationForm::Nfd);
        assert_eq!(snap.custom_rules.acute_keys, vec!['z']);

        let shared = Arc::new(EngineShared::default());
        let epoch = shared.advance_session_epoch();
        assert!(shared.publish_snapshot_if_newer(epoch, snap));

        daemon.shutdown().await;

        // Simulate a broken GetConfig responder returning invalid TOML; last valid snapshot must survive.
        let bad_conn = DbusConnection::connect_address(&bus.address).await.unwrap();
        bad_conn.request_name("org.vnkey.Daemon1").await.unwrap();
        let mut rx = bad_conn.take_incoming_calls().await.unwrap();
        let responder = tokio::spawn(async move {
            while let Some(msg) = rx.recv().await {
                if msg.msg_type == MessageType::MethodCall
                    && msg.member.as_deref() == Some("GetConfig")
                {
                    let reply = DbusMessage::method_return(
                        100,
                        &msg,
                        vec![
                            vnkey_dbus::DbusValue::String("gen-bad".into()),
                            vnkey_dbus::DbusValue::Uint64(10),
                            vnkey_dbus::DbusValue::String("not = [valid toml".into()),
                        ],
                    );
                    let _ = bad_conn.send_message(reply).await;
                    break;
                }
            }
        });

        let err = fetch_snapshot(&conn).await;
        assert!(
            err.is_err(),
            "malformed TOML must fail instead of defaulting"
        );
        assert_eq!(
            shared.current_snapshot().default_method,
            VietnameseMethod::Vni
        );
        assert_eq!(
            shared.current_snapshot().normalization,
            NormalizationForm::Nfd
        );

        let _ = responder.await;
    });

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn manual_language_override_does_not_block_global_method_or_normalization() {
    let mut eng: VnkeyEngineHandle = 0;
    let mut ctx: VnkeyInputContextHandle = 0;
    assert_eq!(unsafe { vnkey_engine_create(&raw mut eng) }, 0);
    assert_eq!(unsafe { vnkey_context_create(eng, &raw mut ctx) }, 0);

    // User manually sets language to VN on this context.
    assert_eq!(vnkey_set_language(ctx, VnkeyLanguage::Vn as i32), 0);

    // Global snapshot changes default_language=EN, default_method=VNI, normalization=NFD.
    let gen_id = b"gen-a14";
    assert_eq!(
        unsafe {
            vnkey_engine_apply_snapshot(
                eng,
                gen_id.as_ptr().cast(),
                gen_id.len(),
                1,
                true,
                VnkeyLanguage::En as i32,
                VnkeyMethod::Vni as i32,
                VnkeyNormalization::Nfd as i32,
            )
        },
        0
    );

    assert_eq!(vnkey_context_focus_in(ctx), 0);

    // Context must remain in VN (manual language override), while adopting global VNI + NFD!
    for ch in ['a', '1'] {
        let ev = char_event(ch);
        assert_eq!(unsafe { vnkey_process_key(ctx, &raw const ev) }, 0);
    }
    assert_eq!(read_preedit(ctx), "a\u{0301}");

    // Local vnkey_set_typing_method must NOT block future global default_method updates.
    assert_eq!(vnkey_set_typing_method(ctx, VnkeyMethod::Telex as i32), 0);
    assert_eq!(
        unsafe {
            vnkey_engine_apply_snapshot(
                eng,
                gen_id.as_ptr().cast(),
                gen_id.len(),
                2,
                true,
                VnkeyLanguage::En as i32,
                VnkeyMethod::Vni as i32,
                VnkeyNormalization::Nfc as i32,
            )
        },
        0
    );
    assert_eq!(vnkey_context_focus_in(ctx), 0);
    for ch in ['a', '1'] {
        let ev = char_event(ch);
        assert_eq!(unsafe { vnkey_process_key(ctx, &raw const ev) }, 0);
    }
    assert_eq!(read_preedit(ctx), "á");

    let _ = vnkey_context_destroy(ctx);
    let _ = vnkey_engine_destroy(eng);
}

#[test]
fn active_composition_pins_method_and_normalization_until_commit_reset_or_focus() {
    let mut eng: VnkeyEngineHandle = 0;
    let mut ctx: VnkeyInputContextHandle = 0;
    assert_eq!(unsafe { vnkey_engine_create(&raw mut eng) }, 0);
    assert_eq!(unsafe { vnkey_context_create(eng, &raw mut ctx) }, 0);

    // Start composing "viê" in Telex + NFC.
    for ch in ['v', 'i', 'e', 'e'] {
        let ev = char_event(ch);
        assert_eq!(unsafe { vnkey_process_key(ctx, &raw const ev) }, 0);
    }
    assert_eq!(read_preedit(ctx), "viê");

    // Global snapshot changes to VNI + NFD mid-word.
    let gen_id = b"gen-pin";
    assert_eq!(
        unsafe {
            vnkey_engine_apply_snapshot(
                eng,
                gen_id.as_ptr().cast(),
                gen_id.len(),
                1,
                true,
                VnkeyLanguage::Vn as i32,
                VnkeyMethod::Vni as i32,
                VnkeyNormalization::Nfd as i32,
            )
        },
        0
    );

    // Typing 's' still completes Telex acute in NFC without corrupting active preedit!
    let ev_s = char_event('s');
    assert_eq!(unsafe { vnkey_process_key(ctx, &raw const ev_s) }, 0);
    assert_eq!(read_preedit(ctx), "viế");

    // Space commits "viế" (NFC) and immediately applies pending VNI + NFD snapshot.
    let ev_sp = char_event(' ');
    assert_eq!(unsafe { vnkey_process_key(ctx, &raw const ev_sp) }, 0);
    assert_eq!(last_action(ctx), VnkeyActionKind::CommitAndForward as i32);
    assert_eq!(read_commit(ctx), "viế");

    // Next word uses VNI + NFD!
    for ch in ['a', '1'] {
        let ev = char_event(ch);
        assert_eq!(unsafe { vnkey_process_key(ctx, &raw const ev) }, 0);
    }
    assert_eq!(read_preedit(ctx), "a\u{0301}");

    // Also verify pending snapshot applies at reset boundary.
    assert_eq!(
        unsafe {
            vnkey_engine_apply_snapshot(
                eng,
                gen_id.as_ptr().cast(),
                gen_id.len(),
                2,
                true,
                VnkeyLanguage::Vn as i32,
                VnkeyMethod::Telex as i32,
                VnkeyNormalization::Nfc as i32,
            )
        },
        0
    );
    assert_eq!(vnkey_context_reset(ctx), 0);
    for ch in ['a', 's'] {
        let ev = char_event(ch);
        assert_eq!(unsafe { vnkey_process_key(ctx, &raw const ev) }, 0);
    }
    assert_eq!(read_preedit(ctx), "á");
    assert_eq!(vnkey_context_focus_out(ctx, true), 0);

    let _ = vnkey_context_destroy(ctx);
    let _ = vnkey_engine_destroy(eng);
}

#[test]
fn end_to_end_dbus_get_config_sync_propagates_normalization_and_method() {
    let bus = TestBus::start();
    let dir = temp_dir("vnkey_a1_e2e");
    let cfg_path = dir.join("config.toml");

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();

    let daemon = rt
        .block_on(start_daemon(Some(&bus.address), Some(cfg_path.clone())))
        .unwrap();

    let mut eng: VnkeyEngineHandle = 0;
    let mut ctx: VnkeyInputContextHandle = 0;
    assert_eq!(unsafe { vnkey_engine_create(&raw mut eng) }, 0);
    let addr_bytes = bus.address.as_bytes();
    assert_eq!(
        unsafe { vnkey_engine_start_dbus_sync(eng, addr_bytes.as_ptr(), addr_bytes.len()) },
        0
    );

    // Wait for initial sync (daemon starts at revision >= 1).
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut initial_rev = 0u64;
    while Instant::now() < deadline {
        let mut rev = 0u64;
        assert_eq!(
            unsafe {
                vnkey_engine_get_snapshot_version(
                    eng,
                    &raw mut rev,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                )
            },
            0
        );
        if rev >= 1 {
            initial_rev = rev;
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(initial_rev >= 1, "initial GetConfig sync must complete");

    assert_eq!(unsafe { vnkey_context_create(eng, &raw mut ctx) }, 0);

    // UpdateConfig via D-Bus to VNI + NFD using the current authoritative revision.
    rt.block_on(async {
        let conn = DbusConnection::connect_address(&bus.address).await.unwrap();
        let cur = fetch_snapshot(&conn).await.unwrap();
        let mut cfg = VnkeyConfig::default();
        cfg.general.default_method = vnkey_config::ConfigMethod::Vni;
        cfg.typing.normalization = vnkey_config::ConfigNormalization::Nfd;
        let toml_str = toml::to_string_pretty(&cfg).unwrap();
        conn.call_method(
            "org.vnkey.Daemon1",
            "/org/vnkey/Daemon1",
            "org.vnkey.Daemon1",
            "UpdateConfig",
            vec![
                vnkey_dbus::DbusValue::String(cur.generation_id),
                vnkey_dbus::DbusValue::Uint64(cur.revision),
                vnkey_dbus::DbusValue::String(toml_str),
            ],
        )
        .await
        .unwrap();
    });

    // Wait for FFI background worker to observe StateChanged and fetch GetConfig.
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut synced = false;
    while Instant::now() < deadline {
        let (mut rev, mut method) = (0u64, -1i32);
        assert_eq!(
            unsafe {
                vnkey_engine_get_snapshot_version(
                    eng,
                    &raw mut rev,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    &raw mut method,
                )
            },
            0
        );
        if rev > initial_rev && method == VnkeyMethod::Vni as i32 {
            synced = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    assert!(synced, "FFI engine should sync VNI + NFD from GetConfig");

    for ch in ['a', '1'] {
        let ev = char_event(ch);
        assert_eq!(unsafe { vnkey_process_key(ctx, &raw const ev) }, 0);
    }
    assert_eq!(read_preedit(ctx), "a\u{0301}");

    let _ = vnkey_engine_stop_dbus_sync(eng);
    let _ = vnkey_context_destroy(ctx);
    let _ = vnkey_engine_destroy(eng);
    rt.block_on(daemon.shutdown());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn macro_snapshot_syncs_to_context_and_expands() {
    use std::collections::BTreeMap;
    use vnkey_core::{EngineAction, KeyCode, KeyEvent};
    use vnkey_ffi::registry::ContextState;

    let shared = Arc::new(EngineShared::default());
    let mut macros = BTreeMap::new();
    macros.insert("vn".to_string(), "Việt Nam".to_string());

    let snap = EngineSnapshot {
        generation_id: "gen-macro".to_string(),
        revision: 1,
        macros,
        ..EngineSnapshot::default()
    };
    let epoch = shared.advance_session_epoch();
    assert!(shared.publish_snapshot_if_newer(epoch, snap));

    let mut ctx = ContextState::new(Arc::clone(&shared)).unwrap();
    ctx.sync_snapshot_if_needed().unwrap();
    let _ = ctx.core.process_key(&KeyEvent::char_press('v')).unwrap();
    let _ = ctx.core.process_key(&KeyEvent::char_press('n')).unwrap();
    let act = ctx
        .core
        .process_key(&KeyEvent::press(KeyCode::Space))
        .unwrap();
    assert_eq!(
        act,
        EngineAction::CommitAndForward {
            commit: "Việt Nam".to_string()
        }
    );
}

#[test]
fn tone_style_and_english_restore_sync_to_context() {
    use vnkey_core::{EngineAction, KeyCode, KeyEvent, ToneStyle};
    use vnkey_ffi::registry::ContextState;

    let shared = Arc::new(EngineShared::default());
    let snap = EngineSnapshot {
        generation_id: "gen-v11".to_string(),
        revision: 1,
        tone_style: ToneStyle::Old,
        english_auto_restore: true,
        ..EngineSnapshot::default()
    };
    let epoch = shared.advance_session_epoch();
    assert!(shared.publish_snapshot_if_newer(epoch, snap));

    let mut ctx = ContextState::new(Arc::clone(&shared)).unwrap();
    ctx.sync_snapshot_if_needed().unwrap();

    // ToneStyle::Old: "hoaf" -> "hòa"
    for ch in ['h', 'o', 'a', 'f'] {
        let _ = ctx.core.process_key(&KeyEvent::char_press(ch)).unwrap();
    }
    assert_eq!(ctx.core.preedit(), "hòa");
    let _ = ctx.core.commit_pending().unwrap();

    // English auto-restore: "word" + Space -> "word"
    for ch in ['w', 'o', 'r', 'd'] {
        let _ = ctx.core.process_key(&KeyEvent::char_press(ch)).unwrap();
    }
    let act = ctx
        .core
        .process_key(&KeyEvent::press(KeyCode::Space))
        .unwrap();
    assert_eq!(
        act,
        EngineAction::CommitAndForward {
            commit: "word".to_string()
        }
    );
}

#[test]
fn ffi_resolves_app_profiles_and_matches_custom_shortcuts() {
    use vnkey_ffi::{
        VnkeyShortcutAction, registry::SnapshotShortcuts, vnkey_engine_match_shortcut,
        vnkey_engine_resolve_profile,
    };

    let bus = TestBus::start();
    let dir = temp_dir("vnkey_v11_prof_sc");
    let cfg_path = dir.join("config.toml");

    let mut cfg = VnkeyConfig::default();
    cfg.profiles.insert(
        "obsidian".to_string(),
        vnkey_config::AppProfileConfig {
            language: vnkey_config::ConfigLanguage::En,
            method: None,
        },
    );
    cfg.shortcuts.switch_language = Some("Ctrl+Alt+V".to_string());
    cfg.shortcuts.undo_composition = Some("Ctrl+Shift+U".to_string());
    std::fs::write(&cfg_path, toml::to_string_pretty(&cfg).unwrap()).unwrap();

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let daemon = rt.block_on(async {
        start_daemon(Some(&bus.address), Some(cfg_path.clone()))
            .await
            .unwrap()
    });

    let mut eng: VnkeyEngineHandle = 0;
    assert_eq!(unsafe { vnkey_engine_create(&raw mut eng) }, 0);
    assert_eq!(
        unsafe { vnkey_engine_start_dbus_sync(eng, bus.address.as_ptr(), bus.address.len()) },
        0
    );

    let deadline = Instant::now() + Duration::from_secs(3);
    let mut found = false;
    let mut lang = -1i32;
    let mut has_method = false;
    let mut method = -1i32;
    while Instant::now() < deadline {
        let app = b"obsidian-desktop";
        let rc = unsafe {
            vnkey_engine_resolve_profile(
                eng,
                app.as_ptr(),
                app.len(),
                &raw mut found,
                &raw mut lang,
                &raw mut has_method,
                &raw mut method,
            )
        };
        if rc == 0 && found {
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    assert!(
        found,
        "app profile 'obsidian' must sync and match 'obsidian-desktop'"
    );
    assert_eq!(lang, VnkeyLanguage::En as i32);
    assert!(!has_method);

    // Match configured shortcut Ctrl+Alt+V -> SwitchLanguage
    let ev_lang = VnkeyKeyEvent {
        key_code: 0,
        unicode_scalar: 'v' as u32,
        raw_code: 0,
        modifiers: (1 << 0) | (1 << 1), // Ctrl | Alt
        is_release: false,
    };
    let mut action = -1i32;
    assert_eq!(
        unsafe { vnkey_engine_match_shortcut(eng, &raw const ev_lang, &raw mut action) },
        0
    );
    assert_eq!(action, VnkeyShortcutAction::SwitchLanguage as i32);

    // Match configured shortcut Ctrl+Shift+U -> UndoComposition
    let ev_undo = VnkeyKeyEvent {
        key_code: 0,
        unicode_scalar: 'u' as u32,
        raw_code: 0,
        modifiers: (1 << 0) | (1 << 3), // Ctrl | Shift
        is_release: false,
    };
    assert_eq!(
        unsafe { vnkey_engine_match_shortcut(eng, &raw const ev_undo, &raw mut action) },
        0
    );
    assert_eq!(action, VnkeyShortcutAction::UndoComposition as i32);

    let _ = SnapshotShortcuts::default();
    let _ = vnkey_engine_stop_dbus_sync(eng);
    let _ = vnkey_engine_destroy(eng);
    rt.block_on(daemon.shutdown());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn wildcard_app_profile_pattern_matches_in_snapshot() {
    let mut snap = EngineSnapshot::default();
    snap.profiles.insert(
        "org.gnome.*".to_string(),
        (InputLanguage::En, Some(VietnameseMethod::Vni)),
    );
    assert_eq!(
        snap.resolve_profile("org.gnome.Terminal"),
        Some((InputLanguage::En, Some(VietnameseMethod::Vni)))
    );
    assert_eq!(snap.resolve_profile("org.mozilla.firefox"), None);
}

#[test]
fn local_language_and_method_switch_notifies_daemon_asynchronously() {
    let bus = TestBus::start();
    let dir = temp_dir("vnkey_a1_outbound");
    let cfg_path = dir.join("config.toml");

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();

    let daemon = rt
        .block_on(start_daemon(Some(&bus.address), Some(cfg_path.clone())))
        .unwrap();

    let mut eng: VnkeyEngineHandle = 0;
    let mut ctx: VnkeyInputContextHandle = 0;
    assert_eq!(unsafe { vnkey_engine_create(&raw mut eng) }, 0);

    let addr = bus.address.as_bytes();
    assert_eq!(
        unsafe { vnkey_engine_start_dbus_sync(eng, addr.as_ptr().cast(), addr.len()) },
        0
    );
    assert_eq!(unsafe { vnkey_context_create(eng, &raw mut ctx) }, 0);

    // Wait for initial sync so snapshot reflects VN + Telex.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    let client = rt
        .block_on(vnkey_dbus::DbusConnection::connect_address(&bus.address))
        .unwrap();

    // Locally switch language to EN and method to VNI via FFI (as Fcitx5 shortcuts/profiles do).
    assert_eq!(vnkey_set_language(ctx, VnkeyLanguage::En as i32), 0);
    assert_eq!(vnkey_set_typing_method(ctx, VnkeyMethod::Vni as i32), 0);

    let mut lang_out = -1i32;
    let mut method_out = -1i32;
    assert_eq!(
        unsafe { vnkey_context_get_language(ctx, &raw mut lang_out) },
        0
    );
    assert_eq!(
        unsafe { vnkey_context_get_typing_method(ctx, &raw mut method_out) },
        0
    );
    assert_eq!(lang_out, VnkeyLanguage::En as i32);
    assert_eq!(method_out, VnkeyMethod::Vni as i32);

    // Background sync must asynchronously propagate EN + VNI to vnkey-daemon so tray icon updates.
    let mut synced = false;
    while std::time::Instant::now() < deadline {
        let reply = rt
            .block_on(client.call_method(
                "org.vnkey.Daemon1",
                "/org/vnkey/Daemon1",
                "org.vnkey.Daemon1",
                "GetState",
                vec![vnkey_dbus::DbusValue::String(String::new())],
            ))
            .unwrap();
        let daemon_lang = reply.body.get(5).and_then(vnkey_dbus::DbusValue::as_str);
        let daemon_method = reply.body.get(6).and_then(vnkey_dbus::DbusValue::as_str);
        if daemon_lang == Some("EN") && daemon_method == Some("VNI") {
            synced = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    assert!(
        synced,
        "vnkey-daemon must receive EN + VNI from background outbound sync"
    );

    let _ = vnkey_context_destroy(ctx);
    let _ = vnkey_engine_stop_dbus_sync(eng);
    let _ = vnkey_engine_destroy(eng);
    rt.block_on(daemon.shutdown());
    let _ = std::fs::remove_dir_all(&dir);
}
