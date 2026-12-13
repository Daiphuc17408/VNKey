//! Generation-aware revision tracking and stale-response filtering.

use crate::model::VersionStamp;
use crate::service::StateChangedPayload;

/// Decision returned when evaluating an incoming [`StateChangedPayload`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncDecision {
    /// Newer revision in the same generation; caller should refresh config/runtime.
    RefreshFromDaemon,
    /// Generation ID changed (daemon restarted); caller must perform full resync.
    FullResyncRequired,
    /// Stale or duplicate revision in the same generation; ignore.
    IgnoreStale,
}

/// Tracks the authoritative `(generation_id, revision)` observed by the desktop app.
///
/// Never compares `revision` numbers across different `generation_id`s.
#[derive(Debug, Clone, Default)]
pub struct StateSyncTracker {
    current: Option<VersionStamp>,
}

impl StateSyncTracker {
    /// Returns the currently tracked version stamp, if synchronized.
    #[must_use]
    pub const fn current(&self) -> Option<&VersionStamp> {
        self.current.as_ref()
    }

    /// Clears tracked version on disconnect.
    pub fn reset(&mut self) {
        self.current = None;
    }

    /// Accepts an authoritative snapshot version if it is not stale relative to `current`.
    ///
    /// Returns `true` if accepted, `false` if rejected as stale.
    pub fn accept_snapshot(&mut self, incoming: VersionStamp) -> bool {
        if let Some(cur) = &self.current
            && cur.generation_id == incoming.generation_id
            && incoming.revision < cur.revision
        {
            return false;
        }
        self.current = Some(incoming);
        true
    }

    /// Evaluates an incoming `StateChanged` signal without comparing revisions across generations.
    pub fn evaluate_signal(&mut self, sig: &StateChangedPayload) -> SyncDecision {
        match &self.current {
            None => SyncDecision::FullResyncRequired,
            Some(cur) if cur.generation_id != sig.version.generation_id => {
                SyncDecision::FullResyncRequired
            }
            Some(cur) if sig.version.revision <= cur.revision => SyncDecision::IgnoreStale,
            Some(_) => SyncDecision::RefreshFromDaemon,
        }
    }
}
