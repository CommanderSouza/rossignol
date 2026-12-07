
use super::*;

fn temp_dir() -> PathBuf {
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).unwrap();
    let suffix = bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
    std::env::temp_dir().join(format!(
        "rossignol-local-scan-test-{}-{suffix}",
        std::process::id()
    ))
}

#[test]
fn download_root_walks_two_directory_levels() {
    let dir = temp_dir();
    fs::create_dir_all(dir.join("Artist").join("Album").join("extra")).unwrap();
    fs::write(dir.join("a.mp3"), b"not audio").unwrap();
    fs::write(dir.join("Artist").join("b.flac"), b"not audio").unwrap();
    fs::write(dir.join("Artist").join("Album").join("c.m4a"), b"not audio").unwrap();
    fs::write(
        dir.join("Artist").join("Album").join("extra").join("d.wav"),
        b"not audio",
    )
    .unwrap();

    let result = scan_roots(
        &[LocalScanRoot::download(dir.clone())],
        &LocalIndex::default(),
    );

    let mut titles: Vec<_> = result
        .index
        .tracks()
        .iter()
        .map(|track| track.title.as_str())
        .collect();
    titles.sort_unstable();
    assert_eq!(titles, vec!["a", "b", "c"]);
    assert_eq!(result.summary.seen, 3);

    let _ = fs::remove_dir_all(dir);
}

#[test]
fn path_metadata_fallback_fills_empty_artist_and_album() {
    let dir = temp_dir();
    fs::create_dir_all(dir.join("Isegye Rockstar").join("Debut")).unwrap();
    fs::write(
        dir.join("Isegye Rockstar").join("Debut").join("song.mp3"),
        b"not audio",
    )
    .unwrap();
    fs::write(dir.join("Isegye Rockstar").join("cover.flac"), b"not audio").unwrap();

    let result = scan_roots(
        &[LocalScanRoot::download(dir.clone())],
        &LocalIndex::default(),
    );

    let album_track = result
        .index
        .tracks()
        .iter()
        .find(|t| t.title == "song")
        .expect("album track");
    assert_eq!(album_track.artist, vec!["Isegye Rockstar"]);
    assert_eq!(album_track.album.as_deref(), Some("Debut"));
    assert_eq!(album_track.album_artist.as_deref(), Some("Isegye Rockstar"));

    let cover = result
        .index
        .tracks()
        .iter()
        .find(|t| t.title == "cover")
        .expect("artist-level track");
    assert_eq!(cover.artist, vec!["Isegye Rockstar"]);
    assert!(cover.album.is_none());
    assert_eq!(cover.album_artist.as_deref(), Some("Isegye Rockstar"));

    let _ = fs::remove_dir_all(dir);
}

#[test]
fn path_metadata_fallback_does_not_override_sidecar() {
    let dir = temp_dir();
    fs::create_dir_all(dir.join("Folder Artist").join("Folder Album")).unwrap();
    let audio = dir
        .join("Folder Artist")
        .join("Folder Album")
        .join("Sidecar Track [abc123def45].m4a");
    fs::write(&audio, b"not audio").unwrap();
    let mut song = crate::api::Song::from_search(
        "abc123def45",
        "Canonical Title",
        "Tag Artist",
        "3:03",
        Some("Tag Album".to_owned()),
    );
    song = song.with_catalog_metadata(
        Some("Tag Album Artist".to_owned()),
        None,
        None,
        None,
        None,
        None,
    );
    crate::downloads::write_sidecar(&song, &audio).unwrap();

    let result = scan_roots(
        &[LocalScanRoot::download(dir.clone())],
        &LocalIndex::default(),
    );

    assert_eq!(result.index.tracks().len(), 1);
    let track = &result.index.tracks()[0];
    assert_eq!(track.artist, vec!["Tag Artist"]);
    assert_eq!(track.album.as_deref(), Some("Tag Album"));
    assert_eq!(track.album_artist.as_deref(), Some("Tag Album Artist"));

    let _ = fs::remove_dir_all(dir);
}

