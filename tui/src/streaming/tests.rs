
use super::*;
use std::collections::VecDeque;

fn song(id: &str, artist: &str) -> Song {
    Song::remote(id, format!("t-{id}"), artist, "3:00")
}

fn station(seed: &str) -> StationState {
    StationState {
        mode: StreamingMode::Balanced,
        seed_video_id: seed.to_owned(),
        seed_artist_key: "seed artist".to_owned(),
        recent_track_ids: vec![seed.to_owned()],
        recent_artist_keys: Vec::new(),
        banned_track_ids: HashSet::new(),
        banned_artist_keys: HashSet::new(),
        seed_bias: SeedBias::default(),
        favorite_artist_keys: HashSet::new(),
        session_artist_bias: HashMap::new(),
        temporary_novelty_boost: 0.0,
        temporary_familiarity_boost: 0.0,
    }
}

#[test]
fn plan_local_filters_and_returns_requested_count() {
    fastrand::seed(42);
    let cfg = StreamingConfig::default();
    let mut st = station("seed");
    st.banned_track_ids.insert("blocked".to_owned());

    // A pool with the seed, a blocked track, and several playable distinct-artist tracks.
    let mut songs = vec![song("seed", "seed artist"), song("blocked", "x")];
    songs.extend((0..12).map(|i| song(&format!("c{i}"), &format!("artist{i}"))));
    let pool = pool_from_songs(songs, CandidateSource::YtdlpStreaming);

    let picks = plan_local(
        pool,
        &st,
        &Signals::default(),
        &Cooc::default(),
        &cfg,
        5,
        1000,
    );
    assert_eq!(picks.len(), 5);
    let ids: HashSet<&str> = picks.iter().map(|s| s.video_id.as_str()).collect();
    assert!(!ids.contains("seed"), "must not replay the seed");
    assert!(!ids.contains("blocked"), "must not pick a banned track");
}

#[test]
fn plan_local_surfaces_a_co_occurring_track_far_above_chance() {
    let cfg = StreamingConfig::default();
    let st = station("seed");

    // 'partner' strongly follows 'seed' in the raw play log.
    let mut pl: VecDeque<(String, i64)> = VecDeque::new();
    for i in 0..8 {
        pl.push_back(("seed".to_owned(), i * 100));
        pl.push_back(("partner".to_owned(), i * 100 + 5));
    }
    let cooc = Cooc::build(&pl, &cfg.cooc);

    let mut songs = vec![song("partner", "partner artist")];
    songs.extend((0..10).map(|i| song(&format!("f{i}"), &format!("filler{i}"))));
    let pool = pool_from_songs(songs, CandidateSource::YtdlpStreaming);

    // The final pick is softmax-sampled (intentionally exploratory), so a single seed is
    // brittle. Assert the aggregate instead: across many seeded trials the co-occurring
    // track is chosen more often than ANY individual non-co-occurring filler.
    let trials = 40u64;
    let mut partner_hits = 0u32;
    let mut filler_hits = std::collections::HashMap::<String, u32>::new();
    for s in 0..trials {
        fastrand::seed(s);
        let picks = plan_local(pool.clone(), &st, &Signals::default(), &cooc, &cfg, 3, 0);
        for p in &picks {
            if p.video_id == "partner" {
                partner_hits += 1;
            } else {
                *filler_hits.entry(p.video_id.clone()).or_default() += 1;
            }
        }
    }
    let top_filler = filler_hits.values().copied().max().unwrap_or(0);
    assert!(
        partner_hits > top_filler,
        "co-occurring track ({partner_hits}) should beat the best filler ({top_filler})"
    );
}

#[test]
fn pool_from_tagged_ranks_each_source_independently() {
    let tagged = vec![
        (song("w0", "a"), CandidateSource::WatchPlaylist),
        (song("y0", "b"), CandidateSource::YtdlpStreaming),
        (song("w1", "c"), CandidateSource::WatchPlaylist),
        (song("y1", "d"), CandidateSource::YtdlpStreaming),
        (song("w2", "e"), CandidateSource::WatchPlaylist),
    ];
    let pool = pool_from_tagged(tagged);
    let rank = |id: &str| {
        pool.iter()
            .find(|c| c.video_id() == id)
            .unwrap()
            .source_rank
    };
    // Ranks reset per source (interleaving in the input doesn't bleed across sources).
    assert_eq!((rank("w0"), rank("w1"), rank("w2")), (0, 1, 2));
    assert_eq!((rank("y0"), rank("y1")), (0, 1));
}

