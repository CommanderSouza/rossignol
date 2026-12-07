use super::*;

#[test]
fn identify_opens_from_icy_metadata_without_dj_ai_or_an_api_call() {
    // DJAI OFF: the card still opens and shows the stream's song, synchronously.
    let mut app = radio_with_title("Artist - Track");
    assert!(!app.ai.available);
    let cmds = app.update(Msg::Key(key(KeyCode::Char('i'))));
    assert!(
        cmds.is_empty(),
        "populated from ICY metadata — never an API call"
    );
    assert!(matches!(
        app.overlays.now_playing_overlay.as_ref().map(|o| &o.state),
        Some(NowPlayingOverlayState::Playing { artist, title })
            if artist.as_deref() == Some("Artist") && title == "Track"
    ));
    // The `i` key still toggles the card closed.
    let cmds = app.update(Msg::Key(key(KeyCode::Char('i'))));
    assert!(cmds.is_empty());
    assert!(app.overlays.now_playing_overlay.is_none());
}

#[test]
fn overlay_favorite_resolves_then_adds_to_music_favorites_once() {
    // Favoriting is AI-free: DJAI stays OFF here.
    let mut app = radio_card("Artist - Track");

    let cmds = app.update(Msg::Key(key(KeyCode::Char('f'))));
    let (seq, query) = resolve_track_cmd(&cmds).expect("one resolve");
    assert_eq!(query, "Artist Track");
    assert!(
        app.overlays
            .now_playing_overlay
            .as_ref()
            .is_some_and(|o| o.resolving)
    );

    // A second press while resolving is a no-op (debounced).
    let cmds = app.update(Msg::Key(key(KeyCode::Char('f'))));
    assert!(resolve_track_cmd(&cmds).is_none());

    let cmds = app.update(Msg::TrackResolved {
        seq,
        result: Ok(vec![
            Song::remote("vid1", "Track", "Artist", "3:00"),
            Song::remote("vid2", "Track (Live)", "Artist", "4:00"),
        ]),
    });
    assert!(
        cmds.iter()
            .any(|c| matches!(c, Cmd::Persist(PersistCmd::Library)))
    );
    assert!(
        app.library.is_favorite("vid1"),
        "best match lands in favorites"
    );
    assert!(
        app.library.favorites.iter().any(|s| s.video_id == "vid1"),
        "a Youtube-source track routes to the MUSIC favorites"
    );
    assert!(
        app.library
            .radio_favorites
            .iter()
            .all(|s| s.video_id != "vid1")
    );
    assert_eq!(app.status.kind, StatusKind::Info);
    assert!(app.status.text.contains("Track"));

    // Repeat press: the resolved song rides the overlay — no re-search, and the
    // toggle-precheck must NOT remove the favorite.
    let cmds = app.update(Msg::Key(key(KeyCode::Char('f'))));
    assert!(resolve_track_cmd(&cmds).is_none());
    assert!(app.library.is_favorite("vid1"));

    // Re-open the card for the same title: the cache carries the resolution too.
    app.update(Msg::Key(key(KeyCode::Char('i'))));
    app.update(Msg::Key(key(KeyCode::Char('i'))));
    let cmds = app.update(Msg::Key(key(KeyCode::Char('f'))));
    assert!(
        resolve_track_cmd(&cmds).is_none(),
        "cache-attached resolution reused"
    );
    assert!(app.library.is_favorite("vid1"));
}

#[test]
fn overlay_favorite_resolve_failures_keep_the_overlay_and_write_nothing() {
    let mut app = radio_card("Artist - Track");
    let cmds = app.update(Msg::Key(key(KeyCode::Char('f'))));
    let (seq, _) = resolve_track_cmd(&cmds).expect("resolve");

    // Empty result: an error toast, the overlay stays, nothing is written.
    let cmds = app.update(Msg::TrackResolved {
        seq,
        result: Ok(Vec::new()),
    });
    assert!(cmds.is_empty());
    assert!(app.overlays.now_playing_overlay.is_some());
    assert_eq!(app.status.kind, StatusKind::Error);
    assert!(app.library.favorites.is_empty());

    // Stale seq: dropped entirely.
    let cmds = app.update(Msg::Key(key(KeyCode::Char('f'))));
    let (seq2, _) = resolve_track_cmd(&cmds).expect("second resolve");
    app.update(Msg::TrackResolved {
        seq: seq2.wrapping_sub(1),
        result: Ok(vec![Song::remote("vid9", "Wrong", "X", "1:00")]),
    });
    assert!(
        app.library.favorites.is_empty(),
        "stale reply must not write"
    );
    assert!(
        app.overlays
            .now_playing_overlay
            .as_ref()
            .is_some_and(|o| o.resolving)
    );
}
