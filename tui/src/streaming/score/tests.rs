
use super::*;
use crate::api::Song;
use crate::streaming::candidate::CandidateSource;
use std::collections::VecDeque;

fn cand(id: &str, title: &str, artist: &str, rank: usize) -> Candidate {
    Candidate::from_song(
        Song::remote(id, title, artist, "3:00"),
        CandidateSource::YtdlpStreaming,
        rank,
    )
}

fn station(seed: &str) -> StationState {
    StationState {
        mode: Default::default(),
        seed_video_id: seed.to_owned(),
        seed_artist_key: "seedartist".to_owned(),
        recent_track_ids: vec![seed.to_owned()],
        recent_artist_keys: Vec::new(),
        banned_track_ids: HashSet::new(),
        banned_artist_keys: HashSet::new(),
        seed_bias: crate::streaming::SeedBias::default(),
        favorite_artist_keys: HashSet::new(),
        session_artist_bias: std::collections::HashMap::new(),
        temporary_novelty_boost: 0.0,
        temporary_familiarity_boost: 0.0,
    }
}

#[test]
fn hard_filters_drop_disqualified_candidates() {
    let cfg = StreamingConfig::default();
    let mut st = station("seed");
    st.banned_track_ids.insert("banned".to_owned());
    st.banned_artist_keys.insert("blocked".to_owned());
    let mut sig = Signals::default();
    sig.toggle_dislike("hated", "z", 0);

    let pool = vec![
        cand("seed", "Seed", "a", 0),         // == seed
        cand("banned", "B", "a", 0),          // banned id
        cand("hated", "H", "a", 0),           // disliked
        cand("byblocked", "X", "Blocked", 0), // banned artist
        cand("tiny", "Skit", "a", 0),         // too short (set below)
        cand("ok", "Good", "a", 0),           // survives
    ];
    // Make "tiny" too short.
    let mut pool = pool;
    pool[4].duration_secs = Some(5);

    let scored = filter_and_score(pool, &st, &sig, &Cooc::default(), &cfg, 1000);
    let ids: Vec<&str> = scored.iter().map(Candidate::video_id).collect();
    assert_eq!(ids, vec!["ok"]);
}

#[test]
fn dedup_keeps_one_per_canonical_key() {
    let cfg = StreamingConfig::default();
    let st = station("seed");
    let pool = vec![
        cand("v1", "Hit Song (Official Video)", "Band", 3),
        cand("v2", "Hit Song", "Band", 0), // same canonical, better rank
    ];
    let scored = filter_and_score(pool, &st, &Signals::default(), &Cooc::default(), &cfg, 0);
    assert_eq!(scored.len(), 1);
    assert_eq!(scored[0].video_id(), "v2"); // lower source_rank wins
}

#[test]
fn co_occurrence_lifts_the_related_candidate() {
    let cfg = StreamingConfig::default();
    let st = station("seed");
    // Build a graph where 'seed' is strongly followed by 'related'.
    let mut pl: VecDeque<(String, i64)> = VecDeque::new();
    for i in 0..5 {
        pl.push_back(("seed".to_owned(), i * 100));
        pl.push_back(("related".to_owned(), i * 100 + 10));
    }
    let cooc = Cooc::build(&pl, &cfg.cooc);
    let pool = vec![cand("related", "R", "a", 0), cand("unrelated", "U", "b", 0)];
    let scored = filter_and_score(pool, &st, &Signals::default(), &cooc, &cfg, 0);
    let related = scored.iter().find(|c| c.video_id() == "related").unwrap();
    let unrelated = scored.iter().find(|c| c.video_id() == "unrelated").unwrap();
    assert!(related.base_score > unrelated.base_score);
}

#[test]
fn feature_scores_are_populated_and_in_range() {
    let cfg = StreamingConfig::default();
    let st = station("seed");
    // A graph where 'seed' is strongly followed by 'related' so transition/cooc are non-flat.
    let mut pl: VecDeque<(String, i64)> = VecDeque::new();
    for i in 0..5 {
        pl.push_back(("seed".to_owned(), i * 100));
        pl.push_back(("related".to_owned(), i * 100 + 10));
    }
    let cooc = Cooc::build(&pl, &cfg.cooc);
    let pool = vec![
        cand("related", "R", "seedartist", 0),
        cand("other", "O", "b", 0),
    ];
    let scored = filter_and_score(pool, &st, &Signals::default(), &cooc, &cfg, 0);
    for c in &scored {
        let f = &c.features;
        for v in [
            f.cooc,
            f.seed_affinity,
            f.novelty,
            f.continuation,
            f.completion,
            f.music_tier,
            f.transition,
        ] {
            assert!((0.0..=1.0).contains(&v), "feature out of [0,1]: {v}");
        }
        // `novelty` field mirrors `features.novelty`.
        assert_eq!(c.novelty, f.novelty);
    }
    // The same-seed-artist related track has the stronger transition evidence.
    let related = scored.iter().find(|c| c.video_id() == "related").unwrap();
    let other = scored.iter().find(|c| c.video_id() == "other").unwrap();
    assert!(related.features.transition > other.features.transition);
}

