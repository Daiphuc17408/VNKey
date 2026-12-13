//! Background D-Bus synchronization for `vnkey-ffi` (never called on key-event hot paths).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tokio::sync::{broadcast, mpsc};
use vnkey_config::parse_and_migrate;
use vnkey_dbus::{DbusConnection, DbusMessage, DbusValue};

use crate::registry::{
    DaemonOutboundCmd, EngineShared, EngineSnapshot, SnapshotShortcuts, SyncHandle,
    custom_rules_from_config,
};

const DAEMON_BUS: &str = "org.vnkey.Daemon1";
const DAEMON_PATH: &str = "/org/vnkey/Daemon1";
const DAEMON_IFACE: &str = "org.vnkey.Daemon1";

/// Spawns a dedicated background thread running a Tokio runtime that subscribes to
/// `StateChanged` and `NameOwnerChanged` before initial `GetConfig`, and atomically
/// publishes [`EngineSnapshot`]s via [`EngineShared::publish_snapshot_if_newer`].
pub fn start_background_sync(shared: Arc<EngineShared>, bus_address: Option<String>) -> SyncHandle {
    let stop_flag = Arc::new(AtomicBool::new(false));
    let stop_clone = Arc::clone(&stop_flag);
    let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<DaemonOutboundCmd>();
    shared.set_outbound_sender(Some(cmd_tx));

    let join_handle = std::thread::spawn(move || {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            return;
        };

        rt.block_on(async move {
            while !stop_clone.load(Ordering::Relaxed) {
                let conn_res = match bus_address.as_deref() {
                    Some(addr) => DbusConnection::connect_address(addr).await,
                    None => DbusConnection::connect_session().await,
                };

                let Ok(conn) = conn_res else {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                };

                // Subscribe BEFORE initial GetConfig to avoid missing concurrent signals.
                let _ = conn
                    .add_match("type='signal',interface='org.vnkey.Daemon1',member='StateChanged'")
                    .await;
                let _ = conn
                    .add_match("type='signal',sender='org.freedesktop.DBus',interface='org.freedesktop.DBus',member='NameOwnerChanged',arg0='org.vnkey.Daemon1'")
                    .await;

                let mut rx = conn.subscribe_signals();
                let session_epoch = shared.advance_session_epoch();

                // Initial atomic GetConfig fetch + publish, then coalesce any signals queued during fetch.
                refresh_until_quiescent(&conn, &shared, session_epoch, &mut rx, &stop_clone).await;
                flush_outbound_cmds(&conn, &shared, &mut cmd_rx).await;

                while !stop_clone.load(Ordering::Relaxed) {
                    flush_outbound_cmds(&conn, &shared, &mut cmd_rx).await;
                    match tokio::time::timeout(Duration::from_millis(25), rx.recv()).await {
                        Ok(Ok(msg)) => {
                            let mut needs_refresh = is_refresh_signal(&msg);
                            while let Ok(extra) = rx.try_recv() {
                                if is_refresh_signal(&extra) {
                                    needs_refresh = true;
                                }
                            }
                            if needs_refresh {
                                refresh_until_quiescent(
                                    &conn,
                                    &shared,
                                    session_epoch,
                                    &mut rx,
                                    &stop_clone,
                                )
                                .await;
                            }
                        }
                        Ok(Err(broadcast::error::RecvError::Lagged(_))) => {
                            refresh_until_quiescent(
                                &conn,
                                &shared,
                                session_epoch,
                                &mut rx,
                                &stop_clone,
                            )
                            .await;
                        }
                        Ok(Err(broadcast::error::RecvError::Closed)) => break,
                        Err(_) => {}
                    }
                    flush_outbound_cmds(&conn, &shared, &mut cmd_rx).await;
                }
            }
        });
    });

    SyncHandle::new(stop_flag, join_handle)
}

fn is_refresh_signal(msg: &DbusMessage) -> bool {
    if msg.interface.as_deref() == Some("org.freedesktop.DBus")
        && msg.member.as_deref() == Some("NameOwnerChanged")
    {
        let new_owner = msg.body.get(2).and_then(DbusValue::as_str).unwrap_or("");
        return !new_owner.is_empty();
    }
    msg.interface.as_deref() == Some(DAEMON_IFACE) && msg.member.as_deref() == Some("StateChanged")
}

async fn refresh_until_quiescent(
    conn: &DbusConnection,
    shared: &EngineShared,
    session_epoch: u64,
    rx: &mut broadcast::Receiver<DbusMessage>,
    stop_flag: &AtomicBool,
) {
    while !stop_flag.load(Ordering::Relaxed) {
        match fetch_snapshot(conn).await {
            Ok(snap) => {
                let _ = shared.publish_snapshot_if_newer(session_epoch, snap);
            }
            Err(err) => {
                tracing::warn!(error = %err, "failed to fetch/parse VNKey config snapshot; preserving last valid snapshot");
            }
        }

        let mut arrived_during_fetch = false;
        loop {
            match rx.try_recv() {
                Ok(msg) => {
                    if is_refresh_signal(&msg) {
                        arrived_during_fetch = true;
                    }
                }
                Err(broadcast::error::TryRecvError::Lagged(_)) => {
                    arrived_during_fetch = true;
                    break;
                }
                Err(
                    broadcast::error::TryRecvError::Empty | broadcast::error::TryRecvError::Closed,
                ) => break,
            }
        }
        if !arrived_during_fetch {
            break;
        }
    }
}

