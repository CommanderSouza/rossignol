
use super::*;
use crate::app::{App, Msg, ScrollSurface};
use std::time::{Duration, Instant};

fn advance_frames(app: &mut App, frames: u64) {
    for _ in 0..frames {
        app.update(Msg::AnimTick);
    }
}

fn line_text(line: &Line<'_>) -> String {
    line.spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect::<Vec<_>>()
        .join("")
}

fn line_cells(line: &Line<'_>) -> Vec<(char, Style)> {
    line.spans
        .iter()
        .flat_map(|span| {
            span.content
                .chars()
                .map(move |ch| (ch, line.style.patch(span.style)))
        })
        .collect()
}

/// Cell/style oracle for the allocation-heavy title implementation that first composed an
/// owned body/window and then walked its characters. Keeping this test-only reference makes
/// the optimized visitor prove the exact rendered contract without restoring its hot-path
/// allocations.
fn previous_title_cells(
    app: &App,
    title: &str,
    artist: &str,
    liked: bool,
    width: u16,
) -> Vec<(char, Style)> {
    let f = app.anim_frame();
    let mut cells = Vec::new();
    if liked {
        let t = wave(f, 28);
        let style = Style::default()
            .fg(lerp_color(
                theme::color(R::Error),
                theme::color(R::AccentAlt),
                t,
            ))
            .add_modifier(Modifier::BOLD);
        cells.extend([('♥', style), (' ', style)]);
    }

    let body = format!("{title}{TITLE_SEPARATOR}{artist}");

    let used = if liked { 2 } else { 0 };
    let avail = usize::from(width).saturating_sub(used);
    let window = if UnicodeWidthStr::width(body.as_str()) > avail && avail > 4 {
        let loop_s = format!("{body}{TITLE_LOOP_GAP}");
        let period = UnicodeWidthStr::width(loop_s.as_str()).max(1);
        let start = (f / 4) as usize % period;
        col_window(&format!("{loop_s}{loop_s}"), start, avail)
    } else {
        body
    };
    let base = theme::color(R::TextPrimary);
    let bright = theme::color(R::Accent);
    let span_len = window.chars().count() as f64 + 8.0;
    let head = (f as f64 / 2.0) % span_len;
    let mut col = 0.0f64;
    for ch in window.chars() {
        let d = (col - head).abs();
        let glow = (1.0 - d / 3.0).clamp(0.0, 1.0);
        let style = Style::default()
            .fg(lerp_color(base, bright, glow))
            .add_modifier(Modifier::BOLD);
        cells.push((ch, style));
        col += UnicodeWidthChar::width(ch).unwrap_or(1) as f64;
    }
    cells
}

/// Event-driven helpers are inert until their window is armed, and the style helpers are
/// identity outside their windows or without a background to work on.
#[test]
fn idle_helpers_are_a_no_op() {
    let mut app = App::new(100);
    app.status.text = "Saved: something".to_owned();
    let base = Style::default().fg(Color::Rgb(9, 8, 7));

    assert!(title_intro_line(&app, "Title", "Artist", false, 40).is_none());
    assert!(status_toast_line(&app, 40).is_none());
    assert!(
        queue_marker(&app).is_some(),
        "paused flag is false on a fresh app"
    );
    assert_eq!(
        selection_style(&app, base),
        base,
        "no background to breathe"
    );
    assert_eq!(active_tab_style(&app, TabPop::Nav, base), base);
    assert_eq!(smooth_seek_ratio(&app, 0.42), 0.42);
}

/// One-shots are inert until armed: the render helpers stay `None` while no fx window has
/// been triggered; arming a slot produces output for the window's duration.
#[test]
fn one_shots_require_an_armed_window() {
    let mut app = App::new(100);
    app.status.text = "hello".to_owned();
    // Nothing armed → nothing to draw.
    assert!(title_intro_line(&app, "T", "A", false, 40).is_none());
    assert!(status_toast_line(&app, 40).is_none());
    // Armed → the helpers produce output while the window runs.
    app.fx.track_intro = Some(0);
    app.fx.toast = Some(0);
    assert!(title_intro_line(&app, "T", "A", false, 40).is_some());
    assert!(status_toast_line(&app, 40).is_some());
}

