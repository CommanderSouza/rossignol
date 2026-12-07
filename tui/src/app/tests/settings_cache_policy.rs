use super::*;

#[test]
fn long_form_seek_selector_cycles_forward_reverse_and_enter() {
    use crate::config::LongFormSeekOptimization::{Auto, Off, On};

    let mut app = App::new(100);
    app.open_settings();
    focus_settings_field(
        &mut app,
        SettingsTab::Playback,
        Field::LongFormSeekOptimization,
    );
    app.settings
        .as_mut()
        .unwrap()
        .draft
        .long_form_seek_optimization = Auto;

    assert!(app.settings_change(1).is_empty());
    assert_eq!(
        app.settings
            .as_ref()
            .unwrap()
            .draft
            .long_form_seek_optimization,
        Off
    );
    assert!(app.settings_change(1).is_empty());
    assert_eq!(
        app.settings
            .as_ref()
            .unwrap()
            .draft
            .long_form_seek_optimization,
        On
    );
    assert!(app.settings_change(1).is_empty());
    assert_eq!(
        app.settings
            .as_ref()
            .unwrap()
            .draft
            .long_form_seek_optimization,
        Auto
    );

    assert!(app.settings_change(-1).is_empty());
    assert_eq!(
        app.settings
            .as_ref()
            .unwrap()
            .draft
            .long_form_seek_optimization,
        On
    );

    app.settings
        .as_mut()
        .unwrap()
        .draft
        .long_form_seek_optimization = Auto;
    assert!(app.settings_activate().is_empty());
    assert_eq!(
        app.settings
            .as_ref()
            .unwrap()
            .draft
            .long_form_seek_optimization,
        Off,
        "Enter must match forward cycling"
    );
}

#[test]
fn settings_save_updates_live_long_form_policy_only_after_batch_admission() {
    use crate::config::LongFormSeekOptimization::{Off, On};

    let mut app = app_playing(1, 0);
    app.open_settings();
    app.settings
        .as_mut()
        .expect("settings")
        .draft
        .long_form_seek_optimization = On;

    let rejected = app.close_settings();
    assert!(
        rejected
            .iter()
            .flat_map(Cmd::player_commands)
            .any(|command| { matches!(command, PlayerCmd::SetLongFormSeekOptimization(On)) })
    );
    assert!(
        reject_player_transition(
            &mut app,
            rejected,
            crate::util::delivery::DeliveryError::Closed,
        )
        .is_empty()
    );
    assert_eq!(app.config.audio.mpv.long_form_seek_optimization, Off);
    assert!(app.settings.is_some());

    let mut accepted = app.close_settings();
    admit_player_transition(&mut app, &mut accepted);
    assert_eq!(app.config.audio.mpv.long_form_seek_optimization, On);
    assert!(app.settings.is_none());
}