#[test]
fn never_played_is_more_novel_than_recently_overplayed() {
    let cfg = StreamingConfig::default();
    let st = station("seed");
    let mut sig = Signals::default();
    // 'stale' was played a lot, just now.
    for _ in 0..20 {
        sig.record_play("stale", "a", 1.0, 1000);
    }
    let pool = vec![cand("fresh", "F", "a", 0), cand("stale", "S", "a", 0)];
    let scored = filter_and_score(pool, &st, &sig, &Cooc::default(), &cfg, 1000);
    let fresh = scored.iter().find(|c| c.video_id() == "fresh").unwrap();
    let stale = scored.iter().find(|c| c.video_id() == "stale").unwrap();
    assert!(fresh.novelty > stale.novelty);
}

#[test]
fn music_tier_lifts_official_audio_over_plain_upload() {
    let cfg = StreamingConfig::default();
    let st = station("seed");
    // Identical in every behavioral signal; only the title's "official audio" tier differs.
    // Distinct base titles so they don't collapse under canonical dedup.
    let pool = vec![
        cand("off", "Alpha (Official Audio)", "Same Artist", 0),
        cand("plain", "Beta", "Same Artist", 0),
    ];
    let scored = filter_and_score(pool, &st, &Signals::default(), &Cooc::default(), &cfg, 0);
    let off = scored.iter().find(|c| c.video_id() == "off").unwrap();
    let plain = scored.iter().find(|c| c.video_id() == "plain").unwrap();
    assert!(
        off.base_score > plain.base_score,
        "official-audio tier outranks a plain upload"
    );
}

#[test]
fn more_like_seed_promotes_a_near_tie() {
    let cfg = StreamingConfig::default();
    let mut taste = crate::streaming::SessionTaste::default();
    assert_eq!(
        taste.apply(crate::streaming::TasteEdit::parse_seed("jazz").expect("term")),
        crate::streaming::TasteOutcome::Applied
    );
    let mut st = station("seed");
    st.seed_bias = crate::streaming::project_taste(&taste, &[]).seed_bias;
    let pool = vec![
        cand("hit", "Late Jazz Night", "Same Artist", 0),
        cand("miss", "Plain Rock Tune", "Same Artist", 0),
    ];
    let scored = filter_and_score(pool, &st, &Signals::default(), &Cooc::default(), &cfg, 0);
    let hit = scored.iter().find(|c| c.video_id() == "hit").unwrap();
    let miss = scored.iter().find(|c| c.video_id() == "miss").unwrap();
    assert!(
        hit.base_score > miss.base_score,
        "more-like jazz should lift the matching title ({hit} vs {miss})",
        hit = hit.base_score,
        miss = miss.base_score
    );
}

#[test]
fn exclude_seed_demotes_but_still_ranks_the_only_survivor() {
    let cfg = StreamingConfig::default();
    let mut taste = crate::streaming::SessionTaste::default();
    assert_eq!(
        taste.apply(crate::streaming::TasteEdit::parse_seed("-jazz").expect("term")),
        crate::streaming::TasteOutcome::Applied
    );
    let mut st = station("seed");
    st.seed_bias = crate::streaming::project_taste(&taste, &[]).seed_bias;
    let pool = vec![cand("only", "Late Jazz Night", "Trio", 0)];
    let scored = filter_and_score(pool, &st, &Signals::default(), &Cooc::default(), &cfg, 0);
    assert_eq!(scored.len(), 1);
    assert_eq!(scored[0].video_id(), "only");
    let baseline = filter_and_score(
        vec![cand("only", "Late Jazz Night", "Trio", 0)],
        &station("seed"),
        &Signals::default(),
        &Cooc::default(),
        &cfg,
        0,
    );
    assert!(
        scored[0].base_score < baseline[0].base_score,
        "exclude jazz should lower the matching title ({demoted} vs {baseline})",
        demoted = scored[0].base_score,
        baseline = baseline[0].base_score
    );
}

#[test]
fn musicgate_drops_non_music_titles() {
    let cfg = StreamingConfig::default(); // gate enabled by default
    let st = station("seed");
    let pool = vec![
        cand("r", "Artist Reaction Video", "Some Channel", 0),
        cand("ok", "Real Song", "Band", 0),
    ];
    let scored = filter_and_score(pool, &st, &Signals::default(), &Cooc::default(), &cfg, 0);
    let ids: Vec<&str> = scored.iter().map(Candidate::video_id).collect();
    assert_eq!(ids, vec!["ok"]);
}

#[test]
fn musicgate_disabled_keeps_non_music() {
    let mut cfg = StreamingConfig::default();
    cfg.gate.enabled = false;
    let st = station("seed");
    let pool = vec![cand("r", "Big Reaction Video", "Chan", 0)];
    let scored = filter_and_score(pool, &st, &Signals::default(), &Cooc::default(), &cfg, 0);
    assert_eq!(scored.len(), 1, "gate off → non-music passes");
}

