use super::*;

pub(super) fn local_song(stem: &str) -> Song {
    Song::local_file(PathBuf::from(format!("/tmp/{stem}.m4a")))
}

pub(super) fn local_deck_track(
    path: &str,
    title: &str,
    artist: &[&str],
    album: Option<&str>,
    album_artist: Option<&str>,
    genre: &[&str],
    modified_at: i64,
) -> crate::local::LocalTrack {
    let mut track = crate::local::LocalTrack::untagged(
        PathBuf::from(path),
        path.len() as u64 + 100,
        modified_at,
    );
    track.title = title.to_owned();
    track.artist = artist.iter().map(|value| (*value).to_owned()).collect();
    track.album = album.map(str::to_owned);
    track.album_artist = album_artist.map(str::to_owned);
    track.genre = genre.iter().map(|value| (*value).to_owned()).collect();
    track.duration_ms = Some(60_000);
    track
}

pub(super) fn enter_local_deck(app: &mut App) -> Vec<Cmd> {
    app.local_dedicated_mode = true;
    app.mode = Mode::Library;
    app.local_mode.ui.section = LocalSection::Tracks;
    Vec::new()
}

pub(super) fn app_with_local_deck_index(tracks: Vec<crate::local::LocalTrack>) -> App {
    let mut app = App::new(100);
    app.mode = Mode::Library;
    enter_local_deck(&mut app);
    let mut index = crate::local::LocalIndex::default();
    index.set_tracks(tracks);
    app.update(Msg::Local(LocalMsg::ScanFinished {
        index_path: None,
        result: crate::local::LocalScanResult {
            summary: crate::local::LocalScanSummary {
                indexed: index.tracks().len(),
                added: index.tracks().len(),
                ..crate::local::LocalScanSummary::default()
            },
            index,
            errors: Vec::new(),
        },
    }));
    app
}

#[test]
fn local_deck_keyboard_toggle_uses_user_rebound_key() {
    let mut app = App::new(100);
    app.mode = Mode::Library;
    app.keymap
        .rebind(
            KeyContext::Library,
            Action::ToggleLocalMode,
            crate::keymap::parse_chord("f8").unwrap(),
        )
        .unwrap();

    app.update(Msg::Key(key(KeyCode::F(8))));

    assert!(app.local_dedicated_mode);
}

#[test]
fn local_deck_enter_loads_index_then_scans_download_root_when_empty() {
    let mut app = App::new(100);
    let root = PathBuf::from("/tmp/rossignol-local-deck-test-root");
    app.config.download_dir = Some(root.clone());

    let enter = app.open_music_source(MusicSource::Local);

    assert!(app.local_dedicated_mode);
    assert!(app.local_mode.index.loading);
    assert!(
        enter
            .iter()
            .any(|cmd| matches!(cmd, Cmd::Local(LocalCmd::LoadIndex { .. })))
    );

    let scan = app.update(Msg::Local(LocalMsg::IndexLoaded {
        index_path: None,
        index: crate::local::LocalIndex::default(),
        warnings: Vec::new(),
    }));

    assert!(app.local_mode.index.scanning);
    let Some(Cmd::Local(LocalCmd::ScanRoots {
        roots, previous, ..
    })) = scan
        .iter()
        .find(|cmd| matches!(cmd, Cmd::Local(LocalCmd::ScanRoots { .. })))
    else {
        panic!("expected Local Deck scan command after empty index load");
    };
    // With no configured roots the default music folder is scanned too, when it exists.
    let mut expected = Vec::new();
    let music = crate::config::default_music_dir();
    if music.is_dir() {
        expected.push(crate::local::LocalScanRoot {
            path: music,
            recursive: true,
            max_depth: None,
        });
    }
    expected.push(crate::local::LocalScanRoot::download(root));
    assert_eq!(roots, &expected);
    assert!(previous.is_empty());
}

