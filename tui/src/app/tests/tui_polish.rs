//! TUI polish regressions: the idle Player, the stopped status, and the shared track rows.

use super::*;

fn row_text(buffer: &ratatui::buffer::Buffer, needle: &str) -> Option<String> {
    (0..buffer.area.height)
        .map(|y| buffer_row(buffer, y))
        .find(|row| row.contains(needle))
}

fn click_target(app: &mut App, target: MouseTarget) -> Vec<Cmd> {
    let rect = app
        .hits
        .regions()
        .iter()
        .find(|region| region.target == target)
        .map(|region| region.rect)
        .unwrap_or_else(|| panic!("{target:?} not rendered"));
    app.update(Msg::MouseClick {
        col: rect.x,
        row: rect.y,
        multi: false,
    })
}

#[test]
fn idle_player_names_the_ways_in_and_they_are_clickable() {
    let mut app = App::new(100);
    let buffer = render_app_buffer(&app, 60, 24);
    for label in ["Search for music", "Open your library", "Ask DJAI"] {
        let compact: String = label.chars().filter(|c| !c.is_whitespace()).collect();
        assert!(
            (0..24).any(|y| buffer_row(&buffer, y)
                .chars()
                .filter(|c| !c.is_whitespace())
                .collect::<String>()
                .contains(&compact)),
            "{label} missing"
        );
    }
    // The status line agrees with the title: nothing is loaded, so nothing is playing.
    let stopped: String = "■ stopped".chars().filter(|c| !c.is_whitespace()).collect();
    assert!(
        (0..24).any(|y| buffer_row(&buffer, y)
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect::<String>()
            .contains(&stopped)),
        "{stopped} missing"
    );
    let _ = click_target(
        &mut app,
        MouseTarget::Player(crate::keymap::Action::OpenSearch),
    );
    assert_eq!(app.mode, Mode::Search);
}

#[test]
fn idle_card_gives_way_to_a_loaded_track_and_the_status_says_playing() {
    let app = app_playing(3, 0);
    let buffer = render_app_buffer(&app, 60, 24);
    assert!(!buffer_contains(&buffer, "Start listening"));
    assert!(buffer_contains(&buffer, "▸ playing"));
    assert!(!buffer_contains(&buffer, "stopped"));
}

#[test]
fn narrow_search_rows_keep_the_duration_and_mark_clipped_titles() {
    let mut app = app_with_search_results();
    app.search.results[1].duration = "12:34".to_owned();
    let buffer = render_app_buffer(&app, 40, 16);
    let row = row_text(&buffer, "Bad Guy").expect("second result row");
    assert!(row.contains("12:34"), "{row}");
    assert!(row.contains('…'), "{row}");
    // Keyboard selection still moves across the reformatted rows.
    app.update(Msg::Key(key(KeyCode::Down)));
    assert_eq!(app.search.selected, 1);
}

#[test]
fn queue_rows_show_each_track_duration() {
    let mut app = app_playing(4, 1);
    app.update(Msg::Key(key(KeyCode::Char('c'))));
    let buffer = render_app_buffer(&app, 60, 24);
    let row = row_text(&buffer, "t3 — a").expect("queue row");
    assert!(row.contains("0:10"), "{row}");
}

#[test]
fn a_clipped_cursor_row_marks_the_cut_then_crawls_to_its_end_keeping_the_duration() {
    let mut app = app_with_search_results();
    app.search.results[0].artist = "Billie Eilish and a very long featured artist list".to_owned();
    let first = render_app_buffer(&app, 40, 16);
    let row = row_text(&first, "Lovely").expect("cursor row");
    assert!(row.contains('…'), "held frame marks the cut: {row}");
    assert!(row.contains("0:10"), "{row}");
    // Step the animation clock through a whole crawl: every frame keeps the duration column,
    // and the end of the artist list comes into view at some point.
    let mut saw_end = false;
    for _ in 0..600 {
        app.anim.anim_frame += 1;
        let buffer = render_app_buffer(&app, 40, 16);
        let row = (0..16)
            .map(|y| buffer_row(&buffer, y))
            .find(|row| row.starts_with("│▶"))
            .expect("cursor row stays drawn");
        assert!(row.contains("0:10"), "{row}");
        saw_end |= row.contains("artist list");
    }
    assert!(saw_end, "the crawl never reached the end of the row");
}

