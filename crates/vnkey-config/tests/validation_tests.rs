//! Tests for semantic validation rules in `vnkey-config`.

use vnkey_config::{
    AppProfileConfig, ConfigError, ConfigLanguage, ConfigMethod, VnkeyConfig, validate_config,
};

#[test]
fn rejects_disabled_default_language_and_disabled_profile_language() {
    let mut cfg = VnkeyConfig::default();
    cfg.languages.vi = false;
    cfg.general.default_language = ConfigLanguage::Vi;
    assert!(matches!(
        validate_config(&cfg),
        Err(ConfigError::ValidationError(_))
    ));

    let mut cfg2 = VnkeyConfig::default();
    cfg2.profiles.insert(
        "terminal".to_string(),
        AppProfileConfig {
            language: ConfigLanguage::Ja,
            method: None,
        },
    );
    assert!(matches!(
        validate_config(&cfg2),
        Err(ConfigError::ValidationError(_))
    ));
}

#[test]
fn rejects_empty_custom_rules_and_conflicting_shortcuts() {
    let mut cfg = VnkeyConfig::default();
    cfg.general.default_method = ConfigMethod::Custom;
    assert!(matches!(
        validate_config(&cfg),
        Err(ConfigError::ValidationError(_))
    ));

    let mut cfg2 = VnkeyConfig::default();
    cfg2.shortcuts.switch_language = Some("Ctrl+Shift+V".to_string());
    cfg2.shortcuts.switch_method = Some("Shift+Ctrl+V".to_string());
    assert!(matches!(
        validate_config(&cfg2),
        Err(ConfigError::ValidationError(_))
    ));

    let mut cfg3 = VnkeyConfig::default();
    cfg3.shortcuts.switch_language = Some("Ctrl+InvalidKey".to_string());
    assert!(matches!(
        validate_config(&cfg3),
        Err(ConfigError::ValidationError(_))
    ));
}

#[test]
fn macro_config_parses_and_validates() {
    let mut cfg = vnkey_config::VnkeyConfig::default();
    cfg.macros.insert("k".to_string(), "không".to_string());
    cfg.macros.insert("dc".to_string(), "được".to_string());
    assert!(vnkey_config::validate_config(&cfg).is_ok());

    let toml_text = toml::to_string(&cfg).expect("serialize");
    let (parsed, _) = vnkey_config::parse_and_migrate(&toml_text).expect("parse");
    assert_eq!(parsed.macros.get("k").map(String::as_str), Some("không"));

    let mut bad_ws = vnkey_config::VnkeyConfig::default();
    bad_ws
        .macros
        .insert("bad key".to_string(), "value".to_string());
    assert!(vnkey_config::validate_config(&bad_ws).is_err());

    let mut bad_empty = vnkey_config::VnkeyConfig::default();
    bad_empty.macros.insert("k".to_string(), String::new());
    assert!(vnkey_config::validate_config(&bad_empty).is_err());
}

#[test]
fn tone_style_and_english_auto_restore_toml_roundtrip_and_defaults() {
    use vnkey_config::ConfigToneStyle;

    // Backward-compatibility: v1.0 config without tone_style or english_auto_restore
    let v10_toml = toml::to_string_pretty(&VnkeyConfig::default())
        .expect("serialize")
        .lines()
        .filter(|l| !l.starts_with("tone_style") && !l.starts_with("english_auto_restore"))
        .collect::<Vec<_>>()
        .join("\n");
    let minimal = v10_toml.as_str();
    let (parsed_min, _) = vnkey_config::parse_and_migrate(minimal).expect("parse minimal");
    assert_eq!(parsed_min.typing.tone_style, ConfigToneStyle::New);
    assert!(parsed_min.typing.english_auto_restore);

    // Explicit round-trip with Old tone style and disabled english_auto_restore
    let mut cfg = VnkeyConfig::default();
    cfg.typing.tone_style = ConfigToneStyle::Old;
    cfg.typing.english_auto_restore = false;
    let toml_text = toml::to_string_pretty(&cfg).expect("serialize");
    let (parsed, _) = vnkey_config::parse_and_migrate(&toml_text).expect("parse");
    assert_eq!(parsed.typing.tone_style, ConfigToneStyle::Old);
    assert!(!parsed.typing.english_auto_restore);
}
