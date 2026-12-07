
use super::*;
use crate::api::Song;
use crate::media::MediaCommand;
use crate::queue::Repeat;

fn app_with_queue(n: usize) -> App {
    let mut app = App::new(50);
    app.queue.set(
        (0..n)
            .map(|i| Song::remote(format!("id{i}"), format!("Track {i}"), "Artist", "3:00"))
            .collect(),
        0,
    );
    app
}

/// Simulate the track being loaded into mpv (media seeks require a loaded track).
fn mark_loaded(app: &mut App) {
    let id = app.queue.current().unwrap().video_id.clone();
    app.prefetch.loaded_video_id = Some(id);
    app.playback.duration = Some(180.0);
    app.playback.time_pos = Some(10.0);
    app.playback.paused = false;
}

#[test]
fn media_fingerprint_ignores_non_media_selection_state() {
    let mut app = app_with_queue(2);
    mark_loaded(&mut app);
    let before = app.media_fingerprint();

    app.library_ui.selected = 1;
    app.search.selected = 1;
    app.queue_popup.cursor = 1;
    app.queue_popup.anchor = 1;

    assert_eq!(app.media_fingerprint(), before);
}

#[test]
fn media_fingerprint_tracks_position_epochs_not_time_pos_ticks() {
    let mut app = app_with_queue(1);
    mark_loaded(&mut app);
    let before = app.media_fingerprint();

    app.playback.time_pos = Some(11.0);
    app.playback.time_pos_at = Some(Instant::now());
    assert_eq!(app.media_fingerprint(), before);

    app.bump_position_epoch(PositionEpochReason::Seek);
    assert_ne!(app.media_fingerprint(), before);
}

#[test]
fn play_pause_are_idempotent() {
    let mut app = app_with_queue(2);
    mark_loaded(&mut app);
    // Playing → Play is a no-op (no toggle command emitted).
    assert!(app.update(Msg::Media(MediaCommand::Play)).is_empty());
    assert!(!app.playback.paused);
    // Playing → Pause toggles.
    let cmds = app.update(Msg::Media(MediaCommand::Pause));
    assert!(cmds.iter().any(|cmd| matches!(
        cmd.player_command(),
        Some(PlayerCmd::SetProperty { name, value })
            if name == "pause" && value == &serde_json::Value::Bool(true)
    )));
    assert!(!app.playback.paused, "pause waits for player admission");
    app.admit_player_intents_for_test(&cmds);
    assert!(app.playback.paused);
    // Paused → Pause is a no-op.
    assert!(app.update(Msg::Media(MediaCommand::Pause)).is_empty());
    // Paused → Play resumes.
    let cmds = app.update(Msg::Media(MediaCommand::Play));
    assert!(cmds.iter().any(|cmd| matches!(
        cmd.player_command(),
        Some(PlayerCmd::SetProperty { name, value })
            if name == "pause" && value == &serde_json::Value::Bool(false)
    )));
    assert!(app.playback.paused, "resume waits for player admission");
    app.admit_player_intents_for_test(&cmds);
    assert!(!app.playback.paused);
}

#[test]
fn play_on_seeded_track_loads_it() {
    let mut app = app_with_queue(1);
    // Seeded but never loaded (restored session): Play must load, not unpause.
    app.playback.paused = true;
    let cmds = app.update(Msg::Media(MediaCommand::Play));
    assert!(
        cmds.iter()
            .any(|cmd| matches!(cmd.player_command(), Some(PlayerCmd::Load(_))))
    );
}

#[test]
fn transport_ignored_on_empty_queue() {
    let mut app = App::new(50);
    for cmd in [
        MediaCommand::Play,
        MediaCommand::Pause,
        MediaCommand::Toggle,
        MediaCommand::Next,
        MediaCommand::Previous,
        MediaCommand::Stop,
        MediaCommand::Like,
        MediaCommand::SeekTo(10.0),
    ] {
        assert!(app.update(Msg::Media(cmd)).is_empty());
    }
}

