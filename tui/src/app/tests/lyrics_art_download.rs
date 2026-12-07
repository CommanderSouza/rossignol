use super::*;

#[test]
fn shift_l_toggles_lyrics_and_fetches_on_open() {
    let mut app = app_playing(3, 0); // playing id0
    let cmds = app.update(Msg::Key(key(KeyCode::Char('L'))));
    assert!(app.lyrics.visible);
    assert!(app.lyrics.loading);
    match cmds.as_slice() {
        [Cmd::Fetch(FetchCmd::Lyrics(request))] => assert_eq!(request.video_id, "id0"),
        _ => panic!("expected a FetchLyrics cmd"),
    }
    // Toggling off issues no fetch.
    let cmds = app.update(Msg::Key(key(KeyCode::Char('L'))));
    assert!(!app.lyrics.visible);
    assert!(cmds.is_empty());
}

#[test]
fn lyrics_result_stored_only_for_current_track() {
    let mut app = app_playing(3, 0); // current id0
    let lines = lyric_lines();
    app.update(Msg::LyricsResult {
        video_id: "id0".to_owned(),
        lines: std::sync::Arc::clone(&lines),
    });
    assert!(
        app.lyrics
            .track
            .as_ref()
            .is_some_and(|l| l.lines.len() == 2)
    );
    assert!(std::sync::Arc::ptr_eq(
        &lines,
        &app.lyrics.track.as_ref().unwrap().lines
    ));
    // A late result for a different track is ignored.
    app.update(Msg::LyricsResult {
        video_id: "stale".to_owned(),
        lines: lyric_lines(),
    });
    assert_eq!(app.lyrics.track.as_ref().unwrap().video_id.as_ref(), "id0");
}

#[test]
fn album_art_off_emits_no_fetch() {
    let mut app = app_playing(3, 0);
    // Opt-in: off by default → advancing a track issues no artwork fetch.
    let mut cmds = app.update(Msg::Key(key(KeyCode::Char('.'))));
    admit_player_transition(&mut app, &mut cmds);
    assert!(!cmds.iter().any(|c| matches!(c, Cmd::FetchArtwork { .. })));
    assert!(!app.art.loading);
}

#[test]
fn d_starts_download_of_current_track() {
    let mut app = app_playing(3, 0); // playing id0
    let cmds = app.update(Msg::Key(key(KeyCode::Char('d'))));
    match cmds.as_slice() {
        [Cmd::Download(DownloadCmd::Start(song))] => assert_eq!(song.video_id, "id0"),
        _ => panic!("expected a Download cmd"),
    }
    assert_eq!(
        app.downloads.active.get("id0"),
        Some(&DownloadState::Running(0))
    );
}

#[test]
fn d_ignores_local_tracks() {
    let mut app = App::new(100);
    app.queue.set(
        vec![Song::local_file(PathBuf::from("/tmp/local-track.m4a"))],
        0,
    );
    let cmds = app.update(Msg::Key(key(KeyCode::Char('d'))));
    assert!(cmds.is_empty());
    assert!(app.status.text.contains("Already local"));
}

#[test]
fn download_progress_and_done_update_state() {
    let mut app = app_playing(1, 0);
    app.update(Msg::Download(DownloadMsg::Progress {
        video_id: "id0".to_owned(),
        percent: 42.6,
    }));
    assert_eq!(
        app.downloads.active.get("id0"),
        Some(&DownloadState::Running(43))
    );
    app.update(Msg::Download(DownloadMsg::Done {
        video_id: "id0".to_owned(),
        path: "/tmp/x.m4a".to_owned(),
    }));
    assert_eq!(app.downloads.active.get("id0"), Some(&DownloadState::Done));
    assert!(app.status.text.contains("/tmp/x.m4a"));
    assert_eq!(app.library_ui.downloaded.len(), 1);
    assert_eq!(app.library_ui.downloaded[0].playback_target(), "/tmp/x.m4a");
}

#[test]
fn download_error_marks_failed() {
    let mut app = app_playing(1, 0);
    app.update(Msg::Download(DownloadMsg::Error {
        video_id: "id0".to_owned(),
        error: "boom".to_owned(),
    }));
    assert_eq!(
        app.downloads.active.get("id0"),
        Some(&DownloadState::Failed)
    );
    assert!(app.status.text.contains("boom"));
}

#[test]
fn first_load_with_cookies_resolves_once_without_a_next_track() {
    let mut app = App::new(100);
    app.heal.cookie_check_pending = true;
    app.queue.set(songs(1), 0);
    let song = app.queue.current().cloned();
    let mut cmds = app.load_song(song.clone());
    admit_player_transition(&mut app, &mut cmds);
    assert!(
        resolve_cmd(&cmds, "id0").is_some(),
        "yt-dlp reports rejected cookies only while resolving"
    );
    let mut cmds = app.load_song(song);
    admit_player_transition(&mut app, &mut cmds);
    assert!(resolve_cmd(&cmds, "id0").is_none(), "once per session");
}

#[test]
fn skip_uses_prefetched_url_when_available() {
    let mut app = app_playing(3, 0); // playing id0, prefetch requested for id1
    app.update(StreamingMsg::Resolved {
        video_id: "id1".to_owned(),
        stream_url: "https://cdn.example/stream-id1".to_owned(),
        self_heal: false,
    });
    // Skip: id1 should load via the prefetched direct URL, not its watch URL.
    let mut cmds = app.update(Msg::Key(key(KeyCode::Char('.'))));
    admit_player_transition(&mut app, &mut cmds);
    let url = load_url(&cmds).expect("a Load cmd");
    assert_eq!(url, "https://cdn.example/stream-id1");
    // And it should now prefetch id2.
    assert!(resolve_cmd(&cmds, "id2").is_some());
}

#[test]
fn skip_drops_stale_prefetched_url_and_falls_back() {
    let mut app = app_playing(3, 0);
    app.prefetch
        .resolved
        .insert_expired("id1".to_owned(), "https://cdn.example/stale-id1".to_owned());

    let cmds = app.update(Msg::Key(key(KeyCode::Char('.'))));

    assert_loads_video(&cmds, "id1");
    assert!(!app.prefetch.resolved.contains_fresh("id1"));
}

#[test]
fn skip_without_prefetch_falls_back_to_watch_url() {
    let mut app = app_playing(3, 0);
    let cmds = app.update(Msg::Key(key(KeyCode::Char('.')))); // no Resolved arrived
    assert_loads_video(&cmds, "id1");
}
