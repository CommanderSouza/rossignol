
use super::*;

const FIXTURE: &str = r#"[
        {"videoID": "otherVideo01", "segments": [
            {"segment": [10.0, 40.0], "category": "music_offtopic", "actionType": "skip", "UUID": "a"}
        ]},
        {"videoID": "dQw4w9WgXcQ", "segments": [
            {"segment": [60.5, 90.0], "category": "music_offtopic", "actionType": "skip", "UUID": "b"},
            {"segment": [10.0, 20.0], "category": "sponsor", "actionType": "skip"},
            {"segment": [100.0, 130.0], "category": "music_offtopic", "actionType": "mute"},
            {"segment": [5.0], "category": "music_offtopic", "actionType": "skip"},
            {"segment": [85.0, 120.0], "category": "music_offtopic", "actionType": "skip"}
        ]},
        {"videoID": "thirdVideo01", "segments": []}
    ]"#;

#[test]
fn hash_prefix_is_four_lowercase_hex_characters_of_sha256() {
    assert_eq!(hash_prefix("dQw4w9WgXcQ"), "5f6b");
}

#[test]
fn request_url_encodes_the_query_values() {
    let url = request_url("dQw4w9WgXcQ").unwrap();
    assert_eq!(
        url.as_str(),
        "https://sponsor.ajay.app/api/skipSegments/5f6b\
             ?categories=%5B%22music_offtopic%22%5D&actionTypes=%5B%22skip%22%5D"
    );
}

#[test]
fn parse_keeps_only_our_video_and_matching_segments() {
    let segments = parse_response(FIXTURE.as_bytes(), "dQw4w9WgXcQ").unwrap();
    assert_eq!(
        segments,
        vec![Segment {
            start: 60.5,
            end: 120.0
        }]
    );
    assert_eq!(
        parse_response(FIXTURE.as_bytes(), "otherVideo01")
            .unwrap()
            .len(),
        1
    );
    assert!(
        parse_response(FIXTURE.as_bytes(), "missingVid1")
            .unwrap()
            .is_empty()
    );
}

#[test]
fn empty_array_and_garbage_bodies() {
    assert!(parse_response(b"[]", "x").unwrap().is_empty());
    assert!(parse_response(b"not json", "x").is_err());
}

#[test]
fn cache_reuses_found_and_expires_failures() {
    let mut cache = Cache::default();
    let now = Instant::now();
    cache.insert("a".to_owned(), CacheValue::Found(Vec::new()));
    assert_eq!(cache.get("a", now), Some(Vec::new()));
    cache.insert("b".to_owned(), CacheValue::Failed(now));
    assert_eq!(cache.get("b", now), Some(Vec::new()));
    assert_eq!(cache.get("b", now + FAILURE_COOLDOWN), None);
    assert!(cache.get("b", now).is_none());
}

#[test]
fn cache_is_bounded() {
    let mut cache = Cache::default();
    for i in 0..(CACHE_MAX_ENTRIES + 10) {
        cache.insert(format!("v{i}"), CacheValue::Found(Vec::new()));
    }
    assert_eq!(cache.entries.len(), CACHE_MAX_ENTRIES);
}
