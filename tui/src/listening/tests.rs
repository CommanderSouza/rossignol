use crate::personal_state::{
    CausalStamp, DeviceId, Dot, LOCAL_DEVICE_ID, Operation, OperationEnvelope, PersonalStateError,
    PersonalStateV2, PortableTrack, PortableTrackKey, VersionVector,
};
use crate::streaming::TasteSnapshot;

use super::*;

fn track(id: &str) -> PortableTrack {
    PortableTrack {
        key: PortableTrackKey::Catalog {
            provider: "ytmusic".to_owned(),
            exact_catalog_id: id.to_owned(),
        },
        title: format!("Track {id}"),
        artist: "Artist".to_owned(),
        album: None,
        duration_secs: Some(7_200),
        isrc: None,
    }
}

/// A ledger holding the given changes in the order written: each one observes all before it.
fn state(changes: Vec<ListeningOperation>) -> PersonalStateV2 {
    let mut state = PersonalStateV2::default();
    for (index, change) in changes.into_iter().enumerate() {
        let sequence = index as u64 + 1;
        let dot = Dot {
            device_id: DeviceId::new(LOCAL_DEVICE_ID).unwrap(),
            sequence,
        };
        state.operations.push(OperationEnvelope {
            operation_id: format!("op-{sequence}"),
            stamp: CausalStamp {
                dot: dot.clone(),
                observed: state.version_vector.clone(),
                recorded_at_unix: 0,
            },
            operation: Operation::Listening { change },
        });
        state.version_vector.observe(&dot);
    }
    assert_ne!(state.version_vector, VersionVector::default());
    state
}

fn bookmark(id: &str, label: &str, position_ms: u64) -> BookmarkRecord {
    BookmarkRecord {
        bookmark_id: BookmarkId::new(id).unwrap(),
        track: track("long-form"),
        position_ms,
        label: label.to_owned(),
    }
}

fn provenance(session: &str) -> ResumeProvenance {
    ResumeProvenance {
        playback_session_id: session.to_owned(),
    }
}

#[test]
fn bookmark_edits_and_deletes_follow_write_order() {
    let id = BookmarkId::new("one").unwrap();
    let projection = ListeningProjection::from_ledger(&state(vec![
        ListeningOperation::UpsertBookmark {
            bookmark: bookmark("one", "first", 10_000),
        },
        ListeningOperation::UpsertBookmark {
            bookmark: bookmark("two", "second", 20_000),
        },
        ListeningOperation::UpsertBookmark {
            bookmark: bookmark("one", "edited", 11_000),
        },
    ]))
    .unwrap();
    assert_eq!(projection.bookmarks.len(), 2);
    assert_eq!(projection.bookmarks[&id], bookmark("one", "edited", 11_000));

    let projection = ListeningProjection::from_ledger(&state(vec![
        ListeningOperation::UpsertBookmark {
            bookmark: bookmark("one", "created", 1_000),
        },
        ListeningOperation::DeleteBookmark {
            bookmark_id: id.clone(),
        },
    ]))
    .unwrap();
    assert!(projection.bookmarks.is_empty());

    let projection = ListeningProjection::from_ledger(&state(vec![
        ListeningOperation::UpsertBookmark {
            bookmark: bookmark("one", "created", 1_000),
        },
        ListeningOperation::DeleteBookmark {
            bookmark_id: id.clone(),
        },
        ListeningOperation::UpsertBookmark {
            bookmark: bookmark("one", "recreated", 3_000),
        },
    ]))
    .unwrap();
    assert_eq!(
        projection.bookmarks[&id],
        bookmark("one", "recreated", 3_000)
    );
}

#[test]
fn the_latest_resume_record_wins_and_a_clear_is_never_automatic() {
    let media = track("resume");
    let set = |position_ms| ListeningOperation::SetResume {
        point: ResumePoint {
            track: media.clone(),
            position_ms,
            provenance: provenance("session"),
        },
    };
    let projection =
        ListeningProjection::from_ledger(&state(vec![set(600_000), set(120_000)])).unwrap();
    assert_eq!(
        projection
            .automatic_resume(&media.key)
            .map(|point| point.position_ms),
        Some(120_000)
    );

    let projection = ListeningProjection::from_ledger(&state(vec![
        set(80_000),
        ListeningOperation::ClearResume {
            clear: ResumeClear {
                track: media.clone(),
                provenance: provenance("session"),
            },
        },
    ]))
    .unwrap();
    assert!(matches!(
        projection.resumes[&media.key],
        ResumeCandidate::Clear(_)
    ));
    assert!(projection.automatic_resume(&media.key).is_none());
}

#[test]
fn a_preset_edit_replaces_the_previous_version() {
    let preset_id = DjPresetId::new("focus").unwrap();
    let upsert = |name: &str| ListeningOperation::UpsertDjPreset {
        preset: DjPreset {
            preset_id: preset_id.clone(),
            name: name.to_owned(),
            snapshot: TasteSnapshot::default(),
        },
    };
    let projection =
        ListeningProjection::from_ledger(&state(vec![upsert("Left"), upsert("Right")])).unwrap();
    assert_eq!(projection.dj_presets[&preset_id].name, "Right");
}

#[test]
fn operation_serde_requires_validation_and_rejects_locations() {
    let operation = ListeningOperation::UpsertDjPreset {
        preset: DjPreset {
            preset_id: DjPresetId::new("quiet").unwrap(),
            name: "Quiet".to_owned(),
            snapshot: TasteSnapshot::default(),
        },
    };
    let encoded = serde_json::to_vec(&operation).unwrap();
    let decoded: ListeningOperation = serde_json::from_slice(&encoded).unwrap();
    assert_eq!(decoded, operation);
    decoded.validate().unwrap();

    let unsafe_label = ListeningOperation::UpsertBookmark {
        bookmark: bookmark("unsafe", "file:///Users/example/secret.mp3", 10_000),
    };
    assert_eq!(
        unsafe_label.validate(),
        Err(PersonalStateError::InvalidOperation(
            "listening records must not contain paths or URLs"
        ))
    );
}

#[test]
fn portable_track_metadata_cannot_leak_machine_locations() {
    for location in [
        "/Users/alice/Music/private.mp3",
        "C:\\Users\\alice\\Music\\private.mp3",
        "file:///private/file.mp3",
    ] {
        for field in 0..3 {
            let mut record = bookmark("private", "Point", 30_000);
            match field {
                0 => record.track.title = location.to_owned(),
                1 => record.track.artist = location.to_owned(),
                _ => record.track.album = Some(location.to_owned()),
            }
            assert!(
                ListeningOperation::UpsertBookmark { bookmark: record }
                    .validate()
                    .is_err()
            );
        }
    }
    let song = crate::api::Song::local_file("/Users/alice/Music/ .mp3".into());
    let mut record = bookmark("fallback", "Point", 30_000);
    record.track.title = song.title;
    assert!(
        ListeningOperation::UpsertBookmark { bookmark: record }
            .validate()
            .is_err()
    );
}
