use std::sync::atomic::AtomicBool;

use super::*;

#[tokio::test]
async fn write_stores_clears_stale_due_entries_when_snapshot_is_missing() {
    let pending: SharedPending = Arc::new(Mutex::new(PendingQueue::new()));
    let mut due = HashMap::from([(StoreKind::Library, tokio::time::Instant::now())]);
    let mut retries = HashMap::new();
    let events = Arc::new(Mutex::new(None));

    write_stores(&pending, &mut due, &mut retries, &events, false).await;

    assert!(due.is_empty());
    assert!(lock(&pending).is_empty());
}

#[test]
fn queued_saves_are_latest_wins_without_extending_deadline() {
    let pending: SharedPending = Arc::new(Mutex::new(PendingQueue::new()));
    let mut due = HashMap::new();
    let mut created = crate::playlists::Playlists::default();
    created.create("Focus").expect("playlist created");
    let mut added = created.clone();
    assert_eq!(
        added.add(
            "Focus",
            crate::api::Song::remote("id0", "Track", "Artist", "3:00")
        ),
        crate::playlists::AddResult::Added
    );

    queue_pending_save(&pending, &mut due, Snapshot::Playlists(Arc::new(created)));
    let first_due = due[&StoreKind::Playlists];
    queue_pending_save(&pending, &mut due, Snapshot::Playlists(Arc::new(added)));

    assert_eq!(due[&StoreKind::Playlists], first_due);
    let guard = lock(&pending);
    let Some(OwnedSnapshot::Playlists(playlists)) = guard
        .get(&StoreKind::Playlists)
        .and_then(|operation| operation.snapshot())
    else {
        panic!("expected playlists snapshot");
    };
    let focus = playlists.find("Focus").expect("focus playlist");
    assert_eq!(focus.songs.len(), 1);
    assert_eq!(focus.songs[0].video_id, "id0");
}

