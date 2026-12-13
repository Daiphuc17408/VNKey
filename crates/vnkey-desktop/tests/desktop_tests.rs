//! Unit and isolated `dbus-daemon` integration tests for `vnkey-desktop`.

use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use vnkey_config::{ConfigLanguage, ConfigMethod, VnkeyConfig};
use vnkey_daemon::{DaemonDbusError, PersistHook, start_daemon, start_daemon_with_persist_hook};
use vnkey_dbus::{DbusConnection, DbusValue};
use vnkey_desktop::{
    ConnectionState, SaveState, SettingsController, SettingsModel, StateChangedPayload,
    StateSyncTracker, SyncDecision, VersionStamp, validate_draft_config,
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

fn temp_file(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("vnkey_desktop_{name}_{nanos}.toml"))
}

#[test]
fn model_validation_and_revision_tracker_unit_tests() {
    let mut model = SettingsModel::default();
    assert!(!model.is_dirty());

    model.set_default_method(ConfigMethod::Vni);
    assert!(model.is_dirty());
    assert!(!validate_draft_config(model.draft()).has_errors());

    // Invalid: disable default language
    model.set_language_enabled(ConfigLanguage::Vi, false);
    assert!(validate_draft_config(model.draft()).has_errors());

    // External update must preserve dirty draft
    let mut external = VnkeyConfig::default();
    external.general.start_with_session = true;
    model.apply_external_saved(external.clone());
    assert!(model.is_dirty());
    assert_eq!(model.saved(), &external);
    assert!(!model.draft().languages.vi);

    model.discard_draft();
    assert!(!model.is_dirty());
    assert_eq!(model.draft(), &external);

    // StateSyncTracker never compares revisions across generations
    let mut tracker = StateSyncTracker::default();
    assert!(tracker.accept_snapshot(VersionStamp {
        generation_id: "gen-1".into(),
        revision: 5,
    }));
    assert!(!tracker.accept_snapshot(VersionStamp {
        generation_id: "gen-1".into(),
        revision: 4,
    }));

    let sig_same_old = StateChangedPayload {
        version: VersionStamp {
            generation_id: "gen-1".into(),
            revision: 5,
        },
        scope: "global".into(),
        context_id: String::new(),
        change_kind: "config_updated".into(),
        active_language: "VN".into(),
        vietnamese_method: "Telex".into(),
        enabled: true,
    };
    assert_eq!(
        tracker.evaluate_signal(&sig_same_old),
        SyncDecision::IgnoreStale
    );

    let sig_new_gen_lower_rev = StateChangedPayload {
        version: VersionStamp {
            generation_id: "gen-2".into(),
            revision: 1,
        },
        ..sig_same_old
    };
    assert_eq!(
        tracker.evaluate_signal(&sig_new_gen_lower_rev),
        SyncDecision::FullResyncRequired
    );
}

