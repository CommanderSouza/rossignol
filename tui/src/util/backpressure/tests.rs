
use super::*;

#[test]
fn queue_policies_expose_their_configured_capacity() {
    assert_eq!(DOWNLOAD_QUEUE.capacity(), Some(128));
    assert_eq!(RESOLVER_QUEUE.capacity(), Some(64));
    assert_eq!(OWNER_EVENT_QUEUE.capacity(), Some(4096));
    assert_eq!(PLAYER_CMD_QUEUE.capacity(), Some(256));
    assert_eq!(ART_RESIZE_QUEUE.capacity(), Some(8));
    assert_eq!(MEDIA_ARTWORK_QUEUE.capacity(), Some(128));
    assert_eq!(PERSIST_CONTROL_QUEUE.capacity(), Some(32));
    assert_eq!(AI_QUEUE.capacity(), Some(64));
    assert_eq!(LYRICS_QUEUE.capacity(), Some(1));
    assert_eq!(
        QueuePolicy::Bounded {
            name: "tiny",
            capacity: 1,
        }
        .capacity(),
        Some(1)
    );
    assert_eq!(
        QueuePolicy::CoalescedByKey {
            name: "dedupe",
            capacity: 7,
        }
        .capacity(),
        Some(7)
    );
}

#[tokio::test]
async fn bounded_channel_enforces_policy_capacity_without_dropping_messages() {
    let (tx, mut rx) = bounded_channel(QueuePolicy::Bounded {
        name: "test",
        capacity: 1,
    });

    tx.try_send("first").expect("first slot is available");
    assert!(tx.try_send("second").is_err(), "capacity must be enforced");
    assert_eq!(rx.recv().await, Some("first"));
    tx.try_send("second").expect("slot frees after receive");
    assert_eq!(rx.recv().await, Some("second"));
}
