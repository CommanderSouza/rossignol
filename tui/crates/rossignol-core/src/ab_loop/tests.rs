
use super::*;

#[test]
fn cycle_progresses_off_to_a_to_active_to_off() {
    let s0 = AbLoopState::Off;
    let t1 = s0
        .transition(AbLoopAction::Cycle, 30.0, Some(180.0))
        .unwrap();
    assert_eq!(t1.state, AbLoopState::PointA { a_secs: 30.0 });
    assert_eq!(t1.seek_to, None);

    let t2 = t1
        .state
        .transition(AbLoopAction::Cycle, 65.5, Some(180.0))
        .unwrap();
    assert_eq!(
        t2.state,
        AbLoopState::Active {
            a_secs: 30.0,
            b_secs: 65.5
        }
    );
    assert_eq!(t2.seek_to, None);

    let t3 = t2
        .state
        .transition(AbLoopAction::Cycle, 42.0, Some(180.0))
        .unwrap();
    assert_eq!(t3.state, AbLoopState::Off);
    assert_eq!(t3.seek_to, None);
}

#[test]
fn reversed_b_before_a_normalizes_and_short_span_refuses() {
    let a = AbLoopState::PointA { a_secs: 60.0 };
    let short = a.transition(AbLoopAction::Cycle, 60.2, Some(180.0));
    assert_eq!(short, Err(AbLoopRefusal::SpanTooShort));

    let swapped = a
        .transition(AbLoopAction::Cycle, 40.0, Some(180.0))
        .unwrap();
    assert_eq!(
        swapped.state,
        AbLoopState::Active {
            a_secs: 40.0,
            b_secs: 60.0
        }
    );
    assert_eq!(swapped.seek_to, None);
}

#[test]
fn explicit_b_behind_playhead_requests_seek_to_a() {
    let a = AbLoopState::PointA { a_secs: 10.0 };
    let t = a
        .transition(
            AbLoopAction::SetB {
                seconds: Some(25.0),
            },
            50.0,
            Some(180.0),
        )
        .unwrap();
    assert_eq!(
        t.state,
        AbLoopState::Active {
            a_secs: 10.0,
            b_secs: 25.0
        }
    );
    assert_eq!(t.seek_to, Some(10.0));
}

#[test]
fn set_b_without_a_refuses_and_set_a_past_b_resets_to_point_a() {
    assert_eq!(
        AbLoopState::Off.transition(
            AbLoopAction::SetB {
                seconds: Some(20.0)
            },
            10.0,
            None
        ),
        Err(AbLoopRefusal::MissingPointA)
    );
    let active = AbLoopState::Active {
        a_secs: 10.0,
        b_secs: 30.0,
    };
    let moved_past = active
        .transition(
            AbLoopAction::SetA {
                seconds: Some(40.0),
            },
            40.0,
            Some(180.0),
        )
        .unwrap();
    assert_eq!(moved_past.state, AbLoopState::PointA { a_secs: 40.0 });
}

#[test]
fn clear_is_idempotent_and_invalid_points_refuse() {
    assert_eq!(
        AbLoopState::Off
            .transition(AbLoopAction::Clear, 0.0, None)
            .unwrap()
            .state,
        AbLoopState::Off
    );
    assert_eq!(
        AbLoopState::Off.transition(
            AbLoopAction::SetA {
                seconds: Some(-1.0)
            },
            0.0,
            None
        ),
        Err(AbLoopRefusal::InvalidPosition)
    );
    assert_eq!(
        AbLoopState::Off.transition(
            AbLoopAction::SetA {
                seconds: Some(f64::NAN)
            },
            0.0,
            None
        ),
        Err(AbLoopRefusal::InvalidPosition)
    );
}

#[test]
fn loop_wrap_detects_backward_jump_only_while_active() {
    let active = AbLoopState::Active {
        a_secs: 30.0,
        b_secs: 45.0,
    };
    assert!(active.is_loop_wrap(Some(44.8), 30.1));
    assert!(!active.is_loop_wrap(Some(35.0), 35.5));
    assert!(!active.is_loop_wrap(Some(35.0), 34.9));
    assert!(!active.is_loop_wrap(None, 30.1));
    assert!(!AbLoopState::Off.is_loop_wrap(Some(44.8), 30.1));
    assert!(!AbLoopState::PointA { a_secs: 30.0 }.is_loop_wrap(Some(44.8), 30.1));
}
