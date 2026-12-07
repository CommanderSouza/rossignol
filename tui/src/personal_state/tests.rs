use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};

use super::transaction::{CommitPoint, TargetFile};
use super::*;

mod playlists;

fn track(id: &str) -> PortableTrack {
    PortableTrack {
        key: PortableTrackKey::Catalog {
            provider: "youtube".to_owned(),
            exact_catalog_id: id.to_owned(),
        },
        title: format!("title-{id}"),
        artist: "artist".to_owned(),
        album: None,
        duration_secs: Some(180),
        isrc: None,
    }
}

#[test]
fn contradictory_rating_repairs_to_disliked() {
    let song = crate::api::Song::remote(
        "same".to_owned(),
        "title".to_owned(),
        "artist".to_owned(),
        "3:00".to_owned(),
    );
    let mut library = crate::library::Library::default();
    library.toggle_favorite(&song);
    let mut signals = crate::signals::Signals::default();
    signals.toggle_dislike("same", "artist", 10);
    let state = state_from_runtime(
        &library,
        &crate::playlists::Playlists::default(),
        &signals,
        &crate::station::StationStore::default(),
    )
    .unwrap();
    let projection = project(&state).unwrap().runtime;
    assert!(projection.favorites.is_empty());
    assert!(
        projection
            .signals
            .tracks
            .values()
            .any(|signal| signal.disliked)
    );
}

#[test]
fn duplicate_playlist_entries_survive_and_cycles_are_repaired_deterministically() {
    let device = DeviceId::new(LOCAL_DEVICE_ID).unwrap();
    let playlist_id = PlaylistId::new("playlist").unwrap();
    let first = PlaylistEntryId::new("first").unwrap();
    let second = PlaylistEntryId::new("second").unwrap();
    let operations = vec![
        Operation::UpsertPlaylist {
            playlist_id: playlist_id.clone(),
            name: "Duplicates".to_owned(),
        },
        Operation::UpsertPlaylistEntry {
            playlist_id: playlist_id.clone(),
            entry_id: first.clone(),
            track: track("same"),
            after_entry_id: Some(second.clone()),
        },
        Operation::UpsertPlaylistEntry {
            playlist_id,
            entry_id: second,
            track: track("same"),
            after_entry_id: Some(first),
        },
    ];
    let mut state = PersonalStateV2::default();
    let mut observed = VersionVector::default();
    for (index, operation) in operations.into_iter().enumerate() {
        let dot = Dot {
            device_id: device.clone(),
            sequence: index as u64 + 1,
        };
        state.operations.push(OperationEnvelope {
            operation_id: format!("playlist-op-{}", index + 1),
            stamp: CausalStamp {
                dot: dot.clone(),
                observed: observed.clone(),
                recorded_at_unix: 10,
            },
            operation,
        });
        observed.observe(&dot);
        state.version_vector.observe(&dot);
    }
    state.normalize().unwrap();

    let projection = project(&state).unwrap();
    assert_eq!(projection.repaired_playlist_cycles, 1);
    assert_eq!(projection.runtime.playlists.len(), 1);
    assert_eq!(projection.runtime.playlists[0].entries.len(), 2);
    assert_eq!(
        projection.runtime.playlists[0].entries[0].entry_id.as_str(),
        "first",
        "the lowest causal edge is moved to the root"
    );
}

