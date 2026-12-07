//! Responsive layout tiers: the full chrome, or — below the size where any normal screen
//! can render whole — a purpose-built miniplayer (see `views::mini`).

use ratatui::layout::Rect;

/// The screen-wide responsive tier, decided per frame from the real cell grid (text zoom
/// rescales the virtual grid without a terminal resize, so only the render pass knows it).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UiTier {
    /// Normal chrome: bordered view, nav strip, footer, and (in Bottom bar mode) the
    /// docked control box.
    #[default]
    Full,
    /// The whole UI is a miniplayer: title, seekbar, transport, minimal status — no
    /// border, nav, or footer. Modeled on the tray panel's "Mini" skin.
    Mini,
}

/// Below this height the Bottom-default Search and DJAI layouts cannot fit their border,
/// fixed input/dock/footer chrome, and one useful content row. Enter Mini before ratatui has to
/// compress or clip those fixed rows; the legacy Top layout simply gets the same stable boundary.
pub const MINI_MIN_H: u16 = 14;
/// Below this width even the tight transport strip clips when centered: 26 cells of
/// controls plus a 3-digit volume, plus the
/// 2 border columns and a margin.
pub const MINI_MIN_W: u16 = 32;

/// The tier for a frame of the given size. Purely size-driven (no hysteresis needed —
/// the mapping is deterministic, so growing back restores the full chrome by itself).
pub fn tier(area: Rect) -> UiTier {
    if area.height < MINI_MIN_H || area.width < MINI_MIN_W {
        UiTier::Mini
    } else {
        UiTier::Full
    }
}

#[cfg(test)]
mod tests;
