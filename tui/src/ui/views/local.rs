//! Local Deck shell rendered under the Library mode.

use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};

use crate::app::{
    App, LocalImportAcceptAllConfirm, LocalModeConfirm, LocalOrganizeConfirm, LocalRowsSnapshot,
    LocalSection, MouseTarget, ScrollSurface,
};
use crate::theme::ThemeRole as R;
use crate::ui::buttons;

pub fn render(frame: &mut Frame, app: &App, area: Rect) {
    let local_rows = app.local_rows_snapshot();
    render_with_snapshot(frame, app, area, &local_rows);
}

fn render_with_snapshot(frame: &mut Frame, app: &App, area: Rect, local_rows: &LocalRowsSnapshot) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(app.theme.style(R::BorderFocused))
        .style(app.theme.style(R::TextPrimary));
    let inner = block.inner(area);
    frame.render_widget(block, area);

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
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(0),
        Constraint::Length(crate::ui::control_box::docked_rows(app)), // docked player bar
        Constraint::Length(1),
    ])
    .split(inner);

    render_header(frame, app, local_rows, rows[0]);
    render_status(frame, app, local_rows, rows[1]);
    render_body(frame, app, local_rows, rows[2]);
    crate::ui::control_box::render_docked(frame, app, rows[3]);
    buttons::render_help_button(frame, app, rows[4]);
}

#[cfg(test)]
pub(crate) fn render_test_snapshot(
    frame: &mut Frame,
    app: &App,
    area: Rect,
    local_rows: &LocalRowsSnapshot,
) {
    render_with_snapshot(frame, app, area, local_rows);
}

fn render_header(frame: &mut Frame, app: &App, local_rows: &LocalRowsSnapshot, area: Rect) {
    let controls = if area.width >= 55 {
        let [label, controls] =
            Layout::horizontal([Constraint::Min(0), Constraint::Length(28)]).areas(area);
        Some((label, controls))
    } else {
        None
    };
    let count = local_rows.total_len();
    let visible_count = local_rows.rows().len();
    let count_label = if !app.local_mode.ui.filter_query.is_empty() {
        format!("{visible_count}/{count} rows")
    } else if count == 1 {
        "1 row".to_owned()
    } else {
        format!("{count} rows")
    };
    let scan_label = if app.local_mode.index.scanning {
        "scan: running"
    } else if app.local_mode.index.loading {
        "scan: loading"
    } else {
        "scan: idle"
    };
    let section = app.local_section_title();
    let line = Line::from(vec![
        Span::styled(
            " LOCAL LIBRARY ",
            app.theme.style(R::Accent).add_modifier(Modifier::BOLD),
        ),
        Span::styled("  ", app.theme.style(R::TextMuted)),
        Span::styled(section, app.theme.style(R::TextPrimary)),
        Span::styled("  -  ", app.theme.style(R::TextMuted)),
        Span::styled(count_label, app.theme.style(R::TextMuted)),
        Span::styled("  -  ", app.theme.style(R::TextMuted)),
        Span::styled(scan_label, app.theme.style(R::TextMuted)),
    ]);
    let label_area = controls.map_or(area, |(label, _)| label);
    frame.render_widget(Paragraph::new(line), label_area);
    if let Some((_, controls)) = controls {
        let segments = [
            buttons::Seg::button(MouseTarget::LocalFilter, " Filters "),
            buttons::Seg::label(" "),
            buttons::Seg::button(MouseTarget::LocalScanErrors, " Scan errors (F8) "),
        ];
        buttons::render_segments(
            frame,
            app,
            controls,
            &segments,
            app.theme.style(R::Accent),
            app.theme.style(R::TextMuted),
            Alignment::Right,
        );
    }
}

