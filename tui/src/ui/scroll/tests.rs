use super::*;

const SO: usize = SCROLLOFF;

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
fn scrollbar_track_row_maps_back_to_scroll_offset() {
    assert_eq!(offset_from_scrollbar_row(0, 0, 40, 15, 15), 0);
    assert_eq!(offset_from_scrollbar_row(14, 0, 40, 15, 15), 25);
    assert_eq!(offset_from_scrollbar_row(3, 0, 40, 10, 12), 10);

    let thumb = scrollbar_thumb(40, 15, 15, 0).unwrap();
    let center_grab = thumb.len / 2;
    assert_eq!(offset_from_scrollbar_row(14, center_grab, 40, 15, 15), 25);
}