#[test]
fn enabled_element_helpers_return_visible_values() {
    let mut app = App::new(100);
    advance_frames(&mut app, 18);

    let line = title_line(&app, "A Very Long Animated Title", "Artist", true, 14);
    let text = line_text(&line);
    assert!(text.contains('♥') || text.contains("Title") || text.contains("Artist"));

    assert!(!spinner_prefix(&app).is_empty());
    assert_eq!(eq_bars(&app).chars().count(), 5);

    let base = Style::default().fg(Color::Rgb(1, 2, 3));
    assert_ne!(border_style(&app, base).fg, base.fg);
    assert_ne!(controls_style(&app, base).fg, base.fg);
}

#[test]
fn title_window_visitor_matches_the_previous_composed_string_bytes() {
    for (title, artist) in [
        ("A Very Long Animated Title", "Artist"),
        ("긴 애니메이션 제목", "가수"),
        ("Cafe\u{301} Mix", "DJ Wide 界"),
    ] {
        let body = format!("{title}{TITLE_SEPARATOR}{artist}");
        let loop_s = format!("{body}{TITLE_LOOP_GAP}");
        let period = UnicodeWidthStr::width(loop_s.as_str()).max(1);
        for avail in [5usize, 9, 14, 23] {
            if UnicodeWidthStr::width(body.as_str()) <= avail {
                continue;
            }
            // `start = 1` deliberately lands inside the first double-width Korean glyph;
            // `start = 4` reaches the combining-mark case. These preserve the old
            // column-window edge semantics, not just ordinary ASCII boundaries.
            for start in [0usize, 1, 2, 3, 4, 5, period / 2, period - 1] {
                let expected = col_window(&format!("{loop_s}{loop_s}"), start, avail);
                let mut actual = String::new();
                for_each_title_window_char(title, artist, Some((start, avail)), |ch| {
                    actual.push(ch);
                });
                assert_eq!(
                    actual, expected,
                    "title={title:?} artist={artist:?} start={start} avail={avail}"
                );
            }
        }
    }
}

#[test]
fn title_line_matches_previous_cells_and_styles_across_frames() {
    let mut app = App::new(100);
    let mut advanced = 0;
    for target in [0u64, 1, 4, 17, 76, 240] {
        advance_frames(&mut app, target - advanced);
        advanced = target;
        for (title, artist) in [
            ("A Very Long Animated Title", "Artist"),
            ("긴 애니메이션 제목", "가수"),
            ("Cafe\u{301} Mix", "DJ Wide 界"),
            ("", ""),
        ] {
            for liked in [false, true] {
                for width in [3u16, 5, 14, 40, 100] {
                    let line = title_line(&app, title, artist, liked, width);
                    assert_eq!(line.alignment, Some(Alignment::Center));
                    assert_eq!(
                        line_cells(&line),
                        previous_title_cells(&app, title, artist, liked, width),
                        "title={title:?} artist={artist:?} frame={} width={width} liked={liked}",
                        app.anim_frame()
                    );
                }
            }
        }
    }
}

#[test]
fn title_line_keeps_static_owned_output() {
    let app = App::new(100);
    let line: Line<'static> = {
        let title = String::from("ephemeral title");
        let artist = String::from("ephemeral artist");
        title_line(&app, &title, &artist, false, 40)
    };
    assert_eq!(line_text(&line), "ephemeral title — ephemeral artist");
}

#[test]
fn eq_bars_match_the_previous_formula_without_utf8_growth() {
    let mut app = App::new(100);
    for _ in 0..80 {
        let blocks = &BLOCKS;
        let f = app.anim_frame();
        let expected: String = (0..EQ_BAR_COUNT as u64)
            .map(|i| {
                let t = wave(f + i * 7, 16 + i * 3) * 0.6 + wave(f * 2 + i * 5, 9 + i) * 0.4;
                let idx = (t * (blocks.len() - 1) as f64).round() as usize;
                blocks[idx.min(blocks.len() - 1)]
            })
            .collect();
        let actual = eq_bars(&app);
        assert_eq!(actual, expected);
        assert!(actual.capacity() >= actual.len() + EQ_SEPARATOR_MAX_BYTES);
        advance_frames(&mut app, 1);
    }
}

