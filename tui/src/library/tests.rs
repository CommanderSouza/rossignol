
use super::*;
use std::time::{SystemTime, UNIX_EPOCH};

fn song(id: &str) -> Song {
    Song::remote(id, format!("t-{id}"), "a", "1:00")
}

fn radio(id: &str) -> Song {
    Song::from_source(
        crate::search_source::SearchSource::RadioBrowser,
        id,
        format!("radio-{id}"),
        "KR / MP3",
        "",
        crate::api::PlayableRef::RadioStream {
            url: format!("https://example.com/{id}.mp3"),
        },
    )
}

#[test]
fn toggle_favorite_adds_then_removes() {
    let mut lib = Library::default();
    assert!(!lib.is_favorite("x"));
    assert!(lib.toggle_favorite(&song("x"))); // now favorited
    assert!(lib.is_favorite("x"));
    assert_eq!(lib.favorites.len(), 1);
    assert!(!lib.toggle_favorite(&song("x"))); // removed
    assert!(!lib.is_favorite("x"));
    assert!(lib.favorites.is_empty());
}

#[test]
fn newest_favorite_is_first() {
    let mut lib = Library::default();
    lib.toggle_favorite(&song("a"));
    lib.toggle_favorite(&song("b"));
    assert_eq!(lib.favorites[0].video_id, "b");
    assert_eq!(lib.favorites[1].video_id, "a");
}

#[test]
fn history_dedups_and_moves_to_front() {
    let mut lib = Library::default();
    lib.record_play(&song("a"));
    lib.record_play(&song("b"));
    lib.record_play(&song("a")); // replay 'a' -> back to front, no dupe
    let ids: Vec<&str> = lib.history.iter().map(|s| s.video_id.as_str()).collect();
    assert_eq!(ids, vec!["a", "b"]);
}

#[test]
fn radio_play_and_favorite_stay_out_of_song_lists() {
    let mut lib = Library::default();
    let station = radio("station-a");

    lib.record_play(&station);
    assert!(lib.history.is_empty());
    assert_eq!(
        lib.radios.front().map(|s| s.video_id.as_str()),
        Some("rad:station-a")
    );

    assert!(lib.toggle_favorite(&station));
    assert!(lib.favorites.is_empty());
    assert!(lib.is_favorite("rad:station-a"));
    assert!(lib.is_radio_favorite("rad:station-a"));
    assert_eq!(lib.radio_favorites[0].video_id, "rad:station-a");

    assert!(!lib.toggle_favorite(&station));
    assert!(!lib.is_favorite("rad:station-a"));
    assert!(lib.favorites.is_empty());
    assert_eq!(lib.radios.len(), 1);
}

#[test]
fn remove_favorite_at_drops_the_indexed_track() {
    let mut lib = Library::default();
    lib.toggle_favorite(&song("a"));
    lib.toggle_favorite(&song("b")); // b is now first (newest-first)
    assert!(lib.remove_favorite_at(0)); // removes b
    let ids: Vec<&str> = lib.favorites.iter().map(|s| s.video_id.as_str()).collect();
    assert_eq!(ids, vec!["a"]);
    assert!(!lib.remove_favorite_at(5)); // out of range
    assert_eq!(lib.favorites.len(), 1);
}

#[test]
fn remove_history_at_drops_the_indexed_track() {
    let mut lib = Library::default();
    lib.record_play(&song("a"));
    lib.record_play(&song("b")); // history front-to-back: b, a
    assert!(lib.remove_history_at(1)); // removes a
    let ids: Vec<&str> = lib.history.iter().map(|s| s.video_id.as_str()).collect();
    assert_eq!(ids, vec!["b"]);
    assert!(!lib.remove_history_at(9)); // out of range
    assert_eq!(lib.history.len(), 1);
}

#[test]
fn history_is_capped() {
    let mut lib = Library::default();
    for i in 0..(HISTORY_MAX + 25) {
        lib.record_play(&song(&i.to_string()));
    }
    assert_eq!(lib.history.len(), HISTORY_MAX);
    // The most recent play is at the front.
    assert_eq!(
        lib.history.front().unwrap().video_id,
        (HISTORY_MAX + 24).to_string()
    );
}

#[test]
fn loaded_library_is_trimmed_to_caps() {
    let mut lib = Library {
        favorites: (0..(FAVORITES_MAX + 25))
            .map(|i| song(&format!("fav-{i}")))
            .collect(),
        history: (0..(HISTORY_MAX + 25))
            .map(|i| song(&format!("hist-{i}")))
            .collect(),
        ..Library::default()
    };
    lib.trim_to_caps();
    assert_eq!(lib.favorites.len(), FAVORITES_MAX);
    assert_eq!(lib.history.len(), HISTORY_MAX);
}

