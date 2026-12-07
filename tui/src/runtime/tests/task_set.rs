use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use crate::runtime::BackgroundShutdown;
use crate::runtime::task_set::RuntimeTaskSet;

const WAIT: Duration = Duration::from_secs(2);

struct ReleaseOnDrop(Option<mpsc::Sender<()>>);

impl ReleaseOnDrop {
    fn new(tx: mpsc::Sender<()>) -> Self {
        Self(Some(tx))
    }

    fn release(mut self) {
        if let Some(tx) = self.0.take() {
            tx.send(()).expect("background task still owns receiver");
        }
    }
}

impl Drop for ReleaseOnDrop {
    fn drop(&mut self) {
        if let Some(tx) = self.0.take() {
            let _ = tx.send(());
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn close_admission_is_monotonic_and_rejects_new_tasks() {
    let mut tasks = RuntimeTaskSet::new();
    assert!(tasks.close_admission());
    assert!(!tasks.close_admission());

    let blocking_ran = Arc::new(AtomicBool::new(false));
    let blocking_flag = Arc::clone(&blocking_ran);
    assert!(!tasks.spawn_blocking("rejected_blocking", move || {
        blocking_flag.store(true, Ordering::SeqCst);
    }));

    tokio::task::yield_now().await;
    assert!(!blocking_ran.load(Ordering::SeqCst));
    assert_eq!(tasks.pending_counts(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn shutdown_waits_for_blocking_work() {
    let mut tasks = RuntimeTaskSet::new();
    let (started_tx, started_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let blocking_finished = Arc::new(AtomicBool::new(false));
    let finished = Arc::clone(&blocking_finished);

    assert!(tasks.spawn_blocking("waited_blocking", move || {
        started_tx.send(()).expect("test receiver remains open");
        release_rx.recv().expect("test releases blocking task");
        finished.store(true, Ordering::SeqCst);
    }));
    started_rx
        .recv_timeout(WAIT)
        .expect("blocking task started");

    let releaser = tokio::spawn(async move {
        tokio::task::yield_now().await;
        release_tx.send(()).expect("blocking task still running");
    });
    assert_eq!(tasks.shutdown(WAIT).await, BackgroundShutdown::Drained);
    releaser.await.expect("releaser task joined");
    assert!(blocking_finished.load(Ordering::SeqCst));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn blocking_timeout_is_reported_and_the_real_work_remains_tracked() {
    let mut tasks = RuntimeTaskSet::new();
    let (started_tx, started_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let release = ReleaseOnDrop::new(release_tx);

    assert!(tasks.spawn_blocking("timed_out_blocking", move || {
        started_tx.send(()).expect("test receiver remains open");
        release_rx.recv().expect("test releases blocking task");
    }));
    started_rx
        .recv_timeout(WAIT)
        .expect("blocking task started");

    assert_eq!(
        tasks.shutdown(Duration::ZERO).await,
        BackgroundShutdown::TimedOut {
            blocking_remaining: 1,
        }
    );
    assert_eq!(tasks.pending_counts(), 1);

    release.release();
    assert_eq!(tasks.shutdown(WAIT).await, BackgroundShutdown::Drained);
}
