use super::*;

#[tokio::test(flavor = "current_thread")]
async fn stale_runtime_results_coalesce_by_request_without_losing_a_newer_request() {
    use crate::util::delivery::DeliveryReceipt;

    let (raw_tx, mut rx) = tokio::sync::mpsc::channel(1);
    let tx = RuntimeSender::new(raw_tx.clone());
    assert!(
        raw_tx
            .try_send(RuntimeEvent::Player(crate::player::PlayerEvent::TimePos(
                1.0,
            )))
            .is_ok()
    );

    let search_error = |request_id, error: &str| {
        RuntimeEvent::Api(crate::api::ApiEvent::SearchError {
            request_id,
            source: crate::search_source::SearchSource::Youtube,
            error: error.to_owned(),
        })
    };
    assert_eq!(
        emit(&tx, search_error(1, "old")),
        Ok(DeliveryReceipt::Coalesced {
            replaced_existing: false,
            evicted_oldest: false,
        })
    );
    assert!(matches!(
        emit(&tx, search_error(1, "new")),
        Ok(DeliveryReceipt::Coalesced {
            replaced_existing: true,
            ..
        })
    ));
    assert!(emit(&tx, search_error(2, "current")).is_ok());

    assert!(matches!(rx.recv().await, Some(RuntimeEvent::Player(_))));
    assert!(matches!(rx.recv().await, Some(RuntimeEvent::TelemetryWake)));
    let drained = tx.drain_coalesced();
    assert_eq!(drained.len(), 2);
    assert!(drained.iter().any(|event| matches!(
        event,
        RuntimeEvent::Api(crate::api::ApiEvent::SearchError {
            request_id: 1,
            error,
            ..
        }) if error == "new"
    )));
    assert!(drained.iter().any(|event| matches!(
        event,
        RuntimeEvent::Api(crate::api::ApiEvent::SearchError {
            request_id: 2,
            error,
            ..
        }) if error == "current"
    )));
}

#[test]
fn runtime_download_progress_coalesces_but_terminal_is_must_deliver() {
    let (raw_tx, mut rx) = tokio::sync::mpsc::channel(4);
    let tx = RuntimeSender::new(raw_tx);

    assert!(
        emit(
            &tx,
            RuntimeEvent::Download(crate::download::DownloadEvent::Progress {
                video_id: "a".to_owned(),
                percent: 10.0,
            }),
        )
        .is_ok()
    );
    assert!(
        emit(
            &tx,
            RuntimeEvent::Download(crate::download::DownloadEvent::Progress {
                video_id: "a".to_owned(),
                percent: 70.0,
            }),
        )
        .is_ok()
    );
    assert!(
        emit(
            &tx,
            RuntimeEvent::Download(crate::download::DownloadEvent::Progress {
                video_id: "b".to_owned(),
                percent: 40.0,
            }),
        )
        .is_ok()
    );
    assert!(
        emit(
            &tx,
            RuntimeEvent::Download(crate::download::DownloadEvent::Done {
                video_id: "a".to_owned(),
                path: "a.m4a".to_owned(),
            }),
        )
        .is_ok()
    );

    assert!(matches!(rx.try_recv(), Ok(RuntimeEvent::TelemetryWake)));
    assert!(matches!(
        rx.try_recv(),
        Ok(RuntimeEvent::Download(
            crate::download::DownloadEvent::Done { video_id, path }
        )) if video_id == "a" && path == "a.m4a"
    ));
    let drained = tx.drain_coalesced();
    assert_eq!(drained.len(), 2);
    assert!(drained.iter().any(|event| matches!(
        event,
        RuntimeEvent::Download(crate::download::DownloadEvent::Progress {
            video_id,
            percent,
        }) if video_id == "a" && (*percent - 70.0).abs() < f64::EPSILON
    )));
    assert!(drained.iter().any(|event| matches!(
        event,
        RuntimeEvent::Download(crate::download::DownloadEvent::Progress {
            video_id,
            percent,
        }) if video_id == "b" && (*percent - 40.0).abs() < f64::EPSILON
    )));
}

#[tokio::test(flavor = "current_thread")]
async fn terminal_work_result_survives_a_full_telemetry_buffer() {
    let (raw_tx, mut rx) = tokio::sync::mpsc::channel(1);
    let tx = RuntimeSender::new(raw_tx);

    assert!(
        emit(
            &tx,
            RuntimeEvent::Download(crate::download::DownloadEvent::Done {
                video_id: "finished".to_owned(),
                path: "finished.m4a".to_owned(),
            }),
        )
        .is_ok()
    );
    for index in 0..256 {
        assert!(
            emit(
                &tx,
                RuntimeEvent::Download(crate::download::DownloadEvent::Progress {
                    video_id: format!("progress-{index}"),
                    percent: index as f64,
                }),
            )
            .is_ok()
        );
    }

    assert!(matches!(
        rx.recv().await,
        Some(RuntimeEvent::Download(
            crate::download::DownloadEvent::Done { video_id, path }
        )) if video_id == "finished" && path == "finished.m4a"
    ));
    assert!(matches!(rx.recv().await, Some(RuntimeEvent::TelemetryWake)));
    let drained = tx.drain_coalesced();
    assert_eq!(drained.len(), 256);
}
