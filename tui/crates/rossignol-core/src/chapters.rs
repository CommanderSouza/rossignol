//! Chapter navigation shared by the interactive and headless playback owners.
//!
//! Both owners keep mpv's chapter list and must resolve `chapter next|prev` and the current
//! chapter identically, so the arithmetic lives here over bare start times.

use serde::{Deserialize, Serialize};

/// Margin around the playhead so a jump lands on the neighbouring boundary instead of
/// re-selecting the boundary the playhead already sits on.
const BOUNDARY_HYSTERESIS_SECS: f64 = 0.5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChapterDirection {
    Next,
    Prev,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChapterJumpRefusal {
    NoChapters,
    AtBoundary,
}

impl ChapterJumpRefusal {
    /// The stable `reason` string a remote reply carries for this refusal.
    pub fn reason(self) -> &'static str {
        match self {
            Self::NoChapters => "no_chapters",
            Self::AtBoundary => "chapter_boundary",
        }
    }
}

/// The start time to seek to for a jump from `position_secs`, given the chapters' ascending
/// start times.
pub fn jump_target(
    mut starts: impl DoubleEndedIterator<Item = f64> + ExactSizeIterator,
    position_secs: f64,
    direction: ChapterDirection,
) -> Result<f64, ChapterJumpRefusal> {
    if starts.len() == 0 {
        return Err(ChapterJumpRefusal::NoChapters);
    }
    let target = match direction {
        ChapterDirection::Next => {
            starts.find(|&start| start > position_secs + BOUNDARY_HYSTERESIS_SECS)
        }
        ChapterDirection::Prev => starts
            .rev()
            .find(|&start| start < position_secs - BOUNDARY_HYSTERESIS_SECS),
    };
    target.ok_or(ChapterJumpRefusal::AtBoundary)
}

/// Index of the chapter containing `position_secs`. A position before the first chapter
/// belongs to the first chapter. `None` only when there are no chapters.
pub fn current_index(
    starts: impl DoubleEndedIterator<Item = f64> + ExactSizeIterator,
    position_secs: f64,
) -> Option<usize> {
    let mut starts = starts;
    if starts.len() == 0 {
        return None;
    }
    Some(
        starts
            .rposition(|start| start <= position_secs + BOUNDARY_HYSTERESIS_SECS)
            .unwrap_or(0),
    )
}

#[cfg(test)]
mod tests;
