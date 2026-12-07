
use super::*;

const FIXTURE: &str = r#"{
        "stationuuid": "11111111-2222-3333-4444-555555555555",
        "name": "  Night\tRadio  Live ",
        "url_resolved": "https://stream.example.org/live",
        "country": "South Korea",
        "state": "Seoul",
        "language": "korean",
        "tags": "kpop news",
        "codec": "MP3",
        "bitrate": "128",
        "votes": 12,
        "clickcount": 34
    }"#;

#[test]
fn parse_station_metadata() {
    let station = RadioStation::parse(&serde_json::from_str(FIXTURE).unwrap()).unwrap();
    assert_eq!(station.uuid, "11111111-2222-3333-4444-555555555555");
    assert_eq!(station.name, "Night Radio Live");
    assert_eq!(station.bitrate, 128);
}

#[test]
fn parse_requires_uuid_and_safe_url() {
    let mut v: Value = serde_json::from_str(FIXTURE).unwrap();
    v.as_object_mut().unwrap().remove("stationuuid");
    assert!(RadioStation::parse(&v).is_none());
    v.as_object_mut()
        .unwrap()
        .insert("stationuuid".into(), "u".into());
    v.as_object_mut()
        .unwrap()
        .insert("url_resolved".into(), "ftp://x".into());
    assert!(RadioStation::parse(&v).is_none());
}

#[test]
fn parse_rejects_oversized_url() {
    let long_url = format!("https://s.example.org/{}", "a".repeat(2100));
    let station = RadioStation::parse(&serde_json::json!({
        "stationuuid": "abc",
        "url": long_url,
    }));
    assert!(station.is_none());
}

#[test]
fn into_song_matches_old_parser_shape() {
    let json: Value = serde_json::from_str(FIXTURE).unwrap();
    let song = RadioStation::parse(&json).unwrap().into_song();
    assert_eq!(song.video_id, "rad:11111111-2222-3333-4444-555555555555");
    assert_eq!(song.title, "Night Radio Live");
    assert_eq!(song.artist, "South Korea / MP3 / 128k");
    match song.playable {
        Some(PlayableRef::RadioStream { url }) => {
            assert_eq!(url, "https://stream.example.org/live")
        }
        other => panic!("unexpected playable: {other:?}"),
    }
}

#[test]
fn parse_radio_station_equals_into_song() {
    let json: Value = serde_json::from_str(FIXTURE).unwrap();
    assert_eq!(
        parse_radio_station(&json),
        RadioStation::parse(&json).map(RadioStation::into_song)
    );
}
