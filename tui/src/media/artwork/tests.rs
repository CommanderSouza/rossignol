
use super::*;
use std::io::Cursor;

fn temp_dir(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "rossignol-media-artwork-{name}-{}",
        std::process::id()
    ))
}

fn png_bytes(width: u32, height: u32) -> Vec<u8> {
    let img = image::RgbImage::from_pixel(width, height, image::Rgb([90, 120, 150]));
    let mut out = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(img)
        .write_to(&mut out, image::ImageFormat::Png)
        .unwrap();
    out.into_inner()
}

#[test]
fn youtube_ids_keep_their_name() {
    assert_eq!(cache_file_name("dQw4w9WgXcQ"), "dQw4w9WgXcQ.jpg");
    assert_eq!(cache_file_name("a-b_c"), "a-b_c.jpg");
    let max_safe = "a".repeat(64);
    assert_eq!(cache_file_name(&max_safe), format!("{max_safe}.jpg"));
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
fn remote_url_uses_hqdefault() {
    assert_eq!(
        remote_thumbnail_url("abc"),
        "https://i.ytimg.com/vi/abc/hqdefault.jpg"
    );
}

struct RecoveryLatchReset;

impl Drop for RecoveryLatchReset {
    fn drop(&mut self) {
        crate::persist::clear_startup_recovery_error_for_test();
    }
}

#[test]
fn late_recovery_revoke_preserves_cache_entries_during_prune() {
    let dir = temp_dir("recovery-prune");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("old.jpg");
    let file = std::fs::File::create(&path).unwrap();
    file.set_len(CACHE_MAX_BYTES + 1).unwrap();
    drop(file);

    let reset = RecoveryLatchReset;
    crate::persist::latch_startup_recovery_error_for_test(crate::persist::StoreKind::Downloads);
    prune_cache(&dir);
    assert!(
        path.exists(),
        "recovery-owned cache entry must not be pruned"
    );

    drop(reset);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn pending_artwork_replaces_a_key_and_services_the_newest_first() {
    let mut pending = PendingArtwork::new(2);
    assert_eq!(
        pending.insert(
            "a".to_owned(),
            ArtQuery::Youtube {
                id: "old".to_owned(),
            },
        ),
        PendingInsert {
            replaced_existing: false,
            evicted_oldest: false,
        }
    );
    assert!(
        pending
            .insert(
                "a".to_owned(),
                ArtQuery::Youtube {
                    id: "new".to_owned(),
                },
            )
            .replaced_existing
    );
    assert_eq!(
        pending.pop_newest(),
        Some((
            "a".to_owned(),
            ArtQuery::Youtube {
                id: "new".to_owned(),
            },
        ))
    );
    assert!(pending.pop_newest().is_none());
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

#[test]
fn artwork_handle_reports_coalescing_and_closed_actor() {
    let (cache, wake_rx) = actor_channel();
    assert_eq!(
        cache.request("a".to_owned(), ArtQuery::Youtube { id: "old".into() },),
        Ok(DeliveryReceipt::Enqueued)
    );
    assert!(matches!(
        cache.request("a".to_owned(), ArtQuery::Youtube { id: "new".into() },),
        Ok(DeliveryReceipt::Coalesced {
            replaced_existing: true,
            evicted_oldest: false,
        })
    ));

    drop(wake_rx);
    assert_eq!(
        cache.request("b".to_owned(), ArtQuery::Youtube { id: "b".into() },),
        Err(DeliveryError::Closed)
    );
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

#[tokio::test]
async fn store_processed_center_crops_and_downscales_to_square_jpeg() {
    let dir = temp_dir("square");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("cover.jpg");

    assert!(store_processed(png_bytes(1200, 800), &path).await);
    let stored = image::open(&path).unwrap();
    assert_eq!((stored.width(), stored.height()), (MAX_DIM, MAX_DIM));

    let _ = std::fs::remove_dir_all(&dir);
}
