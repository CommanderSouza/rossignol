
use super::*;
use crate::tui::{OutputOperationPhase, OutputOperationSnapshot};

fn operation(label: &'static str, phase: OutputOperationPhase) -> OutputOperationSnapshot {
    OutputOperationSnapshot {
        label,
        generation: 7,
        elapsed: Duration::from_secs(1),
        phase,
        expired: false,
    }
}

#[test]
fn output_operation_phases_map_to_actionable_liveness_stages() {
    assert_eq!(
        output_operation_stage(operation(
            "cursor-position probe",
            OutputOperationPhase::Preparing,
        )),
        LivenessStage::CprWait
    );
    assert_eq!(
        output_operation_stage(operation(
            "cursor-position probe",
            OutputOperationPhase::Writing,
        )),
        LivenessStage::CprWrite
    );
    assert_eq!(
        output_operation_stage(operation("terminal frame", OutputOperationPhase::Preparing)),
        LivenessStage::OwnerRender
    );
    assert_eq!(
        output_operation_stage(operation("terminal frame", OutputOperationPhase::Flushing)),
        LivenessStage::OwnerFlush
    );
    assert_eq!(
        output_operation_stage(operation("terminal restore", OutputOperationPhase::Writing)),
        LivenessStage::Restore
    );
}

#[test]
fn only_an_owner_operation_uses_its_shorter_deadline_as_fatal() {
    let mut expired = operation("terminal frame", OutputOperationPhase::Preparing);
    expired.expired = true;
    assert!(owner_output_operation_expired(
        Some(expired),
        Some(OutputRole::Owner)
    ));
    assert!(
        !owner_output_operation_expired(Some(expired), Some(OutputRole::Liveness)),
        "a CPR write timeout must return through the two-observation ambiguity policy"
    );
    assert!(!owner_output_operation_expired(Some(expired), None));
}
