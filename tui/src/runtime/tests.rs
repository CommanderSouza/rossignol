use super::player_delivery::PendingPlayerCmds;
use super::*;

mod coalescing;
mod downloads;
mod persistence;
mod player_startup;
mod task_set;

fn on_demand_load(url: &str) -> PlayerCmd {
    PlayerCmd::load(url)
}

#[test]
fn pending_player_cmds_preserve_active_player_barriers_and_order() {
    let mut pending = PendingPlayerCmds::default();
    assert_eq!(
        pending.push(PlayerCmd::SetVolume(10)),
        Ok(DeliveryReceipt::Deferred)
    );
    assert_eq!(
        pending.push(PlayerCmd::SetProperty {
            name: "speed".to_owned(),
            value: serde_json::json!(1.2),
        }),
        Ok(DeliveryReceipt::Deferred)
    );
    assert_eq!(
        pending.push(PlayerCmd::SetVolume(30)),
        Ok(DeliveryReceipt::Deferred)
    );
    assert_eq!(
        pending.push(on_demand_load("https://example.invalid/old")),
        Ok(DeliveryReceipt::Deferred)
    );
    assert_eq!(
        pending.push(PlayerCmd::CyclePause),
        Ok(DeliveryReceipt::Deferred)
    );
    assert_eq!(
        pending.push(on_demand_load("https://example.invalid/new")),
        Ok(DeliveryReceipt::Deferred)
    );
    assert_eq!(
        pending.push(PlayerCmd::SeekRelative(2.0)),
        Ok(DeliveryReceipt::Deferred)
    );
    assert!(matches!(
        pending.push(PlayerCmd::SeekRelative(3.0)),
        Ok(DeliveryReceipt::Coalesced {
            replaced_existing: true,
            ..
        })
    ));
    assert!(matches!(
        pending.push(PlayerCmd::interactive_seek(12.0)),
        Ok(DeliveryReceipt::Coalesced { .. })
    ));
    assert_eq!(
        pending.push(PlayerCmd::CyclePause),
        Ok(DeliveryReceipt::Deferred)
    );
    assert!(matches!(
        pending.push(PlayerCmd::CyclePause),
        Ok(DeliveryReceipt::Coalesced { .. })
    ));

    let drained = pending.drain();

    assert_eq!(drained.len(), 7);
    assert!(matches!(drained[0], PlayerCmd::SetVolume(10)));
    assert!(matches!(
        &drained[1],
        PlayerCmd::SetProperty { name, value }
            if name == "speed" && value == &serde_json::json!(1.2)
    ));
    assert!(matches!(drained[2], PlayerCmd::SetVolume(30)));
    assert!(matches!(
        &drained[3],
        PlayerCmd::Load(url) if url == "https://example.invalid/old"
    ));
    assert!(matches!(drained[4], PlayerCmd::CyclePause));
    assert!(matches!(
        &drained[5],
        PlayerCmd::Load(url) if url == "https://example.invalid/new"
    ));
    assert!(matches!(
        drained[6],
        PlayerCmd::SeekAbsolute {
            seconds: value,
            precision: crate::player::SeekPrecision::InteractiveFast,
        } if (value - 12.0).abs() < f64::EPSILON
    ));
}

#[test]
fn pending_player_cmds_cap_rejects_without_evicting_admitted_commands() {
    let mut pending = PendingPlayerCmds::default();
    assert_eq!(
        pending.push(on_demand_load("https://example.invalid/current")),
        Ok(DeliveryReceipt::Deferred)
    );
    for _ in 0..(PENDING_PLAYER_CMDS_MAX - 1) {
        assert_eq!(pending.push(PlayerCmd::Stop), Ok(DeliveryReceipt::Deferred));
    }
    assert_eq!(pending.push(PlayerCmd::Stop), Err(DeliveryError::Saturated));

    assert_eq!(pending.len(), PENDING_PLAYER_CMDS_MAX);
    let drained = pending.drain();
    assert!(matches!(
        &drained[0],
        PlayerCmd::Load(url) if url == "https://example.invalid/current"
    ));
    assert!(
        drained[1..]
            .iter()
            .all(|cmd| matches!(cmd, PlayerCmd::Stop))
    );
}

