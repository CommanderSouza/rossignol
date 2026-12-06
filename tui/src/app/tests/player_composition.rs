use super::*;

use ratatui::layout::{Constraint, Layout, Rect};
use ratatui_image::picker::ProtocolType;

fn bottom_player_with_art() -> App {
    let mut app = app_playing(2, 0);
    make_test_art_active(&mut app, ProtocolType::Halfblocks);
    app.playback.time_pos = Some(0.0);
    app.playback.time_pos_at = None;
    app
}

fn disjoint(a: Rect, b: Rect) -> bool {
    a.intersection(b).is_empty()
}

#[test]
fn final_art_rects_follow_requested_frame_geometry_and_shrink_in_tiny_space() {
    let app = bottom_player_with_art();
    let cases = [
        ((160, 50), Rect::new(59, 12, 42, 21)),
        ((100, 30), Rect::new(29, 2, 42, 21)),
        ((80, 24), Rect::new(25, 2, 30, 15)),
        ((60, 18), Rect::new(21, 2, 18, 9)),
        ((32, 14), Rect::new(11, 2, 10, 5)),
    ];

    for ((width, height), expected_art) in cases {
        let _ = render_app_buffer(&app, width, height);
        assert_eq!(
            app.art.rect.get(),
            Some(expected_art),
            "unexpected final art rect at {width}x{height}"
        );
    }
}

#[test]
fn docked_player_art_uses_the_large_frame_preferred_size() {
    let mut app = app_playing(2, 0);
    make_test_art_active(&mut app, ProtocolType::Halfblocks);
    let _ = render_app_buffer(&app, 160, 50);
    assert_eq!(app.art.rect.get(), Some(Rect::new(59, 12, 42, 21)));
}

#[test]
fn art_never_overlaps_controls_or_footer() {
    let app = bottom_player_with_art();

    for (width, height) in [(160, 50), (100, 30), (80, 24), (60, 18)] {
        let _ = render_app_buffer(&app, width, height);
        let art = app.art.rect.get().expect("art fits this full-tier frame");
        for target in [
            MouseTarget::Player(Action::TogglePause),
            MouseTarget::VolumeArea,
            MouseTarget::Global(Action::ToggleHelp),
            MouseTarget::MouseHelp,
        ] {
            let foreground = app
                .hits
                .rect_of_target(target.clone())
                .unwrap_or_else(|| panic!("{target:?} registered at {width}x{height}"));
            assert!(
                disjoint(art, foreground),
                "{width}x{height}: art {art:?} overlaps {target:?} at {foreground:?}"
            );
        }
        let seekbar = app.hits.seekbar_rect().expect("seekbar registered");
        assert!(
            disjoint(art, seekbar),
            "{width}x{height}: art {art:?} overlaps seekbar {seekbar:?}"
        );
    }
}

#[test]
fn docked_art_rect_tracks_art_visibility() {
    let mut app = app_playing(1, 0);
    app.playback.paused = false;
    app.config.animations.master = true;

    make_test_art_active(&mut app, ProtocolType::Halfblocks);

    let _ = render_app_buffer(&app, 100, 30);

    assert!(
        app.art.rect.get().is_some(),
        "Bottom art is actually visible"
    );

    app.config.album_art = Some(false);
    let _ = render_app_buffer(&app, 100, 30);
    assert!(app.art.rect.get().is_none(), "art-off publishes no mask");

    app.config.album_art = Some(true);
    app.art.loading = true;
    app.art.protocol.borrow_mut().take();
    let _ = render_app_buffer(&app, 100, 30);
    assert!(
        app.art.rect.get().is_none(),
        "loading art publishes no mask"
    );

    app.art
        .picker
        .as_mut()
        .expect("test picker")
        .set_protocol_type(ProtocolType::Kitty);
    let video_id = app.queue.current().expect("current track").video_id.clone();
    app.set_artwork(video_id, Some(image::DynamicImage::new_rgba8(32, 32)));
    app.zoom.set_mode(crate::zoom::ZoomMode::Osc66);
    app.zoom.set(125);
    let _ = render_app_buffer(&app, 100, 30);
    assert!(
        app.art.rect.get().is_some(),
        "Kitty art participates in the supported OSC 66 zoom grid"
    );
}

#[test]
fn animations_off_frames_are_stable_across_animation_phase_changes() {
    let mut app = app_playing(1, 0);
    app.config.animations.master = false;
    app.playback.paused = true;
    app.playback.time_pos = Some(15.0);
    app.playback.time_pos_at = None;
    app.playback.duration = Some(120.0);

    app.anim.anim_frame = 0;
    let first = render_app_buffer(&app, 100, 30);
    app.anim.anim_frame = 1_337;
    let later = render_app_buffer(&app, 100, 30);

    assert_eq!(later, first);
}

#[test]
fn animations_never_paint_the_docked_bar_or_footer() {
    let make_app = |animations: bool| {
        let mut app = app_playing(1, 0);
        app.config.album_art = Some(false);
        app.config.animations.master = animations;

        app.playback.paused = false;
        app.anim.anim_frame = 37;
        app
    };

    let plain = make_app(false);
    let animated = make_app(true);
    let plain_buffer = render_app_buffer(&plain, 80, 24);
    let animated_buffer = render_app_buffer(&animated, 80, 24);

    let inner = Rect::new(1, 1, 78, 22);
    let rows = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(0),
        Constraint::Length(crate::ui::control_box::DOCKED_BOX_ROWS),
        Constraint::Length(1),
    ])
    .split(inner);

    for protected in [rows[2], rows[3]] {
        for y in protected.top()..protected.bottom() {
            for x in protected.left()..protected.right() {
                assert_eq!(
                    plain_buffer.cell((x, y)),
                    animated_buffer.cell((x, y)),
                    "animation leaked into protected docked cell ({x},{y})"
                );
            }
        }
    }
}
