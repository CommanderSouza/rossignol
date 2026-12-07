use super::*;

#[test]
fn shift_down_extends_library_selection_without_collapsing_anchor() {
    let mut app = app_with_three_favorites();

    // Shift+Down twice grows the range from the anchor at row 0 to the cursor at row 2.
    app.update(Msg::Key(shift(KeyCode::Down)));
    app.update(Msg::Key(shift(KeyCode::Down)));
    assert_eq!(app.library_ui.anchor, 0, "anchor stays put while extending");
    assert_eq!(app.library_ui.selected, 2, "cursor advanced");

    // The whole span feeds the existing bulk consumers.
    let selected = app.selected_library_songs();
    let ids: Vec<&str> = selected.iter().map(|s| s.video_id.as_str()).collect();
    assert_eq!(ids, ["f0", "f1", "f2"]);
}

#[test]
fn plain_down_collapses_library_selection_onto_the_cursor() {
    let mut app = app_with_three_favorites();
    // Build a range with Shift, then a plain Down collapses it (anchor follows the cursor).
    app.update(Msg::Key(shift(KeyCode::Down)));
    assert_eq!((app.library_ui.anchor, app.library_ui.selected), (0, 1));
    app.update(Msg::Key(key(KeyCode::Down)));
    assert_eq!(app.library_ui.selected, 2);
    assert_eq!(app.library_ui.anchor, 2, "plain nav collapses the range");
}

#[test]
fn shift_down_extends_queue_selection_and_delete_removes_the_range() {
    let mut app = app_playing(5, 0);
    app.update(Msg::Key(key(KeyCode::Char('c')))); // open the queue window at the playing row
    assert!(app.queue_popup.open);
    assert_eq!((app.queue_popup.anchor, app.queue_popup.cursor), (0, 0));

    app.update(Msg::Key(shift(KeyCode::Down)));
    app.update(Msg::Key(shift(KeyCode::Down)));
    assert_eq!(app.queue_popup.anchor, 0, "queue anchor stays put");
    assert_eq!(app.queue_popup.cursor, 2, "queue cursor advanced");

    // Delete acts on the inclusive anchor..=cursor span (rows 0..=2), leaving 2 of 5.
    let mut cmds = app.update(Msg::Key(key(KeyCode::Delete)));
    assert_eq!(app.queue.len(), 5, "range removal waits for admission");
    admit_player_transition(&mut app, &mut cmds);
    assert_eq!(app.queue.len(), 2);
}

#[test]
fn q_closes_search_results_without_quitting_app() {
    let mut app = App::new(100);
    app.mode = Mode::Search;
    app.search.focus = SearchFocus::Results;
    app.search.results = songs(1);
    app.update(Msg::Key(key(KeyCode::Char('q'))));
    assert_eq!(app.mode, Mode::Player);
    assert!(!app.should_quit);
}

#[test]
fn ctrl_q_quits_from_search_results() {
    let mut app = App::new(100);
    app.mode = Mode::Search;
    app.search.focus = SearchFocus::Results;
    app.search.results = songs(1);
    app.update(Msg::Key(ctrl(KeyCode::Char('q'))));
    assert!(app.should_quit);
}
