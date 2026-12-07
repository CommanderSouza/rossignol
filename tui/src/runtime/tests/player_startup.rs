use super::*;
use crate::app::{PlayerCommit, PlayerIntent};
use crate::runtime::player_delivery::{
    PendingPlayerIntents, PlayerAdmission, PlayerStartupCompletion, PlayerStartupKind,
    RuntimePlayerLifecycle, admit_ready_player_work,
};

type TestLifecycle = RuntimePlayerLifecycle<&'static str, &'static str>;

fn live_initial_lifecycle() -> TestLifecycle {
    let mut player = RuntimePlayerLifecycle::default();
    assert!(matches!(
        player.complete_start::<&'static str>(Ok(("initial-handle", "initial-guard"))),
        PlayerStartupCompletion::Ready {
            kind: PlayerStartupKind::Initial,
            restore,
        } if restore.is_empty()
    ));
    player
}

fn restart_queued_lifecycle() -> TestLifecycle {
    let mut player = live_initial_lifecycle();
    assert_eq!(
        player.request_restart(Vec::new()).0,
        PlayerRestartDecision::Start
    );
    player
}

fn starting_replacement_lifecycle() -> TestLifecycle {
    let mut player = restart_queued_lifecycle();
    assert!(player.take_restart_request());
    player
}

fn live_replacement_lifecycle() -> TestLifecycle {
    let mut player = starting_replacement_lifecycle();
    assert!(matches!(
        player.complete_start::<&'static str>(Ok(("replacement-handle", "replacement-guard"))),
        PlayerStartupCompletion::Ready {
            kind: PlayerStartupKind::Replacement,
            restore,
        } if restore.is_empty()
    ));
    player
}

fn failed_initial_lifecycle() -> TestLifecycle {
    let mut player = RuntimePlayerLifecycle::default();
    assert!(matches!(
        player.complete_start::<&'static str>(Err("initial failure")),
        PlayerStartupCompletion::Failed {
            kind: PlayerStartupKind::Initial,
            error: "initial failure",
        }
    ));
    player
}

fn failed_replacement_lifecycle() -> TestLifecycle {
    let mut player = starting_replacement_lifecycle();
    assert!(matches!(
        player.complete_start::<&'static str>(Err("replacement failure")),
        PlayerStartupCompletion::Failed {
            kind: PlayerStartupKind::Replacement,
            error: "replacement failure",
        }
    ));
    player
}

fn seek_intent(position: f64) -> Box<PlayerIntent> {
    Box::new(PlayerIntent {
        commands: vec![PlayerCmd::interactive_seek(position)],
        commit: PlayerCommit::Seek {
            optimistic_position: Some(position),
        },
        label: "seek_absolute",
    })
}

#[test]
fn lifecycle_initial_failure_closes_admission_but_still_allows_one_replacement() {
    let mut player: TestLifecycle = RuntimePlayerLifecycle::default();

    assert!(matches!(
        player.complete_start::<&'static str>(Err("mpv unavailable")),
        PlayerStartupCompletion::Failed {
            kind: PlayerStartupKind::Initial,
            error: "mpv unavailable",
        }
    ));
    assert!(matches!(player.admission(), PlayerAdmission::Closed));
    assert!(matches!(player, RuntimePlayerLifecycle::FailedInitial));

    let (decision, delivery) = player.request_restart(Vec::new());
    assert_eq!(decision, PlayerRestartDecision::Start);
    assert!(delivery.is_none());
    assert!(matches!(
        player,
        RuntimePlayerLifecycle::RestartQueued { .. }
    ));
}

#[test]
fn lifecycle_replacement_preserves_restore_order_and_ignores_duplicate_requests() {
    let mut player = live_initial_lifecycle();
    let restore = vec![
        PlayerCmd::SetVolume(10),
        PlayerCmd::SetAudioFilter("lavfi=[volume=1]".to_owned()),
        PlayerCmd::CyclePause,
    ];

    let (decision, delivery) = player.request_restart(restore);
    assert_eq!(decision, PlayerRestartDecision::Start);
    assert!(delivery.is_some_and(|result| result.is_ok()));
    assert!(matches!(
        player,
        RuntimePlayerLifecycle::RestartQueued { .. }
    ));

    let (decision, delivery) = player.request_restart(vec![PlayerCmd::SetVolume(99)]);
    assert_eq!(decision, PlayerRestartDecision::AlreadyPending);
    assert!(delivery.is_none());
    assert!(player.take_restart_request());
    assert!(matches!(
        player,
        RuntimePlayerLifecycle::StartingReplacement { .. }
    ));

    let (decision, delivery) = player.request_restart(vec![PlayerCmd::Stop]);
    assert_eq!(decision, PlayerRestartDecision::AlreadyPending);
    assert!(delivery.is_none());
    assert!(!player.take_restart_request());

    let completion =
        player.complete_start::<&'static str>(Ok(("replacement-handle", "replacement-guard")));
    let PlayerStartupCompletion::Ready {
        kind: PlayerStartupKind::Replacement,
        restore,
    } = completion
    else {
        panic!("replacement readiness must install the queued generation");
    };
    assert!(matches!(
        restore.as_slice(),
        [
            PlayerCmd::SetVolume(10),
            PlayerCmd::SetAudioFilter(filter),
            PlayerCmd::CyclePause,
        ] if filter == "lavfi=[volume=1]"
    ));
    assert!(matches!(
        player.admission(),
        PlayerAdmission::Live(handle) if *handle == "replacement-handle"
    ));
    assert!(matches!(player, RuntimePlayerLifecycle::LiveReplacement(_)));
}

