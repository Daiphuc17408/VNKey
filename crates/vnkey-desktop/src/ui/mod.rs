//! UI layer for `vnkey-desktop` (GTK4 + Libadwaita isolated behind `gtk4-ui`).

/// Canonical desktop application ID.
pub const APP_ID: &str = "org.vnkey.Desktop";

#[cfg(feature = "gtk4-ui")]
pub mod gtk;
