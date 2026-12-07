use super::*;

fn player_batch(cmds: &[Cmd]) -> Vec<&PlayerCmd> {
    cmds.iter().flat_map(Cmd::player_commands).collect()
}

#[test]
fn next_preparation_leaves_all_transition_state_unchanged() {
    let mut app = app_playing(3, 0);
    app.art.video_id = Some("art-id0".to_owned());
    app.lyrics.track = Some(TrackLyrics {
        video_id: "id0".into(),
        lines: Vec::new().into(),
    });
    let cursor = app.queue.cursor_pos();
    let history: Vec<_> = app
        .library
        .history
        .iter()
        .map(|song| song.video_id.clone())
        .collect();
    let signal_count = app.signals.play_count("id0");
    let session_events = app.streaming.session_events.len();
    let epoch = app.playback.position_epoch;
    let loaded = app.prefetch.loaded_video_id.clone();
    let session_plays = app.session.plays;
    let art = app.art.video_id.clone();
    let lyrics = app
        .lyrics
        .track
        .as_ref()
        .map(|track| track.video_id.clone());

    let cmds = app.on_player_action(Action::NextTrack);

    assert_loads_video(&cmds, "id1");
    assert_eq!(app.queue.cursor_pos(), cursor);
    assert_eq!(current(&app), "id0");
    assert_eq!(
        app.library
            .history
            .iter()
            .map(|song| song.video_id.clone())
            .collect::<Vec<_>>(),
        history
    );
    assert_eq!(app.signals.play_count("id0"), signal_count);
    assert_eq!(app.streaming.session_events.len(), session_events);
    assert_eq!(app.playback.position_epoch, epoch);
    assert_eq!(app.prefetch.loaded_video_id, loaded);
    assert_eq!(app.session.plays, session_plays);
    assert_eq!(app.art.video_id, art);
    assert_eq!(
        app.lyrics
            .track
            .as_ref()
            .map(|track| track.video_id.clone()),
        lyrics
    );
    assert!(
        !cmds.iter().any(|cmd| matches!(cmd, Cmd::Persist(_))),
        "persistence is a post-admission effect"
    );
}

#[test]
fn accepted_next_commits_state_and_effects_exactly_once() {
    let mut app = app_playing(3, 0);
    let epoch = app.playback.position_epoch;
    let history_len = app.library.history.len();
    let signal_count = app.signals.play_count("id0");
    let session_events = app.streaming.session_events.len();
    let session_plays = app.session.plays;
    let mut cmds = app.on_player_action(Action::NextTrack);

    let follow_ups = app.admit_player_intents_with_followups_for_test(&cmds);
    cmds.extend(follow_ups);

    assert_eq!(current(&app), "id1");
    assert_eq!(app.prefetch.loaded_video_id.as_deref(), Some("id1"));
    assert_eq!(app.playback.position_epoch, epoch + 1);
    assert_eq!(app.signals.play_count("id0"), signal_count + 1);
    assert_eq!(app.streaming.session_events.len(), session_events + 1);
    assert_eq!(app.session.plays, session_plays + 1);
    assert_eq!(app.library.history.len(), history_len + 1);
    assert_eq!(
        app.library
            .history
            .iter()
            .filter(|song| song.video_id == "id1")
            .count(),
        1
    );
    assert_eq!(
        player_batch(&cmds)
            .iter()
            .filter(|command| matches!(command, PlayerCmd::Load(_)))
            .count(),
        1
    );
    assert_eq!(
        cmds.iter()
            .filter(|cmd| matches!(cmd, Cmd::Persist(PersistCmd::Library)))
            .count(),
        1
    );
    assert_eq!(
        cmds.iter()
            .filter(|cmd| matches!(cmd, Cmd::Persist(PersistCmd::Signals)))
            .count(),
        1
    );
}

#[test]
fn repeat_one_eof_reloads_once_and_bumps_epoch_once() {
    let mut app = app_playing(2, 0);
    app.queue.repeat = crate::queue::Repeat::One;
    let epoch = app.playback.position_epoch;
    let mut cmds = app.update(PlayerMsg::Eof);

    assert_eq!(current(&app), "id0");
    assert_eq!(app.playback.position_epoch, epoch);
    assert_eq!(load_watch_video_id(&cmds).as_deref(), Some("id0"));
    admit_player_transition(&mut app, &mut cmds);
    assert_eq!(current(&app), "id0");
    assert_eq!(app.playback.position_epoch, epoch + 1);
    assert_eq!(
        player_batch(&cmds)
            .iter()
            .filter(|command| matches!(command, PlayerCmd::Load(_)))
            .count(),
        1
    );
}

#[test]
fn repeat_all_eof_wraps_only_after_admission() {
    let mut app = app_playing(2, 1);
    app.queue.repeat = crate::queue::Repeat::All;
    let epoch = app.playback.position_epoch;
    let mut cmds = app.update(PlayerMsg::Eof);

    assert_eq!(current(&app), "id1");
    assert_loads_video(&cmds, "id0");
    admit_player_transition(&mut app, &mut cmds);
    assert_eq!(current(&app), "id0");
    assert_eq!(app.playback.position_epoch, epoch + 1);
}

#[test]
fn repeat_off_queue_end_admits_stop_without_a_fake_load() {
    let mut app = app_playing(2, 1);
    let epoch = app.playback.position_epoch;
    let cmds = app.on_player_action(Action::NextTrack);

    assert_no_load(&cmds);
    assert!(has_stop(&cmds));
    assert_eq!(app.playback.position_epoch, epoch);
    assert_eq!(app.prefetch.loaded_video_id.as_deref(), Some("id1"));
    let follow_ups = app.admit_player_intents_with_followups_for_test(&cmds);
    assert!(
        follow_ups
            .iter()
            .all(|cmd| cmd.player_commands().next().is_none())
    );
    assert_eq!(app.playback.position_epoch, epoch + 1);
    assert!(app.prefetch.loaded_video_id.is_none());
    assert_eq!(current(&app), "id1", "queue cursor stays at its final item");
}
