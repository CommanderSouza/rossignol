use super::*;
use crate::util::event_policy::{EventKey, EventLane};

#[derive(Debug, PartialEq, Eq)]
enum TestEvent {
    Control(u16),
    Protected(u16),
    Work(u16),
    Stale(u16),
    Telemetry(u16),
    Wake,
}

impl OwnerEvent for TestEvent {
    type CoalesceKey = EventKey;

    fn policy(&self) -> EventPolicy {
        match self {
            Self::Control(_) | Self::Wake => EventPolicy::MustDeliver {
                lane: EventLane::Control,
            },
            Self::Protected(_) => EventPolicy::CoalesceLatest {
                lane: EventLane::Control,
                key: EventKey::Signal,
            },
            Self::Work(_) => EventPolicy::MustDeliver {
                lane: EventLane::WorkResult,
            },
            Self::Stale(_) => EventPolicy::DropIfStale {
                stale_key: EventKey::SearchRequest,
            },
            Self::Telemetry(_) => EventPolicy::CoalesceLatest {
                lane: EventLane::Telemetry,
                key: EventKey::PlayerTimePos,
            },
        }
    }

    fn kind(&self) -> &'static str {
        match self {
            Self::Control(_) => "control",
            Self::Protected(_) => "protected",
            Self::Work(_) => "work",
            Self::Stale(_) => "stale",
            Self::Telemetry(_) => "telemetry",
            Self::Wake => "wake",
        }
    }

    fn coalesce_key(&self) -> Option<Self::CoalesceKey> {
        match self {
            Self::Stale(_) => Some(EventKey::SearchRequest),
            Self::Protected(_) => Some(EventKey::Signal),
            Self::Telemetry(_) => Some(EventKey::PlayerTimePos),
            _ => None,
        }
    }

    fn wake_event() -> Self {
        Self::Wake
    }
}

fn wait_for_blocked_drainer(ingress: &OwnerEventIngress<TestEvent>) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    loop {
        let in_flight = ingress
            .deferred
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .in_flight_lane
            .is_some();
        if in_flight {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "delivery drainer did not block on the full owner queue"
        );
        std::thread::yield_now();
    }
}

#[test]
fn owned_must_deliver_rejection_returns_the_exact_payload_for_retry() {
    let (tx, _rx) = mpsc::channel(1);
    tx.try_send(TestEvent::Control(1)).unwrap();
    let ingress = OwnerEventIngress::with_deferred_capacity("test", tx, 4, 0);

    let rejected = ingress
        .emit_must_deliver_owned(TestEvent::Work(77))
        .expect_err("full direct and spill lanes must reject");

    assert_eq!(rejected.0, DeliveryError::Saturated);
    assert_eq!(*rejected.1, TestEvent::Work(77));
}

#[test]
fn callback_terminal_event_waits_with_owned_payload_until_capacity_returns() {
    let (tx, mut rx) = mpsc::channel(1);
    tx.try_send(TestEvent::Control(1)).unwrap();
    let ingress = OwnerEventIngress::with_deferred_capacity("test", tx, 4, 0);
    let callback_ingress = ingress.clone();
    let (done_tx, done_rx) = std::sync::mpsc::channel();

    let callback = std::thread::spawn(move || {
        done_tx
            .send(callback_ingress.emit_callback_blocking(TestEvent::Work(77)))
            .unwrap();
    });
    assert!(
        done_rx
            .recv_timeout(std::time::Duration::from_millis(30))
            .is_err(),
        "the callback must retain its payload while both bounded lanes are full"
    );

    assert_eq!(rx.blocking_recv(), Some(TestEvent::Control(1)));
    assert_eq!(
        done_rx
            .recv_timeout(std::time::Duration::from_secs(2))
            .unwrap(),
        Ok(DeliveryReceipt::Enqueued)
    );
    assert_eq!(rx.blocking_recv(), Some(TestEvent::Work(77)));
    callback.join().unwrap();
}

#[test]
fn callback_backpressure_stops_when_owner_closes() {
    let (tx, rx) = mpsc::channel(1);
    tx.try_send(TestEvent::Control(1)).unwrap();
    let ingress = OwnerEventIngress::with_deferred_capacity("test", tx, 4, 0);
    drop(rx);

    assert_eq!(
        ingress.emit_callback_blocking(TestEvent::Work(77)),
        Err(DeliveryError::Closed)
    );
}

