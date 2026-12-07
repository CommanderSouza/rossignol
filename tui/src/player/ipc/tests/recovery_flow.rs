use super::*;

fn never_validated() -> LoadValidationOutcome {
    LoadValidationOutcome::Validated {
        url: "never".to_owned(),
    }
}

#[tokio::test]
async fn stop_cancels_a_hung_load_validation_without_reordering_prior_commands() {
    let task = tokio::spawn(async {
        std::future::pending::<()>().await;
        never_validated()
    });
    let mut validation = Some(PendingLoadValidation {
        request_id: 11,
        file_generation: 1,
        task,
        resume: resume::ResumeLoad::None,
    });
    let mut backlog = VecDeque::new();

    stage_actor_command(PlayerCmd::SetVolume(42), &mut validation, &mut backlog);
    assert!(validation.is_some());
    stage_actor_command(PlayerCmd::Stop, &mut validation, &mut backlog);

    assert!(validation.is_none());
    assert!(matches!(
        backlog.pop_front(),
        Some(PlayerCmd::SetVolume(42))
    ));
    assert!(matches!(backlog.pop_front(), Some(PlayerCmd::Stop)));
}

#[test]
fn issued_recovery_merges_seek_and_play_pause_until_file_loaded() {
    let mut state = DispatchState {
        issued_file_generation: 8,
        active_file_generation: None,
        file_loaded_generation: None,
        playback_ready_generation: None,
        ..DispatchState::default()
    };
    state.resume.install(8, recovery_request(900.0, true));
    let mut validation = None;
    let mut backlog = VecDeque::new();
    let mut flight = None;

    for command in [
        PlayerCmd::interactive_seek(120.0),
        PlayerCmd::SeekRelative(30.0),
        PlayerCmd::CyclePause,
        PlayerCmd::SetProperty {
            name: "pause".to_owned(),
            value: serde_json::Value::Bool(true),
        },
    ] {
        accept_actor_command(
            &mut state,
            command,
            &mut validation,
            &mut backlog,
            &mut flight,
        );
    }

    assert!(backlog.is_empty(), "issued recovery owns transport intent");
    let pending = state
        .resume
        .pending_request()
        .expect("recovery remains owned");
    assert!((pending.position_secs - 150.0).abs() < f64::EPSILON);
    assert!(pending.paused);

    state.active_file_generation = Some(8);
    state.file_loaded_generation = Some(8);
    state.playback_ready_generation = Some(8);
    state.resume.mark_file_loaded(Some(8), true, Some(8));
    release_pending_resume_if_ready(&mut state);

    assert!(matches!(
        state.resume.pop_command(),
        Some(PlayerCmd::SeekAbsolute {
            seconds,
            precision: super::super::super::SeekPrecision::Exact,
        }) if (seconds - 150.0).abs() < f64::EPSILON
    ));
    assert!(matches!(
        state.resume.pop_command(),
        Some(PlayerCmd::SetProperty { name, value })
            if name == "pause" && value == serde_json::Value::Bool(true)
    ));
}

#[tokio::test]
async fn rejected_load_commits_exact_generation_stop_before_newer_load() {
    let (event_tx, mut event_rx) = tokio::sync::mpsc::channel(2);
    let emit: EventSink = Arc::new(move |event| {
        let _ = event_tx.try_send(event);
    });
    let task = tokio::spawn(async { LoadValidationOutcome::Superseded });
    let pending = PendingLoadValidation {
        request_id: 18,
        file_generation: 8,
        task,
        resume: resume::ResumeLoad::None,
    };
    let mut state = DispatchState {
        admitted_file_generation: 8,
        issued_file_generation: 7,
        active_file_generation: Some(7),
        file_loaded_generation: Some(7),
        playback_ready_generation: Some(7),
        ..DispatchState::default()
    };
    let mut boundary = finish_load_validation(
        &emit,
        pending,
        LoadValidationOutcome::Rejected("embedded_credentials".to_owned()),
    );
    assert!(matches!(
        event_rx.try_recv(),
        Ok(PlayerEvent::FileScoped {
            file_generation: 8,
            event,
        }) if matches!(*event, PlayerEvent::Error(_))
    ));

    let newer = PlayerCmd::load("https://example.invalid/c");
    supersede_pending_load_boundary(&newer, &mut boundary);
    assert!(matches!(
        boundary,
        Some(PendingLoadBoundary::RejectedStop {
            file_generation: 8,
            ..
        })
    ));
    install_rejected_load_stop_boundary(&mut state, 8);
    assert_eq!(state.issued_file_generation, 8);
    assert_eq!(state.admitted_file_generation, 8);
    assert_eq!(state.active_file_generation, None);
    assert_eq!(reserve_published_file_generation(&mut state, 0), 9);
}

