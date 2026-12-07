
use super::*;

fn scratch_socket(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("rossignol-instance-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("i.sock")
}

#[tokio::test]
async fn a_second_launch_hands_its_files_to_the_first() {
    let path = scratch_socket("handoff");
    let Claim::Primary(socket) = claim_at(path.clone()).await else {
        panic!("the first launch owns the socket");
    };
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let guard = socket.start(move |paths| tx.send(paths).is_ok());

    assert!(matches!(
        claim_at(path.clone()).await,
        Claim::AlreadyRunning
    ));
    let files = vec![PathBuf::from("/music/a.flac"), PathBuf::from("/music/b")];
    hand_off_to(&path, &files).await.unwrap();
    assert_eq!(rx.recv().await.unwrap(), files);

    drop(guard);
    assert!(!path.exists(), "the guard removes the socket file");
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[tokio::test]
async fn relative_paths_and_a_missing_player_are_rejected() {
    let path = scratch_socket("reject");
    assert!(
        hand_off_to(&path, &[PathBuf::from("/music/a.flac")])
            .await
            .is_err()
    );

    let Claim::Primary(socket) = claim_at(path.clone()).await else {
        panic!("the first launch owns the socket");
    };
    let _guard = socket.start(|_| true);
    let result = hand_off_to(&path, &[PathBuf::from("relative.flac")]).await;
    assert!(result.is_err(), "a relative path is never delivered");
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[tokio::test]
async fn a_stale_socket_file_is_replaced_by_the_new_player() {
    let path = scratch_socket("stale");
    std::fs::write(&path, b"").unwrap();
    assert!(matches!(claim_at(path.clone()).await, Claim::Primary(_)));
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}
