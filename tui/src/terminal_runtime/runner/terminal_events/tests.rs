use std::collections::VecDeque;

use crossterm::event::{KeyCode, KeyEvent, MouseEvent, MouseEventKind};

use super::*;

fn noop_kill_media() -> KillMedia {
    Arc::new(|| {})
}

struct FakeInput {
    operations: VecDeque<io::Result<Option<Event>>>,
    heartbeats: usize,
}

impl InputBackend for FakeInput {
    fn check_owner_attached(&mut self) -> Vec<ProbeOutcome> {
        vec![ProbeOutcome::NoEvidence]
    }

    fn heartbeat(&mut self) -> ProbeOutcome {
        self.heartbeats += 1;
        ProbeOutcome::Alive(EvidenceDomain::Transport)
    }

    fn poll(&mut self, _timeout: Duration) -> io::Result<bool> {
        match self.operations.front() {
            Some(Ok(event)) => Ok(event.is_some()),
            Some(Err(_)) => match self.operations.pop_front().expect("front exists") {
                Err(error) => Err(error),
                Ok(_) => unreachable!(),
            },
            None => Err(io::Error::new(io::ErrorKind::BrokenPipe, "fixture done")),
        }
    }

    fn read(&mut self) -> io::Result<Event> {
        self.operations
            .pop_front()
            .expect("poll promised an event")?
            .ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "fixture EOF"))
    }
}

#[test]
fn exclusive_reader_preserves_event_order_before_fatal_eof() {
    let first = Event::Key(KeyEvent::from(KeyCode::Char('a')));
    let second = Event::Mouse(MouseEvent {
        kind: MouseEventKind::Moved,
        column: 7,
        row: 9,
        modifiers: crossterm::event::KeyModifiers::NONE,
    });
    let backend = FakeInput {
        operations: VecDeque::from([
            Ok(Some(first.clone())),
            Ok(Some(second.clone())),
            Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "terminal closed",
            )),
        ]),
        heartbeats: 0,
    };
    let (tx, mut rx) = tokio::sync::mpsc::channel(8);
    let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel(1);
    let stop = Arc::new(AtomicBool::new(false));
    let shutdown = ShutdownLatch::new();
    let failure = Arc::new(FailureStore::default());
    let progress = Arc::new(WatchdogProgress::default());

    run_input_loop(
        backend,
        tx,
        ready_tx,
        InputLoopControl {
            stop,
            shutdown: shutdown.clone(),
            failure: Arc::clone(&failure),
            progress,
            kill_media: noop_kill_media(),
            output_lock: TerminalOutputLock::new(shutdown.clone()),
            heartbeat_interval: HEARTBEAT_INTERVAL,
            owner_probe_interval: OWNER_PROBE_INTERVAL,
        },
    );

    assert_eq!(ready_rx.recv().unwrap(), Ok(()));
    assert_eq!(rx.try_recv().unwrap(), first);
    assert_eq!(rx.try_recv().unwrap(), second);
    assert!(rx.try_recv().is_err());
    assert!(shutdown.is_triggered());
    assert_eq!(
        failure.primary_class(),
        Some(TerminalFailureClass::DefinitiveLoss)
    );
}

#[test]
fn saturated_input_queue_fails_closed_without_dropping_the_admitted_event() {
    let first = Event::Key(KeyEvent::from(KeyCode::Char('a')));
    let second = Event::Key(KeyEvent::from(KeyCode::Char('b')));
    let backend = FakeInput {
        operations: VecDeque::from([Ok(Some(first.clone())), Ok(Some(second))]),
        heartbeats: 0,
    };
    let (tx, mut rx) = tokio::sync::mpsc::channel(1);
    let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel(1);
    let shutdown = ShutdownLatch::new();
    let failure = Arc::new(FailureStore::default());
    let progress = Arc::new(WatchdogProgress::default());

    run_input_loop(
        backend,
        tx,
        ready_tx,
        InputLoopControl {
            stop: Arc::new(AtomicBool::new(false)),
            shutdown: shutdown.clone(),
            failure: Arc::clone(&failure),
            progress,
            kill_media: noop_kill_media(),
            output_lock: TerminalOutputLock::new(shutdown.clone()),
            heartbeat_interval: HEARTBEAT_INTERVAL,
            owner_probe_interval: OWNER_PROBE_INTERVAL,
        },
    );

    assert_eq!(ready_rx.recv().unwrap(), Ok(()));
    assert_eq!(rx.try_recv().unwrap(), first);
    assert!(shutdown.is_triggered());
    assert!(
        failure
            .error_snapshot()
            .unwrap()
            .to_string()
            .contains("queue saturated")
    );
}

#[test]
fn failure_is_stored_before_emergency_latch_and_media_kill() {
    let shutdown = ShutdownLatch::new();
    let stop = AtomicBool::new(false);
    let failure = Arc::new(FailureStore::default());
    let kill_observed_ready_cause = Arc::new(AtomicBool::new(false));
    let kill_observation = Arc::clone(&kill_observed_ready_cause);
    let kill_shutdown = shutdown.clone();
    let kill_failure = Arc::clone(&failure);
    fail_runtime(
        &failure,
        &shutdown,
        &stop,
        TerminalFailure::runtime(
            io::ErrorKind::BrokenPipe,
            TerminalFailureClass::DefinitiveLoss,
            LivenessStage::InputRead,
            Some(EvidenceDomain::Transport),
            Duration::ZERO,
            "fixture terminal detached",
        ),
        &move || {
            kill_observation.store(
                kill_shutdown.is_triggered() && kill_failure.error_snapshot().is_some(),
                Ordering::Release,
            );
        },
        None,
    );
    assert!(shutdown.is_triggered());
    assert!(kill_observed_ready_cause.load(Ordering::Acquire));
    let first = failure.error_snapshot().unwrap().to_string();
    assert!(first.contains("fixture terminal detached"));
    assert_eq!(
        failure.primary_class(),
        Some(TerminalFailureClass::DefinitiveLoss)
    );
}