#[test]
fn local_deck_states_the_empty_index_once() {
    let mut app = App::new(100);
    app.local_dedicated_mode = true;
    app.mode = Mode::Library;
    let buffer = render_app_buffer(&app, 100, 30);
    assert!(buffer_contains(&buffer, "No tracks indexed."));
    assert!(!buffer_contains(&buffer, "No local downloads indexed yet"));
}

#[test]
fn why_this_pick_meters_confidence() {
    let mut app = app_playing(1, 0);
    app.why_djai.upsert(
        "id0".to_owned(),
        crate::why_djai::WhyDjAiModel {
            slot: "Balanced".to_owned(),
            reasons: Vec::new(),
            confidence: serde_json::Number::from_f64(0.6),
        },
    );
    app.open_why_djai_at(0);
    let buffer = render_app_buffer(&app, 80, 24);
    assert!(buffer_contains(&buffer, "■■■■■■□□□□ 60%"));
}

#[test]
fn empty_search_says_what_to_type_until_results_arrive() {
    let mut app = App::new(100);
    app.mode = Mode::Search;
    let hint = "Type a song, artist, or album, then press Enter.";
    assert!(buffer_contains(&render_app_buffer(&app, 80, 24), hint));
    let app = app_with_search_results();
    assert!(!buffer_contains(&render_app_buffer(&app, 80, 24), hint));
}

#[test]
fn a_failed_search_says_how_to_retry_until_the_next_search() {
    let mut app = App::new(100);
    app.mode = Mode::Search;
    let request_id = app.search.request_id;
    app.update(Msg::Search(SearchMsg::Error {
        request_id,
        source: SearchSource::Youtube,
        error: "network unavailable".to_owned(),
    }));
    let retry = "The search failed. Press Enter to try again";
    assert!(buffer_contains(&render_app_buffer(&app, 80, 24), retry));
    // Results from a later search clear it.
    app.update(Msg::Search(SearchMsg::Results {
        request_id,
        query: "x".to_owned(),
        source: SearchSource::Youtube,
        timed_out: false,
        songs: vec![fsong("a", "Lovely", "Billie Eilish")],
    }));
    assert!(!app.search.failed);
    assert!(!buffer_contains(&render_app_buffer(&app, 80, 24), retry));
}

#[test]
fn clipped_local_deck_rows_end_in_an_ellipsis() {
    let tracks: Vec<_> = (0..3)
        .map(|i| {
            let mut track = crate::local::LocalTrack::untagged(
                PathBuf::from(format!("/tmp/rossignol-fixture/{i}.flac")),
                7,
                8,
            );
            track.title = format!("Fixture track {i} with a fairly long local title");
            track.artist = vec!["Fixture Artist".to_owned()];
            track
        })
        .collect();
    let mut app = super::local::app_with_local_deck_index(tracks);
    app.local_mode.ui.section = crate::app::LocalSection::Tracks;
    let buffer = render_app_buffer(&app, 60, 24);
    let row = row_text(&buffer, "Fixture track 2").expect("non-cursor row");
    assert!(row.contains('…'), "{row}");
}

/// The foreground of the first cell on `row` holding `symbol` at or after `from_x`.
fn cell_fg(
    buffer: &ratatui::buffer::Buffer,
    row: u16,
    symbol: &str,
    from_x: u16,
) -> Option<ratatui::style::Color> {
    (from_x..buffer.area.width)
        .filter_map(|x| buffer.cell((x, row)))
        .find(|cell| cell.symbol() == symbol)
        .map(|cell| cell.fg)
}

