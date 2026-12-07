
use super::*;
use std::io::Cursor;
use std::time::Duration;

#[tokio::test]
async fn watch_channel_coalesces_a_burst_to_the_newest() {
    let (tx, mut rx) = watch::channel(None);
    for i in 0..5 {
        tx.send(Some(ArtworkCmd::Fetch {
            video_id: format!("v{i}"),
            source: ArtSource::Remote {
                video_id: format!("v{i}"),
            },
        }))
        .unwrap();
    }
    rx.changed().await.unwrap();
    let ArtworkCmd::Fetch { video_id, source } =
        rx.borrow_and_update().clone().expect("latest request");
    assert_eq!(
        video_id, "v4",
        "a burst of skips collapses to the current track"
    );
    assert_eq!(
        source,
        ArtSource::Remote {
            video_id: "v4".to_owned()
        }
    );
    assert!(
        !rx.has_changed().expect("sender is still open"),
        "the backlog is fully coalesced"
    );
}

fn png_bytes(width: u32, height: u32) -> Vec<u8> {
    let img = image::RgbImage::from_pixel(width, height, image::Rgb([12, 34, 56]));
    let mut out = Cursor::new(Vec::new());
    DynamicImage::ImageRgb8(img)
        .write_to(&mut out, image::ImageFormat::Png)
        .unwrap();
    out.into_inner()
}

#[tokio::test]
async fn decode_scaled_rejects_invalid_image_bytes() {
    assert!(decode_scaled(b"not an image".to_vec()).await.is_none());
}

#[tokio::test]
async fn decode_scaled_keeps_small_images_at_original_size() {
    let img = decode_scaled(png_bytes(64, 32)).await.unwrap();

    assert_eq!((img.width(), img.height()), (64, 32));
}

#[tokio::test]
async fn decode_scaled_downscales_large_images_to_selected_dimension() {
    let img = decode_scaled(png_bytes(1024, 512)).await.unwrap();

    assert_eq!((img.width(), img.height()), (MAX_DIM, MAX_DIM / 2));
}

#[tokio::test]
async fn actor_emits_none_for_missing_local_artwork() {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let handle = spawn(move |event| {
        tx.send(event).unwrap();
    });

    assert!(
        handle
            .fetch(
                "missing-local".to_owned(),
                ArtSource::Local(
                    std::env::temp_dir()
                        .join(format!("rossignol-missing-artwork-{}", std::process::id())),
                ),
            )
            .is_ok()
    );
    drop(handle);

    let event = tokio::time::timeout(Duration::from_secs(2), rx.recv())
        .await
        .expect("actor should emit a result")
        .expect("result channel should stay open until emit");
    match event {
        ArtworkEvent::Result { video_id, image } => {
            assert_eq!(video_id, "missing-local");
            assert!(image.is_none());
        }
    }
}
