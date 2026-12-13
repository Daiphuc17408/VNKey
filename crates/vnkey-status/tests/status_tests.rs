//! Unit and real `dbus-daemon` integration tests for `vnkey-status`.

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};

use vnkey_daemon::start_daemon;
use vnkey_dbus::{DbusMessage, DbusValue};
use vnkey_status::{
    BusEvent, DaemonClient, DaemonSnapshot, MenuActionOutcome, SignalApplyResult, StateSignal,
    StatusViewState, build_dbusmenu_layout, handle_bus_signal, handle_menu_click,
    icon_name_for_state, item_id, register_with_watcher, resync_view,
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

        let stdout = child.stdout.take().expect("stdout piped");
        let mut reader = BufReader::new(stdout);
        let mut line = String::new();
        reader.read_line(&mut line).expect("read dbus address");
        Self {
            child,
            address: line.trim().to_string(),
        }
    }
}

impl Drop for TestBus {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn view_state_generation_revision_and_tooltip_rules() {
    let mut view = StatusViewState::default();
    view.apply_snapshot(DaemonSnapshot {
        generation_id: "gen-1".into(),
        global_revision: 1,
        context_revision: 0,
        daemon_revision: 5,
        global_enabled: true,
        active_language: "VN".into(),
        vietnamese_method: "Telex".into(),
        context_enabled: true,
        manual_override: false,
        enabled_languages: vec!["VN".into(), "EN".into()],
        default_language: "VN".into(),
        default_typing_method: "Telex".into(),
    });
    assert_eq!(icon_name_for_state(&view), "vnkey-vn");
    assert_eq!(view.tooltip_text(), "VNKey: Vietnamese (Telex) - Enabled");

    // Stale revision <= 5 ignored
    let stale = StateSignal {
        generation_id: "gen-1".into(),
        daemon_revision: 4,
        scope: "global".into(),
        context_id: String::new(),
        change_kind: "language_changed".into(),
        active_language: "EN".into(),
        vietnamese_method: "Telex".into(),
        enabled: true,
    };
    assert_eq!(view.apply_signal(&stale), SignalApplyResult::IgnoredStale);

    // Revision 6 applies cleanly
    let next = StateSignal {
        daemon_revision: 6,
        ..stale.clone()
    };
    assert_eq!(view.apply_signal(&next), SignalApplyResult::Applied);
    assert_eq!(view.active_language, "EN");

    // Revision gap (8 > 6 + 1) triggers NeedsResync
    let gap = StateSignal {
        daemon_revision: 8,
        ..next.clone()
    };
    assert_eq!(view.apply_signal(&gap), SignalApplyResult::NeedsResync);

    // Different generation_id (even with lower revision 1) triggers NeedsResync
    let new_gen = StateSignal {
        generation_id: "gen-2".into(),
        daemon_revision: 1,
        ..next
    };
    assert_eq!(view.apply_signal(&new_gen), SignalApplyResult::NeedsResync);

