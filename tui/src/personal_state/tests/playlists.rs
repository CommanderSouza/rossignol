use super::*;

fn envelope(
    operation_id: &str,
    device_id: &str,
    sequence: u64,
    observed: VersionVector,
    operation: Operation,
) -> OperationEnvelope {
    OperationEnvelope {
        operation_id: operation_id.to_owned(),
        stamp: CausalStamp {
            dot: Dot {
                device_id: DeviceId::new(device_id).unwrap(),
                sequence,
            },
            observed,
            recorded_at_unix: 10,
        },
        operation,
    }
}

fn vector(entries: &[(&str, u64)]) -> VersionVector {
    VersionVector(
        entries
            .iter()
            .map(|(device_id, sequence)| (DeviceId::new(*device_id).unwrap(), *sequence))
            .collect(),
    )
}

fn state_with_operations(operations: Vec<OperationEnvelope>) -> PersonalStateV2 {
    let mut state = PersonalStateV2::default();
    for operation in &operations {
        state.version_vector.merge(&operation.stamp.observed);
        state.version_vector.observe(&operation.stamp.dot);
    }
    state.operations = operations;
    state
}

fn remove_after_upsert_operations() -> Vec<OperationEnvelope> {
    let playlist_id = PlaylistId::new("playlist").unwrap();
    let entry_id = PlaylistEntryId::new("entry").unwrap();
    vec![
        envelope(
            "upsert-playlist",
            LOCAL_DEVICE_ID,
            1,
            VersionVector::default(),
            Operation::UpsertPlaylist {
                playlist_id: playlist_id.clone(),
                name: "Playlist".to_owned(),
            },
        ),
        envelope(
            "upsert-entry",
            LOCAL_DEVICE_ID,
            2,
            vector(&[(LOCAL_DEVICE_ID, 1)]),
            Operation::UpsertPlaylistEntry {
                playlist_id: playlist_id.clone(),
                entry_id: entry_id.clone(),
                track: track("song"),
                after_entry_id: None,
            },
        ),
        envelope(
            "remove-entry",
            LOCAL_DEVICE_ID,
            3,
            vector(&[(LOCAL_DEVICE_ID, 2)]),
            Operation::RemovePlaylistEntry {
                playlist_id,
                entry_id,
                removed: true,
            },
        ),
    ]
}

#[test]
fn causally_later_remove_survives_every_operation_iteration_order() {
    let operations = remove_after_upsert_operations();
    for permutation in [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ] {
        let state = state_with_operations(
            permutation
                .into_iter()
                .map(|index| operations[index].clone())
                .collect(),
        );
        let projection = project(&state).unwrap();
        assert_eq!(projection.runtime.playlists.len(), 1);
        assert!(
            projection.runtime.playlists[0].entries.is_empty(),
            "causally later removal was lost for iteration order {permutation:?}"
        );
    }
}