#[test]
fn set_volume_ignores_non_finite_and_clamps_range() {
    let mut app = app_with_queue(1);
    app.playback.volume = 50;
    // A NaN/inf MPRIS Volume write must be ignored, not silently mute (the bug:
    // `NaN.clamp(0,1)*100` rounds to 0).
    assert!(
        app.update(Msg::Media(MediaCommand::SetVolume(f64::NAN)))
            .is_empty()
    );
    assert_eq!(app.playback.volume, 50, "NaN volume write must not mute");
    assert!(
        app.update(Msg::Media(MediaCommand::SetVolume(f64::INFINITY)))
            .is_empty()
    );
    assert_eq!(app.playback.volume, 50);
    // A valid unit maps to percent and emits the player command.
    let cmds = app.update(Msg::Media(MediaCommand::SetVolume(0.3)));
    assert_eq!(app.playback.volume, 50, "volume waits for player admission");
    assert!(
        cmds.iter()
            .any(|cmd| matches!(cmd.player_command(), Some(PlayerCmd::SetVolume(30))))
    );
    app.admit_player_intents_for_test(&cmds);
    assert_eq!(app.playback.volume, 30);
    // A finite out-of-range unit clamps into the band rather than overflowing.
    let cmds = app.update(Msg::Media(MediaCommand::SetVolume(9.0)));
    assert_eq!(
        app.playback.volume, 30,
        "clamped write still waits for admission"
    );
    app.admit_player_intents_for_test(&cmds);
    assert_eq!(app.playback.volume, 100);
}

#[test]
fn next_ignored_at_queue_end_without_repeat() {
    let mut app = app_with_queue(1);
    mark_loaded(&mut app);
    assert!(app.update(Msg::Media(MediaCommand::Next)).is_empty());
    // With repeat-all the queue wraps, so Next works again.
    app.queue.repeat = Repeat::All;
    let cmds = app.update(Msg::Media(MediaCommand::Next));
    assert!(
        cmds.iter()
            .any(|cmd| matches!(cmd.player_command(), Some(PlayerCmd::Load(_))))
    );
}

#[test]
fn seek_to_updates_position_and_bumps_epoch() {
    let mut app = app_with_queue(1);
    mark_loaded(&mut app);
    let epoch = app.playback.position_epoch;
    let cmds = app.update(Msg::Media(MediaCommand::SeekTo(42.0)));
    assert!(cmds.iter().any(|cmd| matches!(
        cmd.player_command(),
        Some(PlayerCmd::SeekAbsolute {
            seconds: pos,
            precision: crate::player::SeekPrecision::InteractiveFast,
        }) if (*pos - 42.0).abs() < 1e-9
    )));
    assert_eq!(app.playback.time_pos, Some(10.0));
    assert_eq!(
        app.playback.position_epoch, epoch,
        "seek state and epoch wait for player admission"
    );
    app.admit_player_intents_for_test(&cmds);
    assert_eq!(app.playback.time_pos, Some(42.0));
    assert_eq!(app.playback.position_epoch, epoch + 1);
}

#[test]
fn seek_to_out_of_range_is_ignored() {
    let mut app = app_with_queue(1);
    mark_loaded(&mut app);
    assert!(
        app.update(Msg::Media(MediaCommand::SeekTo(500.0)))
            .is_empty()
    );
    assert_eq!(app.playback.time_pos, Some(10.0));
}

