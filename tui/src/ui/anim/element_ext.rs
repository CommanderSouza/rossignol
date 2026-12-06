//! Second-wave element effects for the Now Playing surface: a comet chasing the Player border
//! and the play/pause light wave. Phase comes from [`App::anim_frame`].

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Color;

use super::{ease_out_cubic, fx_t, fx_window, lerp_color};
use crate::app::App;
use crate::theme::{self, ThemeRole as R};

/// A short bright comet running clockwise around a view's outer border. Recolours the
/// foreground of the three cells behind its head — the border glyphs themselves are left
/// exactly as the block drew them, so this composes with (and outshines) the breathing tint.
pub fn border_chase_overlay(frame: &mut Frame, app: &App, area: Rect) {
    if area.width < 4 || area.height < 3 {
        return;
    }
    let w = u64::from(area.width);
    let h = u64::from(area.height);
    let perimeter = 2 * (w + h) - 4;
    let head = (app.anim_frame() * 2) % perimeter; // two cells per frame reads as a glide
    let base = theme::color(R::BorderPrimary);
    let bright = theme::color(R::AccentAlt);
    let buf = frame.buffer_mut();
    for k in 0..3u64 {
        let pos = (head + perimeter - k) % perimeter;
        // Unroll the perimeter index into (x, y), clockwise from the top-left corner.
        let (dx, dy) = if pos < w {
            (pos, 0)
        } else if pos < w + h - 1 {
            (w - 1, pos - w + 1)
        } else if pos < 2 * w + h - 2 {
            (2 * w + h - 3 - pos, h - 1)
        } else {
            (0, perimeter - pos)
        };
        let t = 1.0 - k as f64 / 3.0;
        if let Some(cell) = buf.cell_mut((area.x + dx as u16, area.y + dy as u16)) {
            cell.set_fg(lerp_color(base, bright, t));
        }
    }
}

/// A light wave washing outward across the transport-controls row right after play/pause
/// toggles: cells near the expanding ring get their existing foreground blended toward
/// white, then everything settles. Recolour-only — glyphs and click targets are untouched.
pub fn pause_flash_overlay(frame: &mut Frame, app: &App, area: Rect) {
    if area.width < 8 || area.height == 0 {
        return;
    }
    let Some(t) = fx_t(app, app.fx.pause, fx_window::PAUSE_MS) else {
        return;
    };
    let spread = ease_out_cubic(t);
    let cx = f64::from(area.x) + f64::from(area.width) / 2.0;
    let radius = spread * (f64::from(area.width) / 2.0 + 2.0);
    let fade = 1.0 - t;
    let buf = frame.buffer_mut();
    for i in 0..area.width {
        let x = area.x + i;
        let d = (f64::from(x) - cx).abs();
        // A 3-cell-wide ring, brightest at the wavefront.
        let band = (1.0 - (d - radius).abs() / 3.0).clamp(0.0, 1.0);
        if band <= 0.0 {
            continue;
        }
        if let Some(cell) = buf.cell_mut((x, area.y)) {
            let fg = cell.fg;
            cell.set_fg(lerp_color(fg, Color::Rgb(255, 255, 255), band * fade * 0.9));
        }
    }
}
