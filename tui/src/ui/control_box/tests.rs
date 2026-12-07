
use super::status_glyphs::*;
use super::*;
use crate::api::Song;
use crate::queue::Repeat;

fn has_target(
    parts: &[(Option<MouseTarget>, Cow<'static, str>)],
    pred: impl Fn(&MouseTarget) -> bool,
) -> bool {
    parts.iter().any(|(t, _)| t.as_ref().is_some_and(&pred))
}

#[test]
fn status_line_always_offers_shuffle_repeat_and_eq() {
    let app = App::new(100);
    let parts = status_line_parts(&app, "    ", false, true);
    // Shuffle, repeat and the EQ menu are always present so the line never reflows.
    assert!(has_target(&parts, |t| matches!(
        t,
        MouseTarget::Player(Action::ToggleShuffle)
    )));
    assert!(has_target(&parts, |t| matches!(
        t,
        MouseTarget::Player(Action::CycleRepeat)
    )));
    assert!(has_target(&parts, |t| matches!(t, MouseTarget::EqMenu)));
    // Idle queue: no position label and no rating glyph (nothing is current).
    assert!(!has_target(&parts, |t| matches!(t, MouseTarget::QueuePos)));
    assert!(!has_target(&parts, |t| matches!(
        t,
        MouseTarget::Player(Action::CycleRating)
    )));
}

#[test]
fn toggle_glyphs_share_one_width() {
    // The status line is centered, so a width change in any always-present segment
    // shifts the whole line. Every state of shuffle / repeat / rating must therefore
    // measure the same.
    let w = UnicodeWidthStr::width;
    assert_eq!(w(shuffle_glyph(true)), w(shuffle_glyph(false)));
    assert_eq!(w(repeat_glyph(Repeat::All)), w(repeat_glyph(Repeat::One)));
    assert_eq!(w(repeat_glyph(Repeat::All)), w(repeat_glyph(Repeat::Off)));
    assert_eq!(w(rating_glyph(true, false)), w(rating_glyph(false, true)));
    assert_eq!(w(rating_glyph(true, false)), w(rating_glyph(false, false)));
}

#[test]
fn status_line_width_is_invariant_across_shuffle_and_repeat_states() {
    let mut app = App::new(100);
    app.queue.set(vec![Song::remote("a", "A", "x", "1:00")], 0);
    let mut widths = Vec::new();
    for shuffle in [false, true] {
        for repeat in [Repeat::Off, Repeat::All, Repeat::One] {
            app.queue.shuffle = shuffle;
            app.queue.repeat = repeat;
            let total: usize = status_line_parts(&app, "    ", false, true)
                .iter()
                .map(|(_, s)| UnicodeWidthStr::width(s.as_ref()))
                .sum();
            widths.push(total);
        }
    }
    assert!(
        widths.windows(2).all(|w| w[0] == w[1]),
        "line width changed across toggle states: {widths:?}"
    );
}

fn radio_song() -> Song {
    Song::from_source(
        crate::search_source::SearchSource::RadioBrowser,
        "groove",
        "Groove FM",
        "KR / MP3",
        "",
        crate::api::PlayableRef::RadioStream {
            url: "https://example.com/groove.mp3".to_owned(),
        },
    )
}

#[test]
fn radio_stream_swaps_shuffle_repeat_for_live_transport_controls() {
    let mut app = App::new(100);
    app.queue.set(vec![radio_song()], 0);
    let parts = status_line_parts(&app, "    ", false, true);
    // The same two actions stay clickable, but read as the live transport.
    let live = parts
        .iter()
        .find(|(t, _)| matches!(t, Some(MouseTarget::Player(Action::ToggleShuffle))))
        .expect("live-sync segment");
    assert!(live.1.starts_with("LIVE:"), "got {:?}", live.1);
    let sync = parts
        .iter()
        .find(|(t, _)| matches!(t, Some(MouseTarget::Player(Action::CycleRepeat))))
        .expect("re-sync segment");
    assert!(sync.1.starts_with("SYNC:"), "got {:?}", sync.1);
    assert!(
        !parts
            .iter()
            .any(|(_, s)| s.starts_with("x:") || s.starts_with("r:")),
        "music-mode shuffle/repeat labels must not appear on radio"
    );
    // The minimal responsive tier keeps both controls reachable.
    let parts = status_line_parts(&app, " ", true, true);
    assert!(has_target(&parts, |t| matches!(
        t,
        MouseTarget::Player(Action::ToggleShuffle)
    )));
    assert!(has_target(&parts, |t| matches!(
        t,
        MouseTarget::Player(Action::CycleRepeat)
    )));
}

#[test]
fn identify_segment_is_offered_on_any_radio_stream() {
    let mut app = App::new(100);
    app.queue.set(vec![radio_song()], 0);
    // Radio with DJAI down: still offered — it is ICY-metadata-backed now — and it
    // survives the minimal responsive tier because it's a control.
    for minimal in [false, true] {
        let parts = status_line_parts(&app, " ", minimal, true);
        assert!(has_target(&parts, |t| matches!(
            t,
            MouseTarget::Player(Action::IdentifyNowPlaying)
        )));
    }
    // DJAI up changes nothing on the radio path — still offered.
    app.ai.available = true;
    let parts = status_line_parts(&app, "    ", false, true);
    assert!(has_target(&parts, |t| matches!(
        t,
        MouseTarget::Player(Action::IdentifyNowPlaying)
    )));
    // Music mode never offers it, DJAI or not.
    let mut app = App::new(100);
    app.ai.available = true;
    app.queue.set(vec![Song::remote("a", "A", "x", "1:00")], 0);
    let parts = status_line_parts(&app, "    ", false, true);
    assert!(!has_target(&parts, |t| matches!(
        t,
        MouseTarget::Player(Action::IdentifyNowPlaying)
    )));
}

#[test]
fn live_transport_glyphs_share_one_width() {
    let w = UnicodeWidthStr::width;
    let widths: Vec<usize> = [Some(true), Some(false), None]
        .iter()
        .map(|s| w(live_sync_glyph(*s)))
        .collect();
    assert!(
        widths.windows(2).all(|p| p[0] == p[1]),
        "live-sync widths differ: {widths:?}"
    );
    // The stand-ins must occupy their slot's exact cells so swapping the labels
    // in radio mode is the only width change (LIVE:/SYNC: vs key labels).
    assert_eq!(w(live_sync_glyph(Some(true))), w(shuffle_glyph(true)));
    assert_eq!(w(resync_glyph()), w(repeat_glyph(Repeat::All)));
}

#[test]
fn status_line_width_is_invariant_across_radio_sync_states() {
    let mut app = App::new(100);
    app.queue.set(vec![radio_song()], 0);
    let mut widths = Vec::new();
    // Synced, behind, and unknown must all measure the same.
    for (pos, edge) in [
        (Some(100.0), Some(103.0)),
        (Some(100.0), Some(300.0)),
        (None, None),
    ] {
        app.playback.time_pos = pos;
        app.playback.cache_time = edge;
        app.playback.cache_time_at = edge.map(|_| std::time::Instant::now());
        let total: usize = status_line_parts(&app, "    ", false, true)
            .iter()
            .map(|(_, s)| UnicodeWidthStr::width(s.as_ref()))
            .sum();
        widths.push(total);
    }
    assert!(
        widths.windows(2).all(|w| w[0] == w[1]),
        "line width changed across sync states: {widths:?}"
    );
}

#[test]
fn status_line_shows_position_and_rating_once_a_track_is_current() {
    let mut app = App::new(100);
    app.queue.set(vec![Song::remote("a", "A", "x", "1:00")], 0);
    let parts = status_line_parts(&app, "    ", false, true);
    // The clickable N/M position label appears, reading "1/1".
    assert!(
        parts
            .iter()
            .any(|(t, s)| matches!(t, Some(MouseTarget::QueuePos)) && s == "1/1")
    );
    // A current track means the tri-state rating glyph is offered.
    assert!(has_target(&parts, |t| matches!(
        t,
        MouseTarget::Player(Action::CycleRating)
    )));
}

fn text_for<'a>(parts: &'a [StatusLinePart], target: &MouseTarget) -> &'a str {
    parts
        .iter()
        .find(|(candidate, _)| candidate.as_ref() == Some(target))
        .map(|(_, text)| text.as_ref())
        .unwrap_or_else(|| panic!("missing {target:?}"))
}

