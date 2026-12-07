use super::*;
use crate::streaming::candidate::CandidateSource;

fn song(id: &str, title: &str, artist: &str) -> Song {
    Song::remote(id, title, artist, "3:00")
}

fn cand(id: &str, title: &str, artist: &str) -> Candidate {
    Candidate::from_song(song(id, title, artist), CandidateSource::YtdlpStreaming, 0)
}

#[test]
fn apply_is_idempotent_for_the_same_ban() {
    let track = song("vid1", "Night", "Slowdive");
    let edit = TasteEdit::ban_track(&track).expect("usable id");
    let mut taste = SessionTaste::default();
    assert_eq!(taste.apply(edit.clone()), TasteOutcome::Applied);
    assert_eq!(taste.apply(edit), TasteOutcome::AlreadyApplied);
    assert_eq!(
        taste.counts(),
        TasteCounts {
            banned: 1,
            seeds: 0
        }
    );
    assert_eq!(taste.entries().len(), 1);
}

#[test]
fn polarity_flip_keeps_the_term_in_place() {
    let mut taste = SessionTaste::default();
    assert_eq!(
        taste.apply(TasteEdit::parse_seed("jazz").expect("term")),
        TasteOutcome::Applied
    );
    assert_eq!(
        taste.apply(TasteEdit::parse_seed("rock").expect("term")),
        TasteOutcome::Applied
    );
    assert_eq!(
        taste.apply(TasteEdit::parse_seed("-jazz").expect("term")),
        TasteOutcome::Applied
    );
    let entries: Vec<_> = taste.entries().collect();
    match entries.as_slice() {
        [TasteEntry::Seed(first), TasteEntry::Seed(second)] => {
            assert_eq!(first.term.as_str(), "jazz");
            assert_eq!(first.polarity, SeedPolarity::Exclude);
            assert_eq!(second.term.as_str(), "rock");
            assert_eq!(second.polarity, SeedPolarity::MoreLike);
        }
        other => panic!("expected two seeds oldest-first, got {other:?}"),
    }
    assert_eq!(
        taste.apply(TasteEdit::parse_seed("-jazz").expect("term")),
        TasteOutcome::AlreadyApplied
    );
}

#[test]
fn seed_cap_refuses_without_mutating() {
    let mut taste = SessionTaste::default();
    for i in 0..SEED_TERMS_MAX {
        let edit = TasteEdit::parse_seed(&format!("term{i}")).expect("term");
        assert_eq!(taste.apply(edit), TasteOutcome::Applied);
    }
    let before = taste.clone();
    let overflow = TasteEdit::parse_seed("overflow").expect("term");
    assert_eq!(taste.apply(overflow), TasteOutcome::SeedLimitReached);
    assert_eq!(taste, before);
    assert_eq!(taste.counts().seeds, SEED_TERMS_MAX);
    let flip = TasteEdit::parse_seed("-term0").expect("term");
    assert_eq!(taste.apply(flip), TasteOutcome::Applied);
    assert_eq!(taste.counts().seeds, SEED_TERMS_MAX);
}

#[test]
fn rejects_song_matches_track_and_artist_bans_only() {
    let banned_track = song("nope", "Skip Me", "Keep Artist");
    let same_artist = song("ok-id", "Another", "Keep Artist");
    let other = song("fine", "Fine", "Someone Else");
    let mut taste = SessionTaste::default();
    assert_eq!(
        taste.apply(TasteEdit::ban_track(&banned_track).expect("id")),
        TasteOutcome::Applied
    );
    assert!(taste.rejects_song(&banned_track));
    assert!(!taste.rejects_song(&same_artist));
    assert!(!taste.rejects_song(&other));
    assert_eq!(
        taste.apply(TasteEdit::ban_artist(&same_artist).expect("artist")),
        TasteOutcome::Applied
    );
    assert!(taste.rejects_song(&same_artist));
    assert!(!taste.rejects_song(&other));
    let seed = TasteEdit::parse_seed("fine").expect("term");
    assert!(!seed.rejects(&other));
    assert_eq!(taste.apply(seed), TasteOutcome::Applied);
    assert!(!taste.rejects_song(&other));
}

