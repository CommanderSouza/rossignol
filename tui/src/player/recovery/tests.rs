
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
fn stale_item_or_file_identity_is_rejected() {
    let mut planner = RecoveryPlanner::default();
    let ticket = planner
        .begin_ticket("premature EOF", 7, 30)
        .expect("episode");
    assert!(!planner.accepts_ticket(ticket, 8, 30));
    assert!(!planner.accepts_ticket(ticket, 7, 31));
}

#[test]
fn rejected_admission_does_not_consume_the_item_attempt() {
    let mut planner = RecoveryPlanner::default();
    planner.begin_logical_item(7);
    let ticket = planner
        .begin_ticket("HTTP 403", 7, 30)
        .expect("first admission plan");
    assert!(planner.cancel_unadmitted_ticket(ticket));
    assert!(planner.begin_episode("HTTP 403", 7, 30).is_some());
}

#[test]
fn stale_ticket_mutators_cannot_finish_or_cancel_the_new_active_episode() {
    let mut planner = RecoveryPlanner::default();
    let stale = planner
        .begin_ticket("HTTP 403", 7, 30)
        .expect("first ticket");
    assert!(planner.cancel_unadmitted_ticket(stale));
    let current = planner
        .begin_ticket("HTTP 403", 7, 30)
        .expect("replacement ticket after rejected admission");
    assert_ne!(stale, current);

    assert!(!planner.finish_ticket(stale));
    assert!(!planner.cancel_unadmitted_ticket(stale));
    assert_eq!(planner.active_ticket(), Some(current));
    assert!(planner.accepts_ticket(current, 7, 30));
}

#[test]
fn public_episode_api_preserves_finish_and_unadmitted_cancel_semantics() {
    let mut planner = RecoveryPlanner::default();
    let (episode, epoch) = planner
        .begin_episode("HTTP 403", 4, 10)
        .expect("public begin wrapper");
    assert!(planner.accepts_resolved_source(episode, 4, 10, epoch));
    assert_eq!(planner.active_episode(), Some(episode));
    assert!(planner.finish_episode(episode));
    assert!(planner.begin_episode("HTTP 410", 4, 11).is_none());

    planner.begin_logical_item(5);
    let (episode, _) = planner
        .begin_episode("HTTP 410", 5, 12)
        .expect("new logical item is eligible");
    assert!(planner.cancel_unadmitted_episode(episode));
    assert!(planner.begin_episode("HTTP 410", 5, 12).is_some());
}

#[test]
fn episode_identity_exhaustion_never_wraps_to_the_emergency_sentinel() {
    let mut planner = RecoveryPlanner {
        next_episode: u64::MAX,
        ..RecoveryPlanner::default()
    };

    assert!(planner.begin_ticket("HTTP 403", 1, 1).is_none());
    assert_eq!(planner.active_ticket(), None);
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
