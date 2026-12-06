use super::*;

#[test]
fn album_art_quality_cycles_persists_and_refetches_the_current_remote_track() {
    let mut app = app_playing(1, 0);
    app.config.album_art = Some(true);
    app.art.picker = Some(Picker::halfblocks());
    app.art.video_id = Some("id0".to_owned());

    app.open_settings();
    focus_settings_field(&mut app, SettingsTab::Playback, Field::AlbumArtQuality);
    assert!(app.settings_change(1).is_empty()); // High -> Original
    assert_eq!(
        app.settings.as_ref().unwrap().draft.album_art_quality,
        crate::config::AlbumArtQuality::Original
    );

    let mut cmds = app.update(Msg::Key(key(KeyCode::Esc)));
    admit_player_transition(&mut app, &mut cmds);
    assert_eq!(
        app.config.album_art_quality,
        crate::config::AlbumArtQuality::Original
    );
    assert!(app.art.loading);
    assert!(cmds.iter().any(|cmd| matches!(
        cmd,
        Cmd::FetchArtwork {
            video_id,
            source: ArtSource::Remote {
                quality: crate::config::AlbumArtQuality::Original,
                ..
            },
        } if video_id == "id0"
    )));
    assert_eq!(
        save_config(&cmds)
            .expect("quality save persists config")
            .album_art_quality,
        crate::config::AlbumArtQuality::Original
    );
}

#[test]
fn remote_album_art_quality_change_does_not_refetch_a_loaded_local_cover() {
    let mut app = App::new(100);
    let song = Song::local_file(std::path::PathBuf::from("/music/local.m4a"));
    let video_id = song.video_id.clone();
    app.queue.set(vec![song], 0);
    app.config.album_art = Some(true);
    app.art.picker = Some(Picker::halfblocks());
    app.art.video_id = Some(video_id.clone());

    app.open_settings();
    focus_settings_field(&mut app, SettingsTab::Playback, Field::AlbumArtQuality);
    assert!(app.settings_change(1).is_empty());
    let mut cmds = app.update(Msg::Key(key(KeyCode::Esc)));
    admit_player_transition(&mut app, &mut cmds);

    assert_eq!(app.art.video_id.as_deref(), Some(video_id.as_str()));
    assert!(
        !cmds
            .iter()
            .any(|cmd| matches!(cmd, Cmd::FetchArtwork { .. }))
    );
}

#[test]
fn unchanged_album_art_quality_keeps_the_loaded_remote_cover() {
    let mut app = app_playing(1, 0);
    app.config.album_art = Some(true);
    app.art.picker = Some(Picker::halfblocks());
    app.art.video_id = Some("id0".to_owned());

    app.open_settings();
    let mut cmds = app.update(Msg::Key(key(KeyCode::Esc)));
    admit_player_transition(&mut app, &mut cmds);

    assert_eq!(app.art.video_id.as_deref(), Some("id0"));
    assert!(
        !cmds
            .iter()
            .any(|cmd| matches!(cmd, Cmd::FetchArtwork { .. }))
    );
}

