use super::*;
#[test]
fn missing_download_tools_keep_the_queue_pending_and_open_setup() {
    let mut app = App::new(100);
    app.downloads
        .pending
        .push_back(Song::remote("id", "title", "artist", "1:00"));
    assert!(app.block_downloads_for_missing(vec!["ffmpeg"]));
    assert_eq!(app.downloads.pending.len(), 1);
    assert!(matches!(
        app.tool_setup.as_ref().map(|prompt| prompt.context),
        Some(ToolSetupContext::Downloads)
    ));
}

#[test]
fn copy_link_copies_youtube_url_for_remote_track() {
    let mut app = app_playing(1, 0); // queue of remote songs (video_id "id0")
    app.update(Msg::Key(key(KeyCode::Char('y'))));
    assert_eq!(app.status.kind, StatusKind::Info);
    assert_eq!(app.status.text, "✓ Link copied to clipboard");
}

/// A bare, pre-enrichment local entry (e.g. a `local:` track persisted to history before the
/// fix, or a plain scanned file): `local:` identity, no `yt_video_id`, real `local_path`.

#[test]
fn downloadable_batch_skips_local_downloaded_and_dupes() {
    let mut app = App::new(100);
    // Remember one track as already downloaded in a past session (manifest keeps its YT id).
    let root = std::env::temp_dir().join(format!(
        "rossignol-downloadable-batch-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let past_path = root.join("keep.m4a");
    std::fs::write(&past_path, b"audio").unwrap();
    let past = fsong("keep", "Kept", "A").with_local_path(past_path);
    app.download_store.record(&past);

    let batch = app.downloadable_batch(vec![
        fsong("a", "A", "x"),               // fresh -> keep
        bare_local("/dl/local.m4a", "Loc"), // local file -> skip
        fsong("keep", "Kept", "A"),         // already downloaded -> skip
        fsong("a", "A dup", "x"),           // duplicate id within batch -> skip
        fsong("b", "B", "y"),               // fresh -> keep
    ]);

    let ids: Vec<&str> = batch.iter().map(|s| s.video_id.as_str()).collect();
    assert_eq!(ids, vec!["a", "b"]);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn bulk_download_confirm_flow_queues_and_emits() {
    let mut app = App::new(100);

    // A fully-skipped selection opens no modal and emits no downloads.
    let cmds = app.open_confirm_download(vec![bare_local("/dl/x.m4a", "X")]);
    assert!(cmds.is_empty());
    assert!(app.library_ui.confirm_download.is_none());

    // A real batch raises the confirm popup carrying the deduped count — still no downloads yet.
    let cmds = app.open_confirm_download(vec![fsong("a", "A", "x"), fsong("b", "B", "y")]);
    assert!(cmds.is_empty());
    assert_eq!(
        app.library_ui.confirm_download.as_ref().map(Vec::len),
        Some(2)
    );

    // Confirming clears the modal, queues the batch, and emits one DownloadCmd::Start per track.
    let cmds = app.confirm_download_apply();
    let downloads = cmds
        .iter()
        .filter(|c| matches!(c, Cmd::Download(DownloadCmd::Start(_))))
        .count();
    assert_eq!(downloads, 2);
    assert!(app.library_ui.confirm_download.is_none());
    assert_eq!(app.downloads.dispatched, 2);
}

#[test]
fn late_progress_cannot_reopen_terminal_download_state() {
    let mut app = App::new(100);
    app.downloads
        .active
        .insert("ordinary".to_owned(), DownloadState::Done);
    app.update(Msg::Download(DownloadMsg::Progress {
        video_id: "ordinary".to_owned(),
        percent: 55.0,
    }));
    assert_eq!(
        app.downloads.active.get("ordinary"),
        Some(&DownloadState::Done)
    );
    assert_eq!(
        app.start_download(Song::remote("ordinary", "Retry", "Artist", "1:00"))
            .len(),
        1
    );
    assert_eq!(
        app.downloads.active.get("ordinary"),
        Some(&DownloadState::Running(0)),
        "an explicit retry resets terminal state before new progress"
    );
}

#[test]
fn duplicate_terminal_does_not_release_or_pump_an_inflight_slot_twice() {
    let mut app = App::new(100);
    let songs: Vec<_> = (0..98)
        .map(|index| fsong(&format!("terminal-{index}"), "Title", "Artist"))
        .collect();
    app.library_ui.confirm_download = Some(songs);
    app.confirm_download_apply();
    assert_eq!(app.downloads.dispatched, 96);
    assert_eq!(app.downloads.pending.len(), 2);

    let terminal = || {
        Msg::Download(DownloadMsg::Done {
            video_id: "terminal-0".to_owned(),
            path: String::new(),
        })
    };
    let first = app.update(terminal());
    assert_eq!(
        first
            .iter()
            .filter(|command| matches!(command, Cmd::Download(DownloadCmd::Start(_))))
            .count(),
        1
    );
    assert_eq!(app.downloads.dispatched, 96);
    assert_eq!(app.downloads.pending.len(), 1);

    assert!(app.update(terminal()).is_empty());
    assert_eq!(app.downloads.dispatched, 96);
    assert_eq!(
        app.downloads.pending.len(),
        1,
        "an at-least-once terminal replay must not admit another queued job"
    );
}

#[test]
fn bulk_download_stays_under_channel_bound_and_drips() {
    let mut app = App::new(100);
    let many: Vec<Song> = (0..100)
        .map(|i| fsong(&format!("id{i}"), "T", "A"))
        .collect();
    app.library_ui.confirm_download = Some(app.downloadable_batch(many));

    let cmds = app.confirm_download_apply();
    // Only up to the in-flight cap dispatches; the overflow waits in `pending` (no channel flood).
    assert_eq!(
        cmds.iter()
            .filter(|c| matches!(c, Cmd::Download(DownloadCmd::Start(_))))
            .count(),
        96
    );
    assert_eq!(app.downloads.dispatched, 96);
    assert_eq!(app.downloads.pending.len(), 4);

    // Each completion frees a slot and drips the next queued download in, holding at the cap.
    app.update(Msg::Download(DownloadMsg::Done {
        video_id: "id0".to_string(),
        path: String::new(),
    }));
    assert_eq!(app.downloads.dispatched, 96);
    assert_eq!(app.downloads.pending.len(), 3);
}

#[test]
fn bulk_download_backlog_overflow_is_retained_for_explicit_retry() {
    let mut app = App::new(100);
    let many: Vec<Song> = (0..1_000)
        .map(|i| fsong(&format!("overflow-{i}"), "T", "A"))
        .collect();
    app.library_ui.confirm_download = Some(many);

    let cmds = app.confirm_download_apply();

    assert_eq!(
        cmds.iter()
            .filter(|cmd| matches!(cmd, Cmd::Download(DownloadCmd::Start(_))))
            .count(),
        96
    );
    assert_eq!(app.downloads.dispatched, 96);
    assert_eq!(app.downloads.pending.len(), 903);
    let retained = app
        .library_ui
        .confirm_download
        .as_ref()
        .expect("overflow remains available for retry");
    assert_eq!(retained.len(), 1);
    assert_eq!(retained[0].video_id, "overflow-999");
    assert_eq!(app.status.kind, StatusKind::Error);
    assert!(app.status.text.contains("999"));
    assert!(app.status.text.contains('1'));
}

#[test]
fn download_done_records_manifest_and_saves() {
    let mut app = App::new(100);
    let remote = Song::remote("dQw4w9WgXcQ", "Title", "Real Artist", "3:00");
    app.start_download(remote); // populates downloads.sources

    let cmds = app.update(Msg::Download(DownloadMsg::Done {
        video_id: "dQw4w9WgXcQ".to_owned(),
        path: "/tmp/Title [dQw4w9WgXcQ].m4a".to_owned(),
    }));
    assert!(
        cmds.iter()
            .any(|c| matches!(c, Cmd::Persist(PersistCmd::Downloads))),
        "a completed download persists the manifest"
    );
    assert_eq!(
        app.library_ui.downloaded[0].youtube_id(),
        Some("dQw4w9WgXcQ")
    );
    // The manifest remembers it: a later bare scan of the same file re-enriches.
    let vid = app.library_ui.downloaded[0].video_id.clone();
    let scanned = Song {
        video_id: vid,
        ..Song::local_file(PathBuf::from("/tmp/x.m4a"))
    };
    let out = app.download_store.enrich(vec![scanned]);
    assert_eq!(out[0].youtube_id(), Some("dQw4w9WgXcQ"));
    assert_eq!(out[0].artist, "Real Artist");
}

#[test]
fn download_done_with_empty_path_does_not_save() {
    let mut app = App::new(100);
    app.start_download(Song::remote("x", "Title", "Artist", "1:00"));
    assert!(app.downloads.sources.contains_key("x"));
    let cmds = app.update(Msg::Download(DownloadMsg::Done {
        video_id: "x".to_owned(),
        path: "   ".to_owned(),
    }));
    assert!(
        !cmds
            .iter()
            .any(|c| matches!(c, Cmd::Persist(PersistCmd::Downloads)))
    );
    assert!(
        !app.downloads.sources.contains_key("x"),
        "terminal empty-path results must release retained source metadata"
    );
}

/// A real, empty audio file in the temp dir, named uniquely so parallel tests don't clash.

#[test]
fn library_delete_range_removes_from_favorites() {
    let mut app = App::new(100);
    app.library_mut()
        .toggle_favorite(&Song::remote("a", "ta", "x", "0:10"));
    app.library_mut()
        .toggle_favorite(&Song::remote("b", "tb", "x", "0:10"));
    app.library_mut()
        .toggle_favorite(&Song::remote("c", "tc", "x", "0:10")); // [c, b, a]
    open_library_tab(&mut app, LibraryTab::Favorites);
    // Cursor on row 0, drag-anchor on row 1: the selection spans rows 0..=1 (c, b).
    app.library_ui.selected = 0;
    app.library_ui.anchor = 1;
    let cmds = app.update(Msg::Key(key(KeyCode::Delete)));
    assert!(
        cmds.iter()
            .any(|c| matches!(c, Cmd::Persist(PersistCmd::Library)))
    );
    let ids: Vec<&str> = app
        .library
        .favorites
        .iter()
        .map(|s| s.video_id.as_str())
        .collect();
    assert_eq!(ids, vec!["a"]);
    assert_eq!(app.library_ui.selected, 0);
}

#[test]
fn library_delete_range_removes_from_history() {
    let mut app = App::new(100);
    app.library_mut()
        .record_play(&Song::remote("a", "ta", "x", "0:10"));
    app.library_mut()
        .record_play(&Song::remote("b", "tb", "x", "0:10"));
    app.library_mut()
        .record_play(&Song::remote("c", "tc", "x", "0:10")); // front->back: c, b, a
    open_library_tab(&mut app, LibraryTab::History);
    app.library_ui.selected = 1;
    app.library_ui.anchor = 2; // rows 1..=2 = b, a
    let cmds = app.update(Msg::Key(key(KeyCode::Delete)));
    assert!(
        cmds.iter()
            .any(|c| matches!(c, Cmd::Persist(PersistCmd::Library)))
    );
    let ids: Vec<&str> = app
        .library
        .history
        .iter()
        .map(|s| s.video_id.as_str())
        .collect();
    assert_eq!(ids, vec!["c"]);
}

#[test]
fn library_all_dedups_same_title_across_collections() {
    let mut app = App::new(100);
    app.library_mut()
        .toggle_favorite(&Song::remote("yt1", "Song", "Artist", "3:00"));
    // A downloaded file named after the same track (`Song.m4a` -> title "Song").
    app.library_ui.downloaded = vec![Song::local_file(PathBuf::from("/tmp/Song.m4a"))];
    app.update(Msg::Key(key(KeyCode::Char('l'))));
    assert_eq!(app.library_ui.tab, LibraryTab::All);
    // The remote favorite and the local file collapse to a single All-tab row...
    assert_eq!(app.library_len(), 1);
    // ...and the catalog entry (first in the chain) is the one kept.
    assert_eq!(app.library_rows()[0].video_id, "yt1");
}

fn settle_confirmed_download_delete(app: &mut App, commands: Vec<Cmd>) -> Vec<Cmd> {
    let mut commands = commands.into_iter();
    let (paths, root) = match commands.next() {
        Some(Cmd::Download(DownloadCmd::Delete { paths, root })) => (paths, root),
        _ => panic!("confirmed deletion must emit one typed delete effect"),
    };
    assert!(commands.next().is_none());
    let (deleted, failures) = crate::download::delete_download_files(paths, &root);
    app.update(Msg::DownloadsDeleted {
        root,
        deleted,
        failed: failures.len(),
    })
}

#[test]
fn downloads_delete_confirms_then_removes_file() {
    let file = temp_audio_file("del");
    let mut app = App::new(100);
    app.config.download_dir = file.parent().map(PathBuf::from);
    app.library_ui.downloaded = vec![Song::local_file(file.clone())];
    open_library_tab(&mut app, LibraryTab::Downloads);
    // Delete opens the confirmation modal rather than deleting outright.
    let cmds = app.update(Msg::Key(key(KeyCode::Delete)));
    assert!(cmds.is_empty());
    assert!(app.library_ui.confirm_delete.is_some());
    assert!(file.exists());
    // Confirming only transfers ownership to the runtime; reducer code cannot unlink first.
    let cmds = app.update(Msg::Key(key(KeyCode::Enter)));
    assert!(app.library_ui.confirm_delete.is_none());
    assert!(file.exists());
    let cmds = settle_confirmed_download_delete(&mut app, cmds);
    assert!(!file.exists());
    assert!(
        cmds.iter()
            .any(|c| matches!(c, Cmd::Download(DownloadCmd::Scan(_))))
    );
}

#[test]
fn downloads_delete_refuses_file_outside_download_dir() {
    let file = temp_audio_file("outside");
    let root = std::env::temp_dir().join(format!("rossignol-app-test-root-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let mut app = App::new(100);
    app.config.download_dir = Some(root.clone());
    app.library_ui.downloaded = vec![Song::local_file(file.clone())];
    open_library_tab(&mut app, LibraryTab::Downloads);
    app.update(Msg::Key(key(KeyCode::Delete)));
    let cmds = app.update(Msg::Key(key(KeyCode::Enter)));
    let cmds = settle_confirmed_download_delete(&mut app, cmds);
    assert!(file.exists());
    assert_eq!(app.library_ui.downloaded.len(), 1);
    assert!(
        cmds.iter()
            .any(|c| matches!(c, Cmd::Download(DownloadCmd::Scan(_))))
    );
    let _ = std::fs::remove_file(&file);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn downloads_delete_refuses_symlink() {
    use std::os::unix::fs::symlink;

    let root = std::env::temp_dir().join(format!(
        "rossignol-app-test-symlink-root-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let real = root.join("real.m4a");
    let link = root.join("link.m4a");
    std::fs::write(&real, b"").unwrap();
    symlink(&real, &link).unwrap();
    let mut app = App::new(100);
    app.config.download_dir = Some(root.clone());
    app.library_ui.downloaded = vec![Song::local_file(link.clone())];
    open_library_tab(&mut app, LibraryTab::Downloads);
    app.update(Msg::Key(key(KeyCode::Delete)));
    let cmds = app.update(Msg::Key(key(KeyCode::Enter)));
    settle_confirmed_download_delete(&mut app, cmds);
    assert!(link.exists());
    assert!(real.exists());
    assert_eq!(app.library_ui.downloaded.len(), 1);
    let _ = std::fs::remove_file(&link);
    let _ = std::fs::remove_file(&real);
    let _ = std::fs::remove_dir_all(root);
}
