//! Unit and real `dbus-daemon` integration tests for `vnkey-daemon`.

use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use vnkey_config::{ConfigMethod, VnkeyConfig, save_config_atomic};
use vnkey_core::{InputLanguage, VietnameseMethod};
use vnkey_daemon::{
    DaemonDbusError, DaemonError, DaemonRuntime, load_startup_config, start_daemon,
};
use vnkey_dbus::{DbusConnection, DbusError, DbusValue};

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
            .expect("dbus-daemon must be installed for integration tests");

        let stdout = child.stdout.take().expect("stdout piped");
        let mut reader = BufReader::new(stdout);
        let mut line = String::new();
        reader.read_line(&mut line).expect("read dbus address");
        let address = line.trim().to_string();
        assert!(!address.is_empty(), "dbus-daemon returned empty address");
        Self { child, address }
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
    std::env::temp_dir().join(format!(
        "vnkey_daemon_{name}_{}_{nanos}.toml",
        std::process::id()
    ))
}

#[test]
fn startup_config_valid_missing_and_corrupt() {
    let missing = temp_file("missing");
    let s_missing = load_startup_config(Some(&missing)).unwrap();
    assert!(s_missing.used_defaults);
    assert_eq!(s_missing.global_state.default_language, InputLanguage::Vn);

    let valid = temp_file("valid");
    let mut cfg = VnkeyConfig::default();
    cfg.general.default_method = ConfigMethod::Vni;
    save_config_atomic(&valid, &cfg).unwrap();
    let s_valid = load_startup_config(Some(&valid)).unwrap();
    assert!(!s_valid.used_defaults);
    assert_eq!(
        s_valid.global_state.default_typing_method,
        VietnameseMethod::Vni
    );
    let _ = std::fs::remove_file(&valid);

    let corrupt = temp_file("corrupt");
    std::fs::write(&corrupt, "schema_version = 1\n[general\nbroken").unwrap();
    let err = load_startup_config(Some(&corrupt)).unwrap_err();
    let _ = std::fs::remove_file(&corrupt);
    assert!(matches!(err, vnkey_config::ConfigError::ParseError(_)));
}

#[test]
fn runtime_state_transitions_and_config_save_failure_preserves_runtime() {
    let startup = load_startup_config(Some(&temp_file("nonexistent"))).unwrap();
    let mut rt = DaemonRuntime::new(startup.config, startup.global_state, None);

    let (snap, _) = rt.notify_focus("ctx-1", "firefox").unwrap();
    assert_eq!(snap.active_language, InputLanguage::Vn);

    rt.set_typing_method("ctx-1", "VNI").unwrap();
    rt.set_language("ctx-1", "EN", true).unwrap();
    let (ver, _) = rt.set_language("ctx-1", "VN", true).unwrap();
    let snap2 = rt.get_state("ctx-1").unwrap();
    assert_eq!(snap2.active_language, InputLanguage::Vn);
    assert_eq!(snap2.vietnamese_method, VietnameseMethod::Vni);
    assert!(snap2.manual_override);
    assert!(ver.revision >= 4);

    // Disabled language rejection
    assert!(matches!(
        rt.set_language("ctx-1", "JP", true),
        Err(DaemonDbusError::LanguageDisabled(_))
    ));

    // Config write failure must not corrupt runtime state
    let locked_path = temp_file("locked");
    let lock_file = PathBuf::from(format!("{}.lock", locked_path.display()));
    std::fs::write(&lock_file, "pid=99999").unwrap();
    let cfg_err = DaemonRuntime::persist_config(&locked_path, &VnkeyConfig::default());
    let _ = std::fs::remove_file(&lock_file);
    assert!(matches!(cfg_err, Err(DaemonDbusError::ConfigError(_))));
    assert_eq!(
        rt.get_state("ctx-1").unwrap().active_language,
        InputLanguage::Vn
    );

    rt.destroy_context("ctx-1").unwrap();
    assert!(matches!(
        rt.get_state("ctx-1"),
        Err(DaemonDbusError::InvalidContext(_))
    ));
}

