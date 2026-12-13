//! D-Bus client for `org.vnkey.Daemon1` with anti-race signal subscription.

use tokio::sync::broadcast;
use vnkey_dbus::{DbusConnection, DbusError, DbusMessage, DbusValue};

use crate::state::{DaemonSnapshot, SignalApplyResult, StateSignal, StatusViewState};

const DAEMON_BUS: &str = "org.vnkey.Daemon1";
const DAEMON_PATH: &str = "/org/vnkey/Daemon1";
const DAEMON_IFACE: &str = "org.vnkey.Daemon1";

/// Client handle communicating with `vnkey-daemon` strictly over D-Bus.
#[derive(Clone)]
pub struct DaemonClient {
    conn: DbusConnection,
}

impl DaemonClient {
    /// Wraps an existing [`DbusConnection`] and registers match rules for `StateChanged`
    /// and `NameOwnerChanged`.
    ///
    /// # Errors
    /// Returns [`DbusError`] if adding D-Bus match rules fails.
    pub async fn from_connection(conn: DbusConnection) -> Result<Self, DbusError> {
        conn.add_match("type='signal',interface='org.vnkey.Daemon1',member='StateChanged'")
            .await?;
        conn.add_match(
            "type='signal',sender='org.freedesktop.DBus',interface='org.freedesktop.DBus',member='NameOwnerChanged',arg0='org.vnkey.Daemon1'",
        )
        .await?;
        conn.add_match(
            "type='signal',sender='org.freedesktop.DBus',interface='org.freedesktop.DBus',member='NameOwnerChanged',arg0='org.kde.StatusNotifierWatcher'",
        )
        .await?;
        Ok(Self { conn })
    }

    /// Connects to an explicit D-Bus address (for tests) or the session bus (`None`).
    ///
    /// # Errors
    /// Returns [`DbusError`] if connecting fails.
    pub async fn connect(bus_address: Option<&str>) -> Result<Self, DbusError> {
        let conn = match bus_address {
            Some(addr) => DbusConnection::connect_address(addr).await?,
            None => DbusConnection::connect_session().await?,
        };
        Self::from_connection(conn).await
    }

    /// Returns the underlying [`DbusConnection`].
    #[must_use]
    pub const fn connection(&self) -> &DbusConnection {
        &self.conn
    }

    /// Subscribes to signals **before** calling `GetState("")`, reconciles any signals
    /// that arrived while `GetState` was in flight, and returns `(StatusViewState, Receiver)`.
    ///
    /// # Errors
    /// Returns [`DbusError`] if `GetState` fails or daemon is unavailable.
    pub async fn sync_initial_state(
        &self,
    ) -> Result<(StatusViewState, broadcast::Receiver<DbusMessage>), DbusError> {
        // Step 1: Subscribe BEFORE GetState to prevent missing concurrent StateChanged signals.
        let mut rx = self.conn.subscribe_signals();

        // Step 2: Fetch authoritative snapshot.
        let snap = self.get_state("").await?;
        let mut view = StatusViewState::default();
        view.apply_snapshot(snap);

        // Step 3: Reconcile any StateChanged signals queued while GetState was in flight.
        loop {
            match rx.try_recv() {
                Ok(msg) => {
                    if let Some(sig) = decode_state_changed(&msg)
                        && view.apply_signal(&sig) == SignalApplyResult::NeedsResync
                    {
                        let fresh = self.get_state("").await?;
                        view.apply_snapshot(fresh);
                    }
                }
                Err(broadcast::error::TryRecvError::Empty) => break,
                Err(broadcast::error::TryRecvError::Lagged(_)) => {
                    let fresh = self.get_state("").await?;
                    view.apply_snapshot(fresh);
                    break;
                }
                Err(broadcast::error::TryRecvError::Closed) => {
                    return Err(DbusError::Disconnected);
                }
            }
        }

        Ok((view, rx))
    }

    /// Calls `org.vnkey.Daemon1.GetState(context_id)`.
    ///
    /// # Errors
    /// Returns [`DbusError`] if the call fails or the reply is malformed.
    pub async fn get_state(&self, context_id: &str) -> Result<DaemonSnapshot, DbusError> {
        let reply = self
            .conn
            .call_method(
                DAEMON_BUS,
                DAEMON_PATH,
                DAEMON_IFACE,
                "GetState",
                vec![DbusValue::String(context_id.to_string())],
            )
            .await?;

        decode_snapshot(&reply.body)
    }

    /// Calls `org.vnkey.Daemon1.GetConfig()` and extracts `(show_status_icon, show_language_indicator)`.
    pub async fn get_appearance_prefs(&self) -> Option<(bool, bool)> {
        let reply = self
            .conn
            .call_method(
                DAEMON_BUS,
                DAEMON_PATH,
                DAEMON_IFACE,
                "GetConfig",
                Vec::new(),
            )
            .await
            .ok()?;
        let toml_str = reply.body.get(2).and_then(DbusValue::as_str)?;
        let (cfg, _) = vnkey_config::parse_and_migrate(toml_str).ok()?;
        Some((
            cfg.appearance.show_status_icon,
            cfg.appearance.show_language_indicator,
        ))
    }

    /// Calls `org.vnkey.Daemon1.GetVersion()`.
    ///
    /// # Errors
    /// Returns [`DbusError`] if the call fails.
    pub async fn get_version(&self) -> Result<(String, u32, String), DbusError> {
        let reply = self
            .conn
            .call_method(
                DAEMON_BUS,
                DAEMON_PATH,
                DAEMON_IFACE,
                "GetVersion",
                Vec::new(),
            )
            .await?;
        let ver = reply
            .body
            .first()
            .and_then(DbusValue::as_str)
            .ok_or_else(|| DbusError::Protocol("missing daemon version".into()))?
            .to_string();
        let proto = reply
            .body
            .get(1)
            .and_then(DbusValue::as_u32)
            .ok_or_else(|| DbusError::Protocol("missing protocol version".into()))?;
        let gen_id = reply
            .body
            .get(2)
            .and_then(DbusValue::as_str)
            .ok_or_else(|| DbusError::Protocol("missing generation_id".into()))?
            .to_string();
        Ok((ver, proto, gen_id))
    }

