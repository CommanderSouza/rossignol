
use super::*;

#[test]
fn startup_report_deadline_covers_one_hard_window_and_retry() {
    assert_eq!(
        STARTUP_LIVENESS_REPORT_TIMEOUT,
        HARD_WATCHDOG_TIMEOUT + AMBIGUOUS_RETRY_INTERVAL
    );
}

#[test]
fn repeat_signal_can_quiesce_a_probe_and_restore_before_forced_exit_bound() {
    assert_eq!(
        HARD_EXIT_TOTAL_TIMEOUT,
        HARD_EXIT_QUERY_QUIESCE_TIMEOUT + EMERGENCY_RESTORE_TIMEOUT
    );
    assert!(HARD_EXIT_TOTAL_TIMEOUT < Duration::from_secs(2));
}

#[test]
fn vendored_unix_parser_limits_match_the_reported_policy() {
    let input = include_str!("../../crates/crossterm/src/event/source/unix/input.rs");
    for marker in [
        "const GENERIC_PENDING_IDLE: Duration = Duration::from_secs(1);",
        "const ESC_PENDING_IDLE: Duration = Duration::from_millis(100);",
        "const PASTE_PENDING_IDLE: Duration = Duration::from_secs(3);",
        "const MAX_PASTE_BYTES: usize = 16 * 1024 * 1024;",
    ] {
        assert!(
            input.contains(marker),
            "vendored parser policy drift: {marker}"
        );
    }

    assert_eq!(GENERIC_PENDING_INPUT_IDLE, Duration::from_secs(1));
    assert_eq!(ESCAPE_PENDING_INPUT_IDLE, Duration::from_millis(100));
    assert_eq!(PASTE_PENDING_INPUT_IDLE, Duration::from_secs(3));
    assert_eq!(PASTE_MAX_BYTES, 16 * 1024 * 1024);
}
