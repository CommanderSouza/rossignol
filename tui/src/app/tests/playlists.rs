use super::*;

#[test]
fn enter_opens_a_playlist_and_back_returns_to_the_list() {
    let mut app = app_with_playlists();
    app.update(Msg::Key(key(KeyCode::Enter))); // open "Alpha"
    assert_eq!(app.library_ui.open_playlist.as_deref(), Some("alpha"));
    assert_eq!(row_ids(&app), vec!["a1", "a2"]);

    app.update(Msg::Key(key(KeyCode::Char('q')))); // back to the playlist list
    assert_eq!(app.mode, Mode::Library);
    assert!(app.library_ui.open_playlist.is_none());
    assert_eq!(app.library_ui.selected, 0); // cursor restored to "Alpha"

    app.update(Msg::Key(key(KeyCode::Char('q')))); // and out of the Library
    assert_eq!(app.mode, Mode::Player);
}

#[test]
fn a_on_the_playlist_root_plays_that_playlist_as_a_fresh_queue() {
    let mut app = app_with_playlists();
    app.update(Msg::Key(key(KeyCode::Down))); // cursor to "Beta"
    let mut cmds = app.update(Msg::Key(key(KeyCode::Char('a'))));
    assert_eq!(app.mode, Mode::Library, "mode changes only after admission");
    admit_player_transition(&mut app, &mut cmds);
    assert_eq!(app.mode, Mode::Player);
    assert_eq!(app.queue.len(), 1);
    assert_eq!(current(&app), "b1");
    assert_loads_video(&cmds, "b1");
}

#[test]
fn delete_on_the_playlist_root_asks_then_deletes_on_confirm() {
    let mut app = app_with_playlists();
    app.update(Msg::Key(key(KeyCode::Delete)));
    // Nothing deleted yet — the modal is pending.
    assert_eq!(
        app.library_ui.confirm_playlist_delete.as_deref(),
        Some("alpha")
    );
    assert_eq!(app.playlists.list().len(), 2);

    let cmds = app.update(Msg::Key(key(KeyCode::Char('y'))));
    assert!(
        cmds.iter()
            .any(|c| matches!(c, Cmd::Persist(PersistCmd::Playlists)))
    );
    assert!(app.library_ui.confirm_playlist_delete.is_none());
    assert_eq!(app.playlists.list().len(), 1);
    assert!(app.playlists.find("alpha").is_none());
    assert!(app.status.text.contains("Deleted playlist"));
}

#[test]
fn delete_in_the_drilldown_removes_the_song_from_the_playlist() {
    let mut app = app_with_playlists();
    app.update(Msg::Key(key(KeyCode::Enter))); // open "Alpha"
    let cmds = app.update(Msg::Key(key(KeyCode::Delete))); // remove a1, no confirm
    assert!(
        cmds.iter()
            .any(|c| matches!(c, Cmd::Persist(PersistCmd::Playlists)))
    );
    assert_eq!(app.library_ui.open_playlist.as_deref(), Some("alpha"));
    assert_eq!(row_ids(&app), vec!["a2"]);
    assert_eq!(app.playlists.find("alpha").unwrap().songs.len(), 1);
}

#[test]
fn n_opens_the_create_popup_and_enter_creates_and_selects() {
    let mut app = app_with_playlists();
    app.update(Msg::Key(key(KeyCode::Char('n'))));
    assert_eq!(app.library_ui.create_input.as_deref(), Some(""));

    for c in "My Mix".chars() {
        app.update(Msg::Key(key(KeyCode::Char(c))));
    }
    assert_eq!(app.library_ui.create_input.as_deref(), Some("My Mix"));

    let cmds = app.update(Msg::Key(key(KeyCode::Enter)));
    assert!(
        cmds.iter()
            .any(|c| matches!(c, Cmd::Persist(PersistCmd::Playlists)))
    );
    assert!(app.library_ui.create_input.is_none());
    assert!(app.playlists.find("My Mix").is_some());
    // The cursor lands on the new playlist (appended last).
    assert_eq!(app.library_ui.selected, 2);
    assert!(app.status.text.contains("Created playlist"));
}

#[test]
fn backslash_on_the_playlist_root_enqueues_the_whole_playlist() {
    // Playing state, so the enqueue is a pure append (idle enqueues start playback).
    let mut app = app_playing(1, 0);
    app.playlists_mut().create("Alpha");
    app.playlists_mut()
        .add("Alpha", fsong("a1", "Song A1", "X"));
    app.playlists_mut()
        .add("Alpha", fsong("a2", "Song A2", "Y"));
    open_library_tab(&mut app, LibraryTab::Playlists);
    let before = app.queue.len();

    let cmds = app.update(Msg::Key(key(KeyCode::Char('\\'))));
    assert_no_load(&cmds); // no interruption
    assert_eq!(app.queue.len(), before + 2); // both "Alpha" tracks
    assert_eq!(app.mode, Mode::Library); // enqueue never leaves the screen
}

/// Favorites tab with two tracks and one existing playlist ("Mix").

#[test]
fn p_on_a_library_row_opens_the_picker_and_enter_adds() {
    let mut app = app_with_picker_fixture();
    app.update(Msg::Key(key(KeyCode::Char('p'))));
    let picker = app.playlist_picker.as_ref().expect("picker open");
    assert_eq!(picker.songs.len(), 1);

    let cmds = app.update(Msg::Key(key(KeyCode::Enter)));
    assert!(
        cmds.iter()
            .any(|c| matches!(c, Cmd::Persist(PersistCmd::Playlists)))
    );
    assert!(app.playlist_picker.is_none());
    assert_eq!(app.playlists.find("Mix").unwrap().songs.len(), 1);
    assert!(app.status.text.contains("Added 1 track to Mix"));
}

#[test]
fn adding_a_duplicate_reports_already_there_without_saving() {
    let mut app = app_with_picker_fixture();
    app.update(Msg::Key(key(KeyCode::Char('p'))));
    app.update(Msg::Key(key(KeyCode::Enter))); // first add
    app.update(Msg::Key(key(KeyCode::Char('p'))));
    let cmds = app.update(Msg::Key(key(KeyCode::Enter))); // same song again
    assert!(
        cmds.iter()
            .all(|c| !matches!(c, Cmd::Persist(PersistCmd::Playlists)))
    );
    assert_eq!(app.playlists.find("Mix").unwrap().songs.len(), 1);
    assert!(app.status.text.contains("Already in playlist"));
}

#[test]
fn picker_n_creates_a_playlist_and_adds_in_one_go() {
    let mut app = app_with_picker_fixture();
    app.update(Msg::Key(key(KeyCode::Char('p'))));
    app.update(Msg::Key(key(KeyCode::Char('n')))); // jump to the name entry
    assert!(app.playlist_picker.as_ref().unwrap().naming.is_some());
    for c in "Road".chars() {
        app.update(Msg::Key(key(KeyCode::Char(c))));
    }
    let cmds = app.update(Msg::Key(key(KeyCode::Enter)));
    assert!(
        cmds.iter()
            .any(|c| matches!(c, Cmd::Persist(PersistCmd::Playlists)))
    );
    assert!(app.playlist_picker.is_none());
    assert_eq!(app.playlists.find("Road").unwrap().songs.len(), 1);
}
