
use super::*;

fn song(id: &str) -> Song {
    Song::remote(id, format!("t-{id}"), "a", "1:00")
}

#[test]
fn create_slugs_the_name() {
    let mut p = Playlists::default();
    let revision = p.revision();
    let id = p.create("Chill Vibes!").unwrap();
    assert_eq!(id, "chill-vibes");
    assert_eq!(p.list().len(), 1);
    assert_ne!(p.revision(), revision);
}

#[test]
fn create_disambiguates_colliding_slugs() {
    let mut p = Playlists::default();
    assert_eq!(p.create("Road Trip").unwrap(), "road-trip");
    assert_eq!(p.create("road  trip").unwrap(), "road-trip-2");
    assert_eq!(p.create("ROAD TRIP").unwrap(), "road-trip-3");
}

#[test]
fn create_rejects_blank_names() {
    let mut p = Playlists::default();
    assert!(p.create("   ").is_none());
    assert!(p.list().is_empty());
}

#[test]
fn find_matches_by_id_or_name() {
    let mut p = Playlists::default();
    let id = p.create("My Mix").unwrap();
    assert_eq!(p.find(&id).unwrap().name, "My Mix");
    assert_eq!(p.find("my mix").unwrap().id, id); // case-insensitive name
    assert!(p.find("nope").is_none());
}

#[test]
fn add_dedupes_and_reports_outcome() {
    let mut p = Playlists::default();
    p.create("Mix").unwrap();
    let before_add = p.revision();
    assert_eq!(p.add("Mix", song("a")), AddResult::Added);
    assert_ne!(p.revision(), before_add);
    let after_add = p.revision();
    assert_eq!(p.add("mix", song("a")), AddResult::Duplicate); // same id, by name
    assert_eq!(p.add("missing", song("b")), AddResult::NotFound);
    assert_eq!(p.revision(), after_add, "no-op mutations keep the revision");
    assert_eq!(p.find("mix").unwrap().songs.len(), 1);
}

#[test]
fn projected_replacement_inherits_or_bumps_the_live_revision_once() {
    let mut live = Playlists::default();
    let id = live.create("Mix").unwrap();
    live.add(&id, song("existing"));
    let live_revision = live.revision();

    let mut identical = live.clone();
    identical.revision = u64::MAX;
    assert!(!identical.inherit_revision_from(&live));
    assert_eq!(identical.revision(), live_revision);

    let mut changed = identical;
    changed.add(&id, song("remote"));
    changed.revision = u64::MAX;
    assert!(changed.inherit_revision_from(&live));
    assert_eq!(changed.revision(), live_revision.wrapping_add(1));
}

#[test]
fn add_respects_per_playlist_cap() {
    let mut p = Playlists::default();
    let id = p.create("Big").unwrap();
    for i in 0..SONGS_PER_PLAYLIST_MAX {
        assert_eq!(p.add(&id, song(&i.to_string())), AddResult::Added);
    }
    assert_eq!(p.add(&id, song("overflow")), AddResult::Full);
}

#[test]
fn playlist_count_is_capped() {
    let mut p = Playlists::default();
    for i in 0..PLAYLISTS_MAX {
        assert!(p.create(&format!("p{i}")).is_some());
    }
    assert!(p.create("one too many").is_none());
}

#[test]
fn delete_matches_by_id_or_name_and_reports_miss() {
    let mut p = Playlists::default();
    let id = p.create("Old Mix").unwrap();
    assert!(p.delete("nope").is_none());
    assert_eq!(p.delete("old mix").unwrap().id, id); // case-insensitive name
    assert!(p.list().is_empty());
    assert!(p.delete(&id).is_none()); // already gone
}

#[test]
fn remove_song_by_video_id() {
    let mut p = Playlists::default();
    let id = p.create("Mix").unwrap();
    p.add(&id, song("a"));
    p.add(&id, song("b"));
    let before_remove = p.revision();
    assert!(p.remove_song(&id, "a"));
    assert_ne!(p.revision(), before_remove);
    let after_remove = p.revision();
    assert!(!p.remove_song(&id, "a")); // already removed
    assert!(!p.remove_song("missing", "b")); // unknown playlist
    assert_eq!(p.revision(), after_remove);
    assert_eq!(p.find(&id).unwrap().songs.len(), 1);
    assert_eq!(p.find(&id).unwrap().songs[0].video_id, "b");
}

