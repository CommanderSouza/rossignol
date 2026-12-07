use super::*;

fn timed_lines(times: &[f64]) -> std::sync::Arc<[LyricLine]> {
    times
        .iter()
        .enumerate()
        .map(|(index, time)| LyricLine {
            time: *time,
            text: format!("lyric {index:02}"),
        })
        .collect::<Vec<_>>()
        .into()
}

fn synced_app(times: &[f64], position: f64, duration: f64) -> App {
    let mut app = app_playing(2, 0);
    app.lyrics.visible = true;
    app.playback.duration = Some(duration);
    app.playback.time_pos = Some(position);
    app.playback.time_pos_at = Some(Instant::now());
    app.playback.paused = false;
    app.playback.speed = 1.0;
    app.update(Msg::LyricsResult {
        video_id: current(&app).to_owned(),
        lines: timed_lines(times),
    });
    app.dirty = false;
    app
}

fn repeat(code: KeyCode) -> KeyEvent {
    KeyEvent {
        code,
        modifiers: KeyModifiers::NONE,
        kind: KeyEventKind::Repeat,
        state: KeyEventState::NONE,
    }
}

fn seek_position(cmds: &[Cmd]) -> Option<f64> {
    cmds.iter()
        .flat_map(Cmd::player_commands)
        .find_map(|command| match command {
            PlayerCmd::SeekAbsolute {
                seconds,
                precision: crate::player::SeekPrecision::Exact,
            } => Some(*seconds),
            _ => None,
        })
}

#[test]
fn keyboard_mouse_and_repeat_share_exact_100ms_steps() {
    let mut app = synced_app(&[0.0, 5.0], 2.0, 10.0);
    let epoch = app.playback.position_epoch;

    assert!(app.update(Msg::Key(key(KeyCode::Char('z')))).is_empty());
    assert_eq!(app.lyrics.delay.steps(), -1);
    assert_eq!(app.playback.position_epoch, epoch);

    assert!(
        app.on_mouse_target(MouseTarget::LyricsDelayLater {
            video_id: "id0".into(),
        })
        .is_empty()
    );
    assert_eq!(app.lyrics.delay.steps(), 0);

    assert!(app.update(Msg::Key(repeat(KeyCode::Char('z')))).is_empty());
    assert_eq!(app.lyrics.delay.steps(), -1);

    app.keymap
        .rebind(
            KeyContext::Player,
            Action::LyricsDelayLater,
            crate::keymap::parse_chord("f6").unwrap(),
        )
        .unwrap();
    app.update(Msg::Key(repeat(KeyCode::F(6))));
    assert_eq!(app.lyrics.delay.steps(), 0, "repeat follows a remap");
    app.update(Msg::Key(repeat(KeyCode::Char('Z'))));
    assert_eq!(
        app.lyrics.delay.steps(),
        0,
        "the superseded character repeat is ignored"
    );

    app.overlays.help_visible = true;
    app.update(Msg::Key(repeat(KeyCode::F(6))));
    assert!(app.overlays.help_visible, "repeat cannot dismiss a modal");
    assert_eq!(app.lyrics.delay.steps(), 0);
    app.overlays.help_visible = false;
    app.mode = Mode::Search;
    app.search.focus = SearchFocus::Input;
    app.update(Msg::Key(repeat(KeyCode::Char('z'))));
    assert!(app.search.input.is_empty());
    assert_eq!(
        app.lyrics.delay.steps(),
        0,
        "repeat cannot leak into text input"
    );
}

#[test]
fn admitted_track_identity_alone_resets_the_session_delay() {
    let mut app = synced_app(&[0.0, 5.0], 1.0, 10.0);
    app.lyrics.delay = crate::lyrics::LyricDelay::from_steps(4);
    let owner = app.lyrics.delay_video_id.clone();

    let mut same = app.load_song(app.queue.current().cloned());
    assert_eq!(app.lyrics.delay.steps(), 4, "planning is non-mutating");
    admit_player_transition(&mut app, &mut same);
    assert_eq!(app.lyrics.delay.steps(), 4);
    assert_eq!(app.lyrics.delay_video_id, owner);

    let mut next = app.update(Msg::Key(key(KeyCode::Char('.'))));
    assert_eq!(
        app.lyrics.delay.steps(),
        4,
        "admission has not happened yet"
    );
    admit_player_transition(&mut app, &mut next);
    assert_eq!(current(&app), "id1");
    assert_eq!(app.lyrics.delay.steps(), 0);
    assert_eq!(app.lyrics.delay_video_id.as_deref(), Some("id1"));

    let mut rejected = synced_app(&[0.0, 5.0], 1.0, 10.0);
    rejected.lyrics.delay = crate::lyrics::LyricDelay::from_steps(3);
    let next = rejected.update(Msg::Key(key(KeyCode::Char('.'))));
    reject_player_transition(
        &mut rejected,
        next,
        crate::util::delivery::DeliveryError::Busy,
    );
    assert_eq!(current(&rejected), "id0");
    assert_eq!(rejected.lyrics.delay.steps(), 3);
}

#[test]
fn lyric_click_mutates_position_only_after_admission_and_bumps_epoch_once() {
    let mut app = synced_app(&[0.0, 5.0], 1.0, 10.0);
    app.playback.paused = true;
    app.lyrics.delay = crate::lyrics::LyricDelay::from_steps(1);
    let before_position = app.playback.time_pos;
    let before_epoch = app.playback.position_epoch;
    let cmds = app.on_mouse_target(MouseTarget::LyricsLine {
        video_id: "id0".into(),
        line_index: 1,
    });
    assert_eq!(seek_position(&cmds), Some(5.1));
    assert_eq!(app.playback.time_pos, before_position);
    assert_eq!(app.playback.position_epoch, before_epoch);

    let mut admitted = cmds;
    admit_player_transition(&mut app, &mut admitted);
    assert_eq!(app.playback.time_pos, Some(5.1));
    assert_eq!(
        app.lyrics.active_index,
        Some(1),
        "an admitted paused seek repairs the stored highlight"
    );
    assert!(app.dirty, "the repaired paused highlight requests a redraw");
    assert_eq!(app.playback.position_epoch, before_epoch + 1);

    let mut rejected = synced_app(&[0.0, 5.0], 1.0, 10.0);
    let epoch = rejected.playback.position_epoch;
    let position = rejected.playback.time_pos;
    let cmds = rejected.on_mouse_target(MouseTarget::LyricsLine {
        video_id: "id0".into(),
        line_index: 1,
    });
    reject_player_transition(
        &mut rejected,
        cmds,
        crate::util::delivery::DeliveryError::Busy,
    );
    assert_eq!(rejected.playback.time_pos, position);
    assert_eq!(rejected.playback.position_epoch, epoch);
}
