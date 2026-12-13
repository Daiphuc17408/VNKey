//! D-Bus method dispatcher for `org.vnkey.Daemon1`.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use tokio::sync::Mutex as AsyncMutex;
use vnkey_config::{VnkeyConfig, parse_and_migrate, validate_config};
use vnkey_dbus::{DbusConnection, DbusMessage, DbusValue};

use crate::dbus::errors::DaemonDbusError;
use crate::dbus::interface::{DBUS_INTERFACE, DBUS_OBJECT_PATH, PROTOCOL_VERSION};
use crate::dbus::signals::emit_state_changed;
use crate::state::{DaemonRuntime, DaemonStateSnapshot, PersistHook};

/// Handles a single incoming D-Bus `METHOD_CALL` without holding `runtime` mutex locks across `.await` or disk I/O.
///
/// Lock ordering invariant: `mutation_lock` (async) -> `runtime` (sync, short-lived).
/// Read-only methods (`Ping`, `GetVersion`, `GetState`, `GetConfig`) never acquire `mutation_lock`.
#[allow(clippy::too_many_lines)]
pub async fn handle_method_call(
    conn: &DbusConnection,
    runtime: &Arc<Mutex<DaemonRuntime>>,
    mutation_lock: &Arc<AsyncMutex<()>>,
    call: &DbusMessage,
) {
    let serial = conn.next_serial();
    let iface = call.interface.as_deref().unwrap_or("");
    let member = call.member.as_deref().unwrap_or("");
    let path = call.path.as_deref().unwrap_or("");

    // Support standard D-Bus Peer.Ping for health checks.
    if iface == "org.freedesktop.DBus.Peer" && member == "Ping" {
        let _ = conn
            .send_message(DbusMessage::method_return(serial, call, Vec::new()))
            .await;
        return;
    }

    if path != DBUS_OBJECT_PATH || (iface != DBUS_INTERFACE && !iface.is_empty()) {
        let _ = conn
            .send_message(DbusMessage::error_reply(
                serial,
                call,
                "org.freedesktop.DBus.Error.UnknownMethod",
                "unknown object path or interface",
            ))
            .await;
        return;
    }

    match member {
        "GetVersion" => {
            let gen_id = {
                let Ok(guard) = runtime.lock() else {
                    send_err(conn, serial, call, &DaemonDbusError::InternalError).await;
                    return;
                };
                guard.generation_id().to_string()
            };
            let reply = DbusMessage::method_return(
                serial,
                call,
                vec![
                    DbusValue::String(env!("CARGO_PKG_VERSION").to_string()),
                    DbusValue::Uint32(PROTOCOL_VERSION),
                    DbusValue::String(gen_id),
                ],
            );
            let _ = conn.send_message(reply).await;
        }

        "GetState" => {
            let Some(ctx_id) = call.body.first().and_then(DbusValue::as_str) else {
                send_err(
                    conn,
                    serial,
                    call,
                    &DaemonDbusError::InvalidArgument("expected (s) context_id".into()),
                )
                .await;
                return;
            };

            let res = {
                let Ok(guard) = runtime.lock() else {
                    send_err(conn, serial, call, &DaemonDbusError::InternalError).await;
                    return;
                };
                guard.get_state(ctx_id)
            };

            match res {
                Ok(snap) => {
                    let reply = DbusMessage::method_return(serial, call, snapshot_to_dbus(&snap));
                    let _ = conn.send_message(reply).await;
                }
                Err(err) => send_err(conn, serial, call, &err).await,
            }
        }

        "GetConfig" => {
            let res = {
                let Ok(guard) = runtime.lock() else {
                    send_err(conn, serial, call, &DaemonDbusError::InternalError).await;
                    return;
                };
                guard.get_config_toml()
            };

            match res {
                Ok((ver, toml_str)) => {
                    let reply = DbusMessage::method_return(
                        serial,
                        call,
                        vec![
                            DbusValue::String(ver.generation_id),
                            DbusValue::Uint64(ver.revision),
                            DbusValue::String(toml_str),
                        ],
                    );
                    let _ = conn.send_message(reply).await;
                }
                Err(err) => send_err(conn, serial, call, &err).await,
            }
        }

        "UpdateConfig" => {
            let (Some(expected_gen), Some(expected_rev), Some(toml_str)) = (
                call.body.first().and_then(DbusValue::as_str),
                call.body.get(1).and_then(DbusValue::as_u64),
                call.body.get(2).and_then(DbusValue::as_str),
            ) else {
                send_err(
                    conn,
                    serial,
                    call,
                    &DaemonDbusError::InvalidArgument(
                        "expected (sts) expected_generation_id, expected_revision, toml_config"
                            .into(),
                    ),
                )
                .await;
                return;
            };

            // Parse and validate outside all locks.
            let (new_cfg, _) = match parse_and_migrate(toml_str) {
                Ok(p) => p,
                Err(e) => {
                    send_err(
                        conn,
                        serial,
                        call,
                        &DaemonDbusError::InvalidArgument(e.to_string()),
                    )
                    .await;
                    return;
                }
            };
            if let Err(e) = validate_config(&new_cfg) {
                send_err(
                    conn,
                    serial,
                    call,
                    &DaemonDbusError::InvalidArgument(e.to_string()),
                )
                .await;
                return;
            }

            // Serialize all mutating transactions.
            let _tx_guard = mutation_lock.lock().await;

            // Phase A: Check optimistic concurrency and prepare derived GlobalState.
            let prep = {
                let Ok(guard) = runtime.lock() else {
                    send_err(conn, serial, call, &DaemonDbusError::InternalError).await;
                    return;
                };
                guard
                    .prepare_config_update(expected_gen, expected_rev, &new_cfg)
                    .map(|(path, global)| (path, global, guard.persist_hook()))
            };

            let (maybe_path, prepared_global, hook) = match prep {
                Ok(v) => v,
                Err(err) => {
                    send_err(conn, serial, call, &err).await;
                    return;
                }
            };

            // Phase B: Persist atomically to disk WITHOUT holding DaemonRuntime mutex.
            if let Some(path) = maybe_path
                && let Err(cfg_err) = run_persist(hook, path, new_cfg.clone()).await
            {
                send_err(conn, serial, call, &cfg_err).await;
                return;
            }

            // Phase C: Infallible in-memory commit + emit StateChanged after persistence succeeds.
            let (ver, change) = {
                let Ok(mut guard) = runtime.lock() else {
                    send_err(conn, serial, call, &DaemonDbusError::InternalError).await;
                    return;
                };
                guard.commit_prepared_config(new_cfg, prepared_global)
            };

            let _ = emit_state_changed(conn, &change).await;
            let reply = DbusMessage::method_return(
                serial,
                call,
                vec![
                    DbusValue::String(ver.generation_id),
                    DbusValue::Uint64(ver.revision),
                ],
            );
            let _ = conn.send_message(reply).await;
        }

        "SetLanguage" => {
            let (Some(ctx_id), Some(lang), Some(manual)) = (
                call.body.first().and_then(DbusValue::as_str),
                call.body.get(1).and_then(DbusValue::as_str),
                call.body.get(2).and_then(DbusValue::as_bool),
            ) else {
                send_err(
                    conn,
                    serial,
                    call,
                    &DaemonDbusError::InvalidArgument(
                        "expected (ssb) context_id, language, manual".into(),
                    ),
                )
                .await;
                return;
            };

            let _tx_guard = mutation_lock.lock().await;

            if ctx_id.is_empty() {
                let prep = {
                    let Ok(guard) = runtime.lock() else {
                        send_err(conn, serial, call, &DaemonDbusError::InternalError).await;
                        return;
                    };
                    guard
                        .prepare_global_language_update(lang)
                        .map(|(_, persist)| (persist, guard.persist_hook()))
                };
                let (persist_job, hook) = match prep {
                    Ok(v) => v,
                    Err(err) => {
                        send_err(conn, serial, call, &err).await;
                        return;
                    }
                };
                if let Some((path, cfg)) = persist_job
                    && let Err(cfg_err) = run_persist(hook, path, cfg).await
                {
                    send_err(conn, serial, call, &cfg_err).await;
                    return;
                }
            }

            let res = {
                let Ok(mut guard) = runtime.lock() else {
                    send_err(conn, serial, call, &DaemonDbusError::InternalError).await;
                    return;
                };
                guard.set_language(ctx_id, lang, manual)
            };

            match res {
                Ok((ver, change)) => {
                    let _ = emit_state_changed(conn, &change).await;
                    let reply = DbusMessage::method_return(
                        serial,
                        call,
                        vec![
                            DbusValue::String(ver.generation_id),
                            DbusValue::Uint64(ver.revision),
                        ],
                    );
                    let _ = conn.send_message(reply).await;
                }
                Err(err) => send_err(conn, serial, call, &err).await,
            }
        }

        "SetTypingMethod" => {
            let (Some(ctx_id), Some(method)) = (
                call.body.first().and_then(DbusValue::as_str),
                call.body.get(1).and_then(DbusValue::as_str),
            ) else {
                send_err(
                    conn,
                    serial,
                    call,
                    &DaemonDbusError::InvalidArgument("expected (ss) context_id, method".into()),
                )
                .await;
                return;
            };

            let _tx_guard = mutation_lock.lock().await;

            if ctx_id.is_empty() {
                let prep = {
                    let Ok(guard) = runtime.lock() else {
                        send_err(conn, serial, call, &DaemonDbusError::InternalError).await;
                        return;
                    };
                    guard
                        .prepare_global_method_update(method)
                        .map(|(_, persist)| (persist, guard.persist_hook()))
                };
                let (persist_job, hook) = match prep {
                    Ok(v) => v,
                    Err(err) => {
                        send_err(conn, serial, call, &err).await;
                        return;
                    }
                };
                if let Some((path, cfg)) = persist_job
                    && let Err(cfg_err) = run_persist(hook, path, cfg).await
                {
                    send_err(conn, serial, call, &cfg_err).await;
                    return;
                }
            }

            let res = {
                let Ok(mut guard) = runtime.lock() else {
                    send_err(conn, serial, call, &DaemonDbusError::InternalError).await;
                    return;
                };
                guard.set_typing_method(ctx_id, method)
            };

            match res {
                Ok((ver, change)) => {
                    let _ = emit_state_changed(conn, &change).await;
                    let reply = DbusMessage::method_return(
                        serial,
                        call,
                        vec![
                            DbusValue::String(ver.generation_id),
                            DbusValue::Uint64(ver.revision),
                        ],
                    );
                    let _ = conn.send_message(reply).await;
                }
                Err(err) => send_err(conn, serial, call, &err).await,
            }
        }

        "SetEnabled" => {
            let (Some(ctx_id), Some(enabled)) = (
                call.body.first().and_then(DbusValue::as_str),
                call.body.get(1).and_then(DbusValue::as_bool),
            ) else {
                send_err(
                    conn,
                    serial,
                    call,
                    &DaemonDbusError::InvalidArgument("expected (sb) context_id, enabled".into()),
                )
                .await;
                return;
            };

            let _tx_guard = mutation_lock.lock().await;

            if ctx_id.is_empty() {
                let (persist_job, hook) = {
                    let Ok(guard) = runtime.lock() else {
                        send_err(conn, serial, call, &DaemonDbusError::InternalError).await;
                        return;
                    };
                    (
                        guard.prepare_global_enabled_update(enabled),
                        guard.persist_hook(),
                    )
                };
                if let Some((path, cfg)) = persist_job
                    && let Err(cfg_err) = run_persist(hook, path, cfg).await
                {
                    send_err(conn, serial, call, &cfg_err).await;
                    return;
                }
            }

            let res = {
                let Ok(mut guard) = runtime.lock() else {
                    send_err(conn, serial, call, &DaemonDbusError::InternalError).await;
                    return;
                };
                guard.set_enabled(ctx_id, enabled)
            };

            match res {
                Ok((ver, change)) => {
                    let _ = emit_state_changed(conn, &change).await;
                    let reply = DbusMessage::method_return(
                        serial,
                        call,
                        vec![
                            DbusValue::String(ver.generation_id),
                            DbusValue::Uint64(ver.revision),
                        ],
                    );
                    let _ = conn.send_message(reply).await;
                }
                Err(err) => send_err(conn, serial, call, &err).await,
            }
        }

        "NotifyFocus" => {
            let (Some(ctx_id), Some(app_id)) = (
                call.body.first().and_then(DbusValue::as_str),
                call.body.get(1).and_then(DbusValue::as_str),
            ) else {
                send_err(
                    conn,
                    serial,
                    call,
                    &DaemonDbusError::InvalidArgument(
                        "expected (ss) context_id, application_id".into(),
                    ),
                )
                .await;
                return;
            };

            let _tx_guard = mutation_lock.lock().await;

            let res = {
                let Ok(mut guard) = runtime.lock() else {
                    send_err(conn, serial, call, &DaemonDbusError::InternalError).await;
                    return;
                };
                guard.notify_focus(ctx_id, app_id)
            };

            match res {
                Ok((snap, maybe_change)) => {
                    if let Some(change) = maybe_change {
                        let _ = emit_state_changed(conn, &change).await;
                    }
                    let reply = DbusMessage::method_return(serial, call, snapshot_to_dbus(&snap));
                    let _ = conn.send_message(reply).await;
                }
                Err(err) => send_err(conn, serial, call, &err).await,
            }
        }

        _ => {
            let _ = conn
                .send_message(DbusMessage::error_reply(
                    serial,
                    call,
                    "org.freedesktop.DBus.Error.UnknownMethod",
                    "unknown method",
                ))
                .await;
        }
    }
}

