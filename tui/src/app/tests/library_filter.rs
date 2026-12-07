use super::*;

#[test]
fn slash_opens_filter_and_typing_narrows_the_list() {
    let mut app = app_with_favorites(vec![
        fsong("a", "Lovely", "Billie Eilish"),
        fsong("b", "Bad Guy", "Billie Eilish"),
        fsong("c", "Anti-Hero", "Taylor Swift"),
    ]);
    assert_eq!(app.library_len(), 3);

    app.update(Msg::Key(key(KeyCode::Char('/'))));
    assert!(app.library_ui.filter_editing);
    for c in "lov".chars() {
        app.update(Msg::Key(key(KeyCode::Char(c))));
    }
    assert_eq!(app.library_ui.filter_query, "lov");
    assert_eq!(row_ids(&app), vec!["a"]);
    assert_eq!(app.library_len(), 1);
    assert_eq!(app.library_ui.selected, 0);
}

#[test]
fn filter_matches_title_or_artist_case_insensitively() {
    let mut app = app_with_favorites(vec![
        fsong("a", "Lovely", "Billie Eilish"),
        fsong("b", "Bad Guy", "Billie Eilish"),
        fsong("c", "Anti-Hero", "Taylor Swift"),
    ]);
    app.update(Msg::Key(key(KeyCode::Char('/'))));
    for c in "BILLIE".chars() {
        app.update(Msg::Key(key(KeyCode::Char(c))));
    }
    // Matched by artist, ignoring case.
    assert_eq!(row_ids(&app), vec!["a", "b"]);
}

#[test]
fn enter_commits_filter_and_esc_clears_it() {
    let mut app = app_with_favorites(vec![
        fsong("a", "Lovely", "Billie Eilish"),
        fsong("b", "Bad Guy", "Billie Eilish"),
    ]);
    app.update(Msg::Key(key(KeyCode::Char('/'))));
    app.update(Msg::Key(key(KeyCode::Char('l'))));
    app.update(Msg::Key(key(KeyCode::Char('o'))));

    // Enter commits: stop editing, keep the filter applied.
    app.update(Msg::Key(key(KeyCode::Enter)));
    assert!(!app.library_ui.filter_editing);
    assert_eq!(app.library_ui.filter_query, "lo");
    assert_eq!(app.library_len(), 1);
    assert_eq!(app.mode, Mode::Library);

    // Esc with a committed filter clears it (full list back) and stays in the Library.
    app.update(Msg::Key(key(KeyCode::Esc)));
    assert!(app.library_ui.filter_query.is_empty());
    assert_eq!(app.mode, Mode::Library);
    assert_eq!(app.library_len(), 2);
}

#[test]
fn filter_text_action_remap_beats_the_library_mode_toggle() {
    let mut app = app_with_favorites(vec![fsong("a", "One", "Artist")]);
    app.update(Msg::Key(key(KeyCode::Char('/'))));
    for c in "one".chars() {
        app.update(Msg::Key(key(KeyCode::Char(c))));
    }
    app.keymap
        .rebind(
            KeyContext::Common,
            Action::MoveCursorLeft,
            Chord::new(KeyCode::Char('l'), KeyModifiers::ALT | KeyModifiers::SHIFT),
        )
        .unwrap();

    app.update(Msg::Key(alt_shift(KeyCode::Char('l'))));

    assert!(app.library_ui.filter_editing);
    assert_eq!(app.library_ui.filter_cursor.byte_index("one"), 2);
}

/// Search screen with three results loaded; results arrival focuses the list.

#[test]
fn slash_opens_the_filter_popup_and_typing_narrows_it() {
    let mut app = app_with_search_results();
    app.update(Msg::Key(key(KeyCode::Char('/'))));
    assert!(app.search_filter.open);
    // The popup opens fresh: empty query shows the full result set.
    assert_eq!(filter_row_ids(&app), vec!["a", "b", "c"]);

    // Case-insensitive title/artist matching, exactly like the Library filter.
    for c in "BILLIE".chars() {
        app.update(Msg::Key(key(KeyCode::Char(c))));
    }
    assert_eq!(app.search_filter.query, "BILLIE");
    assert_eq!(filter_row_ids(&app), vec!["a", "b"]);
    assert_eq!(app.search_filter.cursor, 0);

    // A query with no matches leaves the popup open (still refining); Enter is a no-op.
    for c in " zzz".chars() {
        app.update(Msg::Key(key(KeyCode::Char(c))));
    }
    assert!(filter_row_ids(&app).is_empty());
    let cmds = app.update(Msg::Key(key(KeyCode::Enter)));
    assert!(cmds.is_empty());
    assert!(app.search_filter.open);
    assert_eq!(app.mode, Mode::Search);

    // Backspace re-widens.
    for _ in 0..4 {
        app.update(Msg::Key(key(KeyCode::Backspace)));
    }
    assert_eq!(filter_row_ids(&app), vec!["a", "b"]);
}

