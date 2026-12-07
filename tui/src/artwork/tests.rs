use super::*;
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
