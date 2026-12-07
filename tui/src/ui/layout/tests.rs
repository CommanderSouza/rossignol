
use super::*;

fn size(w: u16, h: u16) -> Rect {
    Rect {
        x: 0,
        y: 0,
        width: w,
        height: h,
    }
}

#[test]
fn tier_thresholds_are_pinned() {
    // The smallest Full frame, and the boundary cells around it.
    assert_eq!(tier(size(32, 14)), UiTier::Full);
    assert_eq!(tier(size(31, 14)), UiTier::Mini);
    assert_eq!(tier(size(32, 13)), UiTier::Mini);
    assert_eq!(tier(size(80, 24)), UiTier::Full);
    assert_eq!(tier(size(28, 8)), UiTier::Mini);
}
