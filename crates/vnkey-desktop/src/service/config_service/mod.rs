//! Configuration serialization and D-Bus `GetConfig`/`UpdateConfig` service.

use vnkey_config::{VnkeyConfig, parse_and_migrate};

use crate::model::VersionStamp;
use crate::service::ServiceError;
use crate::service::daemon_client::DesktopDaemonClient;

/// Reads and writes [`VnkeyConfig`] exclusively through `vnkey-daemon` D-Bus APIs.
#[derive(Clone)]
pub struct ConfigService {
    client: DesktopDaemonClient,
}

impl ConfigService {
    /// Wraps a [`DesktopDaemonClient`].
    #[must_use]
    pub const fn new(client: DesktopDaemonClient) -> Self {
        Self { client }
    }

    /// Fetches the authoritative [`VnkeyConfig`] and its [`VersionStamp`] via `GetConfig`.
    ///
    /// # Errors
    /// Returns [`ServiceError`] on transport or TOML parse failure.
    pub async fn fetch_config(&self) -> Result<(VersionStamp, VnkeyConfig), ServiceError> {
        let (version, toml_str) = self.client.get_config_raw().await?;
        let (cfg, _) = parse_and_migrate(&toml_str)
            .map_err(|e| ServiceError::InvalidConfiguration(e.to_string()))?;
        Ok((version, cfg))
    }

    /// Submits an optimistic-concurrency `UpdateConfig` request to the daemon.
    ///
    /// # Errors
    /// Returns [`ServiceError::StaleRevision`], [`ServiceError::PersistenceFailed`], or
    /// [`ServiceError::InvalidConfiguration`] when rejected.
    pub async fn update_config(
        &self,
        expected: &VersionStamp,
        config: &VnkeyConfig,
    ) -> Result<VersionStamp, ServiceError> {
        let toml_str = toml::to_string_pretty(config)
            .map_err(|e| ServiceError::InvalidConfiguration(e.to_string()))?;
        self.client.update_config_raw(expected, &toml_str).await
    }
}
