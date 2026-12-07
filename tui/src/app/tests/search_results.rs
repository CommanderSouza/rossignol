use super::*;

#[test]
fn stale_search_results_do_not_overwrite_a_newer_search() {
    let mut app = App::new(100);
    app.mode = Mode::Search;

    // Submit "a" (request_id → 1), then "abcdef" (request_id → 2) before "a" returns.
    app.search.input = "a".to_owned();
    let _ = app.submit_search_query();
    let first_id = app.search.request_id;
    app.search.input = "abcdef".to_owned();
    let _ = app.submit_search_query();
    let second_id = app.search.request_id;
    assert_ne!(first_id, second_id);

    // The newer search's results arrive first and populate the list.
    app.update(Msg::Search(SearchMsg::Results {
        request_id: second_id,
        query: "abcdef".to_owned(),
        source: SearchSource::Youtube,
        timed_out: false,
        songs: vec![Song::remote("newid", "New", "Artist", "3:00")],
    }));
    assert!(app.search.results.iter().any(|s| s.video_id == "newid"));

    // The older, slower search's results arrive AFTER — they must be dropped (the bug:
    // once the newer search cleared `searching`, the old guard let this through).
    app.update(Msg::Search(SearchMsg::Results {
        request_id: first_id,
        query: "a".to_owned(),
        source: SearchSource::Youtube,
        timed_out: false,
        songs: vec![Song::remote("oldid", "Old", "Artist", "3:00")],
    }));
    assert!(
        app.search.results.iter().all(|s| s.video_id != "oldid"),
        "stale results must not overwrite the newer search"
    );
    assert!(app.search.results.iter().any(|s| s.video_id == "newid"));
}

#[test]
fn results_then_enter_plays_and_returns_to_player() {
    let mut app = App::new(100);
    app.mode = Mode::Search;
    app.update(Msg::Search(SearchMsg::Results {
        request_id: app.search.request_id,
        query: "x".to_owned(),
        source: SearchSource::Youtube,
        timed_out: false,
        songs: vec![Song::remote("abc123", "Song", "Artist", "3:00")],
    }));
    assert_eq!(app.search.focus, SearchFocus::Results);
    let mut cmds = app.update(Msg::Key(key(KeyCode::Enter)));
    assert_loads_video(&cmds, "abc123");
    admit_player_transition(&mut app, &mut cmds);
    assert_eq!(app.mode, Mode::Player);
}

#[test]
fn enter_on_search_result_queues_only_the_selected_song() {
    let mut app = App::new(100);
    app.mode = Mode::Search;
    app.update(Msg::Search(SearchMsg::Results {
        request_id: app.search.request_id,
        query: "x".to_owned(),
        source: SearchSource::Youtube,
        timed_out: false,
        songs: vec![
            Song::remote("id0", "Zero", "A", "3:00"),
            Song::remote("id1", "One", "B", "3:00"),
            Song::remote("id2", "Two", "C", "3:00"),
        ],
    }));
    app.search.focus = SearchFocus::Results;
    app.search.selected = 1;
    app.search.anchor = 1;
    let mut cmds = app.update(Msg::Key(key(KeyCode::Enter)));
    assert_loads_video(&cmds, "id1");
    admit_player_transition(&mut app, &mut cmds);
    assert_eq!(app.mode, Mode::Player);
    // Only the picked track lands in the queue — not the whole result list. Nothing was
    // playing, so it starts immediately.
    assert_eq!(app.queue.len(), 1);
}

#[test]
fn enter_on_search_result_plays_now_keeping_the_queue() {
    // A 3-track queue is already playing track 0.
    let mut app = app_playing(3, 0);
    let before_len = app.queue.len();
    assert_eq!(app.prefetch.loaded_video_id.as_deref(), Some("id0"));

    // Go to search, pick a fresh result, hit Enter → play it right now.
    app.mode = Mode::Search;
    app.update(Msg::Search(SearchMsg::Results {
        request_id: app.search.request_id,
        query: "x".to_owned(),
        source: SearchSource::Youtube,
        timed_out: false,
        songs: vec![Song::remote("new9", "New", "Z", "3:00")],
    }));
    app.search.focus = SearchFocus::Results;
    app.search.selected = 0;
    let mut cmds = app.update(Msg::Key(key(KeyCode::Enter)));

    // The picked track starts playing immediately and we jump to the Player…
    assert_loads_video(&cmds, "new9");
    assert_eq!(app.mode, Mode::Search, "screen waits for load admission");
    assert_eq!(app.queue.len(), before_len);
    admit_player_transition(&mut app, &mut cmds);
    assert_eq!(app.mode, Mode::Player);
    assert_eq!(app.prefetch.loaded_video_id.as_deref(), Some("new9"));
    // …and the existing queue is preserved (grew by one, originals kept — not wiped).
    assert_eq!(app.queue.len(), before_len + 1);
    for kept in ["id0", "id1", "id2"] {
        assert!(app.queue.video_ids().any(|v| v == kept), "kept {kept}");
    }
}

#[test]
fn backslash_on_search_result_enqueues_without_interrupting() {
    // A 3-track queue is already playing track 0.
    let mut app = app_playing(3, 0);
    let before_len = app.queue.len();
    let playing = app.prefetch.loaded_video_id.clone();
    assert_eq!(playing.as_deref(), Some("id0"));

    // Go to search, pick a fresh result, press `\` → add to queue.
    app.mode = Mode::Search;
    app.update(Msg::Search(SearchMsg::Results {
        request_id: app.search.request_id,
        query: "x".to_owned(),
        source: SearchSource::Youtube,
        timed_out: false,
        songs: vec![Song::remote("new9", "New", "Z", "3:00")],
    }));
    app.search.focus = SearchFocus::Results;
    app.search.selected = 0;
    let cmds = app.update(Msg::Key(key(KeyCode::Char('\\'))));

    // The existing queue is preserved and grows by exactly one…
    assert_eq!(app.queue.len(), before_len + 1);
    assert!(app.queue.video_ids().any(|v| v == "new9"));
    // …the current track keeps playing uninterrupted (no reload, no jump to Player)…
    assert_eq!(app.prefetch.loaded_video_id, playing);
    assert_no_load(&cmds);
    assert_eq!(app.mode, Mode::Search);
    // …and it's confirmed as a positive (green) toast, not an error.
    assert_eq!(app.status.kind, StatusKind::Info);
}
