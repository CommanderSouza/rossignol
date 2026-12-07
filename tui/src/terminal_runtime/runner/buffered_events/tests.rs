
use super::*;

#[test]
fn generation_is_rechecked_after_an_earlier_buffered_turn() {
    let mut buffered = BufferedWorkerEvents::default();
    buffered.extend([
        RuntimeEvent::App(crate::app::Msg::Noop),
        RuntimeEvent::Player(crate::player::PlayerEvent::file_scoped(
            1,
            crate::player::PlayerEvent::TimePos(17.0),
        )),
    ]);
    let mut current_generation = 1;

    assert!(matches!(
        buffered.pop_current(|event| event.file_generation() == Some(current_generation)),
        Some(RuntimeEvent::App(crate::app::Msg::Noop))
    ));
    // The first buffered reducer turn admitted a new file before the next buffered turn.
    current_generation = 2;
    assert!(
        buffered
            .pop_current(|event| event.file_generation() == Some(current_generation))
            .is_none(),
        "the old file event must retain its generation and be rejected"
    );
}
