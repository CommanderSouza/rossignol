//! Deterministic, network-independent engagement compaction.
//!
//! This module only builds and merges the canonical personal-state checkpoint. Publishing that
//! checkpoint, collecting authenticated device acknowledgements, and deleting remote objects are
//! sync-protocol responsibilities.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use super::legacy::{ENGAGEMENT_EVENTS_MAX, sha256_hex};
use super::reducer::stamp_order;
use super::{
    CompactionCheckpoint, Operation, OperationEnvelope, PersonalStateError, PersonalStateV2,
    VersionVector,
};

const COMPACTION_HASH_KIND: &str = "yututui-engagement-compaction-v1";
pub(crate) const RAW_EVENT_RETENTION_SECS: i64 = 365 * 24 * 60 * 60;

/// Select a checkpoint without trusting or combining its unsigned acknowledgement cache.
pub(crate) fn select_checkpoint(
    left: Option<&CompactionCheckpoint>,
    right: Option<&CompactionCheckpoint>,
) -> Result<Option<CompactionCheckpoint>, PersonalStateError> {
    let selected = match (left, right) {
        (None, None) => return Ok(None),
        (Some(checkpoint), None) | (None, Some(checkpoint)) => checkpoint.clone(),
        (Some(left), Some(right)) if checkpoint_content_eq(left, right) => left.clone(),
        (Some(left), Some(right)) if left.compaction_generation > right.compaction_generation => {
            require_newer_checkpoint(left, right)?;
            left.clone()
        }
        (Some(left), Some(right)) if right.compaction_generation > left.compaction_generation => {
            require_newer_checkpoint(right, left)?;
            right.clone()
        }
        (Some(_), Some(_)) => return Err(checkpoint_fork()),
    };
    Ok(Some(without_acknowledgements(selected)))
}

pub(crate) fn operation_survives_checkpoint(
    checkpoint: Option<&CompactionCheckpoint>,
    operation: &OperationEnvelope,
) -> bool {
    let Some(checkpoint) = checkpoint else {
        return true;
    };
    !matches!(operation.operation, Operation::RecordEngagement { .. })
        && !matches!(operation.operation, Operation::Listening { .. })
        || !checkpoint.coverage.covers(&operation.stamp.dot)
        || match operation.operation {
            Operation::RecordEngagement { .. } => checkpoint
                .retained_engagement_operations
                .contains(&operation.operation_id),
            Operation::Listening { .. } => checkpoint
                .retained_listening_operations
                .contains(&operation.operation_id),
            _ => true,
        }
}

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

pub(crate) fn validate_checkpoint(
    state: &PersonalStateV2,
    checkpoint: &CompactionCheckpoint,
) -> Result<(), PersonalStateError> {
    if checkpoint.retained_engagement_operations.len() > ENGAGEMENT_EVENTS_MAX
        || checkpoint.retained_listening_operations.len() > super::model::MAX_OPERATIONS
        || checkpoint
            .coverage
            .0
            .iter()
            .any(|(device, sequence)| state.version_vector.observed(device) < *sequence)
        || !valid_hash(&checkpoint.checkpoint_id)
        || checkpoint
            .previous_checkpoint_hash
            .as_deref()
            .is_some_and(|hash| !valid_hash(hash))
    {
        return Err(PersonalStateError::InvalidOperation(
            "invalid engagement compaction checkpoint",
        ));
    }
    let expected = checkpoint_id_for(
        &state.dataset_id,
        checkpoint.compaction_generation,
        &checkpoint.coverage,
        checkpoint.previous_checkpoint_hash.as_deref(),
        &checkpoint.retained_engagement_operations,
        &checkpoint.retained_listening_operations,
        &state.operations,
    )?;
    if checkpoint.checkpoint_id != expected {
        return Err(PersonalStateError::InvalidOperation(
            "engagement compaction checkpoint hash does not match",
        ));
    }

    let operations = state
        .operations
        .iter()
        .map(|operation| (operation.operation_id.as_str(), operation))
        .collect::<BTreeMap<_, _>>();
    for operation_id in &checkpoint.retained_engagement_operations {
        let Some(operation) = operations.get(operation_id.as_str()) else {
            return Err(PersonalStateError::InvalidOperation(
                "compaction retained engagement operation is missing",
            ));
        };
        if !matches!(operation.operation, Operation::RecordEngagement { .. })
            || !checkpoint.coverage.covers(&operation.stamp.dot)
        {
            return Err(PersonalStateError::InvalidOperation(
                "compaction retained engagement operation is invalid",
            ));
        }
    }
    for operation_id in &checkpoint.retained_listening_operations {
        let Some(operation) = operations.get(operation_id.as_str()) else {
            return Err(PersonalStateError::InvalidOperation(
                "compaction retained listening operation is missing",
            ));
        };
        if !matches!(operation.operation, Operation::Listening { .. })
            || !checkpoint.coverage.covers(&operation.stamp.dot)
        {
            return Err(PersonalStateError::InvalidOperation(
                "compaction retained listening operation is invalid",
            ));
        }
    }
    if state.operations.iter().any(|operation| {
        matches!(operation.operation, Operation::RecordEngagement { .. })
            && checkpoint.coverage.covers(&operation.stamp.dot)
            && !checkpoint
                .retained_engagement_operations
                .contains(&operation.operation_id)
    }) {
        return Err(PersonalStateError::InvalidOperation(
            "compacted engagement operation was resurrected",
        ));
    }
    if state.operations.iter().any(|operation| {
        matches!(operation.operation, Operation::Listening { .. })
            && checkpoint.coverage.covers(&operation.stamp.dot)
            && !checkpoint
                .retained_listening_operations
                .contains(&operation.operation_id)
    }) {
        return Err(PersonalStateError::InvalidOperation(
            "compacted listening operation was resurrected",
        ));
    }
    Ok(())
}

