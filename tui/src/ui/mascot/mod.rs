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
mod tests;