#[tokio::test]
async fn write_stores_requeues_failed_snapshot_and_retries_until_success() {
    let pending: SharedPending = Arc::new(Mutex::new(PendingQueue::new()));
    let mut due = HashMap::from([(StoreKind::Config, tokio::time::Instant::now())]);
    let mut retries = HashMap::new();
    let events = Arc::new(Mutex::new(None));
    let attempts = Arc::new(AtomicUsize::new(0));
    let writer_attempts = Arc::clone(&attempts);
    lock(&pending).insert(
        StoreKind::Config,
        pending_save(Snapshot::Test {
            kind: StoreKind::Config,
            label: "config",
            storage_path: None,
            writer: Arc::new(move || {
                if writer_attempts.fetch_add(1, Ordering::SeqCst) == 0 {
                    Err(std::io::Error::other("disk full"))
                } else {
                    Ok(())
                }
            }),
        }),
    );

    let clean = write_stores(&pending, &mut due, &mut retries, &events, false).await;

    assert!(!clean);
    assert!(lock(&pending).contains_key(&StoreKind::Config));
    assert!(due.contains_key(&StoreKind::Config));
    assert_eq!(retries[&StoreKind::Config].retry_count, 1);

    let clean = write_stores(&pending, &mut due, &mut retries, &events, true).await;

    assert!(clean);
    assert!(lock(&pending).is_empty());
    assert!(!retries.contains_key(&StoreKind::Config));
    assert_eq!(attempts.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn panicking_blocking_writer_is_requeued_and_can_succeed_on_retry() {
    let pending: SharedPending = Arc::new(Mutex::new(PendingQueue::new()));
    let mut due = HashMap::from([(StoreKind::Config, tokio::time::Instant::now())]);
    let mut retries = HashMap::new();
    let events = Arc::new(Mutex::new(None));
    let attempts = Arc::new(AtomicUsize::new(0));
    let writer_attempts = Arc::clone(&attempts);
    lock(&pending).insert(
        StoreKind::Config,
        pending_save(Snapshot::Test {
            kind: StoreKind::Config,
            label: "panicking config",
            storage_path: None,
            writer: Arc::new(move || {
                if writer_attempts.fetch_add(1, Ordering::SeqCst) == 0 {
                    panic!("fault injection: blocking persistence writer panic");
                }
                Ok(())
            }),
        }),
    );

    assert!(!write_stores(&pending, &mut due, &mut retries, &events, false).await);
    assert!(lock(&pending).contains_key(&StoreKind::Config));
    assert!(due.contains_key(&StoreKind::Config));

    assert!(write_stores(&pending, &mut due, &mut retries, &events, true).await);
    assert!(lock(&pending).is_empty());
    assert_eq!(attempts.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn disk_full_during_write_preserves_a_newer_coalesced_snapshot() {
    let pending: SharedPending = Arc::new(Mutex::new(PendingQueue::new()));
    let captured_events = Arc::new(Mutex::new(Vec::new()));
    let event_log = Arc::clone(&captured_events);
    let events: EventSinkSlot = Arc::new(Mutex::new(Some(Arc::new(move |event| {
        event_log
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(event);
    }))));
    let (started_tx, started_rx) = std::sync::mpsc::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let release_rx = Arc::new(Mutex::new(release_rx));
    let writer_release = Arc::clone(&release_rx);
    lock(&pending).insert(
        StoreKind::Config,
        pending_save(Snapshot::Test {
            kind: StoreKind::Config,
            label: "older config",
            storage_path: None,
            writer: Arc::new(move || {
                started_tx.send(()).expect("test observes writer start");
                writer_release
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .recv_timeout(Duration::from_secs(5))
                    .expect("test releases injected disk write");
                Err(std::io::Error::other(
                    "fault injection: no space left on device",
                ))
            }),
        }),
    );

    let write_pending = Arc::clone(&pending);
    let write_events = Arc::clone(&events);
    let write_task = tokio::spawn(async move {
        let mut due = HashMap::from([(StoreKind::Config, tokio::time::Instant::now())]);
        let mut retries = HashMap::new();
        let clean =
            write_stores(&write_pending, &mut due, &mut retries, &write_events, false).await;
        (clean, due, retries)
    });

    tokio::task::spawn_blocking(move || {
        started_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("injected writer starts")
    })
    .await
    .expect("writer-start observer joins");
    lock(&pending).insert(
        StoreKind::Config,
        pending_save(Snapshot::Test {
            kind: StoreKind::Config,
            label: "newer config",
            storage_path: None,
            writer: Arc::new(|| Ok(())),
        }),
    );
    release_tx.send(()).expect("release injected writer");

    let (clean, mut due, mut retries) = write_task.await.expect("write task joins");
    assert!(!clean, "the newer snapshot is still dirty");
    {
        let guard = lock(&pending);
        let Some(OwnedSnapshot::Test { label, .. }) = guard
            .get(&StoreKind::Config)
            .and_then(|operation| operation.snapshot())
        else {
            panic!("expected injected config snapshot");
        };
        assert_eq!(*label, "newer config");
    }
    {
        let failures = captured_events
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        assert_eq!(failures.len(), 1);
        let (store, error) = failures[0].write_failure().unwrap();
        assert_eq!(*store, StoreKind::Config);
        assert!(error.contains("no space left on device"));
    }

    assert!(
        write_stores(&pending, &mut due, &mut retries, &events, true).await,
        "a later flush writes the retained latest snapshot"
    );
    assert!(lock(&pending).is_empty());
    assert!(!retries.contains_key(&StoreKind::Config));
}

#[test]
fn failed_snapshot_does_not_overwrite_newer_pending_snapshot() {
    let pending: SharedPending = Arc::new(Mutex::new(PendingQueue::new()));
    let mut due = HashMap::new();
    let mut retries = HashMap::new();
    let events = Arc::new(Mutex::new(None));
    lock(&pending).insert(
        StoreKind::Config,
        pending_save(Snapshot::Test {
            kind: StoreKind::Config,
            label: "newer",
            storage_path: None,
            writer: Arc::new(|| Ok(())),
        }),
    );

    requeue_failed_operation(
        &pending,
        &mut due,
        &mut retries,
        &events,
        ShadowCoveredOperation::for_test(pending_save(Snapshot::Test {
            kind: StoreKind::Config,
            label: "older",
            storage_path: None,
            writer: Arc::new(|| Ok(())),
        })),
        "transient".to_owned(),
    );

    let guard = lock(&pending);
    let Some(OwnedSnapshot::Test { label, .. }) = guard
        .get(&StoreKind::Config)
        .and_then(|operation| operation.snapshot())
    else {
        panic!("expected test snapshot");
    };
    assert_eq!(*label, "newer");
}

#[tokio::test]
async fn flush_returns_false_when_write_keeps_failing() {
    let handle = spawn();
    let _ = handle
        .save(Snapshot::Test {
            kind: StoreKind::Config,
            label: "config",
            storage_path: None,
            writer: Arc::new(|| Err(std::io::Error::other("still full"))),
        })
        .unwrap();

    assert!(!handle.flush(Duration::from_secs(1)).await);
    assert!(lock(&handle.pending().inner).contains_key(&StoreKind::Config));
}

#[tokio::test]
async fn first_high_value_failure_emits_one_status_event() {
    let handle = spawn();
    let events = Arc::new(Mutex::new(Vec::new()));
    let captured = Arc::clone(&events);
    handle.set_event_sink(move |event| {
        captured.lock().unwrap().push(event);
    });
    let _ = handle
        .save(Snapshot::Test {
            kind: StoreKind::Library,
            label: "library",
            storage_path: None,
            writer: Arc::new(|| Err(std::io::Error::other("permission denied"))),
        })
        .unwrap();

    assert!(!handle.flush(Duration::from_secs(1)).await);
    assert!(!handle.flush(Duration::from_secs(1)).await);

    let guard = events.lock().unwrap();
    assert_eq!(guard.len(), 1);
    let (store, error) = guard[0].write_failure().unwrap();
    assert_eq!(*store, StoreKind::Library);
    assert!(error.contains("permission denied"));
}









#[tokio::test]
async fn flush_acknowledges_when_there_is_no_pending_work() {
    let handle = spawn();

    assert!(handle.flush(Duration::from_secs(1)).await);
    assert!(lock(&handle.pending().inner).is_empty());
}
