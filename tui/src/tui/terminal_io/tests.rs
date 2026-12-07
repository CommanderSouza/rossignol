use std::io::Write as _;
use std::time::{Duration, Instant};

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::fd::OwnedFd;
use rustix::fs::{CWD, Mode, OFlags, fcntl_getfl, fcntl_setfl, openat};
use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};

use super::{TerminalWriter, new_shared, reopen_tty_output_at, reopen_tty_output_for};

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