#[test]
fn local_deck_scan_result_replaces_seed_rows_and_activates_index_track() {
    let mut app = App::new(100);
    app.mode = Mode::Library;
    app.library_ui.downloaded = vec![Song::local_file(PathBuf::from("/tmp/Seed.m4a"))];
    enter_local_deck(&mut app);

    let mut track = crate::local::LocalTrack::untagged(PathBuf::from("/tmp/Indexed.flac"), 7, 8);
    track.title = "Indexed Title".to_owned();
    track.artist = vec!["Indexed Artist".to_owned()];
    track.duration_ms = Some(61_000);
    let mut index = crate::local::LocalIndex::default();
    index.set_tracks(vec![track]);
    app.update(Msg::Local(LocalMsg::ScanFinished {
        index_path: None,
        result: crate::local::LocalScanResult {
            index,
            summary: crate::local::LocalScanSummary {
                indexed: 1,
                added: 1,
                ..crate::local::LocalScanSummary::default()
            },
            errors: Vec::new(),
        },
    }));

    assert_eq!(app.local_rows_len(), 1);
    assert_eq!(app.local_mode.ui.section, LocalSection::Tracks);

    let mut cmds = double_click_target(&mut app, MouseTarget::LocalRow(0));

    assert!(!cmds.is_empty());
    admit_player_transition(&mut app, &mut cmds);
    assert_eq!(
        app.queue.current().map(|s| s.title.as_str()),
        Some("Indexed Title")
    );
    assert_eq!(
        app.queue.current().map(|s| s.artist.as_str()),
        Some("Indexed Artist")
    );
}

#[test]
fn local_deck_r_key_requests_incremental_rescan() {
    let mut app = App::new(100);
    enter_local_deck(&mut app);
    app.local_mode.index.loading = false;
    app.local_mode.index.loaded = true;
    let track = crate::local::LocalTrack::untagged(PathBuf::from("/tmp/Indexed.flac"), 7, 8);
    let mut index = crate::local::LocalIndex::default();
    index.set_tracks(vec![track]);
    app.local_mode.index.index = index;

    let cmds = app.update(Msg::Key(key(KeyCode::Char('r'))));

    assert!(app.local_mode.index.scanning);
    let Some(Cmd::Local(LocalCmd::ScanRoots { previous, .. })) = cmds
        .iter()
        .find(|cmd| matches!(cmd, Cmd::Local(LocalCmd::ScanRoots { .. })))
    else {
        panic!("expected Local Deck rescan command");
    };
    assert_eq!(previous.tracks().len(), 1);
}

#[test]
fn local_deck_slash_filters_index_tracks_and_activation_uses_visible_row() {
    let mut app = App::new(100);
    enter_local_deck(&mut app);
    let mut alpha = crate::local::LocalTrack::untagged(PathBuf::from("/tmp/Alpha.flac"), 7, 8);
    alpha.title = "Alpha".to_owned();
    let mut beta = crate::local::LocalTrack::untagged(PathBuf::from("/tmp/Beta.flac"), 9, 10);
    beta.title = "Beta".to_owned();
    beta.artist = vec!["Filtered Artist".to_owned()];
    let mut index = crate::local::LocalIndex::default();
    index.set_tracks(vec![alpha, beta]);
    app.update(Msg::Local(LocalMsg::ScanFinished {
        index_path: None,
        result: crate::local::LocalScanResult {
            index,
            summary: crate::local::LocalScanSummary {
                indexed: 2,
                added: 2,
                ..crate::local::LocalScanSummary::default()
            },
            errors: Vec::new(),
        },
    }));

    app.update(Msg::Key(key(KeyCode::Char('/'))));
    assert!(app.local_mode.ui.filter_editing);
    for ch in "filtered".chars() {
        app.update(Msg::Key(key(KeyCode::Char(ch))));
    }

    assert_eq!(app.local_rows_len(), 1);
    let mut cmds = double_click_target(&mut app, MouseTarget::LocalRow(0));

    assert!(!cmds.is_empty());
    admit_player_transition(&mut app, &mut cmds);
    assert_eq!(app.queue.current().map(|s| s.title.as_str()), Some("Beta"));
}

