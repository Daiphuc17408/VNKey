//! Generational handle registry, immutable configuration snapshots, and context isolation.

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use tokio::sync::mpsc;

use unicode_segmentation::UnicodeSegmentation;
use vnkey_config::{CustomTypingRulesConfig, ShortcutsConfig};
use vnkey_core::{
    CustomRuleSet, EngineAction, EngineError, InputLanguage, KeyEvent, NormalizationForm,
    ToneStyle, VietnameseMethod, VnkeyEngine,
};
use vnkey_shortcuts::{KeyCombination, matches_key_event, parse_shortcut};

use crate::types::{
    VnkeyActionKind, VnkeyEngineHandle, VnkeyError, VnkeyInputContextHandle, VnkeyShortcutAction,
};

/// Converts [`CustomTypingRulesConfig`] from `vnkey-config` into [`CustomRuleSet`].
#[must_use]
pub fn custom_rules_from_config(cfg: &CustomTypingRulesConfig) -> CustomRuleSet {
    let mut rules = CustomRuleSet::default();
    if !cfg.acute_keys.is_empty() {
        rules.acute_keys.clone_from(&cfg.acute_keys);
    }
    if !cfg.grave_keys.is_empty() {
        rules.grave_keys.clone_from(&cfg.grave_keys);
    }
    if !cfg.hook_keys.is_empty() {
        rules.hook_keys.clone_from(&cfg.hook_keys);
    }
    if !cfg.tilde_keys.is_empty() {
        rules.tilde_keys.clone_from(&cfg.tilde_keys);
    }
    if !cfg.dot_keys.is_empty() {
        rules.dot_keys.clone_from(&cfg.dot_keys);
    }
    rules
}

/// Pre-parsed shortcut bindings stored in [`EngineSnapshot`] for zero-allocation hot-path matching.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotShortcuts {
    /// Toggle primary language (`VN` <-> `EN`).
    pub switch_language: Option<KeyCombination>,
    /// Cycle through enabled languages.
    pub next_language: Option<KeyCombination>,
    /// Cycle Vietnamese typing method (`Telex` -> `VNI` -> `VIQR`).
    pub switch_method: Option<KeyCombination>,
    /// Undo active composition.
    pub undo_composition: Option<KeyCombination>,
}

impl SnapshotShortcuts {
    /// Parses [`ShortcutsConfig`] into pre-compiled key combinations.
    #[must_use]
    pub fn from_config(cfg: &ShortcutsConfig) -> Self {
        Self {
            switch_language: cfg
                .switch_language
                .as_deref()
                .and_then(|v| parse_shortcut(v).ok()),
            next_language: cfg
                .next_language
                .as_deref()
                .and_then(|v| parse_shortcut(v).ok()),
            switch_method: cfg
                .switch_method
                .as_deref()
                .and_then(|v| parse_shortcut(v).ok()),
            undo_composition: cfg
                .undo_composition
                .as_deref()
                .and_then(|v| parse_shortcut(v).ok()),
        }
    }
}

impl Default for SnapshotShortcuts {
    fn default() -> Self {
        Self::from_config(&ShortcutsConfig::default())
    }
}

/// Immutable multi-field configuration snapshot shared atomically across contexts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EngineSnapshot {
    /// Daemon generation ID (or `"local"` before daemon sync).
    pub generation_id: String,
    /// Monotonic revision within `generation_id`.
    pub revision: u64,
    /// Global VNKey enabled flag.
    pub enabled: bool,
    /// Global default language.
    pub default_language: InputLanguage,
    /// Global default Vietnamese typing method.
    pub default_method: VietnameseMethod,
    /// Unicode normalization form.
    pub normalization: NormalizationForm,
    /// Vietnamese tone placement style (`New` vs `Old`).
    pub tone_style: ToneStyle,
    /// Automatically restore raw ASCII for non-Vietnamese English words.
    pub english_auto_restore: bool,
    /// Custom Vietnamese typing rules.
    pub custom_rules: CustomRuleSet,
    /// Text expansion macros (`trigger -> expansion`).
    pub macros: BTreeMap<String, String>,
    /// Per-application language/method profiles (`app_id -> (lang, method)`).
    pub profiles: BTreeMap<String, (InputLanguage, Option<VietnameseMethod>)>,
    /// Pre-parsed shortcut bindings.
    pub shortcuts: SnapshotShortcuts,
}

