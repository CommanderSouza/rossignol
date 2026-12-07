
use serde_json::json;

use super::*;

#[test]
fn parses_icy_artist_dash_title() {
    let meta = json!({ "icy-title": "Artist - Song" });
    let parsed = parse_stream_now_playing(&meta, &[]).expect("metadata parsed");

    assert_eq!(parsed.title.as_deref(), Some("Song"));
    assert_eq!(parsed.artist.as_deref(), Some("Artist"));
    assert_eq!(parsed.label(), "Song — Artist");
}

#[test]
fn unwraps_streamtitle_assignment() {
    let meta = json!({ "StreamTitle": "StreamTitle='The Artist - The Track';" });
    let parsed = parse_stream_now_playing(&meta, &[]).expect("metadata parsed");

    assert_eq!(parsed.label(), "The Track — The Artist");
}

#[test]
fn unwraps_streamtitle_from_icy_metadata_block() {
    let meta = json!({ "StreamTitle": "StreamTitle='The Artist - The Track';StreamUrl='';" });
    let parsed = parse_stream_now_playing(&meta, &[]).expect("metadata parsed");

    assert_eq!(parsed.label(), "The Track — The Artist");
}

#[test]
fn combines_separate_title_and_artist() {
    let meta = json!({ "title": "Track", "artist": "Artist" });
    let parsed = parse_stream_now_playing(&meta, &[]).expect("metadata parsed");

    assert_eq!(parsed.label(), "Track — Artist");
}

#[test]
fn splits_on_pipe_and_middot_separators() {
    let meta = json!({ "icy-title": "Artist | Song" });
    let parsed = parse_stream_now_playing(&meta, &[]).expect("metadata parsed");
    assert_eq!(parsed.artist.as_deref(), Some("Artist"));
    assert_eq!(parsed.title.as_deref(), Some("Song"));

    let meta = json!({ "icy-title": "Artist · Song" });
    let parsed = parse_stream_now_playing(&meta, &[]).expect("metadata parsed");
    assert_eq!(parsed.title.as_deref(), Some("Song"));
    assert_eq!(parsed.artist.as_deref(), Some("Artist"));
}

#[test]
fn rejects_station_names_and_empty_values() {
    let meta = json!({ "icy-title": "Groove Radio" });
    assert!(parse_stream_now_playing(&meta, &["Groove Radio"]).is_none());

    let meta = json!({ "icy-title": "unknown" });
    assert!(parse_stream_now_playing(&meta, &[]).is_none());
}

#[test]
fn sanitizes_long_control_and_bidi_metadata() {
    let meta = json!({
        "icy-title": format!("Artist\nName - {}{}", "x".repeat(700), '\u{202e}')
    });
    let parsed = parse_stream_now_playing(&meta, &[]).expect("metadata parsed");

    assert_eq!(parsed.artist.as_deref(), Some("Artist Name"));
    let title = parsed.title.as_deref().expect("title");
    assert!(title.chars().count() <= crate::api::MAX_TITLE_CHARS);
    assert!(!title.contains('\u{202e}'));
    assert!(!parsed.raw.contains('\n'));
}
