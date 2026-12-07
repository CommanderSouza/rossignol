
use super::*;

#[tokio::test]
async fn rejected_cookies_are_reported_once_per_resolver() {
    let (tx, mut rx) = tokio::sync::mpsc::channel(8);
    let mut handle = spawn_with(
        move |event| {
            let _ = tx.try_send(match event {
                ResolverEvent::Resolved { .. } => "resolved",
                ResolverEvent::Failed { .. } => "failed",
                ResolverEvent::CookiesRejected => "cookies",
            });
        },
        None,
        RESOLVER_QUEUE,
        |_, _| async {
            ResolveOutcome {
                stream_url: Some("https://cdn.example/a.m4a".to_owned()),
                cookies_rejected: true,
            }
        },
    );
    let mut seen = Vec::new();
    for id in ["one", "two"] {
        assert_eq!(
            handle.resolve(id.to_owned(), format!("https://example.test/{id}")),
            Ok(DeliveryReceipt::Enqueued)
        );
        loop {
            let event = tokio::time::timeout(Duration::from_secs(1), rx.recv())
                .await
                .expect("resolver event")
                .expect("resolver alive");
            seen.push(event);
            if event == "resolved" {
                break;
            }
        }
    }
    assert_eq!(seen, ["cookies", "resolved", "resolved"]);
    handle.shutdown().await;
}
