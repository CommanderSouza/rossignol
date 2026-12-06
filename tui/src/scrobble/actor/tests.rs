use super::*;
use std::sync::Mutex;

use super::super::monitor::{Observation, ObservedTrack};

mod open_subsonic_durability_tests;

fn temp_queue(name: &str) -> (std::path::PathBuf, QueueFile) {
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).unwrap();
    let suffix = bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let dir = std::env::temp_dir().join(format!(
        "yututui-sactor-{name}-{}-{suffix}",
        std::process::id()
    ));
    let queue = QueueFile::at(dir.join("scrobble-queue.jsonl"));
    (dir, queue)
}

fn entry(idx: usize) -> QueueEntry {
    QueueEntry {
        id: format!("1000-track-{idx}"),
        track_key: format!("track-{idx}"),
        open_subsonic_item: None,
        ts: 1000 + idx as i64,
        artist: format!("artist-{idx}"),
        title: format!("title-{idx}"),
        album: Some(format!("album-{idx}")),
        duration: Some(180 + idx as u32),
        origin_url: Some(format!("https://music.youtube.com/watch?v=track-{idx}")),
        open_subsonic_pending: false,
        open_subsonic_handoff_started: false,
        open_subsonic_bridge_durable: false,
    }
}

fn track(started_unix: i64) -> ScrobbleTrack {
    ScrobbleTrack {
        key: "track-key".to_owned(),
        open_subsonic_item: None,
        artist: "artist".to_owned(),
        title: "title".to_owned(),
        album: Some("album".to_owned()),
        duration_secs: Some(240),
        origin_url: Some("https://music.youtube.com/watch?v=track-key".to_owned()),
        started_unix,
    }
}

fn open_subsonic_track(started_unix: i64) -> ScrobbleTrack {
    let mut track = track(started_unix);
    track.open_subsonic_item = Some(crate::open_subsonic::OpenSubsonicItemRef::new(
        crate::open_subsonic::BackendId::new("server-backend").unwrap(),
        crate::open_subsonic::AccountScopeId::new("account-scope").unwrap(),
        crate::open_subsonic::ItemId::new("song-42").unwrap(),
    ));
    track
}

fn threshold_observations(key: &str) -> (i64, Vec<Observation>) {
    let track = ObservedTrack {
        key: key.to_owned(),
        open_subsonic_item: Some(crate::open_subsonic::OpenSubsonicItemRef::new(
            crate::open_subsonic::BackendId::new("server-backend").unwrap(),
            crate::open_subsonic::AccountScopeId::new("account-scope").unwrap(),
            crate::open_subsonic::ItemId::new(key).unwrap(),
        )),
        title: "Shutdown Track".to_owned(),
        artist: "Artist".to_owned(),
        album: Some("Album".to_owned()),
        duration: Some(40.0),
        is_live: false,
        is_local: false,
        origin_url: None,
    };
    let started_at = Instant::now();
    let started_unix = crate::signals::unix_now();
    let observations = (0..=4_u64)
        .map(|step| Observation {
            track: Some(track.clone()),
            playing: true,
            stopped: false,
            position: (step * 5) as f64,
            position_epoch: 1,
            rate: 1.0,
            at: started_at + Duration::from_secs(step * 5),
            wall_unix: started_unix + (step * 5) as i64,
        })
        .collect();
    (started_unix, observations)
}

fn test_actor(queue: Option<QueueFile>, emit: EventSink) -> Actor {
    test_actor_with_ack(queue, emit).0
}

fn test_actor_with_ack(
    queue: Option<QueueFile>,
    emit: EventSink,
) -> (Actor, Receiver<OpenSubsonicMarkerAckRequest>) {
    let (open_subsonic_ack_tx, open_subsonic_ack_rx) = bounded_channel(SCROBBLE_CONTROL_QUEUE);
    let actor = Actor {
        emit,
        monitor: ScrobbleMonitor::new(),
        queue,
        next_flush: None,
        pending_appends: VecDeque::new(),
        pending_open_subsonic_appends: 0,
        pending_append_lock: None,
        append_failure_active: false,
        queue_read_failure_active: false,
        dropped_total: 0,
        pending_queue_drop_outcome: None,
        open_subsonic_ack_tx,
        pending_open_subsonic_acks: HashMap::new(),
        announced_open_subsonic: HashMap::new(),
    };
    (actor, open_subsonic_ack_rx)
}