#[test]
fn desktop_controller_save_conflict_reconnect_and_persistence_error() {
    let bus = TestBus::start();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();

    rt.block_on(async {
        let cfg_path = temp_file("ctrl_flow");

        // Saving while disconnected must report Disconnected (never fake success)
        let mut ctrl = SettingsController::new(Some(bus.address.clone()));
        ctrl.edit_draft(|m| m.set_default_method(ConfigMethod::Vni));
        assert!(matches!(ctrl.save().await, SaveState::Disconnected));

        // Start real daemon and connect
        let daemon = start_daemon(Some(&bus.address), Some(cfg_path.clone()))
            .await
            .unwrap();
        let gen1 = daemon.generation_id.clone();

        let mut rx = ctrl.connect_and_sync().await.unwrap();
        assert!(matches!(
            ctrl.ui_state().connection,
            ConnectionState::Connected(ref v) if v.generation_id == gen1
        ));

        // Local validation failure prevents save
        ctrl.edit_draft(|m| m.set_language_enabled(ConfigLanguage::Vi, false));
        assert!(matches!(ctrl.save().await, SaveState::ValidationError(_)));

        // Valid edit -> Dirty -> Saving -> Saved
        ctrl.discard_draft();
        ctrl.edit_draft(|m| {
            m.set_default_method(ConfigMethod::Vni);
            m.set_start_with_session(true);
        });
        assert_eq!(ctrl.ui_state().save_state, SaveState::Dirty);
        let save_res = ctrl.save().await.clone();
        assert!(matches!(save_res, SaveState::Saved(_)));
        assert!(!ctrl.ui_state().settings.is_dirty());

        // Drain our own StateChanged signal
        let msg = rx.recv().await.unwrap();
        ctrl.handle_dbus_message(&msg).await;

        // Simulate external change from another client while desktop draft is Dirty
        ctrl.edit_draft(|m| m.set_default_language(ConfigLanguage::En));
        assert_eq!(ctrl.ui_state().save_state, SaveState::Dirty);

        let other = DbusConnection::connect_address(&bus.address).await.unwrap();
        other
            .call_method(
                "org.vnkey.Daemon1",
                "/org/vnkey/Daemon1",
                "org.vnkey.Daemon1",
                "SetEnabled",
                vec![DbusValue::String(String::new()), DbusValue::Bool(false)],
            )
            .await
            .unwrap();

        let ext_sig = rx.recv().await.unwrap();
        ctrl.handle_dbus_message(&ext_sig).await;
        // Must preserve local dirty edit and flag remote change
        assert!(ctrl.ui_state().remote_changed_while_dirty);
        assert_eq!(
            ctrl.ui_state().settings.draft().general.default_language,
            ConfigLanguage::En
        );

        // Now saving with stale base revision triggers StaleRevision conflict
        // Wait: refresh_after_signal updated tracker only if accepted; wait—did refresh_after_signal
        // update base version? Yes! Let's test explicit stale revision by modifying remotely AFTER
        // without processing signal yet:
        other
            .call_method(
                "org.vnkey.Daemon1",
                "/org/vnkey/Daemon1",
                "org.vnkey.Daemon1",
                "SetEnabled",
                vec![DbusValue::String(String::new()), DbusValue::Bool(true)],
            )
            .await
            .unwrap();
        let conflict_res = ctrl.save().await.clone();
        assert!(
            matches!(conflict_res, SaveState::StaleRevision(_)),
            "expected StaleRevision, got {conflict_res:?}"
        );
        // Draft preserved during conflict
        assert_eq!(
            ctrl.ui_state().settings.draft().general.default_language,
            ConfigLanguage::En
        );

        // Resolve conflict by explicit overwrite
        let resolved = ctrl.resolve_conflict_overwrite().await.clone();
        assert!(matches!(resolved, SaveState::Saved(_)));

        // Daemon shutdown -> Disconnected, then restart -> reconnect gets new generation_id
        daemon.shutdown().await;
        loop {
            let m = rx.recv().await.unwrap();
            ctrl.handle_dbus_message(&m).await;
            if matches!(ctrl.ui_state().connection, ConnectionState::Disconnected) {
                break;
            }
        }

        let failing_hook: PersistHook =
            Arc::new(|_, _| Err(DaemonDbusError::ConfigError("read-only disk".into())));
        let daemon2 = start_daemon_with_persist_hook(
            Some(&bus.address),
            Some(cfg_path.clone()),
            Some(failing_hook),
        )
        .await
        .unwrap();
        let gen2 = daemon2.generation_id.clone();
        assert_ne!(gen1, gen2);

        let _rx2 = ctrl.reconnect().await.unwrap();
        assert!(matches!(
            ctrl.ui_state().connection,
            ConnectionState::Connected(ref v) if v.generation_id == gen2
        ));
        assert_eq!(
            ctrl.ui_state().settings.saved().general.default_language,
            ConfigLanguage::En
        );

        // Persistence failure on daemon2 surfaces SaveState::PersistenceError and keeps draft
        ctrl.edit_draft(|m| m.set_default_method(ConfigMethod::Telex));
        let fail_res = ctrl.save().await.clone();
        assert!(matches!(fail_res, SaveState::PersistenceError(_)));
        assert_eq!(
            ctrl.ui_state().settings.draft().general.default_method,
            ConfigMethod::Telex
        );

        daemon2.shutdown().await;
        let _ = std::fs::remove_file(&cfg_path);
        let _ = std::fs::remove_file(format!("{}.bak", cfg_path.display()));
    });
}

