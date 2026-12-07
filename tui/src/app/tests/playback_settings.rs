use super::*;

#[test]
fn load_song_reapplies_active_eq_chain() {
    let mut app = app_playing(3, 0);
    app.audio.bands = EqPreset::BassBoost.gains();
    // A manual skip reloads the track and must re-send the EQ chain (gapless rebuild
    // can otherwise drop the labeled bands).
    let cmds = app.update(Msg::Key(key(KeyCode::Char('.'))));
    assert!(
        af(&cmds)
            .expect("a SetAudioFilter cmd")
            .contains("equalizer")
    );
}

#[test]
fn apply_config_pushes_playback_settings() {
    let cfg = crate::config::Config {
        eq_preset: EqPreset::Vocal,
        normalize: Some(true),
        speed: Some(1.5),
        seek_seconds: Some(30.0),
        shuffle: Some(true),
        repeat: crate::queue::Repeat::One,
        autoplay_streaming: Some(true),
        ..crate::config::Config::default()
    };
    let mut app = App::new(100);
    app.apply_config(&cfg);
    assert_eq!(app.audio.preset, EqPreset::Vocal);
    assert_eq!(app.audio.bands, EqPreset::Vocal.gains());
    assert!(app.audio.normalize);
    assert!((app.playback.speed - 1.5).abs() < 1e-9);
    assert!((app.audio.seek_seconds - 30.0).abs() < 1e-9);
    assert!(app.queue.shuffle);
    assert_eq!(app.queue.repeat, crate::queue::Repeat::One);
    // Music-mode invariant: this config carries both repeat and autoplay on, which can't both be
    // on — apply_config keeps the deliberate repeat and drops streaming.
    assert!(!app.autoplay_streaming);
}

#[test]
fn cannot_enable_streaming_while_repeat_on() {
    let mut app = app_playing(3, 0);
    app.queue.repeat = crate::queue::Repeat::All;
    let cmds = app.update(Msg::Key(ctrl(KeyCode::Char('r'))));
    assert!(!app.autoplay_streaming, "streaming stays off");
    assert!(!app.status.text.is_empty(), "a message is shown");
    assert!(save_config(&cmds).is_none(), "nothing persisted");
    assert_eq!(
        app.queue.repeat,
        crate::queue::Repeat::All,
        "repeat untouched"
    );
}

#[test]
fn cannot_enable_repeat_while_streaming_on() {
    let mut app = app_playing(3, 0);
    app.autoplay_streaming = true;
    let cmds = app.update(Msg::Key(key(KeyCode::Char('r'))));
    assert_eq!(
        app.queue.repeat,
        crate::queue::Repeat::Off,
        "repeat stays off"
    );
    assert!(app.autoplay_streaming, "streaming untouched");
    assert!(!app.status.text.is_empty(), "a message is shown");
    assert!(save_config(&cmds).is_none(), "nothing persisted");
}

#[test]
fn seek_keys_use_the_configured_interval() {
    let mut app = app_playing(1, 0);
    app.apply_config(&crate::config::Config {
        seek_seconds: Some(30.0),
        ..Default::default()
    });
    // Forward (→) jumps +interval, backward (←) jumps −interval.
    let cmds = app.update(Msg::Key(key(KeyCode::Right)));
    match cmds.as_slice() {
        [cmd] => match cmd.player_command() {
            Some(PlayerCmd::SeekRelative(s)) => assert!((*s - 30.0).abs() < 1e-9),
            _ => panic!("expected a single SeekRelative(+30) cmd"),
        },
        _ => panic!("expected a single SeekRelative(+30) cmd"),
    }
    app.admit_player_intents_for_test(&cmds);

    let cmds = app.update(Msg::Key(key(KeyCode::Left)));
    match cmds.as_slice() {
        [cmd] => match cmd.player_command() {
            Some(PlayerCmd::SeekRelative(s)) => assert!((*s + 30.0).abs() < 1e-9),
            _ => panic!("expected a single SeekRelative(-30) cmd"),
        },
        _ => panic!("expected a single SeekRelative(-30) cmd"),
    }
    app.admit_player_intents_for_test(&cmds);
}
