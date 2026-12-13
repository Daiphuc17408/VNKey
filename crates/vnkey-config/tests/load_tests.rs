//! Tests for loading valid, missing, malformed, and invalid TOML configurations.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use vnkey_config::{ConfigError, VnkeyConfig, load_config};

fn temp_file(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!(
        "vnkey_load_{name}_{}_{nanos}.toml",
        std::process::id()
    ))
}

#[test]
fn loads_default_when_missing_and_valid_repo_default_toml() {
    let missing = temp_file("missing");
    let res = load_config(&missing).unwrap();
    assert!(res.used_default_for_missing);
    assert_eq!(res.config, VnkeyConfig::default());

    let repo_default = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("config/default.toml");
    let loaded = load_config(&repo_default).unwrap();
    assert!(!loaded.used_default_for_missing);
    assert_eq!(loaded.config, VnkeyConfig::default());
}

#[test]
fn rejects_empty_syntax_error_truncated_unknown_field_and_invalid_enum() {
    let cases = [
        ("empty", ""),
        ("syntax", "schema_version = 1\n[general\nenabled = true"),
        ("truncated", "schema_version = 1\n[general]\nenabled = "),
        (
            "unknown_field",
            &format!(
                "{}\nunknown_key = 42\n",
                toml::to_string(&VnkeyConfig::default()).unwrap()
            ),
        ),
        (
            "invalid_enum",
            &toml::to_string(&VnkeyConfig::default())
                .unwrap()
                .replace("default_method = \"telex\"", "default_method = \"magic\""),
        ),
    ];

    for (label, content) in cases {
        let p = temp_file(label);
        std::fs::write(&p, content).unwrap();
        let err = load_config(&p).unwrap_err();
        let _ = std::fs::remove_file(&p);
        match label {
            "empty" => assert!(matches!(err, ConfigError::MigrationError { .. })),
            _ => assert!(matches!(err, ConfigError::ParseError(_))),
        }
    }
}
