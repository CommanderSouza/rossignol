use super::*;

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
