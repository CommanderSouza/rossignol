use super::*;

fn focus_current_settings_field(app: &mut App, field: Field) {
    let row = app
        .settings
        .as_ref()
        .expect("settings open")
        .fields()
        .iter()
        .position(|f| *f == field)
        .expect("field exists in current settings tab");
    for _ in 0..row {
        app.update(Msg::Key(key(KeyCode::Down)));
    }
}

pub(super) fn update_and_admit(app: &mut App, msg: Msg) -> Vec<Cmd> {
    let mut cmds = app.update(msg);
    admit_player_transition(app, &mut cmds);
    cmds
}

#[test]
fn settings_key_opens_and_q_closes_without_quitting() {
    let mut app = app_playing(1, 0);
    app.update(Msg::Key(key(KeyCode::Char('o'))));
    assert_eq!(app.mode, Mode::Settings);
    assert!(app.settings.is_some());
    update_and_admit(&mut app, Msg::Key(key(KeyCode::Char('q'))));
    assert_eq!(app.mode, Mode::Player);
    assert!(!app.should_quit);
    assert!(app.settings.is_none());
}

fn mouse_binding_row(
    context: crate::mousemap::MouseContext,
    gesture: crate::mousemap::MouseGesture,
) -> usize {
    let context = crate::mousemap::MouseContext::ALL
        .iter()
        .position(|candidate| *candidate == context)
        .unwrap();
    let gesture = crate::mousemap::MouseGesture::ALL
        .iter()
        .position(|candidate| *candidate == gesture)
        .unwrap();
    crate::keymap::editable_entries().len()
        + context * crate::mousemap::MouseGesture::ALL.len()
        + gesture
}

#[test]
fn settings_mouse_binding_cycles_and_persists_with_single_double_safety() {
    use crate::mousemap::{MouseAction, MouseContext, MouseGesture, MouseMap};

    let mut app = app_playing(1, 0);
    app.update(Msg::Key(key(KeyCode::Char('o'))));
    {
        let st = app.settings.as_mut().unwrap();
        st.tab = SettingsTab::Keys;
        st.row = mouse_binding_row(MouseContext::Search, MouseGesture::RightClick);
    }

    // Enter cycles Context menu → Activate. A direct single-click action disables the matching
    // double-click binding so one physical double click cannot execute the row twice.
    app.update(Msg::Key(key(KeyCode::Enter)));
    let draft = &app.settings.as_ref().unwrap().mousemap;
    assert_eq!(
        draft.action(MouseContext::Search, MouseGesture::RightClick),
        MouseAction::Activate
    );
    assert_eq!(
        draft.action(MouseContext::Search, MouseGesture::RightDoubleClick),
        MouseAction::Disabled
    );
    assert!(app.settings.as_ref().unwrap().capturing.is_none());

    let cmds = update_and_admit(&mut app, Msg::Key(key(KeyCode::Char('q'))));
    let saved = save_config(&cmds).expect("a SaveConfig cmd");
    assert_eq!(
        saved
            .mouse_bindings
            .get("search.right_click")
            .map(String::as_str),
        Some("activate")
    );
    assert_eq!(
        saved
            .mouse_bindings
            .get("search.right_double_click")
            .map(String::as_str),
        Some("disabled")
    );
    assert_eq!(app.mousemap, MouseMap::from_config(saved));

    let mut restored = App::new(100);
    restored.apply_config(saved);
    assert_eq!(restored.mousemap, app.mousemap);
}