impl EngineSnapshot {
    /// Resolves a per-application profile matching `app_id` (case-insensitive exact or substring match).
    #[must_use]
    pub fn resolve_profile(
        &self,
        app_id: &str,
    ) -> Option<(InputLanguage, Option<VietnameseMethod>)> {
        let query = app_id.trim().to_ascii_lowercase();
        if query.is_empty() {
            return None;
        }
        if let Some(found) = self.profiles.get(&query) {
            return Some(*found);
        }
        for (key, val) in &self.profiles {
            let k = key.to_ascii_lowercase();
            if (k.contains('*') || k.contains('?')) && wildcard_match(&k, &query) {
                return Some(*val);
            }
        }
        for (key, val) in &self.profiles {
            let k = key.to_ascii_lowercase();
            if !k.is_empty() && !k.contains('*') && !k.contains('?') && query.contains(&k) {
                return Some(*val);
            }
        }
        None
    }

    /// Matches a key event against the configured shortcuts in memory.
    #[must_use]
    pub fn match_shortcut(&self, event: &KeyEvent) -> VnkeyShortcutAction {
        if self
            .shortcuts
            .undo_composition
            .as_ref()
            .is_some_and(|b| matches_key_event(b, event))
        {
            return VnkeyShortcutAction::UndoComposition;
        }
        if self
            .shortcuts
            .switch_method
            .as_ref()
            .is_some_and(|b| matches_key_event(b, event))
        {
            return VnkeyShortcutAction::SwitchMethod;
        }
        if self
            .shortcuts
            .switch_language
            .as_ref()
            .is_some_and(|b| matches_key_event(b, event))
        {
            return VnkeyShortcutAction::SwitchLanguage;
        }
        if self
            .shortcuts
            .next_language
            .as_ref()
            .is_some_and(|b| matches_key_event(b, event))
        {
            return VnkeyShortcutAction::NextLanguage;
        }
        VnkeyShortcutAction::None
    }
}

impl Default for EngineSnapshot {
    fn default() -> Self {
        Self {
            generation_id: "local".to_string(),
            revision: 0,
            enabled: true,
            default_language: InputLanguage::Vn,
            default_method: VietnameseMethod::Telex,
            normalization: NormalizationForm::Nfc,
            tone_style: ToneStyle::New,
            english_auto_restore: true,
            custom_rules: CustomRuleSet::default(),
            macros: BTreeMap::new(),
            profiles: BTreeMap::new(),
            shortcuts: SnapshotShortcuts::default(),
        }
    }
}

/// Handle to stop the background D-Bus sync thread cleanly.
pub struct SyncHandle {
    stop_flag: Arc<AtomicBool>,
    join_handle: Option<std::thread::JoinHandle<()>>,
}

impl SyncHandle {
    /// Creates a new [`SyncHandle`].
    #[must_use]
    pub const fn new(stop_flag: Arc<AtomicBool>, join_handle: std::thread::JoinHandle<()>) -> Self {
        Self {
            stop_flag,
            join_handle: Some(join_handle),
        }
    }

    /// Signals the background D-Bus sync thread to stop and joins it.
    pub fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        if let Some(jh) = self.join_handle.take() {
            let _ = jh.join();
        }
    }
}

impl Drop for SyncHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

struct SnapshotHolder {
    snapshot: Arc<EngineSnapshot>,
    current_session_epoch: u64,
    published_session_epoch: u64,
}

impl Default for SnapshotHolder {
    fn default() -> Self {
        Self {
            snapshot: Arc::new(EngineSnapshot::default()),
            current_session_epoch: 1,
            published_session_epoch: 0,
        }
    }
}

/// Outbound D-Bus state update queued from local FFI context actions (non-blocking).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DaemonOutboundCmd {
    /// Update global active language in `vnkey-daemon`.
    SetGlobalLanguage(InputLanguage),
    /// Update global Vietnamese typing method in `vnkey-daemon`.
    SetGlobalMethod(VietnameseMethod),
}

