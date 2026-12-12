use super::*;

#[test]
fn playlist_tracks_play_replaces_the_queue() {
    let mut app = app_playing(2, 0);
    app.mode = Mode::Search;
    app.search.source = SearchSource::YoutubeMusic;
    app.search.kind = SearchKind::Playlists;
    app.search.focus = SearchFocus::Results;
    app.search.results = vec![Song::remote("ytpl:PLrainy", "Rainy Mix", "Curator", "")];
    let activated = app.update(Msg::Key(key(KeyCode::Enter)));
    let [
        Cmd::Search(SearchCmd::PlaylistTracks {
            playlist_id,
            title,
            intent,
        }),
    ] = activated.as_slice()
    else {
        panic!("activating a playlist result must fetch its tracks");
    };
    assert_eq!(playlist_id, "PLrainy");
    assert_eq!(*intent, crate::api::PlaylistIntent::Play);
    let before = serde_json::to_value(app.queue.snapshot()).unwrap();
    let before_rev = app.queue.rev();
    let rejected = app.update(Msg::Search(SearchMsg::PlaylistTracks {
        title: title.clone(),
        intent: *intent,
        songs: songs(3),
    }));
    assert_eq!(serde_json::to_value(app.queue.snapshot()).unwrap(), before);
    assert_eq!(app.queue.rev(), before_rev);
    assert!(!app.status.text.contains("Rainy Mix"));
    assert!(
        reject_player_transition(
            &mut app,
            rejected,
            crate::util::delivery::DeliveryError::Busy,
        )
        .is_empty()
    );
    assert_eq!(serde_json::to_value(app.queue.snapshot()).unwrap(), before);
    assert_eq!(app.queue.rev(), before_rev);
    assert!(!app.status.text.contains("Rainy Mix"));

    let mut cmds = app.update(Msg::Search(SearchMsg::PlaylistTracks {
        title: title.clone(),
        intent: *intent,
        songs: songs(3),
    }));
    admit_player_transition(&mut app, &mut cmds);
    assert_eq!(app.queue.len(), 3);
    assert_ne!(app.queue.rev(), before_rev);
    assert_eq!(current(&app), "id0");
    assert_loads_video(&cmds, "id0");
    assert!(app.status.text.contains("Rainy Mix"));
}

#[test]
fn playlist_tracks_import_creates_a_local_playlist() {
    let mut app = App::new(100);
    let cmds = app.update(Msg::Search(SearchMsg::PlaylistTracks {
        title: "Rainy Mix".to_owned(),
        intent: crate::api::PlaylistIntent::Import,
        songs: songs(3),
    }));
    let imported = app
        .playlists
        .playlists
        .iter()
        .find(|p| p.name == "Rainy Mix")
        .expect("imported playlist");
    assert_eq!(imported.songs.len(), 3);
    assert!(
        cmds.iter()
            .any(|c| matches!(c, Cmd::Persist(PersistCmd::Playlists)))
    );
}

#[test]
fn empty_playlist_fetch_reports_instead_of_wiping_the_queue() {
    let mut app = app_playing(2, 0);
    let cmds = app.update(Msg::Search(SearchMsg::PlaylistTracks {
        title: "Rainy Mix".to_owned(),
        intent: crate::api::PlaylistIntent::Play,
        songs: Vec::new(),
    }));
    assert!(cmds.is_empty());
    assert_eq!(app.queue.len(), 2, "queue survives an empty fetch");
    assert!(!app.status.text.is_empty());
}
