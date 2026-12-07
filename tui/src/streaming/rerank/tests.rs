
use super::*;
use crate::api::Song;
use crate::streaming::candidate::CandidateSource;
use std::collections::HashSet;

fn scored(id: &str, artist: &str, base: f32) -> Candidate {
    let mut c = Candidate::from_song(
        Song::remote(id, format!("t-{id}"), artist, "3:00"),
        CandidateSource::YtdlpStreaming,
        0,
    );
    c.base_score = base;
    c
}

fn station() -> StationState {
    StationState {
        mode: Default::default(),
        seed_video_id: "seed".to_owned(),
        seed_artist_key: "seed".to_owned(),
        recent_track_ids: Vec::new(),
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
fn returns_requested_count_when_pool_is_large_enough() {
    fastrand::seed(1);
    let pool: Vec<Candidate> = (0..10)
        .map(|i| scored(&format!("v{i}"), &format!("a{i}"), 1.0 - i as f32 * 0.05))
        .collect();
    let picks = select(
        pool,
        &station(),
        &Cooc::default(),
        &StreamingConfig::default(),
        5,
    );
    assert_eq!(picks.len(), 5);
    // No duplicate ids.
    let unique: HashSet<&str> = picks.iter().map(|s| s.video_id.as_str()).collect();
    assert_eq!(unique.len(), 5);
}

#[test]
fn artist_cooldown_spaces_same_artist_picks() {
    fastrand::seed(7);
    // Five tracks by "dominant" (high score) + plenty of alternatives.
    let mut pool: Vec<Candidate> = (0..5)
        .map(|i| scored(&format!("d{i}"), "dominant", 1.0))
        .collect();
    pool.extend((0..15).map(|i| scored(&format!("o{i}"), &format!("other{i}"), 0.9)));
    let picks = select(
        pool,
        &station(),
        &Cooc::default(),
        &StreamingConfig::default(),
        5,
    );
    // With gap 8 and 5 picks, "dominant" can appear at most once.
    let dominant = picks.iter().filter(|s| s.artist == "dominant").count();
    assert!(dominant <= 1, "artist clumped: {dominant} dominant picks");
}

#[test]
fn empty_or_zero_n_returns_empty() {
    assert!(
        select(
            Vec::new(),
            &station(),
            &Cooc::default(),
            &StreamingConfig::default(),
            5
        )
        .is_empty()
    );
    let pool = vec![scored("v0", "a", 1.0)];
    assert!(
        select(
            pool,
            &station(),
            &Cooc::default(),
            &StreamingConfig::default(),
            0
        )
        .is_empty()
    );
}

#[test]
fn fewer_candidates_than_requested_returns_all() {
    fastrand::seed(3);
    let pool = vec![scored("v0", "a", 1.0), scored("v1", "b", 0.9)];
    let picks = select(
        pool,
        &station(),
        &Cooc::default(),
        &StreamingConfig::default(),
        5,
    );
    assert_eq!(picks.len(), 2);
}

#[test]
fn low_temperature_is_near_greedy() {
    // A peaked distribution at temp→0 returns the argmax deterministically.
    let scores = [0.1, 0.9, 0.2];
    for seed in 0..20 {
        fastrand::seed(seed);
        assert_eq!(softmax_sample(&scores, 1e-3), 1);
    }
}

#[test]
fn mmr_topk_is_deterministic_and_relevance_led() {
    // Distinct artists so diversity never penalizes; top-k must be the highest base scores,
    // in order, with no RNG dependence.
    let pool: Vec<Candidate> = (0..10)
        .map(|i| scored(&format!("v{i}"), &format!("a{i}"), 1.0 - i as f32 * 0.05))
        .collect();
    let first = mmr_topk(
        pool.clone(),
        &station(),
        &Cooc::default(),
        &StreamingConfig::default(),
        4,
    );
    let again = mmr_topk(
        pool,
        &station(),
        &Cooc::default(),
        &StreamingConfig::default(),
        4,
    );
    let ids: Vec<&str> = first.iter().map(|c| c.video_id()).collect();
    let ids2: Vec<&str> = again.iter().map(|c| c.video_id()).collect();
    assert_eq!(ids, ids2, "no softmax → identical every call");
    assert_eq!(
        ids,
        vec!["v0", "v1", "v2", "v3"],
        "leads with the strongest base scores"
    );
}

#[test]
fn mmr_topk_demotes_a_redundant_high_scorer() {
    // Two near-top tracks share an artist; MMR should not place both before a slightly-weaker
    // but diverse alternative.
    let pool = vec![
        scored("dup1", "same", 1.00),
        scored("dup2", "same", 0.98),
        scored("div", "other", 0.95),
    ];
    let picks = mmr_topk(
        pool,
        &station(),
        &Cooc::default(),
        &StreamingConfig::default(),
        2,
    );
    let ids: Vec<&str> = picks.iter().map(|c| c.video_id()).collect();
    assert_eq!(
        ids,
        vec!["dup1", "div"],
        "diverse track beats the redundant same-artist one"
    );
}

#[test]
fn mmr_topk_empty_or_zero_k_is_empty() {
    assert!(
        mmr_topk(
            Vec::new(),
            &station(),
            &Cooc::default(),
            &StreamingConfig::default(),
            4
        )
        .is_empty()
    );
    let pool = vec![scored("v0", "a", 1.0)];
    assert!(
        mmr_topk(
            pool,
            &station(),
            &Cooc::default(),
            &StreamingConfig::default(),
            0
        )
        .is_empty()
    );
}