#[test]
fn seed_bias_promotes_and_demotes_without_rejecting() {
    let more = Seed {
        term: SeedTerm::new("jazz").expect("term"),
        polarity: SeedPolarity::MoreLike,
    };
    let exclude = Seed {
        term: SeedTerm::new("jazz").expect("term"),
        polarity: SeedPolarity::Exclude,
    };
    let hit = cand("a", "Late Jazz Night", "Trio");
    let miss = cand("b", "Rock Anthem", "Band");
    let more_bias = SeedBias { terms: vec![more] };
    let exclude_bias = SeedBias {
        terms: vec![exclude],
    };
    assert_eq!(more_bias.score(&hit), 0.5);
    assert_eq!(more_bias.score(&miss), 0.0);
    assert_eq!(exclude_bias.score(&hit), -0.5);
    assert_eq!(exclude_bias.score(&miss), 0.0);
    let two = SeedBias {
        terms: vec![
            Seed {
                term: SeedTerm::new("jazz").expect("term"),
                polarity: SeedPolarity::MoreLike,
            },
            Seed {
                term: SeedTerm::new("night").expect("term"),
                polarity: SeedPolarity::MoreLike,
            },
        ],
    };
    assert_eq!(two.score(&hit), 1.0);
}

#[test]
fn project_taste_unions_session_bans_and_brands_empty_avoid_keys_out() {
    let mut taste = SessionTaste::default();
    let track = song("banned-id", "Gone", "Session Band");
    let artist = song("other", "Stay", "Banned Act");
    assert_eq!(
        taste.apply(TasteEdit::ban_track(&track).expect("id")),
        TasteOutcome::Applied
    );
    assert_eq!(
        taste.apply(TasteEdit::ban_artist(&artist).expect("artist")),
        TasteOutcome::Applied
    );
    assert_eq!(
        taste.apply(TasteEdit::parse_seed("ambient").expect("term")),
        TasteOutcome::Applied
    );
    let projected = project_taste(&taste, &["durable-act".to_owned(), String::new()]);
    assert!(projected.banned_track_ids.contains("banned-id"));
    assert!(projected.banned_artist_keys.contains("banned act"));
    assert!(projected.banned_artist_keys.contains("durable-act"));
    assert!(!projected.banned_artist_keys.contains(""));
    assert!(!projected.seed_bias.is_empty());
}

#[test]
fn forget_at_lifts_by_entries_order_and_ignores_stale_indexes() {
    let mut taste = SessionTaste::default();
    assert_eq!(
        taste.apply(TasteEdit::ban_track(&song("t", "T", "A")).expect("id")),
        TasteOutcome::Applied
    );
    assert_eq!(
        taste.apply(TasteEdit::parse_seed("tag").expect("term")),
        TasteOutcome::Applied
    );
    assert!(taste.forget_at(0));
    assert_eq!(taste.counts().banned, 0);
    assert_eq!(taste.counts().seeds, 1);
    assert!(!taste.forget_at(9));
    assert_eq!(taste.counts().seeds, 1);
    assert!(taste.forget_at(0));
    assert!(taste.counts().is_empty());
}

#[test]
fn snapshot_replacement_is_atomic_and_bumps_epoch() {
    let mut source = SessionTaste::default();
    assert_eq!(
        source.apply(TasteEdit::ban_track(&song("track", "Song", "Artist")).unwrap()),
        TasteOutcome::Applied
    );
    assert_eq!(
        source.apply(TasteEdit::parse_seed("ambient").unwrap()),
        TasteOutcome::Applied
    );
    let snapshot = source.snapshot();

    let mut target = SessionTaste::default();
    let epoch = target.epoch();
    target.replace_snapshot(snapshot.clone()).unwrap();
    assert_eq!(target.snapshot(), snapshot);
    assert_eq!(target.epoch(), epoch.wrapping_add(1));
}

#[test]
fn portable_presets_never_include_local_file_identifiers() {
    for path in [
        "/Users/alice/Music/private.mp3",
        "C:\\Users\\alice\\Music\\private.mp3",
    ] {
        let song = Song::local_file(std::path::PathBuf::from(path));
        let mut taste = SessionTaste::default();
        assert_eq!(
            taste.apply(TasteEdit::ban_track(&song).unwrap()),
            TasteOutcome::Applied
        );
        assert_eq!(
            taste.snapshot().validate(),
            Err(TasteError::InvalidSnapshot("invalid banned track"))
        );
    }
}