#[test]
fn telemetry_cannot_evict_a_protected_control_value() {
    let (tx, mut rx) = mpsc::channel(1);
    let ingress = OwnerEventIngress::new("test", tx, 1);
    assert!(ingress.emit(TestEvent::Protected(7)).is_ok());

    assert_eq!(
        ingress.emit(TestEvent::Telemetry(9)),
        Err(DeliveryError::Saturated)
    );
    assert_eq!(rx.try_recv(), Ok(TestEvent::Wake));
    assert_eq!(ingress.drain_coalesced(), vec![TestEvent::Protected(7)]);
}

#[tokio::test(flavor = "current_thread")]
async fn stale_results_keep_the_latest_value_when_owner_is_full() {
    let (tx, mut rx) = mpsc::channel(1);
    tx.try_send(TestEvent::Control(0)).unwrap();
    let ingress = OwnerEventIngress::new("test", tx, 4);
    assert_eq!(
        ingress.emit(TestEvent::Stale(1)),
        Ok(DeliveryReceipt::Coalesced {
            replaced_existing: false,
            evicted_oldest: false,
        })
    );
    assert_eq!(
        ingress.emit(TestEvent::Stale(2)),
        Ok(DeliveryReceipt::Coalesced {
            replaced_existing: true,
            evicted_oldest: false,
        })
    );
    assert_eq!(rx.recv().await, Some(TestEvent::Control(0)));
    assert_eq!(rx.recv().await, Some(TestEvent::Wake));
    assert_eq!(ingress.drain_coalesced(), vec![TestEvent::Stale(2)]);
}

#[tokio::test]
async fn one_drainer_delivers_deferred_control_in_order() {
    let (tx, mut rx) = mpsc::channel(1);
    tx.try_send(TestEvent::Control(0)).unwrap();
    let ingress = OwnerEventIngress::with_deferred_capacity("test", tx, 4, 2);
    assert_eq!(
        ingress.emit(TestEvent::Control(1)),
        Ok(DeliveryReceipt::Deferred)
    );
    assert_eq!(
        ingress.emit(TestEvent::Control(2)),
        Ok(DeliveryReceipt::Deferred)
    );
    assert_eq!(rx.recv().await, Some(TestEvent::Control(0)));
    assert_eq!(rx.recv().await, Some(TestEvent::Control(1)));
    assert_eq!(rx.recv().await, Some(TestEvent::Control(2)));
}

#[tokio::test(flavor = "current_thread")]
async fn saturated_work_cannot_consume_the_reserved_control_slot() {
    let (tx, mut rx) = mpsc::channel(1);
    tx.try_send(TestEvent::Control(0)).unwrap();
    let ingress = OwnerEventIngress::with_deferred_capacity("test", tx, 4, 4);
    assert_eq!(
        ingress.emit(TestEvent::Work(1)),
        Ok(DeliveryReceipt::Deferred)
    );
    // The drainer has removed Work(1) from its VecDeque but cannot send it while Control(0)
    // occupies the owner slot. That accepted in-flight item must still consume work capacity.
    wait_for_blocked_drainer(&ingress);
    for work in 2..=3 {
        assert_eq!(
            ingress.emit(TestEvent::Work(work)),
            Ok(DeliveryReceipt::Deferred)
        );
    }
    assert_eq!(
        ingress.emit(TestEvent::Work(4)),
        Err(DeliveryError::Saturated)
    );
    assert_eq!(
        ingress.emit(TestEvent::Control(9)),
        Ok(DeliveryReceipt::Deferred)
    );
    assert_eq!(rx.recv().await, Some(TestEvent::Control(0)));
    for work in 1..=3 {
        assert_eq!(rx.recv().await, Some(TestEvent::Work(work)));
    }
    assert_eq!(rx.recv().await, Some(TestEvent::Control(9)));
}

#[test]
fn must_deliver_reports_a_closed_owner() {
    let (tx, rx) = mpsc::channel(1);
    drop(rx);
    let ingress = OwnerEventIngress::new("test", tx, 4);
    assert_eq!(
        ingress.emit(TestEvent::Control(1)),
        Err(DeliveryError::Closed)
    );
}
