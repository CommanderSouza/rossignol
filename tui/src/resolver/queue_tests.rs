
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
async fn forced_same_url_self_heal_runs_exactly_once_after_active_prefetch() {
    let (handle, mut inbox) = resolver_channel(ONE_SLOT_RESOLVER);
    let video_id = "same".to_owned();
    let watch_url = "https://example.test/watch".to_owned();

    assert_eq!(
        handle.resolve(video_id.clone(), watch_url.clone()),
        Ok(DeliveryReceipt::Enqueued)
    );
    let ResolveCmd::Resolve {
        video_id: active_id,
        purpose: active_purpose,
        ..
    } = inbox.recv().await.expect("ordinary prefetch starts");
    assert_eq!(active_purpose, ResolvePurpose::Prefetch);

    assert_eq!(
        handle.resolve_for_self_heal(video_id.clone(), watch_url.clone()),
        Ok(DeliveryReceipt::Deferred),
        "the post-update resolve cannot coalesce into old in-flight work"
    );
    assert_eq!(
        handle.resolve_for_self_heal(video_id.clone(), watch_url.clone()),
        Ok(DeliveryReceipt::Coalesced {
            replaced_existing: false,
            evicted_oldest: false,
        }),
        "duplicate forced work remains bounded to one rerun"
    );
    assert_eq!(
        handle.resolve(video_id.clone(), watch_url.clone()),
        Ok(DeliveryReceipt::Coalesced {
            replaced_existing: false,
            evicted_oldest: false,
        }),
        "ordinary prefetch cannot cancel the stronger forced rerun"
    );
    assert_eq!(
        handle
            .queue
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .queued_len(),
        1
    );

    assert!(
        !inbox.finish(&active_id),
        "the old pre-update result is suppressed"
    );
    let ResolveCmd::Resolve {
        purpose,
        watch_url: rerun_url,
        ..
    } = inbox.recv().await.expect("forced resolve is scheduled");
    assert_eq!(purpose, ResolvePurpose::SelfHeal);
    assert_eq!(rerun_url.as_str(), watch_url);
    assert!(
        inbox.finish(&active_id),
        "the forced result is authoritative"
    );
    assert!(
        handle
            .queue
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .rerun_after_flight
            .is_empty(),
        "no duplicate forced rerun remains"
    );
}

#[tokio::test]
async fn changed_in_flight_url_keeps_only_the_latest_bounded_rerun() {
    let (handle, mut inbox) = resolver_channel(ONE_SLOT_RESOLVER);

    assert_eq!(
        handle.resolve("same".to_owned(), "https://example.test/old".to_owned()),
        Ok(DeliveryReceipt::Enqueued)
    );
    let ResolveCmd::Resolve { video_id, .. } =
        inbox.recv().await.expect("initial request is delivered");

    assert_eq!(
        handle.resolve("same".to_owned(), "https://example.test/next".to_owned()),
        Ok(DeliveryReceipt::Deferred)
    );
    assert_eq!(
        handle.resolve("same".to_owned(), "https://example.test/latest".to_owned()),
        Ok(DeliveryReceipt::Coalesced {
            replaced_existing: true,
            evicted_oldest: false,
        })
    );
    assert_eq!(
        handle.resolve("same".to_owned(), "https://example.test/latest".to_owned()),
        Ok(DeliveryReceipt::Coalesced {
            replaced_existing: false,
            evicted_oldest: false,
        })
    );
    assert_eq!(
        handle
            .queue
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .queued_len(),
        1,
        "rerun storage remains bounded to one payload for the semantic key"
    );

    inbox.finish(&video_id);
    let ResolveCmd::Resolve { watch_url, .. } =
        inbox.recv().await.expect("latest payload is rerun");
    assert_eq!(watch_url.as_str(), "https://example.test/latest");
}

#[tokio::test]
async fn changed_in_flight_url_reports_busy_when_no_rerun_slot_is_available() {
    let (handle, mut inbox) = resolver_channel(ONE_SLOT_RESOLVER);

    assert_eq!(
        handle.resolve("active".to_owned(), "https://example.test/old".to_owned()),
        Ok(DeliveryReceipt::Enqueued)
    );
    let ResolveCmd::Resolve { video_id, .. } =
        inbox.recv().await.expect("initial request is delivered");
    assert_eq!(
        handle.resolve(
            "queued".to_owned(),
            "https://example.test/queued".to_owned()
        ),
        Ok(DeliveryReceipt::Enqueued)
    );

    assert_eq!(
        handle.resolve("active".to_owned(), "https://example.test/new".to_owned()),
        Err(DeliveryError::Busy),
        "an unretained changed payload must not be reported as coalesced"
    );
    assert!(
        handle
            .queue
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .rerun_after_flight
            .is_empty()
    );

    inbox.finish(&video_id);
    let ResolveCmd::Resolve { video_id, .. } = inbox
        .recv()
        .await
        .expect("unrelated pending request remains");
    assert_eq!(video_id.as_str(), "queued");
}

#[tokio::test]
async fn saturated_request_can_be_retried_after_the_pending_key_is_drained() {
    let (handle, mut inbox) = resolver_channel(ONE_SLOT_RESOLVER);

    assert_eq!(
        handle.resolve("first".to_owned(), "https://example.test/first".to_owned()),
        Ok(DeliveryReceipt::Enqueued)
    );
    assert_eq!(
        handle.resolve("retry".to_owned(), "https://example.test/retry".to_owned()),
        Err(DeliveryError::Busy)
    );

    let ResolveCmd::Resolve { video_id, .. } =
        inbox.recv().await.expect("first request is drained");
    inbox.finish(&video_id);
    assert_eq!(
        handle.resolve("retry".to_owned(), "https://example.test/retry".to_owned()),
        Ok(DeliveryReceipt::Enqueued)
    );
    let ResolveCmd::Resolve { video_id, .. } =
        inbox.recv().await.expect("retried request is accepted");
    assert_eq!(video_id.as_str(), "retry");
}

#[test]
fn reports_closed_even_when_a_key_was_pending() {
    let (handle, inbox) = resolver_channel(ONE_SLOT_RESOLVER);
    assert_eq!(
        handle.resolve("pending".to_owned(), "https://example.test/old".to_owned()),
        Ok(DeliveryReceipt::Enqueued)
    );

    drop(inbox);

    assert_eq!(
        handle.resolve("pending".to_owned(), "https://example.test/new".to_owned()),
        Err(DeliveryError::Closed)
    );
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