#[test]
fn settings_search_provider_toggles_normalize_selected_sources() {
    let mut app = App::new(100);
    app.open_settings();
    {
        let draft = &mut app.settings.as_mut().unwrap().draft.search;
        draft.source = SearchSource::Youtube;
        draft.streaming_source = SearchSource::Youtube;
        draft.youtube = true;
        draft.radio_browser = true;
    }

    focus_settings_field(&mut app, SettingsTab::General, Field::SearchYoutube);
    app.settings_change(1);

    let draft = &app.settings.as_ref().unwrap().draft.search;
    assert!(!draft.youtube);
    assert_eq!(draft.source, SearchSource::RadioBrowser);
    assert_eq!(draft.streaming_source, SearchSource::Youtube);

    focus_settings_field(&mut app, SettingsTab::General, Field::SearchYoutube);
    app.settings_change(1);
    assert!(app.settings.as_ref().unwrap().draft.search.youtube);
}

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
fn local_crossfade_slider_runs_off_to_three_seconds_and_survives_a_save() {
    let _guard = crate::i18n::lock_for_test();
    crate::i18n::set_language(crate::i18n::Language::English);
    let mut app = app_playing(1, 0);

    app.open_settings();
    focus_settings_field(&mut app, SettingsTab::Playback, Field::LocalCrossfade);
    assert_eq!(
        app.settings.as_ref().unwrap().draft.local_crossfade,
        crate::crossfade::LocalCrossfade::Off,
        "a config without the key opens at Off"
    );
    assert_eq!(
        app.settings
            .as_ref()
            .unwrap()
            .draft
            .value_display(Field::LocalCrossfade),
        "Off"
    );

    assert!(app.settings_change(-1).is_empty());
    assert_eq!(
        app.settings.as_ref().unwrap().draft.local_crossfade,
        crate::crossfade::LocalCrossfade::Off
    );
    for _ in 0..40 {
        assert!(app.settings_change(1).is_empty());
    }
    assert_eq!(
        app.settings
            .as_ref()
            .unwrap()
            .draft
            .value_display(Field::LocalCrossfade),
        "3.0s"
    );
    for _ in 0..15 {
        app.settings_change(-1);
    }
    assert_eq!(
        app.settings
            .as_ref()
            .unwrap()
            .draft
            .value_display(Field::LocalCrossfade),
        "1.5s"
    );

    let mut cmds = app.update(Msg::Key(key(KeyCode::Esc)));
    admit_player_transition(&mut app, &mut cmds);
    assert_eq!(
        app.audio.local_crossfade,
        crate::crossfade::LocalCrossfade::from_tenths(15)
    );
    assert_eq!(
        save_config(&cmds)
            .expect("crossfade save persists config")
            .effective_local_crossfade(),
        crate::crossfade::LocalCrossfade::from_tenths(15)
    );
}

#[test]
fn the_crossfade_row_admits_that_this_build_cannot_overlap() {
    let _guard = crate::i18n::lock_for_test();
    crate::i18n::set_language(crate::i18n::Language::English);
    let mut app = app_playing(1, 0);
    app.open_settings();

    focus_settings_field(&mut app, SettingsTab::Playback, Field::Speed);
    let buffer = render_app_buffer(&app, 120, 40);
    assert!(
        !buffer_contains(&buffer, "cannot overlap"),
        "the caveat belongs to the crossfade row, not to every Playback row"
    );

    focus_settings_field(&mut app, SettingsTab::Playback, Field::LocalCrossfade);
    let buffer = render_app_buffer(&app, 120, 40);
    assert!(
        crate::crossfade::overlap_support().is_available()
            || buffer_contains(&buffer, "this build cannot overlap two files"),
        "an unsupported build must say so where the slider is"
    );
}

#[test]
fn settings_reset_all_turns_local_crossfade_off() {
    let mut app = app_playing(1, 0);
    app.config.local_crossfade_secs = Some(2.0);
    app.audio.local_crossfade = app.config.effective_local_crossfade();

    app.open_settings();
    let mut reset = app.settings_reset_all();
    admit_player_transition(&mut app, &mut reset);
    assert_eq!(
        app.settings.as_ref().unwrap().draft.local_crossfade,
        crate::crossfade::LocalCrossfade::Off
    );

    let mut cmds = app.update(Msg::Key(key(KeyCode::Esc)));
    assert!(
        cmds.iter().any(|cmd| {
            cmd.player_commands()
                .any(|command| matches!(command, PlayerCmd::SetOverlap(false)))
        }),
        "saving Off retires the extra deck"
    );
    admit_player_transition(&mut app, &mut cmds);
    assert_eq!(
        app.audio.local_crossfade,
        crate::crossfade::LocalCrossfade::Off
    );
    assert_eq!(
        save_config(&cmds)
            .expect("reset save persists config")
            .effective_local_crossfade(),
        crate::crossfade::LocalCrossfade::Off
    );
}