#[test]
fn desktop_controller_handle_dbus_message_with_rx_and_stale_reload() {
    let bus = TestBus::start();
    let cfg_path = temp_file("a1_desktop_rx");

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();

    rt.block_on(async {
        let daemon1 = start_daemon(Some(&bus.address), Some(cfg_path.clone()))
            .await
            .unwrap();
        let gen1 = daemon1.generation_id.clone();

        let mut ctrl = SettingsController::new(Some(bus.address.clone()));
        let mut rx = ctrl.connect_and_sync().await.unwrap();

        // External SetLanguage triggers StateChanged -> handle_dbus_message_with_rx updates clean draft
        let other = DbusConnection::connect_address(&bus.address).await.unwrap();
        other
            .call_method(
                "org.vnkey.Daemon1",
                "/org/vnkey/Daemon1",
                "org.vnkey.Daemon1",
                "SetLanguage",
                vec![
                    DbusValue::String(String::new()),
                    DbusValue::String("en".into()),
                    DbusValue::Bool(true),
                ],
            )
            .await
            .unwrap();

        let sig = rx.recv().await.unwrap();
        let new_rx = ctrl.handle_dbus_message_with_rx(&sig).await;
        assert!(new_rx.is_none());
        assert_eq!(
            ctrl.ui_state().settings.draft().general.default_language,
            ConfigLanguage::En
        );

        // User edits draft locally, external client advances revision -> StaleRevision -> reload_from_daemon
        ctrl.edit_draft(|m| m.set_default_method(ConfigMethod::Viqr));
        other
            .call_method(
                "org.vnkey.Daemon1",
                "/org/vnkey/Daemon1",
                "org.vnkey.Daemon1",
                "SetTypingMethod",
                vec![
                    DbusValue::String(String::new()),
                    DbusValue::String("vni".into()),
                ],
            )
            .await
            .unwrap();
        let conflict = ctrl.save().await.clone();
        assert!(matches!(conflict, SaveState::StaleRevision(_)));
        assert_eq!(
            ctrl.ui_state().settings.draft().general.default_method,
            ConfigMethod::Viqr
        );

        ctrl.reload_from_daemon().await.unwrap();
        assert_eq!(ctrl.ui_state().save_state, SaveState::Clean);
        assert_eq!(
            ctrl.ui_state().settings.draft().general.default_method,
            ConfigMethod::Vni
        );

        // Daemon restarts -> NameOwnerChanged with new owner -> handle_dbus_message_with_rx returns new rx
        daemon1.shutdown().await;
        let daemon2 = start_daemon(Some(&bus.address), Some(cfg_path.clone()))
            .await
            .unwrap();
        let gen2 = daemon2.generation_id.clone();
        assert_ne!(gen1, gen2);

        let mut switched_rx = None;
        for _ in 0..10 {
            if let Ok(m) =
                tokio::time::timeout(std::time::Duration::from_millis(500), rx.recv()).await
                && let Ok(msg) = m
                && let Some(r) = ctrl.handle_dbus_message_with_rx(&msg).await
            {
                switched_rx = Some(r);
                break;
            }
        }
        assert!(
            switched_rx.is_some(),
            "DaemonRestarted must return a fresh broadcast::Receiver"
        );
        assert!(matches!(
            ctrl.ui_state().connection,
            ConnectionState::Connected(ref v) if v.generation_id == gen2
        ));

        daemon2.shutdown().await;
        let _ = std::fs::remove_file(&cfg_path);
        let _ = std::fs::remove_file(format!("{}.bak", cfg_path.display()));
    });
}

