use super::*;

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
