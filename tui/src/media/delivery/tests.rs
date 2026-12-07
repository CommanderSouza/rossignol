
use super::*;
use crate::media::{MediaCaps, MediaTrack};
use crate::queue::Repeat;
use std::time::Duration;

fn snapshot(title: &str, epoch: u64) -> MediaSnapshot {
    MediaSnapshot {
        track: Some(MediaTrack {
            key: format!("track-{title}"),
            title: title.to_owned(),
            artist: format!("artist-{title}"),
            album: Some(format!("album-{title}")),
            duration: Some(180.0 + epoch as f64),
            is_live: false,
            url: None,
            art_remote_url: None,
            art_file: None,
            art_query: None,
            liked: false,
            disliked: false,
        }),
        status: MediaPlaybackStatus::Playing,
        position: epoch as f64,
        captured_at: Instant::now(),
        rate: 1.0,
        shuffle: false,
        repeat: Repeat::Off,
        volume: 0.5,
        caps: MediaCaps::default(),
        position_epoch: epoch,
    }
}

fn track_seek() -> MediaChanges {
    MediaChanges {
        track: true,
        position: true,
        ..MediaChanges::default()
    }
}

fn ordered(item: DeliveryItem) -> OrderedMediaEvent {
    match item {
        DeliveryItem::Ordered(event) => event,
        DeliveryItem::Progress(_) => panic!("expected ordered event"),
    }
}

fn progress(item: DeliveryItem) -> PositionClock {
    match item {
        DeliveryItem::Progress(clock) => clock,
        DeliveryItem::Ordered(_) => panic!("expected scalar progress"),
    }
}

#[test]
fn slow_consumer_keeps_uncoalesced_track_and_seek_events_in_exact_order() {
    let (sender, receiver) = latest_media_channel_with_capacity(4);
    sender.submit(&snapshot("A", 11), track_seek());
    sender.submit(&snapshot("A-progress", 12), MediaChanges::default());
    sender.submit(&snapshot("B", 21), track_seek());

    let a = ordered(receiver.try_take().unwrap());
    let b = ordered(receiver.try_take().unwrap());
    assert_eq!(a.snapshot.track.as_ref().unwrap().title, "A");
    assert_eq!(a.snapshot.position_epoch, 11);
    assert_eq!(a.changes, track_seek());
    assert_eq!(b.snapshot.track.as_ref().unwrap().title, "B");
    assert_eq!(b.snapshot.position_epoch, 21);
    assert_eq!(b.changes, track_seek());
    assert!(receiver.try_take().is_none());
}

#[test]
fn scalar_progress_occupies_one_slot_for_fifty_thousand_updates() {
    let (sender, receiver) = latest_media_channel_with_capacity(1);
    for epoch in 0..50_000 {
        assert_eq!(
            sender.submit(&snapshot("unchanged", epoch), MediaChanges::default()),
            if epoch == 0 {
                SubmitOutcome::Wake
            } else {
                SubmitOutcome::Coalesced
            }
        );
    }
    assert_eq!(
        receiver.pending_shape(),
        PendingShape {
            events: 0,
            progress: true,
            wake_pending: true,
        }
    );
    assert_eq!(
        progress(receiver.try_take().unwrap()).position_epoch,
        49_999
    );
}

#[test]
fn total_capacity_counts_events_and_progress_but_allows_progress_replacement() {
    let (sender, receiver) = latest_media_channel_with_capacity(2);
    sender.submit(&snapshot("A", 1), track_seek());
    sender.submit(&snapshot("A", 2), MediaChanges::default());
    assert_eq!(
        receiver.pending_shape(),
        PendingShape {
            events: 1,
            progress: true,
            wake_pending: true,
        }
    );
    assert_eq!(
        sender.submit(&snapshot("A", 3), MediaChanges::default()),
        SubmitOutcome::Coalesced
    );
    assert_eq!(receiver.pending_shape().events, 1);
    assert!(receiver.pending_shape().progress);
}