#[test]
fn non_finite_rate_and_seek_do_not_poison_playback_state() {
    let mut app = app_with_queue(1);
    mark_loaded(&mut app);
    let pos_before = app.playback.time_pos;

    // A NaN Rate normalizes to a finite speed (via clamp_speed) instead of NaN.
    let _ = app.update(Msg::Media(MediaCommand::SetRate(f64::NAN)));
    assert!(app.playback.speed.is_finite());

    // Non-finite SetPosition / Seek are ignored; time_pos stays finite (unchanged).
    assert!(
        app.update(Msg::Media(MediaCommand::SeekTo(f64::NAN)))
            .is_empty()
    );
    assert!(
        app.update(Msg::Media(MediaCommand::SeekBy(f64::INFINITY)))
            .is_empty()
    );
    assert_eq!(app.playback.time_pos, pos_before);
}

#[test]
fn seek_ignored_for_live_radio() {
    let mut app = App::new(50);
    let mut station = Song::remote("radio1", "Some FM", "", "");
    station.playable = Some(crate::api::PlayableRef::RadioStream {
        url: "https://radio.example/stream".to_owned(),
    });
    app.queue.set(vec![station], 0);
    app.prefetch.loaded_video_id = Some("radio1".to_owned());
    assert!(
        app.update(Msg::Media(MediaCommand::SeekBy(10.0)))
            .is_empty()
    );
    assert!(
        app.update(Msg::Media(MediaCommand::SeekTo(10.0)))
            .is_empty()
    );
    assert!(!app.media_snapshot().caps.can_seek);
    assert!(app.media_snapshot().track.unwrap().is_live);
}

#[test]
fn shuffle_repeat_ignored_for_live_radio() {
    let mut app = App::new(50);
    let mut station = Song::remote("radio1", "Some FM", "", "");
    station.playable = Some(crate::api::PlayableRef::RadioStream {
        url: "https://radio.example/stream".to_owned(),
    });
    app.queue.set(vec![station], 0);
    // The TUI reinterprets these slots as live-sync controls on radio; an OS widget
    // toggle must neither mutate queue modes nor trigger a re-sync.
    assert!(
        app.update(Msg::Media(MediaCommand::SetShuffle(true)))
            .is_empty()
    );
    assert!(!app.queue.shuffle);
    assert!(
        app.update(Msg::Media(MediaCommand::SetRepeat(Repeat::All)))
            .is_empty()
    );
    assert_eq!(app.queue.repeat, Repeat::Off);
}

#[test]
fn shuffle_and_repeat_set_explicitly_and_persist() {
    let mut app = app_with_queue(3);
    let cmds = app.update(Msg::Media(MediaCommand::SetShuffle(true)));
    assert!(app.queue.shuffle);
    assert!(
        cmds.iter().any(
            |c| matches!(c, Cmd::Persist(PersistCmd::Config(cfg)) if cfg.shuffle == Some(true))
        )
    );
    // Same value again → no-op, no config churn.
    assert!(
        app.update(Msg::Media(MediaCommand::SetShuffle(true)))
            .is_empty()
    );

    let cmds = app.update(Msg::Media(MediaCommand::SetRepeat(Repeat::One)));
    assert_eq!(app.queue.repeat, Repeat::One);
    assert!(
        cmds.iter().any(
            |c| matches!(c, Cmd::Persist(PersistCmd::Config(cfg)) if cfg.repeat == Repeat::One)
        )
    );
    assert!(
        app.update(Msg::Media(MediaCommand::SetRepeat(Repeat::One)))
            .is_empty(),
        "same repeat value must not churn persisted config"
    );
}

