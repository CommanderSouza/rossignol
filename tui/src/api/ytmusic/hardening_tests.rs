use super::*;

#[test]
fn playlist_track_entries_reject_non_video_ids() {
    for id in ["UCfLdIEPs1tYj4ieEdJnyNyw", "PL123456789012345", "too-short"] {
        assert!(
            parse_ytdlp_playlist_track(&serde_json::json!({
                "id": id,
                "title": "A Song",
            }))
            .is_none(),
            "{id} should not be accepted as a playlist track video id"
        );
    }
}

#[test]
fn radio_station_parser_rejects_private_or_non_http_urls() {
    assert!(
        parse_radio_station(&serde_json::json!({
            "stationuuid": "r1",
            "name": "Local",
            "url_resolved": "smb://server/share",
        }))
        .is_none()
    );
    assert_eq!(
        parse_radio_station(&serde_json::json!({
            "stationuuid": "r2",
            "name": "Public",
            "url_resolved": "https://radio.example/stream",
        }))
        .expect("valid radio URL")
        .watch_url(),
        "https://radio.example/stream"
    );
}