#[test]
fn remapped_focus_keys_switch_library_and_settings_tabs() {
    let mut app = app_playing(1, 0);
    app.keymap
        .rebind(
            KeyContext::Common,
            Action::FocusNext,
            crate::keymap::parse_chord("f5").unwrap(),
        )
        .unwrap();
    app.keymap
        .rebind(
            KeyContext::Common,
            Action::FocusPrev,
            crate::keymap::parse_chord("f6").unwrap(),
        )
        .unwrap();

    app.update(Msg::Key(key(KeyCode::Char('l'))));
    assert_eq!(app.library_ui.tab, LibraryTab::All);
    app.update(Msg::Key(key(KeyCode::F(5))));
    assert_eq!(app.library_ui.tab, LibraryTab::Favorites);
    app.update(Msg::Key(key(KeyCode::F(6))));
    assert_eq!(app.library_ui.tab, LibraryTab::All);
    app.update(Msg::Key(key(KeyCode::Tab)));
    assert_eq!(app.library_ui.tab, LibraryTab::All);

    app.update(Msg::Key(key(KeyCode::Char('q'))));
    app.update(Msg::Key(key(KeyCode::Char('o'))));
    assert_eq!(app.settings.as_ref().unwrap().tab, SettingsTab::General);
    app.update(Msg::Key(key(KeyCode::F(5))));
    assert_eq!(app.settings.as_ref().unwrap().tab, SettingsTab::Playback);
    app.update(Msg::Key(key(KeyCode::F(6))));
    assert_eq!(app.settings.as_ref().unwrap().tab, SettingsTab::General);
    app.update(Msg::Key(key(KeyCode::Tab)));
    assert_eq!(app.settings.as_ref().unwrap().tab, SettingsTab::General);
}

#[test]
fn streaming_mode_cycles_on_the_ai_tab_and_persists() {
    use crate::streaming::StreamingMode;
    let mut app = app_playing(1, 0);
    app.update(Msg::Key(key(KeyCode::Char('o')))); // open settings (General)
    for _ in 0..3 {
        app.update(Msg::Key(key(KeyCode::Tab))); // → DJAI tab (index 3)
    }
    assert_eq!(app.settings.as_ref().unwrap().tab, SettingsTab::Ai);
    // The DJAI tab ends with the streaming fields; StreamingMode is one of them.
    focus_current_settings_field(&mut app, Field::StreamingMode);
    app.update(Msg::Key(key(KeyCode::Right))); // Balanced → Discovery
    assert_eq!(
        app.settings.as_ref().unwrap().draft.streaming_mode,
        StreamingMode::Discovery
    );
    assert!(app.status.text.contains("Curating style: Discovery"));
    // Closing settings commits the draft into config + emits a save.
    let cmds = update_and_admit(&mut app, Msg::Key(key(KeyCode::Esc)));
    assert_eq!(app.config.streaming.mode, StreamingMode::Discovery);
    assert!(
        cmds.iter()
            .any(|c| matches!(c, Cmd::Persist(PersistCmd::Config(_))))
    );
}

#[test]
fn settings_key_capture_accepts_ctrl_chords() {
    let mut app = app_playing(1, 0);
    app.update(Msg::Key(key(KeyCode::Char('o')))); // open settings
    for _ in 0..2 {
        app.update(Msg::Key(key(KeyCode::Tab))); // → Hotkeys tab (index 2)
    }
    assert_eq!(app.settings.as_ref().unwrap().tab, SettingsTab::Keys);
    app.update(Msg::Key(key(KeyCode::Enter))); // capture first binding: player.toggle_pause
    assert_eq!(
        app.settings.as_ref().unwrap().capturing,
        Some((KeyContext::Player, Action::TogglePause))
    );
    app.update(Msg::Key(ctrl(KeyCode::Char('ㅌ'))));
    assert_eq!(
        app.settings.as_ref().unwrap().keymap.action(
            KeyContext::Player,
            crate::keymap::parse_chord("ctrl+x").unwrap()
        ),
        Some(Action::TogglePause)
    );
    assert!(app.status.text.contains("^x"));

    let cmds = update_and_admit(&mut app, Msg::Key(key(KeyCode::Char('q'))));
    let saved = save_config(&cmds).expect("a SaveConfig cmd");
    assert_eq!(
        saved
            .keybindings
            .get("player.toggle_pause")
            .map(String::as_str),
        Some("ctrl+x")
    );
}

