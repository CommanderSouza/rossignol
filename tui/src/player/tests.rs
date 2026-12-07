use super::*;
use crate::util::process::ProcessProfile;
use crate::util::process_guard::ChildTreeGuard;

#[test]
fn file_generation_advances_only_for_admitted_load_and_stop_barriers() {
    let (tx, mut rx) = tokio::sync::mpsc::channel(4);
    let handle = PlayerHandle::test_handle(tx);
    assert_eq!(handle.current_file_generation(), 0);

    assert!(
        handle
            .send(PlayerCmd::load("https://example.invalid/a",))
            .is_ok()
    );
    assert_eq!(handle.current_file_generation(), 1);
    assert!(handle.event_is_current(&PlayerEvent::file_scoped(
        1,
        PlayerEvent::Duration(Some(10.0)),
    )));
    assert!(!handle.event_is_current(&PlayerEvent::file_scoped(0, PlayerEvent::Eof)));

    assert!(handle.send(PlayerCmd::SetVolume(20)).is_ok());
    assert_eq!(handle.current_file_generation(), 1);
    assert!(handle.send(PlayerCmd::Stop).is_ok());
    assert_eq!(handle.current_file_generation(), 2);

    assert!(matches!(
        rx.try_recv(),
        Ok(PlayerCmd::Load(load)) if load.reserved_file_generation() == Some(1)
    ));
    assert!(matches!(rx.try_recv(), Ok(PlayerCmd::SetVolume(20))));
    assert!(matches!(rx.try_recv(), Ok(PlayerCmd::Stop)));
}

#[test]
fn rejected_load_rolls_back_the_expected_file_generation() {
    let (tx, _rx) = tokio::sync::mpsc::channel(1);
    assert!(tx.try_send(PlayerCmd::SetVolume(1)).is_ok());
    let handle = PlayerHandle::test_handle(tx);

    assert_eq!(
        handle.send(PlayerCmd::load("https://example.invalid/a",)),
        Err(DeliveryError::Busy)
    );
    assert_eq!(handle.current_file_generation(), 0);
}

