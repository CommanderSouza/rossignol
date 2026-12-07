
use super::*;

/// Flatten a rendered line's spans back into plain text for width/prefix assertions.
fn line_text(line: &Line) -> String {
    line.spans.iter().map(|sp| sp.content.as_ref()).collect()
}

#[test]
fn roomy_group_wraps_long_description_and_spaces_items() {
    use unicode_width::UnicodeWidthStr;
    let rows = vec![
        (
            "Ctrl + wheel".to_owned(),
            "Zoom the text like a browser (also Ctrl+-/=; kitty, Windows Terminal, …).".to_owned(),
        ),
        (
            "Seek bar".to_owned(),
            "Click a position to seek there.".to_owned(),
        ),
    ];
    let text_w = 28;
    let lines = build_group(SheetStyle::Roomy, "Player", &rows, text_w);

    // Nothing overflows the wrap width (display cells, not scalar count).
    for line in &lines {
        assert!(
            UnicodeWidthStr::width(line_text(line).as_str()) <= text_w,
            "line exceeds width: {:?}",
            line_text(line)
        );
    }
    // The long description wrapped onto more than one indented line.
    let desc_lines = lines
        .iter()
        .filter(|l| line_text(l).starts_with("    ") && !line_text(l).trim().is_empty())
        .count();
    assert!(
        desc_lines > rows.len(),
        "descriptions should wrap: {desc_lines} lines"
    );
    // A blank under the header plus one after each of the two items.
    let blanks = lines
        .iter()
        .filter(|l| line_text(l).trim().is_empty())
        .count();
    assert_eq!(blanks, 3, "header spacer + one blank between each item");
}

#[test]
fn compact_group_keeps_one_line_rows() {
    let rows = vec![("Space".to_owned(), "Play / pause".to_owned())];
    let lines = build_group(SheetStyle::Compact, "Player", &rows, 40);
    // Header, one packed key+label row, one trailing blank — the pre-existing shape.
    assert_eq!(lines.len(), 3);
    assert_eq!(line_text(&lines[0]), "Player");
    assert_eq!(line_text(&lines[1]), "   Space  Play / pause");
    assert_eq!(line_text(&lines[2]), "");
}

#[test]
fn station_group_pins_the_three_streaming_chords() {
    let app = App::new(100);
    let station = help_groups(&app)
        .into_iter()
        .find_map(|(title, rows)| (title == "Radio station (while streaming)").then_some(rows))
        .expect("station group");
    for row in [
        ("⇧B".to_owned(), "Ban this track".to_owned()),
        ("⇧A".to_owned(), "Ban this artist".to_owned()),
        ("e".to_owned(), "Open station card".to_owned()),
    ] {
        assert!(station.contains(&row), "cheat-sheet should list {row:?}");
    }
}

#[test]
fn search_enter_rows_are_listed_as_fixed_help_rows() {
    let app = App::new(100);
    let groups = help_groups(&app);

    let search_box = groups
        .iter()
        .find_map(|(title, rows)| (title == "Search box").then_some(rows))
        .expect("search box group");
    // Enter→Search is a fixed row at the top; the keymap-driven rows follow it.
    assert_eq!(
        search_box.first(),
        Some(&("Enter".to_owned(), "Search".to_owned()))
    );
    assert!(search_box.contains(&("^a".to_owned(), "Select all".to_owned())));
    assert!(search_box.contains(&("Tab".to_owned(), "Open source menu".to_owned())));
    assert!(search_box.contains(&("⇧Tab".to_owned(), "Focus search results".to_owned())));

    let ai_box = groups
        .iter()
        .find_map(|(title, rows)| (title == "DJAI box").then_some(rows))
        .expect("ai box group");
    assert_eq!(
        ai_box.first(),
        Some(&("Enter".to_owned(), "Send".to_owned()))
    );
    assert!(ai_box.contains(&("^a".to_owned(), "Select all".to_owned())));

    let search_results = groups
        .iter()
        .find_map(|(title, rows)| (title == "Search results").then_some(rows))
        .expect("search results group");
    assert_eq!(
        search_results.first(),
        Some(&("Enter".to_owned(), "Play selected".to_owned()))
    );
    assert!(search_results.contains(&("⇧Tab".to_owned(), "Focus search box".to_owned())));
    assert!(search_results.contains(&("Tab".to_owned(), "Open source menu".to_owned())));
    // `\` adds to the queue.
    assert!(search_results.contains(&("\\".to_owned(), "Add to queue".to_owned())));
}

#[test]
fn playlists_context_gets_its_own_cheat_sheet_group() {
    let app = App::new(100);
    let groups = help_groups(&app);

    let playlists = groups
        .iter()
        .find_map(|(title, rows)| (title == "Playlists").then_some(rows))
        .expect("playlists group");
    assert!(playlists.contains(&("Enter".to_owned(), "Open / play selected".to_owned())));
    assert!(playlists.contains(&("a".to_owned(), "Play playlist".to_owned())));
    assert!(playlists.contains(&("n".to_owned(), "New playlist".to_owned())));
    assert!(playlists.contains(&("Del".to_owned(), "Delete playlist / remove song".to_owned())));
    assert!(playlists.contains(&("q".to_owned(), "Back / close".to_owned())));
    assert!(playlists.contains(&("p".to_owned(), "Add to playlist".to_owned())));

    let library = groups
        .iter()
        .find_map(|(title, rows)| (title == "Library").then_some(rows))
        .expect("library group");
    assert!(library.contains(&("p".to_owned(), "Add to playlist".to_owned())));
}

