//! Pure geometry for the ordinary music Player filler.
//!
//! Rendering stays in `player`: this module only decides the final album-art and lyrics
//! rectangles. Keeping that decision separate lets the canvas use the same rectangles as hard
//! masks before either foreground surface is drawn.

use ratatui::layout::{Rect, Size};

use crate::app::App;

pub(super) const ART_MIN_WIDTH: u16 = 6;
pub(super) const ART_MIN_HEIGHT: u16 = 3;
// The classic Top art-only band inside the canonical 160x50 frame is 158x21 cells. Sharing that
// complete box (rather than only its height) keeps square covers and wide thumbnails identical
// between Top and Bottom at the large-frame reference size.
pub(super) const ART_PREFERRED_WIDTH: u16 = 158;
pub(super) const ART_PREFERRED_HEIGHT: u16 = 21;
pub(super) const LYRICS_MIN_WIDTH: u16 = 24;
pub(super) const LYRICS_MIN_HEIGHT: u16 = 3;
pub(super) const LYRICS_PREFERRED_WIDTH: u16 = 40;
pub(super) const LYRICS_PREFERRED_HEIGHT: u16 = 12;

const SIDE_GAP: u16 = 2;
const STACK_GAP: u16 = 1;

/// How the ordinary music filler placed its visible foreground surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PlayerFillerArrangement {
    Empty,
    ArtOnly,
    LyricsOnly,
    SideBySide,
    Stacked,
}

/// Final, non-overlapping foreground rectangles inside the Player filler.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct PlayerFillerLayout {
    pub(super) art: Option<Rect>,
    pub(super) lyrics: Option<Rect>,
    pub(super) arrangement: PlayerFillerArrangement,
}

impl PlayerFillerLayout {
    const fn empty() -> Self {
        Self {
            art: None,
            lyrics: None,
            arrangement: PlayerFillerArrangement::Empty,
        }
    }

    const fn lyrics_only(area: Rect) -> Self {
        Self {
            art: None,
            lyrics: Some(area),
            arrangement: PlayerFillerArrangement::LyricsOnly,
        }
    }
}

/// Calculate the ordinary music-mode filler geometry.
///
/// `art_visible` is deliberately supplied by the caller. In production it is
/// `App::art_active()`, but taking the resolved value keeps loading, zoom suppression, and the
/// album-art toggle out of this pure layout policy. Dedicated Radio mode has its own renderer and
/// must not call this helper.
pub(super) fn calculate_player_filler_layout(
    app: &App,
    area: Rect,
    art_visible: bool,
    lyrics_visible: bool,
) -> PlayerFillerLayout {
    if area.is_empty() {
        return PlayerFillerLayout::empty();
    }

    bottom_layout(app, area, art_visible, lyrics_visible)
}

fn bottom_layout(
    app: &App,
    area: Rect,
    art_visible: bool,
    lyrics_visible: bool,
) -> PlayerFillerLayout {
    match (art_visible, lyrics_visible) {
        (true, true) => bottom_art_and_lyrics(app, area),
        (true, false) => {
            let art = fitted_preferred_art(app, area.width, area.height)
                .map(|size| centered_rect(area, size));
            PlayerFillerLayout {
                art,
                lyrics: None,
                arrangement: if art.is_some() {
                    PlayerFillerArrangement::ArtOnly
                } else {
                    PlayerFillerArrangement::Empty
                },
            }
        }
        (false, true) => PlayerFillerLayout::lyrics_only(area),
        (false, false) => PlayerFillerLayout::empty(),
    }
}

fn bottom_art_and_lyrics(app: &App, area: Rect) -> PlayerFillerLayout {
    if let Some(layout) = side_by_side_layout(app, area) {
        return layout;
    }
    stacked_layout(app, area).unwrap_or_else(|| PlayerFillerLayout::lyrics_only(area))
}

