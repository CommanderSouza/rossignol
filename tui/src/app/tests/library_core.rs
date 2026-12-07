use super::*;

#[test]
fn f_toggles_favorite_of_current_track() {
    let mut app = app_playing(3, 0); // playing "id0"
    assert!(!app.library.is_favorite("id0"));
    let cmds = app.update(Msg::Key(key(KeyCode::Char('f'))));
    assert!(app.library.is_favorite("id0"));
    assert!(
        cmds.iter()
            .any(|c| matches!(c, Cmd::Persist(PersistCmd::Library)))
    );
    app.update(Msg::Key(key(KeyCode::Char('f')))); // toggle off
    assert!(!app.library.is_favorite("id0"));
}

#[test]
fn playing_records_history_most_recent_first() {
    let mut app = app_playing(3, 0); // loads id0 -> history [id0]
    let mut cmds = app.update(Msg::Key(key(KeyCode::Char('.')))); // id1 -> [id1, id0]
    admit_player_transition(&mut app, &mut cmds);
    let hist: Vec<&str> = app
        .library
        .history
        .iter()
        .map(|s| s.video_id.as_str())
        .collect();
    assert_eq!(hist, vec!["id1", "id0"]);
}

#[test]
fn playing_radio_records_radio_tab_only() {
    let mut app = App::new(100);
    let station = radio_station("station-a");
    app.queue.set(vec![station.clone()], 0);
    let mut cmds = app.load_song(app.queue.current().cloned());
    admit_player_transition(&mut app, &mut cmds);

    assert!(
        cmds.iter()
            .any(|c| matches!(c, Cmd::Persist(PersistCmd::Library)))
    );
    assert!(app.library.history.is_empty());
    assert!(app.library.favorites.is_empty());
    assert_eq!(
        app.library.radios.front().map(|s| s.video_id.as_str()),
        Some("rad:station-a")
    );

    app.mode = Mode::Library;
    app.library_ui.tab = LibraryTab::All;
    assert!(app.library_rows().is_empty());
    app.library_ui.tab = LibraryTab::History;
    assert!(app.library_rows().is_empty());
    app.library_ui.tab = LibraryTab::Favorites;
    assert!(app.library_rows().is_empty());
    app.library_ui.tab = LibraryTab::RadioFavorites;
    assert!(app.library_rows().is_empty());
    app.library_ui.tab = LibraryTab::Radio;
    assert_eq!(row_ids(&app), vec!["rad:station-a"]);
}

#[test]
fn radio_favorite_is_separate_from_song_favorites() {
    let mut app = App::new(100);
    let station = radio_station("station-fav");
    app.search.results = vec![station.clone()];
    app.search.focus = SearchFocus::Results;
    app.mode = Mode::Search;

    let cmds = app.update(Msg::Key(key(KeyCode::Char('f'))));

    assert!(
        cmds.iter()
            .any(|c| matches!(c, Cmd::Persist(PersistCmd::Library)))
    );
    assert!(app.library.favorites.is_empty());
    assert!(app.library.history.is_empty());
    assert_eq!(app.library.radio_favorites.len(), 1);
    assert_eq!(app.library.radio_favorites[0].video_id, "rad:station-fav");
    assert!(app.library.is_favorite("rad:station-fav"));

    app.mode = Mode::Library;
    app.library_ui.tab = LibraryTab::Favorites;
    assert!(app.library_rows().is_empty());
    app.library_ui.tab = LibraryTab::All;
    assert!(app.library_rows().is_empty());
    app.library_ui.tab = LibraryTab::RadioFavorites;
    assert_eq!(row_ids(&app), vec!["rad:station-fav"]);
    app.library_ui.tab = LibraryTab::Radio;
    assert!(app.library_rows().is_empty());
}