fn render_status(frame: &mut Frame, app: &App, local_rows: &LocalRowsSnapshot, area: Rect) {
    if app.local_mode.ui.filter_editing {
        let query = &app.local_mode.ui.filter_query;
        let cursor = app.local_mode.ui.filter_cursor.byte_index(query);
        let window = crate::ui::text::editable_window(
            query,
            cursor,
            (area.width as usize).saturating_sub(1),
        );
        let line = Line::from(vec![
            Span::styled("/", app.theme.style(R::TextMuted)),
            Span::styled(window.before, app.theme.style(R::TextPrimary)),
            crate::ui::anim::caret_span(
                app,
                app.theme.style(R::Accent),
                app.theme.color(R::Background),
            ),
            Span::styled(window.after, app.theme.style(R::TextPrimary)),
        ]);
        frame.render_widget(Paragraph::new(line), area);
        return;
    }
    let text = if !app.local_mode.ui.filter_query.is_empty() {
        format!("{}: /{}", "Filter", app.local_mode.ui.filter_query)
    } else if let Some(hint) = app.local_import_action_hint_for_snapshot(local_rows) {
        hint
    } else if app.local_mode.index.loading {
        "Loading the Local Deck index...".to_owned()
    } else if app.local_mode.index.scanning {
        app.local_scan_progress_text()
            .unwrap_or_else(|| "Scanning music folders...".to_owned())
    } else if let Some(summary) = &app.local_mode.index.last_summary {
        let issue_count = app.local_scan_issue_count();
        if issue_count > 0 {
            format!(
                "{}: {} {} (+{} / ~{} / -{} / {} {})",
                "Last scan",
                summary.indexed,
                "tracks",
                summary.added,
                summary.changed,
                summary.removed,
                issue_count,
                "errors"
            )
        } else {
            format!(
                "{}: {} {} (+{} / ~{} / -{})",
                "Last scan",
                summary.indexed,
                "tracks",
                summary.added,
                summary.changed,
                summary.removed
            )
        }
    } else if !app.local_mode.index.index.is_empty() {
        "Indexed local audio. Press r to rescan or R for a full rebuild.".to_owned()
    } else if app.library_ui.downloaded.is_empty() {
        "No tracks indexed. Check your music folder in Settings or press r to rescan.".to_owned()
    } else {
        "Showing downloaded audio while the library index is built.".to_owned()
    };
    frame.render_widget(
        Paragraph::new(Line::from(text).style(app.theme.style(R::TextMuted))),
        area,
    );
}

fn render_body(frame: &mut Frame, app: &App, local_rows: &LocalRowsSnapshot, area: Rect) {
    if area.height == 0 || area.width < 4 {
        return;
    }
    if area.width >= 110 {
        let panes = Layout::new(
            Direction::Horizontal,
            [
                Constraint::Length(18),
                Constraint::Min(32),
                Constraint::Length(30),
            ],
        )
        .split(area);
        render_sidebar(frame, app, panes[0]);
        render_rows(frame, app, local_rows, panes[1]);
        render_details(frame, app, local_rows, panes[2]);
    } else if area.width >= 80 {
        let rows = Layout::vertical([Constraint::Min(1), Constraint::Length(1)]).split(area);
        let panes = Layout::new(
            Direction::Horizontal,
            [Constraint::Length(18), Constraint::Min(0)],
        )
        .split(rows[0]);
        render_sidebar(frame, app, panes[0]);
        render_rows(frame, app, local_rows, panes[1]);
        render_details_strip(frame, app, local_rows, rows[1]);
    } else if area.width >= 72 {
        let panes = Layout::new(
            Direction::Horizontal,
            [Constraint::Length(18), Constraint::Min(0)],
        )
        .split(area);
        render_sidebar(frame, app, panes[0]);
        render_rows(frame, app, local_rows, panes[1]);
    } else {
        render_rows(frame, app, local_rows, area);
    }
}

