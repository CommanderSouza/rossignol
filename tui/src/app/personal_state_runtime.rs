//! Canonical personal-state ledger held by the primary owner.

use std::sync::Arc;

use super::*;

/// Canonical personal-state ledger plus the owner-only values derived from it.
#[derive(Default)]
pub(crate) struct PersonalStateRuntime {
    pub(crate) ledger: crate::personal_state::PersonalStateV2,
    pub(crate) device_id: Option<crate::personal_state::DeviceId>,
    pub(crate) listening: crate::listening::ListeningPlaybackState,
}

impl PersonalStateRuntime {
    pub(crate) fn replace_ledger(&mut self, state: crate::personal_state::PersonalStateV2) {
        self.ledger = state;
    }
}

impl App {
    pub(crate) fn install_personal_state_runtime(
        &mut self,
        state: crate::personal_state::PersonalStateV2,
    ) -> Result<(), crate::personal_state::PersonalStateError> {
        let prepared = crate::personal_state::PersonalStateCommit::prepare_for_runtime(
            state,
            self.playlists.revision(),
        )?;
        let (library, mut playlists, signals, station) = prepared.runtime_stores();
        playlists.inherit_revision_from(&self.playlists);
        self.personal_state.replace_ledger(prepared.state().clone());
        self.library = Arc::new(library);
        self.playlists = Arc::new(playlists);
        self.signals = Arc::new(signals);
        self.station = station;
        self.library_rows_cache.borrow_mut().take();
        self.favorite_index.borrow_mut().take();
        self.playlist_rows_cache.borrow_mut().take();
        self.all_count_cache.set(None);
        self.clamp_library_selection();
        Ok(())
    }
}
