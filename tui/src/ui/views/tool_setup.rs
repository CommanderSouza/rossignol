use ratatui::Frame;
use ratatui::layout::{Alignment, Rect};
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph, Wrap};

use crate::app::{App, MouseTarget, ToolSetupContext};
use crate::theme::ThemeRole as R;
use crate::ui::buttons::{self, Seg};

pub fn render_tool_setup(frame: &mut Frame, app: &App, area: Rect) {
    let Some(prompt) = app.tool_setup.as_ref() else {
        return;
    };
    if area.is_empty() {
        return;
    }
    if area.width < 32 || area.height < 7 {
        frame.render_widget(
            Paragraph::new("Playback tools required · R check · G guide · Esc later")
                .style(app.theme.style(R::Accent).add_modifier(Modifier::BOLD))
                .wrap(Wrap { trim: true }),
            area,
        );
        return;
    }

    let width = area.width.saturating_sub(4).min(76);
    let height = area.height.saturating_sub(2).min(12);
    let popup = Rect {
        x: area.x + area.width.saturating_sub(width) / 2,
        y: area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    };
    crate::ui::render_modal_background(frame, app, popup);
    let title = match prompt.context {
        ToolSetupContext::Startup => " Playback tools required ",
        ToolSetupContext::Downloads => " Download tool required ",
    };
    let block = Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_style(crate::ui::confirm_border_style(app))
        .style(crate::ui::popup_style(app, R::TextPrimary));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);
    if inner.is_empty() {
        return;
    }

    let missing = prompt.missing.join(", ");
    let reason = match prompt.context {
        ToolSetupContext::Startup => "Rossignol needs these tools to search and play music.",
        ToolSetupContext::Downloads => "Install these tools to finish the queued download.",
    };
    let command = prompt
        .command
        .as_deref()
        .unwrap_or("Use the setup guide for this system.");
    let body = vec![
        Line::from(reason),
        Line::from(vec![
            Span::styled(format!("{}: ", "Missing"), app.theme.style(R::TextMuted)),
            Span::styled(missing, app.theme.style(R::Accent)),
        ]),
        Line::from(""),
        Line::styled(command, app.theme.style(R::TextPrimary)),
    ];
    frame.render_widget(
        Paragraph::new(body).wrap(Wrap { trim: true }),
        Rect {
            height: inner.height.saturating_sub(2),
            ..inner
        },
    );

    let copy = " Copy command (C) ";
    let guide = " Setup guide (G) ";
    let retry = " Check again (R) ";
    let later = if prompt.context == ToolSetupContext::Downloads {
        " Cancel (Esc) "
    } else {
        " Later (Esc) "
    };
    let mut segments = Vec::with_capacity(7);
    if prompt.command.is_some() {
        segments.push(Seg::button(MouseTarget::ToolSetupCopy, copy));
        segments.push(Seg::label(" "));
    }
    segments.push(Seg::button(MouseTarget::ToolSetupGuide, guide));
    segments.push(Seg::label(" "));
    segments.push(Seg::button(MouseTarget::ToolSetupRetry, retry));
    segments.push(Seg::label(" "));
    segments.push(Seg::button(MouseTarget::ToolSetupLater, later));
    let button_row = Rect {
        y: inner.bottom().saturating_sub(2),
        height: 2.min(inner.height),
        ..inner
    };
    buttons::render_segments_with_hit_height(
        frame,
        app,
        button_row,
        &segments,
        (
            crate::ui::confirm_button_style(app),
            crate::ui::confirm_gap_style(app),
        ),
        Alignment::Center,
        2,
    );
    crate::ui::seal_popup_background(frame, app, popup);
    crate::ui::mark_art_rows_for_popup(frame, app, popup);
}
