//! The now-playing view: current track, a seekbar with `M:SS / M:SS`, transport state,
//! and queue indicators (position, shuffle, repeat).

use image::imageops::FilterType;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::widgets::{Block, Borders};
use ratatui_image::{Resize, StatefulImage};
use unicode_width::UnicodeWidthStr;

use crate::app::{App, MouseTarget, ScrollSurface};
use crate::theme::ThemeRole as R;
use crate::ui::buttons;

use super::player_idle::render_idle_card;
use super::player_layout::calculate_player_filler_layout;
use super::queue_actions;

pub fn render(frame: &mut Frame, app: &App, area: Rect) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(crate::ui::anim::border_style(
            app,
            app.theme.style(R::BorderPrimary),
        ))
        .style(app.theme.style(R::TextPrimary));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    // A bright comet chasing the outer border (no-op unless its flag is on). Drawn before
    // the nav strip, so the comet ducks under the nav labels along the top edge.
    crate::ui::anim::border_chase_overlay(frame, app, area);

    // The nav strip rides the top border line itself; `render_nav` overlays only the cells
    // its text covers, so the border keeps drawing on either side of it.
    buttons::render_nav(
        frame,
        app,
        Rect {
            x: inner.x,
            y: area.y,
            width: inner.width,
            height: 1,
        },
    );

    let rows = Layout::vertical([
        Constraint::Length(1), // gap (border → filler)
        Constraint::Min(0),    // filler
        Constraint::Length(crate::ui::control_box::DOCKED_BOX_ROWS),
        Constraint::Length(1), // help
    ])
    .split(inner);
    render_filler(frame, app, rows[1]);
    crate::ui::control_box::render_docked(frame, app, rows[2]);
    buttons::render_help_button(frame, app, rows[3]);

    // The status-line dropdowns draw over the screen so their rows win hit-testing.
    if app.dropdowns.eq_open {
        crate::ui::control_box::render_eq_dropdown(frame, app, inner);
    }
    if app.dropdowns.streaming_open {
        crate::ui::control_box::render_streaming_dropdown(frame, app, inner);
    }
    // The queue window draws last of all so it sits on top and its rects win.
    app.queue_popup.rect.set(None);
    if app.queue_popup.open {
        render_queue_popup(frame, app, inner);
    }
}

