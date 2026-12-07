use super::*;

fn player_batch(cmds: &[Cmd]) -> Vec<&PlayerCmd> {
    cmds.iter().flat_map(Cmd::player_commands).collect()
}

fn is_pause(command: &PlayerCmd, paused: bool) -> bool {
    matches!(
        command,
        PlayerCmd::SetProperty { name, value }
            if name == "pause" && *value == serde_json::Value::Bool(paused)
    )
}

fn assert_load_then_unpause(cmds: &[Cmd]) {
    let batch = player_batch(cmds);
    let load_at = batch
        .iter()
        .position(|command| matches!(command, PlayerCmd::Load(_)))
        .expect("Load");
    let unpause_at = batch
        .iter()
        .position(|command| is_pause(command, false))
        .expect("pause=false after Load");
    assert!(
        unpause_at > load_at,
        "unpause must follow Load (load_at={load_at}, unpause_at={unpause_at})"
    );
    if let Some(af_at) = batch
        .iter()
        .position(|command| matches!(command, PlayerCmd::SetAudioFilter(_)))
    {
        assert!(
            unpause_at > af_at,
            "unpause must follow AF (af_at={af_at}, unpause_at={unpause_at})"
        );
    }
}

fn take_player_intent(cmds: Vec<Cmd>) -> PlayerIntent {
    cmds.into_iter()
        .find_map(|cmd| match cmd {
            Cmd::PlayerControl(PlayerControl::Intent(intent)) => Some(*intent),
            _ => None,
        })
        .expect("track transition intent")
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
fn admitted_next_uses_the_exact_prefetched_url_selected_during_prepare() {
    let mut app = app_playing(3, 0);
    let direct = "https://cdn.example/id1.m4a";
    app.prefetch
        .resolved
        .insert("id1".to_owned(), direct.to_owned());

    let mut cmds = app.on_player_action(Action::NextTrack);

    assert_eq!(load_url(&cmds), Some(direct));
    assert_eq!(current(&app), "id0", "prefetch selection is still pure");
    assert_eq!(app.prefetch.loaded_video_id.as_deref(), Some("id0"));
    admit_player_transition(&mut app, &mut cmds);
    assert_eq!(current(&app), "id1");
    assert_eq!(app.prefetch.loaded_video_id.as_deref(), Some("id1"));
    assert!(app.prefetch.last_load_prefetched);
}

#[test]
fn stream_load_arm_unpauses_after_load() {
    let mut app = app_playing(3, 0);
    app.playback.paused = true;
    let cmds = app.on_player_action(Action::NextTrack);
    assert_loads_video(&cmds, "id1");
    assert_load_then_unpause(&cmds);
}

#[test]
fn local_load_arm_unpauses_after_load() {
    let (mut app, paths) = local_pair_playing();
    app.playback.paused = true;
    let cmds = app.on_player_action(Action::NextTrack);
    assert!(load_url(&cmds).is_some());
    assert_load_then_unpause(&cmds);
    for path in paths {
        let _ = std::fs::remove_file(path);
    }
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

#[test]
fn cold_toggle_pause_and_startup_autoplay_wait_for_load_admission() {
    use crate::util::delivery::{DeliveryError, DeliveryReceipt};

    let mut cold = App::new(100);
    cold.queue.set(songs(1), 0);
    cold.playback.paused = true;
    let cold_epoch = cold.playback.position_epoch;
    let cmds = cold.on_player_action(Action::TogglePause);
    assert_loads_video(&cmds, "id0");
    assert!(cold.playback.paused);
    assert!(cold.prefetch.loaded_video_id.is_none());
    assert_eq!(cold.playback.position_epoch, cold_epoch);
    let effects = crate::runtime::player_delivery::settle_player_intent(
        &mut cold,
        take_player_intent(cmds),
        Err(DeliveryError::Busy),
    );
    assert!(effects.is_empty());
    assert!(cold.playback.paused);
    assert!(cold.prefetch.loaded_video_id.is_none());
    assert_eq!(cold.playback.position_epoch, cold_epoch);

    let mut startup = App::new(100);
    startup.queue.set(songs(1), 0);
    startup.playback.paused = true;
    startup.config.autoplay_on_start = Some(true);
    let startup_epoch = startup.playback.position_epoch;
    let cmds = startup.update(Msg::Autoplay);
    assert_loads_video(&cmds, "id0");
    assert!(startup.playback.paused);
    assert!(startup.prefetch.loaded_video_id.is_none());
    assert_eq!(startup.playback.position_epoch, startup_epoch);
    let effects = crate::runtime::player_delivery::settle_player_intent(
        &mut startup,
        take_player_intent(cmds),
        Ok(DeliveryReceipt::Deferred),
    );
    assert!(!startup.playback.paused);
    assert_eq!(startup.prefetch.loaded_video_id.as_deref(), Some("id0"));
    assert_eq!(startup.playback.position_epoch, startup_epoch + 1);
    assert_eq!(
        effects
            .iter()
            .filter(|cmd| matches!(cmd, Cmd::Persist(PersistCmd::Library)))
            .count(),
        1
    );
}

fn local_pair_playing() -> (App, Vec<std::path::PathBuf>) {
    let paths = vec![temp_audio_file("xfade-a"), temp_audio_file("xfade-b")];
    let songs = paths
        .iter()
        .enumerate()
        .map(|(i, path)| bare_local(&path.to_string_lossy(), &format!("local {i}")))
        .collect();
    let mut app = App::new(100);
    app.queue.set(songs, 0);
    app.mode = Mode::Player;
    let mut cmds = app.load_song(app.queue.current().cloned());
    admit_player_transition(&mut app, &mut cmds);
    app.playback.duration = Some(240.0);
    (app, paths)
}
