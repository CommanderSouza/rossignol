use super::*;

#[test]
fn eof_auto_advances_to_next_track() {
    let mut app = app_playing(3, 0);
    let mut cmds = app.update(PlayerMsg::Eof);
    admit_player_transition(&mut app, &mut cmds);
    assert_loads_video(&cmds, "id1");
    assert_eq!(current(&app), "id1");
}

#[test]
fn eof_at_end_with_repeat_off_stops() {
    let mut app = app_playing(2, 1); // already on the last track
    let mut cmds = app.update(PlayerMsg::Eof);
    admit_player_transition(&mut app, &mut cmds);
    // Playback closes (no load/advance), though the finished track is still recorded and its
    // queue metadata remains selected for the idle projection.
    assert_no_load(&cmds);
    assert!(cmds.iter().any(|cmd| matches!(
        cmd,
        Cmd::PlayerControl(PlayerControl::Intent(intent))
            if intent.commands.iter().any(|command| matches!(command, PlayerCmd::Stop))
    )));
    assert!(
        cmds.iter()
            .any(|c| matches!(c, Cmd::Persist(PersistCmd::Signals)))
    );
    assert_eq!(current(&app), "id1");
}

#[test]
fn eof_with_repeat_one_replays_same_track() {
    let mut app = app_playing(3, 0);
    app.queue.repeat = crate::queue::Repeat::One;
    let mut cmds = app.update(PlayerMsg::Eof);
    admit_player_transition(&mut app, &mut cmds);
    assert_loads_video(&cmds, "id0");
    assert_eq!(current(&app), "id0");
}

#[test]
fn player_error_auto_skips_to_next_track() {
    let mut app = app_playing(3, 0);
    let mut cmds = app.update(PlayerMsg::Error("boom".to_owned()));
    admit_player_transition(&mut app, &mut cmds);
    // The unplayable track is skipped: cursor + title move to the next track.
    assert_loads_video(&cmds, "id1");
    assert_eq!(current(&app), "id1");
    assert!(app.status.text.contains("skipped") || app.status.text.contains("unavailable"));
}

#[test]
fn prefetched_stream_error_retries_same_track_via_watch_url_once() {
    let mut app = app_playing(3, 0);
    app.prefetch.resolved.insert(
        "id0".to_owned(),
        "https://cdn.example/stale-id0.m4a".to_owned(),
    );
    app.prefetch.last_load_prefetched = true;

    let mut cmds = app.update(PlayerMsg::Error(
        "mpv could not play this track (HTTP error 403 Forbidden)".to_owned(),
    ));
    admit_player_transition(&mut app, &mut cmds);
    assert_loads_video(&cmds, "id0");
    assert_eq!(current(&app), "id0", "first failure retries the same track");
    assert!(!app.prefetch.resolved.contains_fresh("id0"));
    assert!(app.prefetch.watch_retry_attempted.contains("id0"));
    assert!(!app.prefetch.last_load_prefetched);
    assert_eq!(
        app.consecutive_play_errors, 0,
        "prefetched URL retry is not a playback strike"
    );

    let mut cmds = app.update(PlayerMsg::Error(
        "mpv could not play this track (HTTP error 403 Forbidden)".to_owned(),
    ));
    admit_player_transition(&mut app, &mut cmds);
    assert_loads_video(&cmds, "id1");
    assert_eq!(
        current(&app),
        "id1",
        "second failure uses the existing skip path"
    );
    assert_eq!(app.consecutive_play_errors, 1);
}

