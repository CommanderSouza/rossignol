use super::*;

/// Same label+sequence scheme as `test_util::isolated_dir_pair`: the pid+nanos key this
/// replaced could hand two tests the same directory when the clock resolved coarsely.
fn temp_dir(label: &str) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(0);
    let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "rossignol-local-index-test-{label}-{}-{sequence}",
        std::process::id()
    ))
}

#[test]
fn index_round_trips_tracks() {
    let dir = temp_dir("round-trip");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("local-index.json");
    let mut index = LocalIndex::default();
    index.upsert_track(LocalTrack::untagged(dir.join("b.mp3"), 10, 20));
    index.upsert_track(LocalTrack::untagged(dir.join("a.flac"), 11, 21));

    index.save(&path).unwrap();
    let loaded = LocalIndex::load(&path);

    assert_eq!(loaded.schema_version, INDEX_SCHEMA_VERSION);
    assert_eq!(loaded.tracks.len(), 2);
    assert_eq!(loaded.tracks[0].title, "a");

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn corrupt_index_load_preserves_bad_copy() {
    let dir = temp_dir("corrupt-preserve");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("local-index.json");
    std::fs::write(&path, b"{not json").unwrap();

    let loaded = LocalIndex::load_with_diagnostics(&path);

    assert!(loaded.index.tracks.is_empty());
    assert_eq!(loaded.warnings.len(), 1);
    let backup = loaded.warnings[0]
        .backup_path
        .as_ref()
        .expect("corrupt index should preserve a bad copy");
    assert_eq!(std::fs::read(backup).unwrap(), b"{not json");
    assert!(backup.ends_with("local-index.json.bad"));

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn unsupported_schema_version_loads_empty_and_preserves_bad_copy() {
    let dir = temp_dir("unsupported-schema");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("local-index.json");
    let contents = br#"{"schema_version":999,"tracks":[],"updated_at":1}"#;
    std::fs::write(&path, contents).unwrap();

    let loaded = LocalIndex::load_with_diagnostics(&path);

    assert!(loaded.index.tracks.is_empty());
    assert_eq!(loaded.warnings.len(), 1);
    assert!(loaded.warnings[0].message.contains("newer than supported"));
    let backup = loaded.warnings[0]
        .backup_path
        .as_ref()
        .expect("unsupported index should preserve a bad copy");
    assert_eq!(std::fs::read(backup).unwrap(), contents);

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn oversized_index_loads_empty_and_moves_original_aside() {
    let dir = temp_dir("oversized");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("local-index.json");
    let contents = br#"{"schema_version":1,"tracks":[],"updated_at":1}"#;
    std::fs::write(&path, contents).unwrap();

    let loaded = LocalIndex::load_with_diagnostics_limited(&path, 8);

    assert!(loaded.index.tracks.is_empty());
    assert_eq!(loaded.warnings.len(), 1);
    assert!(loaded.warnings[0].message.contains("too large"));
    let backup = loaded.warnings[0]
        .backup_path
        .as_ref()
        .expect("oversized index should be moved aside");
    assert_eq!(std::fs::read(backup).unwrap(), contents);
    assert!(!path.exists());

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn find_unchanged_matches_fingerprint() {
    let track = LocalTrack::untagged(PathBuf::from("/music/a.mp3"), 10, 20);
    let mut index = LocalIndex::default();
    index.upsert_track(track.clone());

    assert_eq!(
        index.find_unchanged(&track.fingerprint).map(|t| &t.id),
        Some(&track.id)
    );
}

#[test]
fn remove_missing_keeps_only_seen_ids() {
    let keep = LocalTrack::untagged(PathBuf::from("/music/keep.mp3"), 10, 20);
    let drop = LocalTrack::untagged(PathBuf::from("/music/drop.mp3"), 11, 21);
    let mut index = LocalIndex::default();
    index.set_tracks(vec![keep.clone(), drop]);

    index.remove_missing(std::slice::from_ref(&keep.id));

    assert_eq!(index.tracks.len(), 1);
    assert_eq!(index.tracks[0].id, keep.id);
}

#[test]
fn lenient_recovery_still_rescues_valid_tracks_when_direct_parse_fails() {
    let dir = temp_dir("lenient-recovery");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("local-index.json");
    let track = LocalTrack::untagged(dir.join("song.flac"), 42, 100);
    let payload = serde_json::json!({
        "schema_version": INDEX_SCHEMA_VERSION,
        "tracks": [track],
        "updated_at": "not-an-integer",
    });
    std::fs::write(&path, serde_json::to_vec(&payload).unwrap()).unwrap();

    let loaded = LocalIndex::load_with_diagnostics(&path);

    assert!(loaded.warnings.is_empty());
    assert_eq!(loaded.index.tracks.len(), 1);
    assert_eq!(loaded.index.tracks[0].title, "song");
    assert_eq!(loaded.index.updated_at, 0);

    let _ = std::fs::remove_dir_all(dir);
}
