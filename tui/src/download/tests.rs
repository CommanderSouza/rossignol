use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use super::*;

fn test_download_handle(tx: Sender<AdmittedDownloadCmd>) -> DownloadHandle {
    let (cancel, _cancel_rx) = watch::channel(false);
    let (_done, done_rx) = watch::channel(false);
    DownloadHandle {
        tx,
        pending: Arc::new(SyncMutex::new(PendingDownloadCommands::default())),
        outstanding: Arc::new(OutstandingDownloads::default()),
        cancel,
        done: done_rx,
    }
}

fn accepted_event_sink() -> EventSink {
    Arc::new(|_| Ok(DeliveryReceipt::Enqueued))
}

#[test]
fn parses_progress_lines() {
    assert_eq!(parse_percent("download:  45.3%"), Some(45.3));
    assert_eq!(parse_percent("download:100.0%"), Some(100.0));
    assert_eq!(parse_percent("download:   0.0%"), Some(0.0));
}

#[test]
fn audio_profiles_map_to_expected_ytdlp_args() {
    assert_eq!(
        DownloadAudioProfile::CompatibleM4a.ytdlp_args(),
        [
            "-f",
            "bestaudio",
            "-x",
            "--audio-format",
            "m4a",
            "--audio-quality",
            "0"
        ]
    );
    assert_eq!(
        DownloadAudioProfile::PreferNativeM4a.ytdlp_args(),
        [
            "-f",
            "ba[ext=m4a]/ba",
            "-x",
            "--audio-format",
            "m4a",
            "--audio-quality",
            "0"
        ]
    );
    assert_eq!(
        DownloadAudioProfile::KeepNative.ytdlp_args(),
        ["-f", "bestaudio", "-x", "--audio-format", "best"]
    );
}

#[test]
fn output_template_embeds_id_and_has_no_subdirs() {
    // The id tag is what `Song::local_file` recovers on a rescan, so it must be present.
    assert_eq!(OUTPUT_TEMPLATE, "%(title)s [%(id)s].%(ext)s");
    assert!(OUTPUT_TEMPLATE.contains("[%(id)s]"));
    assert!(!OUTPUT_TEMPLATE.contains('/'));
    assert!(!OUTPUT_TEMPLATE.contains('\\'));
}

#[tokio::test(flavor = "current_thread")]
async fn admission_backlog_is_bounded_and_closed_is_explicit() {
    let (tx, rx) = tokio::sync::mpsc::channel(1);
    let handle = test_download_handle(tx);
    handle
        .set_dir(PathBuf::from("/tmp/one"))
        .expect("first set-dir should fill the small channel");
    for index in 0..DOWNLOAD_ADMISSION_BACKLOG {
        handle
            .start(Song::remote(
                format!("id-{index}"),
                "title",
                "artist",
                "1:00",
            ))
            .expect("bounded spill should accept up to its declared capacity");
    }
    assert!(
        handle
            .start(Song::remote("overflow", "title", "artist", "1:00"))
            .is_err(),
        "one request beyond the bounded spill must report Busy"
    );
    assert_eq!(
        handle.outstanding.snapshot().len(),
        DOWNLOAD_ADMISSION_BACKLOG,
        "rejected work must be rolled back from ownership"
    );
    drop(rx);
    let closed = handle
        .set_dir(PathBuf::from("/tmp/three"))
        .expect_err("closed queue should be reported");
    assert!(matches!(closed, DownloadSetDirError::Closed(_)));
    assert!(
        handle
            .start(Song::remote("closed", "title", "artist", "1:00"))
            .is_err()
    );
    assert_eq!(
        handle.outstanding.snapshot().len(),
        DOWNLOAD_ADMISSION_BACKLOG
    );
}

#[tokio::test(flavor = "current_thread")]
async fn set_dir_retries_and_merges_latest_without_download_overtaking() {
    let (tx, mut rx) = tokio::sync::mpsc::channel(1);
    let handle = test_download_handle(tx);
    handle.set_dir(PathBuf::from("/tmp/one")).unwrap();
    handle.set_dir(PathBuf::from("/tmp/two")).unwrap();
    handle
        .start(Song::remote("id", "title", "artist", "1:00"))
        .expect("a start behind deferred SetDir must be retained");
    handle.set_dir(PathBuf::from("/tmp/three")).unwrap();
    handle.set_dir(PathBuf::from("/tmp/four")).unwrap();

    assert!(matches!(
        rx.recv().await.map(|cmd| cmd.command),
        Some(DownloadCmd::SetDir(dir)) if dir == Path::new("/tmp/one")
    ));
    assert!(matches!(
        rx.recv().await.map(|cmd| cmd.command),
        Some(DownloadCmd::SetDir(dir)) if dir == Path::new("/tmp/two")
    ));
    assert!(matches!(
        rx.recv().await.map(|cmd| cmd.command),
        Some(DownloadCmd::Start(song)) if song.video_id == "id"
    ));
    assert!(matches!(
        rx.recv().await.map(|cmd| cmd.command),
        Some(DownloadCmd::SetDir(dir)) if dir == Path::new("/tmp/four")
    ));
    tokio::task::yield_now().await;
    assert!(
        rx.try_recv().is_err(),
        "the replaced directory must not leak"
    );
}