/// Shared engine state referenced safely by `Arc` (never raw pointers).
pub struct EngineShared {
    snapshot: Mutex<SnapshotHolder>,
    sync: Mutex<Option<SyncHandle>>,
    outbound_tx: Mutex<Option<mpsc::UnboundedSender<DaemonOutboundCmd>>>,
}

impl Default for EngineShared {
    fn default() -> Self {
        Self {
            snapshot: Mutex::new(SnapshotHolder::default()),
            sync: Mutex::new(None),
            outbound_tx: Mutex::new(None),
        }
    }
}

impl EngineShared {
    /// Atomically returns a consistent immutable snapshot.
    #[must_use]
    pub fn current_snapshot(&self) -> Arc<EngineSnapshot> {
        self.snapshot
            .lock()
            .map(|g| Arc::clone(&g.snapshot))
            .unwrap_or_else(|e| Arc::clone(&e.into_inner().snapshot))
    }

    /// Advances and returns a monotonically increasing connection/session epoch.
    #[must_use]
    pub fn advance_session_epoch(&self) -> u64 {
        let mut guard = match self.snapshot.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        guard.current_session_epoch = guard.current_session_epoch.saturating_add(1);
        guard.current_session_epoch
    }

    /// Returns the current connection/session epoch.
    #[must_use]
    pub fn current_session_epoch(&self) -> u64 {
        let guard = match self.snapshot.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        guard.current_session_epoch
    }

    /// Atomically publishes `next` only if it originates from the active `session_epoch`
    /// and represents a newer `(generation_id, revision)` state.
    ///
    /// - Rejects fetches from obsolete connection/session epochs.
    /// - Within the same `generation_id`, rejects revisions `<= current.revision`.
    /// - Across a different `generation_id`, accepts the new daemon generation.
    pub fn publish_snapshot_if_newer(&self, session_epoch: u64, next: EngineSnapshot) -> bool {
        let mut guard = match self.snapshot.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };

        if session_epoch < guard.current_session_epoch
            || session_epoch < guard.published_session_epoch
        {
            return false;
        }

        if next.generation_id == guard.snapshot.generation_id
            && next.revision <= guard.snapshot.revision
        {
            return false;
        }

        guard.snapshot = Arc::new(next);
        guard.published_session_epoch = session_epoch;
        true
    }

    /// Atomically replaces the immutable snapshot under the current session epoch if newer.
    pub fn replace_snapshot(&self, next: EngineSnapshot) {
        let epoch = self.current_session_epoch();
        let _ = self.publish_snapshot_if_newer(epoch, next);
    }

    /// Installs or replaces the background D-Bus sync handle.
    pub fn set_sync_handle(&self, handle: Option<SyncHandle>) {
        if handle.is_none()
            && let Ok(mut tx_guard) = self.outbound_tx.lock()
        {
            *tx_guard = None;
        }
        if let Ok(mut guard) = self.sync.lock() {
            if let Some(mut old) = guard.take() {
                old.stop();
            }
            *guard = handle;
        }
    }

    /// Registers the non-blocking outbound D-Bus command sender for background sync.
    pub fn set_outbound_sender(&self, sender: Option<mpsc::UnboundedSender<DaemonOutboundCmd>>) {
        if let Ok(mut guard) = self.outbound_tx.lock() {
            *guard = sender;
        }
    }

    /// Queues an asynchronous global language update for `vnkey-daemon` (never blocks).
    pub fn notify_language_changed(&self, lang: InputLanguage) {
        if let Ok(guard) = self.outbound_tx.lock()
            && let Some(tx) = guard.as_ref()
        {
            let _ = tx.send(DaemonOutboundCmd::SetGlobalLanguage(lang));
        }
    }

    /// Queues an asynchronous global typing method update for `vnkey-daemon` (never blocks).
    pub fn notify_method_changed(&self, method: VietnameseMethod) {
        if let Ok(guard) = self.outbound_tx.lock()
            && let Some(tx) = guard.as_ref()
        {
            let _ = tx.send(DaemonOutboundCmd::SetGlobalMethod(method));
        }
    }
}

