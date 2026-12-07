use super::*;

fn track() -> PortableTrack {
    PortableTrack {
        key: PortableTrackKey::Catalog {
            provider: "youtube".to_owned(),
            exact_catalog_id: "long".to_owned(),
        },
        title: "Long form".to_owned(),
        artist: "Artist".to_owned(),
        album: None,
        duration_secs: Some(1_800),
        isrc: None,
    }
}

#[test]
fn resume_requires_confirmed_seekability_and_bounded_position() {
    let mut state = ListeningPlaybackState::default();
    state.begin_track(track(), false);
    state.observe_duration_secs(Some(1_800.0));
    assert!(state.observe_position_secs(120.0, 60_000, true).is_empty());
    state.observe_seekable(Some(true));
    assert!(matches!(
        state.observe_position_secs(121.0, 120_000, true).as_slice(),
        [PlaybackMemoryAction::SaveResume {
            position_ms: 121_000,
            ..
        }]
    ));
    assert!(matches!(
        state
            .observe_position_secs(1_750.0, 180_000, true)
            .as_slice(),
        [PlaybackMemoryAction::ClearResume { .. }]
    ));
}

#[test]
fn pending_seek_cancels_on_a_different_track() {
    let mut state = ListeningPlaybackState::default();
    let first = track();
    state.request_seek(first.key.clone(), 90_000, ListeningLoadReason::Bookmark);
    let mut other = first;
    other.key = PortableTrackKey::Catalog {
        provider: "youtube".to_owned(),
        exact_catalog_id: "other".to_owned(),
    };
    state.begin_track(other, false);
    state.observe_duration_secs(Some(1_800.0));
    state.observe_seekable(Some(true));
    assert!(state.take_ready_seek().is_none());
}

#[test]
fn admitted_restart_replaces_the_confirmed_position() {
    let mut state = ListeningPlaybackState::default();
    state.begin_track(track(), false);
    state.observe_duration_secs(Some(1_800.0));
    state.observe_seekable(Some(true));
    state.observe_position_only(600.0);

    state.note_restored_position(0);

    assert_eq!(state.current_position_ms(), None);
    assert!(state.snapshot_resume(true).is_none());
}
