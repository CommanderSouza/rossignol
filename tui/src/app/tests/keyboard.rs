use super::*;

fn use_legacy_keyboard(app: &mut App) {
    app.terminal_keyboard_mode = crate::terminal_keyboard::KeyboardInputMode::Legacy;
}

#[test]
fn q_is_back_in_player_mode_without_quitting() {
    let mut app = App::new(100);
    app.update(Msg::Key(key(KeyCode::Char('q'))));
    assert_eq!(app.mode, Mode::Player);
    assert!(!app.should_quit);
}

#[test]
fn ctrl_q_quits_in_player_mode() {
    let mut app = App::new(100);
    app.update(Msg::Key(ctrl(KeyCode::Char('q'))));
    assert!(app.should_quit);
}

#[test]
fn korean_ctrl_c_still_quits() {
    let mut app = App::new(100);
    app.update(Msg::Key(ctrl(KeyCode::Char('ㅊ'))));
    assert!(app.should_quit);
}

#[test]
fn legacy_ctrl_h_deletes_a_word_in_search_without_navigating() {
    let mut app = App::new(100);
    use_legacy_keyboard(&mut app);
    app.update(Msg::Key(key(KeyCode::Char('s'))));
    for c in "alpha beta".chars() {
        app.update(Msg::Key(key(KeyCode::Char(c))));
    }

    app.update(Msg::Key(ctrl(KeyCode::Char('h'))));

    assert_eq!(app.mode, Mode::Search);
    assert_eq!(app.search.input, "alpha ");
}

#[test]
fn ctrl_a_selects_then_backspace_clears_search_input() {
    let mut app = App::new(100);
    app.update(Msg::Key(key(KeyCode::Char('s')))); // open search (input focused)
    assert_eq!(app.mode, Mode::Search);
    for c in "lofi".chars() {
        app.update(Msg::Key(key(KeyCode::Char(c))));
    }
    assert_eq!(app.search.input, "lofi");
    app.update(Msg::Key(ctrl(KeyCode::Char('a'))));
    assert!(app.search.select_all);
    // Backspace with everything selected clears the field, not one char.
    app.update(Msg::Key(key(KeyCode::Backspace)));
    assert_eq!(app.search.input, "");
    assert!(!app.search.select_all);
}

#[test]
fn search_and_ai_support_middle_cursor_edits() {
    let mut app = App::new(100);
    app.update(Msg::Key(key(KeyCode::Char('s'))));
    for c in "ab🙂c".chars() {
        app.update(Msg::Key(key(KeyCode::Char(c))));
    }
    app.update(Msg::Key(key(KeyCode::Left)));
    app.update(Msg::Key(key(KeyCode::Left)));
    assert_eq!(app.search.input_cursor.byte_index(&app.search.input), 2);
    app.update(Msg::Key(key(KeyCode::Char('X'))));
    assert_eq!(app.search.input, "abX🙂c");
    app.update(Msg::Key(key(KeyCode::Backspace)));
    assert_eq!(app.search.input, "ab🙂c");

    app.update(Msg::Key(ctrl(KeyCode::Char('h'))));
    app.update(Msg::Key(key(KeyCode::Char('g'))));
    for c in "one two".chars() {
        app.update(Msg::Key(key(KeyCode::Char(c))));
    }
    app.update(Msg::Key(ctrl(KeyCode::Left)));
    app.update(Msg::Key(key(KeyCode::Char('X'))));
    assert_eq!(app.ai.input, "one Xtwo");
}
