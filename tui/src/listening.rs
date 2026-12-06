//! Portable listening records projected from the synchronized personal-state ledger.

mod model;
mod playback;
mod projection;

pub use model::{
    BookmarkId, BookmarkRecord, DjPreset, DjPresetId, ListeningOperation, ResumeCandidate,
    ResumeClear, ResumePoint, ResumeProvenance,
};
pub use playback::{
    ListeningLoadReason, ListeningPlaybackState, PendingListeningSeek, PendingSeekOutcome,
    PlaybackMemoryAction, format_listening_projection, portable_track, resolve_portable_track,
};
pub use projection::{ListeningProjection, ResumeState};

#[cfg(test)]
mod tests;
