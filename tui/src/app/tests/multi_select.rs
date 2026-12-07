use super::*;

fn app_with_four_favorites() -> App {
    let mut app = App::new(100);
    app.library_mut().favorites = vec![
        Song::remote("a", "ta", "x", "0:10"),
        Song::remote("b", "tb", "x", "0:10"),
        Song::remote("c", "tc", "x", "0:10"),
        Song::remote("d", "td", "x", "0:10"),
    ];
    app.mode = Mode::Library;
    app.library_ui.tab = LibraryTab::Favorites;
    app
}

#[test]
fn ctrl_click_toggles_discontiguous_library_rows() {
    let mut app = app_with_four_favorites();
    render_app(&app);
    let (c0, r0) = button_center(&app, MouseTarget::ListRow(0));
    let (c2, r2) = button_center(&app, MouseTarget::ListRow(2));

    // Plain click selects row 0; Ctrl+click on row 2 adds it to the selection.
    app.update(Msg::MouseClick {
        col: c0,
        row: r0,
        multi: false,
    });
    app.update(Msg::MouseLeftUp);
    app.update(Msg::MouseClick {
        col: c2,
        row: r2,
        multi: true,
    });
    assert_eq!(
        app.library_ui.selected, 2,
        "cursor follows the toggle click"
    );
    let ids: Vec<String> = app
        .selected_library_songs()
        .iter()
        .map(|s| s.video_id.clone())
        .collect();
    assert_eq!(ids, ["a", "c"], "rows 0 and 2 are selected, row 1 is not");

    // A second Ctrl+click on the same row deselects it again.
    app.update(Msg::MouseClick {
        col: c2,
        row: r2,
        multi: true,
    });
    let ids: Vec<String> = app
        .selected_library_songs()
        .iter()
        .map(|s| s.video_id.clone())
        .collect();
    assert_eq!(ids, ["a"], "toggling row 2 off leaves only row 0");
}

#[test]
fn delete_removes_exactly_the_picked_rows() {
    let mut app = app_with_four_favorites();
    render_app(&app);
    let (c0, r0) = button_center(&app, MouseTarget::ListRow(0));
    let (c2, r2) = button_center(&app, MouseTarget::ListRow(2));

    app.update(Msg::MouseClick {
        col: c0,
        row: r0,
        multi: false,
    });
    app.update(Msg::MouseLeftUp);
    app.update(Msg::MouseClick {
        col: c2,
        row: r2,
        multi: true,
    });

    app.update(Msg::Key(key(KeyCode::Delete)));
    let remaining: Vec<&str> = app
        .library
        .favorites
        .iter()
        .map(|s| s.video_id.as_str())
        .collect();
    assert_eq!(
        remaining,
        ["b", "d"],
        "only the two picked rows were removed"
    );
    assert!(
        app.library_ui.picked.is_empty(),
        "the consumed picks are dropped"
    );
}

fn app_with_search_results(n: usize) -> App {
    let mut app = App::new(100);
    app.mode = Mode::Search;
    app.search.results = songs(n);
    app.search.focus = SearchFocus::Results;
    app
}

#[test]
fn search_ctrl_click_toggles_and_enter_plays_the_selection() {
    let mut app = app_with_search_results(4);
    render_app(&app);
    let (c0, r0) = button_center(&app, MouseTarget::ListRow(0));
    let (c2, r2) = button_center(&app, MouseTarget::ListRow(2));

    app.update(Msg::MouseClick {
        col: c0,
        row: r0,
        multi: false,
    });
    app.update(Msg::MouseLeftUp);
    app.update(Msg::MouseClick {
        col: c2,
        row: r2,
        multi: true,
    });
    let ids: Vec<String> = app
        .selected_search_songs()
        .iter()
        .map(|s| s.video_id.clone())
        .collect();
    assert_eq!(ids.len(), 2, "rows 0 and 2 are selected");

    // Enter prepares the whole multi-selection as one player transaction. The queue projection
    // stays untouched until the runtime admits that transaction.
    let mut cmds = app.update(Msg::Key(key(KeyCode::Enter)));
    assert!(app.queue.is_empty(), "queue replacement is admission-gated");
    admit_player_transition(&mut app, &mut cmds);
    assert_eq!(app.queue.len(), 2, "both selected results were queued");
    let queued: Vec<String> = app
        .queue
        .ordered_iter()
        .map(|s| s.video_id.clone())
        .collect();
    assert_eq!(queued, ids);
}

#[test]
fn search_right_click_inside_the_selection_targets_all_picked_rows() {
    let mut app = app_with_search_results(4);
    render_app(&app);
    let (c0, r0) = button_center(&app, MouseTarget::ListRow(0));
    let (c2, r2) = button_center(&app, MouseTarget::ListRow(2));

    app.update(Msg::MouseClick {
        col: c0,
        row: r0,
        multi: false,
    });
    app.update(Msg::MouseLeftUp);
    app.update(Msg::MouseClick {
        col: c2,
        row: r2,
        multi: true,
    });
    app.update(Msg::MouseRightClick { col: c2, row: r2 });

    let menu = app
        .overlays
        .context_menu
        .as_ref()
        .expect("a context menu over the picked rows");
    assert_eq!(
        menu.target_count(),
        2,
        "the menu acts on both picked rows, not just the clicked one"
    );
}

#[test]
fn search_double_click_outside_selection_plays_only_clicked_row() {
    let mut app = app_with_search_results(4);
    app.search_toggle_pick(2);
    render_app(&app);
    let (c1, r1) = button_center(&app, MouseTarget::ListRow(1));

    app.update(Msg::MouseClick {
        col: c1,
        row: r1,
        multi: false,
    });
    app.update(Msg::MouseLeftUp);
    let mut cmds = app.update(Msg::MouseDoubleClick { col: c1, row: r1 });
    assert!(app.queue.is_empty(), "double-click play is admission-gated");
    admit_player_transition(&mut app, &mut cmds);
    let queued: Vec<&str> = app
        .queue
        .ordered_iter()
        .map(|s| s.video_id.as_str())
        .collect();
    assert_eq!(queued, ["id1"]);
}

#[test]
fn library_matching_double_click_restores_and_plays_pre_click_selection() {
    let mut app = app_with_four_favorites();
    app.library_toggle_pick(2);
    render_app(&app);
    let (c2, r2) = button_center(&app, MouseTarget::ListRow(2));

    app.update(Msg::MouseClick {
        col: c2,
        row: r2,
        multi: false,
    });
    assert_eq!(app.library_selection_indices(), vec![2]);
    app.update(Msg::MouseLeftUp);
    let mut cmds = app.update(Msg::MouseDoubleClick { col: c2, row: r2 });
    assert!(app.queue.is_empty(), "double-click play is admission-gated");
    admit_player_transition(&mut app, &mut cmds);
    let queued: Vec<&str> = app
        .queue
        .ordered_iter()
        .map(|s| s.video_id.as_str())
        .collect();
    assert_eq!(queued, ["a", "c"]);
}