#[test]
fn settings_key_capture_conflict_raises_modal_warning() {
    let mut app = app_playing(1, 0);
    app.update(Msg::Key(key(KeyCode::Char('o')))); // open settings
    for _ in 0..2 {
        app.update(Msg::Key(key(KeyCode::Tab))); // → Hotkeys tab (index 2)
    }
    assert_eq!(app.settings.as_ref().unwrap().tab, SettingsTab::Keys);
    app.update(Msg::Key(key(KeyCode::Enter))); // capture player.toggle_pause

    // `q` is already Back in Player → a conflict warning pops instead of silently
    // dropping the rebind, and it names the offending chord, action, and context.
    app.update(Msg::Key(key(KeyCode::Char('q'))));
    let conflict = app
        .overlays
        .key_conflict
        .expect("a conflict warning should be raised");
    assert_eq!(conflict.existing, Action::Back);
    assert_eq!(conflict.ctx, KeyContext::Player);
    assert_eq!(conflict.chord, crate::keymap::parse_chord("q").unwrap());
    // The binding was left untouched: space still toggles pause, `q` still means Back.
    let km = &app.settings.as_ref().unwrap().keymap;
    assert_eq!(
        km.action(
            KeyContext::Player,
            crate::keymap::parse_chord("space").unwrap()
        ),
        Some(Action::TogglePause)
    );
    assert_eq!(
        km.action(KeyContext::Player, crate::keymap::parse_chord("q").unwrap()),
        Some(Action::Back)
    );

    // The popup is modal: the next key only dismisses it (here `q` does NOT save+quit).
    let cmds = update_and_admit(&mut app, Msg::Key(key(KeyCode::Char('q'))));
    assert!(app.overlays.key_conflict.is_none());
    assert!(
        save_config(&cmds).is_none(),
        "dismiss key must be swallowed, not saved"
    );
    assert!(app.settings.is_some(), "settings stayed open after dismiss");
}

#[test]
fn settings_close_applies_and_persists() {
    let mut app = app_playing(1, 0);
    app.update(Msg::Key(key(KeyCode::Char('o')))); // open (General)
    app.update(Msg::Key(key(KeyCode::Tab))); // Playback tab; row 0 = Speed
    update_and_admit(&mut app, Msg::Key(key(KeyCode::Right))); // speed 1.0 -> 1.1 (draft)
    assert!(
        (app.playback.speed - 1.0).abs() < 1e-9,
        "committed speed unchanged while editing"
    );
    let cmds = update_and_admit(&mut app, Msg::Key(key(KeyCode::Char('q')))); // save+quit
    assert_eq!(app.mode, Mode::Player);
    assert!(
        (app.playback.speed - 1.1).abs() < 1e-9,
        "speed applied on close"
    );
    let saved = save_config(&cmds).expect("a SaveConfig cmd");
    assert_eq!(saved.speed, Some(1.1));
}

#[test]
fn settings_close_persists_live_audio() {
    let mut app = app_playing(1, 0);
    app.update(Msg::Key(key(KeyCode::Char('o')))); // open
    app.update(Msg::Key(key(KeyCode::Tab))); // Playback; Speed
    update_and_admit(&mut app, Msg::Key(key(KeyCode::Right))); // draft speed -> 1.1
    let cmds = update_and_admit(&mut app, Msg::Key(key(KeyCode::Esc))); // save+quit
    assert_eq!(app.mode, Mode::Player);
    assert!(
        (app.playback.speed - 1.1).abs() < 1e-9,
        "speed persisted on close"
    );
    assert_eq!(
        save_config(&cmds).expect("a SaveConfig cmd").speed,
        Some(1.1)
    );
    // Closing re-asserts the committed filter chain so the running track matches the
    // now-persisted settings.
    assert!(
        cmds.iter()
            .flat_map(Cmd::player_commands)
            .any(|command| matches!(command, PlayerCmd::SetAudioFilter(_)))
    );
}