#[test]
fn progress_at_full_capacity_drops_without_waiting() {
    let (sender, _receiver) = latest_media_channel_with_capacity(1);
    sender.submit(&snapshot("A", 1), track_seek());
    let (done_tx, done_rx) = std::sync::mpsc::channel();
    let producer = std::thread::spawn(move || {
        done_tx
            .send(sender.submit(&snapshot("progress", 2), MediaChanges::default()))
            .unwrap();
    });
    assert_eq!(
        done_rx.recv_timeout(Duration::from_secs(1)).unwrap(),
        SubmitOutcome::Dropped
    );
    producer.join().unwrap();
}

#[test]
fn capacity_one_coalesces_a_into_coherent_newest_b() {
    let (sender, receiver) = latest_media_channel_with_capacity(1);
    let a_changes = MediaChanges {
        track: true,
        position: true,
        ..MediaChanges::default()
    };
    let b_changes = MediaChanges {
        status: true,
        options: true,
        caps: true,
        ..MediaChanges::default()
    };
    sender.submit(&snapshot("A", 1), a_changes);
    sender.submit(&snapshot("B", 2), b_changes);

    let event = ordered(receiver.try_take().unwrap());
    assert_eq!(event.snapshot.track.as_ref().unwrap().title, "B");
    assert_eq!(event.snapshot.position_epoch, 2);
    assert_eq!(
        event.changes,
        MediaChanges {
            track: true,
            status: true,
            position: true,
            options: true,
            caps: true,
            ..MediaChanges::default()
        }
    );
    assert!(receiver.try_take().is_none());
}

#[test]
fn full_queue_retains_final_ordered_snapshot_without_a_future_submit() {
    let (sender, receiver) = latest_media_channel_with_capacity(3);
    for epoch in 0..3 {
        sender.submit(&snapshot(&format!("old-{epoch}"), epoch), track_seek());
    }
    let final_changes = MediaChanges {
        status: true,
        options: true,
        ..MediaChanges::default()
    };
    sender.submit(&snapshot("final-B", 99), final_changes);

    assert_eq!(
        ordered(receiver.try_take().unwrap())
            .snapshot
            .position_epoch,
        0
    );
    assert_eq!(
        ordered(receiver.try_take().unwrap())
            .snapshot
            .position_epoch,
        1
    );
    let final_event = ordered(receiver.try_take().unwrap());
    assert_eq!(
        final_event.snapshot.track.as_ref().unwrap().title,
        "final-B"
    );
    assert_eq!(final_event.snapshot.position_epoch, 99);
    assert!(final_event.changes.track);
    assert!(final_event.changes.position);
    assert!(final_event.changes.status);
    assert!(final_event.changes.options);
    assert!(receiver.try_take().is_none());
}

#[test]
fn accepted_ordered_event_clears_older_progress_and_uses_its_slot() {
    let (sender, receiver) = latest_media_channel_with_capacity(2);
    sender.submit(&snapshot("A", 1), track_seek());
    sender.submit(&snapshot("A", 2), MediaChanges::default());
    sender.submit(
        &snapshot("C", 3),
        MediaChanges {
            status: true,
            ..MediaChanges::default()
        },
    );
    assert_eq!(
        receiver.pending_shape(),
        PendingShape {
            events: 2,
            progress: false,
            wake_pending: true,
        }
    );
    assert_eq!(
        ordered(receiver.try_take().unwrap())
            .snapshot
            .position_epoch,
        1
    );
    assert_eq!(
        ordered(receiver.try_take().unwrap())
            .snapshot
            .position_epoch,
        3
    );
}

#[test]
fn shared_default_capacity_never_exceeds_256_total_items() {
    let (sender, receiver) = latest_media_channel_bounded();
    for epoch in 0..(MAX_PENDING_UPDATES - 1) as u64 {
        sender.submit(&snapshot("accepted", epoch), track_seek());
    }
    sender.submit(&snapshot("progress", 999), MediaChanges::default());
    assert_eq!(receiver.pending_shape().events, MAX_PENDING_UPDATES - 1);
    assert!(receiver.pending_shape().progress);

    // Ordered work reuses the progress slot, reaching exactly 256 events.
    sender.submit(&snapshot("ordered", 1_000), track_seek());
    assert_eq!(receiver.pending_shape().events, MAX_PENDING_UPDATES);
    assert!(!receiver.pending_shape().progress);
    // A further ordered event replaces the tail instead of growing the queue.
    sender.submit(&snapshot("tail", 1_001), track_seek());
    assert_eq!(receiver.pending_shape().events, MAX_PENDING_UPDATES);
}

