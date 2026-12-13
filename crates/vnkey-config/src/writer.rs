//! Atomic TOML configuration writer with temp-file cleanup, backup, and lock guard.

use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use crate::error::ConfigError;
use crate::model::VnkeyConfig;
use crate::validator::validate_config;

/// RAII lock-file guard preventing concurrent intra-host writes to the same config file.
///
/// Note: Advisory lock files detect concurrent VNKey writers on the same local filesystem;
/// distributed/NFS locking is outside scope.
struct LockGuard {
    lock_path: PathBuf,
}

impl LockGuard {
    fn acquire(target: &Path) -> Result<Self, ConfigError> {
        let mut lock_name = target
            .file_name()
            .map(|n| n.to_os_string())
            .unwrap_or_default();
        lock_name.push(".lock");
        let lock_path = target.with_file_name(lock_name);

        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&lock_path)
        {
            Ok(mut f) => {
                let _ = writeln!(f, "pid={}", std::process::id());
                Ok(Self { lock_path })
            }
            Err(err) if err.kind() == ErrorKind::AlreadyExists => {
                Err(ConfigError::ConcurrentWriteLock { path: lock_path })
            }
            Err(err) => Err(ConfigError::IoError {
                path: lock_path,
                source: err,
            }),
        }
    }
}

impl Drop for LockGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.lock_path);
    }
}

/// Validates and atomically writes `config` to `path`.
///
/// Sequence:
/// 1. Validate `config`.
/// 2. Ensure parent directory exists.
/// 3. Acquire local `.lock` guard.
/// 4. Serialize to TOML and write to a temp file in the **same directory** (same filesystem).
/// 5. `flush()` + `sync_all()`.
/// 6. Backup existing file to `.bak` (best-effort) and atomically `rename` temp file to `path`.
/// 7. Clean up temp file on any error so original config is never corrupted.
///
/// # Errors
/// Returns [`ConfigError`] on validation, serialization, lock, or I/O failure.
pub fn save_config_atomic(path: &Path, config: &VnkeyConfig) -> Result<(), ConfigError> {
    validate_config(config)?;

    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| ConfigError::IoError {
            path: parent.to_path_buf(),
            source: e,
        })?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
        }
    }

    let _lock = LockGuard::acquire(path)?;
    let serialized = toml::to_string_pretty(config)?;

    let mut tmp_name = path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    tmp_name.push(format!(".tmp.{}", std::process::id()));
    let tmp_path = path.with_file_name(tmp_name);

    let write_res = write_and_sync(&tmp_path, serialized.as_bytes());
    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }

    // Create a `.bak` recovery copy of the previous valid config if it exists.
    if path.exists() {
        let mut bak_name = path
            .file_name()
            .map(|n| n.to_os_string())
            .unwrap_or_default();
        bak_name.push(".bak");
        let bak_path = path.with_file_name(bak_name);
        if let Err(err) = fs::copy(path, &bak_path) {
            let _ = fs::remove_file(&tmp_path);
            return Err(ConfigError::IoError {
                path: bak_path,
                source: err,
            });
        }
    }

    if let Err(err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(ConfigError::IoError {
            path: path.to_path_buf(),
            source: err,
        });
    }

    Ok(())
}

fn write_and_sync(tmp_path: &Path, bytes: &[u8]) -> Result<(), ConfigError> {
    let mut file: File = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(tmp_path)
        .map_err(|e| ConfigError::IoError {
            path: tmp_path.to_path_buf(),
            source: e,
        })?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(fs::Permissions::from_mode(0o600))
            .map_err(|e| ConfigError::IoError {
                path: tmp_path.to_path_buf(),
                source: e,
            })?;
    }

    file.write_all(bytes).map_err(|e| ConfigError::IoError {
        path: tmp_path.to_path_buf(),
        source: e,
    })?;
    file.flush().map_err(|e| ConfigError::IoError {
        path: tmp_path.to_path_buf(),
        source: e,
    })?;
    file.sync_all().map_err(|e| ConfigError::IoError {
        path: tmp_path.to_path_buf(),
        source: e,
    })?;

    Ok(())
}