fn render_details(frame: &mut Frame, app: &App, local_rows: &LocalRowsSnapshot, area: Rect) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    let max_w = usize::from(area.width.saturating_sub(1));
    let accent = app.theme.style(R::Accent).add_modifier(Modifier::BOLD);
    let muted = app.theme.style(R::TextMuted);
    let now_label = "Now playing";
    let next_label = "Up next";
    let lines = app.local_details_lines_for_snapshot(local_rows);
    let buf = frame.buffer_mut();
    for (i, line) in lines.iter().take(area.height as usize).enumerate() {
        let style = if line.is_empty() {
            muted
        } else if i == 0 || line == now_label || line == next_label {
            accent
        } else {
            muted
        };
        let row = Rect {
            x: area.x,
            y: area.y + i as u16,
            width: area.width,
            height: 1,
        };
        let (clipped, _) = crate::ui::text::truncate_str_to_width(line, max_w);
        if !clipped.is_empty() {
            buf.set_stringn(row.x, row.y, clipped, max_w, style);
        }
    }
}

fn render_details_strip(frame: &mut Frame, app: &App, local_rows: &LocalRowsSnapshot, area: Rect) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    let text = crate::ui::text::truncate_owned_to_width(
        app.local_details_summary_for_snapshot(local_rows),
        area.width.saturating_sub(1) as usize,
    );
    frame.render_widget(
        Paragraph::new(Line::from(text).style(app.theme.style(R::TextMuted))),
        area,
    );
}

