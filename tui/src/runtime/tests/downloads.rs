use super::*;

#[test]
fn rejected_download_admission_reduces_terminal_failure_without_owner_requeue() {
    let mut app = App::new(100);
    app.downloads
        .active
        .insert("video".to_owned(), crate::app::DownloadState::Running(0));

    let follow_ups = recover_download_admission(
        &mut app,
        crate::download::DownloadStartError {
            video_id: "video".to_owned(),
        },
    );

    assert!(follow_ups.is_empty());
    assert_eq!(
        app.downloads.active.get("video"),
        Some(&crate::app::DownloadState::Failed)
    );
    assert_eq!(app.status.kind, crate::app::StatusKind::Error);
    assert!(app.status.text.contains("queue is full"));
}

#[test]
fn read_only_download_rejection_settles_the_download_state() {
    let mut app = App::new(100);
    let song = crate::api::Song::remote("shared-video", "Title", "Artist", "1:00");
    app.downloads.active.insert(
        "shared-video".to_owned(),
        crate::app::DownloadState::Running(0),
    );
    let command = Cmd::Download(crate::app::DownloadCmd::Start(Box::new(song)));

    let follow_ups = super::super::read_only::reject_mutation(
        &mut app,
        &command,
        "downloads",
        "test writer lease",
    );

    assert!(follow_ups.is_empty());
    assert_eq!(
        app.downloads.active.get("shared-video"),
        Some(&crate::app::DownloadState::Failed)
    );
}

#[test]
fn read_only_confirmed_delete_is_rejected_before_the_file_or_manifest_changes() {
    let root =
        std::env::temp_dir().join(format!("rossignol-read-only-delete-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let file = root.join("saved.m4a");
    std::fs::write(&file, b"audio").unwrap();
    let mut app = App::new(100);
    app.config.download_dir = file.parent().map(std::path::Path::to_path_buf);
    let song =
        crate::api::Song::remote("saved", "Saved", "Artist", "1:00").with_local_path(file.clone());
    app.library_ui.downloaded = vec![song.clone()];
    app.download_store.record(&song);
    let command = Cmd::Download(crate::app::DownloadCmd::Delete {
        paths: vec![file.clone()],
        root: app.config.effective_download_dir(),
    });

    let follow_ups = super::super::read_only::reject_mutation(
        &mut app,
        &command,
        "downloads",
        "test writer lease",
    );

    assert!(follow_ups.is_empty());
    assert!(file.exists());
    assert_eq!(app.library_ui.downloaded.len(), 1);
    assert!(app.download_store.contains_youtube_id("saved"));
    assert_eq!(app.status.kind, crate::app::StatusKind::Error);
    let _ = std::fs::remove_dir_all(root);
}
