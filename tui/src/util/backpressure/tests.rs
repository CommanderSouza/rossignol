use super::*;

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
