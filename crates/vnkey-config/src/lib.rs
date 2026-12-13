//! `vnkey-config`: TOML configuration, schema migration, validation, and atomic persistence.

#![warn(missing_docs)]

pub mod defaults;
pub mod error;
pub mod loader;
pub mod migration;
pub mod model;
pub mod paths;
pub mod validator;
pub mod writer;

pub use error::ConfigError;
pub use loader::{LoadResult, load_config};
pub use migration::parse_and_migrate;
pub use model::{
    AppProfileConfig, AppearanceConfig, BackspaceMode, CURRENT_SCHEMA_VERSION, ColorScheme,
    ConfigLanguage, ConfigMethod, ConfigNormalization, ConfigToneStyle, CustomTypingRulesConfig,
    GeneralConfig, LanguagesConfig, ShortcutsConfig, TypingConfig, VnkeyConfig,
};
pub use paths::VnkeyPaths;
pub use validator::{extract_shortcut_bindings, validate_config};
pub use writer::save_config_atomic;
