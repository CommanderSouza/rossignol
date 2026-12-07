
use super::*;
use std::fs;
use std::path::PathBuf;

fn downloaded(path: &str, yt_id: &str) -> Song {
    Song::remote(yt_id, "Title", "Real Artist", "3:00").with_local_path(PathBuf::from(path))
}

fn temp_dir(tag: &str) -> PathBuf {
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).unwrap();
    let suffix = bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
    std::env::temp_dir().join(format!(
        "rossignol-downloads-{tag}-{}-{suffix}",
        std::process::id()
    ))
}

fn overwrite_open(file: &mut File, bytes: &[u8]) -> io::Result<()> {
    file.set_len(0)?;
    std::io::Seek::seek(file, SeekFrom::Start(0))?;
    std::io::Write::write_all(file, bytes)
}

fn wav_bytes() -> Vec<u8> {
    let samples = vec![128_u8; 800];
    let mut bytes = Vec::with_capacity(44 + samples.len());
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36_u32 + samples.len() as u32).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16_u32.to_le_bytes());
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(&8_000_u32.to_le_bytes());
    bytes.extend_from_slice(&8_000_u32.to_le_bytes());
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(&8_u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&(samples.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&samples);
    bytes
}

#[test]
fn enrich_restores_id_and_artist_by_video_id() {
    let mut store = DownloadStore::default();
    let rich = downloaded("/tmp/Title [dQw4w9WgXcQ].m4a", "dQw4w9WgXcQ");
    store.record(&rich);

    // A bare scanned song with the SAME local video_id but no metadata.
    let scanned = Song::local_file(PathBuf::from("/tmp/plain.m4a"));
    let scanned = Song {
        video_id: rich.video_id.clone(),
        ..scanned
    };
    let out = store.enrich(vec![scanned]);
    assert_eq!(out[0].artist, "Real Artist");
    assert_eq!(out[0].youtube_id(), Some("dQw4w9WgXcQ"));
    assert!(out[0].share_url().is_some());
}

#[test]
fn enrich_keeps_scanned_local_path_over_stored() {
    // The manifest's stored raw path can go stale (file moved, dir re-symlinked) while the
    // canonical `video_id` still agrees. Enrich must take metadata from the manifest but keep
    // the scan's on-disk `local_path` so playback points at where the file actually is.
    let mut store = DownloadStore::default();
    let rich = downloaded("/tmp/stale/Title [dQw4w9WgXcQ].m4a", "dQw4w9WgXcQ");
    store.record(&rich);

    let scanned = Song::local_file(PathBuf::from("/tmp/fresh/plain.m4a"));
    let scanned = Song {
        video_id: rich.video_id.clone(),
        ..scanned
    };
    let out = store.enrich(vec![scanned]);
    assert_eq!(out[0].artist, "Real Artist");
    assert_eq!(out[0].youtube_id(), Some("dQw4w9WgXcQ"));
    assert_eq!(
        out[0].local_path,
        Some(PathBuf::from("/tmp/fresh/plain.m4a"))
    );
}

#[test]
fn enrich_keeps_unknown_scanned_songs() {
    let store = DownloadStore::default();
    let scanned = Song::local_file(PathBuf::from("/tmp/unknown.m4a"));
    let out = store.enrich(vec![scanned.clone()]);
    assert_eq!(out[0].video_id, scanned.video_id);
    assert_eq!(out[0].artist, "Local file");
}

#[test]
fn record_dedups_by_video_id_newest_first() {
    let mut store = DownloadStore::default();
    let a = downloaded("/tmp/a.m4a", "aaaaaaaaaaa");
    let b = downloaded("/tmp/b.m4a", "bbbbbbbbbbb");
    store.record(&a);
    store.record(&b);
    store.record(&a); // re-record a -> back to front, no dupe
    assert_eq!(store.tracks.len(), 2);
    assert_eq!(store.tracks[0].video_id, a.video_id);
}

#[test]
fn remove_paths_drops_matching_records() {
    let mut store = DownloadStore::default();
    let a = downloaded("/tmp/a.m4a", "aaaaaaaaaaa");
    store.record(&a);
    store.remove_paths(&[PathBuf::from("/tmp/a.m4a")]);
    assert!(store.tracks.is_empty());
}

