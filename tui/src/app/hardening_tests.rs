use super::*;
use crossterm::event::{KeyEventKind, KeyEventState};

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent {
        code,
        modifiers: KeyModifiers::NONE,
        kind: KeyEventKind::Press,
        state: KeyEventState::NONE,
    }
}

fn load_url(cmds: &[Cmd]) -> Option<&str> {
    cmds.iter()
        .flat_map(Cmd::player_commands)
        .find_map(|command| match command {
            PlayerCmd::Load(url) => Some(url.as_str()),
            _ => None,
        })
}

#[test]
fn search_input_rejects_over_cap_and_forbidden_chars() {
    let mut app = App::new(100);
    app.update(Msg::Key(key(KeyCode::Char('s'))));
    app.search.input = "a".repeat(crate::util::query::MAX_SEARCH_QUERY_BYTES);

    app.update(Msg::Key(key(KeyCode::Char('b'))));
    assert_eq!(
        app.search.input.len(),
        crate::util::query::MAX_SEARCH_QUERY_BYTES
    );
    assert_eq!(app.status.kind, StatusKind::Error);
    assert!(app.status.text.contains("too long"));

    app.search.input.clear();
    app.update(Msg::Key(key(KeyCode::Char('\u{202e}'))));
    assert!(app.search.input.is_empty());
    assert!(app.status.text.contains("Unsupported character"));
}

#[test]
fn download_dir_error_updates_status_without_track_state() {
    let mut app = App::new(100);
    app.update(Msg::Download(DownloadMsg::DirError {
        error: "queue full".to_owned(),
    }));
    assert!(app.downloads.active.is_empty());
    assert!(app.status.text.contains("queue full"));
}

#[test]
fn load_song_skips_invalid_external_playback_url() {
    let mut app = App::new(100);
    let bad = Song::from_source(
        SearchSource::RadioBrowser,
        "bad",
        "Bad Radio",
        "",
        "",
        crate::api::PlayableRef::RadioStream {
            url: "file:///etc/passwd".to_owned(),
        },
    );
    app.queue
        .set(vec![bad, Song::remote("id1", "t-id1", "a", "1:00")], 0);
    let cmds = app.load_song(app.queue.current().cloned());
    let url = load_url(&cmds).expect("next playable track should load");
    assert!(!url.starts_with("file:"));
    assert!(url.contains("music.youtube.com/watch") && url.contains("id1"));
}
