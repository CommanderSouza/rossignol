use super::*;

#[test]
fn general_settings_hide_the_tour_and_language() {
    let fields = SettingsTab::General.fields();
    assert!(!fields.contains(&Field::BeginnerMode));
    assert!(!fields.contains(&Field::Language));
}

#[test]
fn saving_settings_preserves_legacy_tour_progress_without_running_it() {
    let mut app = app_playing(1, 0);
    app.config.beginner_mode = false;
    app.config.beginner_tutorial = crate::config::BeginnerTutorialProgress {
        content_version: crate::config::BEGINNER_TUTORIAL_VERSION + 1,
        next_step: "future_spatial_mixer".to_owned(),
    };
    app.open_settings();
    let mut cmds = app.update(Msg::Key(key(KeyCode::Char('q'))));
    admit_player_transition(&mut app, &mut cmds);
    let saved = save_config(&cmds).expect("a SaveConfig cmd");
    assert!(!saved.beginner_mode);
    assert!(!app.onboarding.active());
    assert_eq!(saved.beginner_tutorial.next_step, "future_spatial_mixer");
}
