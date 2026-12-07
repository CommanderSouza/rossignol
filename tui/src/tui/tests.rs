use std::cell::RefCell;
use std::io::{self, Write};
use std::sync::atomic::AtomicU8;
use std::sync::{Arc, Mutex};

use super::{
    ACTIVE_KEYBOARD_KITTY, ACTIVE_KEYBOARD_NONE, PanicSafeBufWriter, disable_keyboard_input_with,
    select_keyboard_input_mode,
};
use super::{enable_kitty_keyboard_with_state, restore_terminal_state_with, run_bounded_restore};
use crate::terminal_keyboard::{KeyboardInputMode, KeyboardInputPlan};

#[test]
fn keyboard_negotiation_prefers_kitty_and_uses_win32_only_as_fallback() {
    let calls = RefCell::new(Vec::new());
    let mode = select_keyboard_input_mode(
        KeyboardInputPlan::for_test(true, true),
        || {
            calls.borrow_mut().push("probe");
            true
        },
        || {
            calls.borrow_mut().push("kitty");
            true
        },
        || {
            calls.borrow_mut().push("win32");
            true
        },
    );
    assert_eq!(mode, KeyboardInputMode::Kitty);
    assert_eq!(*calls.borrow(), ["probe", "kitty"]);

    calls.borrow_mut().clear();
    let mode = select_keyboard_input_mode(
        KeyboardInputPlan::for_test(true, true),
        || {
            calls.borrow_mut().push("probe");
            false
        },
        || {
            calls.borrow_mut().push("kitty");
            true
        },
        || {
            calls.borrow_mut().push("win32");
            true
        },
    );
    assert_eq!(mode, KeyboardInputMode::Win32Input);
    assert_eq!(*calls.borrow(), ["probe", "win32"]);

    calls.borrow_mut().clear();
    let mode = select_keyboard_input_mode(
        KeyboardInputPlan::for_test(true, true),
        || {
            calls.borrow_mut().push("probe");
            true
        },
        || {
            calls.borrow_mut().push("kitty");
            false
        },
        || {
            calls.borrow_mut().push("win32");
            true
        },
    );
    assert_eq!(mode, KeyboardInputMode::Win32Input);
    assert_eq!(*calls.borrow(), ["probe", "kitty", "win32"]);
}

#[test]
fn active_restore_writes_all_terminal_controls_around_raw_mode_restore() {
    let keyboard = AtomicU8::new(ACTIVE_KEYBOARD_KITTY);
    let mut output = Vec::new();
    let mut raw_mode_disabled = false;
    restore_terminal_state_with(&keyboard, &mut output, true, || {
        raw_mode_disabled = true;
        Ok(())
    })
    .unwrap();
    assert!(raw_mode_disabled);
    assert_eq!(keyboard.load(std::sync::atomic::Ordering::Acquire), 0);
    let output = String::from_utf8(output).unwrap();
    for sequence in
        "\x1b[<1u|\x1b[?2026l|\x1b[?1004l|\x1b[?2004l|\x1b[?1000l|\x1b[?25h|\x1b[?1049l".split('|')
    {
        assert!(
            output.contains(sequence),
            "missing {sequence:?} in {output:?}"
        );
    }
}

// Asserts the Kitty push/pop bytes directly. On Windows the console, not the writer, decides
// between ANSI bytes and the winapi fallback, and the legacy console reports the pop as
// Unsupported, so those byte assertions only describe Unix behavior.
#[test]
fn failed_keyboard_enable_flush_keeps_the_marker_for_restore() {
    struct FlushFailWriter {
        bytes: Vec<u8>,
        fail_flush: bool,
    }
    impl Write for FlushFailWriter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.bytes.extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            if self.fail_flush {
                Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "synthetic flush deadline",
                ))
            } else {
                Ok(())
            }
        }
    }
    let active = AtomicU8::new(ACTIVE_KEYBOARD_NONE);
    let mut output = FlushFailWriter {
        bytes: Vec::new(),
        fail_flush: true,
    };
    assert!(!enable_kitty_keyboard_with_state(&active, &mut output));
    assert_eq!(
        active.load(std::sync::atomic::Ordering::Acquire),
        ACTIVE_KEYBOARD_KITTY
    );

    output.fail_flush = false;
    disable_keyboard_input_with(&active, &mut output).unwrap();
    let bytes = String::from_utf8(output.bytes).unwrap();
    assert!(bytes.contains("\x1b[>7u"), "missing Kitty push: {bytes:?}");
    assert!(bytes.contains("\x1b[<1u"), "missing Kitty pop: {bytes:?}");
}

