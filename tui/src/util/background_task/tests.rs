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
