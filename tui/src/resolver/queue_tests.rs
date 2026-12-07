use std::sync::atomic::{AtomicBool, Ordering};

use super::*;

const ONE_SLOT_RESOLVER: QueuePolicy = QueuePolicy::CoalescedByKey {
    name: "test-resolver",
    capacity: 1,
};

#[tokio::test]
async fn reports_saturation_without_evicting_the_pending_request() {
    let (handle, mut inbox) = resolver_channel(ONE_SLOT_RESOLVER);

    assert_eq!(
        handle.resolve("first".to_owned(), "https://example.test/first".to_owned()),
        Ok(DeliveryReceipt::Enqueued)
    );
    assert_eq!(
        handle.resolve(
            "second".to_owned(),
            "https://example.test/second".to_owned()
        ),
        Err(DeliveryError::Busy)
    );

    let ResolveCmd::Resolve {
        video_id,
        watch_url,
        ..
    } = inbox.recv().await.expect("first request remains pending");
    assert_eq!(video_id.as_str(), "first");
    assert_eq!(watch_url.as_str(), "https://example.test/first");
}

#[tokio::test]
async fn duplicate_pending_resolve_replaces_the_value_without_using_another_slot() {
    let (handle, mut inbox) = resolver_channel(ONE_SLOT_RESOLVER);

    assert_eq!(
        handle.resolve("same".to_owned(), "https://example.test/old".to_owned()),
        Ok(DeliveryReceipt::Enqueued)
    );
    assert_eq!(
        handle.resolve("same".to_owned(), "https://example.test/new".to_owned()),
        Ok(DeliveryReceipt::Coalesced {
            replaced_existing: true,
            evicted_oldest: false,
        })
    );

    let ResolveCmd::Resolve {
        video_id,
        watch_url,
        ..
    } = inbox.recv().await.expect("coalesced request is delivered");
    assert_eq!(video_id.as_str(), "same");
    assert_eq!(watch_url.as_str(), "https://example.test/new");
    assert_eq!(
        handle.resolve("same".to_owned(), "https://example.test/new".to_owned()),
        Ok(DeliveryReceipt::Coalesced {
            replaced_existing: false,
            evicted_oldest: false,
        }),
        "an in-flight resolve satisfies duplicate requests"
    );
}

#[tokio::test]
async fn changed_in_flight_url_suppresses_old_result_and_reruns_latest() {
    let (handle, mut inbox) = resolver_channel(ONE_SLOT_RESOLVER);

    assert_eq!(
        handle.resolve("same".to_owned(), "https://example.test/old".to_owned()),
        Ok(DeliveryReceipt::Enqueued)
    );
    let ResolveCmd::Resolve {
        video_id,
        watch_url,
        ..
    } = inbox.recv().await.expect("initial request is delivered");
    assert_eq!(watch_url.as_str(), "https://example.test/old");

    assert_eq!(
        handle.resolve("same".to_owned(), "https://example.test/new".to_owned()),
        Ok(DeliveryReceipt::Deferred),
        "a changed payload is not falsely reported as satisfied by the active resolve"
    );
    {
        let queue = handle
            .queue
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        assert_eq!(queue.queued_len(), 1);
        assert_eq!(
            queue
                .rerun_after_flight
                .get(&video_id)
                .expect("changed payload is retained")
                .watch_url()
                .as_str(),
            "https://example.test/new"
        );
    }

    assert!(
        !inbox.finish(&video_id),
        "the superseded result must not reach the owner"
    );
    let ResolveCmd::Resolve {
        video_id: rerun_id,
        watch_url: rerun_url,
        ..
    } = inbox.recv().await.expect("changed payload is rerun");
    assert_eq!(rerun_id, video_id);
    assert_eq!(rerun_url.as_str(), "https://example.test/new");
}

#[tokio::test]
async fn shutdown_closes_admission_and_joins_an_active_child() {
    struct ActiveResolve(Arc<AtomicBool>);

    impl Drop for ActiveResolve {
        fn drop(&mut self) {
            self.0.store(false, Ordering::SeqCst);
        }
    }

    let active = Arc::new(AtomicBool::new(false));
    let started = Arc::new(tokio::sync::Notify::new());
    let resolve_active = Arc::clone(&active);
    let resolve_started = Arc::clone(&started);
    let mut handle = spawn_with(
        |_| {},
        None,
        ONE_SLOT_RESOLVER,
        move |_, _| {
            let active = Arc::clone(&resolve_active);
            let started = Arc::clone(&resolve_started);
            async move {
                active.store(true, Ordering::SeqCst);
                let _active = ActiveResolve(active);
                started.notify_one();
                std::future::pending::<Option<String>>().await
            }
        },
    );

    let started_wait = started.notified();
    assert_eq!(
        handle.resolve(
            "active".to_owned(),
            "https://example.test/active".to_owned()
        ),
        Ok(DeliveryReceipt::Enqueued)
    );
    tokio::time::timeout(Duration::from_secs(1), started_wait)
        .await
        .expect("injected resolver child starts");
    assert!(active.load(Ordering::SeqCst));

    assert!(
        tokio::time::timeout(Duration::from_secs(1), handle.shutdown())
            .await
            .expect("resolver shutdown remains bounded")
    );
    assert!(
        !active.load(Ordering::SeqCst),
        "child was dropped and joined"
    );
    assert_eq!(
        handle.resolve("late".to_owned(), "https://example.test/late".to_owned()),
        Err(DeliveryError::Closed),
        "shutdown closes admission synchronously"
    );
}