/// Per-input-context isolated state owned by [`VnkeyInputContextHandle`].
pub struct ContextState {
    /// Safe `Arc` reference to parent engine's immutable snapshot holder.
    pub engine_shared: Arc<EngineShared>,
    /// Isolated `vnkey-core` engine instance.
    pub core: VnkeyEngine,
    /// Generation ID last applied to `core`.
    pub applied_generation_id: String,
    /// Revision last applied to `core`.
    pub applied_revision: u64,
    /// Newer snapshot deferred while an active composition is in progress.
    pub pending_snapshot: Option<Arc<EngineSnapshot>>,
    /// Whether this context has a local manual language override (never blocks global method/norm/rules).
    pub manual_language_override: bool,
    /// Cached output of the last processed operation.
    pub last_action: VnkeyActionKind,
    /// Cached committed UTF-8 string.
    pub last_commit: String,
    /// Cached preedit UTF-8 string.
    pub last_preedit: String,
    /// Cached cursor position in extended grapheme clusters.
    pub last_cursor_grapheme: usize,
    /// Cached cursor position in UTF-8 bytes.
    pub last_cursor_utf8_bytes: usize,
    /// Last error message for diagnostics.
    pub last_error: String,
    /// Set to `true` if a panic occurred on this context; cleared only by `reset`.
    pub poisoned: bool,
}

impl ContextState {
    /// Constructs a new [`ContextState`] from `engine_shared`.
    ///
    /// # Errors
    /// Returns [`VnkeyError`] if the initial language is unsupported.
    pub fn new(engine_shared: Arc<EngineShared>) -> Result<Self, VnkeyError> {
        let snap = engine_shared.current_snapshot();
        let mut core = VnkeyEngine::with_custom_rules(
            snap.default_language,
            snap.default_method,
            snap.custom_rules.clone(),
        )
        .map_err(|e| match e {
            EngineError::UnsupportedLanguage(_) => VnkeyError::UnsupportedLanguage,
            EngineError::InvalidState(_) => VnkeyError::EngineError,
        })?;
        core.set_normalization(snap.normalization);
        core.set_tone_style(snap.tone_style);
        core.set_english_auto_restore(snap.english_auto_restore);
        core.set_macros(snap.macros.clone());
        let _ = core.set_enabled(snap.enabled);

        Ok(Self {
            engine_shared,
            core,
            applied_generation_id: snap.generation_id.clone(),
            applied_revision: snap.revision,
            pending_snapshot: None,
            manual_language_override: false,
            last_action: VnkeyActionKind::Forward,
            last_commit: String::new(),
            last_preedit: String::new(),
            last_cursor_grapheme: 0,
            last_cursor_utf8_bytes: 0,
            last_error: String::new(),
            poisoned: false,
        })
    }

    /// Synchronizes global snapshot updates at a safe boundary (before key/focus processing).
    ///
    /// While a composition is active (`core.is_composing()`), method, normalization, and custom-rule
    /// changes are pinned and stored in `pending_snapshot` until the composition commits or resets,
    /// preventing mid-word preedit corruption.
    pub fn sync_snapshot_if_needed(&mut self) -> Result<Option<String>, VnkeyError> {
        let snap = self.engine_shared.current_snapshot();
        if snap.generation_id == self.applied_generation_id
            && snap.revision == self.applied_revision
        {
            return Ok(None);
        }

        if self.core.is_composing() {
            let requires_immediate_mode_switch = (!self.manual_language_override
                && snap.default_language != self.core.language())
                || snap.enabled != self.core.is_enabled();

            if !requires_immediate_mode_switch {
                self.pending_snapshot = Some(snap);
                return Ok(None);
            }
        }

        self.pending_snapshot = None;
        self.apply_snapshot_arc(&snap)
    }

