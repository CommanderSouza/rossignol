
use super::*;

fn song(id: &str, title: &str, artist: &str, dur: &str) -> Song {
    Song::remote(id, title, artist, dur)
}

#[test]
fn from_song_derives_keys_and_duration() {
    let c = Candidate::from_song(
        song("v1", "My Song (Live)", "The Band", "3:45"),
        CandidateSource::YtdlpStreaming,
        2,
    );
    assert_eq!(c.artist_key, "the band");
    assert_eq!(c.duration_secs, Some(225));
    assert_eq!(c.source_rank, 2);
    // The canonical key ignores the "(Live)" qualifier.
    assert_eq!(
        c.canonical_key,
        canonical::canonical_key("My Song", "The Band")
    );
}

#[test]
fn provenance_ranks_watch_playlist_over_text_search() {
    assert!(
        CandidateSource::WatchPlaylist.provenance_weight()
            > CandidateSource::YtdlpStreaming.provenance_weight()
    );
}

#[test]
fn duration_parsing_handles_minutes_and_hours() {
    assert_eq!(parse_duration_secs("0:30"), Some(30));
    assert_eq!(parse_duration_secs("3:45"), Some(225));
    assert_eq!(parse_duration_secs("1:02:03"), Some(3723));
    assert_eq!(parse_duration_secs(""), None);
    assert_eq!(parse_duration_secs("--:--"), None);
}