    // DBusMenu layout builds without panicking
    let _layout = build_dbusmenu_layout(&view);
}

#[test]
fn status_client_sync_menu_actions_missing_tray_and_daemon_restart() {
    let bus = TestBus::start();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();

    rt.block_on(async {
        // 1. Daemon unavailable initially -> fails cleanly without hanging
        let client = DaemonClient::connect(Some(&bus.address)).await.unwrap();
        assert!(client.sync_initial_state().await.is_err());

        // 2. Missing StatusNotifierWatcher -> returns Ok(false) cleanly
        let has_tray = register_with_watcher(client.connection()).await.unwrap();
        assert!(!has_tray);

        // 3. Start daemon and sync initial state (subscribes before GetState)
        let daemon = start_daemon(Some(&bus.address), None).await.unwrap();
        let gen1 = daemon.generation_id.clone();
        let (mut view, mut sig_rx) = client.sync_initial_state().await.unwrap();
        assert!(view.daemon_available);
        assert_eq!(view.generation_id.as_deref(), Some(gen1.as_str()));

        // 4. Menu click updates daemon and resyncs authoritative view
        let outcome = handle_menu_click(&client, &mut view, item_id::METHOD_VNI).await;
        assert_eq!(outcome, MenuActionOutcome::Succeeded);
        assert_eq!(view.vietnamese_method, "VNI");

        // Drain live StateChanged signal
        let msg = sig_rx.recv().await.unwrap();
        let _ = handle_bus_signal(&mut view, &msg);

        // 5. Simulate NameOwnerChanged when daemon disappears and restarts
        daemon.shutdown().await;
        let disappeared_msg = DbusMessage::signal(
            999,
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "NameOwnerChanged",
            vec![
                DbusValue::String("org.vnkey.Daemon1".into()),
                DbusValue::String(":1.2".into()),
                DbusValue::String(String::new()),
            ],
        );
        assert_eq!(
            handle_bus_signal(&mut view, &disappeared_msg),
            BusEvent::DaemonDisappeared
        );
        assert!(!view.daemon_available);

        // Menu click while daemon is down fails and keeps unavailable state cleanly
        let fail_outcome = handle_menu_click(&client, &mut view, item_id::LANG_EN).await;
        assert!(matches!(
            fail_outcome,
            MenuActionOutcome::FailedAndResynced(_)
        ));
        assert!(!view.daemon_available);

        // Restart daemon -> new generation_id -> resync restores availability
        let daemon2 = start_daemon(Some(&bus.address), None).await.unwrap();
        let gen2 = daemon2.generation_id.clone();
        assert_ne!(gen1, gen2);
        assert!(resync_view(&client, &mut view).await);
        assert!(view.daemon_available);
        assert_eq!(view.generation_id.as_deref(), Some(gen2.as_str()));

        daemon2.shutdown().await;
    });
}

#[test]
fn fcitx5_active_flag_switches_icon_between_vn_and_en() {
    let mut view = StatusViewState {
        daemon_available: true,
        enabled: true,
        active_language: "VN".to_string(),
        vietnamese_method: "Telex".to_string(),
        ..StatusViewState::default()
    };
    assert_eq!(icon_name_for_state(&view), "vnkey-vn");

    view.fcitx5_vnkey_active = Some(false);
    assert_eq!(icon_name_for_state(&view), "vnkey-en");
    assert!(view.tooltip_text().contains("English"));

    view.fcitx5_vnkey_active = Some(true);
    assert_eq!(icon_name_for_state(&view), "vnkey-vn");
}

#[test]
fn tray_watcher_name_owner_changed_triggers_registration() {
    use vnkey_dbus::{DbusMessage, DbusValue};
    use vnkey_status::{BusEvent, StatusViewState, handle_bus_signal};

    let mut view = StatusViewState::default();
    let appeared = DbusMessage::signal(
        1,
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "NameOwnerChanged",
        vec![
            DbusValue::String("org.kde.StatusNotifierWatcher".to_string()),
            DbusValue::String(String::new()),
            DbusValue::String(":1.99".to_string()),
        ],
    );
    assert_eq!(
        handle_bus_signal(&mut view, &appeared),
        BusEvent::TrayWatcherAppeared
    );

    let disappeared = DbusMessage::signal(
        2,
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "NameOwnerChanged",
        vec![
            DbusValue::String("org.kde.StatusNotifierWatcher".to_string()),
            DbusValue::String(":1.99".to_string()),
            DbusValue::String(String::new()),
        ],
    );
    assert_eq!(
        handle_bus_signal(&mut view, &disappeared),
        BusEvent::Ignored
    );
}

#[test]
fn appearance_flags_control_sni_status_and_symbolic_icon() {
    use vnkey_status::{StatusViewState, icon_name_for_state, sni_status_for_state};

    let mut view = StatusViewState {
        daemon_available: true,
        enabled: true,
        active_language: "VN".to_string(),
        ..StatusViewState::default()
    };

    assert_eq!(sni_status_for_state(&view), "Active");
    assert_eq!(icon_name_for_state(&view), "vnkey-vn");

    view.show_language_indicator = false;
    assert_eq!(icon_name_for_state(&view), "vnkey-symbolic");

    view.show_status_icon = false;
    assert_eq!(sni_status_for_state(&view), "Passive");
}
