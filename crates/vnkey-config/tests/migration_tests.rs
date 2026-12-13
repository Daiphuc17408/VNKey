//! Tests for schema versioning and v0 -> v1 migration in `vnkey-config`.

use vnkey_config::{
    CURRENT_SCHEMA_VERSION, ConfigError, ConfigMethod, parse_and_migrate, validate_config,
};

#[test]
fn migrates_v0_config_to_v1_while_preserving_user_values() {
    let v0_toml = r#"
[general]
enabled = true
default_language = "vi"
default_method = "vni"
start_with_session = false

[languages]
vi = true
en = true
ja = false
ko = false
zh = false
"#;

    let (migrated, from) = parse_and_migrate(v0_toml).unwrap();
    assert_eq!(from, Some(0));
    assert_eq!(migrated.schema_version, CURRENT_SCHEMA_VERSION);
    assert_eq!(migrated.general.default_method, ConfigMethod::Vni);
    assert!(!migrated.general.start_with_session);
    validate_config(&migrated).unwrap();
}

#[test]
fn rejects_newer_schema_version_without_downgrading() {
    let future_toml = r#"
schema_version = 99
[general]
enabled = true
"#;
    let err = parse_and_migrate(future_toml).unwrap_err();
    assert!(matches!(
        err,
        ConfigError::UnsupportedSchemaVersion {
            found: 99,
            max_supported: CURRENT_SCHEMA_VERSION
        }
    ));
}

#[test]
fn reports_migration_error_on_malformed_v0_fields() {
    let bad_v0 = r#"
[general]
enabled = "not-a-bool"
"#;
    let err = parse_and_migrate(bad_v0).unwrap_err();
    assert!(matches!(err, ConfigError::MigrationError { from: 0, .. }));
}
