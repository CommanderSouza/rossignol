//! User-facing startup status for recorder recovery capacity gates.

pub(super) fn recorder_capacity_blocked_status(
    report: &crate::recorder::job::RecoveryReport,
) -> String {
    if report.admission_uncertain {
        let detail = report
            .warnings
            .first()
            .map(String::as_str)
            .unwrap_or("recovery inventory could not be verified");
        format!("Automatic recording paused: recovery inventory is uncertain — {detail}")
    } else {
        format!(
            "Automatic recording paused: {} pending / {} bytes",
            report.pending, report.pending_bytes
        )
    }
}