#[test]
fn saving_an_already_off_crossfade_does_not_retire_the_extra_deck() {
    let mut app = app_playing(1, 0);
    assert!(app.audio.local_crossfade.is_off());

    app.open_settings();
    let cmds = app.update(Msg::Key(key(KeyCode::Esc)));

    assert!(
        !cmds.iter().any(|cmd| {
            cmd.player_commands()
                .any(|command| matches!(command, PlayerCmd::SetOverlap(false)))
        }),
        "SetOverlap(false) belongs only to an enabled-to-Off transition"
    );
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
        draft.mouse = true;
        draft.album_art = true;
        draft.autoplay_on_start = false;
        draft.enqueue_next = true;
        draft.seek_seconds = 10.0;
        draft.mouse_wheel_volume = true;
        draft.gapless = true;
        draft.media_controls = true;
        draft.ai_enabled = true;
        draft.autoplay_streaming = false;
        draft.streaming_mode = crate::streaming::StreamingMode::Balanced;
        draft.theme.set_preset(crate::theme::ThemePreset::Default);
        draft.animations.fps = crate::config::FPS_DEFAULT;
        draft.animations.pause_unfocused = true;
        draft.animations.master = false;
        draft.animations.title = false;
    }

    change_stored!(SettingsTab::General, Field::Mouse);
    assert!(!app.settings.as_ref().unwrap().draft.mouse);
    change_stored!(SettingsTab::General, Field::AlbumArt);
    assert!(!app.settings.as_ref().unwrap().draft.album_art);
    change_stored!(SettingsTab::General, Field::AutoplayOnStart);
    assert!(app.settings.as_ref().unwrap().draft.autoplay_on_start);
    change_stored!(SettingsTab::General, Field::EnqueueNext);
    assert!(!app.settings.as_ref().unwrap().draft.enqueue_next);

    change_stored!(SettingsTab::General, Field::SearchRadioBrowser);
    assert!(!app.settings.as_ref().unwrap().draft.search.radio_browser);

    change_stored!(SettingsTab::Playback, Field::SeekInterval);
    assert_eq!(app.settings.as_ref().unwrap().draft.seek_seconds, 11.0);
    change_stored!(SettingsTab::Playback, Field::LocalCrossfade);
    assert_eq!(
        app.settings.as_ref().unwrap().draft.local_crossfade,
        crate::crossfade::LocalCrossfade::from_tenths(1)
    );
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

    change_stored!(SettingsTab::Graphics, Field::ThemePreset);
    assert_eq!(
        app.settings.as_ref().unwrap().draft.theme.preset_enum(),
        crate::theme::ThemePreset::Midnight
    );
    assert_eq!(app.theme.preset_enum(), crate::theme::ThemePreset::Midnight);
    change_stored!(SettingsTab::Graphics, Field::BackgroundNone);
    assert!(
        app.settings
            .as_ref()
            .unwrap()
            .draft
            .theme
            .is_role_transparent(crate::theme::ThemeRole::Background)
    );
    change_stored!(SettingsTab::Graphics, Field::AnimFps);
    assert_eq!(
        app.settings.as_ref().unwrap().draft.animations.fps,
        crate::config::FPS_DEFAULT + settings::ANIM_FPS_STEP
    );
    change_stored!(SettingsTab::Graphics, Field::AnimPauseUnfocused);
    assert!(
        !app.settings
            .as_ref()
            .unwrap()
            .draft
            .animations
            .pause_unfocused
    );
    change_stored!(SettingsTab::Graphics, Field::AnimMaster);
    assert!(app.settings.as_ref().unwrap().draft.animations.master);
    change_stored!(SettingsTab::Graphics, Field::AnimTitle);
    assert!(app.settings.as_ref().unwrap().draft.animations.title);
    change_stored!(SettingsTab::Graphics, Field::AnimVisualizer);
    assert!(app.settings.as_ref().unwrap().draft.animations.visualizer);
}
