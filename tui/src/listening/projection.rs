use std::collections::BTreeMap;

use crate::personal_state::{
    CausalStamp, Operation, OperationEnvelope, PersonalStateError, PersonalStateV2,
    PortableTrackKey,
};

use super::{
    BookmarkId, BookmarkRecord, DjPreset, DjPresetId, ListeningOperation, ResumeCandidate,
    ResumePoint,
};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListeningProjection {
    pub bookmarks: BTreeMap<BookmarkId, Vec<BookmarkRecord>>,
    pub resumes: BTreeMap<PortableTrackKey, ResumeState>,
    pub dj_presets: BTreeMap<DjPresetId, Vec<DjPreset>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResumeState {
    pub track_key: PortableTrackKey,
    pub candidates: Vec<ResumeCandidate>,
}

impl ResumeState {
    pub fn automatic_point(&self) -> Option<&ResumePoint> {
        match self.candidates.as_slice() {
            [ResumeCandidate::Position(point)] => Some(point),
            _ => None,
        }
    }

    pub fn is_conflicted(&self) -> bool {
        self.candidates.len() > 1
    }
}

impl ListeningProjection {
    pub fn from_ledger(state: &PersonalStateV2) -> Result<Self, PersonalStateError> {
        state.validate()?;
        let mut bookmarks = BTreeMap::<BookmarkId, Vec<CrudRevision<BookmarkRecord>>>::new();
        let mut resumes = BTreeMap::<PortableTrackKey, Vec<Revision<ResumeCandidate>>>::new();
        let mut presets = BTreeMap::<DjPresetId, Vec<CrudRevision<DjPreset>>>::new();

        for envelope in &state.operations {
            let Operation::Listening { change } = &envelope.operation else {
                continue;
            };
            change.validate()?;
            match change {
                ListeningOperation::UpsertBookmark { bookmark } => insert_crud(
                    bookmarks.entry(bookmark.bookmark_id.clone()).or_default(),
                    Revision::from_envelope(envelope, CrudValue::Present(bookmark.clone())),
                ),
                ListeningOperation::DeleteBookmark { bookmark_id } => insert_crud(
                    bookmarks.entry(bookmark_id.clone()).or_default(),
                    Revision::from_envelope(envelope, CrudValue::Deleted),
                ),
                ListeningOperation::SetResume { point } => {
                    validate_resume_device(envelope, &point.provenance.device_id)?;
                    insert_revision(
                        resumes.entry(point.track.key.clone()).or_default(),
                        Revision::from_envelope(envelope, ResumeCandidate::Position(point.clone())),
                    );
                }
                ListeningOperation::ClearResume { clear } => {
                    validate_resume_device(envelope, &clear.provenance.device_id)?;
                    insert_revision(
                        resumes.entry(clear.track.key.clone()).or_default(),
                        Revision::from_envelope(envelope, ResumeCandidate::Clear(clear.clone())),
                    );
                }
                ListeningOperation::UpsertDjPreset { preset } => insert_crud(
                    presets.entry(preset.preset_id.clone()).or_default(),
                    Revision::from_envelope(envelope, CrudValue::Present(preset.clone())),
                ),
                ListeningOperation::DeleteDjPreset { preset_id } => insert_crud(
                    presets.entry(preset_id.clone()).or_default(),
                    Revision::from_envelope(envelope, CrudValue::Deleted),
                ),
                ListeningOperation::Ignored => {}
            }
        }

        Ok(Self {
            bookmarks: visible_maps(bookmarks),
            resumes: resumes
                .into_iter()
                .filter_map(|(track_key, mut revisions)| {
                    sort_revisions(&mut revisions);
                    let candidates: Vec<_> = revisions.into_iter().map(|row| row.value).collect();
                    (!candidates.is_empty()).then_some((
                        track_key.clone(),
                        ResumeState {
                            track_key,
                            candidates,
                        },
                    ))
                })
                .collect(),
            dj_presets: visible_maps(presets),
        })
    }

    pub fn automatic_resume(&self, track_key: &PortableTrackKey) -> Option<&ResumePoint> {
        self.resumes.get(track_key)?.automatic_point()
    }
}

type CrudRevision<T> = Revision<CrudValue<T>>;

#[derive(Clone)]
struct Revision<T> {
    stamp: CausalStamp,
    operation_id: String,
    value: T,
}

impl<T> Revision<T> {
    fn from_envelope(envelope: &OperationEnvelope, value: T) -> Self {
        Self {
            stamp: envelope.stamp.clone(),
            operation_id: envelope.operation_id.clone(),
            value,
        }
    }
}

#[derive(Clone)]
enum CrudValue<T> {
    Present(T),
    Deleted,
}

fn insert_revision<T>(current: &mut Vec<Revision<T>>, candidate: Revision<T>) {
    if current
        .iter()
        .any(|row| row.operation_id == candidate.operation_id)
        || current
            .iter()
            .any(|row| row.stamp.happens_after(&candidate.stamp))
    {
        return;
    }
    current.retain(|row| !candidate.stamp.happens_after(&row.stamp));
    current.push(candidate);
}

fn push_revision<T>(current: &mut Vec<Revision<T>>, candidate: Revision<T>) {
    if !current
        .iter()
        .any(|row| row.operation_id == candidate.operation_id)
    {
        current.push(candidate);
    }
}

fn insert_crud<T>(current: &mut Vec<CrudRevision<T>>, candidate: CrudRevision<T>) {
    // A recreation does not erase its deletion's authority over still-offline edits.
    push_revision(current, candidate);
}

fn visible_maps<K: Ord, T>(maps: BTreeMap<K, Vec<CrudRevision<T>>>) -> BTreeMap<K, Vec<T>> {
    maps.into_iter()
        .filter_map(|(key, mut revisions)| {
            let deletes = revisions
                .iter()
                .filter(|row| matches!(row.value, CrudValue::Deleted))
                .map(|row| row.stamp.clone())
                .collect::<Vec<_>>();
            let mut visible = Vec::new();
            for row in revisions.drain(..) {
                if matches!(row.value, CrudValue::Present(_))
                    && deletes
                        .iter()
                        .all(|deleted| row.stamp.happens_after(deleted))
                {
                    insert_revision(&mut visible, row);
                }
            }
            sort_revisions(&mut visible);
            let values = visible
                .into_iter()
                .filter_map(|row| match row.value {
                    CrudValue::Present(value) => Some(value),
                    CrudValue::Deleted => None,
                })
                .collect::<Vec<_>>();
            (!values.is_empty()).then_some((key, values))
        })
        .collect()
}

fn sort_revisions<T>(revisions: &mut [Revision<T>]) {
    revisions.sort_by(|left, right| {
        left.stamp
            .dot
            .cmp(&right.stamp.dot)
            .then(left.operation_id.cmp(&right.operation_id))
    });
}

fn validate_resume_device(
    envelope: &OperationEnvelope,
    device_id: &crate::personal_state::DeviceId,
) -> Result<(), PersonalStateError> {
    if &envelope.stamp.dot.device_id != device_id {
        return Err(PersonalStateError::InvalidOperation(
            "resume provenance does not match its causal device",
        ));
    }
    Ok(())
}
