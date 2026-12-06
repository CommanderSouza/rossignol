pub mod asset;
pub mod generated;
pub mod render;

use ratatui::Frame;
use ratatui::layout::Rect;

use crate::app::App;

/// Draw Clawd, the DJAI start-screen mascot, inside `bounds` (the strip from the reserved
/// top band down to the transcript's bottom edge, full view width). The left `TEXT_W`
/// columns stay clear for the greeting; the largest size that fits the rest is used and
/// sits near the right edge, `GAP` cells from it, so it never covers the input box or the
/// docked player. He dances while music plays and looks around while DJAI is thinking.
pub fn render_dj_ai(frame: &mut Frame, app: &App, bounds: Rect) {
    // Widest greeting line plus the transcript's 2-cell left pad.
    const TEXT_W: u16 = 57;
    const GAP: u16 = 1;

    let max_w = bounds.width.saturating_sub(TEXT_W + GAP);
    let max_h = bounds.height;
    let Some((idle, dance, think)) = generated::clawd::LADDER
        .iter()
        .find(|(idle, _, _)| idle.width <= max_w && idle.height <= max_h)
    else {
        return;
    };
    let asset = if app.ai.thinking {
        *think
    } else if app.ai_mascot_active() {
        *dance
    } else {
        *idle
    };
    let area = Rect {
        x: bounds.x + bounds.width - GAP - asset.width,
        y: bounds.y,
        width: asset.width,
        height: asset.height,
    };
    render::render(frame, app, area, asset);
}

#[cfg(test)]
mod tests {
    use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

    use super::generated;

    #[test]
    fn asset_lines_match_dimensions() {
        for asset in generated::all_assets() {
            for frame in asset.frames {
                assert_eq!(
                    frame.lines.len(),
                    usize::from(asset.height),
                    "{}",
                    asset.name
                );
                for line in frame.lines {
                    assert_eq!(
                        UnicodeWidthStr::width(*line),
                        usize::from(asset.width),
                        "{} line {line:?}",
                        asset.name
                    );
                }
            }
        }
    }

    #[test]
    fn asset_glyphs_are_single_width_blocks() {
        for asset in generated::all_assets() {
            for frame in asset.frames {
                for line in frame.lines {
                    for ch in line.chars() {
                        assert!(matches!(ch, ' ' | '█' | '▀' | '▄'), "{} {ch:?}", asset.name);
                        assert_eq!(UnicodeWidthChar::width(ch), Some(1));
                    }
                }
            }
        }
    }

    #[test]
    fn ladder_is_largest_first_and_poses_share_a_size() {
        let ladder = &generated::clawd::LADDER;
        for pair in ladder.windows(2) {
            assert!(pair[0].0.width > pair[1].0.width);
        }
        for (idle, dance, think) in ladder {
            assert_eq!((idle.width, idle.height), (dance.width, dance.height));
            assert_eq!((idle.width, idle.height), (think.width, think.height));
            assert_eq!(idle.frames.len(), 1);
            assert!(dance.frames.len() > 1 && think.frames.len() > 1);
            assert_eq!(
                idle.frames[0].lines, dance.frames[0].lines,
                "idle is the rest pose"
            );
        }
    }

    #[test]
    fn every_dance_frame_changes_the_pose() {
        for (_, dance, _) in &generated::clawd::LADDER {
            let frames = dance.frames;
            for (i, frame) in frames.iter().enumerate() {
                let next = &frames[(i + 1) % frames.len()];
                assert_ne!(frame.lines, next.lines, "{} frame {i}", dance.name);
            }
        }
    }
}