#[test]
fn player_error_stops_after_repeated_failures() {
    let mut app = app_playing(6, 0);
    // First MAX failures auto-skip...
    let expected_skips = ["id1", "id2", "id3"];
    assert_eq!(
        MAX_CONSECUTIVE_PLAY_ERRORS as usize,
        expected_skips.len(),
        "update expected skip sequence when the breaker budget changes"
    );
    for expected in expected_skips {
        let mut cmds = app.update(PlayerMsg::Error("boom".to_owned()));
        admit_player_transition(&mut app, &mut cmds);
        assert_loads_video(&cmds, expected);
    }
    // ...the next one gives up instead of skip-storming the whole queue.
    let cmds = app.update(PlayerMsg::Error("boom".to_owned()));
    assert_no_load(&cmds);
    assert!(app.status.text.contains("stopped") || app.status.text.contains("failed"));
}

#[test]
fn successful_playback_resets_the_error_streak() {
    let mut app = app_playing(5, 0);
    let mut cmds = app.update(PlayerMsg::Error("boom".to_owned())); // skip to id1 (streak = 1)
    admit_player_transition(&mut app, &mut cmds);
    assert_eq!(current(&app), "id1");
    app.update(PlayerMsg::TimePos(3.0)); // id1 actually plays → streak cleared
    // A later failure starts a fresh streak, so it skips again rather than giving up.
    let mut cmds = app.update(PlayerMsg::Error("boom".to_owned()));
    admit_player_transition(&mut app, &mut cmds);
    assert_loads_video(&cmds, "id2");
    assert_eq!(current(&app), "id2");
}

/// Start a direct-URL load retry of the current track: a watch-URL load that mpv reports only
/// as `loading failed` re-resolves through the resolver.
fn start_load_retry(app: &mut App) -> Vec<Cmd> {
    app.prefetch.last_load_prefetched = false;
    app.update(PlayerMsg::Error(
        crate::player::recovery::GENERIC_LOADING_FAILURE.to_owned(),
    ))
}

#[test]
fn generic_watch_url_load_failure_retries_once_through_the_resolver() {
    let mut app = app_playing(3, 0);
    app.prefetch.last_load_prefetched = false;
    let generic = crate::player::recovery::GENERIC_LOADING_FAILURE;

    let cmds = app.update(PlayerMsg::Error(generic.to_owned()));
    assert!(
        cmds.iter().any(|cmd| matches!(
            cmd,
            Cmd::ResolveForSelfHeal { video_id, .. } if video_id == "id0"
        )),
        "a failed watch-URL load re-resolves through the resolver"
    );
    assert_no_load(&cmds);
    assert_eq!(current(&app), "id0", "cursor stays on the failed track");
    assert_eq!(app.heal.pending_video_id.as_deref(), Some("id0"));

    let mut cmds = app.update(StreamingMsg::Resolved {
        video_id: "id0".to_owned(),
        stream_url: "https://cdn.example/id0".to_owned(),
        self_heal: true,
    });
    assert_eq!(load_url(&cmds), Some("https://cdn.example/id0"));
    admit_player_transition(&mut app, &mut cmds);
    assert_eq!(app.heal.pending_video_id, None);
    assert_eq!(current(&app), "id0");

    // The direct URL failing too takes the existing prefetched-URL fallback to the watch URL.
    let mut cmds = app.update(PlayerMsg::Error(generic.to_owned()));
    assert!(!has_load_retry(&cmds));
    admit_player_transition(&mut app, &mut cmds);
    assert_loads_video(&cmds, "id0");
    assert!(!app.prefetch.last_load_prefetched);

    // A second watch-URL failure is the end of this track's extra chances: skip.
    let mut cmds = app.update(PlayerMsg::Error(generic.to_owned()));
    assert!(
        !has_load_retry(&cmds),
        "the direct-URL retry is spent; no second resolver round"
    );
    admit_player_transition(&mut app, &mut cmds);
    assert_loads_video(&cmds, "id1");
    assert_eq!(current(&app), "id1");
}

fn has_load_retry(cmds: &[Cmd]) -> bool {
    cmds.iter()
        .any(|cmd| matches!(cmd, Cmd::ResolveForSelfHeal { .. }))
}