#[test]
fn missing_manifest_artifact_does_not_suppress_a_replacement_download() {
    let dir = temp_dir("stale-dedupe");
    fs::create_dir_all(&dir).unwrap();
    let audio = dir.join("Track [aaaaaaaaaaa].m4a");
    fs::write(&audio, b"audio").unwrap();
    let mut store = DownloadStore::default();
    store.record(&downloaded(audio.to_str().unwrap(), "aaaaaaaaaaa"));

    assert!(store.contains_youtube_id("aaaaaaaaaaa"));
    fs::remove_file(&audio).unwrap();
    assert!(!store.contains_youtube_id("aaaaaaaaaaa"));
    assert_eq!(
        store.tracks().len(),
        1,
        "metadata stays available to enrich"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn replaced_symlink_ancestor_does_not_suppress_a_replacement_download() {
    use std::os::unix::fs::symlink;

    let dir = temp_dir("stale-dedupe-ancestor");
    let original_parent = dir.join("library");
    let moved_parent = dir.join("moved-library");
    fs::create_dir_all(&original_parent).unwrap();
    let audio = original_parent.join("Track [aaaaaaaaaaa].m4a");
    fs::write(&audio, b"audio").unwrap();
    let mut store = DownloadStore::default();
    store.record(&downloaded(audio.to_str().unwrap(), "aaaaaaaaaaa"));
    assert!(store.contains_youtube_id("aaaaaaaaaaa"));

    fs::rename(&original_parent, &moved_parent).unwrap();
    symlink(&moved_parent, &original_parent).unwrap();
    assert!(
        audio.is_file(),
        "the stale path still resolves through the link"
    );
    assert!(!store.contains_youtube_id("aaaaaaaaaaa"));
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn json_round_trips_and_missing_defaults_empty() {
    let mut store = DownloadStore::default();
    store.record(&downloaded("/tmp/a.m4a", "aaaaaaaaaaa"));
    let s = serde_json::to_string(&store).unwrap();
    let back: DownloadStore = serde_json::from_str(&s).unwrap();
    assert_eq!(back.tracks.len(), 1);
    let empty: DownloadStore = serde_json::from_str("{}").unwrap();
    assert!(empty.tracks.is_empty());
}

#[test]
fn sidecar_path_appends_to_audio_file_name() {
    assert_eq!(
        sidecar_path(&PathBuf::from("/tmp/Track.m4a")),
        PathBuf::from("/tmp/Track.m4a.rossignol.json")
    );
}

#[test]
fn sidecar_round_trips_download_metadata() {
    let dir = temp_dir("sidecar");
    fs::create_dir_all(&dir).unwrap();
    let audio = dir.join("Track [abc123def45].m4a");
    let mut song = Song::from_search(
        "abc123def45",
        "Track",
        "Artist A, Artist B",
        "3:03",
        Some("Album".to_owned()),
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

    write_sidecar(&song, &audio).unwrap();
    let sidecar = read_sidecar(&audio).unwrap().expect("sidecar exists");

    assert_eq!(sidecar.video_id, "abc123def45");
    assert_eq!(sidecar.linked_youtube_id(), Some("abc123def45"));
    assert_eq!(sidecar.title, "Track");
    assert_eq!(sidecar.artist, "Artist A, Artist B");
    assert_eq!(sidecar.album.as_deref(), Some("Album"));
    assert_eq!(sidecar.album_artist.as_deref(), Some("Album Artist"));
    assert_eq!(sidecar.disc_number, Some(1));
    assert_eq!(sidecar.track_number, Some(4));
    assert_eq!(sidecar.duration_secs, Some(183));
    assert_eq!(sidecar.isrc.as_deref(), Some("ISRC123"));
    assert_eq!(sidecar.origin_key.as_deref(), Some("spotify:track:abc"));
    assert_eq!(
        sidecar.origin_url.as_deref(),
        Some("https://open.spotify.com/track/abc")
    );

    let _ = fs::remove_dir_all(dir);
}

#[test]
fn tag_writer_populates_common_catalog_fields() {
    use lofty::tag::{Accessor, ItemKey, Tag, TagType};

    let mut song = Song::from_search(
        "abc123def45",
        "Track",
        "Artist A, Artist B",
        "3:03",
        Some("Album".to_owned()),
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
    let mut tag = Tag::new(TagType::Mp4Ilst);

    apply_song_tags(&mut tag, &song);

    assert_eq!(tag.title().as_deref(), Some("Track"));
    assert_eq!(tag.artist().as_deref(), Some("Artist A, Artist B"));
    assert_eq!(tag.album().as_deref(), Some("Album"));
    assert_eq!(tag.get_string(ItemKey::AlbumArtist), Some("Album Artist"));
    assert_eq!(tag.get_string(ItemKey::TrackNumber), Some("4"));
    assert_eq!(tag.get_string(ItemKey::DiscNumber), Some("1"));
    assert_eq!(tag.get_string(ItemKey::Isrc), Some("ISRC123"));
    assert_eq!(
        tag.get_string(ItemKey::Comment),
        Some(
            "YouTube: https://www.youtube.com/watch?v=abc123def45\nOrigin: https://open.spotify.com/track/abc"
        )
    );
}

#[test]
fn production_staged_tag_writer_replaces_only_after_valid_rewrite() {
    let dir = temp_dir("production-staged-tags");
    fs::create_dir_all(&dir).unwrap();
    let audio = dir.join("Track.wav");
    fs::write(&audio, wav_bytes()).unwrap();
    use std::os::unix::fs::PermissionsExt as _;
    fs::set_permissions(&audio, fs::Permissions::from_mode(0o640)).unwrap();
    let original = safe_fs::open_regular_no_symlink(&audio).unwrap();
    let original_object = safe_fs::file_object_id(&original).unwrap();
    drop(original);
    let song = Song::remote("abc123def45", "Staged Track", "Staged Artist", "0:00");

    write_audio_tags_staged(&song, &audio).unwrap();

    let published = safe_fs::open_regular_no_symlink(&audio).unwrap();
    assert_ne!(
        safe_fs::file_object_id(&published).unwrap(),
        original_object,
        "tagging must publish a distinct generation"
    );
    assert!(validate_tagged_audio_path(&song, &audio).unwrap());
    assert!(!staged_audio_backup_path(&audio).exists());
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    use std::os::unix::fs::MetadataExt as _;
    assert_eq!(fs::metadata(&audio).unwrap().mode() & 0o777, 0o640);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn staged_rewrite_enospc_preserves_original_and_cleans_stage() {
    let dir = temp_dir("staged-enospc");
    fs::create_dir_all(&dir).unwrap();
    let audio = dir.join("Track.audio");
    let original = b"original downloaded bytes remain intact";
    fs::write(&audio, original).unwrap();

    let error = staged_audio_rewrite_with(
        &audio,
        None,
        |stage, _| {
            overwrite_open(stage, b"partial")?;
            Err(io::Error::from_raw_os_error(libc::ENOSPC))
        },
        |_| Ok(false),
        None,
    )
    .expect_err("injected disk exhaustion must abort publication");

    assert_eq!(error.raw_os_error(), Some(libc::ENOSPC));
    assert_eq!(fs::read(&audio).unwrap(), original);
    assert!(!staged_audio_backup_path(&audio).exists());
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn staged_rewrite_never_overwrites_a_foreign_publish_race() {
    let dir = temp_dir("staged-race");
    fs::create_dir_all(&dir).unwrap();
    let audio = dir.join("Track.audio");
    let original = b"original downloaded bytes remain intact";
    fs::write(&audio, original).unwrap();
    let hook_audio = audio.clone();
    let hook = move |point, _stage: &Path| {
        if point == StagedAudioRewriteFaultPoint::BeforePublish {
            fs::remove_file(&hook_audio)?;
            fs::write(&hook_audio, b"foreign sentinel")?;
        }
        Ok(())
    };

    let error = staged_audio_rewrite_with(
        &audio,
        None,
        |stage, _| overwrite_open(stage, b"complete rewritten audio bytes"),
        |published| Ok(fs::read(published)? == b"complete rewritten audio bytes"),
        Some(&hook),
    )
    .expect_err("foreign path replacement must stop publication");

    assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(fs::read(&audio).unwrap(), b"foreign sentinel");
    assert_eq!(
        fs::read(staged_audio_backup_path(&audio)).unwrap(),
        original
    );
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn staged_rewrite_after_publish_fault_recovers_without_another_download() {
    let dir = temp_dir("staged-retry");
    fs::create_dir_all(&dir).unwrap();
    let audio = dir.join("Track.audio");
    fs::write(&audio, b"old valid audio bytes").unwrap();
    let hook = |point, _path: &Path| {
        if point == StagedAudioRewriteFaultPoint::AfterPublish {
            return Err(io::Error::other("crash after publish"));
        }
        Ok(())
    };
    let rewrite = |stage: &mut File, _path: &Path| {
        overwrite_open(stage, b"new valid audio bytes after tagging")
    };
    let validate =
        |published: &Path| Ok(fs::read(published)? == b"new valid audio bytes after tagging");

    staged_audio_rewrite_with(&audio, None, rewrite, validate, Some(&hook))
        .expect_err("post-publish crash must retain recovery state");
    assert_eq!(
        fs::read(&audio).unwrap(),
        b"new valid audio bytes after tagging"
    );
    assert!(staged_audio_backup_path(&audio).is_file());

    staged_audio_rewrite_with(&audio, None, rewrite, validate, None)
        .expect("retry should recognize published bytes and converge");
    assert_eq!(
        fs::read(&audio).unwrap(),
        b"new valid audio bytes after tagging"
    );
    assert!(!staged_audio_backup_path(&audio).exists());
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    let _ = fs::remove_dir_all(dir);
}
