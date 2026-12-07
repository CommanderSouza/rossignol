use super::*;

fn search_app() -> App {
    let mut app = App::new(100);
    app.mode = Mode::Search;
    app.search.focus = SearchFocus::Results;
    app.search.results = songs(3);
    app
}

fn open_search_menu(app: &mut App, index: usize) -> (u16, u16) {
    render_app(app);
    let (col, row) = button_center(app, MouseTarget::ListRow(index));
    let cmds = app.update(Msg::MouseRightClick { col, row });
    assert!(cmds.is_empty());
    assert!(app.overlays.context_menu.is_some());
    (col, row)
}

#[test]
fn search_right_click_opens_menu_without_legacy_enqueue() {
    let mut app = search_app();

    open_search_menu(&mut app, 1);

    assert_eq!(app.search.selected, 1);
    assert_eq!(
        app.queue.len(),
        0,
        "opening a menu must not enqueue the row"
    );
    assert!(app.queue.video_ids().all(|id| id != "id1"));
}

#[test]
fn outside_left_click_closes_menu_and_is_consumed() {
    let mut app = search_app();
    open_search_menu(&mut app, 1);
    let (col, row) = button_center(&app, MouseTarget::Nav(Mode::Library));

    let cmds = app.update(Msg::MouseClick {
        col,
        row,
        multi: false,
    });

    assert!(cmds.is_empty());
    assert!(app.overlays.context_menu.is_none());
    assert_eq!(
        app.mode,
        Mode::Search,
        "the covered nav target must not fire"
    );
    assert_eq!(app.search.selected, 1);
}

#[test]
fn queue_right_click_preserves_existing_range_and_menu_removes_it() {
    let mut app = app_playing(5, 0);
    app.update(Msg::Key(key(KeyCode::Char('c'))));
    app.queue_popup.anchor = 1;
    app.queue_popup.cursor = 3;
    render_app(&app);
    let (col, row) = button_center(&app, MouseTarget::QueueRow(2));

    let cmds = app.update(Msg::MouseRightClick { col, row });

    assert!(cmds.is_empty());
    assert!(app.overlays.context_menu.is_some());
    assert_eq!((app.queue_popup.anchor, app.queue_popup.cursor), (1, 3));

    // Queue menus contain "Play now" followed by "Remove".
    app.register_mouse_button(Rect::new(col, row, 1, 1), MouseTarget::ContextMenuItem(1));
    let cmds = app.update(Msg::MouseClick {
        col,
        row,
        multi: false,
    });

    assert_no_load(&cmds);
    assert!(app.overlays.context_menu.is_none());
    let ids: Vec<&str> = app
        .queue
        .ordered()
        .iter()
        .map(|song| song.video_id.as_str())
        .collect();
    assert_eq!(ids, vec!["id0", "id4"]);
}

#[test]
fn history_context_menu_removes_and_persists_the_clicked_track() {
    let mut app = App::new(100);
    app.mode = Mode::Library;
    app.library_ui.tab = LibraryTab::History;
    for song in songs(3) {
        app.library_mut().record_play(&song);
        app.signals_mut()
            .record_play(&song.video_id, "a", 0.0, crate::signals::unix_now());
    }
    app.personal_state.replace_ledger(
        crate::personal_state::state_from_runtime(
            &app.library,
            &app.playlists,
            &app.signals,
            &app.station,
        )
        .unwrap(),
    );
    render_app(&app);
    let (col, row) = button_center(&app, MouseTarget::ListRow(1));
    app.update(Msg::MouseRightClick { col, row });
    let menu = app.overlays.context_menu.as_ref().expect("history menu");
    let remove = menu
        .items
        .iter()
        .position(|item| item.label(1) == "Remove")
        .unwrap();
    render_app(&app);
    let (col, row) = button_center(&app, MouseTarget::ContextMenuItem(remove));
    let commands = app.update(Msg::MouseClick {
        col,
        row,
        multi: false,
    });
    assert!(
        commands
            .iter()
            .any(|cmd| matches!(cmd, Cmd::Persist(PersistCmd::Library)))
    );
    let state = app.reconcile_personal_state(&app.playlists).unwrap();
    let projected = crate::personal_state::PersonalStateCommit::prepare_for_runtime(
        state,
        app.playlists.revision(),
    )
    .unwrap();
    let (library, ..) = projected.runtime_stores();
    assert_eq!(
        library
            .history
            .iter()
            .map(|song| song.video_id.as_str())
            .collect::<Vec<_>>(),
        vec!["id2", "id0"],
    );

    let replayed = songs(3).remove(1);
    app.library_mut().record_play(&replayed);
    app.signals_mut()
        .record_play(&replayed.video_id, "a", 0.0, crate::signals::unix_now());
    let state = app.reconcile_personal_state(&app.playlists).unwrap();
    let notice = crate::personal_state::PersonalStateCommit::prepare_for_runtime(
        state,
        app.playlists.revision(),
    )
    .unwrap();
    assert_eq!(notice.runtime_stores().0.history[0].video_id, "id1");
}

#[test]
fn queue_menu_play_from_here_preserves_the_existing_queue() {
    let mut app = app_playing(6, 0);
    app.update(Msg::Key(key(KeyCode::Char('c'))));
    app.queue_popup.anchor = 2;
    app.queue_popup.cursor = 4;
    render_app(&app);
    let (col, row) = button_center(&app, MouseTarget::QueueRow(3));

    let cmds = app.update(Msg::MouseRightClick { col, row });

    assert!(cmds.is_empty());
    let menu = app
        .overlays
        .context_menu
        .as_ref()
        .expect("queue menu should open");
    assert_eq!(menu.target_count(), 3);
    assert_eq!(menu.items[0].label(menu.target_count()), "Play from here");

    app.register_mouse_button(Rect::new(col, row, 1, 1), MouseTarget::ContextMenuItem(0));
    let mut cmds = app.update(Msg::MouseClick {
        col,
        row,
        multi: false,
    });

    assert_loads_video(&cmds, "id2");
    assert_eq!(current(&app), "id0");
    assert!(app.queue_popup.open);
    admit_player_transition(&mut app, &mut cmds);
    assert_eq!(current(&app), "id2");
    assert!(!app.queue_popup.open);
    let ids: Vec<&str> = app
        .queue
        .ordered()
        .iter()
        .map(|song| song.video_id.as_str())
        .collect();
    assert_eq!(ids, vec!["id0", "id1", "id2", "id3", "id4", "id5"]);
}
