use super::*;
use crate::media::{MediaCaps, MediaTrack};
use crate::queue::Repeat;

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
