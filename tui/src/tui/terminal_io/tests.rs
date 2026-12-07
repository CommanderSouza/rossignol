
use std::io::Write as _;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::fd::OwnedFd;
use rustix::fs::{CWD, Mode, OFlags, fcntl_getfl, fcntl_setfl, openat};
use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};

use super::{
    OutputOperationPhase, PhaseGuard, TerminalWriter, new_shared, operation_snapshot,
    reopen_tty_output_at, reopen_tty_output_for, validate_interactive_tty_pair, validate_operation,
};

fn pty_pair() -> (OwnedFd, OwnedFd) {
    let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
    grantpt(&master).unwrap();
    unlockpt(&master).unwrap();
    let master_flags = fcntl_getfl(&master).unwrap();
    fcntl_setfl(&master, master_flags | OFlags::NONBLOCK).unwrap();
    let path = ptsname(&master, Vec::new()).unwrap();
    let slave = openat(
        CWD,
        path.as_c_str(),
        OFlags::RDWR | OFlags::CLOEXEC | OFlags::NOCTTY,
        Mode::empty(),
    )
    .unwrap();
    (master, slave)
}

fn writer_for(fd: OwnedFd) -> TerminalWriter {
    let flags = fcntl_getfl(&fd).unwrap();
    fcntl_setfl(&fd, flags | OFlags::NONBLOCK).unwrap();
    TerminalWriter {
        shared: new_shared(fd),
    }
}

fn read_pty_bytes(master: &OwnedFd, expected: usize) -> Vec<u8> {
    let deadline = Instant::now() + Duration::from_secs(1);
    let mut bytes = Vec::with_capacity(expected);
    let mut chunk = [0_u8; 32];
    while bytes.len() < expected {
        match rustix::io::read(master, &mut chunk) {
            Ok(read) if read > 0 => bytes.extend_from_slice(&chunk[..read]),
            Err(rustix::io::Errno::AGAIN) if Instant::now() < deadline => {
                std::thread::yield_now();
            }
            outcome => panic!("PTY did not produce {expected} bytes: {outcome:?}"),
        }
    }
    bytes
}

#[test]
fn kernel_reported_path_reopens_the_same_tty_without_mutating_inherited_flags() {
    let (_master, slave) = pty_pair();
    let before = fcntl_getfl(&slave).unwrap();
    assert!(!before.contains(OFlags::NONBLOCK));

    let reopened = reopen_tty_output_for(&slave, &slave).unwrap();

    assert_eq!(fcntl_getfl(&slave).unwrap(), before);
    assert!(fcntl_getfl(&reopened).unwrap().contains(OFlags::NONBLOCK));
    assert_eq!(
        rustix::fs::fstat(&reopened).unwrap().st_rdev,
        rustix::fs::fstat(&slave).unwrap().st_rdev
    );
    drop(reopened);
    assert_eq!(fcntl_getfl(&slave).unwrap(), before);
}

#[test]
fn reopening_a_different_tty_is_rejected_by_device_identity() {
    let (_expected_master, expected_slave) = pty_pair();
    let (other_master, _other_slave) = pty_pair();
    let other_path = ptsname(&other_master, Vec::new()).unwrap();

    let error = reopen_tty_output_at(&expected_slave, other_path.as_c_str()).unwrap_err();

    assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
    assert!(
        error
            .to_string()
            .contains("does not identify the stdout tty")
    );
}

#[test]
fn interactive_input_and_output_must_use_the_same_tty_when_both_are_terminals() {
    let (_first_master, first_slave) = pty_pair();
    let (_second_master, second_slave) = pty_pair();

    validate_interactive_tty_pair(&first_slave, &first_slave).unwrap();
    let error = validate_interactive_tty_pair(&first_slave, &second_slave).unwrap_err();

    assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
    assert!(error.to_string().contains("different TTY devices"));
}

