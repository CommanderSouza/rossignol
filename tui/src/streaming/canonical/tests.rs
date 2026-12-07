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