#[test]
fn local_deck_album_rows_drill_down_to_tracks_and_play() {
    let mut first = local_deck_track(
        "/tmp/music/Daft Punk/Discovery/01 One More Time.flac",
        "One More Time",
        &["Daft Punk"],
        Some("Discovery"),
        Some("Daft Punk"),
        &["House"],
        10,
    );
    first.track_no = Some(1);
    let mut second = local_deck_track(
        "/tmp/music/Daft Punk/Discovery/02 Aerodynamic.flac",
        "Aerodynamic",
        &["Daft Punk"],
        Some("Discovery"),
        Some("Daft Punk"),
        &["House"],
        11,
    );
    second.track_no = Some(2);
    let mut app = app_with_local_deck_index(vec![second, first]);

    app.update(Msg::Key(key(KeyCode::Char('2'))));
    assert_eq!(app.local_mode.ui.section, LocalSection::Albums);
    assert_eq!(app.local_rows_len(), 1);
    assert!(
        app.local_row_text(&app.local_visible_rows()[0])
            .contains("Discovery")
    );

    let open = double_click_target(&mut app, MouseTarget::LocalRow(0));
    assert!(open.is_empty());
    assert_eq!(app.local_mode.ui.drill.len(), 1);
    assert_eq!(app.local_rows_len(), 2);

    let mut play = double_click_target(&mut app, MouseTarget::LocalRow(0));
    assert!(!play.is_empty());
    admit_player_transition(&mut app, &mut play);
    assert_eq!(
        app.queue.current().map(|song| song.title.as_str()),
        Some("One More Time")
    );
}

#[test]
fn local_deck_a_enqueues_selected_track_without_interrupting_current() {
    let mut app = app_with_local_deck_index(vec![local_deck_track(
        "/tmp/music/local-alpha.flac",
        "Local Alpha",
        &["Local Artist"],
        None,
        None,
        &[],
        10,
    )]);
    app.queue.set(songs(1), 0);
    let mut load = app.load_song(app.queue.current().cloned());
    admit_player_transition(&mut app, &mut load);
    app.mode = Mode::Library;

    let cmds = app.update(Msg::Key(key(KeyCode::Char('a'))));

    assert!(load_url(&cmds).is_none());
    assert_eq!(current(&app), "id0");
    assert_eq!(app.queue.len(), 2);
    let ordered: Vec<_> = app
        .queue
        .ordered()
        .iter()
        .map(|s| s.title.as_str())
        .collect();
    assert_eq!(ordered, vec!["t0", "Local Alpha"]);
}

#[test]
fn local_deck_shift_a_enqueues_visible_filtered_rows() {
    let mut app = app_with_local_deck_index(vec![
        local_deck_track(
            "/tmp/music/a-alpha.flac",
            "Alpha",
            &["A"],
            None,
            None,
            &[],
            10,
        ),
        local_deck_track(
            "/tmp/music/b-beta.flac",
            "Beta",
            &["Filtered Artist"],
            None,
            None,
            &[],
            11,
        ),
    ]);
    app.local_mode.ui.filter_query = "filtered".to_owned();

    let mut cmds = app.update(Msg::Key(key(KeyCode::Char('A'))));

    admit_player_transition(&mut app, &mut cmds);
    assert_eq!(app.queue.len(), 1);
    assert_eq!(app.queue.current().map(|s| s.title.as_str()), Some("Beta"));
    assert!(
        load_url(&cmds)
            .expect("filtered local load")
            .contains("b-beta")
    );
}