#[test]
fn l_opens_library_and_enter_plays_selected() {
    let mut app = app_playing(3, 0);
    // favorites become [id0, id1] (most-recent-first insertion).
    app.library_mut().toggle_favorite(&songs(2)[1]);
    app.library_mut().toggle_favorite(&songs(2)[0]);
    app.update(Msg::Key(key(KeyCode::Char('l'))));
    assert_eq!(app.mode, Mode::Library);
    assert_eq!(app.library_ui.tab, LibraryTab::All);
    app.update(Msg::Key(key(KeyCode::Down))); // select all[1] = id1
    let mut cmds = app.update(Msg::Key(key(KeyCode::Enter)));
    assert_loads_video(&cmds, "id1");
    admit_player_transition(&mut app, &mut cmds);
    assert_eq!(app.mode, Mode::Player);
    assert_eq!(current(&app), "id1");
}

#[test]
fn library_sidebar_takes_focus_with_tab_and_steps_through_the_lists() {
    let mut app = app_playing(1, 0);
    app.update(Msg::Key(key(KeyCode::Char('l'))));
    assert_eq!(app.library_ui.pane, SidebarPane::List);

    // Tab hands Up/Down to the sidebar, which steps through the lists.
    app.update(Msg::Key(key(KeyCode::Tab)));
    assert_eq!(app.library_ui.pane, SidebarPane::Sidebar);
    app.update(Msg::Key(key(KeyCode::Down)));
    assert_eq!(app.library_ui.tab, LibraryTab::Favorites);
    assert_eq!(app.library_ui.pane, SidebarPane::Sidebar);
    app.update(Msg::Key(key(KeyCode::Up)));
    assert_eq!(app.library_ui.tab, LibraryTab::All);
    app.update(Msg::Key(key(KeyCode::Up)));
    assert_eq!(app.library_ui.tab, LibraryTab::All);

    // A number key or a click shows a list and returns focus to the rows.
    app.update(Msg::Key(key(KeyCode::Char('4'))));
    assert_eq!(app.library_ui.tab, LibraryTab::Downloads);
    assert_eq!(app.library_ui.pane, SidebarPane::List);
    app.update(Msg::Key(key(KeyCode::Tab)));
    let cmds = click_target(&mut app, MouseTarget::LibraryTab(LibraryTab::Radio));
    assert!(cmds.is_empty());
    assert_eq!(app.library_ui.tab, LibraryTab::Radio);
    assert_eq!(app.library_ui.pane, SidebarPane::List);
}

#[test]
fn library_tab_toggles_and_unfavorite_fixes_selection() {
    let mut app = app_playing(1, 0);
    app.library_mut().toggle_favorite(&songs(1)[0]); // favorites = [id0]
    app.update(Msg::Key(key(KeyCode::Char('l'))));
    assert_eq!(app.library_ui.tab, LibraryTab::All);
    app.update(Msg::Key(key(KeyCode::Char('2'))));
    assert_eq!(app.library_ui.tab, LibraryTab::Favorites);
    app.update(Msg::Key(key(KeyCode::Char('3'))));
    assert_eq!(app.library_ui.tab, LibraryTab::History);
    app.update(Msg::Key(key(KeyCode::Char('2'))));
    assert_eq!(app.library_ui.tab, LibraryTab::Favorites);
    // Unfavorite the only entry: selection clamps to 0, list empties.
    app.update(Msg::Key(key(KeyCode::Char('f'))));
    assert_eq!(app.library_ui.selected, 0);
    assert!(app.library.favorites.is_empty());
}

#[test]
fn library_all_includes_downloaded_tracks_and_loads_local_path() {
    let mut app = App::new(100);
    let local = Song::local_file(PathBuf::from("/tmp/local-track.m4a"));
    app.library_ui.downloaded = vec![local.clone()];
    app.update(Msg::Key(key(KeyCode::Char('l'))));
    assert_eq!(app.library_ui.tab, LibraryTab::All);
    assert_eq!(app.library_len(), 1);

    let mut cmds = app.update(Msg::Key(key(KeyCode::Enter)));
    assert_eq!(load_url(&cmds), Some("/tmp/local-track.m4a"));
    admit_player_transition(&mut app, &mut cmds);
    assert_eq!(app.mode, Mode::Player);
    assert_eq!(app.queue.current().unwrap().video_id, local.video_id);
}