#[test]
fn filter_popup_enter_plays_the_highlighted_match_and_closes() {
    let mut app = app_with_search_results();
    app.update(Msg::Key(key(KeyCode::Char('/'))));
    for c in "anti".chars() {
        app.update(Msg::Key(key(KeyCode::Char(c))));
    }
    assert_eq!(filter_row_ids(&app), vec!["c"]);
    let mut cmds = app.update(Msg::Key(key(KeyCode::Enter)));
    assert!(!app.search_filter.open);
    // The main cursor lands on the played row (original index), and playback starts.
    assert_eq!(app.search.selected, 2);
    assert_loads_video(&cmds, "c");
    admit_player_transition(&mut app, &mut cmds);
    assert_eq!(app.mode, Mode::Player);
}

#[test]
fn delete_under_filter_removes_the_matched_track_by_identity() {
    // Raw order [k0, m, k1]: a naive index-based delete of filtered-row-0 would wrongly
    // remove k0; the identity-based delete must remove only the matched track m.
    let mut app = app_with_favorites(vec![
        fsong("k0", "Alpha", "x"),
        fsong("m", "Zebra", "x"),
        fsong("k1", "Beta", "x"),
    ]);
    app.update(Msg::Key(key(KeyCode::Char('/'))));
    for c in "zeb".chars() {
        app.update(Msg::Key(key(KeyCode::Char(c))));
    }
    assert_eq!(app.library_len(), 1);
    app.update(Msg::Key(key(KeyCode::Enter))); // commit; selection on filtered row 0

    let cmds = app.update(Msg::Key(key(KeyCode::Delete)));
    assert!(
        cmds.iter()
            .any(|c| matches!(c, Cmd::Persist(PersistCmd::Library)))
    );
    let ids: Vec<&str> = app
        .library
        .favorites
        .iter()
        .map(|s| s.video_id.as_str())
        .collect();
    assert_eq!(ids, vec!["k0", "k1"]);
}

#[test]
fn filter_clears_when_switching_tabs() {
    let mut app = app_with_favorites(vec![fsong("a", "Lovely", "x"), fsong("b", "Other", "x")]);
    app.update(Msg::Key(key(KeyCode::Char('/'))));
    app.update(Msg::Key(key(KeyCode::Char('l'))));
    app.update(Msg::Key(key(KeyCode::Enter))); // commit so Tab is dispatched as a tab switch
    assert!(!app.library_ui.filter_query.is_empty());

    app.update(Msg::Key(key(KeyCode::Tab))); // Favorites -> History, drops the filter
    assert_eq!(app.library_ui.tab, LibraryTab::History);
    assert!(app.library_ui.filter_query.is_empty());
    assert!(!app.library_ui.filter_editing);
}

#[test]
fn playing_the_whole_tab_under_a_filter_queues_only_the_filtered_subset() {
    // WYSIWYG: with a filter applied, "play whole tab" (P) plays — and queues — only the
    // visible matches, consistent with delete/favorite/download all operating on the filtered set.
    let mut app = app_with_favorites(vec![
        fsong("a", "Lovely", "Billie Eilish"),
        fsong("b", "Bad Guy", "Billie Eilish"),
        fsong("c", "Anti-Hero", "Taylor Swift"),
    ]);
    app.update(Msg::Key(key(KeyCode::Char('/'))));
    for c in "billie".chars() {
        app.update(Msg::Key(key(KeyCode::Char(c))));
    }
    app.update(Msg::Key(key(KeyCode::Enter))); // commit; two matches
    assert_eq!(app.library_len(), 2);

    let mut cmds = app.update(Msg::Key(key(KeyCode::Char('a')))); // play the whole filtered tab
    admit_player_transition(&mut app, &mut cmds);
    assert_eq!(app.mode, Mode::Player);
    let ids: Vec<&str> = app.queue.video_ids().collect();
    assert_eq!(ids, vec!["a", "b"]); // only the matched tracks were queued
}
