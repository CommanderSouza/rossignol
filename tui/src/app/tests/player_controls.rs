use super::*;

#[test]
fn next_and_prev_keys_move_through_queue() {
    let mut app = app_playing(3, 0);
    let mut cmds = app.update(Msg::Key(key(KeyCode::Char('.'))));
    admit_player_transition(&mut app, &mut cmds);
    assert_eq!(current(&app), "id1");
    let mut cmds = app.update(Msg::Key(key(KeyCode::Char(','))));
    admit_player_transition(&mut app, &mut cmds);
    assert_eq!(current(&app), "id0");
}

#[test]
fn delete_on_player_removes_current_and_loads_next() {
    let mut app = app_playing(3, 0);

    let mut cmds = app.update(Msg::Key(key(KeyCode::Delete)));

    assert_eq!(app.queue.len(), 3, "removal waits for player admission");
    assert_eq!(current(&app), "id0");
    assert_loads_video(&cmds, "id1");
    admit_player_transition(&mut app, &mut cmds);
    assert_eq!(app.queue.len(), 2);
    assert_eq!(current(&app), "id1");
    assert!(
        app.queue.ordered().iter().all(|s| s.video_id != "id0"),
        "deleted current track should be removed from the queue"
    );
}

#[test]
fn r_cycles_repeat_and_persists() {
    let mut app = app_playing(3, 0);
    assert_eq!(app.queue.repeat, crate::queue::Repeat::Off);
    let cmds = app.update(Msg::Key(key(KeyCode::Char('r'))));
    assert_eq!(app.queue.repeat, crate::queue::Repeat::All);
    let saved = save_config(&cmds).expect("a SaveConfig cmd");
    assert_eq!(saved.repeat, crate::queue::Repeat::All);
}

#[test]
fn s_enters_search_and_x_toggles_shuffle() {
    let mut app = app_playing(3, 0);
    assert!(!app.queue.shuffle);
    app.update(Msg::Key(key(KeyCode::Char('s'))));
    assert_eq!(app.mode, Mode::Search);
    assert!(!app.queue.shuffle);

    let mut app = app_playing(3, 0);
    let cmds = app.update(Msg::Key(key(KeyCode::Char('x'))));
    assert!(app.queue.shuffle);
    let saved = save_config(&cmds).expect("a SaveConfig cmd");
    assert_eq!(saved.shuffle, Some(true));
    // Shuffle keeps the current track current.
    assert_eq!(current(&app), "id0");
}

#[test]
fn ctrl_r_toggles_autoplay_streaming() {
    let mut app = app_playing(3, 0);
    assert!(!app.autoplay_streaming);
    let cmds = app.update(Msg::Key(ctrl(KeyCode::Char('r'))));
    assert!(app.autoplay_streaming);
    assert_eq!(
        save_config(&cmds)
            .expect("a SaveConfig cmd")
            .autoplay_streaming,
        Some(true)
    );
    // Plain `r` while autoplay is on is now refused (they're mutually exclusive in music mode):
    // repeat stays Off, a status message is shown, and autoplay is untouched.
    app.update(Msg::Key(key(KeyCode::Char('r'))));
    assert!(app.autoplay_streaming);
    assert_eq!(app.queue.repeat, crate::queue::Repeat::Off);
    assert!(!app.status.text.is_empty());
    let cmds = app.update(Msg::Key(ctrl(KeyCode::Char('r'))));
    assert!(!app.autoplay_streaming);
    assert_eq!(
        save_config(&cmds)
            .expect("a SaveConfig cmd")
            .autoplay_streaming,
        Some(false)
    );
}
