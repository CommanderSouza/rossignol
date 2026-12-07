use super::*;
use crate::api::Song;
use crate::streaming::candidate::CandidateSource;

fn cand(id: &str, title: &str, artist: &str, base: f32) -> Candidate {
    let mut c = Candidate::from_song(
        Song::remote(id, title, artist, "3:00"),
        CandidateSource::YtdlpStreaming,
        0,
    );
    c.base_score = base;
    c
}

#[test]
fn every_candidate_appears_with_a_unique_cid() {
    let pool: Vec<Candidate> = (0..12)
        .map(|i| {
            cand(
                &format!("vid{i}"),
                &format!("Title {i}"),
                &format!("Artist {i}"),
                i as f32,
            )
        })
        .collect();
    let (block, map) = build_cands_block(&pool, "seed");

    assert_eq!(map.len(), pool.len());
    // cids are unique.
    let cids: HashSet<&str> = map.iter().map(|p| p.cid.as_str()).collect();
    assert_eq!(cids.len(), pool.len(), "cids must be unique");
    // Every cid appears in the block, and maps back to a real video id.
    for p in &map {
        assert!(block.contains(&format!("{}|", p.cid)));
        assert!(p.video_id.starts_with("vid"));
    }
    // cids are not the raw video ids (opacity) and not sequential c01/c02.
    assert!(!map.iter().any(|p| p.cid == p.video_id));
}

#[test]
fn evidence_line_has_scores_and_is_pipe_safe() {
    let mut c = cand("v1", "Song | With Pipe", "Artist", 0.5);
    c.features.cooc = 0.83;
    c.features.transition = 0.5;
    let (block, _) = build_cands_block(std::slice::from_ref(&c), "seed");
    assert!(block.contains("co=83"));
    assert!(block.contains("tr=50"));
    // The pipe inside the title was stripped so it can't break the protocol: the line must
    // have exactly the 12 fields' worth of delimiters (11 pipes), not one extra.
    let line = block.lines().nth(1).unwrap();
    assert_eq!(
        line.matches('|').count(),
        11,
        "title pipe must not leak as a delimiter"
    );
    assert!(
        !line.contains("t=Song |"),
        "raw pipe must be stripped from the title"
    );
}