#[test]
fn dbus_methods_signals_errors_and_daemon_restart() {
    let bus = TestBus::start();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();

    rt.block_on(async {
        let cfg_path = temp_file("dbus_persist");
        let daemon = start_daemon(Some(&bus.address), Some(cfg_path.clone()))
            .await
            .unwrap();
        let gen1 = daemon.generation_id.clone();

        let client = DbusConnection::connect_address(&bus.address).await.unwrap();
        client
            .add_match("type='signal',interface='org.vnkey.Daemon1',member='StateChanged'")
            .await
            .unwrap();
        let mut sig_rx = client.subscribe_signals();

        // GetVersion
        let ver_reply = client
            .call_method(
                "org.vnkey.Daemon1",
                "/org/vnkey/Daemon1",
                "org.vnkey.Daemon1",
                "GetVersion",
                Vec::new(),
            )
            .await
            .unwrap();
        assert_eq!(ver_reply.body[1].as_u32(), Some(1));
        assert_eq!(ver_reply.body[2].as_str(), Some(gen1.as_str()));

        // NotifyFocus + SetTypingMethod + SetLanguage
        let focus_reply = client
            .call_method(
                "org.vnkey.Daemon1",
                "/org/vnkey/Daemon1",
                "org.vnkey.Daemon1",
                "NotifyFocus",
                vec![
                    DbusValue::String("ic-1".into()),
                    DbusValue::String("code".into()),
                ],
            )
            .await
            .unwrap();
        assert_eq!(focus_reply.body[5].as_str(), Some("EN"));

        client
            .call_method(
                "org.vnkey.Daemon1",
                "/org/vnkey/Daemon1",
                "org.vnkey.Daemon1",
                "SetTypingMethod",
                vec![
                    DbusValue::String("ic-1".into()),
                    DbusValue::String("VNI".into()),
                ],
            )
            .await
            .unwrap();

        let _ = sig_rx.recv().await.unwrap();
        let sig = sig_rx.recv().await.unwrap();
        assert_eq!(sig.member.as_deref(), Some("StateChanged"));
        assert_eq!(sig.body[0].as_str(), Some(gen1.as_str()));
        assert_eq!(sig.body[6].as_str(), Some("VNI"));

        // Error checks: InvalidContext, LanguageDisabled, UnsupportedLanguage, InvalidArgument
        let err_ctx = client
            .call_method(
                "org.vnkey.Daemon1",
                "/org/vnkey/Daemon1",
                "org.vnkey.Daemon1",
                "GetState",
                vec![DbusValue::String("unknown-ctx".into())],
            )
            .await
            .unwrap_err();
        assert!(matches!(
            err_ctx,
            DbusError::RemoteError { ref name, .. } if name == "org.vnkey.Daemon1.Error.InvalidContext"
        ));

        let err_disabled = client
            .call_method(
                "org.vnkey.Daemon1",
                "/org/vnkey/Daemon1",
                "org.vnkey.Daemon1",
                "SetLanguage",
                vec![
                    DbusValue::String("ic-1".into()),
                    DbusValue::String("JP".into()),
                    DbusValue::Bool(true),
                ],
            )
            .await
            .unwrap_err();
        assert!(matches!(
            err_disabled,
            DbusError::RemoteError { ref name, .. } if name == "org.vnkey.Daemon1.Error.LanguageDisabled"
        ));

        // Global SetEnabled(false) persists and survives restart
        client
            .call_method(
                "org.vnkey.Daemon1",
                "/org/vnkey/Daemon1",
                "org.vnkey.Daemon1",
                "SetEnabled",
                vec![DbusValue::String(String::new()), DbusValue::Bool(false)],
            )
            .await
            .unwrap();

        daemon.shutdown().await;

        // Restart daemon -> must get a new generation_id and restore global_enabled = false
        let daemon2 = start_daemon(Some(&bus.address), Some(cfg_path.clone()))
            .await
            .unwrap();
        let gen2 = daemon2.generation_id.clone();
        assert_ne!(gen1, gen2);

        let snap2 = client
            .call_method(
                "org.vnkey.Daemon1",
                "/org/vnkey/Daemon1",
                "org.vnkey.Daemon1",
                "GetState",
                vec![DbusValue::String(String::new())],
            )
            .await
            .unwrap();
        assert_eq!(snap2.body[0].as_str(), Some(gen2.as_str()));
        assert_eq!(snap2.body[4].as_bool(), Some(false));

        daemon2.shutdown().await;
        let _ = std::fs::remove_file(&cfg_path);
        let _ = std::fs::remove_file(format!("{}.bak", cfg_path.display()));
    });

    // Ensure DaemonError::Config is returned cleanly on corrupt startup file
    let bad_cfg = temp_file("bad_startup");
    std::fs::write(&bad_cfg, "broken = [").unwrap();
    let err = rt.block_on(start_daemon(Some(&bus.address), Some(bad_cfg.clone())));
    let _ = std::fs::remove_file(&bad_cfg);
    assert!(matches!(err, Err(DaemonError::Config(_))));
}