fn render_sidebar(frame: &mut Frame, app: &App, area: Rect) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    const KEYS: [&str; 6] = ["1", "2", "3", "4", "5", "6"];
    let row_w = area.width.saturating_sub(1);
    let max_w = usize::from(row_w);
    let sel_style = crate::ui::selection_highlight(app);
    let muted_style = app.theme.style(R::TextMuted);
    for (i, section) in LocalSection::ALL
        .iter()
        .enumerate()
        .take(area.height as usize)
    {
        let y = area.y + i as u16;
        let selected = *section == app.local_mode.ui.section;
        let marker = if selected { "> " } else { "  " };
        let key = KEYS.get(i).copied().unwrap_or("0");
        let label = section.label();
        let style = if selected { sel_style } else { muted_style };
        let row = Rect {
            x: area.x,
            y,
            width: row_w,
            height: 1,
        };
        let buf = frame.buffer_mut();
        if max_w > 0 {
            let prefix_w = 4usize; // marker (2) + key (1) + space (1)
            let label_w = unicode_width::UnicodeWidthStr::width(label);
            let mut x = row.x;
            let (m_str, _) = crate::ui::text::truncate_str_to_width(marker, max_w);
            let (nx, _) = buf.set_stringn(x, y, m_str, max_w, style);
            x = nx;
            let rem = usize::from(row.right().saturating_sub(x));
            if rem > 0 {
                let (nx, _) = buf.set_stringn(x, y, key, rem, style);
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
        app.register_mouse_button(row, MouseTarget::LocalNav(i));
    }
}

fn render_rows(frame: &mut Frame, app: &App, local_rows: &LocalRowsSnapshot, area: Rect) {
    let rows = local_rows.rows();
    if rows.is_empty() {
        if app.local_mode.ui.filter_query.is_empty() {
            render_empty_section(frame, app, area);
        } else {
            render_no_filter_matches(frame, app, area);
        }
        return;
    }

    let len = rows.len();
    let cursor = app.local_mode.ui.selected.min(len - 1);
    let visible = area.height as usize;
    let start =
        app.bridges
            .library_scroll
            .resolve(cursor, area.height, len, crate::ui::scroll::SCROLLOFF);
    let row_width = area.width.saturating_sub(1);
    let sel_style = crate::ui::selection_highlight(app);
    let primary_style = app.theme.style(R::TextPrimary);
    let error_style = app.theme.style(R::Error);
    let sel_del_style = ratatui::style::Style::default()
        .fg(app.theme.color(R::SelectionFg))
        .bg(app.theme.color(R::SelectionBg));

    for (vis, (i, song)) in rows
        .iter()
        .enumerate()
        .skip(start)
        .take(visible)
        .enumerate()
    {
        let y = area.y + vis as u16;
        let selected = i == cursor;
        let deletable = app.local_import_record_deletable_at(local_rows, i);
        let delete_width = if deletable { 2 } else { 0 };
        let body_w = row_width.saturating_sub(delete_width) as usize;
        let max_w = body_w.saturating_sub(1);
        let marker = if selected { "> " } else { "  " };
        let text = app.local_row_text_at(local_rows, i);
        let style = if selected { sel_style } else { primary_style };
        let row = Rect {
            x: area.x,
            y,
            width: row_width,
            height: 1,
        };
        let buf = frame.buffer_mut();
        if max_w > 0 {
            if selected {
                let marquee = crate::ui::anim::selected_marquee(
                    app,
                    ScrollSurface::Library,
                    i,
                    text.as_ref(),
                    body_w.saturating_sub(3),
                );
                let (m_str, m_w) = crate::ui::text::truncate_str_to_width(marker, max_w);
                let (nx, _) = buf.set_stringn(row.x, y, m_str, max_w, style);
                let rem = max_w.saturating_sub(m_w);
                if rem > 0 {
                    let (head, _) = crate::ui::text::truncate_str_to_width(&marquee, rem);
                    buf.set_stringn(nx, y, head, rem, style);
                }
            } else {
                let text_ref = text.as_ref();
                let full_w = 2 + unicode_width::UnicodeWidthStr::width(text_ref);
                if full_w <= max_w {
                    let (nx, _) = buf.set_stringn(row.x, y, marker, max_w, style);
                    buf.set_stringn(nx, y, text_ref, max_w.saturating_sub(2), style);
                } else if max_w == 1 {
                    buf.set_stringn(row.x, y, "…", 1, style);
                } else if max_w == 2 {
                    buf.set_stringn(row.x, y, " …", 2, style);
                } else {
                    let (nx, _) = buf.set_stringn(row.x, y, marker, 2, style);
                    let rem = max_w - 2;
                    let (head, _) = crate::ui::text::truncate_str_to_width(text_ref, rem - 1);
                    let (nx, _) = buf.set_stringn(nx, y, head, rem - 1, style);
                    buf.set_stringn(nx, y, "…", 1, style);
                }
            }
        }
        let body_rect = Rect {
            width: row.width.saturating_sub(delete_width),
            ..row
        };
        app.register_mouse_button(body_rect, MouseTarget::LocalRow(i));
        if deletable {
            let delete_rect = Rect {
                x: row.right().saturating_sub(delete_width),
                width: delete_width,
                ..row
            };
            // Same as the Library list: red on the selection background is nearly invisible.
            let delete_style = if selected { sel_del_style } else { error_style };
            let buf = frame.buffer_mut();
            if let Some(cell) = buf.cell_mut((delete_rect.x, y)) {
                cell.set_symbol("✗").set_style(delete_style);
            }
            if let crate::local::LocalRowId::ImportSession(session_id) = song {
                app.register_mouse_button(
                    delete_rect,
                    MouseTarget::LocalImportDel(session_id.clone()),
                );
            }
        }
    }

    buttons::render_list_scrollbar(
        frame,
        app,
        Rect {
            x: area.right().saturating_sub(1),
            y: area.y,
            width: 1,
            height: area.height,
        },
        ScrollSurface::Library,
        len,
        start,
        visible,
    );
}

fn render_empty_section(frame: &mut Frame, app: &App, area: Rect) {
    let msg = match app.local_mode.ui.section {
        LocalSection::Albums => "No indexed albums yet.",
        LocalSection::Artists => "No indexed artists yet.",
        LocalSection::Genres => "No indexed genres yet.",
        LocalSection::Folders => "No indexed folders yet.",
        LocalSection::SmartLists => "No smart lists available.",
        LocalSection::ScanErrors => "No scan errors.",
        LocalSection::ImportSessions => {
            "No import sessions yet. Spotify imports appear here for review and follow-up."
        }
        LocalSection::Inbox => "No import inbox rows need attention.",
        _ => "No local rows yet.",
    };
    frame.render_widget(
        Paragraph::new(Line::from(msg))
            .alignment(Alignment::Center)
            .style(app.theme.style(R::TextMuted)),
        area,
    );
}

fn render_no_filter_matches(frame: &mut Frame, app: &App, area: Rect) {
    let msg = format!(
        "No Local Deck rows match \"{}\".",
        app.local_mode.ui.filter_query
    );
    frame.render_widget(
        Paragraph::new(Line::from(msg))
            .alignment(Alignment::Center)
            .style(app.theme.style(R::TextMuted)),
        area,
    );
}

pub fn render_local_mode_confirm(
    frame: &mut Frame,
    app: &App,
    area: Rect,
    confirm: LocalModeConfirm,
) {
    let popup = centered_fixed(area, 64, 11);
    crate::ui::render_modal_background(frame, app, popup);

    let import_search =
        matches!(confirm, LocalModeConfirm::Exit) && app.local_import_search_pending();
    let title = if import_search {
        " Confirm online search "
    } else {
        confirm.title()
    };
    let prompt = if import_search {
        "Leave Local Deck and search YouTube?"
    } else {
        confirm.prompt()
    };
    let detail = if import_search {
        "This one search runs only after Local Deck exits successfully."
    } else {
        confirm.detail()
    };

    let block = Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_style(crate::ui::confirm_border_style(app))
        .style(crate::ui::popup_style(app, R::TextPrimary));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);

    let rows = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(3),
        Constraint::Min(0),
    ])
    .split(inner);
    frame.render_widget(
        Paragraph::new(prompt)
            .alignment(Alignment::Center)
            .style(crate::ui::popup_style(app, R::TextPrimary)),
        rows[1],
    );
    frame.render_widget(
        Paragraph::new(detail)
            .alignment(Alignment::Center)
            .style(crate::ui::popup_style(app, R::TextMuted)),
        rows[2],
    );

    let segs = [
        buttons::Seg::button(MouseTarget::ConfirmLocalMode, " Confirm (Enter) "),
        buttons::Seg::label("    "),
        buttons::Seg::button(MouseTarget::CancelLocalMode, " Cancel (Esc) "),
    ];
    buttons::render_segments_with_hit_height(
        frame,
        app,
        rows[4],
        &segs,
        (
            crate::ui::confirm_button_style(app),
            crate::ui::confirm_gap_style(app),
        ),
        Alignment::Center,
        3,
    );
    crate::ui::seal_popup_background(frame, app, popup);
    crate::ui::mark_art_rows_for_popup(frame, app, popup);
}