    /// Applies any deferred `pending_snapshot` once composition is no longer active.
    pub fn apply_pending_snapshot_if_ready(&mut self) -> Result<(), VnkeyError> {
        if self.core.is_composing() {
            return Ok(());
        }
        if let Some(pending) = self.pending_snapshot.take() {
            let _ = self.apply_snapshot_arc(&pending)?;
        }
        Ok(())
    }

    fn apply_snapshot_arc(&mut self, snap: &EngineSnapshot) -> Result<Option<String>, VnkeyError> {
        self.core.set_normalization(snap.normalization);
        self.core.set_tone_style(snap.tone_style);
        self.core
            .set_english_auto_restore(snap.english_auto_restore);
        self.core.set_macros(snap.macros.clone());
        let mut pending_commit = self
            .core
            .set_custom_rules(snap.custom_rules.clone())
            .map_err(|_| VnkeyError::EngineError)?;

        let target_language = if self.manual_language_override {
            self.core.language()
        } else {
            snap.default_language
        };
        let target_method = snap.default_method;

        if self.core.language() != target_language || self.core.vietnamese_method() != target_method
        {
            let mode_commit = self
                .core
                .set_mode(target_language, target_method)
                .map_err(|e| match e {
                    EngineError::UnsupportedLanguage(_) => VnkeyError::UnsupportedLanguage,
                    EngineError::InvalidState(_) => VnkeyError::EngineError,
                })?;
            if pending_commit.is_none() {
                pending_commit = mode_commit;
            }
        }

        if self.core.is_enabled() != snap.enabled
            && let Some(c) = self
                .core
                .set_enabled(snap.enabled)
                .map_err(|_| VnkeyError::EngineError)?
            && pending_commit.is_none()
        {
            pending_commit = Some(c);
        }

        self.applied_generation_id = snap.generation_id.clone();
        self.applied_revision = snap.revision;
        Ok(pending_commit)
    }

    /// Stores an [`EngineAction`] into the cached FFI output fields, computing UTF-8 cursor byte offset.
    pub fn record_action(&mut self, action: EngineAction) {
        match action {
            EngineAction::Forward => {
                self.last_action = VnkeyActionKind::Forward;
                self.last_commit.clear();
                self.last_preedit.clear();
                self.last_cursor_grapheme = 0;
                self.last_cursor_utf8_bytes = 0;
            }
            EngineAction::Consumed => {
                self.last_action = VnkeyActionKind::Consumed;
                self.last_commit.clear();
                self.last_preedit.clear();
                self.last_cursor_grapheme = 0;
                self.last_cursor_utf8_bytes = 0;
            }
            EngineAction::UpdatePreedit {
                text,
                cursor_grapheme,
            } => {
                self.last_action = VnkeyActionKind::UpdatePreedit;
                self.last_commit.clear();
                self.last_cursor_grapheme = cursor_grapheme;
                self.last_cursor_utf8_bytes = grapheme_to_utf8_bytes(&text, cursor_grapheme);
                self.last_preedit = text;
            }
            EngineAction::Commit { text } => {
                self.last_action = VnkeyActionKind::Commit;
                self.last_commit = text;
                self.last_preedit.clear();
                self.last_cursor_grapheme = 0;
                self.last_cursor_utf8_bytes = 0;
            }
            EngineAction::CommitAndPreedit {
                commit,
                preedit,
                cursor_grapheme,
            } => {
                self.last_action = VnkeyActionKind::CommitAndPreedit;
                self.last_commit = commit;
                self.last_cursor_grapheme = cursor_grapheme;
                self.last_cursor_utf8_bytes = grapheme_to_utf8_bytes(&preedit, cursor_grapheme);
                self.last_preedit = preedit;
            }
            EngineAction::CommitAndForward { commit } => {
                self.last_action = VnkeyActionKind::CommitAndForward;
                self.last_commit = commit;
                self.last_preedit.clear();
                self.last_cursor_grapheme = 0;
                self.last_cursor_utf8_bytes = 0;
            }
        }
    }
}

fn grapheme_to_utf8_bytes(text: &str, cursor_grapheme: usize) -> usize {
    text.graphemes(true)
        .take(cursor_grapheme)
        .map(str::len)
        .sum()
}

