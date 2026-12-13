//! `vnkey-status` binary entry point.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Mutex;
use vnkey_dbus::{DbusConnection, DbusValue};
use vnkey_status::{
    BusEvent, DaemonClient, StatusViewState, emit_sni_refresh, emit_sni_status, handle_bus_signal,
    handle_sni_call, icon_name_for_state, register_with_watcher, resync_view, sni_status_for_state,
};

fn main() {
    tracing_subscriber::fmt::init();
    let rt = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(err) => {
            tracing::error!("Failed to create Tokio runtime: {err}");
            std::process::exit(1);
        }
    };

    rt.block_on(async_main());
}

async fn query_fcitx5_vnkey_active(conn: &DbusConnection) -> Option<bool> {
    let reply = conn
        .call_method(
            "org.fcitx.Fcitx5",
            "/controller",
            "org.fcitx.Fcitx.Controller1",
            "CurrentInputMethod",
            Vec::new(),
        )
        .await
        .ok()?;
    let im = reply.body.first().and_then(DbusValue::as_str)?;
    Some(im.eq_ignore_ascii_case("vnkey"))
}

async fn refresh_appearance_prefs(client: &DaemonClient, view: &Mutex<StatusViewState>) {
    if let Some((show_icon, show_lang)) = client.get_appearance_prefs().await {
        let mut guard = view.lock().await;
        guard.show_status_icon = show_icon;
        guard.show_language_indicator = show_lang;
    }
}

async fn sync_and_emit_if_changed(
    conn: &DbusConnection,
    view: &Mutex<StatusViewState>,
    last_state: &Mutex<(&'static str, String, &'static str)>,
) {
    let (cur_icon, cur_tooltip, cur_status) = {
        let guard = view.lock().await;
        (
            icon_name_for_state(&guard),
            guard.tooltip_text(),
            sni_status_for_state(&guard),
        )
    };
    let mut last = last_state.lock().await;
    let icon_or_tip_changed = last.0 != cur_icon || last.1 != cur_tooltip;
    let status_changed = last.2 != cur_status;
    if icon_or_tip_changed || status_changed {
        *last = (cur_icon, cur_tooltip, cur_status);
        drop(last);
        if icon_or_tip_changed {
            emit_sni_refresh(conn).await;
        }
        if status_changed {
            emit_sni_status(conn, cur_status).await;
        }
    }
}

async fn async_main() {
    let client = match DaemonClient::connect(None).await {
        Ok(c) => c,
        Err(err) => {
            tracing::error!("Failed to connect to session D-Bus: {err}");
            std::process::exit(1);
        }
    };

    let _tray_registered = register_with_watcher(client.connection())
        .await
        .unwrap_or(false);

    let (mut initial_view, mut sig_rx) = match client.sync_initial_state().await {
        Ok(pair) => pair,
        Err(err) => {
            tracing::warn!("vnkey-daemon unavailable at startup: {err}");
            (
                StatusViewState::default(),
                client.connection().subscribe_signals(),
            )
        }
    };

    if let Some((show_icon, show_lang)) = client.get_appearance_prefs().await {
        initial_view.show_status_icon = show_icon;
        initial_view.show_language_indicator = show_lang;
    }
    initial_view.fcitx5_vnkey_active = query_fcitx5_vnkey_active(client.connection()).await;
    let last_state = Arc::new(Mutex::new((
        icon_name_for_state(&initial_view),
        initial_view.tooltip_text(),
        sni_status_for_state(&initial_view),
    )));

    let view = Arc::new(Mutex::new(initial_view));
    let view_calls = Arc::clone(&view);
    let client_calls = client.clone();

    if let Some(mut calls_rx) = client.connection().take_incoming_calls().await {
        tokio::spawn(async move {
            while let Some(call) = calls_rx.recv().await {
                let mut guard = view_calls.lock().await;
                handle_sni_call(client_calls.connection(), &client_calls, &mut guard, &call).await;
            }
        });
    }

    let view_poll = Arc::clone(&view);
    let client_poll = client.clone();
    let last_poll = Arc::clone(&last_state);
    tokio::spawn(async move {
        let mut fcitx_poll = tokio::time::interval(Duration::from_millis(300));
        fcitx_poll.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            fcitx_poll.tick().await;
            let active = query_fcitx5_vnkey_active(client_poll.connection()).await;
            let changed = {
                let mut guard = view_poll.lock().await;
                if guard.fcitx5_vnkey_active == active {
                    false
                } else {
                    guard.fcitx5_vnkey_active = active;
                    true
                }
            };
            if changed {
                sync_and_emit_if_changed(client_poll.connection(), &view_poll, &last_poll).await;
            }
        }
    });

    loop {
        match sig_rx.recv().await {
            Ok(msg) => {
                let event = {
                    let mut guard = view.lock().await;
                    handle_bus_signal(&mut guard, &msg)
                };
                match event {
                    BusEvent::DaemonAppeared => {
                        {
                            let mut guard = view.lock().await;
                            let _ = resync_view(&client, &mut guard).await;
                        }
                        refresh_appearance_prefs(&client, &view).await;
                    }
                    BusEvent::StateChanged => {
                        refresh_appearance_prefs(&client, &view).await;
                    }
                    BusEvent::TrayWatcherAppeared
                        if register_with_watcher(client.connection())
                            .await
                            .unwrap_or(false) =>
                    {
                        emit_sni_refresh(client.connection()).await;
                    }
                    _ => {}
                }
                sync_and_emit_if_changed(client.connection(), &view, &last_state).await;
            }
            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                let mut guard = view.lock().await;
                let _ = resync_view(&client, &mut guard).await;
                drop(guard);
                sync_and_emit_if_changed(client.connection(), &view, &last_state).await;
            }
            Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
        }
    }
}