pub fn render_local_organize_confirm(
    frame: &mut Frame,
    app: &App,
    area: Rect,
    confirm: &LocalOrganizeConfirm,
) {
    let popup = centered_fixed(area, 72, 11);
    crate::ui::render_modal_background(frame, app, popup);

    let block = Block::default()
        .title(confirm.title())
        .borders(Borders::ALL)
        .border_style(crate::ui::confirm_border_style(app))
        .style(crate::ui::popup_style(app, R::TextPrimary));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);

    let rows = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(3),
        Constraint::Min(0),
    ])
    .split(inner);
    frame.render_widget(
        Paragraph::new(confirm.prompt())
            .alignment(Alignment::Center)
            .style(crate::ui::popup_style(app, R::TextPrimary)),
        rows[1],
    );
    frame.render_widget(
        Paragraph::new(confirm.detail())
            .alignment(Alignment::Center)
            .style(crate::ui::popup_style(app, R::TextMuted)),
        rows[2],
    );

    let segs = [
        buttons::Seg::button(MouseTarget::ConfirmLocalOrganize, " Commit (Enter) "),
        buttons::Seg::label("    "),
        buttons::Seg::button(MouseTarget::CancelLocalOrganize, " Cancel (Esc) "),
    ];
    buttons::render_segments_with_hit_height(
        frame,
        app,
        rows[4],
        &segs,
        (
            crate::ui::confirm_button_style(app),
            crate::ui::confirm_gap_style(app),
        ),
        Alignment::Center,
        3,
    );
    crate::ui::seal_popup_background(frame, app, popup);
    crate::ui::mark_art_rows_for_popup(frame, app, popup);
}

