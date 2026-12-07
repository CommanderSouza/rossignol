use super::*;

#[test]
fn stale_media_stop_is_rejected_before_stop_reaches_player() {
    let mut app = app_playing(2, 0);
    let loaded = app.prefetch.loaded_video_id.clone();
    let epoch = app.playback.position_epoch;
    let cmds = app.update(Msg::Media(crate::media::MediaCommand::Stop));

    app.queue.toggle_shuffle();
    assert_rejected_before_send(&mut app, cmds);

    assert!(!app.playback.paused);
    assert_eq!(app.prefetch.loaded_video_id, loaded);
    assert_eq!(app.playback.position_epoch, epoch);
}

#[test]
fn stale_settings_preview_and_save_are_rejected_before_audio_reaches_player() {
    let mut preview_app = App::new(100);
    preview_app.open_settings();
    let preview = preview_app.settings_preview_speed(1);
    preview_app.playback.speed = 1.25;

    assert_rejected_before_send(&mut preview_app, preview);
    assert_eq!(preview_app.settings.as_deref().unwrap().draft.speed, 1.0);

    let mut save_app = App::new(100);
    save_app.open_settings();
    let save = save_app.close_settings();
    save_app.settings.as_deref_mut().unwrap().draft.download_dir = "newer-dir".to_owned();

    assert_rejected_before_send(&mut save_app, save);
    assert_eq!(save_app.mode, Mode::Settings);
    assert_eq!(
        save_app.settings.as_deref().unwrap().draft.download_dir,
        "newer-dir"
    );
}

#[test]
fn stale_track_plan_is_rejected_before_load_reaches_player() {
    let mut app = app_playing(3, 0);
    let cmds = app.update(Msg::Key(key(KeyCode::Char('.'))));

    app.queue.toggle_shuffle();
    assert_rejected_before_send(&mut app, cmds);

    assert_eq!(current(&app), "id0");
}