async fn run_persist(
    hook: Option<PersistHook>,
    path: PathBuf,
    cfg: VnkeyConfig,
) -> Result<(), DaemonDbusError> {
    tokio::task::spawn_blocking(move || {
        DaemonRuntime::persist_with_hook(hook.as_ref(), &path, &cfg)
    })
    .await
    .map_err(|_| DaemonDbusError::InternalError)?
}

async fn send_err(conn: &DbusConnection, serial: u32, call: &DbusMessage, err: &DaemonDbusError) {
    let _ = conn
        .send_message(DbusMessage::error_reply(
            serial,
            call,
            err.dbus_error_name(),
            &err.to_string(),
        ))
        .await;
}

fn snapshot_to_dbus(snap: &DaemonStateSnapshot) -> Vec<DbusValue> {
    let enabled_langs: Vec<DbusValue> = snap
        .enabled_languages
        .iter()
        .map(|l| DbusValue::String(l.code().to_string()))
        .collect();

    vec![
        DbusValue::String(snap.generation_id.clone()),
        DbusValue::Uint64(snap.global_revision),
        DbusValue::Uint64(snap.context_revision),
        DbusValue::Uint64(snap.daemon_revision),
        DbusValue::Bool(snap.global_enabled),
        DbusValue::String(snap.active_language.code().to_string()),
        DbusValue::String(snap.vietnamese_method.display_name().to_string()),
        DbusValue::Bool(snap.context_enabled),
        DbusValue::Bool(snap.manual_override),
        DbusValue::Array {
            elem_sig: "s".to_string(),
            items: enabled_langs,
        },
        DbusValue::String(snap.default_language.code().to_string()),
        DbusValue::String(snap.default_typing_method.display_name().to_string()),
    ]
}
