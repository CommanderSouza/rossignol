use super::*;

#[test]
fn settings_playback_changes_emit_live_player_commands() {
    let mut app = App::new(100);
    app.open_settings();

    focus_settings_field(&mut app, SettingsTab::Playback, Field::Speed);
    let mut cmds = app.settings_change(1);
    assert!(matches!(
        cmds.first().and_then(Cmd::player_command),
        Some(PlayerCmd::SetProperty { name, value })
            if name == "speed" && value.as_f64().is_some_and(|v| v > 1.0)
    ));
    admit_player_transition(&mut app, &mut cmds);

    focus_settings_field(&mut app, SettingsTab::Playback, Field::Normalize);
    let mut cmds = app.settings_change(1);
    assert!(
        matches!(
            cmds.first().and_then(Cmd::player_command),
            Some(PlayerCmd::SetAudioFilter(_))
        ),
        "normalize rebuilds the audio-filter chain"
    );
    admit_player_transition(&mut app, &mut cmds);

    focus_settings_field(&mut app, SettingsTab::Playback, Field::Band(0));
    let mut cmds = app.settings_change(1);
    assert!(
        matches!(
            cmds.first().and_then(Cmd::player_command),
            Some(PlayerCmd::SetAudioFilter(_))
        ),
        "first non-zero EQ band creates the filter chain"
    );
    admit_player_transition(&mut app, &mut cmds);
    let cmds = app.settings_change(1);
    assert!(
        matches!(
            cmds.first().and_then(Cmd::player_command),
            Some(PlayerCmd::AfCommand { .. })
        ),
        "subsequent active EQ edits update the labeled band"
    );
}

#[test]
fn settings_text_fields_persist_download_dir() {
    let mut app = App::new(100);
    app.open_settings();

    let new_dir = std::env::temp_dir().join(format!("ytt-downloads-{}", std::process::id()));
    focus_settings_field(&mut app, SettingsTab::General, Field::DownloadDir);
    app.settings.as_mut().unwrap().draft.download_dir = new_dir.display().to_string();
    let cmds = app.settings_persist_text_field(Field::DownloadDir);
    assert_eq!(app.config.download_dir.as_deref(), Some(new_dir.as_path()));
    assert!(
        cmds.iter()
            .any(|c| matches!(c, Cmd::Download(DownloadCmd::SetDir(path)) if path == &new_dir))
    );
    assert!(
        cmds.iter()
            .any(|c| matches!(c, Cmd::Download(DownloadCmd::Scan(path)) if path == &new_dir))
    );
    let saved = save_config(&cmds).expect("download directory change saves config");
    assert_eq!(saved.download_dir.as_deref(), Some(new_dir.as_path()));
}

#[test]
fn ctrl_backspace_edits_settings_paths() {
    let mut app = App::new(100);
    app.open_settings();
    focus_settings_field(&mut app, SettingsTab::General, Field::CookiesFile);
    {
        let settings = app.settings.as_mut().unwrap();
        settings.draft.cookies_file = "/one two".to_owned();
        settings.text_cursor = TextCursor::at_end(&settings.draft.cookies_file);
        settings.editing_text = true;
    }
    app.update(Msg::Key(ctrl(KeyCode::Backspace)));
    assert_eq!(app.settings.as_ref().unwrap().draft.cookies_file, "/one ");
}

#[test]
fn settings_change_updates_stored_selectors_and_toggles_across_tabs() {
    let mut app = App::new(100);
    app.open_settings();

    macro_rules! change_stored {
        ($tab:expr, $field:expr) => {{
            focus_settings_field(&mut app, $tab, $field);
            let cmds = app.settings_change(1);
            assert!(cmds.is_empty(), "{:?} emitted {} cmds", $field, cmds.len());
        }};
    }

    {
        let draft = &mut app.settings.as_mut().unwrap().draft;
        draft.search.source = SearchSource::Youtube;
        draft.search.streaming_source = SearchSource::Youtube;
        draft.search.youtube = true;
        draft.search.radio_browser = true;
        draft.autoplay_on_start = false;
        draft.enqueue_next = true;
        draft.seek_seconds = 10.0;
        draft.mouse_wheel_volume = true;
        draft.gapless = true;
        draft.media_controls = true;
        draft.ai_enabled = true;
        draft.autoplay_streaming = false;
        draft.streaming_mode = crate::streaming::StreamingMode::Balanced;
    }

    change_stored!(SettingsTab::General, Field::AutoplayOnStart);
    assert!(app.settings.as_ref().unwrap().draft.autoplay_on_start);
    change_stored!(SettingsTab::General, Field::EnqueueNext);
    assert!(!app.settings.as_ref().unwrap().draft.enqueue_next);

    change_stored!(SettingsTab::Playback, Field::SeekInterval);
    assert_eq!(app.settings.as_ref().unwrap().draft.seek_seconds, 11.0);
    change_stored!(SettingsTab::Playback, Field::MouseWheelVolume);
    assert!(!app.settings.as_ref().unwrap().draft.mouse_wheel_volume);
    change_stored!(SettingsTab::Playback, Field::Gapless);
    assert!(!app.settings.as_ref().unwrap().draft.gapless);
    change_stored!(SettingsTab::Playback, Field::MediaControls);
    assert!(!app.settings.as_ref().unwrap().draft.media_controls);

    change_stored!(SettingsTab::Ai, Field::AiEnabled);
    assert!(!app.settings.as_ref().unwrap().draft.ai_enabled);
    change_stored!(SettingsTab::Playback, Field::AutoplayStreaming);
    assert!(app.settings.as_ref().unwrap().draft.autoplay_streaming);
    change_stored!(SettingsTab::Ai, Field::StreamingMode);
    assert_eq!(
        app.settings.as_ref().unwrap().draft.streaming_mode,
        crate::streaming::StreamingMode::Discovery
    );
}