#[test]
fn crash_recovery_returns_only_the_old_or_complete_new_snapshot() {
    for point in [
        CommitPoint::Staged,
        CommitPoint::Manifest,
        CommitPoint::Committed,
        CommitPoint::Installed(TargetFile::Ledger),
        CommitPoint::Installed(TargetFile::Library),
        CommitPoint::Installed(TargetFile::Signals),
        CommitPoint::Installed(TargetFile::Playlists),
        CommitPoint::Installed(TargetFile::Station),
        CommitPoint::Completed,
    ] {
        let root = temp_root("transaction");
        let paths = PersonalStatePaths::for_data_root(root.clone());
        let old = PersonalStateCommit::prepare(
            state_from_runtime(
                &crate::library::Library::default(),
                &crate::playlists::Playlists::default(),
                &crate::signals::Signals::default(),
                &crate::station::StationStore::default(),
            )
            .unwrap(),
        )
        .unwrap();
        let old_state = old.commit(&paths).unwrap();

        let mut library = crate::library::Library::default();
        library.toggle_favorite(&crate::api::Song::remote(
            "new".to_owned(),
            "New".to_owned(),
            "Artist".to_owned(),
            "3:00".to_owned(),
        ));
        let candidate = reconcile_runtime(
            &old_state,
            &library,
            &crate::playlists::Playlists::default(),
            &crate::signals::Signals::default(),
            &crate::station::StationStore::default(),
        )
        .unwrap();
        let candidate = append_local_operation(
            &candidate,
            Operation::Listening {
                change: crate::listening::ListeningOperation::DeleteBookmark {
                    bookmark_id: crate::listening::BookmarkId::new("one").unwrap(),
                },
            },
            1,
        )
        .unwrap();
        let new = PersonalStateCommit::prepare(candidate).unwrap();
        let new_revision = new.state().revision;
        assert!(new.commit_with_failure_at(&paths, point).is_err());

        recover_pending_transactions(&paths).unwrap();
        let recovered = load_ledger(&paths).unwrap().expect("recovered ledger");
        let expected_revision = if matches!(point, CommitPoint::Staged | CommitPoint::Manifest) {
            old_state.revision
        } else {
            new_revision
        };
        assert_eq!(recovered.revision, expected_revision, "at {point:?}");
        assert_projection_files_match(&paths, &recovered);
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn an_older_commit_cannot_overwrite_a_newer_installed_revision() {
    let root = temp_root("revision-order");
    let paths = PersonalStatePaths::for_data_root(root.clone());
    let empty = PersonalStateCommit::prepare(
        state_from_runtime(
            &crate::library::Library::default(),
            &crate::playlists::Playlists::default(),
            &crate::signals::Signals::default(),
            &crate::station::StationStore::default(),
        )
        .unwrap(),
    )
    .unwrap()
    .commit(&paths)
    .unwrap();

    let mut first_library = crate::library::Library::default();
    first_library.toggle_favorite(&crate::api::Song::remote(
        "first".to_owned(),
        "First".to_owned(),
        "Artist".to_owned(),
        "3:00".to_owned(),
    ));
    let first_state = reconcile_runtime(
        &empty,
        &first_library,
        &crate::playlists::Playlists::default(),
        &crate::signals::Signals::default(),
        &crate::station::StationStore::default(),
    )
    .unwrap();
    let first = PersonalStateCommit::prepare(first_state).unwrap();

    let mut second_library = first_library;
    second_library.toggle_favorite(&crate::api::Song::remote(
        "second".to_owned(),
        "Second".to_owned(),
        "Artist".to_owned(),
        "3:00".to_owned(),
    ));
    let second_state = reconcile_runtime(
        first.state(),
        &second_library,
        &crate::playlists::Playlists::default(),
        &crate::signals::Signals::default(),
        &crate::station::StationStore::default(),
    )
    .unwrap();
    let second = PersonalStateCommit::prepare(second_state).unwrap();
    assert!(second.state().revision > first.state().revision);

    second.commit(&paths).unwrap();
    let result = first.commit(&paths).unwrap();
    assert_eq!(result.revision, second.state().revision);
    let installed = load_ledger(&paths).unwrap().unwrap();
    assert_eq!(installed, *second.state());
    assert_projection_files_match(&paths, &installed);
    std::fs::remove_dir_all(root).unwrap();
}

fn assert_projection_files_match(paths: &PersonalStatePaths, state: &PersonalStateV2) {
    let library: crate::library::Library =
        serde_json::from_slice(&std::fs::read(&paths.library).unwrap()).unwrap();
    let playlists: crate::playlists::Playlists =
        serde_json::from_slice(&std::fs::read(&paths.playlists).unwrap()).unwrap();
    let signals: crate::signals::Signals =
        serde_json::from_slice(&std::fs::read(&paths.signals).unwrap()).unwrap();
    let station: crate::station::StationStore =
        serde_json::from_slice(&std::fs::read(&paths.station).unwrap()).unwrap();
    assert_eq!(
        runtime_fingerprint(&library, &playlists, &signals, &station).unwrap(),
        project(state).unwrap().fingerprint
    );
}

fn temp_root(label: &str) -> std::path::PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let root = std::env::temp_dir().join(format!(
        "rossignol-personal-state-{label}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, AtomicOrdering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&root);
    root
}
