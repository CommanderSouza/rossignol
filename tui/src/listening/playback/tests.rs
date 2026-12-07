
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

#[test]
fn automatic_resume_rejects_a_point_outside_the_current_duration() {
    let mut state = ListeningPlaybackState::default();
    let track = track();
    state.request_seek(track.key.clone(), 600_000, ListeningLoadReason::Deliberate);
    state.begin_track(track, false);
    state.observe_duration_secs(Some(300.0));
    state.observe_seekable(Some(true));

    assert!(matches!(
        state.pending_seek_outcome(),
        Some(PendingSeekOutcome::Invalid(_))
    ));
    state.cancel_pending_seek();
    assert!(!state.has_pending_seek());
}

#[test]
fn local_identity_survives_causal_device_enrollment() {
    let song = Song::local_file("/Users/alice/Music/private-talk.mp3".into());
    let before_enrollment = portable_track(&song, Some("persisted-local-scope"));
    let after_enrollment = portable_track(&song, Some("persisted-local-scope"));

    assert_eq!(before_enrollment.key, after_enrollment.key);
    assert!(!before_enrollment.title.contains("/Users/alice"));
}

#[test]
fn equal_machine_paths_do_not_match_across_local_scopes() {
    let song = Song::local_file("/Users/alice/Music/private-talk.mp3".into());
    let first = portable_track(&song, Some("device-private-scope-a"));
    let second = portable_track(&song, Some("device-private-scope-b"));

    assert_ne!(first.key, second.key);
}
