//! Sleep-timer reducer tests: popup editing, arming/cancel, the fade tick, and the fire
//! path's canonical player intents.

use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::*;
use crate::player::PlayerCmd;
use rossignol_core::sleep_timer::SleepTimer;

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::empty())
}

fn player_intent_labels(cmds: &[Cmd]) -> Vec<String> {
    cmds.iter()
        .filter_map(|cmd| match cmd {
            Cmd::PlayerControl(PlayerControl::Intent(intent)) => Some(intent.label.to_string()),
            _ => None,
        })
        .collect()
}

fn player_intent_commands(cmds: &[Cmd]) -> Vec<(String, PlayerCmd)> {
    cmds.iter()
        .filter_map(|cmd| match cmd {
            Cmd::PlayerControl(PlayerControl::Intent(intent)) => Some((
                intent.label.to_string(),
                intent.commands.first().cloned().expect("one command"),
            )),
            _ => None,
        })
        .collect()
}

#[test]
fn popup_opens_with_configured_preset_and_typing_arms() {
    let mut app = App::new(100);
    app.open_sleep_popup();
    let popup = app.sleep.popup.as_ref().expect("popup open");
    assert_eq!(popup.input, "30");
    assert!(!popup.error);

    // Replace the preset with a typed value: backspaces then digits.
    for _ in 0..2 {
        app.on_key_sleep_popup(key(KeyCode::Backspace));
    }
    app.on_key_sleep_popup(key(KeyCode::Char('5')));
    let cmds = app.on_key_sleep_popup(key(KeyCode::Enter));
    assert!(app.sleep.popup.is_none(), "popup closes on commit");
    assert!(cmds.is_empty(), "arming emits no player intents");
    assert!(app.sleep.timer.is_some(), "timer armed");
    let remaining = app
        .sleep
        .timer
        .and_then(|timer| timer.remaining_secs(Instant::now()))
        .expect("armed timer counts down");
    assert!(
        (295..=300).contains(&remaining),
        "5-minute arm: {remaining}s"
    );
    assert!(
        !app.status.text.is_empty(),
        "arm announces on the status line"
    );
}

#[test]
fn popup_off_cancels_an_armed_timer() {
    let mut app = App::new(100);
    app.arm_sleep_timer(30);
    assert!(app.sleep.timer.is_some());
    app.open_sleep_popup();
    // Typing `off` from the untouched preset replaces it and cancels on Enter.
    for c in ['o', 'f', 'f'] {
        app.on_key_sleep_popup(key(KeyCode::Char(c)));
    }
    let cmds = app.on_key_sleep_popup(key(KeyCode::Enter));
    assert!(app.sleep.timer.is_none(), "cancel clears the timer");
    assert!(cmds.is_empty(), "cancel before the fade emits no intents");
    assert!(!app.status.text.is_empty());
}

#[test]
fn tick_fires_past_deadline_and_restores_pre_fade_volume() {
    let mut app = App::new(100);
    app.playback.volume = 100;
    app.playback.paused = false;
    // A timer whose deadline already passed with a recorded pre-fade volume.
    app.sleep.timer = Some(SleepTimer {
        deadline: Instant::now() - Duration::from_secs(1),
        fade: Duration::from_secs(30),
        pre_fade_volume: Some(64),
        fading: true,
        last_sent: Some(0),
    });
    let cmds = app.handle_sleep_tick();
    assert!(app.sleep.timer.is_none(), "fire clears the timer");
    let intents = player_intent_commands(&cmds);
    assert_eq!(
        intents.len(),
        2,
        "restore volume + pause, got labels {:?}",
        player_intent_labels(&cmds)
    );
    assert_eq!(intents[0].0, "sleep_restore");
    assert!(matches!(intents[0].1, PlayerCmd::SetVolume(64)));
    assert_eq!(intents[1].0, "sleep_fire");
    assert!(matches!(
        intents[1].1,
        PlayerCmd::SetProperty { ref name, .. } if name == "pause"
    ));
    assert!(
        !app.status.text.is_empty(),
        "fire announces on the status line"
    );
}

#[test]
fn tick_is_inert_without_an_armed_timer() {
    let mut app = App::new(100);
    let cmds = app.handle_sleep_tick();
    assert!(cmds.is_empty());
}

#[test]
fn chapter_jump_seeks_to_the_next_boundary_through_the_intent_path() {
    let mut app = App::new(100);
    app.playback.duration = Some(600.0);
    app.playback.time_pos = Some(10.0);
    app.playback.chapters = vec![
        crate::player::Chapter {
            title: "One".into(),
            start_secs: 0.0,
        },
        crate::player::Chapter {
            title: "Two".into(),
            start_secs: 120.0,
        },
        crate::player::Chapter {
            title: "Three".into(),
            start_secs: 300.0,
        },
    ];
    let epoch_before = app.playback.position_epoch;
    let mut cmds = app.jump_chapter(true);
    let intents = player_intent_commands(&cmds);
    assert_eq!(
        intents.len(),
        1,
        "one seek intent, got labels {:?}",
        player_intent_labels(&cmds)
    );
    assert!(matches!(
        intents[0].1,
        PlayerCmd::SeekAbsolute { seconds, .. } if (seconds - 120.0).abs() < f64::EPSILON
    ));
    admit_player_transition(&mut app, &mut cmds);
    assert!(
        app.playback.position_epoch > epoch_before,
        "chapter seek bumps position_epoch through the central path"
    );

    // A track without chapters explains itself instead of seeking.
    let mut plain = App::new(100);
    plain.playback.duration = Some(600.0);
    plain.playback.chapters.clear();
    let cmds = plain.jump_chapter(true);
    assert!(cmds.is_empty());
    assert!(!plain.status.text.is_empty());
}
