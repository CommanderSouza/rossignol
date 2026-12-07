
use super::*;

#[test]
fn scheduler_gap_probe_request_does_not_extend_hard_deadlines() {
    let now = Instant::now();
    let progress = WatchdogProgress {
        origin: now - Duration::from_secs(20),
        ..WatchdogProgress::default()
    };
    let now_stamp = progress.stamp(now);
    let stalled_at = now_stamp.saturating_sub(8_900);
    progress.stage.store(
        LivenessStage::CprWait as u8,
        std::sync::atomic::Ordering::Release,
    );
    progress
        .stage_started_ms
        .store(stalled_at, std::sync::atomic::Ordering::Release);
    progress
        .last_alive_ms
        .store(stalled_at, std::sync::atomic::Ordering::Release);
    progress
        .transport_suspect_ms
        .store(stalled_at, std::sync::atomic::Ordering::Release);
    progress.transport_suspect_stage.store(
        LivenessStage::CprWait as u8,
        std::sync::atomic::Ordering::Release,
    );

    let before = progress.snapshot(now);
    progress.request_probe();
    progress.request_probe();
    let snapshot = progress.snapshot(Instant::now());

    assert!(snapshot.stage_elapsed >= before.stage_elapsed);
    assert!(snapshot.suspect_elapsed.unwrap() >= before.suspect_elapsed.unwrap());
    assert!(snapshot.last_alive_elapsed >= before.last_alive_elapsed);
    assert!(progress.take_probe_request());
}

#[test]
fn alive_publication_cannot_expose_new_liveness_with_a_stale_expired_stage() {
    let progress = std::sync::Arc::new(WatchdogProgress::default());
    progress.transport_suspect(LivenessStage::CprWait);
    progress.enter(LivenessStage::CprWait);

    let writer = progress.writer.lock().unwrap();
    progress.sequence.fetch_add(1, Ordering::AcqRel);
    let stamp = progress.stamp(Instant::now());
    progress.last_alive_ms.store(stamp, Ordering::Release);
    progress.transport_suspect_ms.store(0, Ordering::Release);

    let snapshot_progress = std::sync::Arc::clone(&progress);
    let (started_tx, started_rx) = std::sync::mpsc::sync_channel(1);
    let (snapshot_tx, snapshot_rx) = std::sync::mpsc::sync_channel(1);
    let reader = std::thread::spawn(move || {
        let _ = started_tx.send(());
        let _ = snapshot_tx.send(snapshot_progress.snapshot(Instant::now()));
    });
    started_rx.recv().unwrap();
    assert!(matches!(
        snapshot_rx.recv_timeout(Duration::from_millis(20)),
        Err(std::sync::mpsc::RecvTimeoutError::Timeout)
    ));

    progress.store_stage(LivenessStage::Idle, stamp);
    progress.sequence.fetch_add(1, Ordering::Release);
    drop(writer);
    let snapshot = snapshot_rx.recv_timeout(Duration::from_secs(1)).unwrap();
    reader.join().unwrap();
    assert_eq!(snapshot.stage, LivenessStage::Idle);
    assert!(snapshot.suspect_elapsed.is_none());
}

#[test]
fn ambiguity_requires_two_distinct_evidence_ids_in_one_domain() {
    let start = Instant::now();
    let mut tracker = SuspicionTracker::default();
    assert_eq!(
        tracker
            .observe(EvidenceDomain::Transport, 7, start)
            .confirmations,
        1
    );
    assert_eq!(
        tracker
            .observe(EvidenceDomain::Transport, 7, start + Duration::from_secs(1))
            .confirmations,
        1,
        "the same continuously-held output permit is one observation"
    );
    assert_eq!(
        tracker
            .observe(EvidenceDomain::Transport, 8, start + Duration::from_secs(2))
            .confirmations,
        2
    );
}

