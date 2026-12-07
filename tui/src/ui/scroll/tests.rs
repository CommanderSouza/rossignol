
use super::*;

const SO: usize = SCROLLOFF;

#[test]
fn empty_and_underfull_lists_stay_at_top() {
    assert_eq!(scroll_to_cursor(0, 0, 10, 0, SO), 0); // empty
    assert_eq!(scroll_to_cursor(5, 3, 10, 4, SO), 0); // len < viewport
    let s = ScrollState::default();
    assert_eq!(s.resolve(0, 10, 0, SO), 0);
}

#[test]
fn cursor_at_top_keeps_offset_zero() {
    assert_eq!(scroll_to_cursor(0, 0, 10, 100, SO), 0);
    // Cursor inside the top margin pulls the offset up to give it room.
    assert_eq!(scroll_to_cursor(5, 1, 10, 100, SO), 0);
}

#[test]
fn cursor_at_bottom_shows_last_page() {
    // The very last item clamps to the final full page (no phantom rows past the end).
    assert_eq!(scroll_to_cursor(0, 99, 10, 100, SO), 90);
    // A few rows from the end: the minimal downward scroll that still keeps SO rows of
    // context below the cursor (rows 88..=97, cursor 95 at index 7, 2 rows below it).
    assert_eq!(scroll_to_cursor(0, 95, 10, 100, SO), 88);
}

#[test]
fn margin_is_kept_on_both_sides() {
    // Cursor 50, offset far away -> land so 50 sits >= SO from each edge.
    let off = scroll_to_cursor(0, 50, 10, 100, SO);
    assert!(50 >= off + SO, "top margin: cursor {} offset {}", 50, off);
    assert!(
        50 <= off + 10 - 1 - SO,
        "bottom margin: cursor {} offset {}",
        50,
        off
    );
}

#[test]
fn scrolloff_larger_than_half_viewport_is_clamped() {
    // viewport 5, huge scrolloff -> pad clamps to (5-1)/2 = 2, never crosses.
    let off = scroll_to_cursor(0, 50, 5, 100, 999);
    assert!(off <= 50 && off + 5 > 50);
}

#[test]
fn wheel_clamps_at_both_ends() {
    let s = ScrollState::default();
    s.resolve(0, 10, 100, SO); // record viewport = 10
    s.wheel(true, 3, 100); // already at top
    assert_eq!(s.resolve(0, 10, 100, SO), 0);
    for _ in 0..100 {
        s.wheel(false, 3, 100);
    }
    assert_eq!(s.resolve(0, 10, 100, SO), 90); // 100 - 10, never past the end
}

#[test]
fn wheel_is_decoupled_from_selection() {
    let s = ScrollState::default();
    assert_eq!(s.resolve(0, 10, 100, SO), 0);
    s.wheel(false, 3, 100);
    s.wheel(false, 3, 100);
    // Re-render with the SAME selection: the wheel offset is honored, selection 0 is now
    // scrolled off the top (not snapped back).
    assert_eq!(s.resolve(0, 10, 100, SO), 6);
}

#[test]
fn keyboard_move_recenters_after_a_wheel_scroll() {
    let s = ScrollState::default();
    s.resolve(0, 10, 100, SO);
    s.wheel(false, 3, 100); // viewport scrolled away from the selection
    // Selection jumps to 50 (keyboard): offset must move to show it with margin.
    let off = s.resolve(50, 10, 100, SO);
    assert!(50 >= off + SO && 50 <= off + 10 - 1 - SO);
}

#[test]
fn content_reset_returns_to_top() {
    let s = ScrollState::default();
    s.resolve(0, 10, 100, SO);
    s.wheel(false, 3, 100);
    assert_eq!(s.resolve(0, 10, 100, SO), 3);
    s.reset();
    assert_eq!(s.resolve(0, 10, 100, SO), 0);
}

#[test]
fn scrolloff_zero_click_in_place_does_not_scroll() {
    // The Settings form passes scrolloff = 0: clicking any already-visible row must leave
    // the offset untouched (the row stays exactly where it was on screen).
    assert_eq!(scroll_to_cursor(5, 5, 10, 20, 0), 5); // topmost visible row
    assert_eq!(scroll_to_cursor(5, 14, 10, 20, 0), 5); // bottommost visible row
    assert_eq!(scroll_to_cursor(5, 9, 10, 20, 0), 5); // mid-viewport
    // Keyboard nav one row past an edge still scrolls — by exactly one row, no lurch.
    assert_eq!(scroll_to_cursor(5, 15, 10, 20, 0), 6); // one below the bottom
    assert_eq!(scroll_to_cursor(5, 4, 10, 20, 0), 4); // one above the top
}

#[test]
fn resolve_scrolloff_zero_always_keeps_cursor_visible() {
    let s = ScrollState::default();
    for cursor in [30usize, 0, 49, 25] {
        let off = s.resolve(cursor, 10, 50, 0);
        assert!(
            cursor >= off && cursor < off + 10,
            "cursor {cursor} not visible at off {off}"
        );
    }
}

#[test]
fn view_clamps_without_re_anchoring() {
    let s = ScrollState::default();
    // A column with no selection keeps whatever offset it had, clamped to the content.
    s.resolve(40, 10, 50, 0); // cursor pushed the offset down
    let parked = s.resolve(40, 10, 50, 0);
    assert_eq!(s.view(10, 50), parked); // view() honors the parked offset, no snap
    // Clamps when the content shrinks below the stored offset.
    assert_eq!(s.view(10, 5), 0);
}

#[test]
fn scrollbar_thumb_reaches_track_end_at_last_page() {
    let top = scrollbar_thumb(40, 15, 15, 0).unwrap();
    assert_eq!(top.start, 0);

    let bottom = scrollbar_thumb(40, 15, 15, 25).unwrap();
    assert_eq!(
        bottom.start + bottom.len,
        15,
        "last page should put the thumb against the track bottom"
    );
}

#[test]
fn scrollbar_thumb_top_tracks_whole_content_position() {
    let thumb = scrollbar_thumb(40, 10, 12, 12).unwrap();
    assert_eq!(
        thumb.start, 3,
        "first visible row 12/40 should map through the whole 12-row track"
    );
}

#[test]
fn scrollbar_track_row_maps_back_to_scroll_offset() {
    assert_eq!(offset_from_scrollbar_row(0, 0, 40, 15, 15), 0);
    assert_eq!(offset_from_scrollbar_row(14, 0, 40, 15, 15), 25);
    assert_eq!(offset_from_scrollbar_row(3, 0, 40, 10, 12), 10);

    let thumb = scrollbar_thumb(40, 15, 15, 0).unwrap();
    let center_grab = thumb.len / 2;
    assert_eq!(offset_from_scrollbar_row(14, center_grab, 40, 15, 15), 25);
}