#[test]
fn load_retry_resolves_and_reloads_the_same_track() {
    let mut app = app_playing(3, 0);
    // The failed load re-resolves through the resolver.
    let cmds = start_load_retry(&mut app);
    assert_eq!(resolve_cmd_id(&cmds), Some("id0"));
    assert!(
        cmds.iter().any(|cmd| matches!(
            cmd,
            Cmd::ResolveForSelfHeal { video_id, .. } if video_id == "id0"
        )),
        "the post-update request must force a new resolver invocation"
    );
    assert_no_load(&cmds);
    // A result from an ordinary prefetch that started before the update is not allowed
    // to consume the self-heal latch, even though its semantic key is identical.
    let stale_cmds = app.update(StreamingMsg::Resolved {
        video_id: "id0".to_owned(),
        stream_url: "https://cdn.example/pre-update-id0".to_owned(),
        self_heal: false,
    });
    assert_no_load(&stale_cmds);
    assert_eq!(app.heal.pending_video_id.as_deref(), Some("id0"));
    // The fresh binary's direct CDN URL arrives → the SAME track reloads from it.
    let epoch = app.playback.position_epoch;
    let mut cmds = app.update(StreamingMsg::Resolved {
        video_id: "id0".to_owned(),
        stream_url: "https://cdn.example/id0".to_owned(),
        self_heal: true,
    });
    assert_eq!(load_url(&cmds), Some("https://cdn.example/id0"));
    assert_eq!(app.heal.pending_video_id.as_deref(), Some("id0"));
    assert_eq!(current(&app), "id0");
    assert_eq!(app.playback.position_epoch, epoch);
    admit_player_transition(&mut app, &mut cmds);
    assert_eq!(app.heal.pending_video_id, None);
    assert_eq!(app.playback.position_epoch, epoch.wrapping_add(1));
}

#[test]
fn load_retry_resolve_failure_falls_back_to_skip() {
    let mut app = app_playing(3, 0);
    start_load_retry(&mut app);
    // The resolver can't resolve it either (region lock, deleted video…).
    let mut cmds = app.update(Msg::ResolveFailed {
        video_id: "id0".to_owned(),
    });
    admit_player_transition(&mut app, &mut cmds);
    assert_loads_video(&cmds, "id1");
    assert_eq!(current(&app), "id1");
}

#[test]
fn http_403_error_skips_to_the_next_track() {
    let mut app = app_playing(3, 0);
    let cmds = app.update(PlayerMsg::Error(
        "mpv could not play this track (HTTP error 403 Forbidden)".to_owned(),
    ));
    assert_loads_video(&cmds, "id1");
}

#[test]
fn rejected_youtube_cookies_raise_an_error_status() {
    let mut app = app_playing(1, 0);
    app.update(StreamingMsg::CookiesRejected);
    assert_eq!(app.status.kind, StatusKind::Error);
    assert!(app.status.text.contains("cookies have expired"));
}

#[test]
fn failed_load_retries_stop_at_the_skip_breaker() {
    let failures = MAX_CONSECUTIVE_PLAY_ERRORS as usize + 1;
    let mut app = app_playing(failures + 2, 0);
    for attempt in 1..=failures {
        let video_id = app.queue.current().unwrap().video_id.clone();
        app.prefetch.last_load_prefetched = false;
        app.update(PlayerMsg::Error(
            crate::player::recovery::GENERIC_LOADING_FAILURE.to_owned(),
        ));
        assert_eq!(
            app.heal.pending_video_id.as_deref(),
            Some(video_id.as_str())
        );
        let mut cmds = app.update(Msg::ResolveFailed { video_id });
        if attempt < failures {
            admit_player_transition(&mut app, &mut cmds);
            assert_loads_video(&cmds, &format!("id{attempt}"));
        } else {
            assert_no_load(&cmds);
            assert_eq!(
                app.queue.current().unwrap().video_id,
                format!("id{}", attempt - 1)
            );
            assert!(app.status.text.contains("Several tracks failed"));
        }
    }
}
