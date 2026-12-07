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
