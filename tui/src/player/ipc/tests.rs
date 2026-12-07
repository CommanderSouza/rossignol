use super::*;

mod audio_output;
mod seek_dispatch;

fn recovery_request(position_secs: f64, paused: bool) -> super::super::recovery::LoadWithResume {
    let mut planner = super::super::recovery::RecoveryPlanner::default();
    let ticket = planner
        .begin_ticket("HTTP error 403 Forbidden", 11, 7)
        .expect("fixture error is conservatively recoverable");
    super::super::recovery::LoadWithResume::source_recovery(
        "https://example.invalid/fresh-source".to_owned(),
        position_secs,
        paused,
        ticket,
    )
}

mod generation_reserve;
mod recovery_flow;

fn recv_file_event(rx: &mut tokio::sync::mpsc::Receiver<PlayerEvent>) -> (u64, PlayerEvent) {
    match rx.try_recv().expect("file-scoped player event") {
        PlayerEvent::FileScoped {
            file_generation,
            event,
        } => (file_generation, *event),
        _ => panic!("expected file-scoped player event"),
    }
}

fn terminal_events(exit: ActorExit) -> Vec<PlayerEvent> {
    let events = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let captured = std::sync::Arc::clone(&events);
    let emit: EventSink = std::sync::Arc::new(move |event| {
        captured
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(event);
    });
    finish_actor(exit, &emit);
    drop(emit);
    std::sync::Arc::try_unwrap(events)
        .ok()
        .expect("event sink released")
        .into_inner()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[test]
fn every_transport_failure_emits_exactly_one_sanitized_terminal_event() {
    for exit in [
        ActorExit::Eof,
        ActorExit::Read(io::Error::other("read access_token=secret1")),
        ActorExit::OversizedLine,
        ActorExit::Write {
            operation: "command",
            error: io::Error::new(io::ErrorKind::BrokenPipe, "Bearer secret2"),
        },
    ] {
        let events = terminal_events(exit);
        assert_eq!(events.len(), 1);
        match &events[0] {
            PlayerEvent::TransportClosed(reason) => {
                assert!(!reason.is_empty());
                assert!(!reason.contains("secret1"), "{reason}");
                assert!(!reason.contains("secret2"), "{reason}");
            }
            _ => panic!("expected transport terminal event"),
        }
    }
}

#[test]
fn metadata_property_change_is_forwarded() {
    let (tx, mut rx) = tokio::sync::mpsc::channel(8);
    let emit: EventSink = std::sync::Arc::new(move |event| {
        let _ = tx.try_send(event);
    });
    let mut state = DispatchState::default();

    dispatch_incoming(
        r#"{"event":"property-change","id":5,"name":"metadata","data":{"icy-title":"Artist - Track"}}"#,
        &emit,
        &mut state,
    );

    let (generation, event) = recv_file_event(&mut rx);
    assert_eq!(generation, 0);
    match event {
        PlayerEvent::Metadata(value) => {
            assert_eq!(value["icy-title"], "Artist - Track");
        }
        _ => panic!("expected metadata event"),
    }
}

#[test]
fn start_file_waits_for_the_matching_load_reply_before_releasing_properties() {
    let (tx, mut rx) = tokio::sync::mpsc::channel(8);
    let emit: EventSink = std::sync::Arc::new(move |event| {
        let _ = tx.try_send(event);
    });
    let mut state = DispatchState::default();
    assert!(remember_pending_load(&mut state, 11, 7, "loadfile"));

    dispatch_incoming(
        r#"{"event":"start-file","playlist_entry_id":42}"#,
        &emit,
        &mut state,
    );
    dispatch_incoming(
        r#"{"event":"property-change","id":2,"name":"duration","data":33.0}"#,
        &emit,
        &mut state,
    );
    assert!(rx.try_recv().is_err(), "uncorrelated property must wait");
    dispatch_incoming(
        r#"{"error":"success","request_id":11,"data":{"playlist_entry_id":42}}"#,
        &emit,
        &mut state,
    );

    assert_eq!(state.active_file_generation, Some(7));
    let (generation, event) = recv_file_event(&mut rx);
    assert_eq!(generation, 7);
    assert!(matches!(event, PlayerEvent::Duration(Some(33.0))));
}

#[test]
fn redirect_entry_cannot_consume_a_newer_load_generation() {
    let (tx, mut rx) = tokio::sync::mpsc::channel(8);
    let emit: EventSink = std::sync::Arc::new(move |event| {
        let _ = tx.try_send(event);
    });
    let mut state = DispatchState {
        active_playlist_entry_id: Some(10),
        active_file_generation: Some(1),
        ..DispatchState::default()
    };
    state.entry_generations.insert(10, 1);

    dispatch_incoming(
        r#"{"event":"end-file","reason":"redirect","playlist_entry_id":10,"playlist_insert_id":42,"playlist_insert_num_entries":2}"#,
        &emit,
        &mut state,
    );
    assert!(remember_pending_load(&mut state, 12, 2, "loadfile"));
    dispatch_incoming(
        r#"{"error":"success","request_id":12,"data":{"playlist_entry_id":77}}"#,
        &emit,
        &mut state,
    );

    dispatch_incoming(
        r#"{"event":"start-file","playlist_entry_id":42}"#,
        &emit,
        &mut state,
    );
    dispatch_incoming(
        r#"{"event":"end-file","reason":"eof","playlist_entry_id":42}"#,
        &emit,
        &mut state,
    );
    dispatch_incoming(
        r#"{"event":"start-file","playlist_entry_id":77}"#,
        &emit,
        &mut state,
    );
    dispatch_incoming(
        r#"{"event":"property-change","id":2,"name":"duration","data":44.0}"#,
        &emit,
        &mut state,
    );

    let (redirect_generation, redirect_terminal) = recv_file_event(&mut rx);
    assert_eq!(redirect_generation, 1);
    assert!(matches!(redirect_terminal, PlayerEvent::Eof));
    let (new_generation, duration) = recv_file_event(&mut rx);
    assert_eq!(new_generation, 2);
    assert!(matches!(duration, PlayerEvent::Duration(Some(44.0))));
}

#[test]
fn mpv_032_eof_property_emits_one_natural_end_for_the_active_generation() {
    let (tx, mut rx) = tokio::sync::mpsc::channel(8);
    let emit: EventSink = std::sync::Arc::new(move |event| {
        let _ = tx.try_send(event);
    });
    let mut state = DispatchState {
        active_file_generation: Some(5),
        playlist_identity_mode: PlaylistIdentityMode::Legacy,
        ..DispatchState::default()
    };

    for data in [true, true, false, true] {
        dispatch_incoming(
            &format!(r#"{{"event":"property-change","id":10,"name":"eof-reached","data":{data}}}"#),
            &emit,
            &mut state,
        );
    }
    // Legacy mpv 0.32 sends a bare end-file and then becomes idle. Retain this robustness fixture
    // so a sparse or reordered IPC stream is not misclassified as an error.
    dispatch_incoming(r#"{"event":"end-file"}"#, &emit, &mut state);
    dispatch_incoming(r#"{"event":"idle"}"#, &emit, &mut state);

    let (generation, event) = recv_file_event(&mut rx);
    assert_eq!(generation, 5);
    assert!(matches!(event, PlayerEvent::Eof));
    assert!(rx.try_recv().is_err());
}

#[test]
fn current_mpv_loading_failed_event_emits_url_free_generic_source_failure() {
    let (tx, mut rx) = tokio::sync::mpsc::channel(8);
    let emit: EventSink = std::sync::Arc::new(move |event| {
        let _ = tx.try_send(event);
    });
    let mut state = DispatchState {
        issued_file_generation: 7,
        active_file_generation: Some(7),
        active_playlist_entry_id: Some(70),
        playlist_identity_mode: PlaylistIdentityMode::EntryIds,
        ..DispatchState::default()
    };
    state.entry_generations.insert(70, 7);

    dispatch_incoming(
        r#"{"event":"end-file","reason":"error","file_error":"loading failed","playlist_entry_id":70}"#,
        &emit,
        &mut state,
    );

    let (generation, event) = recv_file_event(&mut rx);
    assert_eq!(generation, 7);
    assert!(matches!(
        event,
        PlayerEvent::Error(error)
            if error == super::super::recovery::GENERIC_LOADING_FAILURE
    ));
}

#[test]
fn mpv_032_reasonless_end_becomes_error_only_after_idle() {
    let (tx, mut rx) = tokio::sync::mpsc::channel(8);
    let emit: EventSink = std::sync::Arc::new(move |event| {
        let _ = tx.try_send(event);
    });
    let mut state = DispatchState {
        issued_file_generation: 5,
        active_file_generation: Some(5),
        playlist_identity_mode: PlaylistIdentityMode::Legacy,
        ..DispatchState::default()
    };

    dispatch_incoming(r#"{"event":"end-file"}"#, &emit, &mut state);
    assert!(
        rx.try_recv().is_err(),
        "bare end waits for its lifecycle boundary"
    );
    dispatch_incoming(r#"{"event":"idle"}"#, &emit, &mut state);

    let (generation, event) = recv_file_event(&mut rx);
    assert_eq!(generation, 5);
    assert!(matches!(
        event,
        PlayerEvent::Error(error)
            if error == super::super::recovery::GENERIC_LOADING_FAILURE
    ));
    assert!(rx.try_recv().is_err());
}

#[test]
fn internal_terminal_contract_resolves_success_and_recycles_on_rejection() {
    let emit: EventSink = std::sync::Arc::new(|_| {});
    let mut state = DispatchState {
        issued_file_generation: 9,
        ..DispatchState::default()
    };
    remember_pending_terminal(
        &mut state,
        1,
        9,
        "set_property pause".to_owned(),
        "recovery pause restore",
    )
    .unwrap();

    dispatch_incoming(r#"{"error":"success","request_id":1}"#, &emit, &mut state);

    assert!(state.pending.is_empty());
    assert!(state.terminal_failure.is_none());

    remember_pending_terminal(&mut state, 2, 9, "stop".to_owned(), "rejected-load stop").unwrap();
    dispatch_incoming(
        r#"{"error":"invalid parameter","request_id":2}"#,
        &emit,
        &mut state,
    );

    assert!(matches!(
        state.terminal_failure.take(),
        Some(ActorExit::InternalCommandFailed {
            operation: "rejected-load stop",
            rejected: true,
        })
    ));
}

#[test]
fn actor_exit_and_timeout_finish_correlated_audio_device_requests() {
    let (tx, mut rx) = tokio::sync::mpsc::channel(8);
    let emit: EventSink = std::sync::Arc::new(move |event| {
        let _ = tx.try_send(event);
    });
    let mut state = DispatchState::default();
    remember_pending_audio_device_selection(
        &mut state,
        70,
        PendingAudioDeviceSelection {
            correlation_id: 700,
            device: Some("wasapi/{headphones}".to_owned()),
            phase: AudioDeviceSelectionPhase::SetDevice,
        },
    )
    .unwrap();
    fail_pending_commands(&state, &emit, "mpv IPC closed access_token=secret");

    assert!(matches!(
        rx.try_recv(),
        Ok(PlayerEvent::AudioDeviceSelectionResult {
            correlation_id: 700,
            result: Err(error),
            ..
        }) if error.contains("<redacted>") && !error.contains("secret")
    ));

    let mut state = DispatchState::default();
    remember_pending_audio_device_selection(
        &mut state,
        71,
        PendingAudioDeviceSelection {
            correlation_id: 701,
            device: None,
            phase: AudioDeviceSelectionPhase::ClearOutput,
        },
    )
    .unwrap();
    state.audio_output.selection_request_id = Some(71);
    state.audio_output.selection_deadline = Some(Instant::now());
    timeout_audio_device_selection(&mut state, &emit);

    assert!(matches!(
        rx.try_recv(),
        Ok(PlayerEvent::AudioDeviceSelectionResult {
            correlation_id: 701,
            device: None,
            result: Err(error),
        }) if error.contains("timed out")
    ));
    assert!(state.pending.is_empty());
    assert!(state.audio_output.selection_request_id.is_none());
}

#[test]
fn time_pos_dedups_to_whole_seconds() {
    let (tx, mut rx) = tokio::sync::mpsc::channel(8);
    let emit: EventSink = std::sync::Arc::new(move |event| {
        let _ = tx.try_send(event);
    });
    let mut state = DispatchState::default();

    for data in ["1.1", "1.4", "1.9", "2.0"] {
        let line =
            format!(r#"{{"event":"property-change","id":1,"name":"time-pos","data":{data}}}"#);
        dispatch_incoming(&line, &emit, &mut state);
    }

    // 1.1 emits (second 1), 1.4/1.9 dedup away, 2.0 emits (second 2).
    assert!(matches!(recv_file_event(&mut rx).1, PlayerEvent::TimePos(t) if t == 1.1));
    assert!(matches!(recv_file_event(&mut rx).1, PlayerEvent::TimePos(t) if t == 2.0));
    assert!(rx.try_recv().is_err());
}

#[test]
fn null_time_pos_emits_nothing() {
    let (tx, mut rx) = tokio::sync::mpsc::channel(8);
    let emit: EventSink = std::sync::Arc::new(move |event| {
        let _ = tx.try_send(event);
    });
    let mut state = DispatchState {
        last_sent_time_sec: Some(3),
        ..DispatchState::default()
    };

    dispatch_incoming(
        r#"{"event":"property-change","id":1,"name":"time-pos","data":null}"#,
        &emit,
        &mut state,
    );

    assert!(rx.try_recv().is_err());
    assert_eq!(state.last_sent_time_sec, Some(3));
}

#[test]
fn cache_time_forwards_and_dedups_to_whole_seconds() {
    let (tx, mut rx) = tokio::sync::mpsc::channel(8);
    let emit: EventSink = std::sync::Arc::new(move |event| {
        let _ = tx.try_send(event);
    });
    let mut state = DispatchState::default();

    for data in ["100.2", "100.7", "101.3"] {
        let line = format!(
            r#"{{"event":"property-change","id":6,"name":"demuxer-cache-time","data":{data}}}"#
        );
        dispatch_incoming(&line, &emit, &mut state);
    }

    assert!(matches!(recv_file_event(&mut rx).1, PlayerEvent::CacheTime(Some(t)) if t == 100.2));
    assert!(matches!(recv_file_event(&mut rx).1, PlayerEvent::CacheTime(Some(t)) if t == 101.3));
    assert!(rx.try_recv().is_err());
}

#[test]
fn negative_duration_is_normalized_without_latching_known_duration() {
    let (tx, mut rx) = tokio::sync::mpsc::channel(8);
    let emit: EventSink = std::sync::Arc::new(move |event| {
        let _ = tx.try_send(event);
    });
    let mut state = DispatchState::default();

    dispatch_incoming(
        r#"{"event":"property-change","id":2,"name":"duration","data":-10}"#,
        &emit,
        &mut state,
    );
    assert!(matches!(recv_file_event(&mut rx).1, PlayerEvent::Duration(Some(d)) if d == 0.0));
    assert!(!state.duration_known);

    dispatch_incoming(
        r#"{"event":"property-change","id":2,"name":"duration","data":null}"#,
        &emit,
        &mut state,
    );
    assert!(rx.try_recv().is_err());
}

#[test]
fn failed_loadfile_reply_emits_url_free_generic_source_failure() {
    let (tx, mut rx) = tokio::sync::mpsc::channel(8);
    let emit: EventSink = std::sync::Arc::new(move |event| {
        let _ = tx.try_send(event);
    });
    let mut state = DispatchState::default();
    assert!(remember_pending_load(&mut state, 11, 1, "loadfile"));

    dispatch_incoming(
        r#"{"error":"invalid parameter","request_id":11}"#,
        &emit,
        &mut state,
    );

    let (generation, event) = recv_file_event(&mut rx);
    assert_eq!(generation, 1);
    assert!(matches!(
        event,
        PlayerEvent::Error(error)
            if error == crate::player::recovery::GENERIC_LOADING_FAILURE
    ));
    assert!(!state.pending.contains_key(&11));
}

#[test]
fn failed_af_command_reply_emits_nothing() {
    let (tx, mut rx) = tokio::sync::mpsc::channel(8);
    let emit: EventSink = std::sync::Arc::new(move |event| {
        let _ = tx.try_send(event);
    });
    let mut state = DispatchState::default();
    remember_pending_command(&mut state, 12, "af-command");

    dispatch_incoming(
        r#"{"error":"invalid parameter","request_id":12}"#,
        &emit,
        &mut state,
    );

    assert!(rx.try_recv().is_err());
    assert!(!state.pending.contains_key(&12));
}

#[test]
fn success_reply_emits_nothing_and_removes_pending() {
    let (tx, mut rx) = tokio::sync::mpsc::channel(8);
    let emit: EventSink = std::sync::Arc::new(move |event| {
        let _ = tx.try_send(event);
    });
    let mut state = DispatchState::default();
    remember_pending_command(&mut state, 13, "seek");

    dispatch_incoming(r#"{"error":"success","request_id":13}"#, &emit, &mut state);

    assert!(rx.try_recv().is_err());
    assert!(!state.pending.contains_key(&13));
}

#[test]
fn unknown_reply_id_is_ignored() {
    let (tx, mut rx) = tokio::sync::mpsc::channel(8);
    let emit: EventSink = std::sync::Arc::new(move |event| {
        let _ = tx.try_send(event);
    });
    let mut state = DispatchState::default();

    dispatch_incoming(
        r#"{"error":"invalid parameter","request_id":99}"#,
        &emit,
        &mut state,
    );

    assert!(rx.try_recv().is_err());
    assert!(state.pending.is_empty());
}
