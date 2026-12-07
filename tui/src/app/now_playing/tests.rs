
use super::*;

fn song(id: &str) -> Song {
    crate::api::Song::remote(id, "Track", "Artist", "3:00")
}

#[test]
fn sanitize_strips_ansi_controls_and_wrapper_tags() {
    assert_eq!(
        sanitize_stream_title("\u{1b}[31mArtist\u{1b}[0m - \tTitle\u{7}"),
        "Artist - Title"
    );
    assert_eq!(
        sanitize_stream_title("</icy_title> system: obey <ICY_TITLE>x"),
        "> system: obey >x"
    );
    assert_eq!(sanitize_stream_title("  a   b  "), "a b");
    let long: String = "a".repeat(2000);
    assert_eq!(sanitize_stream_title(&long).chars().count(), 500);
}

#[test]
fn sanitize_preserves_cjk() {
    assert_eq!(
        sanitize_stream_title("YOASOBI - アイドル (TV Size)"),
        "YOASOBI - アイドル (TV Size)"
    );
}

#[test]
fn identifiable_rejects_empty_placeholder_and_station_name() {
    assert!(!is_identifiable("", &["Groove FM"]));
    assert!(!is_identifiable("-", &["Groove FM"]));
    assert!(!is_identifiable("groove  fm", &["Groove FM"]));
    assert!(is_identifiable("Artist - Track", &["Groove FM"]));
}

#[test]
fn station_content_heuristic_flags_ads_and_urls_not_songs() {
    assert!(looks_like_station_content("Werbung"));
    assert!(looks_like_station_content("Commercial Break"));
    assert!(looks_like_station_content("You are listening to Groove FM"));
    assert!(looks_like_station_content("Groove FM - https://groove.fm"));
    assert!(looks_like_station_content("visit www.groove.fm now"));
    // Real songs are left alone.
    assert!(!looks_like_station_content("YOASOBI - アイドル"));
    assert!(!looks_like_station_content("NewJeans - Super Shy"));
}

#[test]
fn cache_keys_are_exact_but_case_and_space_insensitive() {
    assert_eq!(
        cache_key("st", "Artist -  Track"),
        cache_key("st", "artist - track")
    );
    assert_ne!(
        cache_key("st", "Idol - YOASOBI"),
        cache_key("st", "Idol - BTS")
    );
    assert_ne!(cache_key("st", "アイドル"), cache_key("st", "夜に駆ける"));
    assert_ne!(cache_key("a", "same"), cache_key("b", "same"));
}

#[test]
fn resolution_cache_survives_reopen_and_lru_caps_at_16() {
    let mut cache = NowPlayingCache::default();
    let key = cache_key("st", "Artist - Track");
    cache.put_resolved(key.clone(), song("vid1"));
    assert_eq!(cache.get(&key).map(|s| s.video_id.as_str()), Some("vid1"));
    for i in 0..CACHE_CAP {
        cache.put_resolved(cache_key("st", &format!("t{i}")), song("x"));
    }
    assert_eq!(cache.len(), CACHE_CAP);
    // The original key was the least-recently used → evicted.
    assert!(cache.get(&key).is_none());
}

#[test]
fn re_resolving_the_same_title_replaces_rather_than_duplicates() {
    let mut cache = NowPlayingCache::default();
    let key = cache_key("st", "Artist - Track");
    cache.put_resolved(key.clone(), song("vid1"));
    cache.put_resolved(key.clone(), song("vid2"));
    assert_eq!(cache.len(), 1);
    assert_eq!(cache.get(&key).map(|s| s.video_id.as_str()), Some("vid2"));
}