#[derive(Default)]
struct HandleRegistry {
    next_id: u64,
    engines: HashMap<VnkeyEngineHandle, Arc<EngineShared>>,
    contexts: HashMap<VnkeyInputContextHandle, Arc<Mutex<ContextState>>>,
}

fn registry() -> &'static Mutex<HandleRegistry> {
    static REGISTRY: OnceLock<Mutex<HandleRegistry>> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        Mutex::new(HandleRegistry {
            next_id: 1,
            engines: HashMap::new(),
            contexts: HashMap::new(),
        })
    })
}

/// Registers a new [`EngineShared`] and returns its monotonic non-zero handle ID.
pub fn insert_engine(shared: Arc<EngineShared>) -> Result<VnkeyEngineHandle, VnkeyError> {
    let mut guard = registry().lock().map_err(|_| VnkeyError::InternalError)?;
    let id = guard.next_id;
    guard.next_id = guard
        .next_id
        .checked_add(1)
        .ok_or(VnkeyError::InternalError)?;
    guard.engines.insert(id, shared);
    Ok(id)
}

/// Looks up an [`EngineShared`] by handle ID without dereferencing raw pointers.
pub fn get_engine(id: VnkeyEngineHandle) -> Result<Arc<EngineShared>, VnkeyError> {
    if id == 0 {
        return Err(VnkeyError::InvalidHandle);
    }
    let guard = registry().lock().map_err(|_| VnkeyError::InternalError)?;
    guard
        .engines
        .get(&id)
        .cloned()
        .ok_or(VnkeyError::InvalidHandle)
}

/// Removes an engine handle from the registry (never reusing its ID).
pub fn remove_engine(id: VnkeyEngineHandle) -> Result<Arc<EngineShared>, VnkeyError> {
    if id == 0 {
        return Err(VnkeyError::InvalidHandle);
    }
    let mut guard = registry().lock().map_err(|_| VnkeyError::InternalError)?;
    guard.engines.remove(&id).ok_or(VnkeyError::InvalidHandle)
}

/// Registers a new [`ContextState`] and returns its monotonic non-zero handle ID.
pub fn insert_context(ctx: ContextState) -> Result<VnkeyInputContextHandle, VnkeyError> {
    let mut guard = registry().lock().map_err(|_| VnkeyError::InternalError)?;
    let id = guard.next_id;
    guard.next_id = guard
        .next_id
        .checked_add(1)
        .ok_or(VnkeyError::InternalError)?;
    guard.contexts.insert(id, Arc::new(Mutex::new(ctx)));
    Ok(id)
}

/// Looks up a [`ContextState`] by handle ID without dereferencing raw pointers.
pub fn get_context(id: VnkeyInputContextHandle) -> Result<Arc<Mutex<ContextState>>, VnkeyError> {
    if id == 0 {
        return Err(VnkeyError::InvalidHandle);
    }
    let guard = registry().lock().map_err(|_| VnkeyError::InternalError)?;
    guard
        .contexts
        .get(&id)
        .cloned()
        .ok_or(VnkeyError::InvalidHandle)
}

/// Removes a context handle from the registry (never reusing its ID).
pub fn remove_context(id: VnkeyInputContextHandle) -> Result<Arc<Mutex<ContextState>>, VnkeyError> {
    if id == 0 {
        return Err(VnkeyError::InvalidHandle);
    }
    let mut guard = registry().lock().map_err(|_| VnkeyError::InternalError)?;
    guard.contexts.remove(&id).ok_or(VnkeyError::InvalidHandle)
}

fn wildcard_match(pattern: &str, text: &str) -> bool {
    let p = pattern.as_bytes();
    let t = text.as_bytes();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star_p, mut star_t) = (None, 0usize);

    while ti < t.len() {
        if pi < p.len() && (p[pi] == t[ti] || p[pi] == b'?') {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == b'*' {
            star_p = Some(pi);
            pi += 1;
            star_t = ti;
        } else if let Some(sp) = star_p {
            pi = sp + 1;
            star_t += 1;
            ti = star_t;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == b'*' {
        pi += 1;
    }
    pi == p.len()
}
