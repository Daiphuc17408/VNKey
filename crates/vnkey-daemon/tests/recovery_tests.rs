use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use vnkey_daemon::{DaemonError, start_daemon};
use vnkey_dbus::{DbusConnection, DbusValue};

fn temp_dir(name: &str) -> PathBuf {
    let mut p = std::env::temp_dir();
    p.push(format!("vnkey_daemon_m6_{name}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).expect("create temp dir");
    p
}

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

async fn bus_has_owner(addr: &str, name: &str) -> bool {
    let conn = DbusConnection::connect_address(addr)
        .await
        .expect("connect dbus");
    let reply = conn
        .call_method(
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "NameHasOwner",
            vec![DbusValue::String(name.to_string())],
        )
        .await
        .expect("NameHasOwner");
    matches!(reply.body.first(), Some(DbusValue::Bool(true)))
}

#[test]
fn corrupted_config_fails_cleanly_without_panic() {
    let dir = temp_dir("corrupt");
    let cfg = dir.join("config.toml");
    fs::write(&cfg, "this is not = [valid toml").expect("write corrupt toml");

    let rt = tokio::runtime::Runtime::new().expect("tokio rt");
    let res = rt.block_on(start_daemon(Some("unix:path=/nonexistent_bus"), Some(cfg)));
    assert!(matches!(res, Err(DaemonError::Config(_))));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn unreadable_config_permission_error_fails_cleanly() {
    let dir = temp_dir("perm");
    let cfg = dir.join("config.toml");
    fs::write(&cfg, "schema_version = 1\n").expect("write toml");
    fs::set_permissions(&cfg, fs::Permissions::from_mode(0o000)).expect("chmod 000");

    let rt = tokio::runtime::Runtime::new().expect("tokio rt");
    let res = rt.block_on(start_daemon(
        Some("unix:path=/nonexistent_bus"),
        Some(cfg.clone()),
    ));
    if unsafe { libc::geteuid() } != 0 {
        assert!(matches!(res, Err(DaemonError::Config(_))));
    }

    let _ = fs::set_permissions(&cfg, fs::Permissions::from_mode(0o644));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn sequential_and_simultaneous_duplicate_daemon_rejected_and_name_released() {
    let bus = DbusDaemonGuard::start();
    let dir = temp_dir("dup_race");
    let cfg = dir.join("config.toml");

    let rt = tokio::runtime::Runtime::new().expect("tokio rt");

    // 1. Sequential duplicate startup
    let handle1 = rt
        .block_on(start_daemon(Some(&bus.address), Some(cfg.clone())))
        .expect("start primary daemon");
    assert!(rt.block_on(bus_has_owner(&bus.address, "org.vnkey.Daemon1")));

    let second = rt.block_on(start_daemon(Some(&bus.address), Some(cfg.clone())));
    assert!(
        matches!(second, Err(DaemonError::AlreadyRunning(3))),
        "expected AlreadyRunning(3)"
    );

    // 2. Normal shutdown releases name
    rt.block_on(handle1.shutdown());
    std::thread::sleep(Duration::from_millis(20));
    assert!(!rt.block_on(bus_has_owner(&bus.address, "org.vnkey.Daemon1")));

    // 3. Simultaneous startup race: exactly one wins, the other fails closed
    let addr1 = bus.address.clone();
    let addr2 = bus.address.clone();
    let cfg1 = cfg.clone();
    let cfg2 = cfg.clone();
    let (r1, r2) = rt.block_on(async move {
        let j1 = tokio::spawn(async move { start_daemon(Some(&addr1), Some(cfg1)).await });
        let j2 = tokio::spawn(async move { start_daemon(Some(&addr2), Some(cfg2)).await });
        (j1.await.expect("join1"), j2.await.expect("join2"))
    });
    let (winner, loser) = match (r1, r2) {
        (Ok(h), Err(e)) | (Err(e), Ok(h)) => (h, e),
        (Ok(_), Ok(_)) => panic!("both simultaneous daemons acquired ownership"),
        (Err(e1), Err(e2)) => panic!("both simultaneous daemons failed: {e1}, {e2}"),
    };
    assert!(matches!(loser, DaemonError::AlreadyRunning(3)));
    assert!(rt.block_on(bus_has_owner(&bus.address, "org.vnkey.Daemon1")));

    rt.block_on(winner.shutdown());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn restart_after_abnormal_sigkill_termination() {
    let daemon_bin = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("target/debug/vnkey-daemon");
    if !daemon_bin.exists() {
        return;
    }

    let bus = DbusDaemonGuard::start();
    let dir = temp_dir("sigkill");
    let cfg_home = dir.join("cfg");
    let data_home = dir.join("data");
    fs::create_dir_all(&cfg_home).unwrap();
    fs::create_dir_all(&data_home).unwrap();

    let mut child1 = Command::new(&daemon_bin)
        .env("DBUS_SESSION_BUS_ADDRESS", &bus.address)
        .env("XDG_CONFIG_HOME", &cfg_home)
        .env("XDG_DATA_HOME", &data_home)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn vnkey-daemon 1");

    let rt = tokio::runtime::Runtime::new().expect("tokio rt");
    let mut owned = false;
    for _ in 0..40 {
        if rt.block_on(bus_has_owner(&bus.address, "org.vnkey.Daemon1")) {
            owned = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(owned, "daemon 1 should acquire org.vnkey.Daemon1");

    // Abnormal termination (SIGKILL)
    child1.kill().expect("SIGKILL daemon 1");
    let _ = child1.wait();

    // Restart immediately after abnormal termination
    let mut child2 = Command::new(&daemon_bin)
        .env("DBUS_SESSION_BUS_ADDRESS", &bus.address)
        .env("XDG_CONFIG_HOME", &cfg_home)
        .env("XDG_DATA_HOME", &data_home)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn vnkey-daemon 2");

    let mut owned2 = false;
    for _ in 0..40 {
        if rt.block_on(bus_has_owner(&bus.address, "org.vnkey.Daemon1")) {
            owned2 = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(
        owned2,
        "daemon 2 should reacquire org.vnkey.Daemon1 after SIGKILL"
    );

    let _ = child2.kill();
    let _ = child2.wait();
    let _ = fs::remove_dir_all(&dir);
}