#[test]
fn repeat_from_media_session_rejects_streaming_conflict_with_toast() {
    let mut app = app_with_queue(3);
    app.autoplay_streaming = true;
    app.config.autoplay_streaming = Some(true);
    app.status.text = "before".to_owned();
    app.dirty = false;

    let cmds = app.update(Msg::Media(MediaCommand::SetRepeat(Repeat::All)));

    assert!(
        cmds.is_empty(),
        "a rejection must not persist or emit effects"
    );
    assert_eq!(app.queue.repeat, Repeat::Off);
    assert_eq!(app.config.repeat, Repeat::Off);
    assert!(app.autoplay_streaming);
    assert_eq!(app.config.autoplay_streaming, Some(true));
    assert!(matches!(
        app.status.text.as_str(),
        "Can't use repeat while autoplay is on" | "자동재생 중에는 반복을 켤 수 없어요"
    ));
    assert!(app.dirty, "the localized rejection notice must redraw");

    // A legacy/inconsistent state may already contain both modes. Even an
    // idempotent MPRIS write must explain why repeat is incompatible instead of
    // silently disappearing behind the same-value no-op.
    app.queue.repeat = Repeat::All;
    app.config.repeat = Repeat::All;
    app.status.text = "before same-value conflict".to_owned();
    app.dirty = false;

    let cmds = app.update(Msg::Media(MediaCommand::SetRepeat(Repeat::All)));

    assert!(cmds.is_empty());
    assert_eq!(app.queue.repeat, Repeat::All);
    assert_eq!(app.config.repeat, Repeat::All);
    assert!(app.autoplay_streaming);
    assert!(matches!(
        app.status.text.as_str(),
        "Can't use repeat while autoplay is on" | "자동재생 중에는 반복을 켤 수 없어요"
    ));
    assert!(app.dirty, "same-value conflict notice must redraw");
}

#[test]
fn volume_maps_unit_range_to_percent() {
    let mut app = app_with_queue(1);
    let cmds = app.update(Msg::Media(MediaCommand::SetVolume(0.37)));
    assert_eq!(app.playback.volume, 50);
    assert!(
        cmds.iter()
            .any(|cmd| matches!(cmd.player_command(), Some(PlayerCmd::SetVolume(37))))
    );
    app.admit_player_intents_for_test(&cmds);
    assert_eq!(app.playback.volume, 37);
    // Out-of-range writes clamp (MPRIS spec: negative → 0).
    let cmds = app.update(Msg::Media(MediaCommand::SetVolume(-3.0)));
    assert_eq!(app.playback.volume, 37);
    app.admit_player_intents_for_test(&cmds);
    assert_eq!(app.playback.volume, 0);
}

#[test]
fn rate_zero_pauses_and_rate_sets_speed() {
    let mut app = app_with_queue(1);
    mark_loaded(&mut app);
    let cmds = app.update(Msg::Media(MediaCommand::SetRate(0.0)));
    assert!(cmds.iter().any(|cmd| matches!(
        cmd.player_command(),
        Some(PlayerCmd::SetProperty { name, value })
            if name == "pause" && value == &serde_json::Value::Bool(true)
    )));
    assert!(!app.playback.paused);
    app.admit_player_intents_for_test(&cmds);
    assert!(app.playback.paused);
    let cmds = app.update(Msg::Media(MediaCommand::SetRate(1.5)));
    assert!((app.playback.speed - 1.0).abs() < 1e-9);
    assert!(cmds.iter().any(|cmd| matches!(
        cmd.player_command(),
        Some(PlayerCmd::SetProperty { name, .. }) if name == "speed"
    )));
    app.admit_player_intents_for_test(&cmds);
    assert!((app.playback.speed - 1.5).abs() < 1e-9);
    // Clamped to the app's speed range.
    let cmds = app.update(Msg::Media(MediaCommand::SetRate(9.0)));
    assert!((app.playback.speed - 1.5).abs() < 1e-9);
    app.admit_player_intents_for_test(&cmds);
    assert!(app.playback.speed <= crate::config::SPEED_MAX);
}

#[test]
fn like_toggles_favorite_and_clears_dislike() {
    let mut app = app_with_queue(1);
    let id = app.queue.current().unwrap().video_id.clone();
    // Start disliked → Like clears the dislike and favorites the track.
    app.update(Msg::Media(MediaCommand::Dislike));
    assert!(app.signals.is_disliked(&id));
    app.update(Msg::Media(MediaCommand::Like));
    assert!(app.library.is_favorite(&id));
    assert!(!app.signals.is_disliked(&id));
    // Like again → back to neutral.
    app.update(Msg::Media(MediaCommand::Like));
    assert!(!app.library.is_favorite(&id));
}