#[test]
fn desktop_controller_disconnect_reconnect_dirty_and_failed_overwrite_preserve_draft() {
    let bus = TestBus::start();
    let cfg_path = temp_file("a2_disconnect_reconnect");

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();

    rt.block_on(async {
        let daemon1 = start_daemon(Some(&bus.address), Some(cfg_path.clone()))
            .await
            .unwrap();
        let gen1 = daemon1.generation_id.clone();

        let mut ctrl = SettingsController::new(Some(bus.address.clone()));
        let mut rx = ctrl.connect_and_sync().await.unwrap();
        let initial_rev = match &ctrl.ui_state().connection {
            ConnectionState::Connected(v) => v.clone(),
            other => panic!("expected Connected, got {other:?}"),
        };

        // User edits draft locally.
        ctrl.edit_draft(|m| {
            m.set_default_method(ConfigMethod::Viqr);
            m.set_start_with_session(true);
        });
        assert_eq!(ctrl.ui_state().save_state, SaveState::Dirty);

        // Daemon disconnects -> draft MUST be preserved.
        daemon1.shutdown().await;
        loop {
            let m = rx.recv().await.unwrap();
            ctrl.handle_dbus_message(&m).await;
            if matches!(ctrl.ui_state().connection, ConnectionState::Disconnected) {
                break;
            }
        }
        assert_eq!(ctrl.ui_state().save_state, SaveState::Disconnected);
        assert_eq!(
            ctrl.ui_state().settings.draft().general.default_method,
            ConfigMethod::Viqr
        );
        assert!(ctrl.ui_state().settings.draft().general.start_with_session);

        // reload_from_daemon while disconnected must return Err and preserve draft.
        assert!(ctrl.reload_from_daemon().await.is_err());
        assert_eq!(
            ctrl.ui_state().settings.draft().general.default_method,
            ConfigMethod::Viqr
        );

        // Daemon restarts with a controllable PersistHook -> reconnect recovers WITHOUT overwriting dirty draft.
        let fail_persist = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let fail_flag = Arc::clone(&fail_persist);
        let hook: PersistHook = Arc::new(move |_, _| {
            if fail_flag.load(std::sync::atomic::Ordering::SeqCst) {
                Err(DaemonDbusError::ConfigError("simulated disk error".into()))
            } else {
                Ok(())
            }
        });
        let daemon2 =
            start_daemon_with_persist_hook(Some(&bus.address), Some(cfg_path.clone()), Some(hook))
                .await
                .unwrap();
        let gen2 = daemon2.generation_id.clone();
        assert_ne!(gen1, gen2);

        let _rx2 = ctrl.reconnect().await.unwrap();
        assert_eq!(ctrl.ui_state().save_state, SaveState::Dirty);
        assert!(ctrl.ui_state().remote_changed_while_dirty);
        assert_eq!(
            ctrl.ui_state().settings.draft().general.default_method,
            ConfigMethod::Viqr
        );

        // Trigger StaleRevision by modifying daemon remotely before saving.
        let other = DbusConnection::connect_address(&bus.address).await.unwrap();
        other
            .call_method(
                "org.vnkey.Daemon1",
                "/org/vnkey/Daemon1",
                "org.vnkey.Daemon1",
                "SetEnabled",
                vec![DbusValue::String(String::new()), DbusValue::Bool(false)],
            )
            .await
            .unwrap();
        fail_persist.store(true, std::sync::atomic::Ordering::SeqCst);
        let stale = ctrl.save().await.clone();
        assert!(matches!(stale, SaveState::StaleRevision(_)));
        let conflict_remote_rev = match &stale {
            SaveState::StaleRevision(info) => info.remote_version.clone(),
            _ => unreachable!(),
        };

        // Failed overwrite (PersistenceError) must preserve draft and NOT advance accepted revision.
        let failed_overwrite = ctrl.resolve_conflict_overwrite().await.clone();
        assert!(matches!(failed_overwrite, SaveState::PersistenceError(_)));
        assert_eq!(
            ctrl.ui_state().settings.draft().general.default_method,
            ConfigMethod::Viqr
        );
        assert_ne!(
            ctrl.ui_state().settings.saved().general.default_method,
            ConfigMethod::Viqr
        );

        // Clear transient failure; repeated save succeeds and updates accepted revision.
        fail_persist.store(false, std::sync::atomic::Ordering::SeqCst);
        let saved = ctrl.save().await.clone();
        match saved {
            SaveState::Saved(v) => {
                assert_eq!(v.generation_id, gen2);
                assert!(v.revision > conflict_remote_rev.revision);
            }
            other_state => panic!("expected Saved after retry, got {other_state:?}"),
        }
        assert!(!ctrl.ui_state().settings.is_dirty());
        assert_ne!(initial_rev.generation_id, gen2);

        // If daemon is shut down right before reload_from_daemon, controller transitions to Disconnected.
        daemon2.shutdown().await;
        assert!(ctrl.reload_from_daemon().await.is_err());
        assert_eq!(ctrl.ui_state().connection, ConnectionState::Disconnected);
        assert_eq!(ctrl.ui_state().save_state, SaveState::Disconnected);

        let _ = std::fs::remove_file(&cfg_path);
        let _ = std::fs::remove_file(format!("{}.bak", cfg_path.display()));
    });
}

