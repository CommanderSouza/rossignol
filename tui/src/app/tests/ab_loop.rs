//! A–B loop TUI keybinding, seekbar marker, status-line tag, and track-change reset tests.

use super::*;
use rossignol_core::ab_loop::AbLoopState;

#[test]
fn track_change_clears_active_ab_loop_and_emits_mpv_reset() {
    let mut app = App::new(100);
    app.queue.set(
        vec![
            fsong("vid-a", "Track A", "Artist"),
            fsong("vid-b", "Track B", "Artist"),
        ],
        0,
    );
    app.install_seek_parity_state("vid-a", 20.0, 180.0);

    let mut cmds = app.update(Msg::Key(key(KeyCode::Char('b'))));
    admit_player_transition(&mut app, &mut cmds);
    app.playback.time_pos = Some(60.0);
    let mut cmds = app.update(Msg::Key(key(KeyCode::Char('b'))));
    admit_player_transition(&mut app, &mut cmds);
    assert!(app.ab_loop().is_active());

    let mut next_cmds = app.update(Msg::Key(key(KeyCode::Char('.'))));
    let saw_clear_a = next_cmds.iter().flat_map(Cmd::player_commands).any(|c| {
        matches!(c, PlayerCmd::SetProperty { name, value } if name == "ab-loop-a" && value.as_str() == Some("no"))
    });
    let saw_clear_b = next_cmds.iter().flat_map(Cmd::player_commands).any(|c| {
        matches!(c, PlayerCmd::SetProperty { name, value } if name == "ab-loop-b" && value.as_str() == Some("no"))
    });
    assert!(
        saw_clear_a && saw_clear_b,
        "track transition must reset mpv ab-loop properties"
    );
    admit_player_transition(&mut app, &mut next_cmds);
    assert_eq!(app.ab_loop(), AbLoopState::Off);
}
