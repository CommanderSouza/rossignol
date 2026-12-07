use super::*;

#[test]
fn clicking_a_nav_item_switches_screens() {
    let mut app = App::new(100);
    assert_eq!(app.mode, Mode::Player);
    render_app_buffer(&app, 130, 24);
    let (col, row) = button_center(&app, MouseTarget::Nav(Mode::Library));
    app.update(Msg::MouseClick {
        col,
        row,
        multi: false,
    });
    assert_eq!(app.mode, Mode::Library);
    click_target(&mut app, MouseTarget::MusicSource(MusicSource::Search));
    assert_eq!(app.mode, Mode::Search);
    assert_eq!(app.search.focus, SearchFocus::Input);
}

#[test]
fn double_click_on_a_result_row_plays_it() {
    let mut app = App::new(100);
    app.mode = Mode::Search;
    app.search.results = songs(5);
    render_app(&app);
    let (col, row) = button_center(&app, MouseTarget::ListRow(3));
    let mut cmds = app.update(Msg::MouseDoubleClick { col, row });
    assert_loads_video(&cmds, "id3");
    admit_player_transition(&mut app, &mut cmds);
    assert_eq!(current(&app), "id3");
}

#[test]
fn double_clicking_a_queue_row_jumps_to_it() {
    let mut app = app_playing(5, 0);
    app.update(Msg::Key(key(KeyCode::Char('c')))); // open queue window
    assert!(app.queue_popup.open);
    render_app(&app);
    let (col, row) = button_center(&app, MouseTarget::QueueRow(3));
    let mut cmds = app.update(Msg::MouseDoubleClick { col, row });
    assert_eq!(app.queue.cursor_pos(), 0);
    assert_eq!(current(&app), "id0");
    assert!(app.queue_popup.open);
    assert_loads_video(&cmds, "id3");
    admit_player_transition(&mut app, &mut cmds);
    assert_eq!(app.queue.cursor_pos(), 3);
    assert_eq!(current(&app), "id3");
    assert!(!app.queue_popup.open);
}

#[test]
fn clicking_a_queue_delete_button_removes_that_track() {
    let mut app = app_playing(5, 0);
    app.update(Msg::Key(key(KeyCode::Char('c'))));
    click_target(&mut app, MouseTarget::QueueDel(2));
    assert_eq!(app.queue.len(), 4);
    assert!(
        app.queue.ordered().iter().all(|s| s.video_id != "id2"),
        "the removed track should be gone from the queue"
    );
}

#[test]
fn drag_selects_a_range_then_delete_removes_all_of_it() {
    let mut app = app_playing(5, 0);
    app.update(Msg::Key(key(KeyCode::Char('c')))); // open, cursor = anchor = 0
    render_app(&app);
    let (start_col, start_row) = button_center(&app, MouseTarget::QueueRow(0));
    app.update(Msg::MouseClick {
        col: start_col,
        row: start_row,
        multi: false,
    });
    // Drag down to row 2: anchor stays at 0, so the selection spans 0..=2.
    let (col, row) = button_center(&app, MouseTarget::QueueRow(2));
    app.update(Msg::MouseDrag { col, row });
    assert_eq!(app.queue_popup.anchor, 0);
    assert_eq!(app.queue_popup.cursor, 2);
    // The Delete key removes the whole selected range at once.
    let mut cmds = app.update(Msg::Key(key(KeyCode::Delete)));
    assert_eq!(app.queue.len(), 5, "range removal waits for admission");
    admit_player_transition(&mut app, &mut cmds);
    assert_eq!(app.queue.len(), 2);
    let ids: Vec<&str> = app
        .queue
        .ordered()
        .iter()
        .map(|s| s.video_id.as_str())
        .collect();
    assert_eq!(ids, vec!["id3", "id4"]);
}

#[test]
fn queue_delete_current_range_loads_next_after_removed_range() {
    let mut app = app_playing(5, 1);
    app.update(Msg::Key(key(KeyCode::Char('c'))));
    app.queue_popup.anchor = 1;
    app.queue_popup.cursor = 3;

    let before_bumps = app.queue.revision_bumps();
    let mut cmds = app.update(Msg::Key(key(KeyCode::Delete)));

    assert_eq!(app.queue.len(), 5);
    assert_eq!(current(&app), "id1");
    assert_loads_video(&cmds, "id4");
    admit_player_transition(&mut app, &mut cmds);
    assert_eq!(app.queue.len(), 2);
    assert_eq!(current(&app), "id4");
    assert_eq!(app.queue.revision_bumps(), before_bumps + 1);
    let ids: Vec<&str> = app
        .queue
        .ordered()
        .iter()
        .map(|s| s.video_id.as_str())
        .collect();
    assert_eq!(ids, vec!["id0", "id4"]);
}

#[test]
fn queue_delete_current_tail_range_stops_when_no_next_exists() {
    let mut app = app_playing(3, 1);
    app.update(Msg::Key(key(KeyCode::Char('c'))));
    app.queue_popup.anchor = 1;
    app.queue_popup.cursor = 2;

    let mut cmds = app.update(Msg::Key(key(KeyCode::Delete)));

    assert_no_load(&cmds);
    assert!(has_stop(&cmds), "mpv should stop the deleted current track");
    assert_eq!(app.queue.len(), 3);
    assert_eq!(app.prefetch.loaded_video_id.as_deref(), Some("id1"));
    admit_player_transition(&mut app, &mut cmds);
    assert_eq!(app.queue.len(), 1);
    assert_eq!(current(&app), "id0");
    assert_eq!(app.prefetch.loaded_video_id, None);
    assert!(app.playback.paused);
}

#[test]
fn browsing_sources_reuses_the_queue_and_radio_search_clears_youtube_results() {
    let mut app = app_playing(2, 0);
    let queue = serde_json::to_value(app.queue.snapshot()).unwrap();
    app.open_music_source(MusicSource::Youtube);
    app.search.kind = SearchKind::Playlists;
    app.search.results = songs(1);
    app.open_music_source(MusicSource::Radio);
    assert_eq!(app.active_music_source(), Some(MusicSource::Search));
    assert!(app.search.results.is_empty());
    app.search.input = "jazz".to_owned();
    assert!(matches!(
        app.submit_search_query().as_slice(),
        [Cmd::Search(SearchCmd::Query {
            source: SearchSource::RadioBrowser,
            ..
        })]
    ));
    app.open_music_source(MusicSource::Local);
    assert_eq!(app.active_music_source(), Some(MusicSource::Local));
    app.navigate_to(Mode::Library);
    assert_eq!(app.active_music_source(), None);
    assert_eq!(serde_json::to_value(app.queue.snapshot()).unwrap(), queue);
}
