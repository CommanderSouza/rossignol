use super::*;

/// A search-results screen with one artist row selected.
fn app_with_artist_row() -> App {
    let mut app = App::new(100);
    app.mode = Mode::Search;
    app.search.focus = SearchFocus::Results;
    app.search.results = vec![Song::remote(
        "ytar:UCabc123",
        "Some Artist",
        "",
        "1M subscribers",
    )];
    app.search.selected = 0;
    app
}

fn artist_page() -> crate::api::ArtistPage {
    crate::api::ArtistPage {
        channel_id: "UCabc123".to_owned(),
        name: "Some Artist".to_owned(),
        subscribers: Some("1M subscribers".to_owned()),
        songs: vec![Song::remote("id0", "Top Song", "Some Artist", "1B plays")],
        albums: vec![Song::remote(
            "ytpl:MPREalbum1",
            "First Album",
            "Some Artist",
            "2021",
        )],
        songs_playlist_id: Some("VLPLartistsongs".to_owned()),
    }
}

#[test]
fn ytm_category_changes_route_queries_and_drop_stale_results() {
    let mut app = App::new(100);
    app.update(Msg::Key(key(KeyCode::Char('s')))); // Search screen, input focus
    app.update(Msg::Key(ctrl(KeyCode::Char('p'))));
    assert_eq!(app.search.kind, SearchKind::Songs);

    app.select_search_source(SearchSource::YoutubeMusic);
    for c in "iu".chars() {
        app.update(Msg::Key(key(KeyCode::Char(c))));
    }
    for expected in [
        SearchKind::Artists,
        SearchKind::Albums,
        SearchKind::Playlists,
        SearchKind::Songs,
    ] {
        let stale_request = app.search.request_id;
        app.update(Msg::Key(ctrl(KeyCode::Char('p'))));
        let cmds = app.update(Msg::Key(key(KeyCode::Enter)));
        assert!(matches!(
            cmds.as_slice(),
            [Cmd::Search(SearchCmd::Query {
                query,
                source: SearchSource::YoutubeMusic,
                kind,
                ..
            })] if query == "iu" && *kind == expected
        ));
        app.update(Msg::Search(SearchMsg::Results {
            request_id: stale_request,
            query: "iu".to_owned(),
            source: SearchSource::YoutubeMusic,
            songs: songs(1),
            timed_out: false,
        }));
        assert!(app.search.searching);
        assert!(app.search.results.is_empty());
    }
}

#[test]
fn enter_on_an_artist_row_fetches_the_page_to_open() {
    let mut app = app_with_artist_row();
    let cmds = app.update(Msg::Key(key(KeyCode::Enter)));
    assert!(cmds.iter().any(|c| matches!(
        c,
        Cmd::Search(SearchCmd::ArtistPage {
            channel_id,
            intent: crate::api::ArtistIntent::Open,
            ..
        })
            if channel_id == "UCabc123"
    )));
}

#[test]
fn artist_page_opens_the_detail_screen_and_esc_returns_to_search() {
    let mut app = app_with_artist_row();
    app.update(Msg::Search(SearchMsg::ArtistPage {
        page: artist_page(),
    }));
    assert_eq!(app.mode, Mode::Artist);
    assert!(app.search.artist.is_some());

    app.update(Msg::Key(key(KeyCode::Esc)));
    assert_eq!(app.mode, Mode::Search);
    assert!(app.search.artist.is_none());
    assert_eq!(
        app.search.results.len(),
        1,
        "search results survive the round-trip"
    );
}

#[test]
fn artist_screen_album_row_fetches_the_album_to_play() {
    let mut app = app_with_artist_row();
    app.update(Msg::Search(SearchMsg::ArtistPage {
        page: artist_page(),
    }));
    assert_eq!(
        app.search.artist.as_ref().map(|st| st.section),
        Some(ArtistSection::Songs)
    );
    // Tab hops to the albums section; Enter fetches the album through the playlist path.
    app.update(Msg::Key(key(KeyCode::Tab)));
    assert_eq!(
        app.search.artist.as_ref().map(|st| st.section),
        Some(ArtistSection::Albums)
    );
    let cmds = app.update(Msg::Key(key(KeyCode::Enter)));
    assert!(cmds.iter().any(|c| matches!(
        c,
        Cmd::Search(SearchCmd::PlaylistTracks {
            playlist_id,
            intent: crate::api::PlaylistIntent::Play,
            ..
        })
            if playlist_id == "MPREalbum1"
    )));
}