#[test]
fn musicgate_exempts_watch_playlist_when_flag_off() {
    let mut cfg = StreamingConfig::default();
    cfg.gate.gate_watch_playlist = false;
    let st = station("seed");
    // Same non-music marker from both sources: the exempt WatchPlaylist copy survives,
    // the yt-dlp one is dropped.
    let wp = Candidate::from_song(
        Song::remote("wp", "Tour Vlog", "X", "3:00"),
        CandidateSource::WatchPlaylist,
        0,
    );
    let yt = Candidate::from_song(
        Song::remote("yt", "Other Vlog", "Y", "3:00"),
        CandidateSource::YtdlpStreaming,
        0,
    );
    let scored = filter_and_score(
        vec![wp, yt],
        &st,
        &Signals::default(),
        &Cooc::default(),
        &cfg,
        0,
    );
    let ids: Vec<&str> = scored.iter().map(Candidate::video_id).collect();
    assert_eq!(ids, vec!["wp"]);
}

#[test]
fn gimmick_blocking_drops_nightcore_in_focused_mode() {
    let cfg = StreamingConfig::default();
    let mut st = station("seed");
    st.mode = StreamingMode::Focused;
    // Pool large enough to clear GATE_MIN_POOL; one gimmick among real songs.
    let mut pool = vec![cand("ng", "Song (Nightcore)", "A", 0)];
    pool.extend((0..7).map(|i| cand(&format!("s{i}"), &format!("Track {i}"), &format!("B{i}"), 0)));
    let scored = filter_and_score(pool, &st, &Signals::default(), &Cooc::default(), &cfg, 0);
    let ids: Vec<&str> = scored.iter().map(Candidate::video_id).collect();
    assert!(!ids.contains(&"ng"), "nightcore dropped in Focused mode");
    assert_eq!(ids.len(), 7);
}

#[test]
fn altered_versions_drop_in_balanced_mode() {
    let cfg = StreamingConfig::default();
    let st = station("seed");
    let mut pool = vec![cand("ng", "Song (Nightcore)", "A", 0)];
    pool.extend((0..7).map(|i| cand(&format!("s{i}"), &format!("Track {i}"), &format!("B{i}"), 0)));
    let scored = filter_and_score(pool, &st, &Signals::default(), &Cooc::default(), &cfg, 0);
    let ids: Vec<&str> = scored.iter().map(Candidate::video_id).collect();
    assert!(
        !ids.contains(&"ng"),
        "altered versions are dropped in Balanced mode"
    );
}

#[test]
fn classify_pool_labels_kept_and_rejected_with_reasons() {
    let cfg = StreamingConfig::default();
    let st = station("seed");
    let pool = vec![
        cand("seed", "Seed", "a", 0),                   // == seed
        cand("react", "Big Reaction Video", "Chan", 0), // non-music
        cand("ok", "Real Song", "Band", 0),             // survives
    ];
    let verdicts = classify_pool(&pool, &st, &Signals::default(), &cfg);
    let by_id = |id: &str| verdicts.iter().find(|v| v.video_id == id).unwrap();
    assert_eq!(
        verdicts.len(),
        pool.len(),
        "exactly one verdict per candidate"
    );
    assert!(!by_id("seed").kept);
    assert_eq!(by_id("seed").reason, "seed");
    assert!(!by_id("react").kept);
    assert_eq!(by_id("react").reason, "reaction video");
    assert!(by_id("ok").kept);
    assert_eq!(by_id("ok").reason, "kept");
}

#[test]
fn classify_pool_flags_canonical_duplicates() {
    let cfg = StreamingConfig::default();
    let st = station("seed");
    let pool = vec![
        cand("a", "Hit Song", "Band", 0),
        cand("b", "Hit Song (Official Video)", "Band", 1), // same canonical key
    ];
    let verdicts = classify_pool(&pool, &st, &Signals::default(), &cfg);
    let kept: Vec<&str> = verdicts
        .iter()
        .filter(|v| v.kept)
        .map(|v| v.video_id.as_str())
        .collect();
    let dups: Vec<&str> = verdicts
        .iter()
        .filter(|v| v.reason == "duplicate")
        .map(|v| v.video_id.as_str())
        .collect();
    assert_eq!(kept, vec!["a"]);
    assert_eq!(dups, vec!["b"]);
}

#[test]
fn altered_versions_demote_without_starving_discovery_pool() {
    let cfg = StreamingConfig::default();
    let mut st = station("seed");
    st.mode = StreamingMode::Discovery;
    let pool = vec![
        cand("ng1", "A (Nightcore)", "A", 0),
        cand("ng2", "B (Karaoke)", "B", 0),
    ];
    let scored = filter_and_score(pool, &st, &Signals::default(), &Cooc::default(), &cfg, 0);
    assert_eq!(scored.len(), 2, "Discovery demotes but does not starve");
}
