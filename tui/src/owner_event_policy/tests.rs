
use super::*;

#[test]
fn shared_leaf_policies_cover_each_lane_and_stale_class() {
    assert_eq!(
        player_event_policy(&crate::player::PlayerEvent::TimePos(1.0)),
        EventPolicy::CoalesceLatest {
            lane: Lane::Telemetry,
            key: Key::PlayerTimePos,
        }
    );
    assert_eq!(
        player_event_policy(&crate::player::PlayerEvent::Eof),
        EventPolicy::MustDeliver {
            lane: Lane::Control,
        }
    );
    assert_eq!(
        api_event_policy(&crate::api::ApiEvent::SearchError {
            request_id: 1,
            source: crate::search_source::SearchSource::Youtube,
            error: "offline".to_owned(),
        }),
        EventPolicy::DropIfStale {
            stale_key: Key::SearchRequest,
        }
    );
    assert_eq!(
        download_event_policy(&crate::download::DownloadEvent::Done {
            video_id: "v".to_owned(),
            path: "v.m4a".to_owned(),
        }),
        EventPolicy::MustDeliver {
            lane: Lane::WorkResult,
        }
    );
}
