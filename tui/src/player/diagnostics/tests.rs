
use super::*;

fn snapshot(diagnostics: &ProductionDiagnostics) -> Snapshot {
    diagnostics
        .state
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .snapshot
        .clone()
}

#[test]
fn gesture_seek_restart_and_pause_counters_are_deterministic() {
    let diagnostics = ProductionDiagnostics::default();
    diagnostics.update_at(10, |state, _| {
        bump(&mut state.snapshot.scrub_started, 1);
        bump(&mut state.snapshot.scrub_cancelled, 1);
        bump(&mut state.snapshot.scrub_committed, 1);
        bump(&mut state.snapshot.interactive_admitted, 3);
        bump(&mut state.snapshot.interactive_coalesced, 1);
        bump(&mut state.snapshot.interactive_dispatched, 2);
        state.dirty = true;
    });
    diagnostics.update_at(125, |state, now| {
        record_paused_for_cache(state, Some(7), true, now);
    });
    diagnostics.update_at(200, |state, now| {
        record_paused_for_cache(state, Some(7), true, now);
    });
    diagnostics.update_at(425, |state, now| {
        record_paused_for_cache(state, Some(7), false, now);
        bump(&mut state.snapshot.final_restart_count, 1);
        bump(&mut state.snapshot.final_restart_total_ms, 300);
        state.snapshot.final_restart_max_ms = 300;
        bump(&mut state.snapshot.stale_restarts, 1);
    });

    let snapshot = snapshot(&diagnostics);
    assert_eq!(snapshot.scrub_started, 1);
    assert_eq!(snapshot.scrub_cancelled, 1);
    assert_eq!(snapshot.scrub_committed, 1);
    assert_eq!(snapshot.interactive_admitted, 3);
    assert_eq!(snapshot.interactive_coalesced, 1);
    assert_eq!(snapshot.interactive_dispatched, 2);
    assert_eq!(snapshot.final_restart_count, 1);
    assert_eq!(snapshot.final_restart_total_ms, 300);
    assert_eq!(snapshot.final_restart_max_ms, 300);
    assert_eq!(snapshot.stale_restarts, 1);
    assert_eq!(snapshot.paused_for_cache_count, 1);
    assert_eq!(snapshot.paused_for_cache_total_ms, 300);
}

#[test]
fn summaries_are_rate_bounded_and_reason_maps_are_finite_vocabularies() {
    let diagnostics = ProductionDiagnostics::default();
    let mut state = State::default();
    state.snapshot.scrub_started = 1;
    state.dirty = true;
    assert!(take_summary(&mut state, SUMMARY_INTERVAL_MS - 1, false).is_none());
    assert!(take_summary(&mut state, SUMMARY_INTERVAL_MS, false).is_some());
    state.dirty = true;
    assert!(take_summary(&mut state, SUMMARY_INTERVAL_MS + 1, false).is_none());
    assert!(take_summary(&mut state, SUMMARY_INTERVAL_MS + 1, true).is_some());

    diagnostics.update_at(1, |state, _| {
        bump_map(&mut state.snapshot.source_recovery_causes, "http_forbidden");
        bump_map(
            &mut state.snapshot.source_recovery_outcomes,
            SourceRecoveryOutcome::ResumeDispatched.id(),
        );
    });
    let snapshot = snapshot(&diagnostics);
    assert_eq!(snapshot.source_recovery_causes.len(), 1);
    assert_eq!(snapshot.source_recovery_outcomes.len(), 1);
}
