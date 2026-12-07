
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
