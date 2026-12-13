//! Synchronized local view state for `vnkey-status` (never authoritative).

/// Snapshot of daemon state decoded from `org.vnkey.Daemon1.GetState`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DaemonSnapshot {
    /// Current daemon generation ID.
    pub generation_id: String,
    /// Global state revision.
    pub global_revision: u64,
    /// Context state revision.
    pub context_revision: u64,
    /// Monotonic daemon revision within `generation_id`.
    pub daemon_revision: u64,
    /// Global enabled flag.
    pub global_enabled: bool,
    /// Active language code (`"VN"`, `"EN"`, ...).
    pub active_language: String,
    /// Preserved Vietnamese typing method (`"Telex"`, `"VNI"`, `"VIQR"`, `"Custom"`).
    pub vietnamese_method: String,
    /// Context enabled flag.
    pub context_enabled: bool,
    /// Manual override flag.
    pub manual_override: bool,
    /// Enabled language codes.
    pub enabled_languages: Vec<String>,
    /// Global default language code.
    pub default_language: String,
    /// Global default typing method.
    pub default_typing_method: String,
}

/// Decoded `StateChanged` signal payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateSignal {
    /// Daemon generation ID.
    pub generation_id: String,
    /// New daemon revision.
    pub daemon_revision: u64,
    /// Scope (`"global"` or `"context"`).
    pub scope: String,
    /// Target context ID (empty for global).
    pub context_id: String,
    /// Change kind.
    pub change_kind: String,
    /// Active language code.
    pub active_language: String,
    /// Vietnamese typing method.
    pub vietnamese_method: String,
    /// Enabled state.
    pub enabled: bool,
}

/// Outcome of applying a `StateChanged` signal to [`StatusViewState`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignalApplyResult {
    /// Signal was applied cleanly in-order.
    Applied,
    /// Signal was older or already covered by snapshot.
    IgnoredStale,
    /// Generation changed or revision skipped; client must re-fetch full snapshot.
    NeedsResync,
}

/// Client-side status view synchronized with `vnkey-daemon`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusViewState {
    /// Whether `org.vnkey.Daemon1` is currently reachable.
    pub daemon_available: bool,
    /// `true` if local view may be stale and is awaiting snapshot resync.
    pub stale: bool,
    /// Last known daemon generation ID.
    pub generation_id: Option<String>,
    /// Last known daemon revision within `generation_id`.
    pub daemon_revision: u64,
    /// Displayed language code (`"VN"`, `"EN"`, ...).
    pub active_language: String,
    /// Displayed Vietnamese typing method.
    pub vietnamese_method: String,
    /// Whether VNKey is enabled.
    pub enabled: bool,
    /// Enabled languages from daemon.
    pub enabled_languages: Vec<String>,
    /// Whether Fcitx5 currently has `vnkey` active (`None` if Fcitx5 is unobserved).
    pub fcitx5_vnkey_active: Option<bool>,
    /// Whether the tray status icon should be visible (`Active` vs `Passive`).
    pub show_status_icon: bool,
    /// Whether the tray icon should display the active language badge (`VN`, `EN`, ...).
    pub show_language_indicator: bool,
}

impl Default for StatusViewState {
    fn default() -> Self {
        Self {
            daemon_available: false,
            stale: true,
            generation_id: None,
            daemon_revision: 0,
            active_language: "VN".to_string(),
            vietnamese_method: "Telex".to_string(),
            enabled: false,
            enabled_languages: vec!["VN".to_string(), "EN".to_string()],
            fcitx5_vnkey_active: None,
            show_status_icon: true,
            show_language_indicator: true,
        }
    }
}

impl StatusViewState {
    /// Replaces local view with an authoritative [`DaemonSnapshot`].
    pub fn apply_snapshot(&mut self, snap: DaemonSnapshot) {
        self.daemon_available = true;
        self.stale = false;
        self.generation_id = Some(snap.generation_id);
        self.daemon_revision = snap.daemon_revision;
        self.active_language = snap.active_language;
        self.vietnamese_method = snap.vietnamese_method;
        self.enabled = snap.global_enabled;
        self.enabled_languages = snap.enabled_languages;
    }

    /// Marks the view as unavailable/stale when daemon disappears on D-Bus.
    pub fn mark_unavailable(&mut self) {
        self.daemon_available = false;
        self.stale = true;
    }

    /// Reconciles an incoming [`StateSignal`] against the current snapshot version.
    ///
    /// Never compares `revision` across two different `generation_id` values.
    pub fn apply_signal(&mut self, sig: &StateSignal) -> SignalApplyResult {
        let Some(cur_gen) = self.generation_id.as_deref() else {
            return SignalApplyResult::NeedsResync;
        };

        if cur_gen != sig.generation_id {
            self.stale = true;
            return SignalApplyResult::NeedsResync;
        }

        if sig.daemon_revision <= self.daemon_revision {
            return SignalApplyResult::IgnoredStale;
        }

        if sig.daemon_revision > self.daemon_revision + 1 {
            self.stale = true;
            return SignalApplyResult::NeedsResync;
        }

        self.daemon_revision = sig.daemon_revision;
        if sig.scope == "global" || sig.context_id.is_empty() {
            self.active_language = sig.active_language.clone();
            self.vietnamese_method = sig.vietnamese_method.clone();
            self.enabled = sig.enabled;
        }
        SignalApplyResult::Applied
    }

    /// Formats the tray tooltip string.
    #[must_use]
    pub fn tooltip_text(&self) -> String {
        if !self.daemon_available {
            return "VNKey (Daemon unavailable)".to_string();
        }
        let status = if self.enabled { "Enabled" } else { "Disabled" };
        if self.enabled && self.fcitx5_vnkey_active == Some(false) {
            return format!(
                "VNKey: English (Fcitx5 keyboard active, VN method: {})",
                self.vietnamese_method
            );
        }
        if self.active_language == "VN" {
            format!("VNKey: Vietnamese ({}) - {status}", self.vietnamese_method)
        } else {
            format!(
                "VNKey: {} (VN method: {}) - {status}",
                self.active_language, self.vietnamese_method
            )
        }
    }
}