#[test]
fn update_config_validation_stale_and_persistence_failure() {
    use std::sync::Arc;
    use vnkey_daemon::{PersistHook, start_daemon_with_persist_hook};

    let bus = TestBus::start();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();

    rt.block_on(async {
        let cfg_path = temp_file("update_cfg");
        let daemon = start_daemon(Some(&bus.address), Some(cfg_path.clone()))
            .await
            .unwrap();
        let gen1 = daemon.generation_id.clone();

        let client = DbusConnection::connect_address(&bus.address).await.unwrap();
        client
            .add_match("type='signal',interface='org.vnkey.Daemon1',member='StateChanged'")
            .await
            .unwrap();
        let mut sig_rx = client.subscribe_signals();

        // 1. GetConfig returns (generation_id, revision, toml)
        let get_res = client
            .call_method(
                "org.vnkey.Daemon1",
                "/org/vnkey/Daemon1",
                "org.vnkey.Daemon1",
                "GetConfig",
                Vec::new(),
            )
            .await
            .unwrap();
        let cur_gen = get_res.body[0].as_str().unwrap().to_string();
        let cur_rev = get_res.body[1].as_u64().unwrap();
        let cur_toml = get_res.body[2].as_str().unwrap().to_string();
        assert_eq!(cur_gen, gen1);

        // 2. Invalid TOML -> InvalidArgument, no StateChanged
        let err_toml = client
            .call_method(
                "org.vnkey.Daemon1",
                "/org/vnkey/Daemon1",
                "org.vnkey.Daemon1",
                "UpdateConfig",
                vec![
                    DbusValue::String(cur_gen.clone()),
                    DbusValue::Uint64(cur_rev),
                    DbusValue::String("not = [valid".into()),
                ],
            )
            .await
            .unwrap_err();
        assert!(matches!(
            err_toml,
            DbusError::RemoteError { ref name, .. } if name == "org.vnkey.Daemon1.Error.InvalidArgument"
        ));

        // 3. Invalid config (default language disabled) -> InvalidArgument
        let mut bad_cfg: VnkeyConfig = toml::from_str(&cur_toml).unwrap();
        bad_cfg.languages.vi = false;
        let bad_toml = toml::to_string_pretty(&bad_cfg).unwrap();
        let err_val = client
            .call_method(
                "org.vnkey.Daemon1",
                "/org/vnkey/Daemon1",
                "org.vnkey.Daemon1",
                "UpdateConfig",
                vec![
                    DbusValue::String(cur_gen.clone()),
                    DbusValue::Uint64(cur_rev),
                    DbusValue::String(bad_toml),
                ],
            )
            .await
            .unwrap_err();
        assert!(matches!(
            err_val,
            DbusError::RemoteError { ref name, .. } if name == "org.vnkey.Daemon1.Error.InvalidArgument"
        ));

        // 4. Stale generation_id -> StaleRevision
        let err_gen = client
            .call_method(
                "org.vnkey.Daemon1",
                "/org/vnkey/Daemon1",
                "org.vnkey.Daemon1",
                "UpdateConfig",
                vec![
                    DbusValue::String("gen-wrong".into()),
                    DbusValue::Uint64(cur_rev),
                    DbusValue::String(cur_toml.clone()),
                ],
            )
            .await
            .unwrap_err();
        assert!(matches!(
            err_gen,
            DbusError::RemoteError { ref name, .. } if name == "org.vnkey.Daemon1.Error.StaleRevision"
        ));

        // 5. Stale revision -> StaleRevision
        let err_rev = client
            .call_method(
                "org.vnkey.Daemon1",
                "/org/vnkey/Daemon1",
                "org.vnkey.Daemon1",
                "UpdateConfig",
                vec![
                    DbusValue::String(cur_gen.clone()),
                    DbusValue::Uint64(cur_rev + 99),
                    DbusValue::String(cur_toml.clone()),
                ],
            )
            .await
            .unwrap_err();
        assert!(matches!(
            err_rev,
            DbusError::RemoteError { ref name, .. } if name == "org.vnkey.Daemon1.Error.StaleRevision"
        ));
        assert!(sig_rx.try_recv().is_err(), "failed updates must emit no signals");

        // 6. Valid UpdateConfig succeeds, persists, and survives restart
        let mut new_cfg: VnkeyConfig = toml::from_str(&cur_toml).unwrap();
        new_cfg.general.default_method = ConfigMethod::Vni;
        new_cfg.general.start_with_session = true;
        let new_toml = toml::to_string_pretty(&new_cfg).unwrap();

        let upd_res = client
            .call_method(
                "org.vnkey.Daemon1",
                "/org/vnkey/Daemon1",
                "org.vnkey.Daemon1",
                "UpdateConfig",
                vec![
                    DbusValue::String(cur_gen.clone()),
                    DbusValue::Uint64(cur_rev),
                    DbusValue::String(new_toml),
                ],
            )
            .await
            .unwrap();
        let new_rev = upd_res.body[1].as_u64().unwrap();
        assert_eq!(new_rev, cur_rev + 1);
        let sig = sig_rx.recv().await.unwrap();
        assert_eq!(sig.body[4].as_str(), Some("config_updated"));

        daemon.shutdown().await;

        // Restart and verify persisted config restored
        let failing_hook: PersistHook =
            Arc::new(|_, _| Err(DaemonDbusError::ConfigError("simulated disk full".into())));
        let daemon2 = start_daemon_with_persist_hook(
            Some(&bus.address),
            Some(cfg_path.clone()),
            Some(failing_hook),
        )
        .await
        .unwrap();

        let get2 = client
            .call_method(
                "org.vnkey.Daemon1",
                "/org/vnkey/Daemon1",
                "org.vnkey.Daemon1",
                "GetConfig",
                Vec::new(),
            )
            .await
            .unwrap();
        let gen2 = get2.body[0].as_str().unwrap().to_string();
        let rev2 = get2.body[1].as_u64().unwrap();
        let restored_cfg: VnkeyConfig = toml::from_str(get2.body[2].as_str().unwrap()).unwrap();
        assert_eq!(restored_cfg.general.default_method, ConfigMethod::Vni);
        assert!(restored_cfg.general.start_with_session);

        // 7. Persistence failure leaves runtime state & revision unchanged and emits no signal
        let mut try_cfg = restored_cfg.clone();
        try_cfg.general.default_method = ConfigMethod::Viqr;
        let err_persist = client
            .call_method(
                "org.vnkey.Daemon1",
                "/org/vnkey/Daemon1",
                "org.vnkey.Daemon1",
                "UpdateConfig",
                vec![
                    DbusValue::String(gen2.clone()),
                    DbusValue::Uint64(rev2),
                    DbusValue::String(toml::to_string_pretty(&try_cfg).unwrap()),
                ],
            )
            .await
            .unwrap_err();
        assert!(matches!(
            err_persist,
            DbusError::RemoteError { ref name, .. } if name == "org.vnkey.Daemon1.Error.ConfigError"
        ));

        let get_after_fail = client
            .call_method(
                "org.vnkey.Daemon1",
                "/org/vnkey/Daemon1",
                "org.vnkey.Daemon1",
                "GetConfig",
                Vec::new(),
            )
            .await
            .unwrap();
        assert_eq!(get_after_fail.body[1].as_u64(), Some(rev2));
        let unchanged_cfg: VnkeyConfig =
            toml::from_str(get_after_fail.body[2].as_str().unwrap()).unwrap();
        assert_eq!(unchanged_cfg.general.default_method, ConfigMethod::Vni);
        assert!(sig_rx.try_recv().is_err(), "failed persistence must emit no signal");

        daemon2.shutdown().await;
        let _ = std::fs::remove_file(&cfg_path);
        let _ = std::fs::remove_file(format!("{}.bak", cfg_path.display()));
    });
}