#[test]
fn ordinary_writer_rejects_unscoped_output() {
    let (_master, slave) = pty_pair();
    let mut writer = writer_for(slave);

    let error = writer.write_all(b"must be scoped").unwrap_err();

    assert_eq!(error.kind(), std::io::ErrorKind::PermissionDenied);
    assert!(error.to_string().contains("without an active operation"));
}

#[test]
fn zero_budget_operation_is_rejected_without_becoming_active() {
    let (_master, slave) = pty_pair();
    let writer = writer_for(slave);

    let error = writer
        .begin_operation("expired startup", Duration::ZERO)
        .err()
        .expect("zero budget must be rejected");

    assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
    assert!(operation_snapshot(&writer.shared).is_none());
}

#[test]
fn final_flush_rejects_an_operation_that_expired_without_more_output() {
    let (_master, slave) = pty_pair();
    let mut writer = writer_for(slave);
    let _operation = writer
        .begin_operation("terminal startup", Duration::from_millis(5))
        .unwrap();
    std::thread::sleep(Duration::from_millis(10));

    let error = writer.flush().unwrap_err();

    assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
    let message = error.to_string();
    assert!(message.contains("terminal startup"));
    assert!(message.contains("phase=Flushing"));
}

#[test]
fn operation_snapshot_tracks_generation_elapsed_and_phase() {
    let (_master, slave) = pty_pair();
    let writer = writer_for(slave);
    let operation = writer
        .begin_operation("snapshot test", Duration::from_secs(1))
        .unwrap();

    let preparing = operation_snapshot(&writer.shared).unwrap();
    assert_eq!(preparing.label, "snapshot test");
    assert_eq!(preparing.phase, OutputOperationPhase::Preparing);
    assert!(preparing.elapsed < Duration::from_secs(1));

    {
        let _phase = PhaseGuard::enter(
            &writer.shared,
            preparing.generation,
            OutputOperationPhase::Writing,
        )
        .unwrap();
        assert_eq!(
            operation_snapshot(&writer.shared).unwrap().phase,
            OutputOperationPhase::Writing
        );
    }
    assert_eq!(
        operation_snapshot(&writer.shared).unwrap().phase,
        OutputOperationPhase::Preparing
    );
    drop(operation);
    assert!(operation_snapshot(&writer.shared).is_none());
}

#[test]
fn idle_between_writes_does_not_extend_the_operation_deadline() {
    let (_master, slave) = pty_pair();
    let writer = writer_for(slave);
    let _guard = writer
        .begin_operation("scheduled idle test", Duration::from_millis(100))
        .unwrap();
    let now = Instant::now();
    let operation = {
        let mut active = super::lock_unpoisoned(&writer.shared.operation);
        let operation = active.as_mut().unwrap();
        operation.started_at = now - Duration::from_secs(2);
        operation.deadline = now - Duration::from_millis(500);
        *operation
    };

    let error = validate_operation(&writer.shared, operation, true).unwrap_err();

    assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
}

