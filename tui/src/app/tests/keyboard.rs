use super::*;

fn use_legacy_keyboard(app: &mut App) {
    app.terminal_keyboard_mode = crate::terminal_keyboard::KeyboardInputMode::Legacy;
}

fn begin_key_capture(app: &mut App, ctx: KeyContext, action: Action) {
    if app.settings.is_none() {
        app.open_settings();
    }
    let row = crate::keymap::editable_entries()
        .iter()
        .position(|entry| *entry == (ctx, action))
        .expect("editable keybinding");
    let st = app.settings.as_mut().expect("settings open");
    st.tab = SettingsTab::Keys;
    st.row = row;
    app.settings_begin_capture();
    assert_eq!(
        app.settings.as_ref().unwrap().capturing,
        Some((ctx, action))
    );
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
fn settings_capture_conflict_checks_ctrl_q_but_ctrl_c_remains_emergency_quit() {
    let mut app = App::new(100);
    use_legacy_keyboard(&mut app);
    begin_key_capture(&mut app, KeyContext::Player, Action::TogglePause);

    app.update(Msg::Key(ctrl(KeyCode::Char('q'))));

    assert!(!app.should_quit);
    assert_eq!(app.mode, Mode::Settings);
    assert_eq!(
        app.overlays.key_conflict.map(|conflict| conflict.existing),
        Some(Action::Quit)
    );

    let mut emergency = App::new(100);
    begin_key_capture(&mut emergency, KeyContext::Player, Action::TogglePause);
    let mut cmds = emergency.update(Msg::Key(ctrl(KeyCode::Char('c'))));
    assert!(
        !cmds.is_empty(),
        "Ctrl+C must start the Settings quit transaction"
    );
    admit_player_transition(&mut emergency, &mut cmds);
    assert!(emergency.should_quit);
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

#[test]
fn text_edit_remaps_beat_typeable_and_input_context_actions() {
    let mut search = App::new(100);
    search.update(Msg::Key(key(KeyCode::Char('s'))));
    for c in "lofi".chars() {
        search.update(Msg::Key(key(KeyCode::Char(c))));
    }
    search.update(Msg::Key(ctrl(KeyCode::Char('a'))));
    search
        .keymap
        .rebind(
            KeyContext::Common,
            Action::DeleteChar,
            Chord::new(KeyCode::Char(';'), KeyModifiers::empty()),
        )
        .unwrap();
    search.update(Msg::Key(key(KeyCode::Char(';'))));
    assert!(search.search.input.is_empty());

    for c in "word".chars() {
        search.update(Msg::Key(key(KeyCode::Char(c))));
    }
    search
        .keymap
        .rebind(
            KeyContext::Common,
            Action::MoveCursorLeft,
            Chord::new(KeyCode::Char('a'), KeyModifiers::CONTROL),
        )
        .unwrap();
    search.update(Msg::Key(ctrl(KeyCode::Char('a'))));
    assert!(!search.search.select_all);
    assert_eq!(
        search.search.input_cursor.byte_index(&search.search.input),
        "wor".len()
    );

    let mut ai = App::new(100);
    ai.update(Msg::Key(key(KeyCode::Char('g'))));
    for c in "gem".chars() {
        ai.update(Msg::Key(key(KeyCode::Char(c))));
    }
    ai.update(Msg::Key(ctrl(KeyCode::Char('a'))));
    ai.keymap
        .rebind(
            KeyContext::Common,
            Action::DeleteChar,
            Chord::new(KeyCode::Char(';'), KeyModifiers::empty()),
        )
        .unwrap();
    ai.update(Msg::Key(key(KeyCode::Char(';'))));
    assert!(ai.ai.input.is_empty());
}

#[test]
fn word_delete_honors_remap_and_unbind_in_text_inputs() {
    let mut app = App::new(100);
    app.keymap
        .rebind(
            KeyContext::Common,
            Action::DeleteWord,
            crate::keymap::parse_chord("f8").unwrap(),
        )
        .unwrap();
    app.update(Msg::Key(key(KeyCode::Char('s'))));
    for c in "one two".chars() {
        app.update(Msg::Key(key(KeyCode::Char(c))));
    }

    app.update(Msg::Key(ctrl(KeyCode::Backspace)));
    assert_eq!(app.search.input, "one two");
    app.update(Msg::Key(key(KeyCode::F(8))));
    assert_eq!(app.search.input, "one ");

    app.keymap.unbind(KeyContext::Common, Action::DeleteWord);
    app.update(Msg::Key(key(KeyCode::F(8))));
    assert_eq!(app.search.input, "one ");
}

fn backspace() -> Chord {
    Chord::new(KeyCode::Backspace, KeyModifiers::empty())
}

#[test]
fn any_user_binding_of_backspace_turns_the_alias_off() {
    let mut app = App::new(100);
    app.mode = Mode::Library;
    app.keymap
        .rebind(KeyContext::Player, Action::QueueRemove, backspace())
        .unwrap();
    assert!(!app.backspace_reads_as_delete(backspace(), true));

    let mut app = App::new(100);
    app.queue_popup.open = true;
    app.keymap
        .rebind(
            KeyContext::Common,
            Action::DeleteChar,
            crate::keymap::parse_chord("f6").unwrap(),
        )
        .unwrap();
    app.keymap
        .rebind(KeyContext::Common, Action::Back, backspace())
        .unwrap();
    assert!(
        !app.backspace_reads_as_delete(backspace(), true),
        "Backspace bound to Back must close the popup, not delete a row"
    );
}
