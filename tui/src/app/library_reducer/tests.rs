
use std::sync::Arc;

use super::*;

fn song(id: &str, title: &str) -> Song {
    Song::remote(id, title, "Artist", "3:00")
}

#[test]
fn favorite_index_tracks_toggle_revision_changes() {
    let mut app = App::new(50);
    app.library_mut().favorites = (0..33)
        .map(|index| song(&format!("old-{index}"), "Old"))
        .collect();
    assert!(app.favorite_lookup().is_favorite("old-0"));
    assert!(app.favorite_index.borrow().is_some());

    let added = song("added", "Added");
    assert!(app.library_mut().toggle_favorite(&added));

    let lookup = app.favorite_lookup();
    assert!(lookup.is_favorite("old-0"));
    assert!(lookup.is_favorite("added"));
}

#[test]
fn favorite_index_length_belt_invalidates_direct_fixture_replacement() {
    let mut app = App::new(50);
    app.library_mut().favorites = (0..33)
        .map(|index| song(&format!("old-{index}"), "Old"))
        .collect();
    assert!(app.favorite_lookup().is_favorite("old-0"));
    let revision = app.library.rev;

    app.library_mut().favorites = (0..34)
        .map(|index| song(&format!("new-{index}"), "New"))
        .collect();
    assert_eq!(app.library.rev, revision);

    let lookup = app.favorite_lookup();
    assert!(!lookup.is_favorite("old-0"));
    assert!(lookup.is_favorite("new-33"));
}

#[test]
fn library_row_text_reuses_stable_pre_truncation_value() {
    let mut app = App::new(50);
    app.library_ui.tab = LibraryTab::Favorites;
    app.library_mut()
        .favorites
        .push(song("cached", "Cached title"));
    assert_eq!(app.library_rows_len(), 1);
    let first = app.library_row_text_at(0, &app.library.favorites[0]);
    let second = app.library_row_text_at(0, &app.library.favorites[0]);

    assert_eq!(first.as_ref(), "Cached title — Artist");
    assert!(Arc::ptr_eq(&first, &second));
}

#[test]
fn playlist_filter_cache_tracks_add_and_remove_revisions() {
    let mut app = App::new(50);
    let playlist_id = app.playlists_mut().create("Cache").unwrap();
    assert!(matches!(
        app.playlists_mut()
            .add(&playlist_id, song("first", "Needle one")),
        crate::playlists::AddResult::Added
    ));
    app.library_ui.tab = LibraryTab::Playlists;
    app.library_ui.open_playlist = Some(playlist_id.clone());
    app.library_ui.filter_query = "needle".to_owned();

    assert_eq!(app.library_rows_len(), 1);
    assert!(app.playlist_rows_cache.borrow().is_some());
    {
        let playlist_song = &app.playlists.find(&playlist_id).unwrap().songs[0];
        let first = app.library_row_text_at(0, playlist_song);
        let second = app.library_row_text_at(0, playlist_song);
        assert!(Arc::ptr_eq(&first, &second));
    }
    assert!(matches!(
        app.playlists_mut()
            .add(&playlist_id, song("second", "Needle two")),
        crate::playlists::AddResult::Added
    ));
    assert_eq!(app.library_rows_len(), 2);

    assert!(app.playlists_mut().remove_song(&playlist_id, "first"));
    assert_eq!(app.library_rows_len(), 1);
    let rows = app.library_render_window(0, 1);
    assert_eq!(
        rows[0].as_ref().map(|song| song.video_id.as_str()),
        Some("second")
    );
}

#[test]
fn favorites_delete_neutralizes_rating_and_persists_one_personal_state_snapshot() {
    let song = Song::remote("favorite", "Favorite", "Artist", "3:00");
    let artist_key = crate::signals::normalize_artist(&song.artist);
    let mut app = App::new(50);
    crate::rating::set(
        Arc::make_mut(&mut app.library),
        Arc::make_mut(&mut app.signals),
        &song,
        crate::personal_state::Rating::Liked,
        1,
    );
    app.mode = Mode::Library;
    app.library_ui.tab = LibraryTab::Favorites;

    let commands = app.library_delete_rows(0, 0);

    assert_eq!(
        crate::rating::current(&app.library, &app.signals, &song.video_id),
        crate::personal_state::Rating::Neutral
    );
    assert_eq!(app.signals.artist_weight(&artist_key), 0.0);
    assert_eq!(
        commands
            .iter()
            .filter(|command| matches!(command, Cmd::Persist(PersistCmd::Library)))
            .count(),
        1
    );
    assert!(
        commands
            .iter()
            .all(|command| !matches!(command, Cmd::Persist(PersistCmd::Signals))),
        "the Library marker persists the whole personal-state snapshot atomically"
    );
}
