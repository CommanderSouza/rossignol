use super::*;

const STARTS: [f64; 4] = [0.0, 60.0, 120.0, 180.0];

fn jump(position: f64, direction: ChapterDirection) -> Result<f64, ChapterJumpRefusal> {
    jump_target(STARTS.iter().copied(), position, direction)
}

#[test]
fn next_picks_the_first_boundary_after_the_playhead() {
    assert_eq!(jump(10.0, ChapterDirection::Next), Ok(60.0));
    assert_eq!(jump(60.0, ChapterDirection::Next), Ok(120.0));
    assert_eq!(jump(150.0, ChapterDirection::Next), Ok(180.0));
}

#[test]
fn prev_picks_the_last_boundary_before_the_playhead() {
    assert_eq!(jump(130.0, ChapterDirection::Prev), Ok(120.0));
    assert_eq!(jump(121.0, ChapterDirection::Prev), Ok(120.0));
}

#[test]
fn boundaries_refuse_with_at_boundary() {
    assert_eq!(
        jump(180.0, ChapterDirection::Next),
        Err(ChapterJumpRefusal::AtBoundary)
    );
    assert_eq!(
        jump(500.0, ChapterDirection::Next),
        Err(ChapterJumpRefusal::AtBoundary)
    );
    assert_eq!(
        jump(0.0, ChapterDirection::Prev),
        Err(ChapterJumpRefusal::AtBoundary)
    );
    assert_eq!(
        jump(0.4, ChapterDirection::Prev),
        Err(ChapterJumpRefusal::AtBoundary)
    );
}