#[test]
fn dislike_clears_favorite() {
    let mut app = app_with_queue(1);
    let id = app.queue.current().unwrap().video_id.clone();
    app.update(Msg::Media(MediaCommand::Like));
    assert!(app.library.is_favorite(&id));
    app.update(Msg::Media(MediaCommand::Dislike));
    assert!(!app.library.is_favorite(&id));
    assert!(app.signals.is_disliked(&id));
    app.update(Msg::Media(MediaCommand::Dislike));
    assert!(!app.signals.is_disliked(&id));
}

#[test]
fn stop_keeps_queue_but_unloads() {
    let mut app = app_with_queue(2);
    mark_loaded(&mut app);
    let epoch = app.playback.position_epoch;
    let cmds = app.update(Msg::Media(MediaCommand::Stop));
    assert!(
        cmds.iter()
            .any(|cmd| matches!(cmd.player_command(), Some(PlayerCmd::Stop)))
    );
    assert!(!app.playback.paused, "Stop waits for player admission");
    assert_eq!(app.playback.time_pos, Some(10.0));
    assert_eq!(app.playback.position_epoch, epoch);
    assert!(!app.current_needs_load());
    app.admit_player_intents_for_test(&cmds);
    assert!(app.playback.paused);
    assert_eq!(app.playback.time_pos, None);
    assert_eq!(app.playback.position_epoch, epoch.wrapping_add(1));
    assert_eq!(app.queue.len(), 2);
    assert!(app.current_needs_load());
    // Play after Stop reloads from the start.
    let cmds = app.update(Msg::Media(MediaCommand::Play));
    assert!(
        cmds.iter()
            .any(|cmd| matches!(cmd.player_command(), Some(PlayerCmd::Load(_))))
    );
}

#[test]
fn open_uri_plays_parsed_video() {
    let mut app = app_with_queue(1);
    mark_loaded(&mut app);
    let cmds = app.update(Msg::Media(MediaCommand::OpenUri(
        "https://music.youtube.com/watch?v=dQw4w9WgXcQ&feature=share".to_owned(),
    )));
    let _follow_ups = app.admit_player_intents_with_followups_for_test(&cmds);
    assert_eq!(app.queue.current().unwrap().video_id, "dQw4w9WgXcQ");
    assert!(cmds.iter().any(|cmd| matches!(
        cmd.player_command(),
        Some(PlayerCmd::Load(url)) if url.contains("dQw4w9WgXcQ")
    )));
    // The rest of the queue is preserved (play-now semantics).
    assert_eq!(app.queue.len(), 2);
}

#[test]
fn open_uri_rejects_foreign_urls() {
    let mut app = app_with_queue(1);
    for uri in [
        "https://example.com/watch?v=dQw4w9WgXcQ",
        "not a url",
        "https://youtube.com/playlist?list=abc",
    ] {
        assert!(
            app.update(Msg::Media(MediaCommand::OpenUri(uri.to_owned())))
                .is_empty()
        );
    }
}