#[tokio::test(flavor = "current_thread")]
async fn mpv_drop_terminates_media_process_group_descendants() {
    use std::process::Stdio;

    let _pid_guard = lifetime::lock_mpv_pid_for_test().await;
    let root = std::env::temp_dir().join(format!(
        "rossignol-mpv-tree-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos()
    ));
    std::fs::create_dir_all(&root).expect("create mpv tree fixture");
    let pid_file = root.join("helper.pid");
    let script = format!("sleep 10 & echo $! > '{}'; wait", pid_file.display());
    let mut command = crate::util::process::std_command("sh", ProcessProfile::Media);
    command
        .args(["-c", &script])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let child = command.spawn().expect("spawn fake long-lived mpv tree");
    let child_tree = ChildTreeGuard::for_std(&child, ProcessProfile::Media);
    let mpv = Mpv {
        child_tree,
        child: Some(child),
        guardian_lease: None,
        ipc_path: root.join("mpv.sock").to_string_lossy().into_owned(),
    };

    let helper_pid = tokio::time::timeout(std::time::Duration::from_secs(2), async {
        loop {
            if let Ok(contents) = std::fs::read_to_string(&pid_file)
                && let Ok(pid) = contents.trim().parse::<libc::pid_t>()
            {
                break pid;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("helper pid should be published");
    assert!(crate::util::process::process_exists_for_test(helper_pid));

    drop(mpv);

    tokio::time::timeout(std::time::Duration::from_secs(2), async {
        while crate::util::process::process_exists_for_test(helper_pid) {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("mpv helper survived Mpv::drop");
    std::fs::remove_dir_all(root).expect("remove mpv tree fixture");
}

#[test]
fn pending_seek_coalescing_preserves_arrival_semantics() {
    let mut pending = PlayerPending::default();
    assert!(!pending.push(PlayerCmd::SeekRelative(2.0)).unwrap());
    assert!(pending.push(PlayerCmd::SeekRelative(3.5)).unwrap());
    assert!(pending.push(PlayerCmd::interactive_seek(12.0)).unwrap());
    assert!(!pending.push(PlayerCmd::SeekRelative(4.0)).unwrap());

    assert!(matches!(
        pending.cmds.pop_front(),
        Some(PlayerCmd::SeekAbsolute {
            seconds: secs,
            precision: SeekPrecision::InteractiveFast,
        }) if (secs - 12.0).abs() < f64::EPSILON
    ));
    assert!(matches!(
        pending.cmds.pop_front(),
        Some(PlayerCmd::SeekRelative(secs)) if (secs - 4.0).abs() < f64::EPSILON
    ));
    assert!(pending.cmds.is_empty());
}

#[test]
fn pending_keeps_latest_volume_and_filter_value() {
    let mut pending = PlayerPending::default();
    assert!(!pending.push(PlayerCmd::SetVolume(20)).unwrap());
    assert!(pending.push(PlayerCmd::SetVolume(30)).unwrap());
    assert!(
        !pending
            .push(PlayerCmd::AfCommand {
                label: "eq".to_owned(),
                param: "gain".to_owned(),
                value: "1".to_owned(),
            })
            .unwrap()
    );
    assert!(
        pending
            .push(PlayerCmd::AfCommand {
                label: "eq".to_owned(),
                param: "gain".to_owned(),
                value: "2".to_owned(),
            })
            .unwrap()
    );

    match pending.cmds.pop_front() {
        Some(PlayerCmd::SetVolume(vol)) => assert_eq!(vol, 30),
        _ => panic!("expected latest volume"),
    }
    match pending.cmds.pop_front() {
        Some(PlayerCmd::AfCommand {
            label,
            param,
            value,
        }) => {
            assert_eq!(label, "eq");
            assert_eq!(param, "gain");
            assert_eq!(value, "2");
        }
        _ => panic!("expected latest af command"),
    }
    assert!(pending.cmds.is_empty());
}

#[test]
fn saturated_batch_does_not_commit_a_coalesced_prefix() {
    let (tx, _rx) = mpsc::channel(1);
    let handle = PlayerHandle::test_handle(tx);
    {
        let mut pending = handle
            .pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for _ in 0..PLAYER_PENDING_MAX - 1 {
            assert!(!pending.push(PlayerCmd::Stop).unwrap());
        }
        assert!(!pending.push(PlayerCmd::load("old")).unwrap());
        // Keep admission on the backlog-only path without needing a Tokio runtime.
        pending.drainer_running = true;
    }

    // Neither command fits. Atomic staging must preserve the old Load instead of
    // publishing a partial recovery transaction.
    assert_eq!(
        handle.send_batch(vec![PlayerCmd::load("new"), PlayerCmd::Stop,]),
        Err(DeliveryError::Busy)
    );

    let pending = handle
        .pending
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    assert_eq!(pending.cmds.len(), PLAYER_PENDING_MAX);
    assert!(matches!(
        pending.cmds.back(),
        Some(PlayerCmd::Load(url)) if url == "old"
    ));
}

#[test]
fn closed_player_lane_rejects_the_whole_batch() {
    let (tx, rx) = mpsc::channel(2);
    drop(rx);
    let handle = PlayerHandle::test_handle(tx);

    assert_eq!(
        handle.send_batch(vec![PlayerCmd::Stop, PlayerCmd::SetVolume(20)]),
        Err(DeliveryError::Closed)
    );
    let pending = handle
        .pending
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    assert!(pending.closed);
    assert!(pending.cmds.is_empty());
}

#[tokio::test]
async fn player_pending_backlog_is_bounded() {
    let (tx, _rx) = mpsc::channel(1);
    assert!(tx.try_send(PlayerCmd::Stop).is_ok());
    let handle = PlayerHandle::test_handle(tx);

    for _ in 0..PLAYER_PENDING_MAX {
        assert!(handle.send(PlayerCmd::Stop).is_ok());
    }
    assert_eq!(handle.send(PlayerCmd::Stop), Err(DeliveryError::Busy));
}
