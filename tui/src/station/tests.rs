use super::*;

#[test]
fn from_intent_normalizes_and_dedupes_avoid_artists() {
    let p = StationProfile::from_intent(
        "  late night drive  ",
        Some("wide"),
        &[
            "The Beatles".to_owned(),
            "the  beatles".to_owned(),
            "  ".to_owned(),
        ],
    );
    assert_eq!(p.query, "late night drive");
    assert_eq!(p.explore, Explore::Wide);
    // Case/space-collapsed to one key; the blank is dropped.
    assert_eq!(
        p.avoid_artist_keys,
        vec![crate::signals::normalize_artist("The Beatles")]
    );
}

#[test]
fn apply_feedback_adds_down_removes_boost_and_reports_change() {
    let mut p = StationProfile {
        query: "q".to_owned(),
        explore: Explore::Balanced,
        avoid_artist_keys: vec![crate::signals::normalize_artist("Already Avoided")],
    };
    // Add a down-voted artist (deduped/normalized), and un-avoid the boosted one.
    let changed = p.apply_feedback(
        &["Nickelback".to_owned(), "nickelback".to_owned()],
        &["Already Avoided".to_owned()],
    );
    assert!(changed, "the avoid list changed");
    assert_eq!(
        p.avoid_artist_keys,
        vec![crate::signals::normalize_artist("Nickelback")]
    );
    // It never touches the explore level (no surprise mode flips).
    assert_eq!(p.explore, Explore::Balanced);
    // A no-op pass reports no change.
    assert!(!p.apply_feedback(&[], &["someone not avoided".to_owned()]));
}

#[test]
fn store_round_trips_and_exposes_avoid_keys() {
    let store = StationStore {
        active: Some(StationProfile {
            query: "rainy day".to_owned(),
            explore: Explore::Tight,
            avoid_artist_keys: vec!["nickelback".to_owned()],
        }),
    };
    let json = serde_json::to_string(&store).unwrap();
    let back: StationStore = serde_json::from_str(&json).unwrap();
    assert_eq!(back.avoid_artist_keys(), vec!["nickelback".to_owned()]);
    assert_eq!(back.active.unwrap().explore, Explore::Tight);
    // An empty store yields no avoid keys, and a bare object fills from defaults.
    assert!(StationStore::default().avoid_artist_keys().is_empty());
    let bare: StationStore = serde_json::from_str("{}").unwrap();
    assert!(bare.active.is_none());
}