    /// Calls `org.vnkey.Daemon1.SetLanguage(context_id, lang, manual)`.
    ///
    /// # Errors
    /// Returns [`DbusError`] if validation or transport fails.
    pub async fn set_language(
        &self,
        context_id: &str,
        lang: &str,
        manual: bool,
    ) -> Result<(String, u64), DbusError> {
        let reply = self
            .conn
            .call_method(
                DAEMON_BUS,
                DAEMON_PATH,
                DAEMON_IFACE,
                "SetLanguage",
                vec![
                    DbusValue::String(context_id.to_string()),
                    DbusValue::String(lang.to_string()),
                    DbusValue::Bool(manual),
                ],
            )
            .await?;
        decode_version_pair(&reply.body)
    }

    /// Calls `org.vnkey.Daemon1.SetTypingMethod(context_id, method)`.
    ///
    /// # Errors
    /// Returns [`DbusError`] if validation or transport fails.
    pub async fn set_typing_method(
        &self,
        context_id: &str,
        method: &str,
    ) -> Result<(String, u64), DbusError> {
        let reply = self
            .conn
            .call_method(
                DAEMON_BUS,
                DAEMON_PATH,
                DAEMON_IFACE,
                "SetTypingMethod",
                vec![
                    DbusValue::String(context_id.to_string()),
                    DbusValue::String(method.to_string()),
                ],
            )
            .await?;
        decode_version_pair(&reply.body)
    }

    /// Calls `org.vnkey.Daemon1.SetEnabled(context_id, enabled)`.
    ///
    /// # Errors
    /// Returns [`DbusError`] if validation or transport fails.
    pub async fn set_enabled(
        &self,
        context_id: &str,
        enabled: bool,
    ) -> Result<(String, u64), DbusError> {
        let reply = self
            .conn
            .call_method(
                DAEMON_BUS,
                DAEMON_PATH,
                DAEMON_IFACE,
                "SetEnabled",
                vec![
                    DbusValue::String(context_id.to_string()),
                    DbusValue::Bool(enabled),
                ],
            )
            .await?;
        decode_version_pair(&reply.body)
    }
}

/// Decodes a `StateChanged` signal message if it matches `org.vnkey.Daemon1.StateChanged`.
#[must_use]
pub fn decode_state_changed(msg: &DbusMessage) -> Option<StateSignal> {
    if msg.interface.as_deref() != Some(DAEMON_IFACE)
        || msg.member.as_deref() != Some("StateChanged")
    {
        return None;
    }

    Some(StateSignal {
        generation_id: msg.body.first()?.as_str()?.to_string(),
        daemon_revision: msg.body.get(1)?.as_u64()?,
        scope: msg.body.get(2)?.as_str()?.to_string(),
        context_id: msg.body.get(3)?.as_str()?.to_string(),
        change_kind: msg.body.get(4)?.as_str()?.to_string(),
        active_language: msg.body.get(5)?.as_str()?.to_string(),
        vietnamese_method: msg.body.get(6)?.as_str()?.to_string(),
        enabled: msg.body.get(7)?.as_bool()?,
    })
}

fn decode_version_pair(body: &[DbusValue]) -> Result<(String, u64), DbusError> {
    let gen_id = body
        .first()
        .and_then(DbusValue::as_str)
        .ok_or_else(|| DbusError::Protocol("missing generation_id".into()))?
        .to_string();
    let rev = body
        .get(1)
        .and_then(DbusValue::as_u64)
        .ok_or_else(|| DbusError::Protocol("missing revision".into()))?;
    Ok((gen_id, rev))
}

fn decode_snapshot(body: &[DbusValue]) -> Result<DaemonSnapshot, DbusError> {
    let err = || DbusError::Protocol("malformed GetState snapshot".into());
    let enabled_languages = match body.get(9) {
        Some(DbusValue::Array { items, .. }) => items
            .iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect(),
        _ => return Err(err()),
    };

    Ok(DaemonSnapshot {
        generation_id: body
            .first()
            .and_then(DbusValue::as_str)
            .ok_or_else(err)?
            .to_string(),
        global_revision: body.get(1).and_then(DbusValue::as_u64).ok_or_else(err)?,
        context_revision: body.get(2).and_then(DbusValue::as_u64).ok_or_else(err)?,
        daemon_revision: body.get(3).and_then(DbusValue::as_u64).ok_or_else(err)?,
        global_enabled: body.get(4).and_then(DbusValue::as_bool).ok_or_else(err)?,
        active_language: body
            .get(5)
            .and_then(DbusValue::as_str)
            .ok_or_else(err)?
            .to_string(),
        vietnamese_method: body
            .get(6)
            .and_then(DbusValue::as_str)
            .ok_or_else(err)?
            .to_string(),
        context_enabled: body.get(7).and_then(DbusValue::as_bool).ok_or_else(err)?,
        manual_override: body.get(8).and_then(DbusValue::as_bool).ok_or_else(err)?,
        enabled_languages,
        default_language: body
            .get(10)
            .and_then(DbusValue::as_str)
            .ok_or_else(err)?
            .to_string(),
        default_typing_method: body
            .get(11)
            .and_then(DbusValue::as_str)
            .ok_or_else(err)?
            .to_string(),
    })
}