#[test]
fn recovery_waits_for_correlated_file_loaded_before_exact_seek_and_pause_restore() {
    let emit: EventSink = std::sync::Arc::new(|_| {});
    let mut state = DispatchState {
        issued_file_generation: 8,
        active_file_generation: Some(8),
        active_playlist_entry_id: Some(42),
        ..DispatchState::default()
    };
    state.resume.install(8, recovery_request(3_600.25, true));
    state.entry_generations.insert(42, 8);

    release_pending_resume_if_ready(&mut state);
    assert!(state.resume.commands_is_empty());

    dispatch_incoming(
        r#"{"event":"file-loaded","playlist_entry_id":41}"#,
        &emit,
        &mut state,
    );
    assert!(state.resume.commands_is_empty());

    dispatch_incoming(
        r#"{"event":"file-loaded","playlist_entry_id":42}"#,
        &emit,
        &mut state,
    );

    assert!(state.resume.pending_request().is_none());
    assert!(matches!(
        state.resume.pop_command(),
        Some(PlayerCmd::SeekAbsolute {
            seconds,
            precision: super::super::super::SeekPrecision::Exact,
        }) if (seconds - 3_600.25).abs() < f64::EPSILON
    ));
    assert!(matches!(
        state.resume.pop_command(),
        Some(PlayerCmd::SetProperty { name, value })
            if name == "pause" && value == serde_json::Value::Bool(true)
    ));
}

#[test]
fn newer_transport_intent_drops_deferred_recovery_commands() {
    let mut state = DispatchState {
        active_file_generation: Some(8),
        ..DispatchState::default()
    };
    state.resume.install(8, recovery_request(3_600.25, false));
    state.resume.mark_file_loaded(Some(8), true, Some(8));
    release_pending_resume_if_ready(&mut state);
    assert_eq!(state.resume.command_count(), 2);
    assert_eq!(state.resume.dispatch_generation(), Some(8));
    let mut validation = None;
    let mut backlog = VecDeque::new();
    let mut interactive_seek = None;

    let stop = PlayerCmd::Stop;
    cancel_resume_post_load_if_superseded(&mut state, &stop);
    accept_actor_command(
        &mut state,
        stop,
        &mut validation,
        &mut backlog,
        &mut interactive_seek,
    );

    assert!(state.resume.pending_request().is_none());
    assert!(state.resume.commands_is_empty());
    assert!(state.resume.dispatch_generation().is_none());
    assert!(matches!(backlog.pop_front(), Some(PlayerCmd::Stop)));
}

#[test]
fn actor_staging_keeps_only_the_latest_adjacent_interactive_target() {
    let mut validation = None;
    let mut backlog = VecDeque::new();
    for seconds in 0..100 {
        stage_actor_command(
            PlayerCmd::interactive_seek(f64::from(seconds)),
            &mut validation,
            &mut backlog,
        );
    }
    assert_eq!(backlog.len(), 1);
    assert!(matches!(
        backlog.front(),
        Some(PlayerCmd::SeekAbsolute {
            seconds,
            precision: super::super::super::SeekPrecision::InteractiveFast,
        }) if (*seconds - 99.0).abs() < f64::EPSILON
    ));
}