#[test]
fn restore_reports_output_failure_but_still_attempts_raw_mode_and_later_controls() {
    struct FailingWriter {
        attempts: usize,
    }

    impl Write for FailingWriter {
        fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
            self.attempts += 1;
            Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "synthetic bounded restore timeout",
            ))
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    let keyboard = AtomicU8::new(ACTIVE_KEYBOARD_KITTY);
    let mut output = FailingWriter { attempts: 0 };
    let mut raw_mode_attempted = false;
    let error = restore_terminal_state_with(&keyboard, &mut output, true, || {
        raw_mode_attempted = true;
        Ok(())
    })
    .unwrap_err();

    assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    assert!(raw_mode_attempted);
    assert_eq!(
        keyboard.load(std::sync::atomic::Ordering::Acquire),
        ACTIVE_KEYBOARD_KITTY,
        "a failed control write must preserve the cleanup obligation"
    );
    assert!(
        output.attempts >= 6,
        "restore stopped after its first failed control write"
    );
}

#[test]
fn raw_mode_restore_cannot_hold_the_caller_past_its_wall_clock_budget() {
    // The contract is that the caller returns without waiting for the worker, so the two
    // durations only need to be far enough apart to tell those cases apart. They used to be
    // 200 ms and a 150 ms assertion, which left 50 ms for thread spawn plus a channel wait to
    // land in — under load on a shared CI runner that slipped and failed the test. Keep the
    // budget small and move the worker far away instead: passing still proves the caller did
    // not wait for it, with room for a scheduler that is not paying attention.
    const WORKER: std::time::Duration = std::time::Duration::from_secs(4);
    const CALLER_LIMIT: std::time::Duration = std::time::Duration::from_secs(2);

    let started = std::time::Instant::now();
    let error = run_bounded_restore(
        "synthetic blocked raw-mode restore",
        std::time::Duration::from_millis(25),
        || {
            std::thread::sleep(WORKER);
            Ok(())
        },
    )
    .unwrap_err();

    assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    assert!(
        started.elapsed() < CALLER_LIMIT,
        "bounded restore waited for its blocked worker: returned after {:?}",
        started.elapsed()
    );
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct WriteStats {
    bytes: Vec<u8>,
    write_calls: usize,
    flush_calls: usize,
}

/// Models the writer directly underneath `BufWriter` and records only non-empty writes. In
/// production these are entries into stdout's shared writer; any further syscall batching is
/// an implementation detail of `Stdout` rather than an invariant asserted by these tests.
#[derive(Clone, Default)]
struct CountingWriter(Arc<Mutex<WriteStats>>);

impl CountingWriter {
    fn snapshot(&self) -> WriteStats {
        self.0.lock().unwrap().clone()
    }
}

impl Write for CountingWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if !buf.is_empty() {
            let mut stats = self.0.lock().unwrap();
            stats.bytes.extend_from_slice(buf);
            stats.write_calls += 1;
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.lock().unwrap().flush_calls += 1;
        Ok(())
    }
}

#[test]
fn panic_safe_buffered_writer_flushes_pending_bytes_on_normal_drop() {
    let sink = CountingWriter::default();
    {
        let mut writer = PanicSafeBufWriter::new(sink.clone());
        writer.write_all(b"normal remainder").unwrap();
        assert_eq!(sink.snapshot(), WriteStats::default());
    }

    let stats = sink.snapshot();
    assert_eq!(stats.bytes, b"normal remainder");
    assert_eq!(stats.write_calls, 1);
}

#[test]
fn panic_safe_buffered_writer_discards_pending_bytes_during_unwind() {
    let sink = CountingWriter::default();
    let panic_sink = sink.clone();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        let mut writer = PanicSafeBufWriter::new(panic_sink.clone());
        writer.write_all(b"panic remainder").unwrap();
        assert_eq!(panic_sink.snapshot(), WriteStats::default());
        panic!("exercise panic-safe writer drop");
    }));

    assert!(result.is_err());
    assert_eq!(sink.snapshot(), WriteStats::default());
}