#[test]
fn parse_video_id_variants() {
    for uri in [
        "https://music.youtube.com/watch?v=dQw4w9WgXcQ",
        "https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=10",
        "https://youtube.com/watch?feature=x&v=dQw4w9WgXcQ",
        "http://youtu.be/dQw4w9WgXcQ",
        "https://youtu.be/dQw4w9WgXcQ?si=abc",
        // New forms recognized by the widened parser.
        "https://www.youtube.com/shorts/dQw4w9WgXcQ",
        "https://music.youtube.com/embed/dQw4w9WgXcQ?rel=0",
        "https://www.youtube.com/live/dQw4w9WgXcQ",
        "https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ",
        // Host case-folding, trailing-dot, and scheme case-folding.
        "https://WWW.YOUTUBE.COM/watch?v=dQw4w9WgXcQ",
        "https://youtube.com./watch?v=dQw4w9WgXcQ",
        "HTTPS://www.youtube.com/watch?v=dQw4w9WgXcQ",
        // watch + list resolves to the VIDEO (user's choice), not the playlist.
        "https://www.youtube.com/watch?v=dQw4w9WgXcQ&list=PLabcdef",
    ] {
        assert_eq!(
            parse_youtube_video_id(uri).as_deref(),
            Some("dQw4w9WgXcQ"),
            "{uri}"
        );
    }
    assert_eq!(parse_youtube_video_id("https://youtu.be/x"), None);
    // Negatives that must stay None.
    for uri in [
        "https://example.com/shorts/dQw4w9WgXcQ", // wrong host
        "https://www.youtube-nocookie.com/watch?v=dQw4w9WgXcQ", // nocookie only via /embed/
        "https://www.youtube.com/shorts/-UfI1X-MSighttps://youtu.be/x", // concatenated paste
    ] {
        assert_eq!(parse_youtube_video_id(uri), None, "{uri}");
    }
    // watch+list stays a video for the id parser AND is not a playlist for the playlist parser.
    assert_eq!(
        crate::media::parse_youtube_playlist_id(
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ&list=PLabcdef"
        ),
        None
    );
}

#[test]
fn snapshot_reflects_transport_and_caps() {
    let mut app = app_with_queue(2);
    // A restored (seeded, never loaded) session parks paused.
    app.playback.paused = true;
    let snap = app.media_snapshot();
    // Seeded but paused/not loaded → Paused with metadata (resume-friendly).
    assert_eq!(snap.status, MediaPlaybackStatus::Paused);
    let track = snap.track.as_ref().unwrap();
    assert_eq!(track.title, "Track 0");
    assert_eq!(track.artist, "Artist");
    // Catalog duration string parses until mpv reports the real length.
    assert_eq!(track.duration, Some(180.0));
    assert!(snap.caps.can_next && snap.caps.can_previous && snap.caps.can_play);
    assert!(!snap.caps.can_seek); // not loaded yet

    mark_loaded(&mut app);
    let snap = app.media_snapshot();
    assert_eq!(snap.status, MediaPlaybackStatus::Playing);
    assert!(snap.caps.can_seek);
    assert!((snap.position - 10.0).abs() < 1e-9);
    assert_eq!(
        snap.track.as_ref().unwrap().url.as_deref(),
        Some("https://music.youtube.com/watch?v=id0")
    );
}

#[test]
fn snapshot_idle_is_stopped_without_track() {
    let app = App::new(50);
    let snap = app.media_snapshot();
    assert!(snap.track.is_none());
    assert_eq!(snap.status, MediaPlaybackStatus::Stopped);
    assert!(!snap.caps.can_play);
}

#[test]
fn snapshot_artwork_only_matches_current_track() {
    let mut app = app_with_queue(2);
    app.media_art = Some(crate::media::artwork::MediaArtworkReady {
        key: "id1".to_owned(),
        path: std::path::PathBuf::from("/tmp/id1.jpg"),
    });
    // Art for a *different* track is not surfaced.
    assert!(app.media_snapshot().track.unwrap().art_file.is_none());
    app.media_art = Some(crate::media::artwork::MediaArtworkReady {
        key: "id0".to_owned(),
        path: std::path::PathBuf::from("/tmp/id0.jpg"),
    });
    assert!(app.media_snapshot().track.unwrap().art_file.is_some());
}

#[test]
fn pause_flip_rebases_position_clock() {
    let mut app = app_with_queue(1);
    mark_loaded(&mut app);
    app.playback.time_pos_at = None;
    app.update(PlayerMsg::Paused(true));
    assert!(
        app.playback.time_pos_at.is_some(),
        "pause flip rebases the clock"
    );
}
