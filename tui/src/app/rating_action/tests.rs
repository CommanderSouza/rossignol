
use super::*;

#[test]
fn favorite_action_repairs_dislike_then_clears_to_neutral_at_the_library_level() {
    let song = Song::remote("server-song", "Song", "Artist", "3:00");
    let mut app = App::new(50);
    let mut direct_library = crate::library::Library::default();
    let mut direct_signals = crate::signals::Signals::default();

    crate::rating::set(
        Arc::make_mut(&mut app.library),
        Arc::make_mut(&mut app.signals),
        &song,
        Rating::Disliked,
        1,
    );
    crate::rating::set(
        &mut direct_library,
        &mut direct_signals,
        &song,
        Rating::Disliked,
        1,
    );

    assert_eq!(app.toggle_song_favorite_rating(&song).len(), 1);
    crate::rating::toggle_liked(&mut direct_library, &mut direct_signals, &song, 2);
    assert_eq!(
        crate::rating::current(&app.library, &app.signals, &song.video_id),
        Rating::Liked
    );
    assert_eq!(
        crate::rating::current(&direct_library, &direct_signals, &song.video_id),
        Rating::Liked
    );
    assert_eq!(
        app.signals
            .artist_weight(&crate::signals::normalize_artist(&song.artist)),
        direct_signals.artist_weight(&crate::signals::normalize_artist(&song.artist))
    );

    assert_eq!(app.toggle_song_favorite_rating(&song).len(), 1);
    crate::rating::toggle_liked(&mut direct_library, &mut direct_signals, &song, 3);
    assert_eq!(
        crate::rating::current(&app.library, &app.signals, &song.video_id),
        Rating::Neutral
    );
    assert_eq!(
        crate::rating::current(&direct_library, &direct_signals, &song.video_id),
        Rating::Neutral
    );
}