#[test]
fn reused_tracks_apply_path_metadata_fallback() {
    let dir = temp_dir();
    let album_dir = dir.join("Folder Artist").join("Folder Album");
    fs::create_dir_all(&album_dir).unwrap();
    fs::write(album_dir.join("song.mp3"), b"not audio").unwrap();

    let first = scan_roots(
        &[LocalScanRoot::download(dir.clone())],
        &LocalIndex::default(),
    );
    let mut legacy_track = first.index.tracks()[0].clone();
    legacy_track.artist.clear();
    legacy_track.album = None;
    legacy_track.album_artist = None;
    let mut previous = LocalIndex::default();
    previous.set_tracks(vec![legacy_track]);

    let second = scan_roots(&[LocalScanRoot::download(dir.clone())], &previous);

    assert_eq!(second.summary.reused, 1);
    let track = &second.index.tracks()[0];
    assert_eq!(track.artist, vec!["Folder Artist"]);
    assert_eq!(track.album.as_deref(), Some("Folder Album"));
    assert_eq!(track.album_artist.as_deref(), Some("Folder Artist"));

    let _ = fs::remove_dir_all(dir);
}

#[test]
fn scanner_applies_download_sidecar_metadata() {
    let dir = temp_dir();
    fs::create_dir_all(&dir).unwrap();
    let audio = dir.join("Sidecar Track [abc123def45].m4a");
    fs::write(&audio, b"not audio").unwrap();
    let mut song = crate::api::Song::from_search(
        "abc123def45",
        "Canonical Title",
        "Artist A, Artist B",
        "3:03",
        Some("Canonical Album".to_owned()),
    );
    song.duration_secs = Some(183);
    song = song.with_catalog_metadata(
        Some("Album Artist".to_owned()),
        Some(1),
        Some(4),
        Some("ISRC123".to_owned()),
        Some("spotify:track:abc".to_owned()),
        Some("https://open.spotify.com/track/abc".to_owned()),
    );
    song.artists = vec!["Artist A".to_owned(), "Artist B".to_owned()];
    song.album_artists = vec!["Album Artist".to_owned()];
    song.album_release_date = Some("2026-07-08".to_owned());
    song.album_release_date_precision = Some("day".to_owned());
    crate::downloads::write_sidecar(&song, &audio).unwrap();

    let result = scan_roots(
        &[LocalScanRoot::download(dir.clone())],
        &LocalIndex::default(),
    );

    assert_eq!(result.index.tracks().len(), 1);
    let track = &result.index.tracks()[0];
    assert_eq!(track.title, "Canonical Title");
    assert_eq!(track.artist, vec!["Artist A", "Artist B"]);
    assert_eq!(track.album.as_deref(), Some("Canonical Album"));
    assert_eq!(track.album_artist.as_deref(), Some("Album Artist"));
    assert_eq!(track.year, Some(2026));
    assert_eq!(track.disc_no, Some(1));
    assert_eq!(track.track_no, Some(4));
    assert_eq!(track.duration_ms, Some(183_000));
    assert_eq!(track.isrc.as_deref(), Some("ISRC123"));
    assert_eq!(track.linked_video_id.as_deref(), Some("abc123def45"));
    assert_eq!(track.origin_key.as_deref(), Some("spotify:track:abc"));
    assert_eq!(
        track.origin_url.as_deref(),
        Some("https://open.spotify.com/track/abc")
    );

    let _ = fs::remove_dir_all(dir);
}

#[test]
fn recursive_root_walks_nested_audio() {
    let dir = temp_dir();
    fs::create_dir_all(dir.join("nested")).unwrap();
    fs::write(dir.join("a.mp3"), b"not audio").unwrap();
    fs::write(dir.join("nested").join("b.flac"), b"not audio").unwrap();

    let result = scan_roots(
        &[LocalScanRoot::recursive(dir.clone())],
        &LocalIndex::default(),
    );

    let titles: Vec<_> = result
        .index
        .tracks()
        .iter()
        .map(|track| track.title.as_str())
        .collect();
    assert_eq!(titles, vec!["a", "b"]);
    assert_eq!(result.summary.seen, 2);

    let _ = fs::remove_dir_all(dir);
}

