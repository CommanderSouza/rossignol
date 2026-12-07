use super::*;

fn reserve_next(state: &mut DispatchState) -> u64 {
    reserve_published_file_generation(state, 0)
}

#[test]
fn actor_fifo_reservations_match_two_queued_load_admissions() {
    let mut state = DispatchState::default();
    let load_b = reserve_next(&mut state);
    let load_c = reserve_next(&mut state);
    assert_eq!((load_b, load_c), (1, 2));
    assert_eq!(state.admitted_file_generation, 2);
    assert_eq!(state.issued_file_generation, 0);
}

#[test]
fn actor_inherits_owner_generation_then_wrapping_adds() {
    let mut state = DispatchState::default();
    inherit_owner_file_generation(&mut state, 5);
    assert_eq!(state.admitted_file_generation, 5);
    assert_eq!(state.issued_file_generation, 5);
    assert_eq!(reserve_next(&mut state), 6);
}

#[test]
fn stale_published_generation_cannot_move_the_actor_backward() {
    let mut state = DispatchState {
        issued_file_generation: 5,
        admitted_file_generation: 6,
        ..DispatchState::default()
    };

    assert_eq!(reserve_published_file_generation(&mut state, 4), 7);
    assert_eq!(state.admitted_file_generation, 7);
    assert_eq!(
        state.issued_file_generation, 5,
        "reserving a local successor must not claim it was already issued"
    );
}
