
use super::*;

fn request() -> LoadWithResume {
    source_recovery_request(42.0)
}

fn source_recovery_request(position_secs: f64) -> LoadWithResume {
    let mut planner = crate::player::recovery::RecoveryPlanner::default();
    let ticket = planner
        .begin_ticket("HTTP error 403 Forbidden", 11, 7)
        .expect("fixture is recoverable");
    LoadWithResume::source_recovery(
        "https://example.invalid/recovery".to_owned(),
        position_secs,
        true,
        ticket,
    )
}

#[test]
fn file_loaded_before_correlation_dispatches_once_after_correlation() {
    let mut coordinator = ResumeCoordinator::default();
    coordinator.install(8, request());

    coordinator.mark_file_loaded(Some(8), true, None);

    assert!(matches!(
        &coordinator.stage,
        ResumeStage::AwaitingCorrelation(_)
    ));
    assert_eq!(coordinator.dispatch_generation(), None);

    coordinator.release_if_correlated(Some(8));
    coordinator.release_if_correlated(Some(8));

    assert_eq!(coordinator.dispatch_generation(), Some(8));
    assert_eq!(coordinator.command_count(), 2);
}

#[test]
fn legacy_file_loaded_without_generation_waits_for_correlation_and_dispatches_once() {
    let mut coordinator = ResumeCoordinator::default();
    coordinator.install(8, request());

    coordinator.mark_file_loaded(None, true, None);
    coordinator.mark_file_loaded(None, true, None);

    assert!(matches!(
        &coordinator.stage,
        ResumeStage::AwaitingCorrelation(_)
    ));
    assert_eq!(coordinator.command_count(), 0);

    coordinator.release_if_correlated(Some(8));
    coordinator.release_if_correlated(Some(8));
    coordinator.mark_file_loaded(None, true, Some(8));

    assert_eq!(coordinator.dispatch_generation(), Some(8));
    assert_eq!(coordinator.command_count(), 2);
}

#[test]
fn correlation_before_file_loaded_dispatches_once_after_file_loaded() {
    let mut coordinator = ResumeCoordinator::default();
    coordinator.install(8, request());

    coordinator.release_if_correlated(Some(8));

    assert!(matches!(
        &coordinator.stage,
        ResumeStage::AwaitingFileLoaded(_)
    ));
    assert_eq!(coordinator.dispatch_generation(), None);

    coordinator.mark_file_loaded(Some(8), true, Some(8));
    coordinator.mark_file_loaded(Some(8), true, Some(8));

    assert_eq!(coordinator.dispatch_generation(), Some(8));
    assert_eq!(coordinator.command_count(), 2);
}

#[test]
fn stale_file_loaded_and_correlation_generations_cannot_advance_resume() {
    let mut coordinator = ResumeCoordinator::default();
    coordinator.install(8, request());

    coordinator.mark_file_loaded(Some(7), false, Some(7));
    coordinator.release_if_correlated(Some(7));

    assert!(matches!(
        &coordinator.stage,
        ResumeStage::AwaitingFileLoaded(_)
    ));

    coordinator.mark_file_loaded(Some(8), true, None);
    coordinator.release_if_correlated(Some(7));

    assert!(matches!(
        &coordinator.stage,
        ResumeStage::AwaitingCorrelation(_)
    ));
    assert_eq!(coordinator.dispatch_generation(), None);

    coordinator.release_if_correlated(Some(8));
    assert_eq!(coordinator.dispatch_generation(), Some(8));
    assert_eq!(coordinator.command_count(), 2);
}

#[test]
fn staged_resume_ownership_transitions_once_without_dropping_request() {
    let mut load = ResumeLoad::from_request(Some(request()));

    assert!(load.is_restore_owned());
    assert_eq!(
        load.merge_transport(&PlayerCmd::SetVolume(25)),
        ResumeMerge::NotMerged
    );
    assert_eq!(
        load.merge_transport(&PlayerCmd::CyclePause),
        ResumeMerge::MergedOwned(ResumePurpose::SourceRecovery)
    );
    assert!(!load.is_restore_owned());
    assert_eq!(
        load.merge_transport(&PlayerCmd::CyclePause),
        ResumeMerge::Merged
    );
    assert_eq!(load.into_request(), Some(request()));
}

#[test]
fn staged_source_recovery_reports_ownership_only_on_the_first_transport_merge() {
    let mut load = ResumeLoad::from_request(Some(source_recovery_request(42.0)));

    assert_eq!(
        load.merge_transport(&PlayerCmd::interactive_seek(20.0)),
        ResumeMerge::MergedOwned(ResumePurpose::SourceRecovery)
    );
    assert_eq!(
        load.merge_transport(&PlayerCmd::CyclePause),
        ResumeMerge::Merged
    );
    assert!(load.owned_request().is_none());
    assert!(
        load.request()
            .is_some_and(|request| { request.position_secs == 20.0 && !request.paused })
    );
}

#[test]
fn cancellation_reports_only_owned_source_recovery_and_preserves_in_flight_telemetry() {
    let mut owned = ResumeCoordinator::default();
    owned.install(8, source_recovery_request(0.0));
    assert!(!owned.telemetry_is_some());
    assert!(matches!(
        owned.cancel_if_owned(),
        ResumeCancellation::Owned(ResumePurpose::SourceRecovery)
    ));
    assert!(!owned.telemetry_is_some());
    assert!(!owned.is_awaiting_boundary());
    assert_eq!(owned.dispatch_generation(), None);

    let mut in_flight = ResumeCoordinator::default();
    in_flight.install(8, source_recovery_request(42.0));
    in_flight.mark_file_loaded(Some(8), true, Some(8));
    in_flight.finish_dispatch();
    assert!(in_flight.source_recovery_matches(8));
    assert!(matches!(
        in_flight.cancel_if_owned(),
        ResumeCancellation::NotOwned
    ));
    assert!(in_flight.source_recovery_matches(8));
}