#[test]
fn delayed_reader_preserves_every_byte_in_order() {
    let (master, inherited_slave) = pty_pair();
    let path = ptsname(&master, Vec::new()).unwrap();
    let output = reopen_tty_output_at(&inherited_slave, path.as_c_str()).unwrap();
    let mut writer = writer_for(output);
    // Printable bytes avoid the slave's output post-processing changing the assertion data.
    let expected: Vec<u8> = (0..256 * 1024)
        .map(|index| b'A' + (index % 26) as u8)
        .collect();
    let sent = expected.clone();

    let writer_thread = std::thread::spawn(move || {
        let _operation = writer
            .begin_operation("delayed reader test", Duration::from_secs(3))
            .unwrap();
        writer.write_all(&sent)
    });
    std::thread::sleep(Duration::from_millis(75));
    assert!(
        !writer_thread.is_finished(),
        "delayed reader fixture did not apply PTY backpressure"
    );

    let mut received = Vec::with_capacity(expected.len());
    let mut chunk = [0u8; 8192];
    let read_deadline = Instant::now() + Duration::from_secs(4);
    let mut reader_failure = None;
    while received.len() < expected.len() {
        match rustix::io::read(&master, &mut chunk) {
            Ok(read) if read > 0 => received.extend_from_slice(&chunk[..read]),
            Err(rustix::io::Errno::AGAIN) if Instant::now() < read_deadline => {
                let remaining = read_deadline.saturating_duration_since(Instant::now());
                let timeout = Timespec::try_from(remaining.min(Duration::from_millis(10)))
                    .expect("PTY reader poll timeout fits");
                let mut fds = [PollFd::new(&master, PollFlags::IN)];
                if let Err(error) = poll(&mut fds, Some(&timeout))
                    && error != rustix::io::Errno::INTR
                {
                    reader_failure = Some(Err(error));
                    break;
                }
            }
            outcome => {
                reader_failure = Some(outcome);
                break;
            }
        }
    }

    let writer_result = writer_thread.join().expect("PTY writer thread panicked");
    assert!(
        writer_result.is_ok() && reader_failure.is_none(),
        "PTY transfer failed after {}/{} bytes: writer={writer_result:?}, reader={reader_failure:?}",
        received.len(),
        expected.len()
    );
    assert_eq!(received, expected);
    drop(inherited_slave);
}

#[test]
fn blocked_output_honors_the_absolute_operation_deadline() {
    let (_master, slave) = pty_pair();
    let mut writer = writer_for(slave);
    let _operation = writer
        .begin_operation("blocked output test", Duration::from_millis(100))
        .unwrap();
    let payload = vec![b'x'; 2 * 1024 * 1024];
    let started = Instant::now();

    let error = writer.write_all(&payload).unwrap_err();
    let elapsed = started.elapsed();

    assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
    let message = error.to_string();
    assert!(message.contains("blocked output test"));
    assert!(message.contains("phase=Writing"));
    assert!(message.contains("generation=1"));
    assert!(message.contains("elapsed_ms="));
    assert!(elapsed >= Duration::from_millis(75), "elapsed={elapsed:?}");
    assert!(elapsed < Duration::from_secs(1), "elapsed={elapsed:?}");
}

#[test]
fn emergency_restore_uses_its_fresh_budget_and_diagnostic_label() {
    let (_master, slave) = pty_pair();
    let writer = writer_for(slave);
    let mut output = writer.emergency(Duration::from_millis(75));
    let _operation = output
        .begin_operation_until(
            "panic emergency terminal restore",
            Instant::now() + Duration::from_millis(75),
        )
        .unwrap();
    let started = Instant::now();

    let error = output.write_all(&vec![b'x'; 2 * 1024 * 1024]).unwrap_err();

    assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
    assert!(
        error
            .to_string()
            .contains("panic emergency terminal restore")
    );
    assert!(started.elapsed() < Duration::from_secs(1));
}

#[test]
fn delayed_emergency_worker_cannot_write_after_its_original_deadline() {
    let (master, slave) = pty_pair();
    let writer = writer_for(slave);
    let mut output = writer.emergency(Duration::from_millis(10));
    let error = output
        .begin_operation_until(
            "delayed emergency restore",
            Instant::now() - Duration::from_millis(1),
        )
        .err()
        .expect("expired emergency operation must be rejected");

    assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
    let mut received = [0_u8; 32];
    assert_eq!(
        rustix::io::read(&master, &mut received),
        Err(rustix::io::Errno::AGAIN)
    );
}