fn require_newer_checkpoint(
    newer: &CompactionCheckpoint,
    older: &CompactionCheckpoint,
) -> Result<(), PersonalStateError> {
    if !vector_dominates(&newer.coverage, &older.coverage) {
        return Err(PersonalStateError::InvalidOperation(
            "compaction checkpoint coverage moved backwards",
        ));
    }
    if older.compaction_generation.checked_add(1) == Some(newer.compaction_generation)
        && newer.previous_checkpoint_hash.as_deref() != Some(older.checkpoint_id.as_str())
    {
        return Err(checkpoint_fork());
    }
    Ok(())
}

fn checkpoint_fork() -> PersonalStateError {
    PersonalStateError::InvalidOperation("compaction checkpoint history forked")
}

fn vector_dominates(candidate: &VersionVector, ancestor: &VersionVector) -> bool {
    ancestor
        .0
        .iter()
        .all(|(device, sequence)| candidate.observed(device) >= *sequence)
}

fn checkpoint_content_eq(left: &CompactionCheckpoint, right: &CompactionCheckpoint) -> bool {
    left.checkpoint_id == right.checkpoint_id
        && left.compaction_generation == right.compaction_generation
        && left.coverage == right.coverage
        && left.previous_checkpoint_hash == right.previous_checkpoint_hash
        && left.retained_engagement_operations == right.retained_engagement_operations
        && left.retained_listening_operations == right.retained_listening_operations
        && left.leader_authorization == right.leader_authorization
}

fn without_acknowledgements(mut checkpoint: CompactionCheckpoint) -> CompactionCheckpoint {
    checkpoint.acknowledged_by.clear();
    checkpoint
}

#[derive(Serialize)]
struct CheckpointHashMaterial<'a> {
    kind: &'static str,
    dataset_id: &'a str,
    compaction_generation: u64,
    coverage: &'a VersionVector,
    previous_checkpoint_hash: Option<&'a str>,
    retained_engagement_operations: &'a BTreeSet<String>,
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    retained_listening_operations: &'a BTreeSet<String>,
    // Commit to every surviving covered operation, not only engagement ids. Otherwise an older
    // state could replace a pruned engagement dot with a rating or membership operation.
    retained_covered_operations: Vec<&'a OperationEnvelope>,
}

pub(crate) fn checkpoint_id_for(
    dataset_id: &str,
    compaction_generation: u64,
    coverage: &VersionVector,
    previous_checkpoint_hash: Option<&str>,
    retained_engagement_operations: &BTreeSet<String>,
    retained_listening_operations: &BTreeSet<String>,
    operations: &[OperationEnvelope],
) -> Result<String, PersonalStateError> {
    let mut retained_covered_operations = operations
        .iter()
        .filter(|operation| {
            coverage.covers(&operation.stamp.dot)
                && (!matches!(operation.operation, Operation::RecordEngagement { .. })
                    || retained_engagement_operations.contains(&operation.operation_id))
                && (!matches!(operation.operation, Operation::Listening { .. })
                    || retained_listening_operations.contains(&operation.operation_id))
        })
        .collect::<Vec<_>>();
    retained_covered_operations.sort_by(|left, right| {
        left.stamp
            .dot
            .cmp(&right.stamp.dot)
            .then(left.operation_id.cmp(&right.operation_id))
    });
    retained_covered_operations.dedup_by(|left, right| left.operation_id == right.operation_id);
    let material = CheckpointHashMaterial {
        kind: COMPACTION_HASH_KIND,
        dataset_id,
        compaction_generation,
        coverage,
        previous_checkpoint_hash,
        retained_engagement_operations,
        retained_listening_operations,
        retained_covered_operations,
    };
    Ok(sha256_hex(&serde_json::to_vec(&material)?))
}

fn valid_hash(hash: &str) -> bool {
    hash.len() == 64
        && hash
            .bytes()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
}