fn row_index(buffer: &ratatui::buffer::Buffer, needle: &str) -> u16 {
    (0..buffer.area.height)
        .find(|&y| buffer_row(buffer, y).contains(needle))
        .unwrap_or_else(|| panic!("{needle} not rendered"))
}

#[test]
fn highlighted_row_actions_use_the_selection_text_color() {
    // The selection bar breathes through RGB, so ANSI roles are compared as their RGB value.
    use ratatui::style::Color;
    assert_eq!(
        crate::theme::color(crate::theme::ThemeRole::SelectionFg),
        Color::Black
    );
    let selected = |fg| matches!(fg, Some(Color::Black | Color::Rgb(0, 0, 0)));

    let mut app = app_playing(4, 1);
    app.update(Msg::Key(key(KeyCode::Char('c'))));
    let buffer = render_app_buffer(&app, 100, 30);
    let y = row_index(&buffer, "t1 — a");
    assert!(selected(cell_fg(&buffer, y, "✗", 0)), "queue");

    let app = app_with_three_favorites();
    let buffer = render_app_buffer(&app, 100, 30);
    let y = row_index(&buffer, "F0 — A");
    assert!(selected(cell_fg(&buffer, y, "✗", 0)), "library");
}

#[test]
fn search_box_title_is_drawn_as_text_not_border() {
    let app = app_with_search_results();
    let buffer = render_app_buffer(&app, 100, 30);
    let y = row_index(&buffer, "Search · anonymous");
    let x = buffer_row(&buffer, y).find("Search · anonymous").unwrap();
    let x = buffer_row(&buffer, y)[..x].chars().count() as u16;
    assert_eq!(
        cell_fg(&buffer, y, "S", x),
        Some(crate::theme::color(crate::theme::ThemeRole::TextMuted))
    );
}

#[test]
fn listening_view_renders_selection_highlight_scrollbar_and_handles_mouse_wheel() {
    let mut app = App::new(100);
    let rows: Vec<crate::app::ListeningRow> = (0..18)
        .map(|i| {
            crate::app::ListeningRow::Bookmark(crate::listening::BookmarkRecord {
                bookmark_id: crate::listening::BookmarkId::new(format!("bm-{i}")).unwrap(),
                track: crate::personal_state::PortableTrack {
                    key: crate::personal_state::PortableTrackKey::Catalog {
                        provider: "youtube".to_owned(),
                        exact_catalog_id: format!("vid-{i}"),
                    },
                    title: format!("Track {i}"),
                    artist: "Artist".to_owned(),
                    album: None,
                    duration_secs: Some(180),
                    isrc: None,
                },
                position_ms: (i as u64) * 15_000,
                label: format!("Moment {i}"),
            })
        })
        .collect();
    app.overlays.listening = Some(crate::app::ListeningDialog {
        tab: crate::app::ListeningTab::Bookmarks,
        revision: 1,
        selected: 0,
        rows,
        ..Default::default()
    });

    let buffer = render_app_buffer(&app, 80, 20);
    // Frame 0 of the breathing bar is the role colour in RGB form (ANSI cyan).
    assert_eq!(
        crate::theme::color(crate::theme::ThemeRole::SelectionBg),
        ratatui::style::Color::Cyan
    );
    let sel_bg = ratatui::style::Color::Rgb(17, 168, 205);
    let has_selected_row = (0..buffer.area.height).any(|y| {
        buffer_row(&buffer, y).contains("Moment 0")
            && (0..buffer.area.width).any(|x| buffer.cell((x, y)).unwrap().bg == sel_bg)
    });
    assert!(
        has_selected_row,
        "selected Listening row should use SelectionBg"
    );
    let has_scrollbar = (0..buffer.area.height).any(|y| buffer_row(&buffer, y).contains('█'));
    assert!(
        has_scrollbar,
        "overflowing Listening list should render a scrollbar thumb"
    );

    let before = app.overlays.listening.as_ref().unwrap().scroll.offset();
    app.update(Msg::MouseScroll {
        up: false,
        col: 40,
        row: 10,
        ctrl: false,
    });
    let after = app.overlays.listening.as_ref().unwrap().scroll.offset();
    assert!(
        after > before,
        "mouse wheel down should scroll the Listening list ({before} -> {after})"
    );
}

