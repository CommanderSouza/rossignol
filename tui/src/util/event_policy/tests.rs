use super::*;

#[test]
fn latest_buffer_refreshes_replaced_keys_and_evicts_the_oldest_key() {
    let mut buffer = LatestEventBuffer::new(2);
    assert!(buffer.insert("a", 1).should_wake);
    assert!(!buffer.insert("b", 2).should_wake);

    let replaced = buffer.insert("a", 3);
    assert!(replaced.replaced_existing);
    assert!(!replaced.evicted_oldest);

    let evicted = buffer.insert("c", 4);
    assert!(!evicted.replaced_existing);
    assert!(evicted.evicted_oldest);
    assert_eq!(buffer.drain(), vec![3, 4]);
}

#[test]
fn protected_control_key_evicts_ordinary_work_instead() {
    let mut buffer = LatestEventBuffer::new(2);
    assert!(
        buffer
            .insert_prioritized("control", 1, LatestEventClass::Protected)
            .should_wake
    );
    buffer.insert("old-work", 2);
    let inserted = buffer.insert("new-work", 3);

    assert!(inserted.evicted_oldest);
    assert_eq!(buffer.drain(), vec![1, 3]);
}

#[test]
fn newer_stale_result_displaces_the_oldest_stale_result() {
    let mut buffer = LatestEventBuffer::new(2);
    buffer.insert_prioritized("request-1", 1, LatestEventClass::StaleResult);
    buffer.insert_prioritized("request-2", 2, LatestEventClass::StaleResult);

    let newest = buffer.insert_prioritized("request-3", 3, LatestEventClass::StaleResult);

    assert!(newest.accepted);
    assert!(newest.evicted_oldest);
    assert_eq!(buffer.drain(), vec![2, 3]);
}