#[test]
fn watch_playlist_wins_dedup_over_ytdlp_for_same_track() {
    // Same canonical key from two sources → the higher-provenance WatchPlaylist copy survives.
    let cfg = StreamingConfig::default();
    let st = station("seed");
    let tagged = vec![
        (
            Song::remote("yt", "Hit Song", "Band", "3:00"),
            CandidateSource::YtdlpStreaming,
        ),
        (
            Song::remote("wp", "Hit Song", "Band", "3:00"),
            CandidateSource::WatchPlaylist,
        ),
    ];
    let pool = pool_from_tagged(tagged);
    let scored = score::filter_and_score(pool, &st, &Signals::default(), &Cooc::default(), &cfg, 0);
    assert_eq!(scored.len(), 1, "the duplicate is collapsed");
    assert_eq!(scored[0].video_id(), "wp", "watch-playlist copy is kept");
}

#[test]
fn plan_local_on_empty_pool_is_empty() {
    let picks = plan_local(
        Vec::new(),
        &station("seed"),
        &Signals::default(),
        &Cooc::default(),
        &StreamingConfig::default(),
        5,
        0,
    );
    assert!(picks.is_empty());
}

#[test]
fn shortlist_for_ai_returns_filtered_diverse_topk() {
    let cfg = StreamingConfig::default();
    let mut st = station("seed");
    st.banned_track_ids.insert("blocked".to_owned());

    let mut songs = vec![song("seed", "seed artist"), song("blocked", "x")];
    songs.extend((0..12).map(|i| song(&format!("c{i}"), &format!("artist{i}"))));
    let pool = pool_from_songs(songs, CandidateSource::YtdlpStreaming);

    let shortlist = shortlist_for_ai(
        pool,
        &st,
        &Signals::default(),
        &Cooc::default(),
        &cfg,
        8,
        1000,
    );
    assert_eq!(shortlist.len(), 8, "returns exactly k diverse candidates");
    let ids: HashSet<&str> = shortlist.iter().map(|c| c.video_id()).collect();
    assert!(!ids.contains("seed"), "filtered: seed excluded");
    assert!(!ids.contains("blocked"), "filtered: banned excluded");
    assert_eq!(ids.len(), 8, "no duplicates in the shortlist");
}

#[test]
fn merge_ai_picks_keeps_only_valid_ids_then_tops_up() {
    let shortlist = vec![
        song("a", "x"),
        song("b", "y"),
        song("c", "z"),
        song("d", "w"),
    ];
    let local_pick = vec![
        song("c", "z"),
        song("d", "w"),
        song("a", "x"),
        song("b", "y"),
    ];
    // DJAI returns: one valid, one duplicate of it, one hallucinated id not in the shortlist.
    let ids = vec!["b".to_owned(), "b".to_owned(), "ZZZ".to_owned()];

    let merged = merge_ai_picks(&ids, &shortlist, &local_pick, 3);
    let order: Vec<&str> = merged.iter().map(|s| s.video_id.as_str()).collect();
    // 'b' kept once (dup dropped, hallucination dropped), then top-up from local_pick order.
    assert_eq!(order, vec!["b", "c", "d"]);
}

#[test]
fn merge_ai_picks_empty_ids_falls_back_to_local() {
    let shortlist = vec![song("a", "x"), song("b", "y")];
    let local_pick = vec![song("a", "x"), song("b", "y")];
    let merged = merge_ai_picks(&[], &shortlist, &local_pick, 5);
    let order: Vec<&str> = merged.iter().map(|s| s.video_id.as_str()).collect();
    assert_eq!(order, vec!["a", "b"], "no DJAI ids → pure local pick");
}

#[test]
fn sanitize_final_picks_drops_a_banned_pick_that_reached_admission() {
    let banned = song("blocked", "x");
    let ok = song("ok", "y");
    let mut taste = SessionTaste::default();
    assert_eq!(
        taste.apply(TasteEdit::ban_track(&banned).expect("id")),
        TasteOutcome::Applied
    );
    let out = sanitize_final_picks(
        vec![banned.clone(), ok.clone()],
        &[],
        StreamingMode::Balanced,
        &StreamingConfig::default(),
        &taste,
    );
    let ids: Vec<&str> = out.iter().map(|s| s.video_id.as_str()).collect();
    assert_eq!(ids, vec!["ok"]);
    let empty = sanitize_final_picks(
        vec![banned],
        &[],
        StreamingMode::Balanced,
        &StreamingConfig::default(),
        &taste,
    );
    assert!(empty.is_empty());
}

/// A scored candidate with a chosen `base_score` (the only field the gate reads).
fn scored(id: &str, base: f32) -> Candidate {
    scored_src(id, base, CandidateSource::YtdlpStreaming)
}

fn scored_src(id: &str, base: f32, source: CandidateSource) -> Candidate {
    let mut c = Candidate::from_song(song(id, "a"), source, 0);
    c.base_score = base;
    c
}