#[test]
fn lifecycle_shutdown_absorbs_every_owner_phase() {
    let mut shutdown = RuntimePlayerLifecycle::default();
    shutdown.begin_shutdown();
    let states = vec![
        ("starting_initial", RuntimePlayerLifecycle::default()),
        ("live_initial", live_initial_lifecycle()),
        ("failed_initial", failed_initial_lifecycle()),
        ("restart_queued", restart_queued_lifecycle()),
        ("starting_replacement", starting_replacement_lifecycle()),
        ("live_replacement", live_replacement_lifecycle()),
        ("failed_replacement", failed_replacement_lifecycle()),
        ("shutdown", shutdown),
    ];

    for (phase, mut player) in states {
        player.begin_shutdown();
        player.begin_shutdown();
        assert!(
            matches!(player, RuntimePlayerLifecycle::Shutdown),
            "phase {phase} did not enter shutdown"
        );
        assert!(matches!(player.admission(), PlayerAdmission::Closed));
        assert!(player.handle().is_none());
        assert_eq!(
            player.request_restart(vec![PlayerCmd::Stop]).0,
            PlayerRestartDecision::Suppressed,
            "phase {phase} admitted a restart after shutdown"
        );
        assert!(!player.take_restart_request());
        assert!(matches!(
            player.complete_start::<&'static str>(Ok(("late-handle", "late-guard"))),
            PlayerStartupCompletion::Discarded
        ));
        assert!(matches!(
            player.complete_start::<&'static str>(Err("late failure")),
            PlayerStartupCompletion::Discarded
        ));
        assert!(matches!(player, RuntimePlayerLifecycle::Shutdown));
    }
}

#[test]
fn startup_failure_rejects_the_deferred_intent_without_state_commit() {
    let mut app = App::new(50);
    let epoch = app.playback.position_epoch;
    let mut pending = PendingPlayerIntents::default();
    assert!(pending.push(seek_intent(10.0)).is_ok());
    assert!(reject_pending_player_intents(&mut pending, &mut app).is_empty());

    assert_eq!(app.playback.time_pos, None);
    assert_eq!(app.playback.position_epoch, epoch);
    assert_eq!(pending.len(), 0);
    assert_eq!(pending.command_count(), 0);
}

#[tokio::test]
async fn ready_player_admission_commits_once() {
    let (tx, mut rx) = tokio::sync::mpsc::channel(4);
    let player = PlayerHandle::test_handle(tx);
    let mut app = App::new(50);
    let epoch = app.playback.position_epoch;
    let mut pending = PendingPlayerIntents::default();
    assert!(pending.push(seek_intent(42.0)).is_ok());

    let intent = pending.drain().pop().expect("one deferred intent");
    assert!(admit_player_intent(&player, &mut app, intent).is_empty());

    assert!(matches!(
        rx.recv().await,
        Some(PlayerCmd::SeekAbsolute {
            seconds: position,
            precision: crate::player::SeekPrecision::InteractiveFast,
        })
            if (position - 42.0).abs() < f64::EPSILON
    ));
    assert_eq!(app.playback.time_pos, Some(42.0));
    assert_eq!(app.playback.position_epoch, epoch + 1);
}

#[test]
fn pre_ready_intent_does_not_commit() {
    let app = App::new(50);
    let epoch = app.playback.position_epoch;
    let mut pending = PendingPlayerIntents::default();

    assert!(matches!(
        pending.push(seek_intent(42.0)),
        Ok(DeliveryReceipt::Deferred)
    ));

    assert_eq!(app.playback.time_pos, None);
    assert_eq!(app.playback.position_epoch, epoch);
    assert_eq!(pending.len(), 1);
    assert_eq!(pending.command_count(), 1);
}

#[tokio::test]
async fn recovery_restore_batch_reaches_player_before_deferred_user_intent() {
    let (tx, mut rx) = tokio::sync::mpsc::channel(1);
    let player = PlayerHandle::test_handle(tx);
    let restore = vec![
        PlayerCmd::load("https://example.invalid/recovered"),
        PlayerCmd::SetAudioFilter("lavfi=[volume=1]".to_owned()),
    ];
    let mut app = App::new(50);
    let mut pending = PendingPlayerIntents::default();
    assert!(pending.push(seek_intent(15.0)).is_ok());

    assert!(admit_ready_player_work(&player, &mut app, restore, &mut pending).is_empty());
    assert_eq!(pending.len(), 0);

    assert!(matches!(
        rx.recv().await,
        Some(PlayerCmd::Load(url)) if url == "https://example.invalid/recovered"
    ));
    assert!(matches!(
        rx.recv().await,
        Some(PlayerCmd::SetAudioFilter(filter)) if filter == "lavfi=[volume=1]"
    ));
    assert!(matches!(
        rx.recv().await,
        Some(PlayerCmd::SeekAbsolute { seconds: position, .. })
            if (position - 15.0).abs() < f64::EPSILON
    ));
}
