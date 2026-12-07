
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

#[test]
fn output_timeout_reports_stable_holder_generation_without_triggering_shutdown() {
    let shutdown = ShutdownLatch::new();
    let output = TerminalOutputLock::with_timeouts(
        shutdown.clone(),
        Duration::from_millis(20),
        Duration::from_millis(20),
    );
    let held = output
        .acquire(
            OutputRole::Owner,
            Some(Instant::now() + Duration::from_secs(1)),
        )
        .unwrap();

    let first = match output.run_liveness_io(|| Ok(())) {
        Err(LivenessOutputError::Gate(error)) => error,
        other => panic!("expected a gate timeout, got {other:?}"),
    };
    let second = match output.run_liveness_io(|| Ok(())) {
        Err(LivenessOutputError::Gate(error)) => error,
        other => panic!("expected a gate timeout, got {other:?}"),
    };
    assert_ne!(first.holder_generation, 0);
    assert_eq!(first.holder_generation, second.holder_generation);
    assert!(!shutdown.is_triggered());
    drop(held);
}

#[test]
fn per_operation_owner_deadline_covers_work_before_the_writer_starts() {
    let shutdown = ShutdownLatch::new();
    let output =
        TerminalOutputLock::with_timeouts(shutdown, Duration::from_secs(7), Duration::from_secs(1));
    let held = output
        .acquire(
            OutputRole::Owner,
            Some(Instant::now() + Duration::from_millis(20)),
        )
        .unwrap();

    std::thread::sleep(Duration::from_millis(30));
    let snapshot = output.snapshot();
    assert_eq!(snapshot.holder_role, Some(OutputRole::Owner));
    assert!(snapshot.owner_deadline_expired);
    assert!(snapshot.held_for >= Duration::from_millis(20));
    drop(held);
}

#[test]
fn queued_liveness_has_priority_over_a_new_owner() {
    let shutdown = ShutdownLatch::new();
    let output =
        TerminalOutputLock::with_timeouts(shutdown, Duration::from_secs(1), Duration::from_secs(1));
    let first_owner = output
        .acquire(
            OutputRole::Owner,
            Some(Instant::now() + Duration::from_secs(1)),
        )
        .unwrap();
    let order = Arc::new(AtomicUsize::new(0));

    let live_output = output.clone();
    let live_order = Arc::clone(&order);
    let liveness = std::thread::spawn(move || {
        live_output
            .run_liveness_io(|| {
                assert_eq!(live_order.fetch_add(1, Ordering::SeqCst), 0);
                Ok(())
            })
            .unwrap();
    });
    while output.snapshot().liveness_waiters == 0 {
        std::thread::yield_now();
    }

    let owner_output = output.clone();
    let owner_order = Arc::clone(&order);
    let owner = std::thread::spawn(move || {
        owner_output
            .run(|_| assert_eq!(owner_order.fetch_add(1, Ordering::SeqCst), 1))
            .unwrap();
    });
    drop(first_owner);
    liveness.join().unwrap();
    owner.join().unwrap();
}

#[test]
fn timed_out_liveness_reservation_prevents_successive_owner_starvation() {
    let shutdown = ShutdownLatch::new();
    let output = TerminalOutputLock::with_timeouts(
        shutdown,
        Duration::from_secs(1),
        Duration::from_millis(20),
    );
    let first_owner = output
        .acquire(
            OutputRole::Owner,
            Some(Instant::now() + Duration::from_secs(1)),
        )
        .unwrap();
    assert!(matches!(
        output.run_liveness_io(|| Ok(())),
        Err(LivenessOutputError::Gate(_))
    ));
    assert_eq!(output.snapshot().liveness_waiters, 1);

    let next_owner = output.clone();
    let (owner_tx, owner_rx) = std::sync::mpsc::sync_channel(1);
    let owner = std::thread::spawn(move || {
        next_owner.run(|_| owner_tx.send(()).unwrap()).unwrap();
    });
    drop(first_owner);
    assert!(
        owner_rx.recv_timeout(Duration::from_millis(30)).is_err(),
        "a new owner bypassed the preserved liveness reservation"
    );

    output.run_liveness_io(|| Ok(())).unwrap();
    owner_rx.recv_timeout(Duration::from_secs(1)).unwrap();
    owner.join().unwrap();
}

#[test]
fn liveness_deadline_race_without_a_holder_still_reserves_the_next_turn() {
    let shutdown = ShutdownLatch::new();
    let output =
        TerminalOutputLock::with_timeouts(shutdown, Duration::from_secs(1), Duration::from_secs(1));
    assert!(matches!(
        output.acquire(OutputRole::Liveness, Some(Instant::now())),
        Err(AcquireFailure {
            kind: io::ErrorKind::TimedOut,
            ..
        })
    ));
    assert_eq!(output.snapshot().liveness_waiters, 1);

    let next_owner = output.clone();
    let (owner_tx, owner_rx) = std::sync::mpsc::sync_channel(1);
    let owner = std::thread::spawn(move || {
        next_owner.run(|_| owner_tx.send(()).unwrap()).unwrap();
    });
    assert!(owner_rx.recv_timeout(Duration::from_millis(20)).is_err());
    output.run_liveness_io(|| Ok(())).unwrap();
    owner_rx.recv_timeout(Duration::from_secs(1)).unwrap();
    owner.join().unwrap();
}

#[test]
fn shutdown_wakes_a_waiter_before_its_timeout() {
    let shutdown = ShutdownLatch::new();
    let output = TerminalOutputLock::with_timeouts(
        shutdown.clone(),
        Duration::from_secs(2),
        Duration::from_secs(2),
    );
    let held = output
        .acquire(
            OutputRole::Owner,
            Some(Instant::now() + Duration::from_secs(1)),
        )
        .unwrap();
    let waiter_output = output.clone();
    let waiter = std::thread::spawn(move || waiter_output.run_liveness_io(|| Ok(())));
    while output.snapshot().liveness_waiters == 0 {
        std::thread::yield_now();
    }
    shutdown.trigger();
    output.wake_all();
    let error = waiter.join().unwrap().unwrap_err();
    assert!(matches!(error, LivenessOutputError::Gate(_)));
    drop(held);
}

#[test]
fn owner_gate_wait_and_operation_receive_one_absolute_deadline() {
    let shutdown = ShutdownLatch::new();
    let output =
        TerminalOutputLock::with_timeouts(shutdown, Duration::from_secs(1), Duration::from_secs(1));
    let held = output
        .acquire(
            OutputRole::Owner,
            Some(Instant::now() + Duration::from_secs(1)),
        )
        .unwrap();
    let shared_deadline = Instant::now() + Duration::from_millis(500);
    let waiting_output = output.clone();
    let waiter = std::thread::spawn(move || {
        waiting_output.run_until(shared_deadline, |operation_deadline| operation_deadline)
    });

    std::thread::sleep(Duration::from_millis(20));
    drop(held);
    assert_eq!(waiter.join().unwrap().unwrap(), shared_deadline);
}
