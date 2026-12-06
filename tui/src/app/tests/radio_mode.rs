use super::*;

#[test]
fn track_load_carries_owner_known_live_context_without_duration_inference() {
    let mut app = App::new(50);
    app.queue.set(vec![radio_station("finite-dvr")], 0);
    let radio = app.load_song(app.queue.current().cloned());
    assert_eq!(
        load_source_context(&radio),
        Some(crate::player::MediaSourceContext::Live)
    );

    app.queue.set(songs(1), 0);
    let on_demand = app.load_song(app.queue.current().cloned());
    assert_eq!(
        load_source_context(&on_demand),
        Some(crate::player::MediaSourceContext::OnDemand)
    );
}

#[test]
fn alt_shift_r_opens_radio_without_changing_playback() {
    let mut app = app_playing(1, 0);
    let theme_before = app.theme.clone();
    assert!(
        app.search_config_for_mode()
            .selectable_sources()
            .contains(&SearchSource::RadioBrowser)
    );

    let cmds = app.update(Msg::Key(alt_shift(KeyCode::Char('r'))));
    assert!(cmds.is_empty());
    assert_eq!(app.active_music_source(), Some(MusicSource::Search));
    assert_eq!(app.search.source, SearchSource::RadioBrowser);
    assert_eq!(app.queue.current().unwrap().video_id, "id0");
    assert_eq!(app.theme, theme_before);
}

#[test]
fn alt_shift_r_radio_shortcut_is_bound_on_the_player() {
    let mut app = App::new(100);

    app.mode = Mode::Search;
    app.update(Msg::Key(alt_shift(KeyCode::Char('r'))));

    app.mode = Mode::Library;
    app.update(Msg::Key(alt_shift(KeyCode::Char('r'))));

    app.mode = Mode::Player;
    app.update(Msg::Key(alt_shift(KeyCode::Char('r'))));
    assert_eq!(app.active_music_source(), Some(MusicSource::Search));
    assert_eq!(app.search.source, SearchSource::RadioBrowser);
}

#[test]
fn settings_enqueue_next_toggle_persists_on_close() {
    let mut app = App::new(100);
    app.open_settings();
    let row = SettingsTab::General
        .fields()
        .iter()
        .position(|f| *f == Field::EnqueueNext)
        .expect("enqueue-next setting");
    app.settings.as_mut().unwrap().row = row;

    app.settings_change(1);
    assert!(app.settings.as_ref().unwrap().draft.enqueue_next);
    let mut cmds = app.close_settings();
    admit_player_transition(&mut app, &mut cmds);

    assert!(app.config.effective_enqueue_next());
    assert!(
        cmds.iter()
            .any(|c| matches!(c, Cmd::Persist(PersistCmd::Config(_))))
    );
}

/// Read one buffer row as a string of cell symbols (index == column, one symbol per cell).

#[test]
fn autoplay_streaming_does_not_extend_from_radio_browser_streams() {
    let mut app = App::new(100);
    app.autoplay_streaming = true;
    app.queue.set(vec![radio_station("station-seed")], 0);
    app.mode = Mode::Player;

    let mut cmds = app.load_song(app.queue.current().cloned());
    admit_player_transition(&mut app, &mut cmds);

    assert!(
        !cmds
            .iter()
            .any(|c| matches!(c, Cmd::StreamingFallback { .. }))
    );
    assert!(app.library.history.is_empty());
    assert_eq!(app.library.radios.len(), 1);
}
