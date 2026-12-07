use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;

use crate::app::{App, Msg, PlayerMsg};

use super::*;

#[test]
fn normal_quit_requests_owner_exit_without_an_external_signal() {
    let mut app = App::new(50);
    let shutdown = player::lifetime::ShutdownLatch::new();

    assert!(!owner_exit_requested(&app, &shutdown));
    app.should_quit = true;
    assert!(owner_exit_requested(&app, &shutdown));
}

#[tokio::test]
async fn quit_during_player_startup_aborts_and_reaps_the_producer() {
    struct DropFlag(Arc<AtomicBool>);

    impl Drop for DropFlag {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }

    let future_dropped = Arc::new(AtomicBool::new(false));
    let future_completed = Arc::new(AtomicBool::new(false));
    let (started_tx, started_rx) = tokio::sync::oneshot::channel();
    let (release_tx, release_rx) = tokio::sync::oneshot::channel();
    let drop_flag = Arc::clone(&future_dropped);
    let completed = Arc::clone(&future_completed);
    let mut startup = spawn_player_startup(async move {
        let _drop_flag = DropFlag(drop_flag);
        let _ = started_tx.send(());
        let _ = release_rx.await;
        completed.store(true, Ordering::SeqCst);
        Err("late player startup".to_owned())
    });

    started_rx.await.expect("startup future entered");
    startup.cancel_and_join().await;

    assert!(future_dropped.load(Ordering::SeqCst));
    assert!(!future_completed.load(Ordering::SeqCst));
    assert!(startup.ready_rx.is_none());
    assert!(startup.task.is_none());
    assert!(release_tx.send(()).is_err());
}

#[test]
fn coalesced_local_inputs_drain_navigation_and_defer_non_coalesceable_events() {
    use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};

    let mut app = App::new(100);
    let mut translator = event::Translator::default();
    let mut deferred = None;
    let mut queue = VecDeque::from(vec![
        Event::Key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE)),
        Event::Key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE)),
        Event::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
        Event::Key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE)),
    ]);

    let first = Msg::Key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
    let batch = drain_coalesced_local_inputs(
        &first,
        &mut || queue.pop_front(),
        &mut translator,
        (1, 1),
        &mut app,
        &mut deferred,
    );

    assert_eq!(batch.len(), 2, "two adjacent Down keys should coalesce");
    assert!(
        matches!(deferred, Some(Msg::Key(k)) if k.code == KeyCode::Enter),
        "Enter must stop coalescing and be preserved for the next turn"
    );
    assert_eq!(
        queue.len(),
        1,
        "events after Enter must remain untouched in the channel"
    );
}

#[tokio::test]
async fn delayed_200ms_first_poll_advances_exactly_one_frame() {
    let first_due = tokio::time::Instant::now() - Duration::from_millis(200);
    let mut interval = anim_interval_at(first_due, 30);
    let mut app = App::new(100);

    let delivered_due = interval.tick().await;
    assert_eq!(delivered_due, first_due);
    app.update(Msg::AnimTick);

    assert_eq!(
        app.anim_frame(),
        1,
        "missed deadlines are never batch-applied"
    );
}

#[test]
fn only_adjacent_time_and_cache_messages_share_an_owner_turn() {
    let first = Msg::Player(PlayerMsg::TimePos(7.0));
    let mut adjacent = BufferedWorkerEvents::default();
    adjacent.extend([RuntimeEvent::App(Msg::Player(PlayerMsg::CacheTime(Some(
        9.0,
    ))))]);
    assert!(matches!(
        take_adjacent_player_progress_pair(&first, &mut adjacent, |_| true),
        Some(Msg::Player(PlayerMsg::CacheTime(Some(9.0))))
    ));
    assert!(adjacent.pop_front().is_none());

    let mut intervening = BufferedWorkerEvents::default();
    intervening.extend([
        RuntimeEvent::App(Msg::Player(PlayerMsg::Duration(Some(180.0)))),
        RuntimeEvent::App(Msg::Player(PlayerMsg::CacheTime(Some(9.0)))),
    ]);
    assert!(take_adjacent_player_progress_pair(&first, &mut intervening, |_| true).is_none());
    assert!(matches!(
        intervening.pop_front(),
        Some(RuntimeEvent::App(Msg::Player(PlayerMsg::Duration(Some(
            180.0
        )))))
    ));

    let reverse = Msg::Player(PlayerMsg::CacheTime(Some(9.0)));
    let mut adjacent = BufferedWorkerEvents::default();
    adjacent.extend([RuntimeEvent::App(Msg::Player(PlayerMsg::TimePos(7.0)))]);
    assert!(matches!(
        take_adjacent_player_progress_pair(&reverse, &mut adjacent, |_| true),
        Some(Msg::Player(PlayerMsg::TimePos(7.0)))
    ));
}
