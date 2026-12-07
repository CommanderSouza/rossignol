
use super::*;

#[tokio::test]
async fn drop_aborts_instead_of_detaching() {
    let (started_tx, started_rx) = tokio::sync::oneshot::channel();
    let (dropped_tx, dropped_rx) = tokio::sync::oneshot::channel();
    let task = BackgroundTask::spawn("test", async move {
        struct MarkDrop(Option<tokio::sync::oneshot::Sender<()>>);
        impl Drop for MarkDrop {
            fn drop(&mut self) {
                if let Some(tx) = self.0.take() {
                    let _ = tx.send(());
                }
            }
        }
        let _mark = MarkDrop(Some(dropped_tx));
        started_tx.send(()).unwrap();
        std::future::pending::<()>().await;
    });
    started_rx.await.unwrap();

    drop(task);

    dropped_rx.await.unwrap();
}

#[tokio::test]
async fn shutdown_joins_cancellation_and_is_idempotent() {
    let mut task = BackgroundTask::spawn("test", std::future::pending());
    assert!(task.is_enabled());

    task.shutdown().await;
    task.shutdown().await;

    assert!(!task.is_enabled());
}

#[tokio::test(flavor = "current_thread")]
async fn cancelling_shutdown_future_keeps_abort_handle_owned() {
    let (started_tx, started_rx) = tokio::sync::oneshot::channel();
    let (dropped_tx, dropped_rx) = tokio::sync::oneshot::channel();
    let mut task = BackgroundTask::spawn("test", async move {
        struct MarkDrop(Option<tokio::sync::oneshot::Sender<()>>);
        impl Drop for MarkDrop {
            fn drop(&mut self) {
                if let Some(tx) = self.0.take() {
                    let _ = tx.send(());
                }
            }
        }
        let _mark = MarkDrop(Some(dropped_tx));
        started_tx.send(()).unwrap();
        std::future::pending::<()>().await;
    });
    started_rx.await.unwrap();

    let mut shutdown = Box::pin(task.shutdown());
    tokio::select! {
        biased;
        _ = &mut shutdown => panic!("aborted task joined before cancellation point"),
        _ = std::future::ready(()) => {}
    }
    drop(shutdown);

    assert!(
        task.is_enabled(),
        "cancelled shutdown must retain task ownership"
    );
    drop(task);
    dropped_rx.await.unwrap();
}