#[test]
fn rejected_eq_and_normalize_controls_keep_session_audio_state() {
    fn key(code: crossterm::event::KeyCode, modifiers: crossterm::event::KeyModifiers) -> Msg {
        Msg::Key(crossterm::event::KeyEvent {
            code,
            modifiers,
            kind: crossterm::event::KeyEventKind::Press,
            state: crossterm::event::KeyEventState::NONE,
        })
    }

    let mut app = App::new(50);
    app.dropdowns.eq_open = true;
    app.dropdowns.streaming_open = true;
    app.dropdowns.search_source_open = true;
    let mut cmds = app.update(key(
        crossterm::event::KeyCode::Char('e'),
        crossterm::event::KeyModifiers::NONE,
    ));
    assert_eq!(app.audio.preset, crate::eq::EqPreset::Flat);
    assert!(app.dropdowns.eq_open);
    assert!(app.dropdowns.streaming_open);
    assert!(app.dropdowns.search_source_open);
    assert!(matches!(
        cmds.as_slice(),
        [cmd] if matches!(
            cmd.player_command(),
            Some(PlayerCmd::SetAudioFilter(filter)) if filter.contains("equalizer")
        )
    ));
    let crate::app::Cmd::PlayerControl(crate::app::PlayerControl::Intent(intent)) =
        cmds.pop().expect("EQ intent")
    else {
        panic!("expected EQ player intent");
    };
    assert!(settle_player_intent(&mut app, *intent, Err(DeliveryError::Busy)).is_empty());
    assert_eq!(app.audio.preset, crate::eq::EqPreset::Flat);
    assert_eq!(app.audio.bands, [0.0; crate::eq::BANDS]);
    assert!(app.dropdowns.eq_open);
    assert!(app.dropdowns.streaming_open);
    assert!(app.dropdowns.search_source_open);

    let mut app = App::new(50);
    let mut cmds = app.update(key(
        crossterm::event::KeyCode::Char('N'),
        crossterm::event::KeyModifiers::SHIFT,
    ));
    assert!(!app.audio.normalize);
    assert!(matches!(
        cmds.as_slice(),
        [cmd] if matches!(
            cmd.player_command(),
            Some(PlayerCmd::SetAudioFilter(filter)) if filter.contains("dynaudnorm")
        )
    ));
    let crate::app::Cmd::PlayerControl(crate::app::PlayerControl::Intent(intent)) =
        cmds.pop().expect("normalize intent")
    else {
        panic!("expected normalize player intent");
    };
    assert!(settle_player_intent(&mut app, *intent, Err(DeliveryError::Closed)).is_empty());
    assert!(!app.audio.normalize);
    assert_eq!(app.config.normalize, None);
}

#[test]
fn rejected_mouse_seek_intent_clears_preview_without_committing_position() {
    let mut app = App::new(50);
    app.mode = crate::app::Mode::Player;
    app.playback.duration = Some(200.0);
    app.hits.set_seekbar_rect(ratatui::layout::Rect {
        x: 0,
        y: 5,
        width: 100,
        height: 1,
    });
    let press = app.update(crate::app::Msg::MouseClick {
        col: 25,
        row: 5,
        multi: false,
    });
    assert!(press.is_empty());
    let mut cmds = app.update(crate::app::Msg::MouseLeftUp);
    let crate::app::Cmd::PlayerControl(crate::app::PlayerControl::Intent(intent)) =
        cmds.pop().expect("mouse seek intent")
    else {
        panic!("expected a player intent");
    };

    assert!(settle_player_intent(&mut app, *intent, Err(DeliveryError::Busy)).is_empty());
    assert_eq!(app.playback.time_pos, None);
    assert_eq!(app.seekbar_preview_target(), None);
    assert!(
        app.update(crate::app::Msg::MouseDrag { col: 25, row: 9 })
            .is_empty()
    );
}

#[test]
fn actor_rejection_releases_optimistic_ui_guards() {
    let mut app = App::new(50);

    app.lyrics.loading = true;
    assert!(recover_actor_rejection(&mut app, ActorRejectionRecovery::Lyrics).is_none());
    assert!(!app.lyrics.loading);

    app.art.loading = true;
    assert!(recover_actor_rejection(&mut app, ActorRejectionRecovery::Artwork).is_none());
    assert!(!app.art.loading);

    app.ai.thinking = true;
    assert!(recover_actor_rejection(&mut app, ActorRejectionRecovery::AiTurn).is_none());
    assert!(!app.ai.thinking);

    app.streaming.feedback_in_flight = true;
    assert!(recover_actor_rejection(&mut app, ActorRejectionRecovery::AiFeedback).is_none());
    assert!(!app.streaming.feedback_in_flight);
    assert!(app.dirty);
}