#[test]
fn trim_moves_legacy_radio_entries_out_of_song_lists() {
    let fav_radio = radio("fav-radio");
    let hist_radio = radio("hist-radio");
    let mut lib = Library {
        favorites: vec![fav_radio],
        history: VecDeque::from(vec![hist_radio]),
        ..Library::default()
    };

    lib.trim_to_caps();

    assert!(lib.favorites.is_empty());
    assert!(lib.history.is_empty());
    assert_eq!(
        lib.radio_favorites
            .iter()
            .map(|s| s.video_id.as_str())
            .collect::<Vec<_>>(),
        vec!["rad:fav-radio"]
    );
    assert_eq!(
        lib.radios
            .iter()
            .map(|s| s.video_id.as_str())
            .collect::<Vec<_>>(),
        vec!["rad:hist-radio"]
    );
}

#[test]
fn json_round_trips() {
    let mut lib = Library::default();
    lib.toggle_favorite(&song("fav"));
    lib.record_play(&song("hist"));
    let s = serde_json::to_string(&lib).unwrap();
    let back: Library = serde_json::from_str(&s).unwrap();
    assert!(back.is_favorite("fav"));
    assert_eq!(back.history.front().unwrap().video_id, "hist");
}

#[test]
fn missing_fields_default() {
    let back: Library = serde_json::from_str("{}").unwrap();
    assert!(back.favorites.is_empty());
    assert!(back.history.is_empty());
    assert!(back.radio_favorites.is_empty());
    assert!(back.radios.is_empty());
}

#[test]
fn scan_downloads_finds_supported_audio_files() {
    let dir = temp_dir();
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("b.MP3"), b"").unwrap();
    fs::write(dir.join("a.m4a"), b"").unwrap();
    fs::write(dir.join("note.txt"), b"").unwrap();
    fs::create_dir_all(dir.join("Artist").join("Album")).unwrap();
    fs::write(dir.join("Artist").join("cover.mp3"), b"").unwrap();
    fs::write(dir.join("Artist").join("Album").join("nested.flac"), b"").unwrap();
    fs::create_dir_all(dir.join("Artist").join("Album").join("extra")).unwrap();
    fs::write(
        dir.join("Artist")
            .join("Album")
            .join("extra")
            .join("too-deep.wav"),
        b"",
    )
    .unwrap();
    fs::create_dir_all(dir.join(".hidden")).unwrap();
    fs::write(dir.join(".hidden").join("secret.mp3"), b"").unwrap();

    let scan = scan_downloads(&dir);
    let titles: Vec<&str> = scan.songs.iter().map(|s| s.title.as_str()).collect();
    // Sorted by lowercased relative path: a, Artist/Album/nested, Artist/cover, b
    assert_eq!(titles, vec!["a", "nested", "cover", "b"]);
    assert!(!scan.truncated);
    assert_eq!(scan.limit, DOWNLOADS_MAX);
    assert!(scan.songs.iter().all(Song::is_local));
    assert!(scan.songs.iter().all(|s| s.video_id.starts_with("local:")));

    let _ = fs::remove_dir_all(dir);
}

#[test]
fn scan_downloads_ignores_missing_dirs() {
    let scan = scan_downloads(&temp_dir().join("missing"));
    assert!(scan.songs.is_empty());
    assert!(!scan.truncated);
    assert_eq!(scan.limit, DOWNLOADS_MAX);
}

#[test]
fn scan_downloads_reports_when_cap_hides_files() {
    let dir = temp_dir();
    fs::create_dir_all(&dir).unwrap();
    for i in 0..=DOWNLOADS_MAX {
        fs::write(dir.join(format!("track{i:04}.mp3")), b"").unwrap();
    }

    let scan = scan_downloads(&dir);

    assert!(scan.truncated);
    assert_eq!(scan.songs.len(), DOWNLOADS_MAX);
    assert_eq!(
        scan.songs.first().map(|s| s.title.as_str()),
        Some("track0000")
    );
    assert_eq!(
        scan.songs.last().map(|s| s.title.as_str()),
        Some("track0998")
    );

    let _ = fs::remove_dir_all(dir);
}

fn temp_dir() -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!(
        "rossignol-library-test-{}-{nanos}",
        std::process::id()
    ))
}
