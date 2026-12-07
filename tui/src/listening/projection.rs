use std::collections::BTreeMap;

use crate::personal_state::{Operation, PersonalStateError, PersonalStateV2, PortableTrackKey};

use super::{
    BookmarkId, BookmarkRecord, DjPreset, DjPresetId, ListeningOperation, ResumeCandidate,
    ResumePoint,
};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListeningProjection {
    pub bookmarks: BTreeMap<BookmarkId, BookmarkRecord>,
    /// The latest resume record per track: a position, or a clear that stops automatic resume.
    pub resumes: BTreeMap<PortableTrackKey, ResumeCandidate>,
    pub dj_presets: BTreeMap<DjPresetId, DjPreset>,
}

impl ListeningProjection {
    /// Replays the listening operations in causal order; the latest write to a key wins.
    pub fn from_ledger(state: &PersonalStateV2) -> Result<Self, PersonalStateError> {
        state.validate()?;
        let mut projection = Self::default();
        let mut operations = state
            .operations
            .iter()
            .filter(|envelope| matches!(envelope.operation, Operation::Listening { .. }))
            .collect::<Vec<_>>();
        operations.sort_by(|left, right| {
            left.stamp
                .dot
                .cmp(&right.stamp.dot)
                .then(left.operation_id.cmp(&right.operation_id))
        });
        for envelope in operations {
            let Operation::Listening { change } = &envelope.operation else {
                continue;
            };
            change.validate()?;
            match change {
                ListeningOperation::UpsertBookmark { bookmark } => {
                    projection
                        .bookmarks
                        .insert(bookmark.bookmark_id.clone(), bookmark.clone());
                }
                ListeningOperation::DeleteBookmark { bookmark_id } => {
                    projection.bookmarks.remove(bookmark_id);
                }
                ListeningOperation::SetResume { point } => {
                    projection.resumes.insert(
                        point.track.key.clone(),
                        ResumeCandidate::Position(point.clone()),
                    );
                }
                ListeningOperation::ClearResume { clear } => {
                    projection.resumes.insert(
                        clear.track.key.clone(),
                        ResumeCandidate::Clear(clear.clone()),
                    );
                }
                ListeningOperation::UpsertDjPreset { preset } => {
                    projection
                        .dj_presets
                        .insert(preset.preset_id.clone(), preset.clone());
                }
                ListeningOperation::DeleteDjPreset { preset_id } => {
                    projection.dj_presets.remove(preset_id);
                }
            }
        }
        Ok(projection)
    }

    pub fn automatic_resume(&self, track_key: &PortableTrackKey) -> Option<&ResumePoint> {
        match self.resumes.get(track_key)? {
            ResumeCandidate::Position(point) => Some(point),
            ResumeCandidate::Clear(_) => None,
        }
    }
}