/// Prefer the fully fitted art and spend width on lyrics down toward their minimum. Only after
/// that minimum is reached may the art shrink. Height constraints aspect-fit the art immediately;
/// there is no useful vertical padding left once the preferred 21-row box no longer fits.
fn side_by_side_layout(app: &App, area: Rect) -> Option<PlayerFillerLayout> {
    if area.width < ART_MIN_WIDTH + SIDE_GAP + LYRICS_MIN_WIDTH
        || area.height < ART_MIN_HEIGHT.max(LYRICS_MIN_HEIGHT)
    {
        return None;
    }

    let mut art = fitted_preferred_art(app, area.width, area.height)?;
    if art.width + SIDE_GAP + LYRICS_MIN_WIDTH > area.width {
        let art_budget = area.width.saturating_sub(SIDE_GAP + LYRICS_MIN_WIDTH);
        art = fitted_preferred_art(app, art_budget, area.height)?;
    }

    let lyrics_width = area
        .width
        .saturating_sub(art.width + SIDE_GAP)
        .min(LYRICS_PREFERRED_WIDTH);
    if lyrics_width < LYRICS_MIN_WIDTH {
        return None;
    }
    let lyrics_height = area.height.min(LYRICS_PREFERRED_HEIGHT);
    if lyrics_height < LYRICS_MIN_HEIGHT {
        return None;
    }

    let group = Size::new(
        art.width + SIDE_GAP + lyrics_width,
        art.height.max(lyrics_height),
    );
    let group_rect = centered_rect(area, group);
    let art_rect = Rect::new(
        group_rect.x,
        group_rect.y + group.height.saturating_sub(art.height) / 2,
        art.width,
        art.height,
    );
    let lyrics_rect = Rect::new(
        art_rect.right() + SIDE_GAP,
        group_rect.y + group.height.saturating_sub(lyrics_height) / 2,
        lyrics_width,
        lyrics_height,
    );
    Some(PlayerFillerLayout {
        art: Some(art_rect),
        lyrics: Some(lyrics_rect),
        arrangement: PlayerFillerArrangement::SideBySide,
    })
}

fn stacked_layout(app: &App, area: Rect) -> Option<PlayerFillerLayout> {
    if area.width < LYRICS_MIN_WIDTH || area.height < ART_MIN_HEIGHT + STACK_GAP + LYRICS_MIN_HEIGHT
    {
        return None;
    }

    // Reserve the minimum readable lyrics window first. The art retains its preferred size while
    // it fits in the remaining space, then aspect-fits monotonically as rows/columns disappear.
    let art_budget_height = area.height.saturating_sub(STACK_GAP + LYRICS_MIN_HEIGHT);
    let art = fitted_preferred_art(app, area.width, art_budget_height)?;
    let lyrics_height = area
        .height
        .saturating_sub(art.height + STACK_GAP)
        .min(LYRICS_PREFERRED_HEIGHT);
    if lyrics_height < LYRICS_MIN_HEIGHT {
        return None;
    }
    let lyrics_width = area.width.min(LYRICS_PREFERRED_WIDTH);
    if lyrics_width < LYRICS_MIN_WIDTH {
        return None;
    }

    let group_height = art.height + STACK_GAP + lyrics_height;
    let group_y = area.y + area.height.saturating_sub(group_height) / 2;
    let art_rect = Rect::new(
        area.x + area.width.saturating_sub(art.width) / 2,
        group_y,
        art.width,
        art.height,
    );
    let lyrics_rect = Rect::new(
        area.x + area.width.saturating_sub(lyrics_width) / 2,
        art_rect.bottom() + STACK_GAP,
        lyrics_width,
        lyrics_height,
    );
    Some(PlayerFillerLayout {
        art: Some(art_rect),
        lyrics: Some(lyrics_rect),
        arrangement: PlayerFillerArrangement::Stacked,
    })
}

/// Fit the source aspect into the preferred 158x21-cell box, clipped by the available size.
/// Reject the result (not merely its bounding box) when aspect fitting makes it smaller than the
/// legibility floor.
fn fitted_preferred_art(app: &App, available_width: u16, available_height: u16) -> Option<Size> {
    let bounds = Rect::new(
        0,
        0,
        available_width.min(ART_PREFERRED_WIDTH),
        available_height.min(ART_PREFERRED_HEIGHT),
    );
    if bounds.width == 0 || bounds.height == 0 {
        return None;
    }
    let fitted = app.art_fit_rect(bounds);
    (fitted.width >= ART_MIN_WIDTH && fitted.height >= ART_MIN_HEIGHT)
        .then_some(Size::new(fitted.width, fitted.height))
}

fn centered_rect(area: Rect, size: Size) -> Rect {
    Rect::new(
        area.x + area.width.saturating_sub(size.width) / 2,
        area.y + area.height.saturating_sub(size.height) / 2,
        size.width.min(area.width),
        size.height.min(area.height),
    )
}

#[cfg(test)]
mod tests;