#[test]
fn submit_after_last_take_coalesces_until_empty_is_observed() {
    let (sender, receiver) = latest_media_channel_with_capacity(1);
    assert_eq!(
        sender.submit(&snapshot("first", 1), MediaChanges::default()),
        SubmitOutcome::Wake
    );
    assert_eq!(progress(receiver.try_take().unwrap()).position_epoch, 1);
    assert_eq!(
        sender.submit(&snapshot("racing", 2), MediaChanges::default()),
        SubmitOutcome::Coalesced
    );
    assert_eq!(progress(receiver.try_take().unwrap()).position_epoch, 2);
}

#[test]
fn submit_after_empty_observation_requests_a_new_wake() {
    let (sender, receiver) = latest_media_channel_with_capacity(1);
    sender.submit(&snapshot("first", 1), MediaChanges::default());
    let _ = receiver.try_take().unwrap();
    assert!(receiver.try_take().is_none());
    assert_eq!(
        sender.submit(&snapshot("after-empty", 2), MediaChanges::default()),
        SubmitOutcome::Wake
    );
}

#[test]
fn failed_platform_wake_is_retried_without_losing_pending_work() {
    let (sender, receiver) = latest_media_channel_with_capacity(2);
    sender.submit(&snapshot("first", 1), track_seek());
    sender.wake_failed();
    assert_eq!(
        sender.submit(&snapshot("latest", 2), MediaChanges::default()),
        SubmitOutcome::Wake
    );
    assert_eq!(
        ordered(receiver.try_take().unwrap())
            .snapshot
            .position_epoch,
        1
    );
    assert_eq!(progress(receiver.try_take().unwrap()).position_epoch, 2);
    assert!(receiver.try_take().is_none());
}

#[test]
fn full_queue_failed_wake_is_rearmed_even_when_progress_drops() {
    let (sender, receiver) = latest_media_channel_with_capacity(1);
    sender.submit(&snapshot("pending", 1), track_seek());
    sender.wake_failed();
    assert_eq!(
        sender.submit(&snapshot("dropped-progress", 2), MediaChanges::default()),
        SubmitOutcome::Wake
    );
    let event = ordered(receiver.try_take().unwrap());
    assert_eq!(event.snapshot.track.unwrap().title, "pending");
    assert!(receiver.try_take().is_none());
}

#[test]
fn close_drains_every_item_before_reporting_closed() {
    let (sender, receiver) = latest_media_channel_with_capacity(2);
    sender.submit(&snapshot("pending", 1), track_seek());
    sender.submit(&snapshot("pending", 2), MediaChanges::default());
    sender.close();

    assert!(matches!(
        receiver.recv_blocking(),
        Some(DeliveryItem::Ordered(_))
    ));
    assert!(matches!(
        receiver.recv_blocking(),
        Some(DeliveryItem::Progress(_))
    ));
    assert!(receiver.recv_blocking().is_none());
}

#[test]
fn close_wakes_blocking_receiver_without_fabricating_work() {
    let (sender, receiver) = latest_media_channel_with_capacity(1);
    let waiter = std::thread::spawn(move || receiver.recv_blocking().is_none());
    sender.close();
    assert!(waiter.join().unwrap());
}

#[test]
fn receiver_close_makes_later_submit_nonblocking_and_closed() {
    let (sender, receiver) = latest_media_channel_with_capacity(1);
    drop(receiver);
    assert_eq!(
        sender.submit(&snapshot("closed", 1), track_seek()),
        SubmitOutcome::Closed
    );
}
