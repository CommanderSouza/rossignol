
use super::*;

#[test]
fn missing_fields_default_to_empty() {
    let s: Signals = serde_json::from_str("{}").unwrap();
    assert!(s.tracks.is_empty());
    assert!(s.artist_weight.is_empty());
    assert!(s.play_log.is_empty());
}

#[test]
fn json_round_trips() {
    let mut s = Signals::default();
    s.record_play("a", "artist x", 1.0, 100);
    s.toggle_dislike("b", "artist y", 200);
    let text = serde_json::to_string(&s).unwrap();
    let back: Signals = serde_json::from_str(&text).unwrap();
    assert_eq!(back.tracks.get("a").unwrap().play_count, 1);
    assert!(back.is_disliked("b"));
    assert_eq!(back.play_log.len(), 1); // only the full play logged
}

#[test]
fn full_play_counts_as_completed_and_lifts_artist() {
    let mut s = Signals::default();
    s.record_play("a", "x", 0.95, 10);
    let t = s.tracks.get("a").unwrap();
    assert_eq!(t.play_count, 1);
    assert_eq!(t.completed_count, 1);
    assert!(*s.artist_weight.get("x").unwrap() > 0.0);
}

#[test]
fn short_play_is_not_completed() {
    let mut s = Signals::default();
    s.record_play("a", "x", 0.5, 10);
    let t = s.tracks.get("a").unwrap();
    assert_eq!(t.play_count, 1);
    assert_eq!(t.completed_count, 0);
    // A non-completing *play* doesn't move artist affinity (only completions do).
    assert!(!s.artist_weight.contains_key("x"));
}

#[test]
fn skip_severity_scales_the_artist_penalty() {
    let strong = {
        let mut s = Signals::default();
        s.record_skip("a", "x", 0.02, 10, 1.0);
        *s.artist_weight.get("x").unwrap()
    };
    let moderate = {
        let mut s = Signals::default();
        s.record_skip("a", "x", 0.25, 10, 1.0);
        *s.artist_weight.get("x").unwrap()
    };
    let weak = {
        let mut s = Signals::default();
        s.record_skip("a", "x", 0.6, 10, 1.0);
        *s.artist_weight.get("x").unwrap()
    };
    // More negative the earlier the skip.
    assert!(strong < moderate);
    assert!(moderate < weak);
    assert!(weak < 0.0);
}

#[test]
fn late_skip_is_neutral() {
    let mut s = Signals::default();
    s.record_skip("a", "x", 0.9, 10, 1.0);
    // No penalty for a near-complete listen.
    assert!(!s.artist_weight.contains_key("x"));
    assert_eq!(s.tracks.get("a").unwrap().skip_count, 1);
}

#[test]
fn feedback_scale_discounts_the_penalty() {
    let full = {
        let mut s = Signals::default();
        s.record_skip("a", "x", 0.02, 10, 1.0);
        *s.artist_weight.get("x").unwrap()
    };
    let scaled = {
        let mut s = Signals::default();
        s.record_skip("a", "x", 0.02, 10, 0.3);
        *s.artist_weight.get("x").unwrap()
    };
    assert!(scaled > full); // less negative when down-weighted
    assert!(scaled < 0.0);
}

#[test]
fn insta_skip_is_excluded_from_play_log() {
    let mut s = Signals::default();
    s.record_skip("a", "x", 0.02, 10, 1.0); // strong skip → not logged
    s.record_skip("b", "x", 0.5, 11, 1.0); // heard enough → logged
    let logged: Vec<&str> = s.play_log.iter().map(|(v, _)| v.as_str()).collect();
    assert_eq!(logged, vec!["b"]);
}

#[test]
fn toggle_dislike_flips_and_clears() {
    let mut s = Signals::default();
    assert!(!s.is_disliked("a"));
    assert!(s.toggle_dislike("a", "x", 10));
    assert!(s.is_disliked("a"));
    let after_dislike = *s.artist_weight.get("x").unwrap();
    assert!(after_dislike < 0.0);
    assert!(!s.toggle_dislike("a", "x", 11));
    assert!(!s.is_disliked("a"));
    // Undo restores the affinity to the canonical absent-zero representation.
    assert!(!s.artist_weight.contains_key("x"));
}

#[test]
fn artist_weight_is_clamped() {
    let mut s = Signals::default();
    for i in 0..50 {
        s.record_like(&format!("t{i}"), "x", true, 10 + i as i64);
    }
    assert_eq!(*s.artist_weight.get("x").unwrap(), ARTIST_WEIGHT_MAX);
}

#[test]
fn play_log_is_bounded() {
    let mut s = Signals::default();
    for i in 0..(PLAY_LOG_MAX + 25) {
        s.record_play(&format!("t{i}"), "x", 1.0, i as i64);
    }
    assert_eq!(s.play_log.len(), PLAY_LOG_MAX);
    // Oldest evicted; the most recent survives.
    assert_eq!(
        s.play_log.back().unwrap().0,
        format!("t{}", PLAY_LOG_MAX + 24)
    );
}

#[test]
fn tracks_are_capped_keeping_disliked() {
    let mut s = Signals::default();
    // One old disliked entry that must survive eviction.
    s.toggle_dislike("keep-disliked", "z", 1);
    for i in 0..(TRACKS_MAX + 10) {
        s.record_play(&format!("t{i}"), "x", 1.0, 1000 + i as i64);
    }
    assert_eq!(s.tracks.len(), TRACKS_MAX);
    assert!(s.is_disliked("keep-disliked"));
}

#[test]
fn normalize_artist_collapses_case_and_space() {
    assert_eq!(normalize_artist("  The   Strokes "), "the strokes");
    assert_eq!(normalize_artist("BTS"), "bts");
}
