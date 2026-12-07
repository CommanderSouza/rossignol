
use super::*;
use ratatui_image::picker::Picker;

fn app_with_art(dimensions: (u32, u32)) -> App {
    let mut app = App::new(100);
    app.art.picker = Some(Picker::halfblocks()); // 10x20-pixel cells
    app.art.dims = dimensions;
    app
}

fn layout(app: &App, area: Rect, art_visible: bool, lyrics_visible: bool) -> PlayerFillerLayout {
    calculate_player_filler_layout(app, area, art_visible, lyrics_visible)
}

fn contains_rect(outer: Rect, inner: Rect) -> bool {
    inner.left() >= outer.left()
        && inner.top() >= outer.top()
        && inner.right() <= outer.right()
        && inner.bottom() <= outer.bottom()
}

#[test]
fn large_frame_centers_art_at_the_preferred_size() {
    for (dimensions, expected) in [
        ((100, 100), Rect::new(59, 12, 42, 21)),
        ((160, 90), Rect::new(42, 12, 75, 21)),
    ] {
        let app = app_with_art(dimensions);
        assert_eq!(
            layout(&app, Rect::new(1, 2, 158, 41), true, false).art,
            Some(expected)
        );
    }
}

#[test]
fn art_only_keeps_preferred_size_until_padding_is_exhausted() {
    let bottom = app_with_art((100, 100));
    let bottom_large = layout(&bottom, Rect::new(0, 0, 98, 30), true, false)
        .art
        .unwrap();
    let bottom_exact = layout(&bottom, Rect::new(0, 0, 42, 21), true, false)
        .art
        .unwrap();
    let bottom_shrunk = layout(&bottom, Rect::new(0, 0, 40, 20), true, false)
        .art
        .unwrap();
    assert_eq!(bottom_large, Rect::new(28, 4, 42, 21));
    assert_eq!(bottom_exact, Rect::new(0, 0, 42, 21));
    assert_eq!(bottom_shrunk, Rect::new(0, 0, 40, 20));
}

#[test]
fn bottom_art_only_shrinks_monotonically_with_source_aspect() {
    let app = app_with_art((160, 90));
    let mut previous = Size::new(u16::MAX, u16::MAX);
    for area in [
        Rect::new(0, 0, 58, 20),
        Rect::new(0, 0, 48, 15),
        Rect::new(0, 0, 40, 12),
        Rect::new(0, 0, 32, 9),
    ] {
        let art = layout(&app, area, true, false).art.unwrap();
        assert!(art.width <= previous.width && art.height <= previous.height);
        // 16:9 pixels in 1:2 cells is approximately a 32:9 cell ratio. Allow one cell
        // for independent integer rounding of width and height.
        assert!((i32::from(art.width) * 9 - i32::from(art.height) * 32).abs() <= 16);
        previous = art.as_size();
    }
}

#[test]
fn bottom_requested_filler_sizes_choose_side_by_side_then_yield_tiny_filler() {
    let square = app_with_art((100, 100));
    for area in [
        Rect::new(1, 2, 158, 41), // 160x50 frame
        Rect::new(1, 2, 98, 21),  // 100x30 frame
        Rect::new(1, 2, 78, 15),  // 80x24 frame
        Rect::new(1, 2, 58, 9),   // 60x18 frame
    ] {
        let result = layout(&square, area, true, true);
        assert_eq!(result.arrangement, PlayerFillerArrangement::SideBySide);
        assert!(contains_rect(area, result.art.unwrap()));
        assert!(contains_rect(area, result.lyrics.unwrap()));
        assert_eq!(
            result.art.unwrap().right() + SIDE_GAP,
            result.lyrics.unwrap().x
        );
    }

    let tiny = Rect::new(1, 2, 30, 5); // 32x14 Full-frame filler
    let result = layout(&square, tiny, true, true);
    assert_eq!(result, PlayerFillerLayout::lyrics_only(tiny));
}

#[test]
fn wide_art_spends_lyrics_width_before_shrinking() {
    let app = app_with_art((160, 90));
    let preferred = layout(&app, Rect::new(0, 0, 117, 21), true, true);
    assert_eq!(preferred.art.unwrap().as_size(), Size::new(75, 21));
    assert_eq!(preferred.lyrics.unwrap().as_size(), Size::new(40, 12));

    let narrower = layout(&app, Rect::new(0, 0, 105, 21), true, true);
    assert_eq!(narrower.art.unwrap().as_size(), Size::new(75, 21));
    assert_eq!(narrower.lyrics.unwrap().width, 28);

    let short = layout(&app, Rect::new(0, 0, 58, 9), true, true);
    assert_eq!(short.art.unwrap().as_size(), Size::new(32, 9));
    assert_eq!(short.lyrics.unwrap().as_size(), Size::new(24, 9));
}

#[test]
fn horizontal_minimum_failure_falls_back_to_centered_stack() {
    let app = app_with_art((100, 100));
    let area = Rect::new(10, 4, 30, 20);
    let result = layout(&app, area, true, true);
    assert_eq!(result.arrangement, PlayerFillerArrangement::Stacked);
    assert_eq!(result.art.unwrap(), Rect::new(10, 4, 30, 15));
    assert_eq!(result.lyrics.unwrap(), Rect::new(10, 20, 30, 4));
    assert_eq!(
        result.art.unwrap().bottom() + STACK_GAP,
        result.lyrics.unwrap().y
    );
}

#[test]
fn art_that_cannot_reach_its_final_minimum_is_hidden() {
    let app = app_with_art((160, 90));
    let area = Rect::new(3, 7, 30, 6);
    let result = layout(&app, area, true, true);
    assert_eq!(result, PlayerFillerLayout::lyrics_only(area));

    let art_only = layout(&app, Rect::new(0, 0, 8, 3), true, false);
    assert_eq!(art_only, PlayerFillerLayout::empty());
}

#[test]
fn art_off_or_loading_gives_lyrics_the_entire_filler() {
    let app = app_with_art((100, 100));
    let area = Rect::new(1, 2, 78, 15);
    assert_eq!(
        layout(&app, area, false, true),
        PlayerFillerLayout::lyrics_only(area)
    );
    assert_eq!(
        layout(&app, area, false, false),
        PlayerFillerLayout::empty()
    );
}