#[test]
fn suspicion_is_scoped_and_success_clears_only_its_domain() {
    let start = Instant::now();
    let mut tracker = SuspicionTracker::default();
    tracker.observe(EvidenceDomain::Transport, 1, start);
    tracker.observe(EvidenceDomain::OwnerTmux, 1, start);
    tracker.clear(EvidenceDomain::Transport);
    assert_eq!(
        tracker
            .observe(EvidenceDomain::Transport, 2, start)
            .confirmations,
        1
    );
    assert_eq!(
        tracker
            .observe(EvidenceDomain::OwnerTmux, 2, start)
            .confirmations,
        2
    );
}

#[test]
fn definitive_transport_errors_are_not_ambiguous() {
    for kind in [
        io::ErrorKind::UnexpectedEof,
        io::ErrorKind::BrokenPipe,
        io::ErrorKind::ConnectionReset,
        io::ErrorKind::ConnectionAborted,
        io::ErrorKind::NotConnected,
    ] {
        assert!(matches!(
            ProbeOutcome::transport(io::Error::new(kind, "closed"), 1, LivenessStage::InputRead),
            ProbeOutcome::DefinitiveLoss { .. }
        ));
    }
    assert!(matches!(
        ProbeOutcome::transport(
            io::Error::new(io::ErrorKind::TimedOut, "late"),
            1,
            LivenessStage::CprWait
        ),
        ProbeOutcome::Ambiguous { .. }
    ));
    assert!(matches!(
        ProbeOutcome::transport(
            io::Error::other("temporary backend failure"),
            2,
            LivenessStage::InputPoll
        ),
        ProbeOutcome::Ambiguous { .. }
    ));
    assert!(matches!(
        ProbeOutcome::transport(
            io::Error::new(io::ErrorKind::PermissionDenied, "unknown terminal denial"),
            3,
            LivenessStage::CprWait
        ),
        ProbeOutcome::Ambiguous { .. }
    ));
    assert!(matches!(
        ProbeOutcome::transport(
            io::Error::new(io::ErrorKind::InvalidData, "parser invariant"),
            4,
            LivenessStage::CprWait
        ),
        ProbeOutcome::InternalFatal { .. }
    ));
}

#[test]
fn first_failure_is_immutable_and_secondary_context_is_retained() {
    let store = FailureStore::default();
    let first = TerminalFailure::runtime(
        io::ErrorKind::BrokenPipe,
        TerminalFailureClass::DefinitiveLoss,
        LivenessStage::InputRead,
        Some(EvidenceDomain::Transport),
        Duration::ZERO,
        "first",
    );
    let later = TerminalFailure::runtime(
        io::ErrorKind::TimedOut,
        TerminalFailureClass::WorkerStall,
        LivenessStage::Stopping,
        None,
        Duration::from_secs(1),
        "join later",
    );
    assert!(store.record_primary(first));
    assert!(!store.record_primary(later.clone()));
    store.record_secondary(later);
    let message = store.error_snapshot().unwrap().to_string();
    assert!(message.contains("first"));
    assert!(message.contains("join later"));
}

#[test]
fn failure_snapshot_falls_back_to_primary_while_secondary_store_is_busy() {
    let store = FailureStore::default();
    assert!(store.record_primary(TerminalFailure::runtime(
        io::ErrorKind::BrokenPipe,
        TerminalFailureClass::DefinitiveLoss,
        LivenessStage::InputRead,
        Some(EvidenceDomain::Transport),
        Duration::ZERO,
        "immutable primary",
    )));
    let _held_secondary = store.secondary.lock().unwrap();
    assert!(!store.record_secondary(TerminalFailure::runtime(
        io::ErrorKind::TimedOut,
        TerminalFailureClass::WorkerStall,
        LivenessStage::Stopping,
        None,
        Duration::ZERO,
        "best-effort secondary",
    )));

    let snapshot = store
        .error_snapshot()
        .expect("the immutable primary remains immediately reportable");
    assert!(snapshot.to_string().contains("immutable primary"));
}