#[test]
fn status_line_uses_live_default_key_labels() {
    let mut app = App::new(100);
    app.queue.set(vec![Song::remote("a", "A", "x", "1:00")], 0);
    let parts = status_line_parts(&app, "    ", false, false);

    assert_eq!(text_for(&parts, &MouseTarget::QueuePos), "1/1");
    assert_eq!(
        text_for(&parts, &MouseTarget::Player(Action::CycleRating)),
        "🤔"
    );
    assert_eq!(
        text_for(&parts, &MouseTarget::Player(Action::ToggleShuffle)),
        "x:✗ "
    );
    assert_eq!(
        text_for(&parts, &MouseTarget::Player(Action::CycleRepeat)),
        "r:✗ "
    );
    assert_eq!(text_for(&parts, &MouseTarget::EqMenu), "EQ:Flat");
}

#[test]
fn compact_status_uses_remapped_and_unbound_key_labels() {
    let mut app = App::new(100);
    app.queue.set(vec![Song::remote("a", "A", "x", "1:00")], 0);
    app.keymap
        .rebind(
            KeyContext::Player,
            Action::ToggleShuffle,
            crate::keymap::parse_chord("f8").unwrap(),
        )
        .unwrap();
    app.keymap.unbind(KeyContext::Player, Action::CycleRepeat);

    let parts = status_line_parts(&app, "    ", false, false);
    assert_eq!(
        text_for(&parts, &MouseTarget::Player(Action::ToggleShuffle)),
        "F8:✗ "
    );
    assert_eq!(
        text_for(&parts, &MouseTarget::Player(Action::CycleRepeat)),
        "—:✗ "
    );
}
