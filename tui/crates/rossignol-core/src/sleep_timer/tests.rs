
use super::*;

fn t0() -> Instant {
    Instant::now()
}

#[test]
fn armed_clamps_minutes_to_ceiling() {
    let timer = SleepTimer::armed(t0(), SLEEP_MAX_MINUTES + 500, 0);
    assert!(
        timer
            .remaining_secs(t0())
            .is_some_and(|s| s <= 60 * 60 * 12)
    );
}

#[test]
fn zero_fade_fires_without_steps() {
    let mut timer = SleepTimer::armed(t0(), 1, 0);
    assert_eq!(timer.advance(t0(), 80), SleepStep::Idle);
    let at_deadline = timer.deadline;
    assert_eq!(timer.advance(at_deadline, 80), SleepStep::Fired);
    assert_eq!(timer.pre_fade_volume, None);
}

#[test]
fn fade_descends_then_fires_with_restore_volume() {
    let now = t0();
    let mut timer = SleepTimer::armed(now, 1, 10);
    // Just before the fade window: idle.
    let before = timer.deadline - timer.fade - Duration::from_millis(1);
    assert_eq!(timer.advance(before, 100), SleepStep::Idle);
    // First fade tick records the pre-fade volume and steps down.
    let mut seen = Vec::new();
    for i in 0..12 {
        let now = timer.deadline - timer.fade + Duration::from_secs(i);
        match timer.advance(now, 100) {
            SleepStep::Volume(v) => seen.push(v),
            SleepStep::Fired => break,
            SleepStep::Idle => {}
        }
    }
    assert_eq!(timer.pre_fade_volume, Some(100));
    assert!(
        seen.windows(2).all(|w| w[0] >= w[1]),
        "fade must descend: {seen:?}"
    );
    // The final audible step lands one tick above zero; the pause at the deadline is the
    // completion of the fade.
    assert!(
        seen.last().is_some_and(|v| *v <= 11),
        "final step: {seen:?}"
    );
    assert_eq!(timer.advance(timer.deadline, 0), SleepStep::Fired);
}

#[test]
fn manual_volume_change_cancels_fade_but_keeps_deadline() {
    let now = t0();
    let mut timer = SleepTimer::armed(now, 1, 10);
    let fade_start = timer.deadline - timer.fade;
    let first = match timer.advance(fade_start, 100) {
        SleepStep::Volume(v) => v,
        other => panic!("expected a volume step, got {other:?}"),
    };
    // The owner moved volume by hand between ticks: fade cancels, deadline stays.
    let _ = first;
    assert_eq!(
        timer.advance(fade_start + Duration::from_secs(2), 55),
        SleepStep::Idle
    );
    assert!(!timer.fading);
    assert_eq!(timer.pre_fade_volume, None);
    assert_eq!(timer.advance(timer.deadline, 55), SleepStep::Fired);
}

#[test]
fn remaining_secs_counts_down_and_ends() {
    let now = t0();
    let timer = SleepTimer::armed(now, 1, 0);
    assert_eq!(timer.remaining_secs(now), Some(60));
    assert_eq!(
        timer.remaining_secs(now + Duration::from_secs(30)),
        Some(30)
    );
    assert_eq!(timer.remaining_secs(timer.deadline), Some(0));
    assert_eq!(
        timer.remaining_secs(timer.deadline + Duration::from_secs(1)),
        None
    );
}