#[test]
fn runtime_event_to_msg_validates_resolver_urls_and_side_channels() {
    let msg = Msg::from(RuntimeEvent::Resolver(
        crate::resolver::ResolverEvent::Resolved {
            video_id: crate::ids::VideoId::from("v1"),
            stream_url: crate::ids::StreamUrl::from("https://rr1---sn.test/video.m4a"),
            purpose: crate::resolver::ResolvePurpose::Prefetch,
        },
    ));
    assert!(matches!(
        msg,
        Msg::Streaming(StreamingMsg::Resolved {
            video_id,
            stream_url,
            self_heal: false,
        }) if video_id == "v1" && stream_url.starts_with("https://")
    ));

    let msg = Msg::from(RuntimeEvent::Resolver(
        crate::resolver::ResolverEvent::Resolved {
            video_id: crate::ids::VideoId::from("heal"),
            stream_url: crate::ids::StreamUrl::from("https://rr1---sn.test/healed.m4a"),
            purpose: crate::resolver::ResolvePurpose::SelfHeal,
        },
    ));
    assert!(matches!(
        msg,
        Msg::Streaming(StreamingMsg::Resolved {
            video_id,
            self_heal: true,
            ..
        }) if video_id == "heal"
    ));

    let msg = Msg::from(RuntimeEvent::Resolver(
        crate::resolver::ResolverEvent::Resolved {
            video_id: crate::ids::VideoId::from("v2"),
            stream_url: crate::ids::StreamUrl::from("file:///etc/passwd"),
            purpose: crate::resolver::ResolvePurpose::SelfHeal,
        },
    ));
    assert!(matches!(msg, Msg::ResolveFailed { video_id } if video_id == "v2"));

    let msg = Msg::from(RuntimeEvent::Resolver(
        crate::resolver::ResolverEvent::Failed {
            video_id: crate::ids::VideoId::from("ordinary"),
            purpose: crate::resolver::ResolvePurpose::Prefetch,
        },
    ));
    assert!(
        matches!(msg, Msg::Noop),
        "ordinary prefetch failure cannot consume a pending self-heal latch"
    );

    let msg = Msg::from(RuntimeEvent::Resolver(
        crate::resolver::ResolverEvent::Failed {
            video_id: crate::ids::VideoId::from("heal"),
            purpose: crate::resolver::ResolvePurpose::SelfHeal,
        },
    ));
    assert!(matches!(msg, Msg::ResolveFailed { video_id } if video_id == "heal"));

    let msg = Msg::from(RuntimeEvent::Signal(
        crate::player::lifetime::SignalEvent::Quit,
    ));
    assert!(matches!(msg, Msg::Quit));
}

#[tokio::test]
async fn must_deliver_runtime_signal_waits_when_owner_lane_is_full() {
    let (raw_tx, mut rx) = tokio::sync::mpsc::channel(1);
    let tx = RuntimeSender::new(raw_tx.clone());
    assert!(
        raw_tx
            .try_send(RuntimeEvent::Player(crate::player::PlayerEvent::TimePos(
                1.0
            )))
            .is_ok()
    );

    assert_eq!(
        emit(
            &tx,
            RuntimeEvent::Signal(crate::player::lifetime::SignalEvent::Quit)
        ),
        Ok(DeliveryReceipt::Deferred)
    );
    assert!(matches!(
        rx.recv().await,
        Some(RuntimeEvent::Player(crate::player::PlayerEvent::TimePos(_)))
    ));
    assert!(matches!(
        tokio::time::timeout(std::time::Duration::from_secs(1), rx.recv()).await,
        Ok(Some(RuntimeEvent::Signal(
            crate::player::lifetime::SignalEvent::Quit
        )))
    ));
    assert!(tx.drain_coalesced().is_empty());
}

#[test]
fn native_callback_backpressure_preserves_the_exact_media_command_until_owner_admission() {
    let (raw_tx, mut rx) = tokio::sync::mpsc::channel(1);
    let tx = RuntimeSender::with_deferred_capacity(raw_tx.clone(), 0);
    raw_tx
        .try_send(RuntimeEvent::Player(crate::player::PlayerEvent::TimePos(
            1.0,
        )))
        .unwrap();

    let callback_tx = tx.clone();
    let (done_tx, done_rx) = std::sync::mpsc::sync_channel(1);
    let callback = std::thread::spawn(move || {
        let result = emit_callback_result(
            &callback_tx,
            RuntimeEvent::App(Msg::Media(crate::media::MediaCommand::Next)),
        );
        done_tx.send(result).unwrap();
    });

    assert_eq!(
        done_rx.recv_timeout(std::time::Duration::from_millis(50)),
        Err(std::sync::mpsc::RecvTimeoutError::Timeout),
        "the callback must retain its command while every bounded owner lane is saturated"
    );
    assert!(matches!(
        rx.blocking_recv(),
        Some(RuntimeEvent::Player(crate::player::PlayerEvent::TimePos(_)))
    ));
    assert!(
        done_rx
            .recv_timeout(std::time::Duration::from_secs(1))
            .expect("callback should complete after owner capacity is released")
            .is_ok()
    );
    assert!(matches!(
        rx.blocking_recv(),
        Some(RuntimeEvent::App(Msg::Media(
            crate::media::MediaCommand::Next
        )))
    ));
    callback.join().unwrap();
}

#[test]
fn closed_persistence_admission_is_visible_to_the_owner() {
    let mut app = App::new(100);

    assert!(!report_actor_delivery(
        &mut app,
        "persistence",
        Err(DeliveryError::Closed),
    ));
    assert_eq!(app.status.kind, crate::app::StatusKind::Error);
    assert!(app.status.text.contains("closed"));
}

#[test]
fn accepted_player_intent_commits_position_through_central_epoch_path() {
    let mut app = App::new(50);
    let epoch = app.playback.position_epoch;
    let intent = crate::app::PlayerIntent {
        commands: vec![PlayerCmd::interactive_seek(42.0)],
        commit: crate::app::PlayerCommit::Seek {
            optimistic_position: Some(42.0),
        },
        label: "seek_absolute",
    };

    assert!(settle_player_intent(&mut app, intent, Ok(DeliveryReceipt::Deferred)).is_empty());
    assert_eq!(app.playback.time_pos, Some(42.0));
    assert_eq!(app.playback.position_epoch, epoch + 1);
}