#[tokio::test]
async fn terminal_retries_the_same_payload_after_saturated_delivery() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let attempts = Arc::new(AtomicUsize::new(0));
    let sink_attempts = Arc::clone(&attempts);
    let accepted = Arc::new(SyncMutex::new(None));
    let sink_accepted = Arc::clone(&accepted);
    let sink: EventSink = Arc::new(move |event| {
        if sink_attempts.fetch_add(1, Ordering::SeqCst) == 0 {
            Err(DeliveryError::Saturated)
        } else {
            *sink_accepted.lock().unwrap() = Some(event);
            Ok(DeliveryReceipt::Enqueued)
        }
    });
    let delivered = tokio::time::timeout(Duration::from_secs(1), async {
        emit_terminal(
            &sink,
            DownloadEvent::Done {
                video_id: "retried-terminal".to_owned(),
                path: "song.m4a".to_owned(),
            },
            &DownloadCancellation::never(),
        )
        .await
    })
    .await
    .expect("terminal retry timed out");

    assert!(delivered);
    assert_eq!(attempts.load(Ordering::SeqCst), 2);
    assert!(matches!(
        accepted.lock().unwrap().as_ref(),
        Some(DownloadEvent::Done { video_id, path })
            if video_id == "retried-terminal" && path == "song.m4a"
    ));
}

#[tokio::test]
async fn run_download_uses_fake_ytdlp_progress_and_final_path() {
    let root = temp_dir("download");
    let bin_dir = root.join("bin");
    let download_dir = root.join("music");
    fs::create_dir_all(&bin_dir).unwrap();
    let saved = download_dir.join("Track [abc123def45].m4a");
    let fake = write_executable(
        &bin_dir,
        "yt-dlp",
        // Create a real (non-empty) file at the reported path, as yt-dlp would — the actor
        // now validates the file exists/non-empty/in-dir before reporting `Done`.
        &format!(
            "#!/bin/sh\nprintf 'download:  12.4%%\\n' >&2\nprintf 'download:  99.6%%\\n' >&2\nprintf 'audio' > '{saved}'\nprintf '%s\\n' '{saved}'\n",
            saved = saved.display()
        ),
    );

    let events = Arc::new(Mutex::new(Vec::new()));
    let captured = events.clone();
    let emit: EventSink = Arc::new(move |event| {
        captured.lock().unwrap().push(event);
        Ok(DeliveryReceipt::Enqueued)
    });

    run_download_with_program(
        fake.to_str().unwrap(),
        &Song::remote("abc123def45", "Track", "Artist", "3:12"),
        &download_dir,
        None,
        &emit,
    )
    .await
    .unwrap();

    let events = events.lock().unwrap();
    assert_eq!(events.len(), 3);
    match &events[0] {
        DownloadEvent::Progress { video_id, percent } => {
            assert_eq!(video_id, "abc123def45");
            assert_eq!(*percent, 12.0);
        }
        _ => panic!("expected first progress event"),
    }
    match &events[1] {
        DownloadEvent::Progress { video_id, percent } => {
            assert_eq!(video_id, "abc123def45");
            assert_eq!(*percent, 100.0);
        }
        _ => panic!("expected second progress event"),
    }
    match &events[2] {
        DownloadEvent::Done { video_id, path } => {
            assert_eq!(video_id, "abc123def45");
            assert_eq!(path.as_str(), saved.to_string_lossy().as_ref());
        }
        _ => panic!("expected done event"),
    }
    let sidecar = crate::downloads::read_sidecar(&saved)
        .unwrap()
        .expect("download should write metadata sidecar");
    assert_eq!(sidecar.title, "Track");
    assert_eq!(sidecar.artist, "Artist");
    assert_eq!(sidecar.linked_youtube_id(), Some("abc123def45"));

    let _ = fs::remove_dir_all(root);
}

#[tokio::test]
async fn run_download_rejects_reported_path_outside_download_dir() {
    let root = temp_dir("download-escape");
    let bin_dir = root.join("bin");
    let download_dir = root.join("music");
    fs::create_dir_all(&bin_dir).unwrap();
    let outside = root.join("outside.m4a");
    let fake = write_executable(
        &bin_dir,
        "yt-dlp",
        &format!(
            "#!/bin/sh\nprintf 'audio' > '{outside}'\nprintf '%s\\n' '{outside}'\n",
            outside = outside.display()
        ),
    );
    let emit = accepted_event_sink();
    let result = run_download_with_program(
        fake.to_str().unwrap(),
        &Song::remote("abc123def45", "Track", "Artist", "3:12"),
        &download_dir,
        None,
        &emit,
    )
    .await
    .expect_err("outside path must be rejected");
    assert!(
        format!("{result:#}").contains("escaped the download directory"),
        "unexpected error: {result:#}"
    );
    let _ = fs::remove_dir_all(root);
}

