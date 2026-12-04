use std::ops::Deref;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use super::{
    AcceptedJournalOrder, JournalIntent, JournalOrder, OwnedSnapshot, PanicOwnedOperation,
    PanicShadow, PanicShadowSealed, Snapshot, StoreKind, debounce,
};

pub(super) enum PendingAction {
    Save(Arc<OwnedSnapshot>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum SnapshotPublication {
    OrderingUnavailable(Arc<str>),
    NeedsJournal,
    JournalResolved,
}

impl SnapshotPublication {
    fn from_accepted(accepted: &AcceptedJournalOrder) -> Self {
        match &accepted.error {
            Some(error) => Self::OrderingUnavailable(Arc::clone(error)),
            None => Self::NeedsJournal,
        }
    }

    pub(super) fn ensure_ordering(&self) -> std::io::Result<()> {
        match self {
            Self::OrderingUnavailable(error) => Err(std::io::Error::other(error.to_string())),
            Self::NeedsJournal | Self::JournalResolved => Ok(()),
        }
    }

    pub(super) fn needs_journal(&self) -> bool {
        matches!(self, Self::NeedsJournal)
    }

    fn resolve_journal(&mut self) {
        if matches!(self, Self::NeedsJournal) {
            *self = Self::JournalResolved;
        }
    }
}

#[derive(Clone)]
pub(super) struct PendingOperation {
    pub(super) order: JournalOrder,
    kind: StoreKind,
    publication: SnapshotPublication,
    action: Arc<PendingAction>,
}

impl PendingOperation {
    pub(super) fn save(snapshot: Snapshot, accepted: AcceptedJournalOrder) -> Self {
        let publication = SnapshotPublication::from_accepted(&accepted);
        let snapshot = OwnedSnapshot::from(snapshot);
        let kind = snapshot.kind();
        Self {
            order: accepted.order,
            kind,
            publication,
            action: Arc::new(PendingAction::Save(Arc::new(snapshot))),
        }
    }


    pub(super) fn kind(&self) -> StoreKind {
        self.kind
    }

    pub(super) fn ordinary_personal_state_commit(
        &self,
    ) -> Option<Result<(u64, String), crate::personal_state::PersonalStateError>> {
        match self.action.as_ref() {
            PendingAction::Save(snapshot) => snapshot.ordinary_personal_state_commit(),
        }
    }

    pub(super) fn action(&self) -> &PendingAction {
        self.action.as_ref()
    }

    pub(super) fn label(&self) -> &'static str {
        match self.action.as_ref() {
            PendingAction::Save(snapshot) => snapshot.label(),
        }
    }

    pub(super) fn storage_path(&self) -> Option<PathBuf> {
        match self.action.as_ref() {
            PendingAction::Save(snapshot) => snapshot.storage_path(),
        }
    }

    pub(super) fn write(&self) -> std::io::Result<()> {
        match self.action.as_ref() {
            PendingAction::Save(snapshot) => snapshot.write(),
        }
    }

    pub(super) fn publication(&self) -> &SnapshotPublication {
        &self.publication
    }

    #[cfg(test)]
    pub(super) fn resolve_journal_for_test(&mut self) {
        self.publication.resolve_journal();
    }

    pub(super) fn debounce(&self) -> Duration {
        match self.action.as_ref() {
            PendingAction::Save(_) => debounce(self.kind),
        }
    }

    pub(super) fn journal_intent(&self) -> Option<JournalIntent> {
        if !self.publication.needs_journal() {
            return None;
        }
        match self.action.as_ref() {
            PendingAction::Save(snapshot) => {
                let path = snapshot.storage_path()?;
                let bytes = match snapshot.to_json_bytes() {
                    Ok(bytes) => bytes,
                    Err(error) => {
                        tracing::warn!(
                            store = snapshot.kind().label(),
                            error = %error,
                            "failed to encode persistence intent"
                        );
                        return None;
                    }
                };
                Some(JournalIntent::Replace {
                    order: self.order,
                    kind: snapshot.kind(),
                    path,
                    bytes,
                })
            }
        }
    }

    #[cfg(test)]
    pub(super) fn snapshot(&self) -> Option<&OwnedSnapshot> {
        match self.action.as_ref() {
            PendingAction::Save(snapshot) => Some(snapshot),
        }
    }
}

/// A pending-map value covered by an equal or newer panic-time owner.
///
/// The constructor is intentionally private to the publication helpers below. Actor code can
/// move or requeue this value, but cannot create pending work that the panic hook does not own.
#[derive(Clone)]
pub(super) struct ShadowCoveredOperation(PendingOperation);

impl ShadowCoveredOperation {
    #[cfg(test)]
    pub(super) fn for_test(operation: PendingOperation) -> Self {
        Self(operation)
    }

    #[cfg(test)]
    pub(super) fn pending_clone(&self) -> PendingOperation {
        self.0.clone()
    }
}

impl Deref for ShadowCoveredOperation {
    type Target = PendingOperation;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

pub(super) fn publish_pending_operation(
    shadow: &PanicShadow,
    operation: PendingOperation,
) -> Result<ShadowCoveredOperation, PanicShadowSealed> {
    shadow.publish(PanicOwnedOperation::Pending(Arc::new(operation.clone())))?;
    Ok(ShadowCoveredOperation(operation))
}

pub(super) fn publish_pending_batch(
    shadow: &PanicShadow,
    operations: Vec<PendingOperation>,
) -> Result<Vec<ShadowCoveredOperation>, PanicShadowSealed> {
    let shadow_operations = operations
        .iter()
        .cloned()
        .map(|operation| PanicOwnedOperation::Pending(Arc::new(operation)))
        .collect();
    shadow.publish_batch(shadow_operations)?;
    Ok(operations.into_iter().map(ShadowCoveredOperation).collect())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SnapshotAdmission {
    Open,
    Sealed,
}

#[path = "snapshot_state/pending_queue.rs"]
mod pending_queue;
pub(super) use pending_queue::{JournalCompletion, PendingQueue};
