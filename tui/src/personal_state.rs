//! The personal-state ledger of this device: ratings, history, playlists, bookmarks, resume
//! points and DJ presets as an append-only operation log. The runtime stores (library,
//! playlists, signals, station) are projections of it.

mod compaction;
mod coordinator;
pub(crate) mod runtime_stores;
mod model;
mod reducer;
mod transaction;

pub(crate) use coordinator::{append_local_operation, reconcile_runtime, state_from_runtime};
pub use runtime_stores::RuntimeProjection;
pub use model::{
    CausalStamp, DeviceId, Dot, EngagementKind, LOCAL_DEVICE_ID, Operation, OperationEnvelope,
    PERSONAL_STATE_KIND, PERSONAL_STATE_SCHEMA_VERSION, PersonalStateError, PersonalStateV2,
    PlaylistEntryId, PlaylistId, PortableTrack, PortableTrackKey, Rating, VersionVector,
};
pub(crate) use reducer::runtime_fingerprint;
pub use reducer::{PersonalProjection, project};
pub(crate) use transaction::load_ledger;
pub use transaction::{PersonalStateCommit, PersonalStatePaths, recover_pending_transactions};

#[cfg(test)]
mod tests;