#[test]
fn emergency_replacement_prevents_a_waiting_old_control_write_and_publish() {
    let (master, slave) = pty_pair();
    let writer = writer_for(slave);
    let original = writer
        .begin_operation("startup control", Duration::from_secs(1))
        .unwrap();
    let fence = super::lock_unpoisoned(&writer.shared.write_fence);
    let published = Arc::new(AtomicBool::new(false));
    let thread_published = Arc::clone(&published);
    let mut old_writer = writer.clone();
    let old = std::thread::spawn(move || {
        old_writer.write_all_then(b"old-enable", || {
            thread_published.store(true, Ordering::Release);
        })
    });

    let phase_deadline = Instant::now() + Duration::from_secs(1);
    while operation_snapshot(&writer.shared)
        .is_none_or(|snapshot| snapshot.phase != OutputOperationPhase::Writing)
    {
        assert!(
            Instant::now() < phase_deadline,
            "old writer did not reach its fenced write"
        );
        std::thread::yield_now();
    }

    let mut emergency = writer.emergency(Duration::from_secs(1));
    let takeover = emergency
        .begin_operation_until("emergency inverse", Instant::now() + Duration::from_secs(1))
        .unwrap();
    drop(fence);
    let old_error = old.join().unwrap().unwrap_err();
    assert_eq!(old_error.kind(), std::io::ErrorKind::ConnectionAborted);
    assert!(!published.load(Ordering::Acquire));

    emergency.write_all(b"inverse").unwrap();
    assert_eq!(read_pty_bytes(&master, b"inverse".len()), b"inverse");
    drop(takeover);
    drop(original);
}

#[test]
fn takeover_barrier_waits_for_an_admitted_control_write_and_its_marker() {
    let (master, slave) = pty_pair();
    let writer = writer_for(slave);
    let original = writer
        .begin_operation("startup activation", Duration::from_secs(1))
        .unwrap();
    let published = Arc::new(AtomicBool::new(false));
    let thread_published = Arc::clone(&published);
    let (callback_tx, callback_rx) = std::sync::mpsc::sync_channel(1);
    let (release_tx, release_rx) = std::sync::mpsc::sync_channel(1);
    let mut old_writer = writer.clone();
    let old = std::thread::spawn(move || {
        old_writer.write_all_then(b"push", || {
            callback_tx.send(()).unwrap();
            release_rx.recv().unwrap();
            thread_published.store(true, Ordering::Release);
        })
    });
    callback_rx.recv_timeout(Duration::from_secs(1)).unwrap();

    let mut emergency = writer.emergency(Duration::from_secs(1));
    let takeover = emergency
        .begin_operation_until("emergency cleanup", Instant::now() + Duration::from_secs(1))
        .unwrap();
    let (barrier_tx, barrier_rx) = std::sync::mpsc::sync_channel(1);
    let barrier = std::thread::spawn(move || {
        let result = emergency.takeover_barrier_until(Instant::now() + Duration::from_secs(1));
        barrier_tx.send(()).unwrap();
        (emergency, result)
    });
    assert!(
        barrier_rx.recv_timeout(Duration::from_millis(20)).is_err(),
        "takeover passed the fence before the activation marker was published"
    );

    release_tx.send(()).unwrap();
    old.join().unwrap().unwrap();
    barrier_rx.recv_timeout(Duration::from_secs(1)).unwrap();
    let (mut emergency, barrier_result) = barrier.join().unwrap();
    barrier_result.unwrap();
    assert!(published.load(Ordering::Acquire));
    emergency.write_all(b"pop").unwrap();

    assert_eq!(read_pty_bytes(&master, b"pushpop".len()), b"pushpop");
    drop(takeover);
    drop(original);
}

#[test]
fn closed_pty_maps_to_definitive_broken_pipe() {
    let (master, slave) = pty_pair();
    let mut writer = writer_for(slave);
    let _operation = writer
        .begin_operation("closed PTY test", Duration::from_secs(1))
        .unwrap();
    drop(master);

    let error = writer.write_all(&vec![b'x'; 2 * 1024 * 1024]).unwrap_err();

    assert_eq!(error.kind(), std::io::ErrorKind::BrokenPipe);
    let message = error.to_string();
    assert!(
        message.contains("os error") || message.contains("poll revents"),
        "message={message}"
    );
}