#[test]
fn local_deck_s_shuffles_current_view_from_selected_row() {
    let mut app = app_with_local_deck_index(vec![
        local_deck_track(
            "/tmp/music/a-alpha.flac",
            "Alpha",
            &["A"],
            None,
            None,
            &[],
            10,
        ),
        local_deck_track(
            "/tmp/music/b-beta.flac",
            "Beta",
            &["B"],
            None,
            None,
            &[],
            11,
        ),
        local_deck_track(
            "/tmp/music/c-gamma.flac",
            "Gamma",
            &["C"],
            None,
            None,
            &[],
            12,
        ),
    ]);
    app.update(Msg::Key(key(KeyCode::Down)));

    let before = serde_json::to_value(app.queue.snapshot()).unwrap();
    let before_rev = app.queue.rev();
    let rejected = app.update(Msg::Key(key(KeyCode::Char('s'))));
    assert_eq!(serde_json::to_value(app.queue.snapshot()).unwrap(), before);
    assert_eq!(app.queue.rev(), before_rev);
    assert_eq!(app.mode, Mode::Library, "mode changes only after admission");
    assert!(!app.queue.shuffle, "shuffle changes only after admission");
    assert!(
        reject_player_transition(
            &mut app,
            rejected,
            crate::util::delivery::DeliveryError::Busy,
        )
        .is_empty()
    );
    assert_eq!(serde_json::to_value(app.queue.snapshot()).unwrap(), before);
    assert_eq!(app.queue.rev(), before_rev);
    assert_eq!(app.mode, Mode::Library);
    assert!(!app.queue.shuffle);

    let mut cmds = app.update(Msg::Key(key(KeyCode::Char('s'))));
    admit_player_transition(&mut app, &mut cmds);

    assert_eq!(app.mode, Mode::Player);
    assert!(app.queue.shuffle);
    assert_ne!(app.queue.rev(), before_rev);
    assert_eq!(app.queue.len(), 3);
    assert_eq!(app.queue.current().map(|s| s.title.as_str()), Some("Beta"));
    assert!(
        load_url(&cmds)
            .expect("shuffled local load")
            .contains("b-beta")
    );
    assert!(
        cmds.iter()
            .any(|cmd| matches!(cmd, Cmd::Persist(PersistCmd::Config(_))))
    );
}

#[test]
fn local_deck_session_snapshot_and_restore_use_local_queue() {
    let mut app = app_playing(2, 1);
    enter_local_deck(&mut app);
    app.queue
        .set(vec![local_song("local_alpha"), local_song("local_beta")], 1);

    let cache = app.session_cache_snapshot();

    // The session records only the queue: the next launch starts on the Player.
    assert_eq!(cache.queue.as_ref().map(|s| s.songs.len()), Some(2));
    assert_eq!(cache.queue.as_ref().map(|s| s.cursor), Some(1));

    let mut restored = App::new(100);
    restored.restore_last_session_from_cache(&cache);

    assert!(!restored.local_dedicated_mode);
    assert_eq!(restored.queue.len(), 2);
    assert_eq!(
        restored.queue.current().map(|s| s.title.as_str()),
        Some("local_beta")
    );
    assert!(restored.playback.paused);
}

#[test]
fn settings_local_music_root_persists_and_rescans_active_local_deck() {
    let mut app = App::new(100);
    let downloads = PathBuf::from("/tmp/rossignol-local-downloads");
    let music = PathBuf::from("/tmp/rossignol-local-library");
    app.config.download_dir = Some(downloads.clone());
    app.local_dedicated_mode = true;
    app.open_settings();

    focus_settings_field(&mut app, SettingsTab::General, Field::LocalMusicRoot);
    {
        let draft = &mut app.settings.as_mut().unwrap().draft;
        draft.local_music_root = music.display().to_string();
        draft.local_music_root_recursive = false;
    }

    let cmds = app.settings_persist_text_field(Field::LocalMusicRoot);

    assert_eq!(app.config.local.roots.len(), 1);
    assert_eq!(app.config.local.roots[0].path, music);
    assert!(!app.config.local.roots[0].recursive());
    let Some(Cmd::Local(LocalCmd::ScanRoots { roots, .. })) = cmds
        .iter()
        .find(|cmd| matches!(cmd, Cmd::Local(LocalCmd::ScanRoots { .. })))
    else {
        panic!("expected Local Deck rescan after changing the music root");
    };
    assert_eq!(
        roots,
        &vec![
            crate::local::LocalScanRoot::download(downloads),
            crate::local::LocalScanRoot {
                path: PathBuf::from("/tmp/rossignol-local-library"),
                recursive: false,
                max_depth: None,
            },
        ]
    );
    assert!(save_config(&cmds).is_some());
}
