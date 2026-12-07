use super::*;
use crate::util::delivery::{DeliveryError, DeliveryReceipt};

fn app_with_settings() -> App {
    let mut app = App::new(100);
    app.open_settings();
    app
}

fn reject(app: &mut App, cmds: Vec<Cmd>, error: DeliveryError) -> Vec<Cmd> {
    let intent = cmds
        .into_iter()
        .find_map(|cmd| match cmd {
            Cmd::PlayerControl(PlayerControl::Intent(intent)) => Some(*intent),
            _ => None,
        })
        .expect("Settings player intent");
    crate::runtime::player_delivery::settle_player_intent(app, intent, Err(error))
}

fn accept(app: &mut App, cmds: &[Cmd]) -> Vec<Cmd> {
    app.admit_player_intents_with_followups_for_test(cmds)
}

#[test]
fn speed_preview_commits_only_after_admission() {
    for error in [DeliveryError::Busy, DeliveryError::Closed] {
        let mut app = app_with_settings();
        let before = app.settings.as_deref().unwrap().draft.speed;
        let config_before = app.config.speed;
        let cmds = app.settings_preview_speed(1);

        assert_eq!(app.settings.as_deref().unwrap().draft.speed, before);
        assert!(reject(&mut app, cmds, error).is_empty());
        assert_eq!(app.settings.as_deref().unwrap().draft.speed, before);
        assert_eq!(app.playback.speed, before);
        assert_eq!(app.config.speed, config_before);
    }

    let mut app = app_with_settings();
    let cmds = app.settings_preview_speed(1);
    assert!(matches!(
        cmds[0].player_command(),
        Some(PlayerCmd::SetProperty { name, value })
            if name == "speed" && value.as_f64() == Some(1.1)
    ));
    assert!(accept(&mut app, &cmds).is_empty());
    assert_eq!(app.settings.as_deref().unwrap().draft.speed, 1.1);
    assert_eq!(app.playback.speed, 1.0);
    assert_eq!(app.config.speed, None);
}

#[test]
fn settings_save_rejection_keeps_screen_live_state_and_config_unchanged() {
    for error in [DeliveryError::Busy, DeliveryError::Closed] {
        let mut app = app_with_settings();
        app.settings.as_deref_mut().unwrap().draft.speed = 1.6;
        app.settings.as_deref_mut().unwrap().draft.normalize = true;
        let config_speed = app.config.speed;
        let config_normalize = app.config.normalize;
        let cmds = app.close_settings();

        assert!(
            cmds.iter()
                .all(|cmd| !matches!(cmd, Cmd::Persist(PersistCmd::Config(_))))
        );
        assert!(reject(&mut app, cmds, error).is_empty());
        assert_eq!(app.mode, Mode::Settings);
        assert!(app.settings.is_some());
        assert_eq!(app.settings.as_deref().unwrap().draft.speed, 1.6);
        assert!(app.settings.as_deref().unwrap().draft.normalize);
        assert_eq!(app.playback.speed, 1.0);
        assert!(!app.audio.normalize);
        assert_eq!(app.config.speed, config_speed);
        assert_eq!(app.config.normalize, config_normalize);
    }
}

#[test]
fn settings_save_admits_speed_and_filter_then_closes_and_persists_once() {
    let mut app = app_with_settings();
    app.streaming.consecutive_failures = 2;
    {
        let draft = &mut app.settings.as_deref_mut().unwrap().draft;
        draft.speed = 1.4;
        draft.eq_preset = EqPreset::BassBoost;
        draft.eq_bands = EqPreset::BassBoost.gains();
        draft.normalize = true;
        draft.autoplay_streaming = true;
    }
    let cmds = app.close_settings();
    let commands: Vec<&PlayerCmd> = cmds.iter().flat_map(Cmd::player_commands).collect();
    assert!(matches!(
        commands.as_slice(),
        [
            PlayerCmd::SetProperty { name, value },
            PlayerCmd::SetAudioFilter(filter)
        ] if name == "speed"
            && value.as_f64() == Some(1.4)
            && filter.contains("dynaudnorm")
            && filter.contains("equalizer")
    ));
    assert_eq!(app.mode, Mode::Settings);
    assert!(app.settings.is_some());

    let follow_ups = crate::runtime::player_delivery::settle_player_intent(
        &mut app,
        cmds.into_iter()
            .find_map(|cmd| match cmd {
                Cmd::PlayerControl(PlayerControl::Intent(intent)) => Some(*intent),
                _ => None,
            })
            .expect("Settings save intent"),
        Ok(DeliveryReceipt::Enqueued),
    );
    assert_eq!(app.mode, Mode::Player);
    assert!(app.settings.is_none());
    assert_eq!(app.playback.speed, 1.4);
    assert_eq!(app.audio.preset, EqPreset::BassBoost);
    assert_eq!(app.audio.bands, EqPreset::BassBoost.gains());
    assert!(app.audio.normalize);
    assert_eq!(app.config.speed, Some(1.4));
    assert_eq!(app.config.normalize, Some(true));
    assert!(app.autoplay_streaming);
    assert_eq!(app.config.autoplay_streaming, Some(true));
    assert_eq!(
        app.streaming.consecutive_failures, 2,
        "the post-admission commit must not reset the streaming breaker"
    );
    assert_eq!(
        follow_ups
            .iter()
            .filter(|cmd| matches!(cmd, Cmd::Persist(PersistCmd::Config(_))))
            .count(),
        1
    );
    assert!(
        follow_ups
            .iter()
            .flat_map(Cmd::player_commands)
            .next()
            .is_none()
    );
    assert!(
        follow_ups
            .iter()
            .all(|cmd| !matches!(cmd, Cmd::StreamingFallback { .. })),
        "Settings save must not start a refill from the commit boundary"
    );
}

#[test]
fn settings_exits_commit_inline_when_playback_tool_is_missing() {
    crate::test_util::env::with_vars(&[("PATH", Some("/nonexistent-rossignol-test"))], || {
        let mut app = app_with_settings();
        app.enable_runtime_tool_checks();
        app.settings.as_deref_mut().unwrap().draft.normalize = true;

        let cmds = app.close_settings();
        assert!(
            cmds.iter().all(|cmd| !matches!(cmd, Cmd::PlayerControl(_))),
            "a missing player must not gate the save on admission"
        );
        assert!(app.settings.is_none());
        assert_eq!(app.mode, Mode::Player);
        assert!(app.audio.normalize);
        assert_eq!(
            cmds.iter()
                .filter(|cmd| matches!(cmd, Cmd::Persist(PersistCmd::Config(_))))
                .count(),
            1
        );

        let mut app = app_with_settings();
        app.enable_runtime_tool_checks();
        let cmds = app.close_settings_for_quit();
        assert!(
            cmds.iter().all(|cmd| !matches!(cmd, Cmd::PlayerControl(_))),
            "Ctrl+Q must not gate on player admission when mpv is missing"
        );
        assert!(app.should_quit);
    });
}