/// Fetches `(StateVersion, toml_config)` atomically via `GetConfig` and parses it.
///
/// Never substitutes defaults when parsing fails; returns `Err` so callers preserve
/// the last valid snapshot.
pub async fn fetch_snapshot(conn: &DbusConnection) -> Result<EngineSnapshot, String> {
    let reply = conn
        .call_method(DAEMON_BUS, DAEMON_PATH, DAEMON_IFACE, "GetConfig", vec![])
        .await
        .map_err(|e| format!("D-Bus GetConfig failed: {e}"))?;

    let generation_id = reply
        .body
        .first()
        .and_then(DbusValue::as_str)
        .ok_or_else(|| "GetConfig reply missing generation_id".to_string())?
        .to_string();
    let revision = reply
        .body
        .get(1)
        .and_then(DbusValue::as_u64)
        .ok_or_else(|| "GetConfig reply missing revision".to_string())?;
    let toml_str = reply
        .body
        .get(2)
        .and_then(DbusValue::as_str)
        .ok_or_else(|| "GetConfig reply missing TOML config".to_string())?;

    let (cfg, _migrated) =
        parse_and_migrate(toml_str).map_err(|e| format!("GetConfig TOML parse failed: {e}"))?;

    Ok(EngineSnapshot {
        generation_id,
        revision,
        enabled: cfg.general.enabled,
        default_language: cfg.general.default_language.into(),
        default_method: cfg.general.default_method.into(),
        normalization: cfg.typing.normalization.into(),
        tone_style: cfg.typing.tone_style.into(),
        english_auto_restore: cfg.typing.english_auto_restore,
        custom_rules: custom_rules_from_config(&cfg.custom_rules),
        macros: cfg.macros,
        profiles: cfg
            .profiles
            .into_iter()
            .map(|(k, v)| {
                (
                    k.to_ascii_lowercase(),
                    (v.language.into(), v.method.map(Into::into)),
                )
            })
            .collect(),
        shortcuts: SnapshotShortcuts::from_config(&cfg.shortcuts),
    })
}

async fn flush_outbound_cmds(
    conn: &DbusConnection,
    shared: &EngineShared,
    cmd_rx: &mut mpsc::UnboundedReceiver<DaemonOutboundCmd>,
) {
    if let Ok(first) = cmd_rx.try_recv() {
        push_outbound_cmds(conn, shared, first, cmd_rx).await;
    }
}

async fn push_outbound_cmds(
    conn: &DbusConnection,
    shared: &EngineShared,
    first: DaemonOutboundCmd,
    cmd_rx: &mut mpsc::UnboundedReceiver<DaemonOutboundCmd>,
) {
    let mut latest_lang = None;
    let mut latest_method = None;
    match first {
        DaemonOutboundCmd::SetGlobalLanguage(lang) => latest_lang = Some(lang),
        DaemonOutboundCmd::SetGlobalMethod(method) => latest_method = Some(method),
    }
    while let Ok(extra) = cmd_rx.try_recv() {
        match extra {
            DaemonOutboundCmd::SetGlobalLanguage(lang) => latest_lang = Some(lang),
            DaemonOutboundCmd::SetGlobalMethod(method) => latest_method = Some(method),
        }
    }

    let snap = shared.current_snapshot();
    if let Some(lang) = latest_lang
        && snap.default_language != lang
    {
        let _ = conn
            .call_method(
                DAEMON_BUS,
                DAEMON_PATH,
                DAEMON_IFACE,
                "SetLanguage",
                vec![
                    DbusValue::String(String::new()),
                    DbusValue::String(lang.code().to_string()),
                    DbusValue::Bool(true),
                ],
            )
            .await;
    }
    if let Some(method) = latest_method
        && snap.default_method != method
    {
        let _ = conn
            .call_method(
                DAEMON_BUS,
                DAEMON_PATH,
                DAEMON_IFACE,
                "SetTypingMethod",
                vec![
                    DbusValue::String(String::new()),
                    DbusValue::String(
                        match method {
                            vnkey_core::VietnameseMethod::Telex => "Telex",
                            vnkey_core::VietnameseMethod::Vni => "VNI",
                            vnkey_core::VietnameseMethod::Viqr => "VIQR",
                            vnkey_core::VietnameseMethod::Custom => "Custom",
                        }
                        .to_string(),
                    ),
                ],
            )
            .await;
    }
}