#[test]
fn json_round_trips() {
    let mut p = Playlists::default();
    let id = p.create("Faves").unwrap();
    p.add(&id, song("x"));
    let s = serde_json::to_string(&p).unwrap();
    let back: Playlists = serde_json::from_str(&s).unwrap();
    assert_eq!(back.find(&id).unwrap().songs[0].video_id, "x");
}

#[test]
fn missing_fields_default() {
    let back: Playlists = serde_json::from_str("{}").unwrap();
    assert!(back.list().is_empty());
}

#[test]
fn repair_loaded_truncates_playlist_and_song_caps() {
    let mut playlists = Playlists {
        playlists: (0..PLAYLISTS_MAX + 2)
            .map(|i| Playlist {
                id: format!("p{i}"),
                name: format!("P {i}"),
                songs: if i == 0 {
                    (0..SONGS_PER_PLAYLIST_MAX + 3)
                        .map(|n| song(&format!("s{n}")))
                        .collect()
                } else {
                    Vec::new()
                },
            })
            .collect(),
        revision: 0,
    };

    let report = playlists.repair_loaded();

    assert_eq!(playlists.list().len(), PLAYLISTS_MAX);
    assert_eq!(playlists.list()[0].songs.len(), SONGS_PER_PLAYLIST_MAX);
    assert_eq!(report.playlists_removed, 2);
    assert_eq!(report.songs_removed, 3);
    assert!(report.changed());
    assert!(report.truncated());
}

#[test]
fn repair_loaded_repairs_blank_names_and_duplicate_or_bad_ids() {
    let mut playlists = Playlists {
        playlists: vec![
            Playlist {
                id: "mix".to_owned(),
                name: "  Mix  ".to_owned(),
                songs: Vec::new(),
            },
            Playlist {
                id: "mix".to_owned(),
                name: "Second Mix".to_owned(),
                songs: Vec::new(),
            },
            Playlist {
                id: "../bad".to_owned(),
                name: "   ".to_owned(),
                songs: Vec::new(),
            },
        ],
        revision: 0,
    };

    let report = playlists.repair_loaded();

    assert_eq!(playlists.list()[0].name, "Mix");
    assert_eq!(playlists.list()[0].id, "mix");
    assert_eq!(playlists.list()[1].id, "second-mix");
    assert_eq!(playlists.list()[2].name, "Playlist");
    assert_eq!(playlists.list()[2].id, "playlist");
    assert_eq!(report.names_repaired, 2);
    assert_eq!(report.ids_repaired, 2);
}

#[test]
fn repair_loaded_sanitizes_deserialized_song_metadata() {
    let mut dirty = song("dirty");
    dirty.video_id = " dirty\u{202e}id ".to_owned();
    dirty.title = "  title\u{7}  ".to_owned();
    dirty.artist = " artist\u{200f} ".to_owned();
    dirty.duration = "  3:00\u{0}  ".to_owned();
    dirty.album = Some(" album\u{202d} ".to_owned());
    dirty.yt_video_id = Some(" yt\u{202e}id ".to_owned());
    let mut playlists = Playlists {
        playlists: vec![Playlist {
            id: "mix".to_owned(),
            name: "Mix".to_owned(),
            songs: vec![dirty],
        }],
        revision: 0,
    };

    let report = playlists.repair_loaded();
    let repaired = &playlists.list()[0].songs[0];

    assert_eq!(repaired.video_id, "dirtyid");
    assert_eq!(repaired.title, "title");
    assert_eq!(repaired.artist, "artist");
    assert_eq!(repaired.duration, "3:00");
    assert_eq!(repaired.album.as_deref(), Some("album"));
    assert_eq!(repaired.yt_video_id.as_deref(), Some("ytid"));
    assert_eq!(report.songs_sanitized, 1);
}

#[test]
fn repair_loaded_leaves_normal_playlist_unchanged() {
    let mut playlists = Playlists::default();
    let id = playlists.create("Faves").unwrap();
    playlists.add(&id, song("x"));
    let before = serde_json::to_string(&playlists).unwrap();

    let report = playlists.repair_loaded();

    assert_eq!(report, PlaylistRepairReport::default());
    assert_eq!(serde_json::to_string(&playlists).unwrap(), before);
}