fn test_cache_key(
    seed_artist: &str,
    mode: StreamingMode,
    recent_ids: &[String],
    candidate_ids: &[String],
) -> u64 {
    ai_cache_key(AiCacheKeyParts {
        seed_artist,
        mode,
        recent_ids,
        candidate_ids,
        station_query: "",
        avoid_artist_keys: &[],
        recovery_line: None,
        skip_streak: 0,
        profile_version: mode.profile(&StreamingConfig::default()).profile_version,
        prompt_recipe_hash: ai_recipe_hash(mode.profile(&StreamingConfig::default()).ai_recipe),
        taste_epoch: 0,
    })
}

#[test]
fn smart_gate_off_always_calls_the_model() {
    let cfg = StreamingConfig {
        ai: config::AiRerankConfig {
            smart_gate: false,
            ..Default::default()
        },
        ..Default::default()
    };
    // Even a runaway-clear local winner with a settled listener still spends the call.
    let shortlist = vec![
        scored_src("a", 0.9, CandidateSource::WatchPlaylist),
        scored("b", 0.1),
    ];
    assert!(should_call_ai(&shortlist, 0, &cfg));
}

#[test]
fn final_preflight_needed_only_for_risky_public_candidates() {
    let cfg = StreamingConfig::default();
    let official = Song::remote(
        "official",
        "Artist - Song (Official Audio)",
        "Artist - Topic",
        "3:10",
    );
    assert!(!final_preflight_needed(
        std::slice::from_ref(&official),
        &[],
        StreamingMode::Balanced,
        &cfg
    ));

    let review = Song::remote(
        "review",
        "Artist Song review and analysis",
        "Review Channel",
        "3:10",
    );
    assert!(final_preflight_needed(
        std::slice::from_ref(&review),
        &[],
        StreamingMode::Balanced,
        &cfg
    ));
}

#[test]
fn gate_calls_the_model_on_a_skip_streak_even_when_local_is_clear() {
    let cfg = StreamingConfig::default();
    let shortlist = vec![
        scored_src("a", 0.9, CandidateSource::WatchPlaylist),
        scored("b", 0.1),
    ]; // gap 0.8 >> ambiguity_gap
    assert!(
        !should_call_ai(&shortlist, 0, &cfg),
        "settled + clear → gated"
    );
    assert!(
        should_call_ai(&shortlist, 1, &cfg),
        "any skip streak → call"
    );
}

#[test]
fn gate_skips_a_clear_winner_but_calls_on_an_ambiguous_top_two() {
    let cfg = StreamingConfig::default(); // ambiguity_gap 0.15
    let clear = vec![
        scored_src("a", 0.80, CandidateSource::WatchPlaylist),
        scored("b", 0.50),
    ]; // gap 0.30 → confident local
    assert!(
        !should_call_ai(&clear, 0, &cfg),
        "clear local winner → gated"
    );
    let close = vec![
        scored_src("a", 0.80, CandidateSource::WatchPlaylist),
        scored("b", 0.74),
    ]; // gap 0.06 → ambiguous
    assert!(should_call_ai(&close, 0, &cfg), "ambiguous top two → call");
}

#[test]
fn gate_skips_when_there_is_nothing_to_rerank() {
    let cfg = StreamingConfig::default();
    assert!(
        !should_call_ai(&[], 0, &cfg),
        "empty shortlist → nothing to do"
    );
    assert!(
        !should_call_ai(&[scored("a", 0.5)], 0, &cfg),
        "one candidate → nothing to rerank"
    );
}

#[test]
fn ai_cache_key_is_stable_order_independent_and_query_sensitive() {
    let recent = vec!["r1".to_owned(), "r2".to_owned()];
    let cands = vec!["x".to_owned(), "y".to_owned(), "z".to_owned()];
    let key = test_cache_key("seed", StreamingMode::Balanced, &recent, &cands);
    // Same query → same key; candidate *order* doesn't matter (the set does).
    assert_eq!(
        key,
        test_cache_key("seed", StreamingMode::Balanced, &recent, &cands)
    );
    let reordered = vec!["z".to_owned(), "x".to_owned(), "y".to_owned()];
    assert_eq!(
        key,
        test_cache_key("seed", StreamingMode::Balanced, &recent, &reordered)
    );
    // Every query dimension is part of the key.
    assert_ne!(
        key,
        test_cache_key("other", StreamingMode::Balanced, &recent, &cands)
    );
    assert_ne!(
        key,
        test_cache_key("seed", StreamingMode::Discovery, &recent, &cands)
    );
    assert_ne!(
        key,
        test_cache_key("seed", StreamingMode::Balanced, &[], &cands)
    );
    assert_ne!(
        key,
        test_cache_key("seed", StreamingMode::Balanced, &recent, &["x".to_owned()])
    );
}