pub fn render_local_accept_all_confirm(
    frame: &mut Frame,
    app: &App,
    area: Rect,
    confirm: &LocalImportAcceptAllConfirm,
) {
    let popup = centered_fixed(area, 72, 9);
    crate::ui::render_modal_background(frame, app, popup);

    let block = Block::default()
        .title(confirm.title())
        .borders(Borders::ALL)
        .border_style(crate::ui::confirm_border_style(app))
        .style(crate::ui::popup_style(app, R::TextPrimary));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);

    let rows = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(1),
    ])
    .split(inner);
    frame.render_widget(
        Paragraph::new(confirm.prompt())
            .alignment(Alignment::Center)
            .style(crate::ui::popup_style(app, R::TextPrimary)),
        rows[1],
    );
    frame.render_widget(
        Paragraph::new(confirm.detail())
            .alignment(Alignment::Center)
            .style(crate::ui::popup_style(app, R::TextMuted)),
        rows[2],
    );

    let segs = [
        buttons::Seg::button(MouseTarget::ConfirmLocalAcceptAll, " Mark Ready (Enter) "),
        buttons::Seg::label("    "),
        buttons::Seg::button(MouseTarget::CancelLocalAcceptAll, " Cancel (Esc) "),
    ];
    buttons::render_segments(
        frame,
        app,
        rows[4],
        &segs,
        crate::ui::confirm_button_style(app),
        crate::ui::confirm_gap_style(app),
        Alignment::Center,
    );
    crate::ui::seal_popup_background(frame, app, popup);
    crate::ui::mark_art_rows_for_popup(frame, app, popup);
}

/// Confirm removal of transfer/session history only. Imported tracks and destination playlists
/// are deliberately outside this operation and remain available after the record disappears.
pub fn render_local_import_delete_confirm(
    frame: &mut Frame,
    app: &App,
    area: Rect,
    session_id: &str,
) {
    let popup = centered_fixed(area, 72, 9);
    crate::ui::render_modal_background(frame, app, popup);
    let block = Block::default()
        .title(" ⚠ Delete import record ")
        .borders(Borders::ALL)
        .border_style(crate::ui::popup_style(app, R::Error).add_modifier(Modifier::BOLD))
        .style(crate::ui::popup_style(app, R::TextPrimary));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);
    let rows = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(1),
    ])
    .split(inner);
    let prompt = format!("Delete the saved record for import session {session_id}?");
    frame.render_widget(
        Paragraph::new(crate::ui::text::truncate_owned_to_width(
            prompt,
            inner.width as usize,
        ))
        .alignment(Alignment::Center)
        .style(crate::ui::popup_style(app, R::TextPrimary)),
        rows[1],
    );
    frame.render_widget(
        Paragraph::new("Imported songs, audio files, and playlists are not deleted.")
            .alignment(Alignment::Center)
            .style(crate::ui::popup_style(app, R::TextMuted)),
        rows[2],
    );
    let segs = [
        buttons::Seg::button(
            MouseTarget::ConfirmLocalImportDelete,
            " Delete record (Enter) ",
        ),
        buttons::Seg::label("    "),
        buttons::Seg::button(MouseTarget::CancelLocalImportDelete, " Cancel (Esc) "),
    ];
    buttons::render_segments(
        frame,
        app,
        rows[4],
        &segs,
        crate::ui::popup_style(app, R::Error).add_modifier(Modifier::BOLD),
        crate::ui::popup_style(app, R::Accent).add_modifier(Modifier::BOLD),
        Alignment::Center,
    );
    crate::ui::seal_popup_background(frame, app, popup);
    crate::ui::mark_art_rows_for_popup(frame, app, popup);
}

fn centered_fixed(area: Rect, w: u16, h: u16) -> Rect {
    let width = w.min(area.width.saturating_sub(2).max(20));
    let height = h.min(area.height.saturating_sub(2).max(5));
    Rect {
        x: area.x + area.width.saturating_sub(width) / 2,
        y: area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    }
    .intersection(area)
}
