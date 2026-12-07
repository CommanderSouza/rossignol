
use super::*;

#[test]
fn qualifiers_and_punctuation_are_ignored_for_keying() {
    assert_eq!(
        canonical_key("Song (Official Video)", "The Band"),
        canonical_key("song", "the band")
    );
    assert_eq!(
        canonical_key("Café — Déjà", "Artist!"),
        canonical_key("café — déjà", "artist")
    );
}

#[test]
fn different_songs_keep_distinct_keys() {
    assert_ne!(canonical_key("A", "x"), canonical_key("B", "x"));
    assert_ne!(canonical_key("A", "x"), canonical_key("A", "y"));
}

#[test]
fn version_markers_are_penalized() {
    assert_eq!(version_penalty("Song"), 0.0);
    assert!(version_penalty("Song (Live)") > 0.0);
    assert!(version_penalty("Song (Live at Wembley) [Remix]") >= version_penalty("Song (Live)"));
    assert!(version_penalty("Song (Sped Up)") > 0.0);
}
