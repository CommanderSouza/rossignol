//! Deletion-free confirmation for creating a linked server copy from a local playlist.

use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::style::Modifier;
use ratatui::widgets::{Block, Borders, Paragraph, Wrap};

use crate::app::{App, MouseTarget, ServerPlaylistCreateStage};
use crate::theme::ThemeRole as R;
use crate::ui::buttons;

pub fn render(frame: &mut Frame, app: &App, area: Rect) {
    let Some(modal) = app.server.library.playlist_create.as_ref() else {
        return;
    };
    let popup = centered_fixed(area, 58, 13);
    crate::ui::render_modal_background(frame, app, popup);
    let block = Block::default()
        .title(" Create linked server playlist ")
        .borders(Borders::ALL)
        .border_style(crate::ui::confirm_border_style(app))
        .style(crate::ui::popup_style(app, R::TextPrimary));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);

    let rows = Layout::vertical([
        Constraint::Length(2),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(4),
        Constraint::Min(0),
        Constraint::Length(1),
    ])
    .split(inner);
    frame.render_widget(
        Paragraph::new(format!("{}: {}", "Name", modal.name()))
            .alignment(Alignment::Center)
            .wrap(Wrap { trim: true })
            .style(crate::ui::popup_style(app, R::TextPrimary).add_modifier(Modifier::BOLD)),
        rows[0],
    );
    frame.render_widget(
        Paragraph::new("Local removals: 0")
            .alignment(Alignment::Center)
            .style(crate::ui::popup_style(app, R::Accent)),
        rows[1],
    );
    frame.render_widget(
        Paragraph::new(format!("Server additions: {}", modal.server_additions()))
            .alignment(Alignment::Center)
            .style(crate::ui::popup_style(app, R::Accent)),
        rows[2],
    );
    frame.render_widget(
        Paragraph::new(
            "Your local playlist stays unchanged. No existing server playlist is removed.",
        )
        .alignment(Alignment::Center)
        .wrap(Wrap { trim: true })
        .style(crate::ui::popup_style(app, R::TextMuted)),
        rows[3],
    );

    if modal.stage == ServerPlaylistCreateStage::Applying {
        buttons::render_segments(
            frame,
            app,
            rows[5],
            &[buttons::Seg::label(" Creating and checking… ")],
            crate::ui::popup_style(app, R::TextMuted),
            crate::ui::confirm_gap_style(app),
            Alignment::Center,
        );
    } else {
        let create_full = " Create & link (Enter) ";
        let back_full = " Back (Esc) ";
        let full_width = buttons::text_width(create_full)
            .saturating_add(2)
            .saturating_add(buttons::text_width(back_full));
        let (create, back) = if full_width <= rows[5].width {
            (create_full, back_full)
        } else {
            (" Create ", " Back ")
        };
        buttons::render_segments(
            frame,
            app,
            rows[5],
            &[
                buttons::Seg::button(MouseTarget::ConfirmServerPlaylistCreate, create),
                buttons::Seg::label("  "),
                buttons::Seg::button(MouseTarget::CancelServerPlaylistCreate, back),
            ],
            crate::ui::confirm_button_style(app),
            crate::ui::confirm_gap_style(app),
            Alignment::Center,
        );
    }
    crate::ui::seal_popup_background(frame, app, popup);
    crate::ui::mark_art_rows_for_popup(frame, app, popup);
}

fn centered_fixed(area: Rect, preferred_width: u16, preferred_height: u16) -> Rect {
    let margin_width = area.width.saturating_sub(2);
    let width = preferred_width.min(if margin_width == 0 {
        area.width
    } else {
        margin_width
    });
    let margin_height = area.height.saturating_sub(2);
    let height = preferred_height.min(if margin_height == 0 {
        area.height
    } else {
        margin_height
    });
    Rect {
        x: area.x + area.width.saturating_sub(width) / 2,
        y: area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    }
    .intersection(area)
}

#[cfg(test)]
mod tests {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use super::*;
    use crate::personal_state::{PersonalPlaylistSnapshot, PlaylistId};

    fn app(stage: ServerPlaylistCreateStage) -> App {
        let mut app = App::new(50);
        app.server.library.playlist_create = Some(crate::app::ServerPlaylistCreateModal {
            generation: 1,
            snapshot: PersonalPlaylistSnapshot {
                playlist_id: PlaylistId::new("local").unwrap(),
                name: "A local list".to_owned(),
                entries: Vec::new(),
            },
            stage,
        });
        app
    }

    fn render_at(app: &App, width: u16, height: u16) -> String {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| render(frame, app, frame.area()))
            .unwrap();
        terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect()
    }

    #[test]
    fn applying_state_has_no_live_confirmation_target() {
        let app = app(ServerPlaylistCreateStage::Applying);
        let text = render_at(&app, 30, 30);
        assert!(!text.trim().is_empty());
        assert!(
            app.hits
                .rect_of_target(MouseTarget::ConfirmServerPlaylistCreate)
                .is_none()
        );
        assert!(
            app.hits
                .rect_of_target(MouseTarget::CancelServerPlaylistCreate)
                .is_none()
        );
    }
}