#[test]
fn desktop_controller_concurrent_save_barrier_and_shortcut_validation() {
    let bus = TestBus::start();
    let cfg_path = temp_file("a2_concurrent_barrier");

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();

    rt.block_on(async {
        let daemon = start_daemon(Some(&bus.address), Some(cfg_path.clone()))
            .await
            .unwrap();

        let mut ctrl_a = SettingsController::new(Some(bus.address.clone()));
        let mut ctrl_b = SettingsController::new(Some(bus.address.clone()));
        let _rx_a = ctrl_a.connect_and_sync().await.unwrap();
        let _rx_b = ctrl_b.connect_and_sync().await.unwrap();

        ctrl_a.edit_draft(|m| m.set_default_method(ConfigMethod::Vni));
        ctrl_b.edit_draft(|m| m.set_default_method(ConfigMethod::Viqr));

        // Synchronize both tasks right before calling save() using a Barrier (no sleeps).
        let barrier = Arc::new(tokio::sync::Barrier::new(2));
        let b_a = Arc::clone(&barrier);
        let b_b = Arc::clone(&barrier);

        let task_a = tokio::spawn(async move {
            b_a.wait().await;
            let res = ctrl_a.save().await.clone();
            (res, ctrl_a)
        });
        let task_b = tokio::spawn(async move {
            b_b.wait().await;
            let res = ctrl_b.save().await.clone();
            (res, ctrl_b)
        });

        let (res_a, ctrl_a) = task_a.await.unwrap();
        let (res_b, mut ctrl_b) = task_b.await.unwrap();

        let a_saved = matches!(res_a, SaveState::Saved(_));
        let b_saved = matches!(res_b, SaveState::Saved(_));
        let a_stale = matches!(res_a, SaveState::StaleRevision(_));
        let b_stale = matches!(res_b, SaveState::StaleRevision(_));

        // Exactly one must win OCC and the other must receive StaleRevision while preserving its draft.
        assert_ne!(a_saved, b_saved, "res_a={res_a:?}, res_b={res_b:?}");
        assert_ne!(a_stale, b_stale, "res_a={res_a:?}, res_b={res_b:?}");

        if b_stale {
            assert_eq!(
                ctrl_b.ui_state().settings.draft().general.default_method,
                ConfigMethod::Viqr
            );
            // Reconnect / reload or edit to match remote clears dirty cleanly.
            ctrl_b.reload_from_daemon().await.unwrap();
            assert_eq!(ctrl_b.ui_state().save_state, SaveState::Clean);
            assert_eq!(
                ctrl_b.ui_state().settings.draft().general.default_method,
                ConfigMethod::Vni
            );
        } else {
            assert_eq!(
                ctrl_a.ui_state().settings.draft().general.default_method,
                ConfigMethod::Vni
            );
        }

        // Shortcut validation in validate_draft_config rejects invalid syntax and duplicate bindings.
        let mut bad_cfg = VnkeyConfig::default();
        bad_cfg.shortcuts.switch_language = Some("Ctrl".to_string());
        let report_bad_syntax = validate_draft_config(&bad_cfg);
        assert!(report_bad_syntax.has_errors());

        let mut dup_cfg = VnkeyConfig::default();
        dup_cfg.shortcuts.switch_language = Some("Ctrl+Shift+V".to_string());
        dup_cfg.shortcuts.switch_method = Some("shift + ctrl + v".to_string());
        let report_dup = validate_draft_config(&dup_cfg);
        assert!(report_dup.has_errors());
        assert_eq!(
            report_dup
                .issues
                .iter()
                .filter(|i| i.severity == vnkey_desktop::IssueSeverity::Error)
                .count(),
            1,
            "duplicate conflict should be reported once without duplication"
        );

        daemon.shutdown().await;
        let _ = std::fs::remove_file(&cfg_path);
        let _ = std::fs::remove_file(format!("{}.bak", cfg_path.display()));
    });
}

#[test]
fn settings_model_export_and_import_toml_roundtrip() {
    use vnkey_config::{ConfigToneStyle, VnkeyConfig};
    use vnkey_desktop::model::SettingsModel;

    let mut m1 = SettingsModel::from_saved(VnkeyConfig::default());
    m1.set_tone_style(ConfigToneStyle::Old);
    m1.set_english_auto_restore(false);
    let toml_str = m1.export_toml().expect("export_toml");

    let mut m2 = SettingsModel::from_saved(VnkeyConfig::default());
    m2.import_toml(&toml_str).expect("import_toml");
    assert_eq!(m2.draft().typing.tone_style, ConfigToneStyle::Old);
    assert!(!m2.draft().typing.english_auto_restore);
    assert!(m2.import_toml("not = [valid").is_err());
}
