use crate::app::{App, PersistCmd};
use crate::persist::{PersistHandle, Snapshot};
use crate::util::delivery::DeliveryResult;

pub(super) fn admit(handle: &PersistHandle, app: &mut App, command: PersistCmd) -> DeliveryResult {
    match command {
        PersistCmd::Library
        | PersistCmd::Signals
        | PersistCmd::Playlists
        | PersistCmd::StationProfile => admit_personal_state(handle, app),
        PersistCmd::Downloads => handle.save(Snapshot::Downloads(app.download_store.clone())),
        PersistCmd::Config(config) => handle.save(Snapshot::Config(config)),
    }
}

fn admit_personal_state(handle: &PersistHandle, app: &mut App) -> DeliveryResult {
    let candidate = app
        .reconcile_personal_state(&app.playlists)
        .and_then(|state| {
            crate::personal_state::PersonalStateCommit::prepare_for_runtime(
                state,
                app.playlists.revision(),
            )
        });
    let commit = match candidate {
        Ok(commit) => commit,
        Err(error) => {
            tracing::error!(%error, "personal-state commit preparation failed");
            return Err(crate::util::delivery::DeliveryError::Closed);
        }
    };
    let (library, playlists, signals, station) = commit.runtime_stores();
    app.personal_state.replace_ledger(commit.state().clone());
    app.library = std::sync::Arc::new(library);
    app.playlists = std::sync::Arc::new(playlists);
    app.signals = std::sync::Arc::new(signals);
    app.station = station;
    handle.save(Snapshot::PersonalState(Box::new(commit)))
}

#[cfg(test)]
mod tests;
