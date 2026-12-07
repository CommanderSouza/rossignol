
use super::*;
use crate::api::Song;

fn snapshot(id: &str) -> QueueSnapshot {
    QueueSnapshot {
        songs: vec![Song::remote(id, format!("title-{id}"), "artist", "3:00")],
        order: vec![0],
        cursor: 0,
        shuffle: false,
        repeat: crate::queue::Repeat::Off,
    }
}

#[test]
fn session_cache_round_trips_the_queue() {
    let dir = std::env::temp_dir().join(format!(
        "rossignol-session-round-trip-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    safe_fs::ensure_private_dir(&dir).unwrap();
    let path = dir.join("session.json");

    SessionCache::with_queue(snapshot("one"))
        .save_to_path(&path)
        .unwrap();
    let loaded = SessionCache::load_from_path(&path);

    assert_eq!(
        loaded
            .active_queue()
            .and_then(|snapshot| snapshot.songs.first())
            .map(|song| song.video_id.as_str()),
        Some("one")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn missing_cache_has_no_queue() {
    let path =
        std::env::temp_dir().join(format!("rossignol-session-missing-{}", std::process::id()));
    let _ = std::fs::remove_file(&path);

    assert!(SessionCache::load_from_path(&path).active_queue().is_none());
}

#[test]
fn stale_schema_or_app_version_discards_transient_cache() {
    let path = std::env::temp_dir().join(format!("rossignol-session-stale-{}", std::process::id()));
    let mut stale = SessionCache::with_queue(snapshot("old"));
    stale.schema_version = 1;
    stale.app_version = "0.0.0".to_owned();
    std::fs::write(&path, serde_json::to_vec(&stale).unwrap()).unwrap();

    assert!(SessionCache::load_from_path(&path).active_queue().is_none());
    let _ = std::fs::remove_file(&path);
}