#[tokio::test]
async fn run_download_rejects_a_phantom_path_that_was_never_written() {
    let root = temp_dir("download-phantom");
    let bin_dir = root.join("bin");
    let download_dir = root.join("music");
    fs::create_dir_all(&bin_dir).unwrap();
    // yt-dlp exits 0 and prints a plausible path but never creates the file.
    let phantom = download_dir.join("Track [abc123def45].m4a");
    let fake = write_executable(
        &bin_dir,
        "yt-dlp",
        &format!("#!/bin/sh\nprintf '%s\\n' '{}'\n", phantom.display()),
    );
    let emit = accepted_event_sink();
    let result = run_download_with_program(
        fake.to_str().unwrap(),
        &Song::remote("abc123def45", "Track", "Artist", "3:12"),
        &download_dir,
        None,
        &emit,
    )
    .await;
    assert!(
        result.is_err(),
        "a phantom (never-written) path must be rejected, not reported as saved"
    );
    let _ = fs::remove_dir_all(root);
}

#[tokio::test]
async fn run_download_reports_stderr_line_on_ytdlp_failure() {
    let root = temp_dir("download-stderr");
    let bin_dir = root.join("bin");
    let download_dir = root.join("music");
    fs::create_dir_all(&bin_dir).unwrap();
    // A long warning precedes the decisive ERROR line, as a stale yt-dlp does; the
    // reported detail must keep the LAST line even when earlier lines exceed the
    // 200-char excerpt cap on their own.
    let long_warning = format!("WARNING: {}", "w".repeat(250));
    let fake = write_executable(
        &bin_dir,
        "yt-dlp",
        &format!(
            "#!/bin/sh\nprintf '%s\\n' '{long_warning}' >&2\nprintf '%s\\n' 'ERROR: private video needs login' >&2\nexit 1\n"
        ),
    );
    let emit = accepted_event_sink();
    let result = run_download_with_program(
        fake.to_str().unwrap(),
        &Song::remote("abc123def45", "Track", "Artist", "3:12"),
        &download_dir,
        None,
        &emit,
    )
    .await
    .expect_err("yt-dlp failure should be reported");
    let error = format!("{result:#}");
    assert!(error.contains("ERROR: private video needs login"));
    let _ = fs::remove_dir_all(root);
}

#[tokio::test]
async fn actor_shutdown_joins_task_and_kills_ytdlp_process_group() {
    let root = temp_dir("download-shutdown");
    let bin_dir = root.join("bin");
    let download_dir = root.join("music");
    let parent_pid = root.join("parent.pid");
    let helper_pid = root.join("helper.pid");
    fs::create_dir_all(&bin_dir).unwrap();
    let fake = write_executable(
        &bin_dir,
        "yt-dlp",
        &format!(
            "#!/bin/sh\nprintf '%s\\n' \"$$\" > '{parent_pid}'\nsleep 30 &\nprintf '%s\\n' \"$!\" > '{helper_pid}'\nwait\n",
            parent_pid = parent_pid.display(),
            helper_pid = helper_pid.display(),
        ),
    );
    let events = Arc::new(Mutex::new(Vec::new()));
    let captured = Arc::clone(&events);
    let handle = spawn_with_program(
        move |event| {
            captured.lock().unwrap().push(event);
            Ok(DeliveryReceipt::Enqueued)
        },
        download_dir,
        None,
        1,
        fake.to_string_lossy().into_owned(),
    );
    handle
        .start(Song::remote("abc123def45", "Track", "Artist", "3:12"))
        .unwrap();

    let parent = wait_for_pid_file(&parent_pid).await;
    let helper = wait_for_pid_file(&helper_pid).await;
    assert!(process_exists(parent));
    assert!(process_exists(helper));

    assert!(
        tokio::time::timeout(Duration::from_secs(5), handle.shutdown())
            .await
            .expect("download shutdown exceeded its contract")
    );
    wait_for_process_exit(parent).await;
    wait_for_process_exit(helper).await;
    assert!(
        !events
            .lock()
            .unwrap()
            .iter()
            .any(|event| matches!(event, DownloadEvent::Error { .. })),
        "shutdown cancellation must not surface as a user download failure"
    );

    let _ = fs::remove_dir_all(root);
}

fn write_executable(dir: &Path, name: &str, contents: &str) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, contents).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

async fn wait_for_pid_file(path: &Path) -> libc::pid_t {
    // Process-spawn tests run alongside CPU-heavy unit tests in CI. Keep the poll responsive but
    // allow scheduling contention without observing the shell's truncate-before-write window.
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Some(pid) = fs::read_to_string(path)
                .ok()
                .and_then(|contents| contents.trim().parse().ok())
                .filter(|pid| *pid > 0)
            {
                return pid;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for a PID in {}", path.display()))
}

fn process_exists(pid: libc::pid_t) -> bool {
    crate::util::process::process_exists_for_test(pid)
}

async fn wait_for_process_exit(pid: libc::pid_t) {
    tokio::time::timeout(Duration::from_secs(5), async {
        while process_exists(pid) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("process {pid} survived download shutdown"));
}

fn temp_dir(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!(
        "rossignol-{name}-test-{}-{nanos}",
        std::process::id()
    ))
}