/// The queue window: a themed popup listing the whole play queue (current track marked),
/// opened by clicking the `N/M` position label. Rows are click targets — single-click
/// selects (drag to extend the selection), double-click jumps playback there — and each
/// row's trailing `✗` removes that track. Keyboard nav / Delete / Enter operate it while
/// open (see `App::on_key_queue`). Drawn last over everything so its rects win.
pub(in crate::ui) fn render_queue_popup(frame: &mut Frame, app: &App, area: Rect) {
    let total_len = app.queue.len();
    if total_len == 0 {
        return;
    }
    let (pos, total) = app.queue.position();
    let current = app.queue.cursor_pos();

    // ~60% wide, tall enough for the list (+2 for the border) but capped to ~70% of the screen.
    let popup = crate::ui::centered_list_popup(area, total_len, 2, 24);
    if popup.is_empty() {
        return;
    }
    app.queue_popup.rect.set(Some(popup));

    crate::ui::render_modal_background(frame, app, popup);
    let block = Block::default()
        .title(format!(" {} {pos}/{total} ", "Queue"))
        .borders(Borders::ALL)
        .border_style(crate::ui::popup_style(app, R::BorderFocused))
        .style(crate::ui::popup_style(app, R::TextPrimary));
    let list = block.inner(popup);
    frame.render_widget(block, popup);
    if list.height == 0 || list.width < 4 {
        crate::ui::seal_popup_background(frame, app, popup);
        crate::ui::mark_art_rows_for_popup(frame, app, popup);
        return;
    }

    // The wheel scrolls this viewport freely; the render only nudges it to keep a
    // keyboard-moved cursor on-screen with a margin (see `ui::scroll`).
    let visible = list.height as usize;
    let cursor = app.queue_popup.cursor.min(total_len - 1);
    let start = app.queue_popup.scroll.resolve(
        cursor,
        list.height,
        total_len,
        crate::ui::scroll::SCROLLOFF,
    );
    let sel_lo = app.queue_popup.cursor.min(app.queue_popup.anchor);
    let sel_hi = app.queue_popup.cursor.max(app.queue_popup.anchor);

    for (vis, (i, song)) in app
        .queue
        .ordered_iter()
        .enumerate()
        .skip(start)
        .take(visible)
        .enumerate()
    {
        let y = list.y + vis as u16;
        let selected = i >= sel_lo && i <= sel_hi;
        let is_current = i == current;
        // The now-playing marker becomes a two-cell mini VU while the EQ-bars animation is on
        // and something is actually playing (same width as `▸ `, so nothing shifts).
        let vu = if is_current {
            crate::ui::anim::queue_marker(app)
        } else {
            None
        };
        let marker = match &vu {
            Some(bars) => bars.as_str(),
            None if is_current => "▸ ",
            None => "  ",
        };
        let title = app.display_title(song);
        let artist = app.display_artist(song);
        let actions_w = queue_actions::reserved_width(app, &song.video_id);
        let body_w = list.width.saturating_sub(actions_w) as usize;
        let prefix = format!("{marker}{:>3} ", i + 1);
        let row_w = body_w
            .saturating_sub(1)
            .saturating_sub(UnicodeWidthStr::width(prefix.as_str()));

        let mut base = if selected {
            crate::ui::anim::selection_style(
                app,
                Style::default()
                    .fg(app.theme.color(R::SelectionFg))
                    .bg(app.theme.color(R::SelectionBg)),
            )
        } else if is_current {
            app.theme.style(R::Accent)
        } else {
            app.theme.style(R::TextPrimary)
        };
        if is_current {
            base = base.add_modifier(Modifier::BOLD);
        }
        // Number, title, a quieter artist, and the duration in its own column; a highlighted
        // or now-playing row keeps one color.
        let muted = if selected || is_current {
            Style::default()
        } else {
            app.theme.style(R::TextMuted)
        };
        let row = Rect {
            x: list.x,
            y,
            width: list.width,
            height: 1,
        };
        let buf = frame.buffer_mut();
        // Action slots are drawn afterwards, one glyph in a two-cell rect. `set_style` patches,
        // so painting `base` across them leaves the now-playing bold and the row colors on the
        // button and on the unused cell. Keep those cells on the popup chrome.
        buf.set_style(
            Rect {
                width: row.width.saturating_sub(actions_w),
                ..row
            },
            base,
        );
        let (x, _) = buf.set_stringn(
            row.x,
            y,
            prefix.as_str(),
            usize::from(row.width),
            base.patch(muted),
        );
        let rem = usize::from(row.right().saturating_sub(x));
        crate::ui::track_row::render_to_buf(
            buf,
            x,
            y,
            row_w.min(rem),
            title.as_ref(),
            artist.as_ref(),
            &song.duration,
            None,
            base,
            muted,
        );

        let actions_w = queue_actions::render(frame, app, row, i, &song.video_id, selected);

        // The row body (everything left of its trailing actions) selects / jumps to the track.
        let body_rect = Rect {
            x: row.x,
            y,
            width: row.width.saturating_sub(actions_w),
            height: 1,
        };
        if !body_rect.is_empty() {
            app.register_mouse_button(body_rect, MouseTarget::QueueRow(i));
        }
    }

    // Scrollbar on the right border, tracking the viewport position; hidden when it all fits.
    buttons::render_list_scrollbar(
        frame,
        app,
        Rect {
            x: list.right(),
            y: list.y,
            width: 1,
            height: list.height,
        },
        ScrollSurface::Queue,
        total_len,
        start,
        visible,
    );
    crate::ui::seal_popup_background(frame, app, popup);
    crate::ui::mark_art_rows_for_popup(frame, app, popup);
}

/// Compose the central Player stage once, then draw its artwork and lyrics foreground. The
/// responsive geometry helper preserves the classic Top stack and prefers a side-by-side Bottom
/// layout; when artwork is unavailable, lyrics receive the whole filler.
fn render_filler(frame: &mut Frame, app: &App, area: Rect) {
    app.art.rect.set(None);
    if app.lyrics.visible {
        super::player_lyrics::render(frame, app, area);
        return;
    }
    let layout = calculate_player_filler_layout(app, area, app.art_active(), false);
    if let Some(art) = layout.art {
        draw_art(frame, app, art);
    }
    if app.queue.current().is_none() && layout.art.is_none() {
        render_idle_card(frame, app, area);
    }
}

/// Draw the current track's album art into the already aspect-fitted final rectangle. The layout
/// reports this rectangle to overlays so native images remain correctly clipped.
fn draw_art(frame: &mut Frame, app: &App, rect: Rect) {
    app.art.rect.set(Some(rect));
    if let Some(proto) = app.art.protocol.borrow_mut().as_mut() {
        proto.set_render_scale(app.art_render_scale());
        frame.render_stateful_widget(
            StatefulImage::new().resize(Resize::Scale(Some(FilterType::Lanczos3))),
            rect,
            proto,
        );
    }
}