fn filler() -> ScrobbleCmd {
    ScrobbleCmd::Observe(Box::new(ObservationBatch::single(Observation::from_media(
        &crate::media::MediaSnapshot::idle(),
    ))))
}

fn captured_events() -> (Arc<Mutex<Vec<ScrobbleEvent>>>, EventSink) {
    let events = Arc::new(Mutex::new(Vec::new()));
    let sink_events = Arc::clone(&events);
    let sink: EventSink = Arc::new(move |event| {
        sink_events.lock().unwrap().push(event);
    });
    (events, sink)
}

#[tokio::test]
async fn malformed_queue_is_never_rewritten_and_surfaces_one_stalled_event() {
    let (dir, queue) = temp_queue("malformed-fail-closed");
    let exact = QueueEntry::from_track(&ScrobbleTrack {
        key: "server-track".to_owned(),
        open_subsonic_item: Some(crate::open_subsonic::OpenSubsonicItemRef::new(
            crate::open_subsonic::BackendId::new("backend").unwrap(),
            crate::open_subsonic::AccountScopeId::new("account").unwrap(),
            crate::open_subsonic::ItemId::new("song").unwrap(),
        )),
        artist: "artist".to_owned(),
        title: "title".to_owned(),
        album: None,
        duration_secs: Some(180),
        origin_url: None,
        started_unix: 100,
    });
    queue.append(&exact).unwrap();
    crate::util::safe_fs::append_private_jsonl(queue.path(), "{torn").unwrap();
    let before = std::fs::read(queue.path()).unwrap();
    let (events, emit) = captured_events();
    let mut actor = test_actor(Some(queue), emit);

    assert_eq!(actor.flush().await, Err(DeliveryError::Saturated));
    assert_eq!(actor.flush().await, Err(DeliveryError::Saturated));
    assert_eq!(
        std::fs::read(dir.join("scrobble-queue.jsonl")).unwrap(),
        before
    );
    assert_eq!(
        events
            .lock()
            .unwrap()
            .iter()
            .filter(|event| matches!(event, ScrobbleEvent::QueueStalled { pending: 1 }))
            .count(),
        1
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn disk_full_append_is_retained_and_recovers_exactly_once() {
    let (dir, queue) = temp_queue("append-disk-full-recovery");
    let queue_path = queue.path().to_path_buf();
    queue.fail_next_appends(1);
    let (events, emit) = captured_events();
    let mut actor = test_actor(Some(queue), emit);
    let listen = open_subsonic_track(1_234);

    actor.record_durable_actions(vec![ScrobbleAction::Scrobble(listen.clone())]);

    assert_eq!(actor.pending_appends.len(), 1);
    assert!(actor.append_failure_active);
    let retained_id = actor.pending_appends.front().unwrap().id.clone();
    assert!(actor.queue.as_ref().unwrap().load().entries.is_empty());
    {
        let captured = events.lock().unwrap();
        assert_eq!(captured.len(), 1);
        assert!(matches!(
            captured[0],
            ScrobbleEvent::QueueStalled { pending: 1 }
        ));
    }

    // Storage is writable again. Retrying reuses the retained id and emits the documented
    // `pending == 0` recovery signal exactly once.
    actor.retry_pending_appends().unwrap();
    actor.retry_pending_appends().unwrap();

    assert!(actor.pending_appends.is_empty());
    assert!(!actor.append_failure_active);
    let loaded = QueueFile::at(queue_path).load();
    assert!(!loaded.read_failed);
    assert_eq!(loaded.entries.len(), 1);
    assert_eq!(loaded.entries[0].id, retained_id);
    assert_eq!(loaded.entries[0].track_key, listen.key);
    assert_eq!(loaded.entries[0].ts, listen.started_unix);
    let captured = events.lock().unwrap();
    assert_eq!(captured.len(), 2);
    assert!(matches!(
        captured[1],
        ScrobbleEvent::QueueStalled { pending: 0 }
    ));

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn queue_drop_notifications_are_actor_lifetime_cumulative_totals() {
    let (events, emit) = captured_events();
    let mut actor = test_actor(None, emit);

    emit_queue_drop(&mut actor.dropped_total, &actor.emit, 2);
    emit_queue_drop(&mut actor.dropped_total, &actor.emit, 3);

    let captured = events.lock().unwrap();
    assert_eq!(captured.len(), 2);
    assert!(matches!(
        captured[0],
        ScrobbleEvent::QueueDropped { dropped: 2 }
    ));
    assert!(matches!(
        captured[1],
        ScrobbleEvent::QueueDropped { dropped: 5 }
    ));
}

#[tokio::test]
async fn exact_server_actions_emit_owner_lane_events_without_changing_service_delivery() {
    let (dir, queue) = temp_queue("open-subsonic-owner-lane");
    let (events, emit) = captured_events();
    let mut actor = test_actor(Some(queue), emit);
    let now_playing = open_subsonic_track(1_000);
    let submission = open_subsonic_track(1_000);

    actor.record_durable_actions(vec![
        ScrobbleAction::NowPlaying(now_playing.clone()),
        ScrobbleAction::Scrobble(submission.clone()),
    ]);
    assert_eq!(actor.flush().await, Ok(()));

    assert!(actor.pending_appends.is_empty());
    let loaded = actor.queue.as_ref().unwrap().load();
    assert_eq!(loaded.entries.len(), 1);
    assert!(loaded.entries[0].open_subsonic_pending);
    assert!(loaded.entries[0].open_subsonic_handoff_started);
    let captured = events.lock().unwrap();
    assert_eq!(captured.len(), 2);
    assert!(matches!(
        &captured[0],
        ScrobbleEvent::OpenSubsonic {
            event_id,
            kind: crate::open_subsonic::OpenSubsonicScrobbleKind::NowPlaying,
            track,
            confirmation: None,
        } if !event_id.is_empty() && track == &now_playing
    ));
    assert!(matches!(
        &captured[1],
        ScrobbleEvent::OpenSubsonic {
            event_id,
            kind: crate::open_subsonic::OpenSubsonicScrobbleKind::Submission,
            track,
            confirmation: Some(_),
        } if !event_id.is_empty() && track == &submission
    ));
    let (
        ScrobbleEvent::OpenSubsonic {
            event_id: now_playing_id,
            ..
        },
        ScrobbleEvent::OpenSubsonic {
            event_id: submission_id,
            ..
        },
    ) = (&captured[0], &captured[1])
    else {
        unreachable!("captured events were asserted above");
    };
    assert_ne!(
        now_playing_id, submission_id,
        "same-second thresholds must retain distinct owner event identities"
    );
    assert_eq!(
        loaded.entries[0].id.as_str(),
        submission_id.as_str(),
        "the bridge event must reuse the journaled dedupe identity"
    );
    drop(captured);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn non_server_actions_do_not_emit_open_subsonic_events() {
    let (events, emit) = captured_events();
    let mut actor = test_actor(None, emit);

    actor.record_durable_actions(vec![
        ScrobbleAction::NowPlaying(track(1_000)),
        ScrobbleAction::Scrobble(track(1_001)),
    ]);

    assert!(events.lock().unwrap().is_empty());
}

#[tokio::test]
async fn shutdown_queued_before_start_drains_admitted_observations_to_durable_queue() {
    let (dir, queue) = temp_queue("shutdown-drain");
    let queue_path = queue.path().to_path_buf();
    let (tx, rx) = tokio::sync::mpsc::channel(8);
    let (shutdown_tx, shutdown_rx) = tokio::sync::mpsc::channel(1);
    let (_events, emit) = captured_events();

    let (started_unix, observations) = threshold_observations("shutdown-track");
    for observation in observations {
        assert!(
            tx.try_send(ScrobbleCmd::Observe(Box::new(ObservationBatch::single(
                observation,
            ))))
            .is_ok()
        );
    }

    let (done, acknowledged) = oneshot::channel();
    assert!(shutdown_tx.try_send(ShutdownRequest { done }).is_ok());
    let actor = tokio::spawn(run_actor(
        rx,
        shutdown_rx,
        Arc::new(PendingCommands::default()),
        emit,
        Some(queue),
    ));

    tokio::time::timeout(
        SHUTDOWN_FLUSH_BUDGET + Duration::from_millis(250),
        acknowledged,
    )
    .await
    .expect("shutdown remains bounded")
    .expect("actor acknowledges shutdown after draining admitted work")
    .expect("drained work reaches a confirmed durability boundary");
    tokio::time::timeout(Duration::from_secs(1), actor)
        .await
        .expect("actor exits after shutdown")
        .expect("actor task joins");

    assert!(matches!(
        tx.try_send(filler()),
        Err(tokio::sync::mpsc::error::TrySendError::Closed(_))
    ));
    let loaded = QueueFile::at(queue_path).load();
    assert!(!loaded.read_failed);
    assert_eq!(loaded.entries.len(), 1);
    assert_eq!(loaded.entries[0].track_key, "shutdown-track");
    assert_eq!(loaded.entries[0].ts, started_unix);
    assert!(loaded.entries[0].open_subsonic_pending);

    let _ = std::fs::remove_dir_all(dir);
}

async fn shutdown_handle_result(actor: &mut Actor) -> Result<(), DeliveryError> {
    let (tx, mut rx) = tokio::sync::mpsc::channel(1);
    let (shutdown_tx, mut shutdown_rx) = tokio::sync::mpsc::channel(1);
    let handle = ScrobbleHandle::new(tx, shutdown_tx);
    let pending = Arc::clone(&handle.pending);
    let flush = tokio::spawn(async move { handle.shutdown_flush().await });
    let request = shutdown_rx
        .recv()
        .await
        .expect("handle publishes shutdown request");

    finish_shutdown(actor, &mut rx, &pending, Some(request)).await;
    flush.await.expect("shutdown handle task joins")
}

#[tokio::test(flavor = "current_thread")]
async fn immediate_shutdown_applies_latest_terminal_observation_rejected_as_busy() {
    let (dir, queue) = temp_queue("shutdown-terminal-retry");
    let queue_path = queue.path().to_path_buf();
    let (_events, emit) = captured_events();
    let mut actor = test_actor(Some(queue), emit);

    // Accumulate 20 seconds against a long-duration snapshot. The accepted terminal backlog
    // below keeps that listen paused but ineligible; only the rejected latest metadata snapshot
    // lowers the threshold enough to produce the durable scrobble asserted at the end.
    let started_at = Instant::now()
        .checked_sub(Duration::from_secs(20))
        .expect("test monotonic clock can represent a short prior listen");
    let started_unix = crate::signals::unix_now() - 20;
    let item = crate::open_subsonic::OpenSubsonicItemRef::new(
        crate::open_subsonic::BackendId::new("server-backend").unwrap(),
        crate::open_subsonic::AccountScopeId::new("account-scope").unwrap(),
        crate::open_subsonic::ItemId::new("shutdown-terminal-retry").unwrap(),
    );
    let long_track = ObservedTrack {
        key: "shutdown-terminal-retry".to_owned(),
        open_subsonic_item: Some(item.clone()),
        title: "Shutdown Terminal Retry".to_owned(),
        artist: "Artist".to_owned(),
        album: Some("Album".to_owned()),
        duration: Some(100.0),
        is_live: false,
        is_local: false,
        origin_url: None,
    };
    for step in 0..=4_u64 {
        actor.record_observation_batch(ObservationBatch::single(Observation {
            track: Some(long_track.clone()),
            playing: true,
            stopped: false,
            position: (step * 5) as f64,
            position_epoch: 1,
            rate: 1.0,
            at: started_at + Duration::from_secs(step * 5),
            wall_unix: started_unix + (step * 5) as i64,
        }));
    }
    assert!(QueueFile::at(queue_path.clone()).load().entries.is_empty());

    let (tx, mut rx) = tokio::sync::mpsc::channel(1);
    let (shutdown_tx, mut shutdown_rx) = tokio::sync::mpsc::channel(1);
    let mut handle = ScrobbleHandle::new(tx, shutdown_tx);
    let pending = Arc::clone(&handle.pending);
    // Fill the actor inbox with a neutral paused edge of the same listen.
    assert!(
        handle
            .tx
            .try_send(ScrobbleCmd::Observe(Box::new(ObservationBatch::single(
                Observation {
                    track: Some(long_track.clone()),
                    playing: false,
                    stopped: false,
                    position: 20.0,
                    position_epoch: 1,
                    rate: 1.0,
                    at: started_at + Duration::from_secs(20),
                    wall_unix: started_unix + 20,
                }
            ))))
            .is_ok()
    );
    {
        let mut state = super::super::lock_pending(&pending.state);
        // Hold the synthetic drainer flag while filling the terminal lane so `observe` reaches
        // its deterministic full-FIFO rejection before a real delivery thread can make room.
        state.drainer_running = true;
        for epoch in 10..10 + super::super::PENDING_TERMINAL_CAPACITY as u64 {
            state
                .terminal_observations
                .push_back(Box::new(ObservationBatch::single(Observation {
                    track: Some(long_track.clone()),
                    playing: false,
                    stopped: false,
                    position: 20.0,
                    position_epoch: epoch,
                    rate: 1.0,
                    at: started_at + Duration::from_secs(20),
                    wall_unix: started_unix + 20,
                })));
        }
    }

    let mut latest = crate::media::MediaSnapshot::idle();
    latest.status = crate::media::MediaPlaybackStatus::Paused;
    latest.position = 20.0;
    latest.position_epoch = 1_000;
    latest.track = Some(crate::media::MediaTrack {
        key: long_track.key.clone(),
        open_subsonic_item: Some(item),
        title: long_track.title.clone(),
        artist: long_track.artist.clone(),
        album: long_track.album.clone(),
        duration: Some(40.0),
        is_live: false,
        url: None,
        art_remote_url: None,
        art_file: None,
        art_query: None,
        liked: false,
        disliked: false,
    });
    assert_eq!(handle.observe(&latest), Err(DeliveryError::Busy));
    assert_eq!(
        super::super::lock_pending(&pending.state)
            .terminal_retry
            .as_ref()
            .and_then(|batch| batch.latest().track.as_ref())
            .and_then(|track| track.duration),
        Some(40.0)
    );

    assert!(super::super::spawn_pending_drainer(
        handle.tx.clone(),
        Arc::clone(&pending),
    ));
    let flush = tokio::spawn(async move { handle.shutdown_flush().await });
    let request = shutdown_rx
        .recv()
        .await
        .expect("immediate shutdown request is queued");
    finish_shutdown(&mut actor, &mut rx, &pending, Some(request)).await;
    assert_eq!(
        tokio::time::timeout(SHUTDOWN_FLUSH_BUDGET + Duration::from_millis(250), flush)
            .await
            .expect("immediate shutdown remains bounded")
            .expect("shutdown handle task joins"),
        Ok(())
    );
    assert!(
        super::super::lock_pending(&pending.state)
            .terminal_retry
            .is_none(),
        "shutdown consumes the sealed retry tail"
    );

    let loaded = QueueFile::at(queue_path).load();
    assert!(!loaded.read_failed);
    assert_eq!(loaded.entries.len(), 1);
    assert_eq!(loaded.entries[0].track_key, "shutdown-terminal-retry");
    assert_eq!(loaded.entries[0].duration, Some(40));
    assert_eq!(loaded.entries[0].ts, started_unix);
    assert!(loaded.entries[0].open_subsonic_pending);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn shutdown_reports_saturated_when_pending_append_cannot_reach_disk() {
    let (dir, queue) = temp_queue("shutdown-disk-full");
    let queue_path = queue.path().to_path_buf();
    queue.fail_next_appends(1);
    let (events, emit) = captured_events();
    let mut actor = test_actor(Some(queue), emit);
    actor.pending_appends.push_back(entry(0));

    assert_eq!(
        shutdown_handle_result(&mut actor).await,
        Err(DeliveryError::Saturated),
        "shutdown must not acknowledge an ENOSPC-retained listen as durable"
    );
    assert_eq!(actor.pending_appends.len(), 1);
    assert!(actor.pending_append_lock.is_some());
    assert!(matches!(
        events.lock().unwrap().as_slice(),
        [ScrobbleEvent::QueueStalled { pending: 1 }]
    ));
    let contender = QueueFile::at(queue_path);
    assert!(contender.try_lock().is_none());

    drop(actor);
    assert!(
        contender.try_lock().is_some(),
        "actor drop releases the failed append guard after reporting shutdown failure"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn shutdown_reports_busy_while_another_process_owns_queue() {
    let (dir, owner) = temp_queue("shutdown-competing-lock");
    let queue_path = owner.path().to_path_buf();
    let competing_lock = owner.try_lock().expect("competing process owns queue");
    let (_events, emit) = captured_events();
    let mut actor = test_actor(Some(QueueFile::at(queue_path.clone())), emit);

    assert_eq!(
        shutdown_handle_result(&mut actor).await,
        Err(DeliveryError::Busy),
        "queue-lock contention must be visible to the shutdown caller"
    );
    assert!(!actor.has_pending_durability());

    drop(competing_lock);
    assert_eq!(actor.flush().await, Ok(()));
    assert!(QueueFile::at(queue_path).try_lock().is_some());
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test(flavor = "current_thread")]
async fn blocked_durable_append_keeps_runtime_responsive_and_drop_joins_owner() {
    let (dir, mut queue) = temp_queue("blocked-io-isolated");
    let queue_path = queue.path().to_path_buf();
    let append_block = queue.block_next_append();
    let (tx, rx) = tokio::sync::mpsc::channel(8);
    let (shutdown_tx, shutdown_rx) = tokio::sync::mpsc::channel(1);
    let (_events, emit) = captured_events();
    let pending = Arc::new(PendingCommands::default());
    let actor_thread = spawn_actor_thread(rx, shutdown_rx, Arc::clone(&pending), emit, Some(queue))
        .expect("isolated actor thread starts");
    let handle = ScrobbleHandle::with_pending(tx, shutdown_tx, pending, Some(actor_thread));

    let (_started_unix, observations) = threshold_observations("blocked-io-track");
    for observation in observations {
        handle
            .tx
            .try_send(ScrobbleCmd::Observe(Box::new(ObservationBatch::single(
                observation,
            ))))
            .expect("threshold observations fit the actor inbox");
    }
    tokio::time::timeout(Duration::from_secs(1), append_block.wait_until_blocked())
        .await
        .expect("append reaches deterministic blocking point");

    // The durable owner is blocked on another OS thread. The application's current-thread
    // runtime can still run signal/quit timers and publish its shutdown request.
    tokio::time::timeout(
        Duration::from_millis(100),
        tokio::time::sleep(Duration::from_millis(10)),
    )
    .await
    .expect("main current-thread timer remains responsive during blocked fsync path");
    assert!(
        tokio::time::timeout(Duration::from_millis(20), handle.shutdown_flush())
            .await
            .is_err(),
        "the caller's shutdown budget fires instead of waiting on blocked durable I/O"
    );

    // Cancelling that receipt must not detach the actor. Drop is the final process-lifetime
    // owner and therefore waits until a separately released fsync finishes and the actor exits.
    let delayed_release = append_block.clone();
    let release = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(50));
        delayed_release.release();
    });
    let drop_started = Instant::now();
    drop(handle);
    assert!(
        drop_started.elapsed() >= Duration::from_millis(20),
        "handle drop must join rather than detach the blocked durability owner"
    );
    release
        .join()
        .expect("fault-injection release thread joins");
    let loaded = QueueFile::at(queue_path.clone()).load();
    assert!(!loaded.read_failed);
    assert_eq!(loaded.entries.len(), 1);
    assert_eq!(loaded.entries[0].track_key, "blocked-io-track");
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn dropped_shutdown_sender_still_drains_already_admitted_observations() {
    let (dir, queue) = temp_queue("shutdown-sender-drop");
    let queue_path = queue.path().to_path_buf();
    let (tx, rx) = tokio::sync::mpsc::channel(8);
    let (shutdown_tx, shutdown_rx) = tokio::sync::mpsc::channel(1);
    let (_events, emit) = captured_events();
    let (started_unix, observations) = threshold_observations("shutdown-drop-track");
    for observation in observations {
        assert!(
            tx.try_send(ScrobbleCmd::Observe(Box::new(ObservationBatch::single(
                observation,
            ))))
            .is_ok()
        );
    }
    drop(shutdown_tx);

    tokio::time::timeout(
        SHUTDOWN_FLUSH_BUDGET + Duration::from_millis(250),
        run_actor(
            rx,
            shutdown_rx,
            Arc::new(PendingCommands::default()),
            emit,
            Some(queue),
        ),
    )
    .await
    .expect("sender-drop shutdown remains bounded");

    assert!(matches!(
        tx.try_send(filler()),
        Err(tokio::sync::mpsc::error::TrySendError::Closed(_))
    ));
    let loaded = QueueFile::at(queue_path).load();
    assert_eq!(loaded.entries.len(), 1);
    assert_eq!(loaded.entries[0].track_key, "shutdown-drop-track");
    assert_eq!(loaded.entries[0].ts, started_unix);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn inactive_enqueue_does_not_create_queue_entry() {
    let (dir, queue) = temp_queue("inactive");
    let (_events, emit) = captured_events();
    let mut actor = test_actor(Some(queue), emit);

    actor.enqueue_scrobble(track(1000));

    assert!(actor.queue.as_ref().unwrap().load().entries.is_empty());
    assert!(actor.next_flush.is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn schedule_flush_keeps_earliest_deadline() {
    let (_events, emit) = captured_events();
    let mut actor = test_actor(None, emit);

    actor.schedule_flush(Duration::from_secs(30));
    let later = actor.next_flush.unwrap();
    actor.schedule_flush(Duration::from_secs(1));
    let earlier = actor.next_flush.unwrap();

    assert!(earlier < later);
}
