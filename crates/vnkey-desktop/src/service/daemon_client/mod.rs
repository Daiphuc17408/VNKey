//! D-Bus client reusing `vnkey-dbus` for `org.vnkey.Daemon1`.

use tokio::sync::broadcast;
use vnkey_dbus::{DbusConnection, DbusMessage, DbusValue};

use crate::model::{DaemonRuntimeSummary, VersionStamp};
use crate::service::ServiceError;

const DAEMON_BUS: &str = "org.vnkey.Daemon1";
const DAEMON_PATH: &str = "/org/vnkey/Daemon1";
const DAEMON_IFACE: &str = "org.vnkey.Daemon1";

/// Expected D-Bus protocol version of `org.vnkey.Daemon1`.
pub const EXPECTED_PROTOCOL_VERSION: u32 = 1;

/// Decoded `StateChanged` signal from `org.vnkey.Daemon1`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateChangedPayload {
    /// Version stamp emitted by daemon.
    pub version: VersionStamp,
    /// `"global"` or `"context"`.
    pub scope: String,
    /// Context ID (`""` for global).
    pub context_id: String,
    /// Change kind (`"config_updated"`, `"language_changed"`, etc.).
    pub change_kind: String,
    /// Active language code.
    pub active_language: String,
    /// Active Vietnamese typing method.
    pub vietnamese_method: String,
    /// Enabled flag.
    pub enabled: bool,
}

/// D-Bus client handle communicating strictly with `vnkey-daemon`.
#[derive(Clone)]
pub struct DesktopDaemonClient {
    conn: DbusConnection,
}

impl DesktopDaemonClient {
    /// Connects to an explicit D-Bus address (for tests) or the session bus (`None`).
    ///
    /// # Errors
    /// Returns [`ServiceError`] if connecting or registering signal match rules fails.
    pub async fn connect(bus_address: Option<&str>) -> Result<Self, ServiceError> {
        let conn = match bus_address {
            Some(addr) => DbusConnection::connect_address(addr).await?,
            None => DbusConnection::connect_session().await?,
        };
        Self::from_connection(conn).await
    }

    /// Wraps an existing [`DbusConnection`] and registers `StateChanged` and `NameOwnerChanged` matches.
    ///
    /// # Errors
    /// Returns [`ServiceError`] if adding match rules fails.
    pub async fn from_connection(conn: DbusConnection) -> Result<Self, ServiceError> {
        conn.add_match("type='signal',interface='org.vnkey.Daemon1',member='StateChanged'")
            .await?;
        conn.add_match(
            "type='signal',sender='org.freedesktop.DBus',interface='org.freedesktop.DBus',member='NameOwnerChanged',arg0='org.vnkey.Daemon1'",
        )
        .await?;
        Ok(Self { conn })
    }

    /// Subscribes to raw incoming D-Bus signals.
    #[must_use]
    pub fn subscribe_signals(&self) -> broadcast::Receiver<DbusMessage> {
        self.conn.subscribe_signals()
    }

    /// Calls `GetVersion()` and validates [`EXPECTED_PROTOCOL_VERSION`].
    ///
    /// # Errors
    /// Returns [`ServiceError::ProtocolMismatch`] if protocol versions do not match.
    pub async fn get_version(&self) -> Result<(String, u32, String), ServiceError> {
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
        let crate_ver = reply
            .body
            .first()
            .and_then(DbusValue::as_str)
            .ok_or_else(|| ServiceError::Protocol("missing crate version".into()))?
            .to_string();
        let proto = reply
            .body
            .get(1)
            .and_then(DbusValue::as_u32)
            .ok_or_else(|| ServiceError::Protocol("missing protocol version".into()))?;
        let gen_id = reply
            .body
            .get(2)
            .and_then(DbusValue::as_str)
            .ok_or_else(|| ServiceError::Protocol("missing generation_id".into()))?
            .to_string();

        if proto != EXPECTED_PROTOCOL_VERSION {
            return Err(ServiceError::ProtocolMismatch {
                expected: EXPECTED_PROTOCOL_VERSION,
                actual: proto,
            });
        }
        Ok((crate_ver, proto, gen_id))
    }

    /// Calls `GetState("")` for the global daemon runtime summary.
    ///
    /// # Errors
    /// Returns [`ServiceError`] if the daemon is unreachable or reply is malformed.
    pub async fn get_global_state(&self) -> Result<DaemonRuntimeSummary, ServiceError> {
        let reply = self
            .conn
            .call_method(
                DAEMON_BUS,
                DAEMON_PATH,
                DAEMON_IFACE,
                "GetState",
                vec![DbusValue::String(String::new())],
            )
            .await?;
        decode_runtime_summary(&reply.body)
    }

