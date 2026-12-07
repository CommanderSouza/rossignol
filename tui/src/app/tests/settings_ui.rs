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

#[test]
fn streaming_mode_cycles_on_the_ai_tab_and_persists() {
    use crate::streaming::StreamingMode;
    let mut app = app_playing(1, 0);
    app.update(Msg::Key(key(KeyCode::Char('o')))); // open settings (General)
    for _ in 0..2 {
        app.update(Msg::Key(key(KeyCode::Tab))); // → DJAI tab (index 2)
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
