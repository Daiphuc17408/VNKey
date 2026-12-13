//! Anti-race initial sync, `NameOwnerChanged` classification, and reconnect logic.

use tokio::sync::broadcast;
use vnkey_config::VnkeyConfig;
use vnkey_dbus::{DbusMessage, DbusValue};

use crate::model::{DaemonRuntimeSummary, VersionStamp};
use crate::service::ServiceError;
use crate::service::config_service::ConfigService;
use crate::service::daemon_client::{
    DesktopDaemonClient, StateChangedPayload, decode_state_changed,
};

/// Result of classifying a D-Bus signal for the desktop controller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BusNotification {
    /// Daemon disappeared from the bus.
    DaemonDisconnected,
    /// Daemon appeared or restarted on the bus; caller must resync full state/config.
    DaemonRestarted,
    /// Incremental `StateChanged` signal from daemon.
    StateChanged(StateChangedPayload),
    /// Unrelated D-Bus signal.
    Ignored,
}

/// Complete initial snapshot retrieved with anti-race signal subscription.
#[derive(Debug, Clone)]
pub struct InitialSyncData {
    /// Daemon crate version from `GetVersion`.
    pub daemon_version: String,
    /// Protocol version from `GetVersion`.
    pub protocol_version: u32,
    /// Runtime summary from `GetState("")`.
    pub runtime: DaemonRuntimeSummary,
    /// Authoritative configuration from `GetConfig`.
    pub config: VnkeyConfig,
    /// Authoritative version stamp matching `config`.
    pub config_version: VersionStamp,
}

/// Manages D-Bus connection lifecycle and anti-race synchronization.
#[derive(Clone)]
pub struct ConnectionManager {
    client: DesktopDaemonClient,
    config_service: ConfigService,
}

impl ConnectionManager {
    /// Connects to an explicit D-Bus address (for tests) or the session bus (`None`).
    ///
    /// # Errors
    /// Returns [`ServiceError`] if connecting fails.
    pub async fn connect(bus_address: Option<&str>) -> Result<Self, ServiceError> {
        let client = DesktopDaemonClient::connect(bus_address).await?;
        let config_service = ConfigService::new(client.clone());
        Ok(Self {
            client,
            config_service,
        })
    }

    /// Returns a reference to the underlying [`DesktopDaemonClient`].
    #[must_use]
    pub const fn client(&self) -> &DesktopDaemonClient {
        &self.client
    }

    /// Returns a reference to the [`ConfigService`].
    #[must_use]
    pub const fn config_service(&self) -> &ConfigService {
        &self.config_service
    }

    /// Subscribes to `StateChanged` **before** calling `GetVersion`, `GetState("")`, and
    /// `GetConfig()`, then reconciles any signals received while those calls were in flight.
    ///
    /// # Errors
    /// Returns [`ServiceError`] if daemon is unavailable or protocol version mismatches.
    pub async fn sync_initial(
        &self,
    ) -> Result<(InitialSyncData, broadcast::Receiver<DbusMessage>), ServiceError> {
        // Step 1: Subscribe BEFORE reading state/config to prevent missing concurrent signals.
        let mut rx = self.client.subscribe_signals();

        // Step 2: Validate protocol version and fetch initial snapshot + config.
        let (daemon_version, protocol_version, _gen_id) = self.client.get_version().await?;
        let mut runtime = self.client.get_global_state().await?;
        runtime.daemon_version = daemon_version.clone();
        runtime.protocol_version = protocol_version;
        let (mut config_version, mut config) = self.config_service.fetch_config().await?;

        // Step 3: Reconcile any signals queued while initial retrieval was in flight.
        let mut need_resync = runtime.version != config_version;
        loop {
            match rx.try_recv() {
                Ok(msg) => {
                    if let Some(sig) = decode_state_changed(&msg)
                        && (sig.version.generation_id != config_version.generation_id
                            || sig.version.revision > config_version.revision)
                    {
                        need_resync = true;
                    }
                }
                Err(broadcast::error::TryRecvError::Empty) => break,
                Err(broadcast::error::TryRecvError::Lagged(_)) => {
                    need_resync = true;
                    break;
                }
                Err(broadcast::error::TryRecvError::Closed) => {
                    return Err(ServiceError::DaemonUnavailable);
                }
            }
        }

        if need_resync {
            let mut fresh_runtime = self.client.get_global_state().await?;
            fresh_runtime.daemon_version = daemon_version.clone();
            fresh_runtime.protocol_version = protocol_version;
            let (fresh_ver, fresh_cfg) = self.config_service.fetch_config().await?;
            runtime = fresh_runtime;
            config_version = fresh_ver;
            config = fresh_cfg;
        }

        Ok((
            InitialSyncData {
                daemon_version,
                protocol_version,
                runtime,
                config,
                config_version,
            },
            rx,
        ))
    }

    /// Classifies an incoming D-Bus signal message.
    #[must_use]
    pub fn classify_signal(msg: &DbusMessage) -> BusNotification {
        if msg.interface.as_deref() == Some("org.freedesktop.DBus")
            && msg.member.as_deref() == Some("NameOwnerChanged")
            && msg.body.first().and_then(DbusValue::as_str) == Some("org.vnkey.Daemon1")
        {
            let new_owner = msg.body.get(2).and_then(DbusValue::as_str).unwrap_or("");
            if new_owner.is_empty() {
                return BusNotification::DaemonDisconnected;
            }
            return BusNotification::DaemonRestarted;
        }

        if let Some(payload) = decode_state_changed(msg) {
            return BusNotification::StateChanged(payload);
        }

        BusNotification::Ignored
    }
}
