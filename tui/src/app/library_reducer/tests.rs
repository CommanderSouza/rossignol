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
