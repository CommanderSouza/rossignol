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
