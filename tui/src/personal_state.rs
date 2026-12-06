//! Mergeable, portable personal and recommendation state.
//!
//! The v2 ledger is the synchronization source of truth. Existing runtime stores remain
//! projections so the playback and recommendation paths do not depend on a network backend.

mod compaction;
mod coordinator;
mod import;
pub(crate) mod legacy;
mod model;
mod reducer;
mod transaction;

pub use coordinator::{
    append_listening, append_operation_as, listening_device_id, reconcile_runtime_as,
};
pub(crate) use coordinator::{append_local_operation, reconcile_runtime};
pub use import::{ImportPlan, ImportSummary, plan_import};
pub use legacy::{LegacyProjection, legacy_state};
#[cfg(test)]
pub(crate) use model::derive_device_registry;
pub(crate) use model::refresh_device_registry;
pub use model::{
    CausalStamp, CompactionCheckpoint, CompactionLeaderAuthorization, DeviceId,
    DevicePublicIdentity, DeviceRecord, DeviceRegistry, Dot, EngagementKind, Operation,
    OperationEnvelope, OperationOrigin, PERSONAL_STATE_KIND,
    PERSONAL_STATE_LISTENING_SCHEMA_VERSION, PERSONAL_STATE_SCHEMA_VERSION, PersonalStateError,
    PersonalStateMetadata, PersonalStateV2, PlaylistEntryId, PlaylistId, PortableTrack,
    PortableTrackKey, Rating, VersionVector,
};
pub(crate) use reducer::runtime_fingerprint;
pub use reducer::{MergeSummary, PersonalProjection, merge, project};
pub use transaction::{PersonalStateCommit, PersonalStatePaths, recover_pending_transactions};
pub(crate) use transaction::{load_ledger, load_ledger_read_only};

#[cfg(test)]
mod import_tests;
#[cfg(test)]
mod tests;