#[test]
fn library_lists_play_add_to_queue_and_play_whole_tab() {
    let app = App::new(100);
    let library = help_groups(&app)
        .into_iter()
        .find_map(|(title, rows)| (title == "Library").then_some(rows))
        .expect("library group");
    for row in [
        ("Enter".to_owned(), "Play selected".to_owned()),
        ("M-⇧l".to_owned(), "Open Local Library".to_owned()),
        ("\\".to_owned(), "Add to queue".to_owned()),
        ("a".to_owned(), "Play whole tab".to_owned()),
    ] {
        assert!(library.contains(&row), "cheat-sheet should list {row:?}");
    }
}

#[test]
fn active_local_find_help_lists_its_fixed_result_actions() {
    let mut app = App::new(100);
    app.local_dedicated_mode = true;
    app.mode = Mode::Search;
    let local_find = help_groups(&app)
        .into_iter()
        .find_map(|(title, rows)| (title == "Local Find").then_some(rows))
        .expect("contextual Local Find group");
    for row in [
        ("Enter".to_owned(), "Search / open / play".to_owned()),
        ("/".to_owned(), "Refine scope and sort".to_owned()),
        ("A".to_owned(), "Add all results".to_owned()),
        ("q".to_owned(), "Close Find".to_owned()),
    ] {
        assert!(
            local_find.contains(&row),
            "missing Local Find help row {row:?}"
        );
    }
}

#[test]
fn player_lists_delete_current_queue_binding() {
    let app = App::new(100);
    let player = help_groups(&app)
        .into_iter()
        .find_map(|(title, rows)| (title == "Player").then_some(rows))
        .expect("player group");

    assert!(player.contains(&("Del".to_owned(), "Remove current from queue".to_owned())));
}

#[test]
fn page_and_jump_keys_appear_in_the_cheatsheet() {
    let app = App::new(100);
    let nav = help_groups(&app)
        .into_iter()
        .find_map(|(title, rows)| (title == "Common navigation & text editing").then_some(rows))
        .expect("navigation group");
    for row in [
        ("PgUp".to_owned(), "Page up".to_owned()),
        ("PgDn".to_owned(), "Page down".to_owned()),
        ("Home".to_owned(), "Jump to top".to_owned()),
        ("End".to_owned(), "Jump to bottom".to_owned()),
    ] {
        assert!(nav.contains(&row), "cheat-sheet should list {row:?}");
    }
}

#[test]
fn text_zoom_appears_in_both_cheat_sheets() {
    let app = App::new(100);

    // Keyboard sheet: the Global group lists both zoom chords via the keymap table.
    let global = help_groups(&app)
        .into_iter()
        .find_map(|(title, rows)| (title == "Global").then_some(rows))
        .expect("global group");
    for row in [
        ("^=".to_owned(), "Text size up".to_owned()),
        ("^-".to_owned(), "Text size down".to_owned()),
    ] {
        assert!(global.contains(&row), "cheat-sheet should list {row:?}");
    }

    // Mouse sheet: the Common group explains Ctrl+wheel.
    let common = mouse_help_groups(&app)
        .into_iter()
        .find_map(|(title, rows)| (title == "Common").then_some(rows))
        .expect("common group");
    assert!(
        common
            .iter()
            .any(|(gesture, what)| gesture == "Ctrl + wheel" && what.contains("Zoom")),
        "mouse cheat-sheet should explain Ctrl+wheel zoom"
    );
}

#[test]
fn player_mouse_help_lists_lyric_navigation_and_sync_controls() {
    let app = App::new(100);
    let player = mouse_help_groups(&app)
        .into_iter()
        .find_map(|(title, rows)| (title == "Player").then_some(rows))
        .expect("player mouse group");

    for gesture in ["Lyric line", "Lyrics [±]", "Lyrics −/+"] {
        assert!(
            player.iter().any(|(label, _)| label == gesture),
            "mouse cheat-sheet should list {gesture}"
        );
    }
}

#[test]
fn context_menu_fallback_is_editable_and_draft_live_in_both_cheat_sheets() {
    assert!(
        keymap::editable_entries().contains(&(KeyContext::Global, Action::OpenContextMenu)),
        "the keyboard Settings list must expose the context-menu fallback"
    );

    let mut app = App::new(100);
    app.update(crate::app::Msg::Key(crossterm::event::KeyEvent::new(
        crossterm::event::KeyCode::Char('o'),
        crossterm::event::KeyModifiers::NONE,
    )));
    let f8 = keymap::parse_chord("f8").expect("F8 chord");
    app.settings
        .as_mut()
        .expect("Settings draft")
        .keymap
        .rebind(KeyContext::Global, Action::OpenContextMenu, f8)
        .expect("unused Global chord");

    assert_ne!(
        app.keymap
            .chord(KeyContext::Global, Action::OpenContextMenu),
        Some(f8),
        "the committed keymap remains unchanged until Settings closes"
    );
    let global = help_groups(&app)
        .into_iter()
        .find_map(|(title, rows)| (title == "Global").then_some(rows))
        .expect("Global keyboard group");
    assert!(global.contains(&("F8".to_owned(), "Open context menu".to_owned())));

    let common = mouse_help_groups(&app)
        .into_iter()
        .find_map(|(title, rows)| (title == "Common").then_some(rows))
        .expect("Common mouse group");
    assert!(
        common
            .iter()
            .any(|(label, _)| label == "Open context menu · F8")
    );
    assert!(
        common
            .iter()
            .all(|(label, description)| !label.contains("F10") && !description.contains("F10")),
        "mouse help must not retain the old hardcoded default"
    );
}
