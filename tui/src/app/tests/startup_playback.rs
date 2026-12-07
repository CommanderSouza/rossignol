use super::*;

#[test]
fn space_toggles_pause_and_emits_cmd() {
    let mut app = App::new(100);
    let cmds = app.update(Msg::Key(key(KeyCode::Char(' '))));
    assert!(
        !app.playback.paused,
        "pause state must wait for player admission"
    );
    assert!(matches!(
        cmds.as_slice(),
        [cmd] if matches!(
            cmd.player_command(),
            Some(PlayerCmd::SetProperty { name, value })
                if name == "pause" && value == &serde_json::Value::Bool(true)
        )
    ));
    app.admit_player_intents_for_test(&cmds);
    assert!(app.playback.paused);
}

#[test]
fn restores_last_history_track_without_autoplaying() {
    let mut app = App::new(100);
    app.library_mut().record_play(&songs(2)[0]);
    app.library_mut().record_play(&songs(2)[1]);
    app.restore_last_played_from_library();
    assert_eq!(app.queue.len(), 1);
    assert_eq!(current(&app), "id1");
    assert!(app.playback.paused);
    assert!(app.prefetch.loaded_video_id.is_none());
}

#[test]
fn autoplay_on_start_plays_restored_track_when_enabled() {
    let mut app = App::new(100);
    app.library_mut().record_play(&songs(1)[0]);
    app.restore_last_played_from_library();
    app.config.autoplay_on_start = Some(true);
    // The launch trigger loads the restored track and starts it (no key press).
    let cmds = app.update(Msg::Autoplay);
    assert_loads_video(&cmds, "id0");
    assert!(app.prefetch.loaded_video_id.is_none());
    assert!(app.playback.paused);
    let follow_ups = app.admit_player_intents_with_followups_for_test(&cmds);
    assert!(
        follow_ups
            .iter()
            .all(|cmd| cmd.player_commands().next().is_none())
    );
    assert_eq!(app.prefetch.loaded_video_id.as_deref(), Some("id0"));
    assert!(!app.playback.paused);
}

#[test]
fn restores_normal_session_mode_from_song_history() {
    let mut app = App::new(100);
    app.library_mut().record_play(&radio_station("station"));
    app.library_mut().record_play(&songs(1)[0]);

    app.restore_last_played_from_library();

    assert_eq!(app.queue.len(), 1);
    assert_eq!(current(&app), "id0");
    assert!(app.playback.paused);
}

#[test]
fn up_down_adjust_volume_in_player_mode() {
    let mut app = App::new(50);
    let cmds = app.update(Msg::Key(key(KeyCode::Up)));
    assert_eq!(
        app.playback.volume, 50,
        "volume must wait for player admission"
    );
    assert!(matches!(
        cmds.as_slice(),
        [cmd] if matches!(cmd.player_command(), Some(PlayerCmd::SetVolume(55)))
    ));
    app.admit_player_intents_for_test(&cmds);
    assert_eq!(app.playback.volume, 55);

    let cmds = app.update(Msg::Key(key(KeyCode::Down)));
    assert_eq!(app.playback.volume, 55);
    assert!(matches!(
        cmds.as_slice(),
        [cmd] if matches!(cmd.player_command(), Some(PlayerCmd::SetVolume(50)))
    ));
    app.admit_player_intents_for_test(&cmds);
    assert_eq!(app.playback.volume, 50);
}
