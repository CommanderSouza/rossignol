use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};

use crate::app::App;
use crate::theme::{self, ThemeRole as R};

use super::asset::{MascotAsset, MascotStyle};

pub fn render(
    frame: &mut Frame,
    app: &App,
    area: Rect,
    asset: &'static MascotAsset,
) -> Option<Rect> {
    if asset.frames.is_empty() || area.width < asset.width || area.height < asset.height {
        return None;
    }

    let rect = Rect {
        x: area.x + area.width.saturating_sub(asset.width) / 2,
        y: area.y + area.height.saturating_sub(asset.height) / 2,
        width: asset.width,
        height: asset.height,
    };
    // Rows are written straight into the buffer (no widget clipping), so refuse any rect
    // that hangs off the frame instead of indexing outside it.
    if rect.intersection(frame.area()) != rect {
        return None;
    }
    let frame_data = &asset.frames[current_frame_index(app, asset)];
    let base = resolve_style(frame_data.style);
    // Paint only each row's inked span: the margin cells stay untouched so a mascot placed
    // beside text never erases it. Interior blanks still paint, clearing whatever sits
    // under the art's body. Only ASCII spaces count as margin so byte and cell offsets agree;
    // column == char index is guaranteed by the single-width-glyph asset test.
    let buf = frame.buffer_mut();
    for (y, line) in frame_data.lines.iter().enumerate() {
        let trimmed = line.trim_end_matches(' ');
        let inked = trimmed.trim_start_matches(' ');
        if inked.is_empty() {
            continue;
        }
        let lead = (trimmed.len() - inked.len()) as u16;
        let max_cols = usize::from(asset.width - lead);
        buf.set_stringn(rect.x + lead, rect.y + y as u16, inked, max_cols, base);
    }
    Some(rect)
}

fn resolve_style(style: MascotStyle) -> Style {
    match style {
        MascotStyle::Theme(role) => theme::style(role),
        MascotStyle::Accent => theme::style(R::Accent),
        MascotStyle::Muted => theme::style(R::TextMuted),
        MascotStyle::Thinking => theme::style(R::AiThinking),
        MascotStyle::Error => theme::style(R::AiError),
        MascotStyle::Clawd => Style::default().fg(Color::Rgb(0xD9, 0x77, 0x57)),
    }
}

pub fn current_frame_index(app: &App, asset: &MascotAsset) -> usize {
    frame_index_for_tick(app.anim_frame(), crate::app::ANIM_FPS, asset)
}

pub fn frame_index_for_tick(anim_frame: u64, tick_fps: u16, asset: &MascotAsset) -> usize {
    if asset.frames.is_empty() {
        return 0;
    }

    let total_hold: u64 = asset
        .frames
        .iter()
        .map(|frame| u64::from(frame.hold.max(1)))
        .sum();
    if total_hold == 0 {
        return 0;
    }

    let tick_fps = u64::from(tick_fps.max(1));
    let asset_fps = u64::from(asset.fps.max(1));
    let mut t = anim_frame.saturating_mul(asset_fps) / tick_fps;
    if asset.looped {
        t %= total_hold;
    } else {
        t = t.min(total_hold.saturating_sub(1));
    }

    for (idx, frame) in asset.frames.iter().enumerate() {
        let hold = u64::from(frame.hold.max(1));
        if t < hold {
            return idx;
        }
        t = t.saturating_sub(hold);
    }
    asset.frames.len().saturating_sub(1)
}

#[cfg(test)]
mod tests;
