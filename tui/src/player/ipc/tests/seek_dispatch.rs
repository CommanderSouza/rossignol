use super::*;

#[test]
fn interactive_flight_requires_reply_and_one_same_generation_completion_boundary() {
    let mut flight = SeekFlight::new(
        7,
        42,
        3,
        SeekPurpose::Interactive { target_secs: 900.0 },
        false,
    );
    assert!(!flight.observe(SeekObservation::PlaybackRestart, Some(2)));
    assert!(!flight.observe(SeekObservation::PlaybackRestart, Some(3)));
    assert!(flight.observe(
        SeekObservation::CommandReply {
            request_id: 42,
            accepted: true,
        },
        Some(3),
    ));
}

#[test]
fn rejected_interactive_reply_releases_the_lane_immediately() {
    let mut flight = SeekFlight::new(
        8,
        43,
        3,
        SeekPurpose::Interactive { target_secs: 900.0 },
        false,
    );
    assert!(flight.observe(
        SeekObservation::CommandReply {
            request_id: 43,
            accepted: false,
        },
        Some(3),
    ));
}

#[test]
fn rejected_ordinary_seek_recycles_instead_of_leaving_optimistic_position() {
    let emit: EventSink = std::sync::Arc::new(|_| {});
    let command = PlayerCmd::interactive_seek(900.0);
    let mut state = DispatchState {
        issued_file_generation: 9,
        active_file_generation: Some(9),
        ..DispatchState::default()
    };
    assert_eq!(
        command_terminal_operation(&state, &command, None),
        Some("seek")
    );
    state.pending.insert(
        305,
        PendingCommand {
            label: "seek".to_owned(),
            file_generation: Some(9),
            audio_output: None,
            terminal_contract: Some(PendingTerminalContract {
                operation: "seek",
                deadline: Instant::now() + INTERNAL_COMMAND_REPLY_TIMEOUT,
            }),
        },
    );

    dispatch_incoming(
        r#"{"error":"invalid parameter","request_id":305}"#,
        &emit,
        &mut state,
    );

    let failure = state
        .terminal_failure
        .take()
        .expect("seek rejection must be terminal");
    assert!(matches!(
        &failure,
        ActorExit::InternalCommandFailed {
            operation: "seek",
            rejected: true,
        }
    ));
    assert!(matches!(
        terminal_events(failure).as_slice(),
        [PlayerEvent::TransportClosed(reason)]
            if reason.contains("seek was rejected")
    ));
}

#[test]
fn interleaved_fast_completions_still_dispatch_only_first_and_latest_burst_targets() {
    let started = Instant::now();
    let mut gate = InteractiveBurstGate::default();
    let mut validation = None;
    let mut backlog = VecDeque::new();
    let mut wire_targets = Vec::new();

    let first = PlayerCmd::interactive_seek(0.0);
    gate.observe_command(&first, started);
    stage_actor_command(first, &mut validation, &mut backlog);
    assert!(gate.command_ready(backlog.front().expect("first target"), started));
    let first = backlog
        .pop_front()
        .expect("first target dispatches immediately");
    gate.dispatched(&first, started);
    wire_targets.push(0_u64);

    // Model mpv completing each possible seek before the next 25 ms arrival. The trailing gate
    // remains actor-owned after completion, so arrivals still collapse into one latest target.
    for target in 1_u64..20 {
        let arrived = started + Duration::from_millis(target * 25);
        let command = PlayerCmd::interactive_seek(target as f64);
        gate.observe_command(&command, arrived);
        stage_actor_command(command, &mut validation, &mut backlog);
        assert_eq!(backlog.len(), 1);
        assert!(!gate.command_ready(backlog.front().expect("latest target"), arrived));
    }

    let final_arrival = started + Duration::from_millis(19 * 25);
    assert!(!gate.command_ready(
        backlog.front().expect("latest target"),
        final_arrival + INTERACTIVE_SEEK_TRAILING_DEBOUNCE - Duration::from_millis(1),
    ));
    assert!(gate.command_ready(
        backlog.front().expect("latest target"),
        final_arrival + INTERACTIVE_SEEK_TRAILING_DEBOUNCE,
    ));
    let latest = backlog.pop_front().expect("latest target dispatches");
    assert!(matches!(
        latest,
        PlayerCmd::SeekAbsolute { seconds, .. } if (seconds - 19.0).abs() < f64::EPSILON
    ));
    wire_targets.push(19);
    assert_eq!(wire_targets, [0, 19]);
}

#[test]
fn exact_seek_resets_the_interactive_trailing_gate() {
    let started = Instant::now();
    let mut gate = InteractiveBurstGate::default();
    let first = PlayerCmd::interactive_seek(10.0);
    gate.dispatched(&first, started);

    let exact = PlayerCmd::exact_seek(20.0);
    gate.observe_command(&exact, started + Duration::from_millis(10));
    let next = PlayerCmd::interactive_seek(30.0);
    gate.observe_command(&next, started + Duration::from_millis(20));

    assert!(gate.command_ready(&next, started + Duration::from_millis(20)));
}

#[test]
fn timed_out_seek_recycles_actor_before_late_a_events_or_b_can_be_observed() {
    let mut timed_out = SeekFlight::new(
        1,
        80,
        8,
        SeekPurpose::Interactive { target_secs: 900.0 },
        false,
    );
    assert!(!timed_out.observe(
        SeekObservation::CommandReply {
            request_id: 80,
            accepted: true,
        },
        Some(8),
    ));

    let events = terminal_events(ActorExit::SeekCausalityLost);
    assert!(matches!(
        events.as_slice(),
        [PlayerEvent::TransportClosed(reason)] if reason.contains("seek completion timed out")
    ));
}

#[test]
fn relative_seek_uses_the_same_completion_ownership() {
    assert_eq!(
        SeekPurpose::for_command(&PlayerCmd::SeekRelative(30.0)),
        Some(SeekPurpose::CompletionBarrier)
    );
}

#[test]
fn zero_position_resume_does_not_create_a_noop_seek_flight() {
    let mut state = DispatchState {
        active_file_generation: Some(9),
        last_confirmed_time: 91.0,
        ..DispatchState::default()
    };
    install_resume_state(&mut state, 9, recovery_request(0.0, false));
    state.resume.mark_file_loaded(Some(9), true, Some(9));

    release_pending_resume_if_ready(&mut state);

    assert_eq!(state.last_confirmed_time, 0.0);
    assert_eq!(state.resume.command_count(), 1);
    assert!(matches!(
        state.resume.front_command(),
        Some(PlayerCmd::SetProperty { name, value })
            if name == "pause" && value == &serde_json::Value::Bool(false)
    ));
}
