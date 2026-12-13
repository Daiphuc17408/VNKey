//! Schema version checking and safe migration from older TOML schemas.

use toml::Value;

use crate::error::ConfigError;
use crate::model::{CURRENT_SCHEMA_VERSION, VnkeyConfig};

/// Parses raw TOML and migrates older schemas (`v0`) to [`CURRENT_SCHEMA_VERSION`] (`v1`).
///
/// Never silently downgrades a configuration whose `schema_version` exceeds
/// [`CURRENT_SCHEMA_VERSION`]. Returns `(config, migrated_from_version)`.
///
/// # Errors
/// Returns [`ConfigError::ParseError`], [`ConfigError::UnsupportedSchemaVersion`],
/// or [`ConfigError::MigrationError`].
pub fn parse_and_migrate(raw: &str) -> Result<(VnkeyConfig, Option<u32>), ConfigError> {
    if raw.trim().is_empty() {
        return Err(ConfigError::MigrationError {
            from: 0,
            to: CURRENT_SCHEMA_VERSION,
            reason: "configuration file is empty".to_string(),
        });
    }

    let mut value: Value = toml::from_str(raw)?;
    let table = value
        .as_table_mut()
        .ok_or_else(|| ConfigError::MigrationError {
            from: 0,
            to: CURRENT_SCHEMA_VERSION,
            reason: "root TOML value must be a table".to_string(),
        })?;

    let found_version: u32 = match table.get("schema_version") {
        Some(v) => {
            let num = v.as_integer().ok_or_else(|| ConfigError::MigrationError {
                from: 0,
                to: CURRENT_SCHEMA_VERSION,
                reason: "schema_version must be a positive integer".to_string(),
            })?;
            u32::try_from(num).map_err(|_| ConfigError::MigrationError {
                from: 0,
                to: CURRENT_SCHEMA_VERSION,
                reason: format!("invalid schema_version value: {num}"),
            })?
        }
        None => 0,
    };

    if found_version > CURRENT_SCHEMA_VERSION {
        return Err(ConfigError::UnsupportedSchemaVersion {
            found: found_version,
            max_supported: CURRENT_SCHEMA_VERSION,
        });
    }

    if found_version == CURRENT_SCHEMA_VERSION {
        let config: VnkeyConfig = value.try_into()?;
        return Ok((config, None));
    }

    // Migrate v0 -> v1: fill missing v1 sections with defaults while preserving v0 keys.
    let defaults_val = Value::try_from(VnkeyConfig::default())?;
    let default_table = defaults_val
        .as_table()
        .ok_or_else(|| ConfigError::MigrationError {
            from: found_version,
            to: CURRENT_SCHEMA_VERSION,
            reason: "internal default table error".to_string(),
        })?;

    table.insert(
        "schema_version".to_string(),
        Value::Integer(i64::from(CURRENT_SCHEMA_VERSION)),
    );

    for (key, default_section) in default_table {
        if !table.contains_key(key) {
            table.insert(key.clone(), default_section.clone());
        } else if let (Some(existing_sub), Some(default_sub)) = (
            table.get_mut(key).and_then(Value::as_table_mut),
            default_section.as_table(),
        ) {
            for (sub_k, sub_v) in default_sub {
                if !existing_sub.contains_key(sub_k) {
                    existing_sub.insert(sub_k.clone(), sub_v.clone());
                }
            }
        }
    }

    let migrated: VnkeyConfig =
        value
            .try_into()
            .map_err(|e: toml::de::Error| ConfigError::MigrationError {
                from: found_version,
                to: CURRENT_SCHEMA_VERSION,
                reason: e.to_string(),
            })?;

    Ok((migrated, Some(found_version)))
}
