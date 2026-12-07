
use std::path::PathBuf;

use super::*;
use crate::local::model::LocalTrack;

fn track(path: &str, title: &str, artist: &[&str]) -> LocalTrack {
    let mut track = LocalTrack::untagged(PathBuf::from(path), 100, 10);
    track.title = title.to_owned();
    track.artist = artist.iter().map(|s| (*s).to_owned()).collect();
    track.duration_ms = Some(60_000);
    track
}

#[test]
fn albums_group_by_album_title_and_album_artist() {
    let mut a = track("/m/a.flac", "A", &["Track Artist A"]);
    a.album = Some("Discovery".to_owned());
    a.album_artist = Some("Daft Punk".to_owned());
    a.year = Some(2001);
    let mut b = track("/m/b.flac", "B", &["Track Artist B"]);
    b.album = Some("Discovery".to_owned());
    b.album_artist = Some("Daft Punk".to_owned());
    b.year = Some(2001);
    let mut c = track("/m/c.flac", "C", &["Other"]);
    c.album = Some("Discovery".to_owned());
    c.album_artist = Some("Other".to_owned());

    let albums = albums_from_tracks(&[a, b, c]);

    assert_eq!(albums.len(), 2);
    assert_eq!(albums[0].album_artist, "Daft Punk");
    assert_eq!(albums[0].track_count, 2);
    assert_eq!(albums[0].duration_ms, Some(120_000));
    assert_eq!(albums[1].album_artist, "Other");
}

#[test]
fn albums_use_track_artist_when_album_artist_is_missing() {
    let mut a = track("/m/a.flac", "A", &["IU"]);
    a.album = Some("Palette".to_owned());
    let albums = albums_from_tracks(&[a]);

    assert_eq!(albums[0].album_artist, "IU");
}

#[test]
fn artists_prefer_album_artist_but_keep_track_ids() {
    let mut a = track("/m/a.flac", "A", &["Guest A"]);
    a.album = Some("Compilation".to_owned());
    a.album_artist = Some("Various Artists".to_owned());
    let mut b = track("/m/b.flac", "B", &["Guest B"]);
    b.album = Some("Compilation".to_owned());
    b.album_artist = Some("Various Artists".to_owned());
    let albums = albums_from_tracks(&[a.clone(), b.clone()]);

    let artists = artists_from_tracks(&[a, b], &albums);

    assert_eq!(artists.len(), 1);
    assert_eq!(artists[0].name, "Various Artists");
    assert_eq!(artists[0].track_ids.len(), 2);
    assert_eq!(artists[0].album_ids.len(), 1);
}

#[test]
fn filter_matches_case_insensitively_across_fields() {
    let mut track = track("/music/IU/Palette.flac", "Palette", &["IU"]);
    track.album = Some("Palette".to_owned());
    track.genre = vec!["K-Pop".to_owned()];

    assert!(track_matches_filter(&track, "palette"));
    assert!(track_matches_filter(&track, "iu"));
    assert!(track_matches_filter(&track, "k-pop"));
    assert!(track_matches_filter(&track, "music/iu"));
    assert!(!track_matches_filter(&track, "missing"));
}

#[test]
fn filter_uses_nfkc_width_normalization() {
    let track = track("/music/fullwidth.mp3", "ＡＢＣ ｶﾌｪ", &["Artist"]);

    assert!(track_matches_filter(&track, "abc カフェ"));
}

#[test]
fn filter_matches_cjk_metadata() {
    let track = track("/music/iu.mp3", "좋은 날", &["아이유"]);

    assert!(track_matches_filter(&track, "아이유"));
    assert!(track_matches_filter(&track, "좋은"));
}
