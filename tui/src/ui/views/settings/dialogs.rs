//! Conflict dialog owned by the settings view.

use ratatui::Frame;
use ratatui::layout::{Alignment, Rect};
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};

use super::centered_fixed;
use crate::app::App;
use crate::keymap::{self, Conflict};
use crate::theme::ThemeRole as R;

/// A modal warning shown when a rebind on the Keys tab collides with an existing binding.
/// Names the offending chord, the action already holding it, and where it lives, so the
/// failure is loud and actionable rather than a silently-dropped remap.
pub fn render_conflict(frame: &mut Frame, app: &App, area: Rect, conflict: &Conflict) {
    let popup = centered_fixed(area, 54, 9);
    crate::ui::render_modal_background(frame, popup);

    let block = Block::default()
        .title(" ⚠ Keybinding conflict ")
        .borders(Borders::ALL)
        .border_style(crate::ui::popup_style(R::Warning).add_modifier(Modifier::BOLD))
        .style(crate::ui::popup_style(R::TextPrimary));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);

    let chord = keymap::format_chord(conflict.chord);
    let where_line = format!("in {}", conflict.ctx.title());
    let lines = vec![
        Line::from(""),
        Line::from(vec![
            Span::styled(
                chord,
                crate::ui::popup_style(R::Warning).add_modifier(Modifier::BOLD),
            ),
            Span::raw(" is already bound to"),
        ]),
        Line::from(Span::styled(
            format!(
                "\u{201c}{}\u{201d}",
                conflict.existing.human_label_for(conflict.ctx)
            ),
            crate::ui::popup_style(R::Accent).add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            where_line,
            crate::ui::popup_style(R::TextMuted),
        )),
        Line::from(""),
        Line::from(Span::styled(
            "Binding unchanged · press any key",
            crate::ui::popup_style(R::TextMuted),
        )),
    ];
    frame.render_widget(
        Paragraph::new(lines)
            .alignment(Alignment::Center)
            .style(crate::ui::popup_style(R::TextPrimary)),
        inner,
    );
    crate::ui::seal_popup_background(frame, app, popup);
    crate::ui::mark_art_rows_for_popup(frame, app, popup);
}