#[test]
fn scanner_reports_progress_while_walking_files() {
    let dir = temp_dir();
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("a.mp3"), b"not audio").unwrap();
    fs::write(dir.join("b.flac"), b"not audio").unwrap();
    let mut progress = Vec::new();

    let result = scan_roots_with_progress(
        &[LocalScanRoot::download(dir.clone())],
        &LocalIndex::default(),
        |update| progress.push(update),
    );

    assert_eq!(result.summary.seen, 2);
    assert!(
        progress
            .iter()
            .any(|update| update.seen == 1 && update.indexed == 1),
        "missing first-file progress in {progress:?}"
    );
    assert!(
        progress
            .iter()
            .any(|update| update.seen == 2 && update.indexed == 2),
        "missing second-file progress in {progress:?}"
    );
    assert!(progress.iter().any(|update| {
        update
            .current
            .as_ref()
            .is_some_and(|path| path.ends_with("a.mp3"))
    }));

    let _ = fs::remove_dir_all(dir);
}

#[test]
fn scanner_skips_hidden_and_unsupported_files() {
    let dir = temp_dir();
    fs::create_dir_all(dir.join(".hidden")).unwrap();
    fs::write(dir.join(".hidden").join("a.mp3"), b"not audio").unwrap();
    fs::write(dir.join("note.txt"), b"not audio").unwrap();
    fs::write(dir.join("song.wav"), b"not audio").unwrap();

    let result = scan_roots(
        &[LocalScanRoot::recursive(dir.clone())],
        &LocalIndex::default(),
    );

    assert_eq!(result.index.tracks().len(), 1);
    assert!(result.summary.skipped >= 2);

    let _ = fs::remove_dir_all(dir);
}

#[test]
fn scanner_reuses_unchanged_tracks() {
    let dir = temp_dir();
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("a.mp3"), b"not audio").unwrap();

    let first = scan_roots(
        &[LocalScanRoot::download(dir.clone())],
        &LocalIndex::default(),
    );
    let second = scan_roots(&[LocalScanRoot::download(dir.clone())], &first.index);

    assert_eq!(second.summary.reused, 1);
    assert_eq!(second.summary.added, 0);
    assert_eq!(second.index.tracks()[0].id, first.index.tracks()[0].id);

    let _ = fs::remove_dir_all(dir);
}

#[test]
fn scanner_reports_missing_files_as_removed() {
    let dir = temp_dir();
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.mp3");
    fs::write(&file, b"not audio").unwrap();
    let first = scan_roots(
        &[LocalScanRoot::download(dir.clone())],
        &LocalIndex::default(),
    );
    fs::remove_file(file).unwrap();

    let second = scan_roots(&[LocalScanRoot::download(dir.clone())], &first.index);

    assert_eq!(second.summary.removed, 1);
    assert!(second.index.tracks().is_empty());

    let _ = fs::remove_dir_all(dir);
}

#[test]
fn scanner_does_not_follow_symlinked_audio_files() {
    let dir = temp_dir();
    fs::create_dir_all(&dir).unwrap();
    let target = dir.join("target.mp3");
    let link = dir.join("linked.mp3");
    fs::write(&target, b"not audio").unwrap();
    std::os::unix::fs::symlink(&target, &link).unwrap();

    let result = scan_roots(
        &[LocalScanRoot::download(dir.clone())],
        &LocalIndex::default(),
    );

    assert_eq!(result.index.tracks().len(), 1);
    assert_eq!(result.index.tracks()[0].title, "target");

    let _ = fs::remove_dir_all(dir);
}
