//! Bounded retention of raw engagement events.

use std::collections::BTreeMap;

use super::legacy::ENGAGEMENT_EVENTS_MAX;
use super::reducer::stamp_order;
use super::{Operation, OperationEnvelope};

pub(crate) const RAW_EVENT_RETENTION_SECS: i64 = 365 * 24 * 60 * 60;

pub(crate) fn retained_engagement_operation_ids(
    operations: &[OperationEnvelope],
    now_unix: i64,
) -> Vec<String> {
    let mut winners = BTreeMap::<&str, &OperationEnvelope>::new();
    for operation in operations {
        let Operation::RecordEngagement { event_id, .. } = &operation.operation else {
            continue;
        };
        let replace = winners.get(event_id.as_str()).is_none_or(|current| {
            stamp_order(
                &operation.stamp,
                &operation.operation_id,
                &current.stamp,
                &current.operation_id,
            )
            .is_gt()
        });
        if replace {
            winners.insert(event_id, operation);
        }
    }

    let cutoff = now_unix.saturating_sub(RAW_EVENT_RETENTION_SECS);
    let mut retained = winners
        .into_iter()
        .filter(|(_, operation)| {
            // Legacy imports use zero when the original store had no trustworthy event time.
            // Preserve those events until the deterministic 20,000-event cap evicts them.
            operation.stamp.recorded_at_unix == 0 || operation.stamp.recorded_at_unix >= cutoff
        })
        .collect::<Vec<_>>();
    retained.sort_by(|(left_event_id, left), (right_event_id, right)| {
        right
            .stamp
            .recorded_at_unix
            .cmp(&left.stamp.recorded_at_unix)
            .then(right.stamp.dot.cmp(&left.stamp.dot))
            .then(left_event_id.cmp(right_event_id))
    });
    retained.truncate(ENGAGEMENT_EVENTS_MAX);
    retained.reverse();
    retained
        .into_iter()
        .map(|(_, operation)| operation.operation_id.clone())
        .collect()
}
