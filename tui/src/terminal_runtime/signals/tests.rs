
use super::run_hard_exit_restore_until;
use std::time::{Duration, Instant};

#[test]
fn hard_exit_restore_wait_is_bounded_even_when_termios_never_returns_in_time() {
    let started = Instant::now();
    let completed = run_hard_exit_restore_until(started + Duration::from_millis(100), || {
        std::thread::sleep(Duration::from_millis(500))
    });
    assert!(!completed);
    assert!(
        started.elapsed() < Duration::from_millis(350),
        "repeat-signal restore exceeded its hard-exit budget"
    );
}
