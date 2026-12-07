use super::*;

#[test]
fn classifier_is_conservative() {
    for (error, expected) in [
        (
            "HTTP error 403 Forbidden",
            RecoverableSourceFailure::HttpForbidden,
        ),
        (
            "server returned 410 Gone",
            RecoverableSourceFailure::HttpGone,
        ),
        (
            "signed URL expired while reading",
            RecoverableSourceFailure::ExpiredSource,
        ),
        (
            "premature EOF in stream",
            RecoverableSourceFailure::PrematureEof,
        ),
        (
            "read failed: ECONNRESET",
            RecoverableSourceFailure::ConnectionReset,
        ),
        (
            GENERIC_LOADING_FAILURE,
            RecoverableSourceFailure::GenericLoadingFailure,
        ),
    ] {
        assert_eq!(classify_source_failure(error), Some(expected), "{error}");
    }
    for error in [
        "403 songs in the playlist",
        "authentication required",
        "permission denied",
        "unsupported codec",
        "timed out",
    ] {
        assert_eq!(classify_source_failure(error), None, "{error}");
    }
}

#[test]
fn one_episode_survives_retry_generation_but_not_a_second_failure() {
    let mut planner = RecoveryPlanner::default();
    planner.begin_logical_item(4);
    let ticket = planner
        .begin_ticket("HTTP 403", 4, 11)
        .expect("first failure should recover");
    assert!(planner.accepts_ticket(ticket, 4, 11));
    assert!(planner.finish_ticket(ticket));
    assert!(planner.begin_episode("HTTP 410", 4, 12).is_none());

    planner.begin_logical_item(5);
    assert!(planner.begin_episode("HTTP 410", 5, 13).is_some());
}

#[test]
fn newer_transport_intent_invalidates_async_resolution() {
    let mut planner = RecoveryPlanner::default();
    let ticket = planner
        .begin_ticket("connection reset", 9, 20)
        .expect("episode");
    planner.supersede_transport();
    assert!(!planner.accepts_ticket(ticket, 9, 20));
    assert_eq!(planner.active_episode(), None);
    assert!(
        planner.begin_episode("connection reset", 9, 21).is_none(),
        "a newer transport intent invalidates but does not rearm the same logical item"
    );
}

#[test]
fn transport_restore_plan_has_one_exhaustive_command_ordering() {
    let filter = || Some("lavfi=[volume=1]".to_owned());
    assert!(
        TransportRestorePlan::idle()
            .into_commands(filter())
            .is_empty()
    );

    let playing = TransportRestorePlan::reload_if_loaded(
        Some("playing"),
        "playing",
        "playing".to_owned(),
        false,
    )
    .into_commands(None);
    assert!(matches!(
        playing.as_slice(),
        [super::super::PlayerCmd::Load(_)]
    ));

    let paused =
        TransportRestorePlan::reload_if_loaded(Some("paused"), "paused", "paused".to_owned(), true)
            .into_commands(filter());
    assert!(matches!(
        paused.as_slice(),
        [
            super::super::PlayerCmd::Load(_),
            super::super::PlayerCmd::SetAudioFilter(value),
            super::super::PlayerCmd::CyclePause,
        ] if value == "lavfi=[volume=1]"
    ));

    assert!(
        TransportRestorePlan::reload_if_loaded(None, "stopped", "must-not-load".to_owned(), false,)
            .into_commands(None)
            .is_empty()
    );
}