#[test]
fn seekbar_scrub_preview_shows_delta_chapter_and_sponsorblock_spans() {
    let mut app = app_playing(2, 0);
    app.playback.duration = Some(300.0);
    app.playback.time_pos = Some(40.0);
    app.playback.time_pos_at = Some(Instant::now());
    app.playback.chapters = vec![
        crate::player::Chapter {
            title: "Intro".into(),
            start_secs: 0.0,
        },
        crate::player::Chapter {
            title: "Chorus".into(),
            start_secs: 90.0,
        },
    ];
    // Include a segment across the center of the seekbar to verify the centered label's
    // internal spaces are excluded from SponsorBlock overlays.
    app.install_sponsorblock_parity_state(&[(20.0, 90.0), (110.0, 190.0), (210.0, 280.0)]);

    let buffer = render_app_buffer(&app, 100, 26);
    let sb_rect = app.hits.seekbar_rect().expect("seekbar rect registered");
    let warning = crate::theme::color(crate::theme::ThemeRole::Warning);
    let has_sb_marker = (sb_rect.left()..sb_rect.right()).any(|x| {
        let cell = buffer.cell((x, sb_rect.y)).unwrap();
        cell.symbol() == "▒" && cell.fg == warning
    });
    assert!(
        has_sb_marker,
        "SponsorBlock segments should render warning-tinted markers on the seekbar"
    );
    let idle_row = buffer_row(&buffer, sb_rect.y);
    assert!(
        idle_row.contains("0:40 / 5:00"),
        "SponsorBlock overlay must not paint over spaces inside the seekbar label, got: {idle_row:?}"
    );

    // Click around 55% of the seekbar (~165s, inside "Chorus", delta ~+2:05).
    let click_col = sb_rect.x + sb_rect.width * 55 / 100;
    app.update(Msg::MouseClick {
        col: click_col,
        row: sb_rect.y,
        multi: false,
    });
    assert!(app.seekbar_preview_target().is_some());
    let scrub_buf = render_app_buffer(&app, 100, 26);
    let row = buffer_row(&scrub_buf, sb_rect.y);
    assert!(
        row.contains(" / 5:00 (+") && row.contains(" · Chorus"),
        "scrub preview should keep intact spaces with signed delta and destination chapter, got: {row:?}"
    );
}

#[test]
fn cjk_chapter_tag_truncates_by_display_width_not_char_count() {
    let mut app = app_playing(2, 0);
    app.playback.duration = Some(300.0);
    app.playback.time_pos = Some(10.0);
    app.playback.time_pos_at = Some(Instant::now());
    // 20 Hangul syllables = 20 chars (< 24) but 40 terminal cells (> 24).
    let long_ko = "가나다라마바사아자차카타파하가나다라마바";
    app.playback.chapters = vec![crate::player::Chapter {
        title: long_ko.into(),
        start_secs: 0.0,
    }];
    let buffer = render_app_buffer(&app, 140, 26);
    let compact_rows: Vec<String> = (0..buffer.area.height)
        .map(|y| {
            buffer_row(&buffer, y)
                .chars()
                .filter(|c| !c.is_whitespace())
                .collect()
        })
        .collect();
    let status_row = compact_rows
        .iter()
        .find(|row| row.contains("1/2") && row.contains("EQ:"))
        .unwrap_or_else(|| panic!("expected status row in buffer: {compact_rows:?}"));
    assert!(
        !status_row.contains(long_ko),
        "20-syllable Korean chapter (40 cells) must be truncated by display width, got: {status_row:?}"
    );
    assert!(
        status_row.contains("·가나다라마바사아자차카…"),
        "expected width-capped Korean chapter tag with ellipsis, got: {status_row:?}"
    );
}