#[test]
fn deterministic_concurrency_update_config_and_runtime_mutations() {
    use std::sync::{Arc, Barrier};
    use vnkey_daemon::{PersistHook, start_daemon_with_persist_hook};

    let bus = TestBus::start();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();

    rt.block_on(async {
        let cfg_path = temp_file("concurrent_tx");
        let entered_persist = Arc::new(Barrier::new(2));
        let release_persist = Arc::new(Barrier::new(2));
        let hook_armed = Arc::new(std::sync::atomic::AtomicBool::new(true));

        let ep = Arc::clone(&entered_persist);
        let rp = Arc::clone(&release_persist);
        let armed = Arc::clone(&hook_armed);
        let hook: PersistHook = Arc::new(move |path, cfg| {
            if armed.swap(false, std::sync::atomic::Ordering::SeqCst) {
                ep.wait();
                rp.wait();
            }
            DaemonRuntime::persist_config(path, cfg)
        });

        let daemon = start_daemon_with_persist_hook(
            Some(&bus.address),
            Some(cfg_path.clone()),
            Some(hook),
        )
        .await
        .unwrap();

        let c1 = DbusConnection::connect_address(&bus.address).await.unwrap();
        let c2 = DbusConnection::connect_address(&bus.address).await.unwrap();

        let get_res = c1
            .call_method(
                "org.vnkey.Daemon1",
                "/org/vnkey/Daemon1",
                "org.vnkey.Daemon1",
                "GetConfig",
                Vec::new(),
            )
            .await
            .unwrap();
        let gen_id = get_res.body[0].as_str().unwrap().to_string();
        let rev = get_res.body[1].as_u64().unwrap();
        let mut cfg1: VnkeyConfig = toml::from_str(get_res.body[2].as_str().unwrap()).unwrap();
        let mut cfg2 = cfg1.clone();
        cfg1.general.default_method = ConfigMethod::Vni;
        cfg2.general.default_method = ConfigMethod::Viqr;

        let toml1 = toml::to_string_pretty(&cfg1).unwrap();
        let toml2 = toml::to_string_pretty(&cfg2).unwrap();

        // Launch UpdateConfig #1 (pauses inside Phase B disk persistence)
        let g1 = gen_id.clone();
        let t1 = tokio::spawn(async move {
            c1.call_method(
                "org.vnkey.Daemon1",
                "/org/vnkey/Daemon1",
                "org.vnkey.Daemon1",
                "UpdateConfig",
                vec![
                    DbusValue::String(g1),
                    DbusValue::Uint64(rev),
                    DbusValue::String(toml1),
                ],
            )
            .await
        });

        // Wait deterministically until UpdateConfig #1 is inside disk I/O (Phase B)
        tokio::task::spawn_blocking(move || entered_persist.wait())
            .await
            .unwrap();

        // While UpdateConfig #1 is in disk I/O, read-only GetState must NOT block on runtime mutex!
        let snap_during_io = c2
            .call_method(
                "org.vnkey.Daemon1",
                "/org/vnkey/Daemon1",
                "org.vnkey.Daemon1",
                "GetState",
                vec![DbusValue::String(String::new())],
            )
            .await
            .unwrap();
        assert_eq!(snap_during_io.body[3].as_u64(), Some(rev));

        // Fire concurrent UpdateConfig #2 (same revision), SetLanguage, SetTypingMethod, SetEnabled
        let c2_a = c2.clone();
        let g2 = gen_id.clone();
        let t_dup = tokio::spawn(async move {
            c2_a.call_method(
                "org.vnkey.Daemon1",
                "/org/vnkey/Daemon1",
                "org.vnkey.Daemon1",
                "UpdateConfig",
                vec![
                    DbusValue::String(g2),
                    DbusValue::Uint64(rev),
                    DbusValue::String(toml2),
                ],
            )
            .await
        });

        let c2_b = c2.clone();
        let t_lang = tokio::spawn(async move {
            c2_b.call_method(
                "org.vnkey.Daemon1",
                "/org/vnkey/Daemon1",
                "org.vnkey.Daemon1",
                "SetLanguage",
                vec![
                    DbusValue::String(String::new()),
                    DbusValue::String("EN".into()),
                    DbusValue::Bool(true),
                ],
            )
            .await
        });

        let c2_c = c2.clone();
        let t_method = tokio::spawn(async move {
            c2_c.call_method(
                "org.vnkey.Daemon1",
                "/org/vnkey/Daemon1",
                "org.vnkey.Daemon1",
                "SetTypingMethod",
                vec![
                    DbusValue::String(String::new()),
                    DbusValue::String("Telex".into()),
                ],
            )
            .await
        });

        let c2_d = c2.clone();
        let t_enabled = tokio::spawn(async move {
            c2_d.call_method(
                "org.vnkey.Daemon1",
                "/org/vnkey/Daemon1",
                "org.vnkey.Daemon1",
                "SetEnabled",
                vec![DbusValue::String(String::new()), DbusValue::Bool(true)],
            )
            .await
        });

        // Release Phase B persistence for UpdateConfig #1
        tokio::task::spawn_blocking(move || release_persist.wait())
            .await
            .unwrap();

        let r1 = t1.await.unwrap();
        let r_dup = t_dup.await.unwrap();
        let r_lang = t_lang.await.unwrap();
        let r_method = t_method.await.unwrap();
        let r_enabled = t_enabled.await.unwrap();

        assert!(r1.is_ok(), "first UpdateConfig must succeed");
        assert!(
            matches!(
                r_dup,
                Err(DbusError::RemoteError { ref name, .. }) if name == "org.vnkey.Daemon1.Error.StaleRevision"
            ),
            "second concurrent UpdateConfig with same revision must fail with StaleRevision"
        );
        assert!(r_lang.is_ok());
        assert!(r_method.is_ok());
        assert!(r_enabled.is_ok());

        // Verify runtime config matches persisted file on disk 100%
        let final_get = c2
            .call_method(
                "org.vnkey.Daemon1",
                "/org/vnkey/Daemon1",
                "org.vnkey.Daemon1",
                "GetConfig",
                Vec::new(),
            )
            .await
            .unwrap();
        let runtime_cfg: VnkeyConfig =
            toml::from_str(final_get.body[2].as_str().unwrap()).unwrap();
        let disk_cfg = vnkey_config::load_config(&cfg_path).unwrap().config;
        assert_eq!(runtime_cfg, disk_cfg);
        assert_eq!(runtime_cfg.general.default_language, vnkey_config::ConfigLanguage::En);
        assert_eq!(runtime_cfg.general.default_method, ConfigMethod::Telex);
        assert!(runtime_cfg.general.enabled);

        daemon.shutdown().await;
        let _ = std::fs::remove_file(&cfg_path);
        let _ = std::fs::remove_file(format!("{}.bak", cfg_path.display()));
    });
}
