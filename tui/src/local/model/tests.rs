
use super::*;

#[test]
fn untagged_track_uses_filename_and_extension() {
    let track = LocalTrack::untagged(PathBuf::from("/music/Alpha.flac"), 1234, 77);

    assert_eq!(track.title, "Alpha");
    assert_eq!(track.format, Some(AudioFormat::Flac));
    assert_eq!(track.file_size, 1234);
    assert_eq!(track.modified_at, 77);
}

#[test]
fn to_song_preserves_local_path_and_metadata() {
    let mut track = LocalTrack::untagged(PathBuf::from("/music/Alpha.m4a"), 1234, 77);
    track.title = "Real Title".to_owned();
    track.artist = vec!["A".to_owned(), "B".to_owned()];
    track.album = Some("Album".to_owned());
    track.album_artist = Some("Album Artist".to_owned());
    track.disc_no = Some(1);
    track.track_no = Some(3);
    track.isrc = Some("ISRC123".to_owned());
    track.origin_key = Some("spotify:track:abc".to_owned());
    track.origin_url = Some("https://open.spotify.com/track/abc".to_owned());
    track.duration_ms = Some(185_000);
    track.linked_video_id = Some("abcdefghijk".to_owned());

    let song = track.to_song();

    assert_eq!(song.title, "Real Title");
    assert_eq!(song.artist, "A, B");
    assert_eq!(song.album.as_deref(), Some("Album"));
    assert_eq!(song.album_artist.as_deref(), Some("Album Artist"));
    assert_eq!(song.disc_number, Some(1));
    assert_eq!(song.track_number, Some(3));
    assert_eq!(song.isrc.as_deref(), Some("ISRC123"));
    assert_eq!(song.origin_key.as_deref(), Some("spotify:track:abc"));
    assert_eq!(
        song.origin_url.as_deref(),
        Some("https://open.spotify.com/track/abc")
    );
    assert_eq!(song.duration, "3:05");
    assert_eq!(song.duration_secs, Some(185));
    assert_eq!(
        song.local_path.as_deref(),
        Some(Path::new("/music/Alpha.m4a"))
    );
    assert_eq!(song.youtube_id(), Some("abcdefghijk"));
    assert_eq!(song.playback_target(), "/music/Alpha.m4a");
}

#[test]
fn to_song_falls_back_for_untagged_files() {
    let track = LocalTrack::untagged(PathBuf::from("/music/Untitled.mp3"), 10, 20);

    let song = track.to_song();

    assert_eq!(song.title, "Untitled");
    assert_eq!(song.artist, "Local file");
    assert_eq!(song.playback_target(), "/music/Untitled.mp3");
}

#[test]
fn path_fingerprint_is_stable_and_changes_with_mtime_or_size() {
    let a = FileFingerprint::path_mtime_size(Path::new("/music/a.flac"), 10, 20);
    let same = FileFingerprint::path_mtime_size(Path::new("/music/a.flac"), 10, 20);
    let changed_mtime = FileFingerprint::path_mtime_size(Path::new("/music/a.flac"), 11, 20);
    let changed_size = FileFingerprint::path_mtime_size(Path::new("/music/a.flac"), 10, 21);

    assert_eq!(a, same);
    assert_eq!(
        LocalTrackId::from_fingerprint(&a),
        LocalTrackId::from_fingerprint(&same)
    );
    assert_ne!(
        LocalTrackId::from_fingerprint(&a),
        LocalTrackId::from_fingerprint(&changed_mtime)
    );
    assert_ne!(
        LocalTrackId::from_fingerprint(&a),
        LocalTrackId::from_fingerprint(&changed_size)
    );
}

#[test]
fn duration_formats_hour_tracks() {
    assert_eq!(format_duration_ms(3_723_000), "1:02:03");
}
