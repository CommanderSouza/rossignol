
use super::*;

fn song(id: &str) -> Song {
    Song::remote(id, "Title", "Artist", "3:00")
}

#[test]
fn admit_skips_excluded_and_repeated_ids() {
    let mut pool = CandidatePool::new(["x".to_owned()], 10);
    let added = pool.admit(
        vec![song("x"), song("a"), song("a"), song("b")],
        CandidateSource::WatchPlaylist,
        10,
    );
    assert_eq!(added, 2);
    let ids: Vec<&str> = pool
        .candidates
        .iter()
        .map(|(song, _)| song.video_id.as_str())
        .collect();
    assert_eq!(ids, ["a", "b"]);
    assert_eq!(pool.remaining(), 8);
}

#[test]
fn admit_stops_at_want_then_at_budget() {
    let mut pool = CandidatePool::new([], 3);
    let songs = vec![song("a"), song("b"), song("c"), song("d")];
    assert_eq!(pool.admit(songs, CandidateSource::YtdlpStreaming, 2), 2);
    assert!(!pool.is_full());
    assert_eq!(
        pool.admit(
            vec![song("e"), song("f")],
            CandidateSource::YtdlpStreaming,
            5
        ),
        1
    );
    assert!(pool.is_full());
    assert_eq!(pool.remaining(), 0);
    assert_eq!(
        pool.admit(vec![song("g")], CandidateSource::YtdlpStreaming, 5),
        1
    );
    assert_eq!(pool.candidates.len(), 4);
}
