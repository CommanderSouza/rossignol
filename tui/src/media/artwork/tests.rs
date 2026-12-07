use super::*;

fn temp_dir(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "rossignol-media-artwork-{name}-{}",
        std::process::id()
    ))
}

#[test]
fn unsafe_keys_are_hashed() {
    let name = cache_file_name("local:/home/user/음악/track.m4a");
    assert!(name.starts_with('h') && name.ends_with(".jpg"), "{name}");
    assert!(!name.contains('/'));
    // Stable: the same key always maps to the same file.
    assert_eq!(name, cache_file_name("local:/home/user/음악/track.m4a"));

    let empty = cache_file_name("");
    assert!(empty.starts_with('h') && empty.ends_with(".jpg"), "{empty}");
    let too_long = cache_file_name(&"a".repeat(65));
    assert!(
        too_long.starts_with('h') && too_long.ends_with(".jpg"),
        "{too_long}"
    );
}

#[test]
fn pending_artwork_evicts_the_oldest_key_at_capacity() {
    let mut pending = PendingArtwork::new(2);
    pending.insert("a".to_owned(), ArtQuery::Youtube { id: "a".into() });
    pending.insert("b".to_owned(), ArtQuery::Youtube { id: "b".into() });
    assert!(
        pending
            .insert("c".to_owned(), ArtQuery::Youtube { id: "c".into() },)
            .evicted_oldest
    );

    assert_eq!(pending.pop_newest().map(|(key, _)| key), Some("c".into()));
    assert_eq!(pending.pop_newest().map(|(key, _)| key), Some("b".into()));
    assert!(pending.pop_newest().is_none());
}

#[tokio::test]
async fn store_processed_rejects_invalid_image_bytes_without_creating_cache_file() {
    let dir = temp_dir("invalid");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("bad.jpg");

    assert!(!store_processed(b"not an image".to_vec(), &path).await);
    assert!(!path.exists());

    let _ = std::fs::remove_dir_all(&dir);
}
