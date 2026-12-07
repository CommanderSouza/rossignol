use super::*;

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
