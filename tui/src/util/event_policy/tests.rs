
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
fn incoming_unprotected_value_is_rejected_when_every_resident_is_protected() {
    let mut buffer = LatestEventBuffer::new(1);
    assert!(
        buffer
            .insert_prioritized("control", 1, LatestEventClass::Protected)
            .should_wake
    );

    let inserted = buffer.insert("result", 2);

    assert!(!inserted.accepted);
    assert!(!inserted.evicted_oldest);
    assert_eq!(buffer.drain(), vec![1]);
}

#[test]
fn a_new_protected_key_cannot_revoke_an_accepted_protected_key() {
    let mut buffer = LatestEventBuffer::new(1);
    assert!(
        buffer
            .insert_prioritized("work", 1, LatestEventClass::Protected)
            .accepted
    );

    let control = buffer.insert_prioritized("control", 2, LatestEventClass::Protected);

    assert!(!control.accepted);
    assert_eq!(buffer.drain(), vec![1]);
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

#[test]
fn telemetry_cannot_displace_a_stale_result_or_protected_value() {
    let mut buffer = LatestEventBuffer::new(2);
    buffer.insert_prioritized("request", 1, LatestEventClass::StaleResult);
    buffer.insert_prioritized("control", 2, LatestEventClass::Protected);

    let telemetry = buffer.insert("progress", 3);

    assert!(!telemetry.accepted);
    assert_eq!(buffer.drain(), vec![1, 2]);
}

#[test]
fn protected_value_can_displace_a_stale_result() {
    let mut buffer = LatestEventBuffer::new(1);
    buffer.insert_prioritized("request", 1, LatestEventClass::StaleResult);

    let control = buffer.insert_prioritized("control", 2, LatestEventClass::Protected);

    assert!(control.accepted);
    assert!(control.evicted_oldest);
    assert_eq!(buffer.drain(), vec![2]);
}