    /// Calls `GetConfig()` and returns `(VersionStamp, toml_string)`.
    ///
    /// # Errors
    /// Returns [`ServiceError`] if the call fails or reply is malformed.
    pub async fn get_config_raw(&self) -> Result<(VersionStamp, String), ServiceError> {
        let reply = self
            .conn
            .call_method(
                DAEMON_BUS,
                DAEMON_PATH,
                DAEMON_IFACE,
                "GetConfig",
                Vec::new(),
            )
            .await?;
        let gen_id = reply
            .body
            .first()
            .and_then(DbusValue::as_str)
            .ok_or_else(|| ServiceError::Protocol("missing generation_id in GetConfig".into()))?
            .to_string();
        let revision = reply
            .body
            .get(1)
            .and_then(DbusValue::as_u64)
            .ok_or_else(|| ServiceError::Protocol("missing revision in GetConfig".into()))?;
        let toml_str = reply
            .body
            .get(2)
            .and_then(DbusValue::as_str)
            .ok_or_else(|| ServiceError::Protocol("missing toml in GetConfig".into()))?
            .to_string();
        Ok((
            VersionStamp {
                generation_id: gen_id,
                revision,
            },
            toml_str,
        ))
    }

    /// Calls `UpdateConfig(expected_generation_id, expected_revision, toml_config)`.
    ///
    /// # Errors
    /// Returns [`ServiceError::StaleRevision`], [`ServiceError::PersistenceFailed`], or
    /// [`ServiceError::InvalidConfiguration`] when rejected by daemon.
    pub async fn update_config_raw(
        &self,
        expected: &VersionStamp,
        toml_config: &str,
    ) -> Result<VersionStamp, ServiceError> {
        let reply = self
            .conn
            .call_method(
                DAEMON_BUS,
                DAEMON_PATH,
                DAEMON_IFACE,
                "UpdateConfig",
                vec![
                    DbusValue::String(expected.generation_id.clone()),
                    DbusValue::Uint64(expected.revision),
                    DbusValue::String(toml_config.to_string()),
                ],
            )
            .await?;
        decode_version_reply(&reply.body)
    }
}

/// Decodes a `StateChanged` signal from `org.vnkey.Daemon1`.
#[must_use]
pub fn decode_state_changed(msg: &DbusMessage) -> Option<StateChangedPayload> {
    if msg.interface.as_deref() != Some(DAEMON_IFACE)
        || msg.member.as_deref() != Some("StateChanged")
    {
        return None;
    }
    Some(StateChangedPayload {
        version: VersionStamp {
            generation_id: msg.body.first().and_then(DbusValue::as_str)?.to_string(),
            revision: msg.body.get(1).and_then(DbusValue::as_u64)?,
        },
        scope: msg.body.get(2).and_then(DbusValue::as_str)?.to_string(),
        context_id: msg.body.get(3).and_then(DbusValue::as_str)?.to_string(),
        change_kind: msg.body.get(4).and_then(DbusValue::as_str)?.to_string(),
        active_language: msg.body.get(5).and_then(DbusValue::as_str)?.to_string(),
        vietnamese_method: msg.body.get(6).and_then(DbusValue::as_str)?.to_string(),
        enabled: msg.body.get(7).and_then(DbusValue::as_bool)?,
    })
}

fn decode_version_reply(body: &[DbusValue]) -> Result<VersionStamp, ServiceError> {
    let gen_id = body
        .first()
        .and_then(DbusValue::as_str)
        .ok_or_else(|| ServiceError::Protocol("missing generation_id".into()))?
        .to_string();
    let revision = body
        .get(1)
        .and_then(DbusValue::as_u64)
        .ok_or_else(|| ServiceError::Protocol("missing revision".into()))?;
    Ok(VersionStamp {
        generation_id: gen_id,
        revision,
    })
}

fn decode_runtime_summary(body: &[DbusValue]) -> Result<DaemonRuntimeSummary, ServiceError> {
    let generation_id = body
        .first()
        .and_then(DbusValue::as_str)
        .ok_or_else(|| ServiceError::Protocol("missing generation_id".into()))?
        .to_string();
    let daemon_revision = body
        .get(3)
        .and_then(DbusValue::as_u64)
        .ok_or_else(|| ServiceError::Protocol("missing daemon_revision".into()))?;
    let enabled = body
        .get(4)
        .and_then(DbusValue::as_bool)
        .ok_or_else(|| ServiceError::Protocol("missing enabled".into()))?;
    let active_language = body
        .get(5)
        .and_then(DbusValue::as_str)
        .ok_or_else(|| ServiceError::Protocol("missing active_language".into()))?
        .to_string();
    let vietnamese_method = body
        .get(6)
        .and_then(DbusValue::as_str)
        .ok_or_else(|| ServiceError::Protocol("missing vietnamese_method".into()))?
        .to_string();

    let enabled_languages = match body.get(9) {
        Some(DbusValue::Array { items, .. }) => items
            .iter()
            .filter_map(DbusValue::as_str)
            .map(ToString::to_string)
            .collect(),
        _ => return Err(ServiceError::Protocol("missing enabled_languages".into())),
    };

    Ok(DaemonRuntimeSummary {
        version: VersionStamp {
            generation_id,
            revision: daemon_revision,
        },
        daemon_version: env!("CARGO_PKG_VERSION").to_string(),
        protocol_version: EXPECTED_PROTOCOL_VERSION,
        enabled,
        active_language,
        vietnamese_method,
        enabled_languages,
    })
}
