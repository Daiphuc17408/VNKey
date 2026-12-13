//! XDG Base Directory resolution for VNKey configuration, data, and runtime paths.

use std::path::PathBuf;

/// XDG-compliant directory layout for VNKey.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VnkeyPaths {
    /// Configuration directory (`$XDG_CONFIG_HOME/vnkey` or `$HOME/.config/vnkey`).
    pub config_dir: PathBuf,
    /// Full path to the main configuration file (`config.toml`).
    pub config_file: PathBuf,
    /// Data directory (`$XDG_DATA_HOME/vnkey` or `$HOME/.local/share/vnkey`).
    pub data_dir: PathBuf,
    /// Optional runtime directory (`$XDG_RUNTIME_DIR/vnkey`).
    pub runtime_dir: Option<PathBuf>,
}

impl VnkeyPaths {
    /// Resolves VNKey paths from standard XDG environment variables.
    ///
    /// Returns `None` if neither `XDG_CONFIG_HOME`/`XDG_DATA_HOME` nor `HOME` is set.
    #[must_use]
    pub fn resolve_xdg() -> Option<Self> {
        let home = std::env::var_os("HOME").map(PathBuf::from);

        let config_base = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| home.as_ref().map(|h| h.join(".config")))?;

        let data_base = std::env::var_os("XDG_DATA_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| home.as_ref().map(|h| h.join(".local/share")))?;

        let runtime_dir = std::env::var_os("XDG_RUNTIME_DIR")
            .filter(|v| !v.is_empty())
            .map(|p| PathBuf::from(p).join("vnkey"));

        let config_dir = config_base.join("vnkey");
        let config_file = config_dir.join("config.toml");
        let data_dir = data_base.join("vnkey");

        Some(Self {
            config_dir,
            config_file,
            data_dir,
            runtime_dir,
        })
    }
}