#[test]
fn selected_marquee_tracks_overflow_and_cursor_identity() {
    let mut app = App::new(100);
    let text = "A title that is much too wide for the visible row";

    assert_eq!(
        selected_marquee(&app, ScrollSurface::Library, 0, "short", 20),
        "short"
    );

    let first = selected_marquee(&app, ScrollSurface::Library, 0, text, 12);
    assert!(app.bridges.marquee_ran.get());
    assert_eq!(
        app.bridges.marquee_key.get(),
        Some((ScrollSurface::Library, 0))
    );

    advance_frames(&mut app, 60);
    let later = selected_marquee(&app, ScrollSurface::Library, 0, text, 12);
    assert_ne!(first, later);

    let reset = selected_marquee(&app, ScrollSurface::Search, 2, text, 12);
    assert_eq!(
        app.bridges.marquee_key.get(),
        Some((ScrollSurface::Search, 2))
    );
    assert!(reset.starts_with("A title"));
}

#[test]
fn one_shot_and_ui_helpers_produce_expected_output_when_armed() {
    let mut app = App::new(100);
    app.fx.track_intro = Some(0);
    app.fx.toast = Some(0);
    app.fx.switch = Some((0, crate::app::Mode::Search));
    app.fx.tabbar = Some(0);
    app.fx.lyric = Some(0);
    app.status.text = "Saved track".to_owned();
    advance_frames(&mut app, 3);

    assert!(line_text(&title_intro_line(&app, "Title", "Artist", true, 40).unwrap()).contains('♥'));
    assert!(line_text(&status_toast_line(&app, 40).unwrap()).contains("Sav"));
    assert_eq!(activity_dots(&app).len(), 3);
    assert!(!download_spinner(&app).is_empty());
    assert!(queue_marker(&app).is_some_and(|s| s.chars().count() == 2));
    assert!(line_text(&about_brand_line(&app, "rossignol", "1.2.3")).contains("1.2.3"));

    let base = Style::default()
        .fg(Color::Rgb(200, 200, 200))
        .bg(Color::Rgb(10, 10, 10));
    assert_ne!(active_tab_style(&app, TabPop::Nav, base).bg, base.bg);
    assert_ne!(active_tab_style(&app, TabPop::Inner, base).bg, base.bg);
    assert_ne!(lyrics_current_style(&app, base).fg, base.fg);
    advance_frames(&mut app, 40); // let the breathing bar leave its resting colour
    assert_ne!(selection_style(&app, base).bg, base.bg);
    assert_eq!(
        caret_span(&app, base, Color::Rgb(0, 0, 0)).content,
        "\u{2588}"
    );

    let period = app.anim_ms_frames(1100);
    let current = app.anim_frame();
    advance_frames(&mut app, period.saturating_sub(current));
    assert_eq!(caret_char(&app), '▏');
    let target = period + period * 4 / 5;
    let current = app.anim_frame();
    advance_frames(&mut app, target.saturating_sub(current));
    assert_eq!(caret_char(&app), ' ');
}

#[test]
fn smooth_seek_ratio_guards_paused_missing_and_nonfinite_state() {
    let mut app = App::new(100);
    assert_eq!(smooth_seek_ratio(&app, 0.25), 0.25);

    app.playback.paused = true;
    app.playback.time_pos = Some(10.0);
    app.playback.time_pos_at = Some(Instant::now() - Duration::from_secs(2));
    app.playback.duration = Some(100.0);
    assert_eq!(smooth_seek_ratio(&app, 0.25), 0.25);

    app.playback.paused = false;
    app.playback.time_pos = Some(f64::NAN);
    assert_eq!(smooth_seek_ratio(&app, 0.25), 0.25);
}
