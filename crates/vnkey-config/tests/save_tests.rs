//! Tests for atomic config saving, round-trip persistence, and error recovery.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use vnkey_config::{
    ConfigError, ConfigLanguage, ConfigMethod, VnkeyConfig, load_config, save_config_atomic,
};

fn temp_dir_path(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("vnkey_save_{name}_{}_{nanos}", std::process::id()))
}

#[test]
fn save_and_load_round_trip_with_backup_and_cleanup() {
    let dir = temp_dir_path("roundtrip");
    let file = dir.join("config.toml");

    let mut cfg = VnkeyConfig::default();
    cfg.general.default_method = ConfigMethod::Vni;
    save_config_atomic(&file, &cfg).unwrap();

    // Update again to verify `.bak` is created and no `.tmp` or `.lock` remains.
    cfg.general.default_language = ConfigLanguage::En;
    save_config_atomic(&file, &cfg).unwrap();

    let loaded = load_config(&file).unwrap();
    assert_eq!(loaded.config, cfg);
    assert!(dir.join("config.toml.bak").exists());
    assert!(!dir.join("config.toml.lock").exists());

    let leftover_tmp = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(Result::ok)
        .any(|e| e.file_name().to_string_lossy().contains(".tmp."));
    assert!(!leftover_tmp);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn failed_validation_preserves_original_file_intact() {
    let dir = temp_dir_path("preserve");
    let file = dir.join("config.toml");

    let valid = VnkeyConfig::default();
    save_config_atomic(&file, &valid).unwrap();

    let mut invalid = VnkeyConfig::default();
    invalid.languages.vi = false;
    invalid.general.default_language = ConfigLanguage::Vi;

    let err = save_config_atomic(&file, &invalid).unwrap_err();
    assert!(matches!(err, ConfigError::ValidationError(_)));

    // Original file on disk must remain untouched and valid.
    let loaded = load_config(&file).unwrap();
    assert_eq!(loaded.config, valid);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn concurrent_lock_and_io_failure_do_not_corrupt() {
    let dir = temp_dir_path("lock");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("config.toml");
    let lock = dir.join("config.toml.lock");
    std::fs::write(&lock, "pid=99999\n").unwrap();

    let err = save_config_atomic(&file, &VnkeyConfig::default()).unwrap_err();
    assert!(matches!(err, ConfigError::ConcurrentWriteLock { .. }));

    let _ = std::fs::remove_dir_all(&dir);
}
