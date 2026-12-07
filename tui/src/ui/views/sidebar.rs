//! The left-hand section list shared by the Collection and Local Library views: a marker, the
//! section's number key and its label, one row per section, each a mouse target.

use ratatui::Frame;
use ratatui::layout::Rect;

use crate::app::{App, MouseTarget};
use crate::theme::{self, ThemeRole as R};

/// Width of the sidebar column.
pub const WIDTH: u16 = 18;

/// Terminal width from which a view shows the sidebar next to its list.
pub const MIN_VIEW_WIDTH: u16 = 72;

/// Draw `labels` as a numbered list in `area`, highlighting `selected`. Row `i` registers
/// `target(i)` as its click target.
pub fn render(
    frame: &mut Frame,
    app: &App,
    area: Rect,
    labels: &[&str],
    selected: Option<usize>,
    target: impl Fn(usize) -> MouseTarget,
) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    let row_w = area.width.saturating_sub(1);
    let max_w = usize::from(row_w);
    let sel_style = crate::ui::selection_highlight(app);
    let muted_style = theme::style(R::TextMuted);
    for (i, label) in labels.iter().enumerate().take(area.height as usize) {
        let y = area.y + i as u16;
        let is_selected = selected == Some(i);
        let marker = if is_selected { "> " } else { "  " };
        let key = char::from_digit(i as u32 + 1, 10)
            .unwrap_or('0')
            .to_string();
        let style = if is_selected { sel_style } else { muted_style };
        let row = Rect {
            x: area.x,
            y,
            width: row_w,
            height: 1,
        };
        let buf = frame.buffer_mut();
        if max_w > 0 {
            let prefix_w = 4usize; // marker (2) + key (1) + space (1)
            let label_w = unicode_width::UnicodeWidthStr::width(*label);
            let mut x = row.x;
            let (m_str, _) = crate::ui::text::truncate_str_to_width(marker, max_w);
            let (nx, _) = buf.set_stringn(x, y, m_str, max_w, style);
            x = nx;
            let rem = usize::from(row.right().saturating_sub(x));
            if rem > 0 {
                let (nx, _) = buf.set_stringn(x, y, &key, rem, style);
                x = nx;
            }
            let rem = usize::from(row.right().saturating_sub(x));
            if rem > 0 {
                let (nx, _) = buf.set_stringn(x, y, " ", rem, style);
                x = nx;
            }
            let rem = usize::from(row.right().saturating_sub(x));
            if rem > 0 {
                if prefix_w + label_w <= max_w {
                    buf.set_stringn(x, y, label, rem, style);
                } else if rem == 1 {
                    buf.set_stringn(x, y, "…", 1, style);
                } else {
                    let (head, _) = crate::ui::text::truncate_str_to_width(label, rem - 1);
                    let (nx, _) = buf.set_stringn(x, y, head, rem - 1, style);
                    buf.set_stringn(nx, y, "…", 1, style);
                }
            }
        }
        app.register_mouse_button(row, target(i));
    }
}
